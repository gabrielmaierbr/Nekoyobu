//! A Área perigosa do perfil: tirá-lo deste computador, e excluí-lo de vez depois de 45 dias.
//! As regras do pedido estão em [`nekoyobu_core::farewell`].

use std::time::{Duration, Instant};

use iced::Task;
use iced::widget::operation;
use nekoyobu_core::farewell::{self, Leaving};
use nekoyobu_core::same_list::farewell_page;
use nekoyobu_storage::{place, profiles};

use super::alerts::Topic;
use super::{App, Message, Stage, in_background, now};
use crate::ui::danger::FIELD;

/// De quanto em quanto se olha se chegou o dia, e quanto se espera pelos servidores de grupo.
const LOOKS: Duration = Duration::from_secs(60);
const PARTS: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum DangerMessage {
    Open,
    Close,
    Step(DangerStep),
    Typed(String),
    /// Apagar também o que escrevi nos servidores.
    Erases(bool),
    /// Pede a exclusão.
    Ask,
    /// Desiste dela, daqui ou do aviso.
    Cancel,
    /// Já vi o aviso.
    Hide,
    /// Tira o perfil deste computador, agora.
    RemoveHere,
    /// Um ponto de encontro confirmou que o dia chegou, ou não.
    Due(bool),
    /// Nada mais desta conta está nos pontos de encontro.
    Swept,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum DangerStep {
    #[default]
    Menu,
    Here,
    Delete,
}

/// A janela aberta.
#[derive(Debug, Clone, Default)]
pub struct Danger {
    pub step: DangerStep,
    pub typed: String,
    pub erases: bool,
    pub is_wrong: bool,
}

/// O dia chegou: saindo de tudo.
#[derive(Debug)]
pub struct Parting {
    since: Instant,
    leaving: Leaving,
    /// Só falta apagar o que há aqui.
    is_last: bool,
}

/// Quando olhar de novo.
#[derive(Debug, Default)]
pub struct Watch {
    next: Option<Instant>,
    is_asking: bool,
    /// Fechei o aviso. Ele volta quando o programa abrir.
    pub is_hidden: bool,
    /// Nos testes, não há quem assine a hora.
    #[cfg(test)]
    pub trusts_clock: bool,
}

impl App {
    /// O pedido que espera.
    pub(super) fn leaving(&self) -> Option<Leaving> {
        let me = self.identity.as_ref()?.key();
        farewell::leaving(self.computers.links.as_ref()?, me)
    }

    /// Sou dono de algum servidor: ele ficaria sem ninguém.
    fn owns_servers(&self) -> bool {
        use nekoyobu_hub::{Phase, Role};
        let mut all = self.hubs.lives.iter();
        all.any(|it| it.state.phase == Phase::Open && it.state.role == Role::Owner)
    }

    pub(super) fn danger(&mut self, message: DangerMessage) -> Task<Message> {
        let in_call = !matches!(self.stage, Stage::Home);
        match message {
            DangerMessage::Open => self.danger = Some(Danger::default()),
            DangerMessage::Close => self.danger = None,
            DangerMessage::Step(step) => {
                self.danger = Some(Danger { step, ..Danger::default() });
                return operation::focus(FIELD);
            }
            DangerMessage::Typed(typed) => {
                if let Some(danger) = &mut self.danger {
                    (danger.typed, danger.is_wrong) = (typed, false);
                }
            }
            DangerMessage::Erases(on) => {
                if let Some(danger) = &mut self.danger {
                    danger.erases = on;
                }
            }
            DangerMessage::Ask => {
                let Some((danger, seed)) = self.danger.as_mut().zip(self.seed) else {
                    return Task::none();
                };
                let links = self.computers.links.as_ref();
                let asked =
                    links.and_then(|it| farewell::ask(it, seed, &danger.typed, danger.erases));
                if asked.is_none() {
                    danger.is_wrong = true;
                    return Task::none();
                }
                let done = self.set_links(asked);
                self.danger = None;
                self.farewell.is_hidden = true;
                let t = &self.t().danger;
                let words = if done { t.asked } else { t.failed };
                self.news = Topic::done(done).tell(words);
            }
            DangerMessage::Cancel => {
                let links = self.computers.links.as_ref().zip(self.seed);
                let links = links.and_then(|(links, seed)| farewell::cancel(links, seed));
                let done = self.parting.is_none() && links.is_some() && self.set_links(links);
                self.danger = None;
                let t = &self.t().danger;
                let words = if done { t.cancelled } else { t.failed };
                self.news = Topic::done(done).tell(words);
            }
            DangerMessage::Hide => self.farewell.is_hidden = true,
            DangerMessage::RemoveHere if in_call => {}
            DangerMessage::RemoveHere => {
                let words = self.t().danger.removed;
                return self.wipe_here(words);
            }
            DangerMessage::Due(has_passed) => {
                self.farewell.is_asking = false;
                let leaving = self.leaving().filter(|it| has_passed && it.due <= now());
                if let Some(leaving) = leaving.filter(|_| !in_call) {
                    self.danger = None;
                    self.news = Topic::Trouble.tell(self.t().danger.parting);
                    self.parting = Some(Parting { since: Instant::now(), leaving, is_last: false });
                }
            }
            DangerMessage::Swept => {
                if self.parting.take().is_some() {
                    let words = self.t().danger.gone;
                    return self.wipe_here(words);
                }
            }
        }
        Task::none()
    }

    pub(super) fn about_danger(&self) -> crate::ui::danger::About {
        let shown = &self.computers.shown;
        crate::ui::danger::About {
            leaving: self.leaving(),
            now: now(),
            has_others: self.computers.has_others(),
            can_unlink: shown.is_main,
            is_locked: shown.is_locked,
            owns: self.owns_servers(),
            in_call: !matches!(self.stage, Stage::Home),
        }
    }

    /// Outro dispositivo pediu, ou desistiu.
    pub(super) fn heard_farewell(&mut self, words: &str) {
        let me = self.identity.as_ref().map(|it| it.key());
        let both = self.computers.links.as_ref().zip(me);
        if let Some(links) = both.and_then(|(links, me)| farewell::hear(links, me, words)) {
            self.farewell.is_hidden = false;
            self.set_links(Some(links));
        }
    }

    /// No dia, o programa sai dos servidores, apaga o que há nos pontos de encontro e, por último, o que há aqui.
    pub(super) fn follow_farewell(&mut self) -> Task<Message> {
        if let Some(parting) = &self.parting {
            return if parting.is_last { Task::none() } else { self.part() };
        }
        let is_early = self.farewell.next.is_some_and(|next| Instant::now() < next);
        if self.farewell.is_asking || is_early || self.gate.is_some() {
            return Task::none();
        }
        self.farewell.next = Some(Instant::now() + LOOKS);
        let Some(Leaving { due, .. }) = self.leaving().filter(|it| it.due <= now()) else {
            return Task::none();
        };
        // No meio de uma chamada, espera ela acabar.
        if !matches!(self.stage, Stage::Home) {
            return Task::none();
        }
        #[cfg(test)]
        if self.farewell.trusts_clock {
            return self.danger(DangerMessage::Due(true));
        }
        self.farewell.is_asking = true;
        let servers = self.servers.clone();
        in_background(move || farewell::has_passed(&servers, due))
            .map(|done| Message::Danger(DangerMessage::Due(done == Some(true))))
    }

    fn part(&mut self) -> Task<Message> {
        let Some(Parting { since, leaving, .. }) = &self.parting else { return Task::none() };
        let (is_late, erases) = (since.elapsed() > PARTS, leaving.erases);
        while let Some(index) = self.hubs.lives.iter().position(super::hubs::Live::is_guest) {
            self.leave_hub(index, erases);
        }
        // Os que ainda estão ligando têm um tempo. Os meus continuam com quem os hospeda.
        let waits = |live: &super::hubs::Live| live.state.phase == nekoyobu_hub::Phase::Connecting;
        if !is_late && self.hubs.lives.iter().any(waits) {
            return Task::none();
        }
        if let Some(parting) = &mut self.parting {
            parting.is_last = true;
        }
        self.circle.talks.stop();
        drop(self.circle.close());
        let (servers, me) = (self.servers.clone(), self.identity.clone());
        let links = self.computers.links.clone();
        in_background(move || {
            if let Some((me, links)) = me.zip(links) {
                farewell::sweep(&servers, &me, &links, farewell_page(&links).as_deref());
            }
            // Dá tempo de a despedida sair para os servidores de grupo.
            std::thread::sleep(Duration::from_secs(3));
        })
        .map(|_| Message::Danger(DangerMessage::Swept))
    }

    /// Apaga deste computador tudo o que é do perfil aberto, e volta à escolha ou ao começo.
    fn wipe_here(&mut self, words: &'static str) -> Task<Message> {
        self.danger = None;
        // Os servidores que criei aqui continuam na pasta deles, com a chave que os abre.
        for index in (0..self.settings.servers.len()).rev() {
            self.drop_hub(index);
        }
        let folder = self.store.as_ref().and_then(nekoyobu_storage::Store::folder);
        self.circle.talks.stop();
        let left = self.leave_profile();
        let is_gone = folder.is_some_and(|folder| profiles::wipe(&folder).is_ok());
        let back = self.back_to_start();
        self.news = Topic::done(is_gone).tell(if is_gone { words } else { self.t().danger.failed });
        Task::batch([left, back])
    }

    /// Com outros perfis aqui, a escolha entre eles. Sem nenhum, o programa como na primeira vez.
    fn back_to_start(&mut self) -> Task<Message> {
        let Some(root) = place::root().filter(|_| !cfg!(test)) else { return Task::none() };
        if profiles::all(&root).len() > 1 {
            self.show_gate(&root);
            return Task::none();
        }
        self.enter_profile("")
    }
}

#[cfg(test)]
mod tests {
    use super::super::computers::tests::{place, someone};
    use super::super::tests::until;
    use super::*;
    use nekoyobu_core::devices;

    fn say(app: &mut App, message: DangerMessage) {
        drop(app.update(Message::Danger(message)));
    }

    /// Pede no computador, o outro fica sabendo e desiste. Pedido de novo, no dia some tudo daqui.
    #[test]
    fn a_profile_goes_after_the_wait_and_any_device_can_stop_it() {
        use super::super::carry::Luggage;
        use nekoyobu_storage::Store;
        let folders = ["um", "dois"].map(|it| place(&format!("adeus-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let seed = ana.seed.unwrap();
        let bare = ana.computers.first(seed, "aqui").unwrap();
        let (locked, code) = devices::lock(bare.keeper.as_ref().unwrap()).unwrap();
        assert!(ana.set_links(Some(devices::protect(bare, locked, &code))));
        let (mine, theirs) = ana.computers.with(seed, ("Outro", "aqui"), &code).unwrap();
        ana.set_links(Some(mine));
        let (file, key) = ana.luggage_with(Some(theirs), false).unwrap();
        let mut other = someone("Outra", &folders[1]);
        assert!(other.adopt(Luggage::open(&file, &key).unwrap()));
        // Com o código errado, nada.
        say(&mut ana, DangerMessage::Step(DangerStep::Delete));
        say(&mut ana, DangerMessage::Typed("AAAA-BBBB-CCCC-DDDD".into()));
        say(&mut ana, DangerMessage::Ask);
        assert!(ana.danger.as_ref().unwrap().is_wrong && ana.leaving().is_none());
        say(&mut ana, DangerMessage::Typed(code.clone()));
        say(&mut ana, DangerMessage::Ask);
        assert!(ana.danger.is_none() && ana.leaving().unwrap().days(now()) == farewell::DAYS);
        until([&mut ana, &mut other], "o outro saber", |_, other| other.leaving().is_some());
        // Ninguém some antes da hora, nem com o relógio aceito.
        for app in [&mut ana, &mut other] {
            app.farewell.trusts_clock = true;
            app.farewell.next = None;
            let _ = app.follow_farewell();
            assert!(app.parting.is_none());
        }
        say(&mut other, DangerMessage::Cancel);
        until([&mut ana, &mut other], "desistir", |ana, _| ana.leaving().is_none());

        // De novo, e o prazo passou.
        let links = ana.computers.links.clone().unwrap();
        let keeper = devices::pair(&devices::unlock(&links, &code).unwrap()).unwrap();
        let account = nekoyobu_network::Pair::from_seed(seed).unwrap();
        let old = now() - nekoyobu_network::FAREWELL_WAIT - 60;
        let asked = nekoyobu_network::Farewell::ask(&account, &keeper, old, true);
        let asked = serde_json::to_string(&asked).unwrap();
        // O que já se cancelou não volta por um pedido mais velho.
        ana.heard_farewell(&asked);
        assert!(ana.leaving().is_none());
        ana.set_links(Some(nekoyobu_storage::Links { farewell: Some(asked), ..links }));
        // O que é de outros perfis e dos servidores criados aqui não sai.
        for kept in ["Profiles/2/Settings", "Servers/Toca"] {
            std::fs::create_dir_all(folders[0].join(kept)).unwrap();
        }
        std::fs::create_dir_all(folders[0].join("Record")).unwrap();
        ana.farewell.next = None;
        let _ = ana.follow_farewell();
        assert!(ana.parting.is_some());
        let _ = ana.follow_farewell();
        assert!(ana.parting.as_ref().is_some_and(|it| it.is_last) && ana.circle.desk.is_none());
        say(&mut ana, DangerMessage::Swept);
        assert!(ana.seed != Some(seed) && ana.store.is_none());
        assert!(Store::at(&folders[0]).secret().is_none());
        assert!(!folders[0].join("Record").exists() && !folders[0].join("Settings").exists());
        assert!(folders[0].join("Profiles/2/Settings").is_dir());
        assert!(folders[0].join("Servers/Toca").is_dir());
        drop((ana, other));
        folders.iter().for_each(|it| std::fs::remove_dir_all(it).unwrap());
    }
}
