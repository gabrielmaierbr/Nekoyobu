//! A gaveta de um dispositivo: o que ele deixa no ponto de encontro para os outros da mesma conta, que podem
//! estar desligados agora.
//!
//! Só a abre quem está na lista da conta: a chave de cada gaveta vai trancada para cada dispositivo. Um que saiu da
//! lista ainda conhece o segredo da conta, e com ele só acha o lugar. O servidor não sabe de quem é, nem o que há.

use std::io::{self, ErrorKind, Read, Write};

use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::agreement::{self, X25519};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, UnparsedPublicKey};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use nekoyobu_protocol::{Pair, PublicKey};
use serde::{Deserialize, Serialize};

use crate::Identity;
use crate::friends::{hex, unhex};
use crate::meeting::{keep_at, kept_at};
use crate::seal::Seal;

const BOX: &[u8] = b"Nekoyobu gaveta caixa 1\0";
const OWNER: &[u8] = b"Nekoyobu gaveta dono 1\0";
const LOCK: &[u8] = b"Nekoyobu gaveta tranca 1\0";
const SIGNED: &[u8] = b"Nekoyobu gaveta 1\0";
/// O que cabe no servidor, já fechado.
const MOST: usize = 256 * 1024;
const MOST_OPEN: u64 = 8 * 1024 * 1024;
const SIGNATURE: usize = 64;

type Key = [u8; 32];

#[derive(Serialize, Deserialize)]
struct Head {
    /// Em milésimos desde 1970: entre duas cópias, vale a mais nova.
    at: u64,
    /// Com que se tranca algo para quem a deixou.
    card: PublicKey,
    /// A chave do conteúdo, trancada para cada um.
    locks: Vec<(PublicKey, String)>,
}

/// O que havia na gaveta de outro dispositivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawer {
    pub at: u64,
    pub card: PublicKey,
    /// `None` se ela não foi trancada para mim: quem a deixou ainda não me conhecia.
    pub content: Option<Vec<u8>>,
}

fn sum(parts: &[&[u8]]) -> Key {
    let mut out = [0; 32];
    out.copy_from_slice(digest(&SHA256, &parts.concat()).as_ref());
    out
}

fn box_key(device: &Pair) -> Option<agreement::PrivateKey> {
    agreement::PrivateKey::from_private_key(&X25519, &sum(&[BOX, &device.seed()])).ok()
}

/// Com que os outros dispositivos trancam algo para este.
pub fn card_of(device: &Pair) -> Option<PublicKey> {
    let mut card = [0; 32];
    card.copy_from_slice(box_key(device)?.compute_public_key().ok()?.as_ref());
    Some(PublicKey(card))
}

/// O segredo que só os dois calculam, para o que vai de `from` a `to`.
fn shared(device: &Pair, card: PublicKey, from: PublicKey, to: PublicKey) -> Option<Key> {
    let theirs = agreement::UnparsedPublicKey::new(&X25519, card.0);
    agreement::agree(&box_key(device)?, theirs, (), |secret| {
        Ok(sum(&[LOCK, secret, &from.0, &to.0]))
    })
    .ok()
}

fn close(key: &Key, content: &[u8]) -> Option<Vec<u8>> {
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).ok()?);
    let mut nonce = [0; NONCE_LEN];
    aws_lc_rs::rand::fill(&mut nonce).ok()?;
    let mut sealed = content.to_vec();
    let once = Nonce::assume_unique_for_key(nonce);
    key.seal_in_place_append_tag(once, Aad::empty(), &mut sealed).ok()?;
    Some([&nonce[..], &sealed].concat())
}

fn open(key: &Key, sealed: &[u8]) -> Option<Vec<u8>> {
    let key = LessSafeKey::new(UnboundKey::new(&CHACHA20_POLY1305, key).ok()?);
    let (nonce, sealed) = sealed.split_first_chunk::<NONCE_LEN>()?;
    let mut sealed = sealed.to_vec();
    let once = Nonce::assume_unique_for_key(*nonce);
    Some(key.open_in_place(once, Aad::empty(), &mut sealed).ok()?.to_vec())
}

pub fn squeeze(content: &[u8]) -> Option<Vec<u8>> {
    let mut out = DeflateEncoder::new(Vec::new(), Compression::best());
    out.write_all(content).ok()?;
    out.finish().ok()
}

pub fn stretch(packed: &[u8]) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    DeflateDecoder::new(packed).take(MOST_OPEN).read_to_end(&mut out).ok()?;
    Some(out)
}

/// Só os dispositivos da conta sabem onde é a de cada um.
fn outside(me: &Identity, device: PublicKey) -> Option<Seal> {
    Seal::new(&format!("{}gaveta{device}", me.own_secret()?))
}

/// Fecha a deste dispositivo. `to`: os outros, com o cartão de cada um. `None` se não couber.
pub fn close_drawer(
    me: &Identity,
    device: &Pair,
    to: &[(PublicKey, PublicKey)],
    content: &[u8],
    at: u64,
) -> Option<Vec<u8>> {
    let mut key = [0; 32];
    aws_lc_rs::rand::fill(&mut key).ok()?;
    let here = device.public();
    let locks = to.iter().map(|(device_to, card)| {
        Some((*device_to, hex(&close(&shared(device, *card, here, *device_to)?, &key)?)))
    });
    let head = Head { at, card: card_of(device)?, locks: locks.collect::<Option<_>>()? };
    let head = serde_json::to_vec(&head).ok()?;
    let size = u32::try_from(head.len()).ok()?.to_le_bytes();
    let body = [&size[..], &head, &close(&key, &squeeze(content)?)?].concat();
    let signer = Ed25519KeyPair::from_seed_unchecked(&device.seed()).ok()?;
    let signature = signer.sign(&[SIGNED, &here.0, &body].concat());
    let inside = [signature.as_ref(), &body].concat();
    let sealed = outside(me, here)?.close(&inside, None)?.0;
    (sealed.len() <= MOST).then_some(sealed)
}

/// Abre a de `from`. `None` se não foi ele que a deixou.
pub fn open_drawer(me: &Identity, device: &Pair, from: PublicKey, sealed: &[u8]) -> Option<Drawer> {
    let inside = outside(me, from)?.open(sealed, None)?.0;
    let (signature, body) = inside.split_at_checked(SIGNATURE)?;
    let signer = UnparsedPublicKey::new(&ED25519, from.0);
    signer.verify(&[SIGNED, &from.0, body].concat(), signature).ok()?;
    let (size, rest) = body.split_first_chunk::<4>()?;
    let (head, content) = rest.split_at_checked(u32::from_le_bytes(*size) as usize)?;
    let Head { at, card, locks } = serde_json::from_slice(head).ok()?;
    let here = device.public();
    let content = locks.iter().find(|(to, _)| *to == here).and_then(|(_, lock)| {
        let key = open(&shared(device, card, from, here)?, &unhex(lock)?)?;
        stretch(&open(&key.try_into().ok()?, content)?)
    });
    Some(Drawer { at, card, content })
}

fn place(me: &Identity, device: PublicKey) -> Option<String> {
    outside(me, device)?.room()
}

/// Deixa a deste dispositivo nos pontos de encontro. Só ele a pode trocar. Falso se nenhum ficou com ela.
pub fn leave_drawer(servers: &[String], me: &Identity, device: &Pair, sealed: &[u8]) -> bool {
    let Some(place) = place(me, device.public()) else { return false };
    let owner = hex(&sum(&[OWNER, &device.seed()]));
    let kept = |server: &&String| keep_at(server, &place, &owner, sealed).unwrap_or(false);
    servers.iter().filter(kept).count() > 0
}

/// Apaga a deste dispositivo.
pub fn forget_drawer(servers: &[String], me: &Identity, device: &Pair) {
    leave_drawer(servers, me, device, &[]);
}

/// A de outro dispositivo. `None` se nenhum servidor respondeu, e `Some(None)` se ele nunca deixou uma.
pub fn find_drawer(
    servers: &[String],
    me: &Identity,
    device: &Pair,
    from: PublicKey,
) -> Option<Option<Drawer>> {
    let place = place(me, from)?;
    let all: Vec<io::Result<Vec<u8>>> =
        servers.iter().map(|server| kept_at(server, &place)).collect();
    let has_answer = all
        .iter()
        .any(|it| it.as_ref().err().is_none_or(|error| error.kind() == ErrorKind::NotFound));
    let found = all.into_iter().flatten().filter_map(|it| open_drawer(me, device, from, &it));
    has_answer.then(|| found.max_by_key(|it| it.at))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_devices_open_it_and_nobody_else_writes_it() {
        let me = Identity::from_seed(&[7; 32]).unwrap();
        let other = Identity::from_seed(&[8; 32]).unwrap();
        let [desk, phone, lost] = [1, 2, 3].map(|it| Pair::from_seed([it; 32]).unwrap());
        let to = [(phone.public(), card_of(&phone).unwrap())];
        let text = b"oi, tudo bem?".repeat(50);
        let sealed = close_drawer(&me, &desk, &to, &text, 9).unwrap();
        let open = |who: &Pair| open_drawer(&me, who, desk.public(), &sealed);
        let drawer = open(&phone).unwrap();
        assert_eq!((drawer.at, drawer.content.as_ref()), (9, Some(&text)));
        assert_eq!(drawer.card, card_of(&desk).unwrap());
        // Um que saiu da lista sabe o segredo da conta, e não lê nada.
        assert_eq!(open(&lost).unwrap().content, None);
        // Outra conta nem a acha, e a de um não passa pela de outro.
        assert!(open_drawer(&other, &phone, desk.public(), &sealed).is_none());
        assert!(open_drawer(&me, &phone, lost.public(), &sealed).is_none());
        // Quem saiu, e conhece o segredo da conta, não a escreve no lugar do dono.
        let inside = outside(&me, desk.public()).unwrap().open(&sealed, None).unwrap().0;
        let mut forged = inside.clone();
        *forged.last_mut().unwrap() ^= 1;
        let forged = outside(&me, desk.public()).unwrap().close(&forged, None).unwrap().0;
        assert!(open_drawer(&me, &phone, desk.public(), &forged).is_none());
        assert!(
            (0..sealed.len())
                .step_by(7)
                .all(|cut| { open_drawer(&me, &phone, desk.public(), &sealed[..cut]).is_none() })
        );
        assert!(!sealed.windows(5).any(|it| it == b"tudo "));
        let mut noise = vec![0; MOST];
        aws_lc_rs::rand::fill(&mut noise).unwrap();
        assert!(close_drawer(&me, &desk, &to, &noise, 9).is_none());
    }
}
