//! Os computadores que podem usar uma conta.
//!
//! A conta é uma chave, e todos os computadores dela a têm. Por isso ela sozinha não basta para tirar
//! um deles: cada computador tem também a dele, e a lista das que valem é assinada pela conta e por
//! uma terceira, a guardiã, que só o computador principal tem. Quem vê a lista uma vez passa a exigir
//! que as próximas venham da mesma guardiã. Quem ficou de fora continua com a chave da conta, mas não
//! consegue fazer uma lista em que esteja.
//!
//! Quem perdeu o que abre a guardiã pode pedir outra. O pedido espera sete dias em quem o vê, contados por
//! ele mesmo, e nesse tempo os outros computadores da conta ficam sabendo e podem desistir por todos.

use aws_lc_rs::rand::fill;
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey};
use serde::{Deserialize, Serialize};

use crate::who::PublicKey;

const LIST: &[u8] = b"BandoLargo computadores 1\0";
const PROOF: &[u8] = b"BandoLargo este computador 1\0";
const CHANGE: &[u8] = b"Nekoyobu guardia nova 1\0";
const FAREWELL: &[u8] = b"Nekoyobu adeus 1\0";

/// Quanto um pedido de guardiã nova espera, em segundos.
pub const CHANGE_WAIT: u64 = 7 * 24 * 60 * 60;
/// Relógios que não batem.
const CLOCKS: u64 = 24 * 60 * 60;

pub(crate) fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || text.len() != 128 {
        return None;
    }
    (0..64).map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).ok()).collect()
}

pub(crate) fn is_signed(key: PublicKey, message: &[u8], signature: &str) -> bool {
    let verify = |it: Vec<u8>| UnparsedPublicKey::new(&ED25519, key.0).verify(message, &it).is_ok();
    unhex(signature).is_some_and(verify)
}

/// Um segredo e a chave que sai dele.
pub struct Pair {
    seed: [u8; 32],
    keys: Ed25519KeyPair,
}

impl std::fmt::Debug for Pair {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pair({})", self.public())
    }
}

impl Pair {
    pub fn random() -> Option<Self> {
        let mut seed = [0; 32];
        fill(&mut seed).ok()?;
        Self::from_seed(seed)
    }

    pub fn from_seed(seed: [u8; 32]) -> Option<Self> {
        Some(Self { seed, keys: Ed25519KeyPair::from_seed_unchecked(&seed).ok()? })
    }

    pub const fn seed(&self) -> [u8; 32] {
        self.seed
    }

    pub fn public(&self) -> PublicKey {
        let mut key = [0; 32];
        key.copy_from_slice(self.keys.public_key().as_ref());
        PublicKey(key)
    }

    /// Em hexadecimal.
    pub fn sign(&self, message: &[u8]) -> String {
        hex(self.keys.sign(message).as_ref())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Roster {
    /// Cresce a cada mudança. Vale a maior.
    pub version: u32,
    pub keeper: PublicKey,
    pub devices: Vec<PublicKey>,
    by_account: String,
    by_keeper: String,
    /// O pedido de guardiã nova que se conhece, e desde quando. É anotação de quem guarda a lista: não faz
    /// parte dela.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pending: Option<Box<Pending>>,
}

/// Um pedido para a lista passar a outra guardiã. Assinam a conta e um dos computadores dela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    /// Em segundos desde 1970. Vale o mais novo.
    pub at: u64,
    from: PublicKey,
    /// A mesma de antes: desistiram do pedido anterior.
    pub to: PublicKey,
    device: PublicKey,
    by_account: String,
    by_device: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pending {
    pub change: Change,
    /// Quando quem guarda a lista o viu pela primeira vez, no relógio dele.
    seen: u64,
}

impl Change {
    fn statement(at: u64, [from, to, device]: [PublicKey; 3]) -> Vec<u8> {
        [CHANGE, &at.to_be_bytes(), &from.0, &to.0, &device.0].concat()
    }

    pub fn new(account: &Pair, device: &Pair, (from, to): (PublicKey, PublicKey), at: u64) -> Self {
        let statement = Self::statement(at, [from, to, device.public()]);
        let (by_account, by_device) = (account.sign(&statement), device.sign(&statement));
        Self { at, from, to, device: device.public(), by_account, by_device }
    }

    pub fn is_cancel(&self) -> bool {
        self.from == self.to
    }

    /// É sobre esta lista, e de quem está nela.
    pub fn is_for(&self, account: PublicKey, roster: &Roster) -> bool {
        let statement = Self::statement(self.at, [self.from, self.to, self.device]);
        self.from == roster.keeper
            && roster.devices.contains(&self.device)
            && is_signed(account, &statement, &self.by_account)
            && is_signed(self.device, &statement, &self.by_device)
    }
}

impl Roster {
    pub const MOST: usize = 10;

    fn statement(version: u32, keeper: PublicKey, devices: &[PublicKey]) -> Vec<u8> {
        let mut all = [LIST, &version.to_be_bytes(), &keeper.0].concat();
        devices.iter().for_each(|device| all.extend(device.0));
        all
    }

    pub fn new(account: &Pair, keeper: &Pair, version: u32, devices: Vec<PublicKey>) -> Self {
        let statement = Self::statement(version, keeper.public(), &devices);
        Self {
            version,
            keeper: keeper.public(),
            devices,
            by_account: account.sign(&statement),
            by_keeper: keeper.sign(&statement),
            pending: None,
        }
    }

    /// Foi mesmo esta conta que a fez, com a guardiã que está nela.
    pub fn is_from(&self, account: PublicKey) -> bool {
        let statement = Self::statement(self.version, self.keeper, &self.devices);
        (1..=Self::MOST).contains(&self.devices.len())
            && is_signed(account, &statement, &self.by_account)
            && is_signed(self.keeper, &statement, &self.by_keeper)
    }

    /// Vale no lugar da que já se conhecia. As duas já foram conferidas.
    pub fn replaces(&self, old: &Self) -> bool {
        self.keeper == old.keeper && self.version > old.version
    }

    /// O pedido que se conhecia já esperou, e é este que ele traz.
    fn takes_over(&self, old: &Self, now: u64) -> bool {
        let is_ripe = |it: &Pending| {
            !it.change.is_cancel()
                && it.change.to == self.keeper
                && now >= it.seen.saturating_add(CHANGE_WAIT)
        };
        self.version > old.version && old.pending.as_deref().is_some_and(is_ripe)
    }

    /// O mesmo, com a anotação mais nova.
    fn knows_more(&self, old: &Self) -> bool {
        let at = |it: &Self| it.pending.as_ref().map(|it| it.change.at);
        (self.keeper, self.version) == (old.keeper, old.version) && at(self) > at(old)
    }

    /// Já conferida, vem depois da que se tinha.
    pub fn follows(&self, old: &Self, now: u64) -> bool {
        self.replaces(old) || self.takes_over(old, now) || self.knows_more(old)
    }
}

/// Quanto um pedido para excluir a conta espera, em segundos.
pub const FAREWELL_WAIT: u64 = 45 * 24 * 60 * 60;

/// Um pedido para excluir a conta, ou a desistência dele. Pedir precisa da guardiã, e por isso do código de
/// recuperação. Desistir, só de um dos computadores da lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Farewell {
    /// Em segundos desde 1970. Vale o mais novo.
    pub at: u64,
    /// Apaga também o que a pessoa escreveu nos servidores de grupo.
    pub erases: bool,
    is_cancel: bool,
    by: PublicKey,
    by_account: String,
    by_signer: String,
}

impl Farewell {
    fn statement(at: u64, erases: bool, is_cancel: bool, by: PublicKey) -> Vec<u8> {
        let flags = [u8::from(erases), u8::from(is_cancel)];
        [FAREWELL, &at.to_be_bytes()[..], &flags, &by.0].concat()
    }

    fn signed(account: &Pair, signer: &Pair, at: u64, erases: bool, is_cancel: bool) -> Self {
        let by = signer.public();
        let statement = Self::statement(at, erases, is_cancel, by);
        let (by_account, by_signer) = (account.sign(&statement), signer.sign(&statement));
        Self { at, erases, is_cancel, by, by_account, by_signer }
    }

    pub fn ask(account: &Pair, keeper: &Pair, at: u64, erases: bool) -> Self {
        Self::signed(account, keeper, at, erases, false)
    }

    pub fn cancel(account: &Pair, device: &Pair, at: u64) -> Self {
        Self::signed(account, device, at, false, true)
    }

    /// É desta conta, e de quem podia.
    pub fn is_for(&self, account: PublicKey, roster: &Roster) -> bool {
        let statement = Self::statement(self.at, self.erases, self.is_cancel, self.by);
        let can = if self.is_cancel {
            roster.devices.contains(&self.by)
        } else {
            roster.keeper == self.by
        };
        can && is_signed(account, &statement, &self.by_account)
            && is_signed(self.by, &statement, &self.by_signer)
    }

    /// Quando a conta some. `None` para uma desistência.
    pub fn due(&self) -> Option<u64> {
        (!self.is_cancel).then(|| self.at.saturating_add(FAREWELL_WAIT))
    }
}

/// O que um computador vinculado mostra: a lista, e a prova de que é um dos que estão nela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Badge {
    pub roster: Roster,
    pub device: PublicKey,
    /// Assina onde ela vale: esta conexão, ou este servidor.
    proof: String,
    /// Desde a 0.32.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    change: Option<Box<Change>>,
}

/// Este computador, vinculado a uma conta.
#[derive(Debug)]
pub struct Linked {
    pub device: Pair,
    pub roster: Roster,
    /// O último pedido de guardiã nova que se conhece, para contar a todos.
    pub change: Option<Change>,
}

impl Linked {
    /// `place` precisa ser só daquela conversa, para a prova não servir em outra.
    pub fn badge(&self, place: &[u8]) -> Badge {
        let proof = self.device.sign(&[PROOF, place].concat());
        let change = self.change.clone().map(Box::new);
        Badge { roster: self.roster.clone(), device: self.device.public(), proof, change }
    }
}

/// O que se conclui de alguém que provou ter a chave de uma conta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verdict {
    /// Pode ser quem diz: a conta não tem lista, ou este computador está nela.
    pub is_welcome: bool,
    /// A lista que vale agora, se houver.
    pub roster: Option<Roster>,
    /// Um pedido de guardiã nova, ou a desistência de um, que este computador da conta não mostrou
    /// conhecer.
    pub notice: Option<Change>,
}

/// `known` é a lista que já se conhecia desta conta.
pub fn judge(
    account: PublicKey,
    known: Option<&Roster>,
    badge: Option<&Badge>,
    place: &[u8],
    now: u64,
) -> Verdict {
    let badge = badge.filter(|badge| badge.roster.is_from(account));
    let shown = badge.map(|badge| &badge.roster);
    let newest = match (known, shown) {
        (Some(known), Some(shown)) if shown.replaces(known) || shown.takes_over(known, now) => {
            Some(shown)
        }
        (Some(known), _) => Some(known),
        (None, shown) => shown,
    };
    let is_welcome = newest.is_none_or(|roster| {
        badge.is_some_and(|badge| {
            roster.devices.contains(&badge.device)
                && is_signed(badge.device, &[PROOF, place].concat(), &badge.proof)
        })
    });
    let mut roster = newest.cloned();
    if newest != known
        && let Some(roster) = &mut roster
    {
        // O que veio escrito na lista de outra pessoa não vale: a anotação é minha.
        roster.pending = None;
    }
    let mut notice = None;
    if let (true, Some(roster), Some(badge)) = (is_welcome, &mut roster, badge) {
        let is_newer = |it: &&Change| {
            let old = roster.pending.as_ref().map(|it| it.change.at);
            old.is_none_or(|old| it.at > old)
                && it.at <= now.saturating_add(CLOCKS)
                && it.is_for(account, roster)
        };
        let shown = badge.change.as_deref();
        if let Some(change) = shown.filter(is_newer) {
            roster.pending = Some(Box::new(Pending { change: change.clone(), seen: now }));
        }
        let known = roster.pending.as_ref().map(|it| &it.change);
        notice = known.filter(|it| shown != Some(*it)).cloned();
    }
    Verdict { is_welcome, roster, notice }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Com outra palavra aqui, os computadores vinculados deixariam de valer.
    #[test]
    fn words_inside_the_math_never_change() {
        assert_eq!(brand::print(&[LIST, PROOF]), 0xa493_806f_d5a9_30a2);
        assert_eq!(CHANGE, b"Nekoyobu guardia nova 1\0");
        assert_eq!(FAREWELL, b"Nekoyobu adeus 1\0");
    }

    fn pairs<const N: usize>() -> [Pair; N] {
        [(); N].map(|()| Pair::random().unwrap())
    }

    #[test]
    fn who_was_unlinked_stays_out() {
        let [account, keeper, main, laptop] = pairs();
        let me = account.public();
        let all = |version, devices: &[&Pair]| {
            Roster::new(&account, &keeper, version, devices.iter().map(|it| it.public()).collect())
        };
        let (both, one) = (all(1, &[&main, &laptop]), all(2, &[&main]));
        let on_main = Linked { device: main, roster: one.clone(), change: None };
        let on_laptop = Linked { device: laptop, roster: both.clone(), change: None };
        let sees = |known: Option<&Roster>, linked: Option<&Linked>| {
            judge(me, known, linked.map(|it| it.badge(b"aqui")).as_ref(), b"aqui", 1)
        };
        // Sem lista nenhuma, tudo continua como sempre.
        assert_eq!(sees(None, None), Verdict { is_welcome: true, roster: None, notice: None });
        // Quem ainda não soube da mudança aceita os dois.
        assert!(
            sees(None, Some(&on_laptop)).is_welcome
                && sees(Some(&both), Some(&on_laptop)).is_welcome
        );
        // O principal traz a lista nova, e daí em diante o outro não passa, nem calando.
        assert_eq!(
            sees(Some(&both), Some(&on_main)),
            Verdict { is_welcome: true, roster: Some(one.clone()), notice: None }
        );
        for linked in [None, Some(&on_laptop)] {
            assert_eq!(
                sees(Some(&one), linked),
                Verdict { is_welcome: false, roster: Some(one.clone()), notice: None }
            );
        }
        // A prova só vale onde foi feita.
        let stolen = on_main.badge(b"outro lugar");
        assert!(!judge(me, Some(&one), Some(&stolen), b"aqui", 1).is_welcome);
    }

    #[test]
    fn the_account_key_alone_does_not_make_a_list() {
        let [account, keeper, main, thief, theirs] = pairs();
        let me = account.public();
        let mine = Roster::new(&account, &keeper, 1, vec![main.public()]);
        // Tem a chave da conta, e inventa uma guardiã.
        let forged = Roster::new(&account, &theirs, 99, vec![thief.public()]);
        assert!(forged.is_from(me) && !forged.replaces(&mine));
        let thief = Linked { device: thief, roster: forged, change: None };
        let verdict = judge(me, Some(&mine), Some(&thief.badge(b"x")), b"x", 1);
        assert_eq!(
            verdict,
            Verdict { is_welcome: false, roster: Some(mine.clone()), notice: None }
        );
        // Mexida, ou de outra conta, ela não vale nada.
        let mut changed = mine.clone();
        changed.devices.push(thief.device.public());
        assert!(!changed.is_from(me) && !mine.is_from(theirs.public()));
        let mut newer = mine.clone();
        newer.version += 1;
        assert!(!newer.is_from(me));
        // Vai e volta em JSON.
        let text = serde_json::to_string(&mine).unwrap();
        assert_eq!(serde_json::from_str::<Roster>(&text).unwrap(), mine);
    }

    /// Quem perdeu o código troca a guardiã depois de sete dias, contados por quem vê o pedido. Quem está
    /// na lista fica sabendo, e pode desistir por todos.
    #[test]
    fn a_new_keeper_waits_and_can_be_refused() {
        const DAY: u64 = 24 * 60 * 60;
        let [account, keeper, next, main, laptop, thief] = pairs();
        let me = account.public();
        let devices = vec![main.public(), laptop.public()];
        let old = Roster::new(&account, &keeper, 3, devices.clone());
        let new = Roster::new(&account, &next, 4, devices);
        let ask = |device: &Pair, to: PublicKey, at| {
            Change::new(&account, device, (keeper.public(), to), at)
        };
        let change = ask(&main, next.public(), 10);
        let see = |known: &Roster, device: &Pair, roster: &Roster, change: Option<&Change>, now| {
            let device = Pair::from_seed(device.seed()).unwrap();
            let linked = Linked { device, roster: roster.clone(), change: change.cloned() };
            judge(me, Some(known), Some(&linked.badge(b"x")), b"x", now)
        };
        // O pedido chega. A lista nova ainda não vale, e quem a mostra continua bem-vindo pela antiga.
        let first = see(&old, &main, &new, Some(&change), 100);
        let known = first.roster.unwrap();
        assert!(first.is_welcome && first.notice.is_none() && known.keeper == keeper.public());
        // O outro computador fica sabendo por quem viu.
        assert_eq!(see(&known, &laptop, &old, None, 200).notice, Some(change.clone()));
        // Um dia antes, ainda não. Pedir de novo não adianta nem atrasa.
        let early = see(&known, &main, &new, Some(&change), 100 + 6 * DAY).roster.unwrap();
        assert_eq!(early, known);
        let late = see(&early, &main, &new, Some(&change), 100 + 7 * DAY);
        assert!(late.is_welcome && late.roster.as_ref() == Some(&new));
        assert!(new.follows(&known, 100 + 7 * DAY) && !new.follows(&known, 100 + 6 * DAY));

        // Desistiram: não vale mais, nem se o pedido antigo voltar.
        let cancel = ask(&laptop, keeper.public(), 20);
        let stopped = see(&known, &laptop, &old, Some(&cancel), 300).roster.unwrap();
        assert!(
            stopped.follows(&known, 300) && stopped.pending.as_ref().unwrap().change.is_cancel()
        );
        let again = see(&stopped, &main, &new, Some(&change), 300 + 30 * DAY);
        assert_eq!((again.roster.as_ref(), again.notice), (Some(&stopped), Some(cancel)));
        // Uma lista feita com o código de sempre também desfaz o pedido.
        let mine = Roster::new(&account, &keeper, 5, vec![main.public()]);
        let kept = see(&known, &main, &mine, None, 300 + 30 * DAY).roster.unwrap();
        assert!(kept == mine && !new.follows(&kept, u64::MAX));

        // Sem estar na lista, sem o pedido, ou com ele inventado por outra conta, nada muda.
        let forged = ask(&thief, thief.public(), 30);
        let theirs = Roster::new(&account, &thief, 9, vec![thief.public()]);
        for change in [None, Some(&forged)] {
            let verdict = see(&old, &thief, &theirs, change, 100 + 30 * DAY);
            assert!(!verdict.is_welcome && verdict.roster.as_ref() == Some(&old));
        }
        let other = Change::new(&thief, &main, (keeper.public(), thief.public()), 40);
        assert_eq!(see(&old, &main, &old, Some(&other), 50).roster.as_ref(), Some(&old));
        // A anotação que alguém mandou escrita na própria lista não conta.
        let mut dressed = Roster::new(&account, &keeper, 4, vec![main.public()]);
        dressed.pending = Some(Box::new(Pending { change, seen: 0 }));
        assert!(see(&old, &main, &dressed, None, 60).roster.unwrap().pending.is_none());
    }
}
