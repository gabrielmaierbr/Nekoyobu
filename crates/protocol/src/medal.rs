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

use std::collections::{BTreeMap, BTreeSet};
use std::ops::RangeInclusive;

use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use serde::{Deserialize, Serialize};

use crate::crew::{Ban, BanReason, Crew, Gavel, STAFF};
use crate::invite::group_letters;
use crate::roster::{Pair, hex, is_signed};
use crate::who::PublicKey;

const TICKET: &[u8] = b"Nekoyobu insignia 1\0";
const HOLDER: &[u8] = b"Nekoyobu de quem e a insignia 1\0";

const CHOICE: &[u8] = b"Nekoyobu insignias a mostra 1\0";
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
        Self { licenses: vec![license], ..Self::default() }
    }
}

impl Tidings {
    /// Vários avisos em um só.
    pub fn joined(all: Vec<Self>) -> Self {
        all.into_iter().fold(Self::default(), |mut one, more| {
            one.licenses.extend(more.licenses);
            one.medals.extend(more.medals);
            one.choices.extend(more.choices);
            one.crew = one.crew.or(more.crew);
            one.bans.extend(more.bans);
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
    /// Desde a 0.28.1.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    choices: Vec<Choice>,
    /// A equipe, e quem ela baniu. Desde a 0.38.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    crew: Option<Box<Crew>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    bans: Vec<Ban>,
}

/// O que a pessoa escolheu não mostrar das que tem. A insígnia continua sendo dela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Choice {
    holder: String,
    hides: Vec<u8>,
    at: u64,
    /// Da própria pessoa. Só quem já a conhece consegue conferir, e por isso a conferência fica para a
    /// hora de mostrar.
    signature: String,
}

impl Choice {
    /// Mais do que isto não é uma escolha de verdade.
    const MOST: usize = 64;

    fn statement(holder: &str, hides: &[u8], at: u64) -> Vec<u8> {
        [CHOICE, holder.as_bytes(), &at.to_be_bytes(), hides].concat()
    }

    fn is_from(&self, key: PublicKey) -> bool {
        is_signed(key, &Self::statement(&self.holder, &self.hides, self.at), &self.signature)
    }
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

    /// Em hexadecimal.
    pub fn sign(&self, statement: &[u8]) -> String {
        hex(self.key.sign(statement).as_ref())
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
    /// As que vêm com o programa. São para sempre: nem quem as deu as tira, nem passa a outra pessoa.
    fixed: BTreeSet<Award>,
    choices: BTreeMap<String, Choice>,
    crew: Option<Box<Crew>>,
    bans: BTreeMap<String, Ban>,
}

impl Default for Medals {
    fn default() -> Self {
        let mut medals = Self::under(MASTER.parse().unwrap_or(PublicKey([0; 32])));
        medals.learn(serde_json::from_str(BUILT_IN).unwrap_or_default());
        medals.fixed = medals.all.keys().copied().collect();
        medals
    }
}

impl Medals {
    /// Quantas cabem em um aviso, com folga.
    const AT_ONCE: usize = 120;
    const MOST_BANS: usize = 20_000;
    /// Decisões de um membro da equipe por dia. Uma chave roubada não bane todo mundo.
    pub const MOST_A_DAY: usize = 30;
    /// Relógios que não batem, em segundos.
    const CLOCKS: u64 = 24 * 60 * 60;

    /// As que valem com outra chave-mestra, para as provas.
    pub const fn under(master: PublicKey) -> Self {
        Self {
            master,
            licenses: BTreeMap::new(),
            all: BTreeMap::new(),
            fixed: BTreeSet::new(),
            choices: BTreeMap::new(),
            crew: None,
            bans: BTreeMap::new(),
        }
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
        let first = (!licenses.is_empty()).then(|| Tidings { licenses, ..Tidings::default() });
        let rest = medals.chunks(Self::AT_ONCE);
        let rest = rest.map(|some| Tidings { medals: some.to_vec(), ..Tidings::default() });
        let choices: Vec<_> = self.choices.values().cloned().collect();
        let chosen = choices.chunks(Self::AT_ONCE);
        let chosen = chosen.map(|some| Tidings { choices: some.to_vec(), ..Tidings::default() });
        // A equipe antes dos banimentos: sem a chave dela, eles não valeriam.
        let crew = self.crew.clone().map(|it| Tidings { crew: Some(it), ..Tidings::default() });
        let bans: Vec<_> = self.bans.values().cloned().collect();
        let banned = bans.chunks(Self::AT_ONCE);
        let banned = banned.map(|some| Tidings { bans: some.to_vec(), ..Tidings::default() });
        first.into_iter().chain(crew).chain(banned).chain(rest).chain(chosen).collect()
    }

    /// Só a equipe e os banimentos, com o que prova que valem: é o que um servidor de grupo precisa saber.
    pub fn justice(&self) -> Vec<Tidings> {
        let Some(crew) = &self.crew else { return Vec::new() };
        let license = self.licenses.get(&crew.by()).cloned().into_iter().collect();
        let first = Tidings { licenses: license, crew: Some(crew.clone()), ..Tidings::default() };
        let bans: Vec<_> = self.bans.values().cloned().collect();
        let bans = bans.chunks(Self::AT_ONCE);
        let bans = bans.map(|some| Tidings { bans: some.to_vec(), ..Tidings::default() });
        std::iter::once(first).chain(bans).collect()
    }

    /// Um resumo do que [`Self::justice`] diz: dois iguais sabem o mesmo.
    pub fn justice_mark(&self) -> String {
        let mut all = self.crew.as_ref().map_or(0, |crew| crew.at()).to_be_bytes().to_vec();
        for ban in self.bans.values() {
            all.extend(ban.holder().as_bytes());
            all.extend(ban.at.to_be_bytes());
        }
        hex(digest(&SHA256, &all).as_ref())
    }

    pub fn crew(&self) -> Option<&Crew> {
        self.crew.as_deref()
    }

    /// O banimento que vale agora para esta pessoa. `now` em segundos desde 1970.
    pub fn ban_of(&self, key: PublicKey, now: u64) -> Option<&Ban> {
        if self.bans.is_empty() { None } else { self.ban_of_id(&code(key), now) }
    }

    /// O mesmo, de quem só se tem o ID. Ninguém da equipe é banido por outro dela: antes, sai da equipe.
    pub fn ban_of_id(&self, id: &str, now: u64) -> Option<&Ban> {
        let holder = holder(id);
        let crew = self.crew.as_ref()?;
        if crew.locks.iter().any(|lock| lock.holder == holder) {
            return None;
        }
        let is_now = |ban: &&Ban| ban.at <= now.saturating_add(Self::CLOCKS) && ban.holds(now);
        self.bans.get(&holder).filter(is_now)
    }

    /// Quem é da equipe abre a chave dela: bane, até quando e por quê, ou volta atrás com `None`. Falso se `gavel` não é
    /// desta equipe, ou se quem o tem já decidiu demais hoje.
    pub fn judge(
        &mut self,
        gavel: &Gavel,
        id: &str,
        sentence: Option<(Option<u64>, BanReason)>,
        now: u64,
    ) -> bool {
        let holder = holder(id);
        let old = self.bans.get(&holder);
        let at = old.map_or(now, |old| now.max(old.at.saturating_add(1)));
        let words = sentence.or_else(|| old.map(|old| (old.until, old.why)));
        let Some(words) = words else { return false };
        let ban = Ban::new(gavel, holder, at, words, sentence.is_none());
        self.learn(Tidings { bans: vec![ban], ..Tidings::default() })
    }

    /// A chave da equipe trocou: assina de novo, com a nova, o que a de antes tinha decidido. Quem saiu dela não
    /// desfaz nem dá mais nada.
    pub fn form(&mut self, crew: Crew, key: &Pair, mint: &Mint) -> bool {
        let old = std::mem::take(&mut self.bans);
        if !self.learn(Tidings { crew: Some(Box::new(crew)), ..Tidings::default() }) {
            self.bans = old;
            return false;
        }
        let bans = old.into_values().map(|it| it.renewed(key, mint)).collect();
        self.learn(Tidings { bans, ..Tidings::default() });
        true
    }

    /// O resumo do ID, para a tranca da equipe.
    pub fn holder_of(id: &str) -> String {
        holder(id)
    }

    /// Os banimentos que não valem mais, e que ninguém mais precisa conhecer.
    pub fn forget_old(&mut self, now: u64) {
        self.bans.retain(|_, ban| !ban.is_forgotten(now));
    }

    /// Da equipe de agora, e de um membro dela ou de quem a formou.
    fn is_judged(&self, ban: &Ban) -> bool {
        let Some(crew) = self.crew.as_ref().filter(|crew| ban.is_from(crew.key())) else {
            return false;
        };
        let Some(by) = ban.signer() else { return false };
        // Um membro não data uma decisão de antes de a equipe existir: seria um jeito de passar do limite.
        (ban.at >= crew.at() && crew.signers().contains(&by)) || self.allows(by, STAFF)
    }

    /// Quem o assinou ainda não decidiu demais naquele dia.
    fn is_calm(&self, ban: &Ban) -> bool {
        let day = |it: &Ban| it.at / (24 * 60 * 60);
        let Some(by) = ban.named().filter(|by| !self.allows(*by, STAFF)) else { return true };
        let same = self.bans.values().filter(|it| it.named() == Some(by) && day(it) == day(ban));
        same.count() < Self::MOST_A_DAY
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
        if let Some(crew) = news.crew {
            let is_new = self.crew.as_ref().is_none_or(|old| crew.at() > old.at());
            if is_new && self.allows(crew.by(), STAFF) && crew.is_signed() {
                self.crew = Some(crew);
                let bans = std::mem::take(&mut self.bans);
                self.bans = bans.into_iter().filter(|(_, ban)| self.is_judged(ban)).collect();
                has_changed = true;
            }
        }
        // Quem a formou perdeu a licença: a equipe também não vale mais.
        if self.crew.as_ref().is_some_and(|crew| !self.allows(crew.by(), STAFF)) {
            (self.crew, self.bans) = (None, BTreeMap::new());
            has_changed = true;
        }
        for ban in news.bans {
            let old = self.bans.get(ban.holder());
            let has_room = old.is_some() || self.bans.len() < Self::MOST_BANS;
            if old.is_none_or(|old| ban.at > old.at)
                && has_room
                && self.is_judged(&ban)
                && self.is_calm(&ban)
            {
                self.bans.insert(ban.holder().to_owned(), ban);
                has_changed = true;
            }
        }
        for medal in news.medals {
            let is_new = self.all.get(&medal.award).is_none_or(|old| medal.at > old.at);
            let is_new = is_new && !self.fixed.contains(&medal.award);
            if is_new && self.allows(medal.by, medal.award.kind) && medal.is_signed() {
                self.all.insert(medal.award, medal);
                has_changed = true;
            }
        }
        for choice in news.choices {
            // Só de quem tem alguma: ninguém enche a lista dos outros à toa.
            let has_any = self.all.values().any(|medal| medal.holder == choice.holder);
            let is_new = self.choices.get(&choice.holder).is_none_or(|old| choice.at > old.at);
            if has_any && is_new && choice.hides.len() <= Choice::MOST {
                self.choices.insert(choice.holder.clone(), choice);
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

    /// As que esta pessoa quer mostrar.
    pub fn shown(&self, key: PublicKey) -> Vec<Award> {
        let (mut all, hides) = (self.of(key), self.hidden(key));
        all.retain(|award| !hides.contains(&award.kind));
        all
    }

    /// Os tipos que ela escolheu não mostrar.
    pub fn hidden(&self, key: PublicKey) -> &[u8] {
        let choice = self.choices.get(&holder(&code(key))).filter(|it| it.is_from(key));
        choice.map_or(&[], |it| &it.hides)
    }

    /// A minha escolha. `sign` assina com a minha chave. Falso se nada mudou.
    pub fn hide(
        &mut self,
        key: PublicKey,
        hides: Vec<u8>,
        now: u64,
        sign: impl FnOnce(&[u8]) -> Vec<u8>,
    ) -> bool {
        let holder = holder(&code(key));
        let at = self.choices.get(&holder).map_or(now, |old| now.max(old.at.saturating_add(1)));
        let signature = hex(&sign(&Choice::statement(&holder, &hides, at)));
        let choice = Choice { holder, hides, at, signature };
        self.learn(Tidings { choices: vec![choice], ..Tidings::default() })
    }

    /// Esta não se tira.
    pub fn is_fixed(&self, award: Award) -> bool {
        self.fixed.contains(&award)
    }

    /// O mesmo, de quem só se tem o ID. Ninguém da equipe é banido por outro dela: antes, sai da equipe.
    pub fn of_id(&self, id: &str) -> Vec<Award> {
        let holder = holder(id);
        self.all.values().filter(|medal| medal.holder == holder).map(|it| it.award).collect()
    }

    /// Só a deste tipo que esta pessoa tem, com o que prova que vale.
    pub fn told_to(&self, id: &str, kind: u8) -> Option<Tidings> {
        let holder = holder(id);
        let medal = self.all.values().find(|it| it.award.kind == kind && it.holder == holder)?;
        let license = self.licenses.get(&medal.by)?;
        let (licenses, medals) = (vec![license.clone()], vec![medal.clone()]);
        Some(Tidings { licenses, medals, ..Tidings::default() })
    }

    /// Todas as desta pessoa, uma por aviso, e o que ela escolheu não mostrar.
    pub fn told_of(&self, key: PublicKey) -> Vec<Tidings> {
        let id = code(key);
        let mut all: Vec<_> =
            self.of_id(&id).iter().filter_map(|it| self.told_to(&id, it.kind)).collect();
        let choice = self.choices.get(&holder(&id)).filter(|it| it.is_from(key));
        all.extend(choice.map(|it| Tidings { choices: vec![it.clone()], ..Tidings::default() }));
        all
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
        self.learn(Tidings { medals: vec![medal], ..Tidings::default() })
    }

    /// Dá a primeira livre deste tipo, entre estes números. `None` se a pessoa já tem uma dele, ou se
    /// acabaram.
    pub fn give(
        &mut self,
        mint: &Mint,
        id: &str,
        (kind, numbers): (u8, RangeInclusive<u16>),
        now: u64,
    ) -> Option<Award> {
        if self.of_id(id).iter().any(|award| award.kind == kind) {
            return None;
        }
        let is_free = |award: &Award| self.all.get(award).is_none_or(|it| it.holder.is_empty());
        let mut all = numbers.map(|number| Award { kind, number });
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

    /// O mesmo, sem saber de quem é, na notícia que se conta aos outros. `None` se a chave não pode, ou se
    /// ela é para sempre.
    pub fn free(&mut self, mint: &Mint, award: Award, now: u64) -> Option<Tidings> {
        let is_free = self.sign(mint, award, String::new(), now);
        let medal = self.all.get(&award).filter(|_| is_free)?.clone();
        Some(Tidings { medals: vec![medal], ..Tidings::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: &str = "AAAA-BBBB-CCCC";
    const LEO: &str = "DDDD-EEEE-FFFF";
    /// Cinquenta de um tipo.
    const FIRST: (u8, RangeInclusive<u16>) = (1, 1..=50);

    const fn first(number: u16) -> Award {
        Award { kind: FIRST.0, number }
    }

    /// Uma mestra, uma chave licenciada por ela para estes tipos, e quem só confia nessa mestra.
    fn mints(kinds: Option<Vec<u8>>) -> (Mint, Mint, Medals) {
        let (master, mint) = (Mint::random().unwrap(), Mint::random().unwrap());
        let mut medals = Medals::under(master.public());
        let license = License::new(&master, mint.public(), kinds, 1);
        assert!(medals.learn(License::into(license)));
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
        assert_eq!(all.give(&mint, LEO, (2, 1..=u16::MAX), 10), Some(Award { kind: 2, number: 1 }));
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
            assert!(!all.learn(Tidings { medals: vec![medal], ..Tidings::default() }));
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
        assert!(mine.learn(License::into(license)));
        assert!(mine.is_mint(&robot) && mine.give(&robot, LEO, FIRST, 5).is_some());
        assert!(!mine.assign(&robot, LEO, 0, 5) && mine.of_id(LEO) == [first(1)]);
        let mut theirs = Medals::under(master.public());
        assert!(tell(&mut theirs, &mine));
        // O ladrão dá uma a si mesmo, com data de um futuro distante.
        assert!(theirs.give(&robot, ANA, FIRST, u64::MAX / 2).is_some());
        // Quem criou o programa refaz as de verdade, e a mestra anula a chave.
        mine.renew(&creator, robot.public(), 6);
        let license = License::new(&master, robot.public(), Some(Vec::new()), 2);
        assert!(mine.learn(License::into(license)));
        assert!(mine.of_id(LEO) == [first(1)] && !mine.is_mint(&robot));
        assert!(tell(&mut theirs, &mine));
        assert!(theirs.of_id(LEO) == [first(1)] && theirs.of_id(ANA).is_empty());
        assert!(theirs.give(&robot, ANA, FIRST, 9).is_none());
        // A licença velha não volta.
        let old = License::new(&master, robot.public(), Some(vec![1]), 1);
        assert!(!theirs.learn(License::into(old)));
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

    /// Esconder não é perder: só some da vista, e só a própria pessoa escolhe.
    #[test]
    fn whoever_has_a_medal_chooses_if_it_shows() {
        let pair = || {
            let keys = Ed25519KeyPair::generate().unwrap();
            let mut key = [0; 32];
            key.copy_from_slice(keys.public_key().as_ref());
            (PublicKey(key), move |words: &[u8]| keys.sign(words).as_ref().to_vec())
        };
        let ((ana, sign), (_, forge)) = (pair(), pair());
        let (master, mint, mut mine) = mints(None);
        let id = code(ana);
        assert!(!mine.hide(ana, vec![1], 5, &sign), "sem nenhuma, não há o que esconder");
        assert!(mine.assign(&mint, &id, 0, 5) && mine.give(&mint, &id, FIRST, 5).is_some());
        assert!(mine.hide(ana, vec![1], 5, &sign));
        assert_eq!((mine.shown(ana), mine.of(ana).len()), (vec![Award::only(0)], 2));
        let mut theirs = Medals::under(master.public());
        assert!(tell(&mut theirs, &mine) && theirs.shown(ana) == [Award::only(0)]);
        // Outra pessoa não esconde as dela: a escolha falsa não vale para quem a conhece.
        assert!(theirs.hide(ana, vec![0, 1], 9, &forge));
        assert_eq!(theirs.shown(ana).len(), 2);
        // De volta à vista.
        assert!(mine.hide(ana, Vec::new(), 1, &sign) && mine.shown(ana).len() == 2);
    }

    /// Liberar um número não exige saber de quem é, e quem ouve a notícia o tem livre de novo.
    #[test]
    fn a_number_is_freed_without_knowing_whose_it_is() {
        let (master, mint, mut mine) = mints(None);
        assert_eq!(mine.give(&mint, ANA, FIRST, 5), Some(first(1)));
        let mut theirs = Medals::under(master.public());
        assert!(tell(&mut theirs, &mine) && theirs.of_id(ANA) == [first(1)]);
        // Outro computador, que não conhece ninguém, só com a chave.
        let mut tool = Medals::under(master.public());
        assert!(tell(&mut tool, &mine));
        tool.all.clear();
        let news = tool.free(&mint, first(1), 9).unwrap();
        assert!(theirs.learn(news) && theirs.of_id(ANA).is_empty());
        assert_eq!(theirs.give(&mint, LEO, FIRST, 10), Some(first(1)));
        let (_, stranger, _) = mints(None);
        assert!(tool.free(&stranger, first(2), 9).is_none());
    }

    /// As que vêm com o programa são para sempre.
    #[test]
    fn the_built_in_ones_never_change_hands() {
        let mut medals = Medals::default();
        assert!(!medals.fixed.is_empty());
        let before = medals.clone();
        for (award, old) in &before.all {
            let newer = Medal { holder: String::new(), at: u64::MAX, ..old.clone() };
            assert!(medals.is_fixed(*award));
            assert!(!medals.learn(Tidings { medals: vec![newer], ..Tidings::default() }));
        }
        assert_eq!(medals, before);
    }

    /// Uma equipe formada por esta chave, sem ninguém para quem a trancar.
    fn crew(mint: &Mint, at: u64) -> (Crew, Gavel) {
        let gavel = Gavel { crew: Pair::random().unwrap(), mine: Pair::random().unwrap() };
        let none = PublicKey([0; 32]);
        (
            Crew::new(
                mint,
                at,
                (gavel.public(), none),
                (none, none),
                (String::new(), Vec::new()),
                vec![gavel.mine.public()],
            ),
            gavel,
        )
    }

    #[test]
    fn only_the_crew_bans_and_everyone_hears() {
        let (_, mint, mut mine) = mints(None);
        let (leo, eva) = (PublicKey([7; 32]), PublicKey([8; 32]));
        let (first, pair) = crew(&mint, 10);
        assert!(
            !mine.judge(&pair, &code(leo), Some((None, BanReason::Spam)), 20),
            "ainda não há equipe"
        );
        assert!(mine.form(first, &pair.crew, &mint));
        assert!(mine.judge(&pair, &code(leo), Some((None, BanReason::Threats)), 20));
        assert!(mine.judge(&pair, &code(eva), Some((Some(100), BanReason::Spam)), 20));
        // Chega a quem nunca ouviu falar deles, também só pelo que um servidor recebe.
        for news in [mine.tidings(), mine.justice()] {
            let mut theirs = Medals::under(mine.master);
            assert!(news.into_iter().fold(false, |all, it| theirs.learn(it) | all));
            let ban = theirs.ban_of(leo, 1 << 40).unwrap();
            assert!(ban.until.is_none() && ban.why == BanReason::Threats);
            assert!(theirs.ban_of(eva, 99).is_some() && theirs.ban_of(eva, 100).is_none());
            assert!(theirs.ban_of(PublicKey([9; 32]), 30).is_none());
        }
        // O aviso não entrega o ID de ninguém.
        assert!(!serde_json::to_string(&mine.tidings()).unwrap().contains(&code(leo)));
        // Com outra chave, ou mexido no caminho, não vale.
        let (_, thief) = crew(&mint, 99);
        assert!(!mine.judge(&thief, &code(PublicKey([9; 32])), Some((None, BanReason::Spam)), 30));
        assert!(!mine.judge(&thief, &code(leo), None, 30) && mine.ban_of(leo, 30).is_some());
        let real = mine.bans[&holder(&code(leo))].clone();
        for ban in [
            Ban { until: Some(21), at: 50, ..real.clone() },
            Ban { why: BanReason::Spam, ..real.clone() },
            Ban { at: 50, ..real },
        ] {
            assert!(!mine.learn(Tidings { bans: vec![ban], ..Tidings::default() }));
        }
        // A equipe volta atrás, e o aviso antigo, de volta, não bane de novo.
        let before = mine.justice();
        assert!(mine.judge(&pair, &code(leo), None, 40) && mine.ban_of(leo, 41).is_none());
        assert!(!before.into_iter().fold(false, |all, it| mine.learn(it) | all));
        assert!(mine.ban_of(leo, 41).is_none());
    }

    /// Quem sai da equipe não bane nem perdoa mais ninguém. O que ela decidiu continua.
    #[test]
    fn a_new_crew_keeps_what_the_old_one_decided() {
        let (master, mint, mut mine) = mints(None);
        let (leo, eva) = (PublicKey([7; 32]), PublicKey([8; 32]));
        let (first, old) = crew(&mint, 10);
        mine.form(first, &old.crew, &mint);
        mine.judge(&old, &code(leo), Some((None, BanReason::Illegal)), 20);
        let mut theirs = mine.clone();
        let (second, new) = crew(&mint, 30);
        assert!(mine.form(second, &new.crew, &mint) && tell(&mut theirs, &mine));
        assert!([&mine, &theirs].iter().all(|it| it.ban_of(leo, 50).is_some()));
        for all in [&mut mine, &mut theirs] {
            assert!(!all.judge(&old, &code(eva), Some((None, BanReason::Spam)), 60));
            assert!(!all.judge(&old, &code(leo), None, 60) && all.ban_of(leo, 61).is_some());
        }
        // Uma equipe de quem só dá outras insígnias não vale.
        let robot = Mint::random().unwrap();
        mine.learn(License::new(&master, robot.public(), Some(vec![1]), 1).into());
        assert!(
            !mine.form(crew(&robot, 90).0, &new.crew, &robot) && mine.ban_of(leo, 91).is_some()
        );
        // E anulada a chave de quem a formou, ela some, com tudo o que fez.
        assert!(mine.learn(License::new(&master, mint.public(), Some(Vec::new()), 9).into()));
        assert!(mine.crew().is_none() && mine.ban_of(leo, 91).is_none());
    }

    /// Com a chave de um membro roubada, só dá para decidir algumas vezes por dia, e nunca em nome de outro.
    #[test]
    fn a_stolen_hand_has_a_limit() {
        const DAY: u64 = 24 * 60 * 60;
        let (_, mint, mut mine) = mints(None);
        let (first, mut gavel) = crew(&mint, 10 * DAY);
        assert!(mine.form(first, &gavel.crew, &mint));
        let id = |it: u16| {
            let mut key = [9; 32];
            key[..2].copy_from_slice(&it.to_be_bytes());
            code(PublicKey(key))
        };
        let spam = Some((None, BanReason::Spam));
        let most = u16::try_from(Medals::MOST_A_DAY).unwrap();
        for it in 0..most {
            assert!(mine.judge(&gavel, &id(it), spam, 20 * DAY));
        }
        assert!(!mine.judge(&gavel, &id(most), spam, 20 * DAY + 5), "passou do limite");
        // Nem com a data de antes da equipe, nem com a de um dia que não chegou.
        assert!(!mine.judge(&gavel, &id(most), spam, 9 * DAY));
        assert!(mine.judge(&gavel, &id(most + 1), spam, 30 * DAY));
        assert!(mine.ban_of_id(&id(most + 1), 20 * DAY).is_none());
        assert!(mine.judge(&gavel, &id(most), spam, 21 * DAY), "no dia seguinte, de novo");
        // Quem só tem a chave da equipe não assina por ninguém.
        gavel.mine = Pair::random().unwrap();
        assert!(!mine.judge(&gavel, &id(most + 2), spam, 22 * DAY));
        // Um programa da 0.38.0 tira a assinatura ao passar adiante: espera pela inteira, e ela ainda serve.
        let whole = mine.justice();
        let mut theirs = Medals::under(mine.master);
        let cut = |news: &Tidings| {
            let mut it = serde_json::to_value(news).unwrap();
            for ban in it.get_mut("bans").and_then(|it| it.as_array_mut()).into_iter().flatten() {
                ban.as_object_mut().unwrap().remove("mark");
            }
            serde_json::from_value::<Tidings>(it).unwrap()
        };
        whole.iter().for_each(|news| _ = theirs.learn(cut(news)));
        assert!(theirs.crew().is_some() && theirs.ban_of_id(&id(0), 20 * DAY).is_none());
        whole.into_iter().for_each(|news| _ = theirs.learn(news));
        assert!(theirs.ban_of_id(&id(0), 20 * DAY).is_some());
        // Uma equipe nova não esbarra no limite ao renovar o que já se decidiu.
        let (second, next) = crew(&mint, 40 * DAY);
        assert!(mine.form(second, &next.crew, &mint));
        assert!((0..most).all(|it| mine.ban_of_id(&id(it), 41 * DAY).is_some()));
    }
}
