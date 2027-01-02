//! Uma cópia do perfil no ponto de encontro, para quem perder o computador.
//!
//! O endereço, a prova de dono e a chave saem do código de recuperação, que nunca passa por lá: o servidor
//! guarda algo que não sabe abrir nem de quem é. Quem tem o código tem o perfil, e por isso ele é sorteado,
//! com 80 bits, e nunca inventado pela pessoa.

use std::io::{self, ErrorKind, Read, Write};

use aws_lc_rs::aead::{Aad, CHACHA20_POLY1305, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use aws_lc_rs::digest::{SHA256, digest};
use flate2::Compression;
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;

use crate::friends::{hex, unhex};
use crate::luggage::plain;
use crate::meeting::{keep_at, kept_at};

const ROOT: &[u8] = b"Nekoyobu cofre 1\0";
const PLACE: &[u8] = b"Nekoyobu cofre lugar 1\0";
const OWNER: &[u8] = b"Nekoyobu cofre dono 1\0";
const KEY: &[u8] = b"Nekoyobu cofre chave 1\0";
/// Muito acima de qualquer perfil sem as fotos animadas. Um conteúdo aberto além disto é recusado.
const MOST_OPEN: u64 = 8 * 1024 * 1024;
/// O que cabe no servidor, já cifrado.
const MOST: usize = 256 * 1024;

/// O que sai do código. Com isto se renova a cópia sem pedir o código de novo, e não se volta a ele.
#[derive(Clone, PartialEq, Eq)]
pub struct Vault([u8; 32]);

impl std::fmt::Debug for Vault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Vault")
    }
}

/// O que se achou com um código.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// O perfil.
    Here(Vec<u8>),
    /// Os servidores responderam, e não há nenhum com este código.
    Nothing,
    /// Algum não respondeu, e os outros não o têm.
    Unreachable,
}

fn part(mark: &[u8], secret: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out.copy_from_slice(digest(&SHA256, &[mark, secret].concat()).as_ref());
    out
}

impl Vault {
    /// `None` se não é um código inteiro.
    pub fn of(code: &str) -> Option<Self> {
        let code = plain(code);
        (code.len() == 16).then(|| Self(part(ROOT, code.as_bytes())))
    }

    /// Como fica salvo neste computador.
    pub fn saved(&self) -> String {
        hex(&self.0)
    }

    pub fn read(saved: &str) -> Option<Self> {
        Some(Self(unhex(saved)?.try_into().ok()?))
    }

    pub(crate) fn place(&self) -> String {
        hex(&part(PLACE, &self.0))
    }

    pub(crate) fn owner(&self) -> String {
        hex(&part(OWNER, &self.0))
    }

    fn key(&self) -> Option<LessSafeKey> {
        let key = UnboundKey::new(&CHACHA20_POLY1305, &part(KEY, &self.0)).ok()?;
        Some(LessSafeKey::new(key))
    }

    /// Comprime e cifra, com a hora na frente: entre duas cópias, vale a mais nova.
    fn close(&self, content: &[u8], at: u64) -> Option<Vec<u8>> {
        let mut packed = DeflateEncoder::new(at.to_be_bytes().to_vec(), Compression::best());
        packed.write_all(content).ok()?;
        let mut sealed = packed.finish().ok()?;
        let mut nonce = [0; NONCE_LEN];
        aws_lc_rs::rand::fill(&mut nonce).ok()?;
        let once = Nonce::assume_unique_for_key(nonce);
        self.key()?.seal_in_place_append_tag(once, Aad::from(KEY), &mut sealed).ok()?;
        Some([&nonce[..], &sealed].concat())
    }

    fn open(&self, sealed: &[u8]) -> Option<(u64, Vec<u8>)> {
        let (nonce, sealed) = sealed.split_first_chunk::<NONCE_LEN>()?;
        let mut sealed = sealed.to_vec();
        let once = Nonce::assume_unique_for_key(*nonce);
        let packed = self.key()?.open_in_place(once, Aad::from(KEY), &mut sealed).ok()?;
        let (at, packed) = packed.split_first_chunk::<8>()?;
        let mut content = Vec::new();
        DeflateDecoder::new(packed).take(MOST_OPEN).read_to_end(&mut content).ok()?;
        Some((u64::from_be_bytes(*at), content))
    }

    /// Fecha o primeiro destes que couber no servidor. `now` em segundos desde 1970.
    pub fn pack(&self, all: impl IntoIterator<Item = Vec<u8>>, now: u64) -> Option<Vec<u8>> {
        all.into_iter().filter_map(|it| self.close(&it, now)).find(|it| it.len() <= MOST)
    }

    /// Deixa a cópia em todos os servidores. Verdadeiro se algum ficou com ela.
    pub fn keep(&self, servers: &[String], sealed: &[u8]) -> bool {
        let (place, owner) = (self.place(), self.owner());
        let kept = |server: &&String| keep_at(server, &place, &owner, sealed).unwrap_or(false);
        servers.iter().filter(kept).count() > 0
    }

    /// Apaga a de todos. Falso se algum não respondeu: ali ela continua.
    pub fn forget(&self, servers: &[String]) -> bool {
        let (place, owner) = (self.place(), self.owner());
        let gone = |server: &String| match keep_at(server, &place, &owner, &[]) {
            Ok(done) => done,
            Err(error) => error.kind() == ErrorKind::NotFound,
        };
        servers.iter().filter(|server| !gone(server)).count() == 0
    }

    pub fn find(&self, servers: &[String]) -> Found {
        let place = self.place();
        let all: Vec<_> = servers.iter().map(|server| kept_at(server, &place)).collect();
        let is_whole = all.iter().all(|it| {
            it.as_ref().err().is_none_or(|error: &io::Error| error.kind() == ErrorKind::NotFound)
        });
        let newest = all.into_iter().flatten().filter_map(|it| self.open(&it));
        match newest.max_by_key(|(at, _)| *at) {
            Some((_, content)) => Found::Here(content),
            None if is_whole => Found::Nothing,
            None => Found::Unreachable,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pack;

    #[test]
    fn only_the_code_opens_the_copy() {
        let (_, code) = pack(b"x").unwrap();
        let vault = Vault::of(&code).unwrap();
        let typed = format!(" {} ", code.to_lowercase().replace('-', " "));
        assert_eq!(Vault::of(&typed).as_ref(), Some(&vault));
        assert_eq!(Vault::read(&vault.saved()).as_ref(), Some(&vault));
        assert!(Vault::of("").is_none() && Vault::of(&code[1..]).is_none());
        assert!(Vault::read("ab").is_none());
        let sealed = vault.pack([b"perfil".repeat(200)], 7).unwrap();
        assert_eq!(vault.open(&sealed).unwrap(), (7, b"perfil".repeat(200)));
        // Comprime, nunca sai igual, e nada do que o servidor vê diz o resto.
        assert!(sealed.len() < 200 && sealed != vault.pack([b"perfil".repeat(200)], 7).unwrap());
        let parts = [vault.place(), vault.owner(), vault.saved()];
        assert!(parts[0] != parts[1] && parts[1] != parts[2] && parts[0] != parts[2]);
        assert!(!format!("{vault:?}").contains(&vault.saved()));
        let other = Vault::of(&pack(b"x").unwrap().1).unwrap();
        assert!(other.open(&sealed).is_none() && vault.open(&sealed[1..]).is_none());
    }

    #[test]
    fn what_does_not_fit_gives_way_to_the_smaller_one() {
        let vault = Vault::of("AAAA-BBBB-CCCC-DDDD").unwrap();
        let mut noise = vec![0; MOST + 1];
        aws_lc_rs::rand::fill(&mut noise).unwrap();
        let sealed = vault.pack([noise.clone(), b"menor".to_vec()], 1).unwrap();
        assert_eq!(vault.open(&sealed).unwrap().1, b"menor");
        assert!(vault.pack([noise], 1).is_none());
    }

    /// Com outra palavra aqui, nenhuma cópia já deixada abriria.
    #[test]
    fn words_inside_the_math_never_change() {
        let vault = Vault::of("AAAA-BBBB-CCCC-DDDD").unwrap();
        let marks = [ROOT, PLACE, OWNER, KEY].concat();
        assert_eq!(hex(&part(b"", &marks))[..16], *"92ada75ee54157d5");
        assert_eq!(vault.place()[..16], *"396248d24a98bfa8");
    }
}
