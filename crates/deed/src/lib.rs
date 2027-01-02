//! De quem é um lugar do ponto de encontro.
//!
//! A porta de uma pessoa sai do ID dela, a da equipe e os murais saem de uma chave pública: qualquer um sabe onde ficam.
//! Por isso não basta ter chegado primeiro. O dono pede para ficar com o lugar, e normalmente o servidor não precisa
//! saber mais nada. Se alguém chegou antes, ele mostra a chave e assina: só nessa hora o servidor descobre de quem é.
//!
//! As mesmas contas estão em `meeting-point/src/index.js`: ao mudar um, mudar o outro.

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::hkdf::{HKDF_SHA256, Salt};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use nekoyobu_protocol::{PublicKey, code};
use serde::{Deserialize, Serialize};

/// A parte pública da chave dos servidores. A outra só existe nos segredos deles.
pub const STAMP_KEY: &str = "9cdd095f7dd271abc0adbaf0f2ff56794f2232dfc225d33d7d2838e7d24e67ce";
const SALT: &[u8] = b"BandoLargo/encontro/1";
const CLAIM: &str = "Nekoyobu dono do lugar 1";
const BOARD: &[u8] = b"Nekoyobu mural 1\0";
const BIRTH: &str = "Nekoyobu idade 1";
const BORN: &[u8] = b"Nekoyobu conta 1\0";

struct Len;

impl aws_lc_rs::hkdf::KeyType for Len {
    fn len(&self) -> usize {
        32
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    let is_hex = text.len().is_multiple_of(2) && text.bytes().all(|it| it.is_ascii_hexdigit());
    let byte = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).ok();
    is_hex.then(|| (0..text.len()).step_by(2).map(byte).collect()).flatten()
}

/// O número da sala desta senha.
pub fn room_of(secret: &str) -> Option<String> {
    let root = Salt::new(HKDF_SHA256, SALT).extract(secret.as_bytes());
    let mut out = [0; 32];
    root.expand(&[b"sala"], Len).ok()?.fill(&mut out).ok()?;
    Some(hex(&out))
}

/// A senha da porta de uma equipe, que é pública.
pub fn crew_door(crew: PublicKey) -> String {
    format!("nekoyobu equipe {crew}")
}

/// Onde fica o que esta chave escreve para todos lerem.
pub fn board_of(key: PublicKey) -> String {
    hex(digest(&SHA256, &[BOARD, &key.0].concat()).as_ref())
}

/// O que o dono assina. Leva a prova de dono que ele já usa: copiada, só devolveria o lugar a ele mesmo.
pub fn statement(place: &str, owner: &str) -> Vec<u8> {
    format!("{CLAIM}\0{place}\0{owner}").into_bytes()
}

/// O pedido pelo lugar: a chave, e a assinatura de [`statement`], em hexadecimal.
pub fn claim(key: PublicKey, signature: &str) -> String {
    format!("{key}{signature}")
}

/// Este lugar é mesmo de quem assina.
pub fn is_owner(place: &str, owner: &str, claim: &str) -> bool {
    let check = || {
        let (key, signature) = claim.split_at_checked(64)?;
        let (key, signature) = (key.parse::<PublicKey>().ok()?, unhex(signature)?);
        let is_place = board_of(key) == place
            || room_of(&code(key))? == place
            || room_of(&crew_door(key))? == place;
        let words = statement(place, owner);
        let is_signed = UnparsedPublicKey::new(&ED25519, key.0).verify(&words, &signature).is_ok();
        Some(is_place && is_signed)
    };
    check().unwrap_or(false)
}

/// O resumo de uma conta, para pedir a certidão dela: não diz a quem não conhece a chave de quem é.
pub fn born_of(key: PublicKey) -> String {
    hex(digest(&SHA256, &[BORN, &key.0].concat()).as_ref())
}

/// O que o ponto de encontro assina: esta conta já existia nesta hora, em milésimos desde 1970.
pub fn birth(at: u64, born: &str) -> String {
    format!("{BIRTH}\0{at}\0{born}")
}

/// Desde quando uma conta existe, com a assinatura de um ponto de encontro. Ninguém a tira com data de antes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Birth {
    /// Milésimos desde 1970, no relógio do servidor.
    pub at: u64,
    pub signature: String,
}

impl Birth {
    /// É desta conta, e dos servidores com esta chave.
    pub fn is_of(&self, key: PublicKey, stamps: PublicKey) -> bool {
        let words = birth(self.at, &born_of(key));
        let server = UnparsedPublicKey::new(&ED25519, stamps.0);
        unhex(&self.signature).is_some_and(|it| server.verify(words.as_bytes(), &it).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    fn pair(seed: u8) -> (PublicKey, Ed25519KeyPair) {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[seed; 32]).unwrap();
        (PublicKey(pair.public_key().as_ref().try_into().unwrap()), pair)
    }

    #[test]
    fn a_place_belongs_to_the_key_it_comes_from() {
        let ((ana, hers), (eva, evil)) = (pair(1), pair(2));
        let owner = "ab".repeat(32);
        for place in
            [room_of(&code(ana)).unwrap(), room_of(&crew_door(ana)).unwrap(), board_of(ana)]
        {
            let words = statement(&place, &owner);
            let good = claim(ana, &hex(hers.sign(&words).as_ref()));
            assert!(is_owner(&place, &owner, &good));
            // Copiada, não serve a outra prova de dono, a outro lugar, nem a outra chave.
            assert!(!is_owner(&place, &"cd".repeat(32), &good));
            assert!(!is_owner(&board_of(eva), &owner, &good));
            assert!(!is_owner(&place, &owner, &claim(eva, &hex(evil.sign(&words).as_ref()))));
            assert!(!is_owner(&place, &owner, &claim(ana, &hex(evil.sign(&words).as_ref()))));
        }
        for junk in ["", "é", &"0".repeat(64), &"z".repeat(192)] {
            assert!(!is_owner(&board_of(ana), &owner, junk));
        }
    }

    #[test]
    fn a_birth_is_of_one_account_and_one_time() {
        let ((ana, _), (eva, _), (stamps, server)) = (pair(1), pair(2), pair(3));
        let signed = hex(server.sign(birth(5, &born_of(ana)).as_bytes()).as_ref());
        let it = Birth { at: 5, signature: signed };
        assert!(it.is_of(ana, stamps) && !it.is_of(eva, stamps) && !it.is_of(ana, eva));
        assert!(!Birth { at: 4, ..it }.is_of(ana, stamps));
        assert!(!Birth::default().is_of(ana, stamps));
    }

    /// Os mesmos números, feitos à parte para o da Cloudflare conferir os dele.
    #[test]
    fn words_inside_the_math_never_change() {
        let (ana, hers) = pair(1);
        let (place, owner) = (room_of(&code(ana)).unwrap(), "ab".repeat(32));
        assert!(place.starts_with("662779137cc2961e"));
        assert!(room_of(&crew_door(ana)).unwrap().starts_with("f824384d390b90b9"));
        assert!(board_of(ana).starts_with("560c880d315948cf"));
        assert!(born_of(ana).starts_with("c0ab1d2d49ac90d0"));
        let claim = claim(ana, &hex(hers.sign(&statement(&place, &owner)).as_ref()));
        assert!(claim[64..].starts_with("38608f70a26d8864"));
    }
}
