//! Um código de recuperação novo, para quem perdeu o antigo e ainda tem a conta aberta. Espera sete dias: os
//! outros computadores da conta ficam sabendo por quem viu o pedido, e qualquer um deles pode cancelar. Sem a
//! espera, quem copiasse a pasta ficaria com a conta.

use nekoyobu_network::{CHANGE_WAIT, Change, Pair, Roster};
use nekoyobu_storage::Links;
use serde::{Deserialize, Serialize};

use super::alerts::Topic;
use super::computers::{Computers, pair};
use super::{App, now};

const DAY: u64 = 24 * 60 * 60;

/// O que passa a valer depois da espera: a guardiã nova, trancada pelo código novo, e a lista dela.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Next {
    locked: String,
    roster: Roster,
}

/// Um pedido à espera, para a tela.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Waiting {
    pub days: u64,
    /// Pedido neste computador.
    pub is_mine: bool,
    /// Falta dizer se fui eu.
    pub is_doubtful: bool,
}

fn change_of(links: &Links) -> Option<Change> {
    serde_json::from_str(links.change.as_ref()?).ok()
}

/// O pedido que não foi cancelado.
pub fn waiting(links: &Links, now: u64) -> Option<Waiting> {
    let change = change_of(links).filter(|it| !it.is_cancel())?;
    let keeper = serde_json::from_str::<Roster>(&links.roster).ok()?.keeper;
    // Já é a que vale.
    if keeper == change.to {
        return None;
    }
    let left = (links.change_seen + CHANGE_WAIT).saturating_sub(now);
    let is_mine = links.next.is_some();
    let is_doubtful = !is_mine && links.change_ok != change.at;
    Some(Waiting { days: left.div_ceil(DAY), is_mine, is_doubtful })
}

/// Ele vai em todo crachá deste computador, até haver outro.
pub fn known(links: &Links) -> Option<Change> {
    change_of(links)
}

impl App {
    /// Com o código novo na mão: `keeper` é a guardiã nova, e `locked`, ela trancada por ele.
    pub(super) fn ask_keeper(&mut self, keeper: &str, locked: String) -> bool {
        let made = || {
            let links = self.computers.links.clone()?;
            let account = Pair::from_seed(self.seed?)?;
            let device = pair(&links.device)?;
            let new = pair(keeper)?;
            let old: Roster = serde_json::from_str(&links.roster).ok()?;
            let at = change_of(&links).map_or(0, |it| it.at + 1).max(now());
            let change = Change::new(&account, &device, (old.keeper, new.public()), at);
            let roster = Roster::new(&account, &new, old.version + 1, old.devices);
            let next = serde_json::to_string(&Next { locked, roster }).ok()?;
            let change = serde_json::to_string(&change).ok()?;
            Some(Links { change: Some(change), change_seen: now(), next: Some(next), ..links })
        };
        let links = made();
        links.is_some() && self.set_links(links)
    }

    /// Ninguém troca nada: o código de sempre continua.
    pub(super) fn refuse_keeper(&mut self) {
        let made = || {
            let links = self.computers.links.clone()?;
            let account = Pair::from_seed(self.seed?)?;
            let device = pair(&links.device)?;
            let old: Roster = serde_json::from_str(&links.roster).ok()?;
            let at = change_of(&links)?.at.saturating_add(1).max(now());
            let change = Change::new(&account, &device, (old.keeper, old.keeper), at);
            let change = serde_json::to_string(&change).ok()?;
            Some(Links { change: Some(change), change_seen: now(), next: None, ..links })
        };
        let links = made();
        if links.is_some() && self.set_links(links) {
            self.news = Topic::Done.tell(self.t().vault.stopped);
        }
    }

    /// Fui eu quem pediu, em outro computador.
    pub(super) fn trust_keeper(&mut self) {
        let links = self.computers.links.clone();
        let links = links.and_then(|links| {
            let at = change_of(&links)?.at;
            Some(Links { change_ok: at, ..links })
        });
        if links.is_some() {
            self.set_links(links);
        }
    }

    /// Alguém viu um pedido desta conta, ou uma desistência, que este computador não conhecia.
    pub(super) fn heard_change(&mut self, change: &Change) {
        let Some(links) = self.computers.links.clone() else { return };
        let account = self.identity.as_ref().map(|it| it.key());
        let roster = serde_json::from_str::<Roster>(&links.roster).ok();
        let is_good =
            account.zip(roster).is_some_and(|(account, roster)| change.is_for(account, &roster));
        let is_new = change_of(&links).is_none_or(|old| change.at > old.at);
        let Ok(text) = serde_json::to_string(change) else { return };
        if !is_good || !is_new {
            return;
        }
        let was_mine = links.next.is_some();
        let links =
            Links { change: Some(text), change_seen: now(), change_ok: 0, next: None, ..links };
        self.set_links(Some(links));
        if change.is_cancel() && was_mine {
            self.news = Topic::Trouble.tell(self.t().vault.stopped);
        }
        self.is_calling |= !change.is_cancel() && !self.focused;
    }

    /// Passada a espera, e um dia de folga para os relógios dos outros, o código novo toma o lugar.
    pub(super) fn follow_keeper(&mut self) {
        const LOOKS: std::time::Duration = std::time::Duration::from_secs(60);
        if self.keeper_seen.elapsed() < LOOKS {
            return;
        }
        self.keeper_seen = std::time::Instant::now();
        self.computers.look_again();
        self.adopt_keeper();
    }

    fn adopt_keeper(&mut self) {
        let Some(links) = &self.computers.links else { return };
        let Some(next) = &links.next else { return };
        let Some(wait) = waiting(links, now().saturating_sub(DAY)).filter(|it| it.days == 0) else {
            return;
        };
        let Ok(next) = serde_json::from_str::<Next>(next) else { return };
        if !wait.is_mine {
            return;
        }
        let Ok(roster) = serde_json::to_string(&next.roster) else { return };
        let links = links.clone();
        let links = Links { roster, locked: Some(next.locked), keeper: None, next: None, ..links };
        if self.set_links(Some(links)) {
            self.news = Topic::Done.tell(self.t().vault.changed);
        }
    }
}

impl Computers {
    /// Esta lista vem depois da minha, seja da mesma guardiã ou da que já esperou aqui.
    pub fn is_after(&self, roster: &Roster, mine: &Roster) -> bool {
        let is_ripe = |links: &Links| {
            let change = change_of(links).filter(|it| !it.is_cancel());
            change.is_some_and(|it| {
                it.to == roster.keeper && now() >= links.change_seen + CHANGE_WAIT
            })
        };
        let has_waited = self.links.as_ref().is_some_and(is_ripe);
        roster.replaces(mine) || (has_waited && roster.version > mine.version)
    }
}

#[cfg(test)]
mod tests {
    use nekoyobu_network::PublicKey;
    use nekoyobu_storage::Store;

    use super::super::recovery::RecoveryMessage;
    use super::super::tests::app;
    use super::*;

    /// Um computador com esta conta, na lista `links`.
    fn computer(name: &str, seed: [u8; 32], links: Links) -> (App, std::path::PathBuf) {
        let folder =
            std::env::temp_dir().join(format!("turma-guardia-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let mut app = app(name);
        app.store = Some(Store::at(&folder));
        let secret = PublicKey(seed).to_string();
        app.store.as_ref().unwrap().adopt(&secret).unwrap();
        let (identity, seed) = super::super::identity(app.store.as_ref()).unwrap();
        (app.identity, app.seed) = (Some(std::sync::Arc::new(identity)), Some(seed));
        assert!(app.set_links(Some(links)));
        (app, folder)
    }

    fn change(app: &App) -> Change {
        app.computers.linked().unwrap().change.clone().unwrap()
    }

    fn state(app: &App) -> Option<Waiting> {
        app.computers.shown.waiting
    }

    /// Quem perdeu o código pede outro, os outros computadores ficam sabendo, e só a espera o faz valer.
    #[test]
    fn a_new_code_waits_and_any_computer_can_refuse_it() {
        let seed = [61; 32];
        let first = Computers::default().first(seed, "aqui").unwrap();
        let open = Computers::default();
        // O código antigo, que se perdeu.
        let keeper = first.keeper.clone().unwrap();
        let both = {
            let mut one = open;
            one.links = Some(first);
            one.with(seed, ("outro", "aqui"), "").unwrap()
        };
        let lost = |links: Links| Links { keeper: None, locked: Some("AAAA".into()), ..links };
        let (mut main, one) = computer("principal", seed, lost(both.0));
        let (mut other, two) = computer("outro", seed, lost(both.1));
        let say = |app: &mut App, message| drop(app.recovery(message));
        let ask = |app: &mut App| {
            say(app, RecoveryMessage::Lost);
            let code = app.recovery.as_ref().unwrap().code.clone();
            say(app, RecoveryMessage::Check(true));
            say(app, RecoveryMessage::Repeat(code.clone()));
            say(app, RecoveryMessage::Keep);
            assert!(app.recovery.is_none());
            code
        };
        let code = ask(&mut main);
        let wait = state(&main).unwrap();
        assert!(wait.is_mine && !wait.is_doubtful && wait.days == 7);
        assert!(!main.computers.opens(&code), "ainda não vale");
        // O outro fica sabendo por quem viu, e pode desistir por todos.
        other.heard_change(&change(&main));
        assert!(state(&other).unwrap().is_doubtful);
        say(&mut other, RecoveryMessage::Refuse);
        assert!(state(&other).is_none() && change(&other).is_cancel());
        main.heard_change(&change(&other));
        assert!(state(&main).is_none() && main.news.is_some());
        // O pedido antigo, de volta, não vale mais que a desistência.
        let old = change(&main);
        let code = ask(&mut main);
        main.heard_change(&old);
        assert!(state(&main).is_some_and(|it| it.is_mine));
        other.heard_change(&change(&main));
        say(&mut other, RecoveryMessage::Trust);
        assert!(state(&other).is_some_and(|it| !it.is_doubtful));

        // Antes da hora, nada. Depois, o código novo abre a lista, e o antigo não serve para nada.
        main.adopt_keeper();
        assert!(!main.computers.opens(&code));
        let early = |app: &mut App, days: u64| {
            let links = app.computers.links.clone().unwrap();
            let seen = links.change_seen - days * DAY;
            assert!(app.set_links(Some(Links { change_seen: seen, ..links })));
        };
        early(&mut main, 8);
        main.adopt_keeper();
        assert!(main.computers.opens(&code) && !main.computers.opens("AAAA"));
        let mine = main.computers.linked().unwrap().roster.clone();
        assert!(state(&main).is_none() && mine.keeper.to_string() != keeper);
        // O outro continua na conta, e reconhece quem sai dela pela guardiã nova.
        assert!(!other.computers.is_out());
        let theirs = other.computers.linked().unwrap().roster.clone();
        assert!(!other.computers.is_after(&mine, &theirs));
        early(&mut other, 8);
        assert!(other.computers.is_after(&mine, &theirs));
        let key = other.computers.linked().unwrap().device.public();
        let alone = main.computers.without(seed, key, &code).unwrap();
        let alone: Roster = serde_json::from_str(&alone.roster).unwrap();
        other.heard_unlinked(&alone);
        assert!(other.computers.is_out());
        drop((main, other));
        let _ = (std::fs::remove_dir_all(one), std::fs::remove_dir_all(two));
    }
}
