//! Insígnias: a de quem criou o programa, as das primeiras cinquenta pessoas e as que vierem.
//!
//! Cada uma é um bilhete assinado. Não dão nenhum poder sobre salas, servidores ou conversas: só
//! aparecem ao lado do nome. O bilhete não diz de quem é, só leva um resumo do ID: quem já o
//! conhece confere, e mais ninguém descobre quem são.
//!
//! Quem assina tem uma licença, com os tipos que pode dar. Quem dá as licenças é a chave-mestra, que
//! fica guardada fora do computador e não assina mais nada. Assim, uma chave roubada de quem as dá todos
//! os dias se anula com uma licença nova, sem trocar o programa de ninguém.
//!
//! Não há lista central. Os programas contam uns aos outros o que conhecem, e para cada insígnia vale o
//! bilhete mais novo. Tirar uma é fazer um bilhete sem ninguém.

use std::collections::BTreeMap;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::invite::group_letters;
use crate::roster::{hex, is_signed};
use crate::who::PublicKey;

const TICKET: &[u8] = b"Nekoyobu insignia 1\0";
const HOLDER: &[u8] = b"Nekoyobu de quem e a insignia 1\0";

const LICENSE: &[u8] = b"Nekoyobu licenca de insignias 1\0";

/// A chave-mestra. Só vale a licença que ela assina.
const MASTER: &str = "1953e392748b18356327f6b5d734420eb0e922c77257340725408761bf891ea9";
/// As licenças e as insígnias que já vêm com o programa. As outras chegam de quem as conhece.
const BUILT_IN: &str = include_str!("medals.json");

/// Esta chave pode dar estes tipos de insígnia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct License {
    key: PublicKey,
    /// `None` são todos, também os que ainda não existem. Vazio, nenhum: a chave não vale mais.
    kinds: Option<Vec<u8>>,
    /// Vale a mais nova de cada chave.
    at: u64,
    signature: String,
}

impl License {
    /// Só com a chave-mestra. Ver `examples/insignias.rs`.
    pub fn new(master: &Mint, key: PublicKey, kinds: Option<Vec<u8>>, at: u64) -> Self {
        let signature = hex(master.key.sign(&Self::statement(key, kinds.as_deref(), at)).as_ref());
        Self { key, kinds, at, signature }
    }

    fn statement(key: PublicKey, kinds: Option<&[u8]>, at: u64) -> Vec<u8> {
        let (is_every, kinds) = (u8::from(kinds.is_none()), kinds.unwrap_or_default());
        [LICENSE, &key.0, &at.to_be_bytes(), &[is_every], kinds].concat()
    }

    fn is_from(&self, master: PublicKey) -> bool {
        let statement = Self::statement(self.key, self.kinds.as_deref(), self.at);
        is_signed(master, &statement, &self.signature)
    }

    fn allows(&self, kind: u8) -> bool {
        self.kinds.as_ref().is_none_or(|kinds| kinds.contains(&kind))
    }
}

impl From<License> for Tidings {
    fn from(license: License) -> Self {
        Self { licenses: vec![license], medals: Vec::new() }
    }
}

impl Tidings {
    /// Vários avisos em um só.
    pub fn joined(all: Vec<Self>) -> Self {
        all.into_iter().fold(Self::default(), |mut one, more| {
            one.licenses.extend(more.licenses);
            one.medals.extend(more.medals);
            one
        })
    }
}

/// O que um programa conta a outro.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tidings {
    #[serde(default)]
    licenses: Vec<License>,
    #[serde(default)]
    medals: Vec<Medal>,
}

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
    /// O resumo do ID da pessoa. Vazio, de ninguém.
    holder: String,
    /// Vale o mais novo de cada uma, em segundos desde 1970.
    at: u64,
    /// Quem a deu.
    by: PublicKey,
    signature: String,
}

/// O ID de uma pessoa: 60 bits do resumo da chave, para ler em voz alta.
pub fn code(key: PublicKey) -> String {
    group_letters(digest(&SHA256, &key.0).as_ref(), 3)
}

/// Do ID, e não da chave: assim dá para dar uma a quem ainda não se conhece.
fn holder(id: &str) -> String {
    hex(digest(&SHA256, &[HOLDER, id.as_bytes()].concat()).as_ref())
}

impl Medal {
    fn statement(award: Award, holder: &str, at: u64) -> Vec<u8> {
        let number = award.number.to_be_bytes();
        [TICKET, &[award.kind], &number, &at.to_be_bytes(), holder.as_bytes()].concat()
    }

    fn is_signed(&self) -> bool {
        let statement = || Self::statement(self.award, &self.holder, self.at);
        matches!(self.holder.len(), 0 | 64) && is_signed(self.by, &statement(), &self.signature)
    }
}

/// Uma das chaves: a mestra, a de quem criou o programa ou a de quem as dá sozinho.
pub struct Mint {
    key: Ed25519KeyPair,
    /// De onde saem os outros segredos de quem a tem.
    root: Vec<u8>,
}

impl std::fmt::Debug for Mint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Mint")
    }
}

impl Mint {
    /// A partir do arquivo da chave. `None` se ele não serve.
    pub fn read(file: &[u8]) -> Option<Self> {
        let key = Ed25519KeyPair::from_pkcs8_maybe_unchecked(file).ok()?;
        Some(Self { key, root: digest(&SHA256, file).as_ref().to_vec() })
    }

    pub fn random() -> Option<Self> {
        let file = Ed25519KeyPair::generate().ok()?.to_pkcs8().ok()?;
        Self::read(file.as_ref())
    }

    pub fn public(&self) -> PublicKey {
        let mut key = [0; 32];
        key.copy_from_slice(self.key.public_key().as_ref());
        PublicKey(key)
    }

    /// Outro segredo, só para este fim, que só quem tem esta chave sabe calcular.
    pub fn derive(&self, purpose: &[u8]) -> [u8; 32] {
        let mut secret = [0; 32];
        secret.copy_from_slice(digest(&SHA256, &[purpose, &self.root].concat()).as_ref());
        secret
    }
}

/// As que este programa conhece, e quem pode dá-las.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Medals {
    master: PublicKey,
    licenses: BTreeMap<PublicKey, License>,
    all: BTreeMap<Award, Medal>,
}

impl Default for Medals {
    fn default() -> Self {
        let mut medals = Self::under(MASTER.parse().unwrap_or(PublicKey([0; 32])));
        medals.learn(serde_json::from_str(BUILT_IN).unwrap_or_default());
        medals
    }
}

impl Medals {
    /// Quantas cabem em um aviso, com folga.
    const AT_ONCE: usize = 120;

    /// As que valem com outra chave-mestra, para as provas.
    pub const fn under(master: PublicKey) -> Self {
        Self { master, licenses: BTreeMap::new(), all: BTreeMap::new() }
    }

    /// As que valem para quem só confia nesta chave, que pode dar todas. Para as provas.
    pub fn trusting(mint: &Mint) -> Self {
        let mut medals = Self::under(mint.public());
        medals.learn(License::new(mint, mint.public(), None, 1).into());
        medals
    }

    /// Tudo o que conheço, em avisos que cabem na rede. As licenças vão primeiro: sem elas, as insígnias
    /// não valeriam.
    pub fn tidings(&self) -> Vec<Tidings> {
        let licenses: Vec<_> = self.licenses.values().cloned().collect();
        let medals: Vec<_> = self.all.values().cloned().collect();
        let first = (!licenses.is_empty()).then(|| Tidings { licenses, medals: Vec::new() });
        let rest = medals.chunks(Self::AT_ONCE);
        let rest = rest.map(|some| Tidings { licenses: Vec::new(), medals: some.to_vec() });
        first.into_iter().chain(rest).collect()
    }

    fn allows(&self, by: PublicKey, kind: u8) -> bool {
        self.licenses.get(&by).is_some_and(|license| license.allows(kind))
    }

    /// Fica com o que é novo e verdadeiro. Falso se nada mudou.
    pub fn learn(&mut self, news: Tidings) -> bool {
        let mut has_changed = false;
        for license in news.licenses {
            let is_new = self.licenses.get(&license.key).is_none_or(|old| license.at > old.at);
            if is_new && license.is_from(self.master) {
                self.licenses.insert(license.key, license);
                has_changed = true;
            }
        }
        if has_changed {
            // O que uma chave que não vale mais tinha dado também deixa de valer.
            let licenses = &self.licenses;
            self.all.retain(|award, medal| {
                licenses.get(&medal.by).is_some_and(|license| license.allows(award.kind))
            });
        }
        for medal in news.medals {
            let is_new = self.all.get(&medal.award).is_none_or(|old| medal.at > old.at);
            if is_new && self.allows(medal.by, medal.award.kind) && medal.is_signed() {
                self.all.insert(medal.award, medal);
                has_changed = true;
            }
        }
        has_changed
    }

    /// Aprende tudo o que `other` sabe.
    pub fn join(&mut self, other: &Self) -> bool {
        other.tidings().into_iter().fold(false, |changed, news| self.learn(news) | changed)
    }

    /// As insígnias desta pessoa, na ordem dos tipos.
    pub fn of(&self, key: PublicKey) -> Vec<Award> {
        if self.all.is_empty() { Vec::new() } else { self.of_id(&code(key)) }
    }

    /// O mesmo, de quem só se tem o ID.
    pub fn of_id(&self, id: &str) -> Vec<Award> {
        let holder = holder(id);
        self.all.values().filter(|medal| medal.holder == holder).map(|it| it.award).collect()
    }

    /// Só a deste tipo que esta pessoa tem, com o que prova que vale.
    pub fn told_to(&self, id: &str, kind: u8) -> Option<Tidings> {
        let holder = holder(id);
        let medal = self.all.values().find(|it| it.award.kind == kind && it.holder == holder)?;
        let license = self.licenses.get(&medal.by)?;
        Some(Tidings { licenses: vec![license.clone()], medals: vec![medal.clone()] })
    }

    /// Quantas deste tipo têm dono.
    pub fn given(&self, kind: u8) -> usize {
        let all = self.all.values().filter(|medal| medal.award.kind == kind);
        all.filter(|medal| !medal.holder.is_empty()).count()
    }

    /// Esta chave tem licença para dar alguma.
    pub fn is_mint(&self, mint: &Mint) -> bool {
        let license = self.licenses.get(&mint.public());
        license.is_some_and(|it| it.kinds.as_ref().is_none_or(|kinds| !kinds.is_empty()))
    }

    /// Assina de novo, com esta chave, o que `from` deu. É o que se faz antes de anular uma chave
    /// roubada, para ninguém perder a insígnia que tinha de verdade.
    pub fn renew(&mut self, mint: &Mint, from: PublicKey, now: u64) {
        let theirs = self.all.values().filter(|medal| medal.by == from);
        let theirs: Vec<_> = theirs.map(|medal| (medal.award, medal.holder.clone())).collect();
        for (award, holder) in theirs {
            self.sign(mint, award, holder, now);
        }
    }

    fn sign(&mut self, mint: &Mint, award: Award, holder: String, now: u64) -> bool {
        // Com o relógio atrasado, ela ainda precisa valer no lugar da anterior.
        let at = self.all.get(&award).map_or(now, |old| now.max(old.at.saturating_add(1)));
        let statement = Medal::statement(award, &holder, at);
        let signature = hex(mint.key.sign(&statement).as_ref());
        let medal = Medal { award, holder, at, by: mint.public(), signature };
        self.learn(Tidings { licenses: Vec::new(), medals: vec![medal] })
    }

    /// Dá a primeira livre deste tipo, de 1 até `most`. `None` se a pessoa já tem uma dele, ou se
    /// acabaram.
    pub fn give(
        &mut self,
        mint: &Mint,
        id: &str,
        (kind, most): (u8, u16),
        now: u64,
    ) -> Option<Award> {
        if self.of_id(id).iter().any(|award| award.kind == kind) {
            return None;
        }
        let is_free = |award: &Award| self.all.get(award).is_none_or(|it| it.holder.is_empty());
        let mut all = (1..=most).map(|number| Award { kind, number });
        let award = all.find(is_free)?;
        self.sign(mint, award, holder(id), now).then_some(award)
    }

    /// A única deste tipo passa a ser desta pessoa.
    pub fn assign(&mut self, mint: &Mint, id: &str, kind: u8, now: u64) -> bool {
        self.sign(mint, Award::only(kind), holder(id), now)
    }

    /// Volta a ficar livre. Falso se a pessoa não a tinha.
    pub fn take(&mut self, mint: &Mint, id: &str, award: Award, now: u64) -> bool {
        self.of_id(id).contains(&award) && self.sign(mint, award, String::new(), now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: &str = "AAAA-BBBB-CCCC";
    const LEO: &str = "DDDD-EEEE-FFFF";
    /// Cinquenta de um tipo.
    const FIRST: (u8, u16) = (1, 50);

    const fn first(number: u16) -> Award {
        Award { kind: FIRST.0, number }
    }

    /// Uma mestra, uma chave licenciada por ela para estes tipos, e quem só confia nessa mestra.
    fn mints(kinds: Option<Vec<u8>>) -> (Mint, Mint, Medals) {
        let (master, mint) = (Mint::random().unwrap(), Mint::random().unwrap());
        let mut medals = Medals::under(master.public());
        let license = License::new(&master, mint.public(), kinds, 1);
        assert!(medals.learn(Tidings { licenses: vec![license], medals: Vec::new() }));
        (master, mint, medals)
    }

    fn tell(to: &mut Medals, from: &Medals) -> bool {
        from.tidings().into_iter().fold(false, |changed, news| to.learn(news) | changed)
    }

    #[test]
    fn only_a_licensed_key_gives_a_medal() {
        let (_, mint, mut all) = mints(None);
        assert!(all.assign(&mint, ANA, 0, 10) && all.of_id(ANA) == [Award::only(0)]);
        assert_eq!(all.give(&mint, LEO, FIRST, 10), Some(first(1)));
        // Uma de cada para cada pessoa.
        assert_eq!(all.give(&mint, LEO, FIRST, 10), None);
        // De outro tipo, sim, e sem limite.
        assert_eq!(all.give(&mint, LEO, (2, u16::MAX), 10), Some(Award { kind: 2, number: 1 }));
        assert!(all.take(&mint, LEO, Award { kind: 2, number: 1 }, 11));
        // Quem não tem licença não faz uma que os outros aceitem, nem mudando o programa, nem com a
        // licença de uma mestra inventada.
        let (_, thief, mut false_ones) = mints(None);
        assert!(false_ones.assign(&thief, LEO, 0, 99) && !all.is_mint(&thief));
        assert!(!tell(&mut all, &false_ones) && all.of_id(LEO) == [first(1)]);
        // Nem trocando o dono, qual é, a data ou quem deu uma verdadeira.
        let real = all.all[&first(1)].clone();
        for medal in [
            Medal { holder: holder(ANA), at: 50, ..real.clone() },
            Medal { award: Award::only(0), at: 50, ..real.clone() },
            Medal { award: first(2), ..real.clone() },
            Medal { by: thief.public(), at: 50, ..real.clone() },
            Medal { at: 50, ..real },
        ] {
            assert!(!all.learn(Tidings { licenses: Vec::new(), medals: vec![medal] }));
        }
        // O bilhete não entrega o ID de ninguém.
        let told = serde_json::to_string(&all.tidings()).unwrap();
        assert!(!told.contains(LEO));
    }

    /// Quem as dá sozinho só dá os tipos dele. Roubado, perde a licença, e ninguém perde a insígnia.
    #[test]
    fn a_stolen_key_is_undone_by_the_master() {
        let (master, creator, mut mine) = mints(None);
        let robot = Mint::random().unwrap();
        let license = License::new(&master, robot.public(), Some(vec![1, 3]), 1);
        assert!(mine.learn(Tidings { licenses: vec![license], medals: Vec::new() }));
        assert!(mine.is_mint(&robot) && mine.give(&robot, LEO, FIRST, 5).is_some());
        assert!(!mine.assign(&robot, LEO, 0, 5) && mine.of_id(LEO) == [first(1)]);
        let mut theirs = Medals::under(master.public());
        assert!(tell(&mut theirs, &mine));
        // O ladrão dá uma a si mesmo, com data de um futuro distante.
        assert!(theirs.give(&robot, ANA, FIRST, u64::MAX / 2).is_some());
        // Quem criou o programa refaz as de verdade, e a mestra anula a chave.
        mine.renew(&creator, robot.public(), 6);
        let license = License::new(&master, robot.public(), Some(Vec::new()), 2);
        assert!(mine.learn(Tidings { licenses: vec![license], medals: Vec::new() }));
        assert!(mine.of_id(LEO) == [first(1)] && !mine.is_mint(&robot));
        assert!(tell(&mut theirs, &mine));
        assert!(theirs.of_id(LEO) == [first(1)] && theirs.of_id(ANA).is_empty());
        assert!(theirs.give(&robot, ANA, FIRST, 9).is_none());
        // A licença velha não volta.
        let old = License::new(&master, robot.public(), Some(vec![1]), 1);
        assert!(!theirs.learn(Tidings { licenses: vec![old], medals: Vec::new() }));
    }

    #[test]
    fn news_travel_and_the_newest_wins() {
        let (master, mint, mut mine) = mints(None);
        for index in 1..=50 {
            let key = code(PublicKey([index + 9; 32]));
            assert_eq!(mine.give(&mint, &key, FIRST, 5), Some(first(index.into())));
        }
        assert_eq!(mine.give(&mint, LEO, FIRST, 5), None, "acabaram");
        let mut theirs = Medals::under(master.public());
        assert!(tell(&mut theirs, &mine) && !tell(&mut theirs, &mine) && theirs == mine);
        // Tirada, volta a ficar livre, e uma lista velha não a traz de volta.
        let (old, third) = (mine.clone(), code(PublicKey([12; 32])));
        assert!(!mine.take(&mint, &third, first(4), 1), "essa é de outra pessoa");
        assert!(mine.take(&mint, &third, first(3), 1) && mine.of_id(&third).is_empty());
        assert!(!tell(&mut mine, &old) && theirs.of_id(&third) == [first(3)]);
        assert!(tell(&mut theirs, &mine) && theirs.of_id(&third).is_empty());
        assert_eq!(mine.give(&mint, LEO, FIRST, 1), Some(first(3)));
        assert!(tell(&mut theirs, &mine) && theirs.of_id(LEO) == [first(3)]);
    }

    /// Uma que só existirá em outra versão passa por esta sem se perder, e cada aviso cabe na rede.
    #[test]
    fn future_medals_pass_through() {
        let (master, mint, mut mine) = mints(None);
        for number in 0..300 {
            assert!(mine.sign(&mint, Award { kind: 9, number }, holder(LEO), u64::MAX / 2));
        }
        let mut theirs = Medals::under(master.public());
        for news in mine.tidings() {
            let told = crate::Control::Medals(news).encode();
            assert!(told.len() < 60 * 1024, "{}", told.len());
            let Some(crate::Control::Medals(heard)) = crate::Control::decode(&told) else {
                panic!()
            };
            theirs.learn(heard);
        }
        assert_eq!(theirs.of_id(LEO).len(), 300);
    }

    /// O que vai no programa foi assinado pelas chaves de verdade.
    #[test]
    fn the_built_in_ones_are_real() {
        let medals = Medals::default();
        let built: Tidings = serde_json::from_str(BUILT_IN).unwrap();
        assert!(!built.licenses.is_empty() && medals.licenses.len() == built.licenses.len());
        assert!(!built.medals.is_empty() && medals.all.len() == built.medals.len());
    }
}
