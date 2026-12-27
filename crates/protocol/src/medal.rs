//! Insígnias: a de quem criou o programa e as das primeiras cinquenta pessoas.
//!
//! Cada uma é um bilhete assinado por uma chave que só quem criou o programa tem. Não dão nenhum poder
//! sobre salas, servidores ou conversas: só aparecem ao lado do nome. O bilhete não diz de quem é a
//! chave da pessoa, só um resumo dela: quem já a conhece confere, e mais ninguém descobre quem são.
//!
//! Não há lista central. Os programas contam uns aos outros as que conhecem, e para cada número vale o
//! bilhete mais novo. Tirar uma é fazer um bilhete sem ninguém.

use std::collections::BTreeMap;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::roster::{hex, is_signed};
use crate::who::PublicKey;

const TICKET: &[u8] = b"Nekoyobu insignia 1\0";
const HOLDER: &[u8] = b"Nekoyobu de quem e a insignia 1\0";

/// Só vale o que ela assina. A outra metade nunca sai do computador de quem criou o programa.
const KEY: &str = "1e7eecf4359e1f5167ed5f0341d5c8becbd45638e677e23ded9d5917e18a7069";

/// Qual é, e a de número quanto. Um programa antigo não sabe mostrar as que vierem depois dele, mas as
/// guarda e passa adiante.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct Award {
    pub kind: u8,
    pub number: u16,
}

impl Award {
    /// De um tipo que só tem uma.
    pub const fn only(kind: u8) -> Self {
        Self { kind, number: 0 }
    }
}

/// Um bilhete: esta insígnia é desta pessoa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Medal {
    #[serde(flatten)]
    award: Award,
    /// O resumo da chave da pessoa. Vazio, de ninguém.
    holder: String,
    /// Vale o mais novo de cada uma, em segundos desde 1970.
    at: u64,
    signature: String,
}

fn holder(key: PublicKey) -> String {
    hex(digest(&SHA256, &[HOLDER, &key.0].concat()).as_ref())
}

impl Medal {
    fn statement(award: Award, holder: &str, at: u64) -> Vec<u8> {
        let number = award.number.to_be_bytes();
        [TICKET, &[award.kind], &number, &at.to_be_bytes(), holder.as_bytes()].concat()
    }

    fn is_from(&self, key: PublicKey) -> bool {
        let statement = || Self::statement(self.award, &self.holder, self.at);
        matches!(self.holder.len(), 0 | 64) && is_signed(key, &statement(), &self.signature)
    }
}

/// Quem pode dar e tirar insígnias.
pub struct Mint(Ed25519KeyPair);

impl std::fmt::Debug for Mint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mint")
    }
}

impl Mint {
    /// A partir do arquivo da chave. `None` se ele não serve.
    pub fn read(file: &[u8]) -> Option<Self> {
        Ed25519KeyPair::from_pkcs8_maybe_unchecked(file).ok().map(Self)
    }

    pub fn random() -> Option<Self> {
        Ed25519KeyPair::generate().ok().map(Self)
    }

    pub fn public(&self) -> PublicKey {
        let mut key = [0; 32];
        key.copy_from_slice(self.0.public_key().as_ref());
        PublicKey(key)
    }
}

/// As que este programa conhece.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Medals {
    key: PublicKey,
    all: BTreeMap<Award, Medal>,
}

impl Default for Medals {
    fn default() -> Self {
        Self::under(KEY.parse().unwrap_or(PublicKey([0; 32])))
    }
}

impl Medals {
    /// Quantas cabem em um aviso.
    pub const AT_ONCE: usize = 200;

    /// As que valem com outra chave, para as provas.
    pub const fn under(key: PublicKey) -> Self {
        Self { key, all: BTreeMap::new() }
    }

    pub fn list(&self) -> Vec<Medal> {
        self.all.values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Fica com as que são novas e verdadeiras. Falso se nada mudou.
    pub fn learn(&mut self, others: Vec<Medal>) -> bool {
        let mut has_changed = false;
        for medal in others {
            let is_new = self.all.get(&medal.award).is_none_or(|old| medal.at > old.at);
            if is_new && medal.is_from(self.key) {
                self.all.insert(medal.award, medal);
                has_changed = true;
            }
        }
        has_changed
    }

    /// As insígnias desta pessoa, na ordem dos tipos.
    pub fn of(&self, key: PublicKey) -> Vec<Award> {
        if self.all.is_empty() {
            return Vec::new();
        }
        let holder = holder(key);
        self.all.values().filter(|medal| medal.holder == holder).map(|it| it.award).collect()
    }

    /// Esta chave é a que assina as que valem aqui.
    pub fn is_mint(&self, mint: &Mint) -> bool {
        mint.public() == self.key
    }

    fn sign(&mut self, mint: &Mint, award: Award, holder: String, now: u64) -> bool {
        // Com o relógio atrasado, ela ainda precisa valer no lugar da anterior.
        let at = self.all.get(&award).map_or(now, |old| now.max(old.at + 1));
        let statement = Medal::statement(award, &holder, at);
        let signature = hex(mint.0.sign(&statement).as_ref());
        self.learn(vec![Medal { award, holder, at, signature }])
    }

    /// Dá a primeira livre deste tipo, de 1 até `most`. `None` se a pessoa já tem uma dele, ou se
    /// acabaram.
    pub fn give(
        &mut self,
        mint: &Mint,
        key: PublicKey,
        (kind, most): (u8, u16),
        now: u64,
    ) -> Option<Award> {
        if self.of(key).iter().any(|award| award.kind == kind) {
            return None;
        }
        let is_free = |award: &Award| self.all.get(award).is_none_or(|it| it.holder.is_empty());
        let mut all = (1..=most).map(|number| Award { kind, number });
        let award = all.find(is_free)?;
        self.sign(mint, award, holder(key), now).then_some(award)
    }

    /// A única deste tipo passa a ser desta pessoa.
    pub fn assign(&mut self, mint: &Mint, key: PublicKey, kind: u8, now: u64) -> bool {
        self.sign(mint, Award::only(kind), holder(key), now)
    }

    /// Volta a ficar livre. Falso se a pessoa não a tinha.
    pub fn take(&mut self, mint: &Mint, key: PublicKey, award: Award, now: u64) -> bool {
        self.of(key).contains(&award) && self.sign(mint, award, String::new(), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: PublicKey = PublicKey([1; 32]);
    const LEO: PublicKey = PublicKey([2; 32]);

    /// Cinquenta de um tipo.
    const FIRST: (u8, u16) = (1, 50);

    const fn first(number: u16) -> Award {
        Award { kind: FIRST.0, number }
    }

    #[test]
    fn only_the_right_key_gives_a_medal() {
        let (mint, thief) = (Mint::random().unwrap(), Mint::random().unwrap());
        let mut all = Medals::under(mint.public());
        assert!(all.assign(&mint, ANA, 0, 10) && all.of(ANA) == [Award::only(0)]);
        assert_eq!(all.give(&mint, LEO, FIRST, 10), Some(first(1)));
        // Uma de cada para cada pessoa.
        assert_eq!(all.give(&mint, LEO, FIRST, 10), None);
        // De outro tipo, sim, e sem limite.
        assert_eq!(all.give(&mint, LEO, (2, u16::MAX), 10), Some(Award { kind: 2, number: 1 }));
        assert!(all.take(&mint, LEO, Award { kind: 2, number: 1 }, 11));
        // Quem não tem a chave não faz uma que os outros aceitem, nem mudando o programa.
        let mut false_ones = Medals::under(thief.public());
        assert!(false_ones.assign(&thief, LEO, 0, 99) && !all.is_mint(&thief));
        assert!(!all.learn(false_ones.list()));
        // Nem trocando o dono, qual é ou a data de uma verdadeira.
        let mut all_of = all.list().into_iter();
        let real = all_of.find(|medal| medal.award == first(1)).unwrap();
        for medal in [
            Medal { holder: holder(ANA), at: 50, ..real.clone() },
            Medal { award: Award::only(0), at: 50, ..real.clone() },
            Medal { award: first(2), ..real.clone() },
            Medal { at: 50, ..real },
        ] {
            assert!(!all.learn(vec![medal]));
        }
        // O bilhete não entrega a chave de ninguém.
        let told = serde_json::to_string(&all.list()).unwrap();
        assert!(!told.contains(&LEO.to_string()));
        // A chave de verdade tem o tamanho certo, e nada vale sem ela.
        assert_ne!(Medals::default().key, PublicKey([0; 32]));
        assert!(!Medals::default().learn(all.list()));
    }

    #[test]
    fn news_travel_and_the_newest_wins() {
        let mint = Mint::random().unwrap();
        let mut mine = Medals::under(mint.public());
        for index in 1..=50 {
            let key = PublicKey([index + 9; 32]);
            assert_eq!(mine.give(&mint, key, FIRST, 5), Some(first(index.into())));
        }
        assert_eq!(mine.give(&mint, LEO, FIRST, 5), None, "acabaram");
        let mut theirs = Medals::under(mint.public());
        assert!(theirs.learn(mine.list()) && !theirs.learn(mine.list()) && theirs == mine);
        // Tirada, volta a ficar livre, e uma lista velha não a traz de volta.
        let (old, third) = (mine.list(), PublicKey([12; 32]));
        assert!(!mine.take(&mint, third, first(4), 1), "essa é de outra pessoa");
        assert!(mine.take(&mint, third, first(3), 1) && mine.of(third).is_empty());
        assert!(!mine.learn(old) && theirs.of(third) == [first(3)]);
        assert!(theirs.learn(mine.list()) && theirs.of(third).is_empty());
        assert_eq!(mine.give(&mint, LEO, FIRST, 1), Some(first(3)));
        assert!(theirs.learn(mine.list()) && theirs.of(LEO) == [first(3)]);
    }

    /// Uma que só existirá em outra versão passa por esta sem se perder, e cabe em um aviso.
    #[test]
    fn future_medals_pass_through() {
        let mint = Mint::random().unwrap();
        let mut mine = Medals::under(mint.public());
        for number in 0..Medals::AT_ONCE as u16 {
            assert!(mine.sign(&mint, Award { kind: 9, number }, holder(LEO), u64::MAX / 2));
        }
        let told = crate::Control::Medals(mine.list()).encode();
        let Some(crate::Control::Medals(heard)) = crate::Control::decode(&told) else { panic!() };
        let mut theirs = Medals::under(mint.public());
        assert!(theirs.learn(heard) && theirs.of(LEO).len() == Medals::AT_ONCE);
    }
}
