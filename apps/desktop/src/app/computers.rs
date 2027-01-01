//! Os computadores que podem usar a minha conta, e as listas das contas dos outros.

use std::sync::Arc;

use iced::Task;
use nekoyobu_core::devices::{self, Heard, linked as read, unlock};
use nekoyobu_core::same_list::{Account, News, SameList};
use nekoyobu_core::{same_more, same_servers};
#[cfg(test)]
use nekoyobu_network::Pair;
use nekoyobu_network::{Linked, PublicKey, Roster, Rosters, clean_name};
use nekoyobu_storage::{Computer, KnownRoster, Links, SavedServer, Store};

use super::alerts::Topic;
use super::{App, Message, Stage, now};

/// Contas de que se guarda a lista. As mais antigas saem.
const MOST: usize = 300;

#[derive(Debug, Default)]
pub struct Computers {
    /// Como estão no arquivo, com os nomes. `None` enquanto não vinculei nenhum.
    pub links: Option<Links>,
    linked: Option<Arc<Linked>>,
    pub shown: Shown,
    /// Na ordem em que as conheci.
    known: Vec<(PublicKey, Roster)>,
    /// Outro computador meu atende os amigos agora.
    pub elsewhere: bool,
    /// A sala em que outro dispositivo meu fala agora.
    pub speaks: Option<String>,
    /// O que já contei aos outros sobre a minha voz.
    told: Option<String>,
    /// Esta conta não vale mais aqui.
    is_out: bool,
    pub list: SameList,
}

/// O que a tela mostra.
#[derive(Debug, Clone)]
pub struct Shown {
    /// O nome e a chave de cada um, a data e se é este.
    pub all: Vec<(PublicKey, Computer, bool)>,
    /// Este pode mudar a lista.
    pub is_main: bool,
    /// Quando vai poder, se ainda não pode.
    pub from: Option<u64>,
    /// Mudar a lista pede o código de recuperação.
    pub is_locked: bool,
    /// Um código novo à espera.
    pub waiting: Option<super::keeper::Waiting>,
}

impl App {
    /// Lê o que os outros computadores da conta deixaram, e deixa o que mudou aqui.
    pub(super) fn follow_notes(&mut self) {
        let Some(me) = &self.identity else { return };
        let computers = &mut self.computers;
        let links = computers.links.clone();
        // Outro pode atender os amigos agora: todos os que estão abertos cuidam da lista.
        let is_answering =
            computers.links.is_some() && !computers.is_out() && self.parting.is_none();
        let account = Account {
            me,
            blocked: &self.blocked,
            servers: &self.servers,
            medals: &self.portraits.medals,
            links: links.as_ref(),
            is_answering,
        };
        let news = computers.list.follow(&mut self.settings, &account);
        self.heard_list_news(news);
    }

    /// Outro dispositivo aberto mudou a lista agora.
    pub(super) fn heard_note(&mut self, page: Vec<u8>) {
        let Some(me) = &self.identity else { return };
        let links = self.computers.links.clone();
        let account = Account {
            me,
            blocked: &self.blocked,
            servers: &self.servers,
            medals: &self.portraits.medals,
            links: links.as_ref(),
            is_answering: true,
        };
        let news = self.computers.list.hear(&mut self.settings, &account, page);
        self.heard_list_news(news);
    }

    fn heard_list_news(&mut self, news: News) {
        if let Some(desk) = &self.circle.desk {
            news.pages.into_iter().for_each(|page| desk.note(page));
        }
        for code in &news.gone {
            self.circle.delivered.remove(code);
        }
        if let Some(order) = &news.order {
            self.arrange(order);
        }
        // Saí deste servidor em outro dispositivo.
        let is_out = |saved: &SavedServer| same_servers::leaves(saved, &news.leaves);
        while let Some(index) = self.settings.servers.iter().position(is_out) {
            let count = self.settings.servers.len();
            self.drop_hub(index);
            if self.settings.servers.len() == count {
                break;
            }
        }
        if news.has_people {
            self.show_blocked();
        }
        if news.has_rooms {
            // A pergunta era sobre a que estava naquele lugar.
            (self.forgetting, self.renaming) = (None, None);
        }
        let medals = news.medals.iter().filter_map(|text| serde_json::from_str(text).ok());
        medals.for_each(|medal| self.hear_news(medal));
        if let Some(words) = &news.devices {
            self.heard_devices(words);
        }
        if let Some(words) = &news.farewell {
            self.heard_farewell(words);
        }
        if news.is_new {
            // Um silenciado em outro dispositivo já não avisa aqui.
            self.follow_quiet();
            self.hubs.lives.resize_with(self.settings.servers.len(), Default::default);
            self.sync_friends();
            self.persist();
        }
    }
}

impl App {
    /// Outro dispositivo mudou a lista deles, ou trouxe a chave dela.
    fn heard_devices(&mut self, words: &str) {
        let me = self.identity.as_ref().map(|it| it.key());
        let both = self.computers.links.as_ref().zip(me);
        match both.and_then(|(links, me)| devices::hear(links, me, words)) {
            Some(Heard::New(links)) => _ = self.set_links(Some(*links)),
            Some(Heard::Out(roster)) => self.heard_unlinked(&roster),
            None => {}
        }
    }

    /// Põe os servidores nesta ordem, com tudo o que aponta para cada um.
    fn arrange(&mut self, order: &str) {
        for to in 0..self.settings.servers.len() {
            // Os de antes já estão no lugar: o próximo só pode vir de mais abaixo.
            let from = same_more::arranged(&self.settings.servers, order)[to];
            if from != to {
                self.move_hub(from, to);
            }
        }
    }
}

impl Default for Shown {
    fn default() -> Self {
        Self { all: Vec::new(), is_main: true, from: None, is_locked: false, waiting: None }
    }
}

/// O nome que o sistema dá a este computador.
fn this_name(usual: &str) -> String {
    let name = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/etc/hostname").ok()
    };
    let name = name.map(|name| clean_name(&name)).filter(|name| !name.is_empty());
    name.unwrap_or_else(|| usual.to_owned())
}

impl Computers {
    pub fn load(store: Option<&Store>, account: Option<PublicKey>) -> Self {
        let Some((store, account)) = store.zip(account) else { return Self::default() };
        let links = store.links();
        let linked = links.as_ref().and_then(|links| read(links, account));
        let known = store.rosters().into_iter().filter_map(|known| {
            let key = known.key.parse().ok()?;
            let roster: Roster = serde_json::from_str(&known.roster).ok()?;
            roster.is_from(key).then_some((key, roster))
        });
        let mut all = Self { known: known.collect(), ..Self::default() };
        all.set(links, linked);
        all
    }

    fn set(&mut self, links: Option<Links>, linked: Option<Arc<Linked>>) {
        self.links = links.filter(|_| linked.is_some());
        self.linked = linked;
        self.shown = self.show();
    }

    /// Toda conta tem a lista, desde a 0.24.0. Nos testes, sem onde a salvar.
    #[cfg(test)]
    pub fn begin(&mut self, account: [u8; 32]) {
        let links = self.first(account, "aqui").unwrap();
        // Já guardou o código: a chave da lista não fica aqui.
        let locked = links.keeper.clone();
        let links = Links { keeper: None, locked, ..links };
        let linked = read(&links, Pair::from_seed(account).unwrap().public());
        assert!(linked.is_some());
        self.set(Some(links), linked);
    }

    /// Outro computador da mesma conta, que o primeiro pôs na lista.
    #[cfg(test)]
    pub fn join(&mut self, first: &Self, account: [u8; 32]) {
        let links = first.links.clone().unwrap();
        let open = Self {
            links: Some(Links { keeper: links.locked.clone(), locked: None, ..links }),
            linked: first.linked.clone(),
            ..Self::default()
        };
        let (_, theirs) = open.with(account, ("outro", "aqui"), "").unwrap();
        let linked = read(&theirs, Pair::from_seed(account).unwrap().public());
        assert!(linked.is_some());
        self.set(Some(theirs), linked);
    }

    /// A pasta copiada para outro computador: o mesmo dispositivo, duas vezes.
    #[cfg(test)]
    pub fn copy_for_test(&mut self, first: &Self) {
        self.set(first.links.clone(), first.linked.clone());
    }

    /// Fica sabendo da lista em que outro dispositivo entrou.
    #[cfg(test)]
    pub fn follow_for_test(&mut self, other: &Self) {
        let device = Pair::from_seed(self.linked.as_ref().unwrap().device.seed()).unwrap();
        let roster = other.linked.as_ref().unwrap().roster.clone();
        self.linked = Some(Arc::new(Linked { device, roster, change: None }));
    }

    /// Os dias que faltam mudam com o tempo.
    pub(super) fn look_again(&mut self) {
        self.shown = self.show();
    }

    pub fn linked(&self) -> Option<Arc<Linked>> {
        self.linked.clone()
    }

    pub fn rosters(&self) -> Rosters {
        self.known.iter().cloned().collect()
    }

    /// Sem lista, qualquer um pode começar uma. Com ela, o que a começou e, depois de um tempo, os outros.
    fn is_main(&self) -> bool {
        self.links.as_ref().is_none_or(|links| devices::manages(links, now()))
    }

    /// Há outros dispositivos vinculados, e eles podem ficar abertos junto com este.
    pub fn has_others(&self) -> bool {
        self.linked.as_ref().is_some_and(|linked| linked.roster.devices.len() > 1)
    }

    pub const fn is_out(&self) -> bool {
        self.is_out
    }

    fn is_locked(&self) -> bool {
        self.links.as_ref().is_some_and(|links| links.keeper.is_none() && links.locked.is_some())
    }

    /// Este código deixa mudar a lista. Destrancada, qualquer um serve.
    pub fn opens(&self, code: &str) -> bool {
        self.links.as_ref().is_none_or(|links| unlock(links, code).is_some())
    }

    fn show(&self) -> Shown {
        let here = self.linked.as_ref().map(|linked| linked.device.public());
        let all = self.links.iter().flat_map(|links| &links.computers);
        let all = all.filter_map(|it| {
            let key = it.key.parse().ok()?;
            Some((key, it.clone(), Some(key) == here))
        });
        let waiting = self.links.as_ref().and_then(|it| super::keeper::waiting(it, now()));
        let (is_main, is_locked) = (self.is_main(), self.is_locked());
        let from = self.links.as_ref().and_then(devices::manages_from).filter(|_| !is_main);
        Shown { all: all.collect(), is_main, from, is_locked, waiting }
    }

    pub fn is_full(&self) -> bool {
        self.links.as_ref().is_some_and(|links| links.computers.len() >= Roster::MOST)
    }

    /// A primeira lista, só com este.
    pub fn first(&self, account: [u8; 32], here: &str) -> Option<Links> {
        devices::first(account, &this_name(here))
    }

    /// A lista com mais um computador: a que fica aqui, e a que vai para ele.
    pub fn with(
        &self,
        account: [u8; 32],
        (name, here): (&str, &str),
        code: &str,
    ) -> Option<(Links, Links)> {
        let mine = match &self.links {
            Some(links) => links.clone(),
            None => self.first(account, here)?,
        };
        devices::with(&mine, account, name, code)
    }

    /// A lista sem este. O que a muda não sai dela.
    pub fn without(&self, account: [u8; 32], key: PublicKey, code: &str) -> Option<Links> {
        devices::without(self.links.as_ref()?, account, key, code)
    }

    /// Só este, e com uma chave nova: quem copiou a dele também fica de fora.
    pub fn alone(&self, account: [u8; 32], here: &str, code: &str) -> Option<Links> {
        devices::alone(self.links.as_ref()?, account, &this_name(here), code)
    }
}

impl App {
    /// Conta aos meus outros dispositivos se estou em uma chamada.
    pub(super) fn follow_own_voice(&mut self) {
        let now = match &self.stage {
            Stage::Call(call) => Some(call.snapshot.room.clone()),
            _ => None,
        };
        if self.computers.told != now
            && let Some(desk) = &self.circle.desk
        {
            desk.speak(now.clone());
            self.computers.told = now;
        }
    }

    /// Quem conta aos outros é novo, e não sabe de nada.
    pub(super) fn forget_voices(&mut self) {
        (self.computers.speaks, self.computers.told) = (None, None);
    }

    /// Outro dispositivo meu entrou em uma chamada: a daqui acaba.
    pub(super) fn heard_speaks(&mut self, room: Option<String>) {
        let ends = room.is_some() && matches!(self.stage, Stage::Call(_));
        self.computers.speaks = room;
        if ends {
            self.close_call(false);
            self.news = Topic::Call.tell(self.t().hub.speaks_elsewhere);
        }
    }

    /// Passa a valer esta lista, e quem está ligado fica sabendo.
    pub(super) fn set_links(&mut self, links: Option<Links>) -> bool {
        let is_saved =
            self.store.as_ref().is_some_and(|store| store.save_links(links.as_ref()).is_ok());
        let account = self.identity.as_ref().map(|it| it.key());
        if !is_saved {
            return false;
        }
        let both = links.as_ref().zip(account);
        let linked = both.and_then(|(links, account)| read(links, account));
        self.computers.set(links, linked);
        self.computers.list.touch();
        self.tell_links();
        true
    }

    fn tell_links(&self) {
        let (linked, rosters) = (self.computers.linked(), self.computers.rosters());
        if let Some(desk) = &self.circle.desk {
            desk.set_links(linked.clone(), rosters.clone());
        }
        let friends = self.circle.lives.values().filter_map(|live| live.link.as_ref());
        friends.for_each(|(_, room)| room.set_links(linked.clone(), rosters.clone()));
        self.with_room(|room| room.set_links(linked.clone(), rosters.clone()));
        self.hubs.lives.iter().for_each(|live| live.set_linked(linked.clone()));
    }

    /// Alguém mostrou a lista da conta dele. Já veio conferida.
    pub(super) fn heard_list(&mut self, key: PublicKey, roster: Roster) {
        let known = &mut self.computers.known;
        match known.iter_mut().find(|(it, _)| *it == key) {
            Some((_, old)) if roster.follows(old, now()) => *old = roster,
            Some(_) => return,
            None => {
                known.push((key, roster));
                let over = known.len().saturating_sub(MOST);
                known.drain(..over);
            }
        }
        if let Some(store) = &self.store {
            let all = known.iter().filter_map(|(key, roster)| {
                Some(KnownRoster {
                    key: key.to_string(),
                    roster: serde_json::to_string(roster).ok()?,
                })
            });
            let _ = store.save_rosters(all.collect());
        }
        self.tell_links();
    }

    /// Mostraram uma lista da minha conta em que este computador não está. De um servidor, ela ainda
    /// não foi conferida.
    pub(super) fn heard_unlinked(&mut self, roster: &Roster) {
        let is_mine = self.identity.as_ref().is_some_and(|it| roster.is_from(it.key()));
        let is_out = self.computers.linked.as_ref().is_none_or(|linked| {
            self.computers.is_after(roster, &linked.roster)
                && !roster.devices.contains(&linked.device.public())
        });
        self.computers.is_out |= is_mine && is_out;
    }

    /// Fecha a conta que não vale mais aqui, e diz por quê.
    pub(super) fn follow_unlinked(&mut self) -> Task<Message> {
        if !self.computers.is_out {
            return Task::none();
        }
        if let Some(store) = &self.store {
            let _ = store.set_unlinked();
        }
        let left = self.leave_profile();
        self.show_unlinked();
        left
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::{HubMessage, HubPage};
    use crate::chat::{Attachment, Author, ChatMessage};
    use nekoyobu_network::{Identity, Mood};
    use nekoyobu_storage::{Bond, Friend};

    use super::super::carry::{Carry, CarryMessage, Luggage};
    use super::super::gate::Step;
    use super::super::recovery::{Out, RecoveryMessage};
    use super::super::tests::{app, until};
    use super::*;
    use crate::ui::friends::FriendsMessage as Said;

    pub fn place(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("turma-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Alguém com onde salvar, e com os amigos ligados.
    pub fn someone(name: &str, folder: &std::path::Path) -> App {
        let mut app = app(name);
        let store = Store::at(folder);
        let (identity, seed) = super::super::identity(Some(&store)).unwrap();
        app.code = Some(nekoyobu_network::code(identity.key()));
        (app.identity, app.seed) = (Some(Arc::new(identity)), Some(seed));
        app.store = Some(store);
        app.settings.interface.friends = true;
        app
    }

    /// O mesmo computador, aberto de novo no mesmo perfil.
    fn again(folder: &std::path::Path) -> App {
        let mut app = someone("", folder);
        app.settings = Store::at(folder).load();
        let account = app.identity.as_ref().map(|it| it.key());
        app.computers = Computers::load(app.store.as_ref(), account);
        app
    }

    /// Faz tempo que entrou aqui.
    fn settle(app: &mut App) {
        app.entered =
            std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60)).unwrap();
    }

    fn gave_place(app: &App) -> bool {
        app.gate.as_ref().is_some_and(|gate| matches!(gate.step, Step::Elsewhere))
    }

    fn say(app: &mut App, message: CarryMessage) {
        drop(app.update(Message::Carry(message)));
    }

    /// O arquivo que o principal faz para outro computador, sem a janela que pergunta onde salvar.
    fn link(main: &mut App, name: &str) -> (Vec<u8>, String) {
        say(main, CarryMessage::Link);
        say(main, CarryMessage::Name(name.into()));
        let Carry::Naming { name, .. } = main.carrying.clone() else {
            panic!("{:?}", main.carrying)
        };
        let (mine, theirs) = main.computers.with(main.seed.unwrap(), (&name, "aqui"), "").unwrap();
        main.new_links = Some(mine);
        let (file, code) = main.luggage_with(Some(theirs), false).unwrap();
        say(main, CarryMessage::Saved(Some(code.clone())));
        assert!(matches!(&main.carrying, Carry::Saved { links: true, .. }));
        say(main, CarryMessage::Close);
        (file, code)
    }

    /// O que se disse no computador aparece no celular, mesmo sem os dois abertos ao mesmo tempo, e o contrário.
    #[test]
    fn private_talks_reach_the_device_that_was_closed() {
        use nekoyobu_core::same_talks;
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown};
        let wait = std::time::Duration::from_secs(20);
        nekoyobu_audio::silence();
        let folders = ["mesa", "app", "leo"].map(|it| place(&format!("conversa-{it}")));
        let open = |name: &str, at: usize| {
            let mut app =
                if name.is_empty() { again(&folders[at]) } else { someone(name, &folders[at]) };
            app.talk.journal.record = Some(nekoyobu_storage::Record::at(&folders[at]));
            app
        };
        let (mut ana, mut leo) = (open("Ana", 0), open("Leo", 2));
        let (a, l) = (ana.identity.as_ref().unwrap().key(), leo.identity.as_ref().unwrap().key());
        let id = |app: &App| app.code.clone().unwrap();
        let (hers, his) = (id(&ana), id(&leo));
        let _ = ana.update(Message::Friends(Said::Draft(his.clone())));
        let _ = ana.update(Message::Friends(Said::Add));
        let wants = |app: &App| app.settings.friends.iter().any(|it| it.bond == Bond::Wants);
        until([&mut ana, &mut leo], "pedido", |_, leo| wants(leo));
        let _ = leo.update(Message::Friends(Said::Answer(hers, true)));
        let online = |app: &App, key| app.circle.lives.get(&key).is_some_and(|it| it.is_online());
        until([&mut ana, &mut leo], "amigos", |ana, leo| online(ana, l) && online(leo, a));
        let write = |app: &mut App, to, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.update(Message::Friend(to, message));
            }
        };
        let texts = |app: &App, with| -> Vec<String> {
            let lines = app.circle.talk(with).unwrap().chat.lines.iter();
            lines.map(|line| line.text.clone()).collect()
        };
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[1])).is_some());
        write(&mut ana, l, "antes do celular");
        until([&mut ana, &mut leo], "a primeira", |_, leo| texts(leo, a).len() == 1);

        let server = ana.servers[0].clone();
        let phone = std::cell::RefCell::new(Phone::at(server.clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let start = || {
            tap(Tap::Open {
                folder: folders[1].to_str().unwrap().to_owned(),
                plays: Vec::new(),
                key: String::new(),
                language: "pt".into(),
            });
            tap(Tap::Talk { code: his.clone() });
        };
        let shown = |it: &Shown| -> Vec<(String, bool)> {
            it.lines.iter().map(|it| (it.text.clone(), it.is_waiting)).collect()
        };
        let sees = |all: &[&str]| {
            let now = shown(&tap(Tap::Look));
            now.iter().map(|it| it.0.as_str()).eq(all.iter().copied())
        };
        // O que houve antes de o celular entrar na conta também vai.
        start();
        until([&mut ana, &mut leo], "a de antes", |_, _| sees(&["antes do celular"]));
        // Fechado, ele perde a conversa.
        phone.replace(Phone::at(server.clone()));
        same_talks::settle(wait);
        until([&mut ana, &mut leo], "voltarem", |ana, leo| online(ana, l) && online(leo, a));
        write(&mut ana, l, "sem o celular");
        until([&mut ana, &mut leo], "a segunda", |_, leo| texts(leo, a).len() == 2);
        write(&mut leo, a, "resposta");
        until([&mut ana, &mut leo], "a resposta", |ana, _| texts(ana, l).len() == 3);
        // Leo sai, e uma fica à espera dele. Ana fecha o computador.
        leo.circle.close();
        drop(leo);
        let mut other = app("Ninguém");
        until([&mut ana, &mut other], "Leo sair", |ana, _| !online(ana, l));
        write(&mut ana, l, "espera por ele");
        until([&mut ana, &mut other], "esperar", |ana, _| texts(ana, l).len() == 4);
        ana.follow_talks();
        ana.circle.close();
        drop(ana);
        same_talks::settle(wait);
        // Só o celular aberto: está tudo lá, na ordem.
        start();
        let all = ["antes do celular", "sem o celular", "resposta", "espera por ele"];
        let begun = std::time::Instant::now();
        until([&mut other, &mut app("Outro")], "tudo no celular", |_, _| {
            assert!(begun.elapsed() < wait, "{:?}", shown(&tap(Tap::Look)));
            sees(&all)
        });
        assert!(shown(&tap(Tap::Look)).iter().map(|it| it.1).eq([false, false, false, true]));
        // E o contrário: o que se diz só no celular chega ao computador ao abrir.
        let mut leo = open("", 2);
        until([&mut leo, &mut other], "Leo no celular", |_, _| {
            tap(Tap::Look).friends.iter().any(|it| it.mood.is_some())
        });
        tap(Tap::Say { text: "do celular".into(), files: Vec::new() });
        until([&mut leo, &mut other], "a do celular", |leo, _| {
            tap(Tap::Look);
            leo.circle.talk(a).unwrap().chat.lines.iter().any(|it| it.text == "do celular")
        });
        let spent = std::time::Instant::now();
        until([&mut leo, &mut other], "ser anotada", |_, _| {
            tap(Tap::Look);
            spent.elapsed() > std::time::Duration::from_millis(500)
        });
        leo.circle.close();
        drop(leo);
        phone.replace(Phone::at(server));
        same_talks::settle(wait);
        let mut ana = open("", 0);
        drop(ana.recall());
        ana.circle.is_recalling = false;
        until([&mut ana, &mut other], "no computador", |ana, _| {
            ana.circle.talk(l).is_some_and(|talk| {
                talk.chat.lines.iter().filter(|it| it.text == "do celular").count() == 1
            })
        });
        ana.circle.close();
        same_talks::settle(wait);
        folders.iter().for_each(|it| std::fs::remove_dir_all(it).unwrap());
    }

    /// Ana usa o computador e o celular. Leo é amigo dela, e Bia pede amizade.
    #[test]
    fn friends_and_talks_are_the_same_on_the_phone() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Bond as Tie, Shown, Stage as Place};
        nekoyobu_audio::silence();
        let folders = ["mesa", "app", "leo", "bia"].map(|it| place(&format!("bolso-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[2]);
        let (a, l) = (ana.identity.as_ref().unwrap().key(), leo.identity.as_ref().unwrap().key());
        let id = |app: &App| app.code.clone().unwrap();
        let ask = |app: &mut App, to: String| {
            let _ = app.update(Message::Friends(Said::Draft(to)));
            let _ = app.update(Message::Friends(Said::Add));
        };
        ask(&mut ana, id(&leo));
        let wants = |app: &App| app.settings.friends.iter().any(|it| it.bond == Bond::Wants);
        until([&mut ana, &mut leo], "pedido", |_, leo| wants(leo));
        let _ = leo.update(Message::Friends(Said::Answer(id(&ana), true)));
        let online = |app: &App, key| app.circle.lives.get(&key).is_some_and(|it| it.is_online());
        until([&mut ana, &mut leo], "amigos", |ana, leo| online(ana, l) && online(leo, a));
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[1])).is_some());

        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        let open = || {
            tap(Tap::Open {
                folder: folders[1].to_str().unwrap().to_owned(),
                plays: Vec::new(),
                key: String::new(),
                language: "pt".into(),
            })
        };
        open();
        until([&mut ana, &mut leo], "Leo online no celular", |_, _| {
            sees(&|it| it.friends.len() == 1 && it.friends[0].mood == Some(Mood::Online.code()))
        });
        // Do celular para Leo: também aparece no computador de Ana.
        tap(Tap::Talk { code: id(&leo) });
        tap(Tap::Say { text: "do celular".into(), files: Vec::new() });
        let texts = |app: &App, with| -> Vec<String> {
            let lines = app.circle.talk(with).unwrap().chat.lines.iter();
            lines.map(|line| line.text.clone()).collect()
        };
        until([&mut ana, &mut leo], "chegar aos dois", |ana, leo| {
            tap(Tap::Look);
            texts(leo, a) == ["do celular"] && texts(ana, l) == ["do celular"]
        });
        // De Leo, e do computador de Ana: os dois chegam ao celular, cada um do seu lado.
        let write = |app: &mut App, to, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.update(Message::Friend(to, message));
            }
        };
        write(&mut leo, a, "oi Ana");
        until([&mut ana, &mut leo], "a resposta", |_, _| sees(&|it| it.lines.len() == 2));
        // No computador, o Windows avisa só com outro programa na frente. Clicar abre a conversa.
        ana.focused = true;
        ana.noticed = None;
        write(&mut leo, a, "vendo");
        until([&mut ana, &mut leo], "na tela", |ana, _| {
            tap(Tap::Look);
            texts(ana, l).last().is_some_and(|it| it == "vendo")
        });
        assert!(ana.noticed.is_none());
        ana.focused = false;
        // Quem quer só os sons não recebe nada do sistema.
        let _ = ana.update(Message::SystemNotices(false));
        ana.notify_system("Leo", "não", crate::app::alerts::Lead::Friend(l), None);
        assert!(ana.noticed.is_none());
        let _ = ana.update(Message::SystemNotices(true));
        write(&mut leo, a, "sem **ver**");
        until([&mut ana, &mut leo], "o aviso do Windows", |ana, _| ana.noticed.is_some());
        let (title, text, _) = ana.noticed.clone().unwrap();
        assert_eq!((&*title, &*text), ("Leo", "sem ver"));
        let _ = ana.update(Message::Tray(nekoyobu_window::TrayEvent::Notice(0)));
        assert!(ana.noticed.is_none() && ana.circle.open == Some(l));
        until([&mut ana, &mut leo], "no celular também", |_, _| sees(&|it| it.lines.len() == 4));
        // Aberta na tela, não avisa. Com o app fechado, sim, até alguém responder por ela.
        assert!(tap(Tap::Look).alerts.is_empty());
        tap(Tap::Away { on: true, listens: true });
        write(&mut leo, a, "está aí?");
        until([&mut ana, &mut leo], "o aviso", |_, _| sees(&|it| it.alerts.len() == 1));
        let alert = tap(Tap::Look).alerts.remove(0);
        assert_eq!((&*alert.title, &*alert.text, alert.count), ("Leo", "está aí?", 1));
        write(&mut ana, l, "da mesa");
        until([&mut ana, &mut leo], "a da mesa", |_, _| sees(&|it| it.lines.len() == 6));
        assert!(tap(Tap::Look).alerts.is_empty(), "respondida no computador");
        // E também responde pelo próprio aviso, sem abrir o app.
        write(&mut leo, a, "e agora?");
        until([&mut ana, &mut leo], "outro aviso", |_, _| sees(&|it| it.alerts.len() == 1));
        let (text, code) = ("pelo aviso".to_owned(), tap(Tap::Look).alerts[0].code.clone());
        assert!(tap(Tap::Reply { text, code, hub: None, channel: None }).alerts.is_empty());
        until([&mut ana, &mut leo], "a do aviso", |ana, leo| {
            tap(Tap::Look);
            [texts(leo, a), texts(ana, l)].iter().all(|it| it.last().unwrap() == "pelo aviso")
        });
        tap(Tap::Away { on: false, listens: false });
        let lines = tap(Tap::Look).lines;
        let all: Vec<_> = lines.iter().map(|it| (it.is_mine, it.text.as_str())).collect();
        let said = [
            (true, "do celular"),
            (false, "oi Ana"),
            (false, "vendo"),
            (false, "sem **ver**"),
            (false, "está aí?"),
            (true, "da mesa"),
            (false, "e agora?"),
            (true, "pelo aviso"),
        ];
        assert_eq!(all, said);
        assert!(lines.iter().all(|line| !line.is_waiting));

        // Leo chama, e Ana atende pelo celular.
        let _ = leo.update(Message::PrepareRoom);
        let _ = leo.update(Message::Enter);
        until([&mut ana, &mut leo], "abrir a sala", |_, leo| {
            tap(Tap::Look);
            matches!(&leo.stage, Stage::Call(call) if call.snapshot.invite.is_some())
        });
        leo.call_friend(a);
        until([&mut ana, &mut leo], "tocar", |_, _| sees(&|it| it.rings.len() == 1));
        assert_eq!(tap(Tap::Look).rings[0].name, "Leo");
        tap(Tap::PickUp { code: id(&leo), yes: true });
        until([&mut ana, &mut leo], "atender", |_, _| {
            sees(&|it| it.stage == Place::InCall && it.people.len() == 2 && it.rings.is_empty())
        });
        tap(Tap::Leave);

        // Do celular, uma foto e um arquivo. A foto aparece sozinha para Leo, e o arquivo espera ele aceitar.
        let sent = tap(Tap::Look).lines.len();
        let make = |name: &str, data: &[u8]| {
            let path = folders[3].join(name);
            std::fs::create_dir_all(&folders[3]).unwrap();
            std::fs::write(&path, data).unwrap();
            path
        };
        let outgoing = |path| nekoyobu_mobile::Outgoing { path, small: None };
        let files = vec![outgoing(make("mar.png", b"mar")), outgoing(make("rota.gpx", b"rota"))];
        let shown = tap(Tap::Say { text: "duas".into(), files });
        assert!(shown.trouble.is_none() && shown.lines.len() == sent + 3);
        until([&mut ana, &mut leo], "os arquivos", |_, leo| {
            tap(Tap::Look);
            let line = leo.circle.talk(a).unwrap().chat.lines.last().unwrap();
            line.text == "duas" && line.files.len() == 2
        });
        let sent_files = &leo.circle.talk(a).unwrap().chat.lines.last().unwrap().files;
        let gpx = sent_files.iter().find(|it| it.name == "rota.gpx").unwrap().id;
        let target = folders[2].join("rota.gpx");
        let line = leo.circle.lives[&a].link.as_ref().unwrap();
        line.1.take_file(gpx, target.clone(), false);
        until([&mut ana, &mut leo], "aceito", |_, _| {
            tap(Tap::Look);
            std::fs::read(&target).is_ok_and(|it| it == b"rota")
        });
        // De Leo: a imagem vem sozinha, e o outro só quando peço.
        let files = [("lua.png", vec![1; 90_000]), ("som.zip", vec![2; 300_000])];
        for (name, data) in &files {
            let path = make(name, data);
            let message = ChatMessage::Attached(vec![crate::app::attachment(path).unwrap()]);
            let _ = leo.update(Message::Friend(a, message));
        }
        let _ = leo.update(Message::Friend(a, ChatMessage::Send));
        let file = |at: usize| tap(Tap::Look).lines.get(sent + 3 + at)?.file.clone();
        until([&mut ana, &mut leo], "os de Leo", |_, _| {
            file(0).is_some_and(|it| it.picture.is_some()) && file(1).is_some()
        });
        assert_eq!(std::fs::read(file(0).unwrap().path.unwrap()).unwrap(), files[0].1);
        let other = file(1).unwrap();
        assert!(other.path.is_none() && !other.is_gone);
        tap(Tap::Take { key: other.key });
        until([&mut ana, &mut leo], "o que pedi", |_, _| file(1).unwrap().path.is_some());
        assert_eq!(std::fs::read(file(1).unwrap().path.unwrap()).unwrap(), files[1].1);
        // Um que ninguém aceitou deixa de poder ser pedido quando a ligação acaba.
        let last = crate::app::attachment(make("fim.zip", b"fim")).unwrap();
        let _ = leo.update(Message::Friend(a, ChatMessage::Attached(vec![last])));
        let _ = leo.update(Message::Friend(a, ChatMessage::Send));
        until([&mut ana, &mut leo], "o último", |_, _| file(2).is_some_and(|it| !it.is_gone));

        // O celular chama Leo, que recusa. Na segunda vez, atende.
        let rings = |app: &App| app.rings.called.iter().any(|it| it.key == a);
        for yes in [false, true] {
            let shown = tap(Tap::Ring { code: id(&leo), room: "Ana e Leo".into() });
            assert!(shown.stage != Place::Home && shown.calling.is_some_and(|it| it.name == "Leo"));
            until([&mut ana, &mut leo], "tocar para Leo", |_, leo| {
                sees(&|it| it.calling.as_ref().is_some_and(|it| it.is_ringing)) && rings(leo)
            });
            let _ = leo.update(Message::AnswerCall(a, yes));
            until([&mut ana, &mut leo], "a resposta de Leo", |_, _| {
                sees(&|it| {
                    it.calling.is_none()
                        && if yes {
                            it.people.len() == 2 && it.people[1].connected
                        } else {
                            it.stage == Place::Home
                                && it.trouble == Some(nekoyobu_mobile::Trouble::Declined)
                        }
                })
            });
            // Quem não atendeu não vira uma sala recente.
            assert_eq!(tap(Tap::Look).rooms.iter().any(|it| it.name == "Ana e Leo"), yes);
        }
        tap(Tap::Leave);
        // Desistir faz parar de tocar lá.
        let _ = leo.update(Message::Leave);
        tap(Tap::Ring { code: id(&leo), room: "Ana e Leo".into() });
        until([&mut ana, &mut leo], "tocar de novo", |_, leo| {
            tap(Tap::Look);
            rings(leo)
        });
        assert!(tap(Tap::Leave).calling.is_none());
        until([&mut ana, &mut leo], "parar", |_, leo| {
            tap(Tap::Look);
            !rings(leo)
        });

        // Leo fecha o programa. O que Ana escreve espera por ele, também com o app fechado no meio.
        let _ = leo.update(Message::Leave);
        let him = id(&leo);
        leo.circle.close();
        drop(leo);
        let mut bia = someone("Bia", &folders[3]);
        let start = std::time::Instant::now();
        until([&mut ana, &mut bia], "Leo sair", |ana, _| {
            if start.elapsed().as_secs() > 12 {
                let it = tap(Tap::Look);
                panic!("PC vê {} / celular {:?} {:?}", online(ana, l), it.friends, it.stage);
            }
            sees(&|it| it.friends.iter().all(|it| it.mood.is_none()))
        });
        let shown = tap(Tap::Look);
        assert!(shown.lines.last().unwrap().file.as_ref().unwrap().is_gone);
        // Sem ele aqui, um arquivo não tem para onde ir. O texto espera.
        let files = vec![outgoing(make("tarde.txt", b"tarde"))];
        let shown = tap(Tap::Say { text: String::new(), files });
        assert_eq!(shown.trouble, Some(nekoyobu_mobile::Trouble::NotSent));
        let before = shown.lines.len();
        tap(Tap::Say { text: "quando voltar".into(), files: Vec::new() });
        assert!(tap(Tap::Look).lines.last().unwrap().is_waiting);
        phone.replace(Phone::at(ana.servers[0].clone()));
        open();
        tap(Tap::Talk { code: him });
        assert_eq!(tap(Tap::Look).lines.len(), before + 1, "a conversa de antes");
        let mut leo = again(&folders[2]);
        until([&mut ana, &mut leo], "chegar a Leo", |_, leo| {
            let shown = tap(Tap::Look);
            let talk = leo.circle.talk(a);
            let mut lines = talk.into_iter().flat_map(|talk| &talk.chat.lines);
            lines.any(|line| line.text == "quando voltar")
                && shown.lines.last().is_some_and(|it| !it.is_waiting)
        });

        // Bia pede amizade a Ana, que aceita pelo celular. O computador fica sabendo.
        ask(&mut bia, id(&ana));
        until([&mut ana, &mut bia], "o pedido de Bia", |_, _| {
            sees(&|it| it.friends.iter().any(|it| it.bond == Tie::Wants && it.name == "Bia"))
        });
        tap(Tap::Answer { code: id(&bia), yes: true, trusts: true });
        until([&mut ana, &mut bia], "Bia online", |_, bia| {
            online(bia, a)
                && sees(&|it| it.friends.iter().any(|it| it.name == "Bia" && it.mood.is_some()))
        });
        // Bloquear no celular vale no computador, e desfazer nele vale no celular.
        let b = bia.identity.as_ref().unwrap().key();
        let shown = tap(Tap::Look);
        let friend = shown.friends.iter().find(|it| it.name == "Bia").unwrap();
        assert_eq!(friend.key, b.to_string());
        tap(Tap::Block { key: friend.key.clone(), name: "Bia".into(), on: true });
        until([&mut ana, &mut bia], "bloqueada nos dois", |ana, bia| {
            sees(&|it| it.blocked.len() == 1 && it.friends.iter().all(|it| it.name != "Bia"))
                && ana.blocked == [(b, "Bia".to_owned())]
                && ana.settings.friends.iter().all(|it| it.name != "Bia")
                && !online(bia, a)
        });
        ana.set_blocked(b, "", false);
        until([&mut ana, &mut bia], "desfeito", |_, _| sees(&|it| it.blocked.is_empty()));
        drop((phone, ana, leo, bia));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Com o computador de Ana aberto, Leo a vê nele. Só com o celular, vê o celular.
    #[test]
    fn friends_see_the_phone_only_without_a_computer() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap};
        nekoyobu_audio::silence();
        let folders = ["mesa", "app", "leo"].map(|it| place(&format!("icone-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[2]);
        let mut bia = app("Bia");
        let a = ana.identity.as_ref().unwrap().key();
        let id = |app: &App| app.code.clone().unwrap();
        let _ = ana.update(Message::Friends(Said::Draft(id(&leo))));
        let _ = ana.update(Message::Friends(Said::Add));
        until([&mut ana, &mut leo], "pedido", |_, leo| !leo.settings.friends.is_empty());
        let _ = leo.update(Message::Friends(Said::Answer(id(&ana), true)));
        let seen = |leo: &App| {
            let live = leo.circle.lives.get(&a).filter(|live| live.is_online())?;
            Some(live.on_phone())
        };
        until([&mut ana, &mut leo], "pelo computador", |_, leo| seen(leo) == Some(false));
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[1])).is_some());
        let mut phone = Phone::at(ana.servers[0].clone());
        phone.answer(Tap::Open {
            folder: folders[1].to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        until([&mut ana, &mut leo], "o celular ver Leo", |_, _| {
            phone.answer(Tap::Look).friends.iter().any(|it| it.mood.is_some())
        });
        assert_eq!(seen(&leo), Some(false), "os dois abertos");
        // O computador fecha.
        ana.circle.close();
        drop(ana);
        until([&mut bia, &mut leo], "só pelo celular", |_, leo| {
            phone.answer(Tap::Look);
            seen(leo) == Some(true)
        });
        // E volta.
        let mut ana = again(&folders[0]);
        until([&mut ana, &mut leo], "pelo computador de novo", |_, leo| {
            phone.answer(Tap::Look);
            seen(leo) == Some(false)
        });
        drop((phone, ana, leo, bia));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Computador e celular no mesmo servidor, aberto fora daqui: `NEKO_SERVIDOR` diz onde. Serve para
    /// provar com um de uma versão antiga, que só conhecia um dispositivo por conta.
    #[test]
    #[ignore = "precisa de um servidor aberto: o exemplo casa"]
    fn the_phone_and_the_computer_share_a_server_from_outside() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Kind, Shown, Stage as Place, Standing};
        nekoyobu_audio::silence();
        let address = std::env::var("NEKO_SERVIDOR").expect("NEKO_SERVIDOR");
        let folders = ["mesa", "app"].map(|it| place(&format!("fora-{it}")));
        let (mut ana, mut leo) = (someone("Ana", &folders[0]), app("Leo"));
        let _ = ana.update(Message::Hub(HubMessage::Address(address)));
        let _ = ana.update(Message::Hub(HubMessage::Enter));
        let is_open = |app: &App| {
            app.hubs.lives.first().is_some_and(|it| {
                it.state.phase == nekoyobu_hub::Phase::Open && !it.state.voices.is_empty()
            })
        };
        until([&mut ana, &mut leo], "entrar", |ana, _| is_open(ana));
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[1])).is_some());
        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        tap(Tap::Open {
            folder: folders[1].to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        let here = |it: &Shown| it.hubs.first().is_some_and(|it| it.standing == Standing::Open);
        until([&mut ana, &mut leo], "o celular entrar", |_, _| sees(&here));
        // O computador fecha e abre de novo, com o celular já lá.
        ana.circle.close();
        drop(ana);
        let mut ana = again(&folders[0]);
        until([&mut ana, &mut leo], "o computador de volta", |ana, _| {
            tap(Tap::Look);
            is_open(ana)
        });
        let start = std::time::Instant::now();
        until([&mut ana, &mut leo], "um tempo juntos", |ana, _| {
            let shown = tap(Tap::Look);
            assert!(here(&shown), "o celular ficou {:?}", shown.hubs[0].standing);
            assert!(is_open(ana), "o computador ficou {:?}", ana.hubs.lives[0].state.phase);
            start.elapsed().as_secs() >= 5
        });

        // A voz: o último a entrar fica com ela, nos dois sentidos.
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let is_calling = |app: &App| matches!(app.stage, Stage::Call(_));
        ana.enter_voice(0, voice);
        assert!(is_calling(&ana));
        until([&mut ana, &mut leo], "me ver no computador", |_, _| {
            sees(&|it| {
                let mut rooms = it.hubs[0].groups.iter().flat_map(|group| &group.rooms);
                let room = rooms.find(|room| room.kind == Kind::Voice).unwrap();
                !room.is_here && room.people.iter().any(|it| it.is_me)
            })
        });
        tap(Tap::Sit { hub: 0, channel: voice, muted: false, deafened: false });
        until([&mut ana, &mut leo], "a voz no celular", |ana, _| {
            sees(&|it| it.stage == Place::InCall) && !is_calling(ana)
        });
        // Entrar aqui tira a voz de lá: pergunta antes.
        ana.settings.interface.warn_direct = false;
        until([&mut ana, &mut leo], "saber do celular", |ana, _| {
            tap(Tap::Look);
            ana.speaks_elsewhere()
        });
        let _ = ana.update(Message::Hub(HubMessage::JoinVoice(0, voice)));
        assert!(!is_calling(&ana), "entrou sem perguntar");
        let _ = ana.update(Message::Hub(HubMessage::Switch));
        assert!(is_calling(&ana));
        until([&mut ana, &mut leo], "a voz no computador", |ana, _| {
            sees(&|it| it.stage == Place::Home) && is_calling(ana)
        });
        let _ = ana.update(Message::Leave);
        drop((phone, ana, leo));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Entrar em um servidor em um dispositivo o mostra nos outros, e sair dele o tira de todos.
    #[test]
    fn servers_are_the_same_on_every_device() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap};
        let folders = ["mesa", "outro", "app"].map(|it| place(&format!("lista-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[1].join("leo"));
        let enter = |app: &mut App, address: &str| {
            let _ = app.update(Message::Hub(HubMessage::Address(address.into())));
            let _ = app.update(Message::Hub(HubMessage::Enter));
        };
        let has = |app: &App| -> Vec<String> {
            app.settings.servers.iter().map(|it| it.address.clone()).collect()
        };
        enter(&mut ana, "127.0.0.1:11");
        let (file, code) = link(&mut ana, "Notebook");
        let mut other = someone("Outra", &folders[1]);
        assert!(other.adopt(Luggage::open(&file, &code).unwrap()));
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[2])).is_some());
        settle(&mut ana);
        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let on_phone =
            || -> Vec<String> { tap(Tap::Look).hubs.into_iter().map(|hub| hub.name).collect() };
        tap(Tap::Open {
            folder: folders[2].to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        assert_eq!(on_phone(), ["127.0.0.1:11"], "veio com a conta");

        // Pelo computador: os outros dois ficam sabendo com tudo aberto.
        until([&mut ana, &mut other], "se acharem", |ana, other| {
            on_phone();
            ana.computers.list.is_told() && other.computers.list.is_told()
        });
        enter(&mut ana, "127.0.0.1:12");
        until([&mut ana, &mut other], "aparecer nos outros", |_, other| {
            on_phone() == ["127.0.0.1:11", "127.0.0.1:12"]
                && has(other) == ["127.0.0.1:11", "127.0.0.1:12"]
                && other.hubs.lives.len() == 2
        });
        // Pelo segundo computador, sai do primeiro servidor.
        other.drop_hub(0);
        until([&mut ana, &mut other], "sair dos outros", |ana, _| {
            on_phone() == ["127.0.0.1:12"]
                && has(ana) == ["127.0.0.1:12"]
                && ana.hubs.lives.len() == 1
        });
        until([&mut ana, &mut other], "deixar a lista", |_, other| {
            on_phone();
            other.computers.list.is_told()
        });
        // Com o celular fechado, ele fica sabendo ao abrir.
        drop(phone.replace(Phone::at(ana.servers[0].clone())));
        enter(&mut ana, "127.0.0.1:13");
        // Quem escreve enquanto outro lê espera e tenta de novo.
        let start = std::time::Instant::now();
        while !ana.computers.list.is_told() {
            assert!(
                start.elapsed().as_secs() < 45,
                "não deixou a nova: fora {}, {:?}",
                ana.computers.elsewhere,
                ana.computers.list
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
            let _ = (ana.update(Message::Tick), other.update(Message::Tick));
        }
        tap(Tap::Open {
            folder: folders[2].to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        until([&mut ana, &mut leo], "ler ao abrir", |_, _| {
            on_phone() == ["127.0.0.1:12", "127.0.0.1:13"]
        });
        drop((phone, ana, other, leo));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// O aceite e a ligação chegam juntos a um celular lento, que só olha as novidades de vez em quando. A ligação é
    /// dele do mesmo jeito: jogada fora, o outro esperaria por ela à toa.
    #[test]
    fn a_slow_phone_keeps_the_link_of_a_new_friend() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap};
        nekoyobu_audio::silence();
        let folder = place("celular-lento");
        let mut leo = someone("Leo", &folder.join("leo"));
        let mut bia = someone("Bia", &folder.join("bia"));
        let store = Store::at(&folder.join("app"));
        store.adopt(&PublicKey([178; 32]).to_string()).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Cel".into();
        store.save(&settings).unwrap();
        let mut phone = Phone::at(leo.servers[0].clone());
        phone.answer(Tap::Open {
            folder: folder.join("app").to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        phone.answer(Tap::Befriend { code: leo.code.clone().unwrap(), trusts: true });
        let me = Identity::from_seed(&[178; 32]).unwrap().key();
        until([&mut leo, &mut bia], "pedido", |leo, _| {
            phone.answer(Tap::Look);
            leo.settings.friends.iter().any(|it| it.bond == Bond::Wants)
        });
        let _ = leo.update(Message::Friends(Said::Answer(nekoyobu_network::code(me), true)));
        let online = |leo: &App| leo.circle.lives.get(&me).is_some_and(|it| it.is_online());
        until([&mut leo, &mut bia], "ligar", |leo, _| online(leo));
        // Só agora o celular vê as duas novidades.
        phone.answer(Tap::Look);
        let start = std::time::Instant::now();
        until([&mut leo, &mut bia], "ver o que ficou", |leo, _| {
            phone.answer(Tap::Look);
            start.elapsed() > std::time::Duration::from_secs(5) || !online(leo)
        });
        assert!(online(&leo), "o celular jogou a ligação fora");
        drop((phone, leo, bia));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Com o app fora da tela, o celular cochila: Leo o vê online sem nenhuma ligação, e o que ele escreve ou a
    /// chamada dele chegam como um aviso.
    #[test]
    fn a_napping_phone_still_gets_messages_and_calls() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown};
        nekoyobu_audio::silence();
        let folder = place("cochilo");
        let mut leo = someone("Leo", &folder.join("leo"));
        let mut bia = someone("Bia", &folder.join("bia"));
        let store = Store::at(&folder.join("app"));
        store.adopt(&PublicKey([177; 32]).to_string()).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Cel".into();
        store.save(&settings).unwrap();
        let mut phone = Phone::at(leo.servers[0].clone());
        phone.is_hasty = true;
        let path = folder.join("app").to_str().unwrap().to_owned();
        phone.answer(Tap::Open {
            folder: path,
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        phone.answer(Tap::Befriend { code: leo.code.clone().unwrap(), trusts: true });
        let me = Identity::from_seed(&[177; 32]).unwrap().key();
        let phone = std::cell::RefCell::new(phone);
        // Como o serviço do Android: dormindo, só acorda com o que chega.
        let rests = std::cell::Cell::new(false);
        let service = || -> Shown {
            if rests.get() && !nekoyobu_clock::await_stir(std::time::Duration::ZERO) {
                return Shown::default();
            }
            let tap = if rests.get() { Tap::Stir } else { Tap::Look };
            let shown = phone.borrow_mut().answer(tap);
            rests.set(shown.rests.is_some());
            shown
        };
        until([&mut leo, &mut bia], "pedido", |leo, _| {
            service();
            leo.settings.friends.iter().any(|it| it.bond == Bond::Wants)
        });
        let _ = leo.update(Message::Friends(Said::Answer(nekoyobu_network::code(me), true)));
        until([&mut leo, &mut bia], "ligar", |leo, _| {
            service();
            leo.circle.lives.get(&me).is_some_and(|it| it.is_online())
        });
        phone.borrow_mut().answer(Tap::Away { on: true, listens: true });
        let sleeps = |leo: &App| {
            let live = &leo.circle.lives[&me];
            live.link.is_none() && live.is_online() && live.on_phone()
        };
        until([&mut leo, &mut bia], "cochilar", |leo, _| {
            service();
            rests.get() && sleeps(leo)
        });
        // Leo escreve sem saber de nada disso.
        for message in [ChatMessage::Draft("acorda".into()), ChatMessage::Send] {
            let _ = leo.update(Message::Friend(me, message));
        }
        until([&mut leo, &mut bia], "o aviso", |_, _| {
            service().alerts.iter().any(|it| it.text == "acorda")
        });
        until([&mut leo, &mut bia], "de novo", |leo, _| {
            service();
            rests.get() && sleeps(leo)
        });
        // Uma chamada também.
        leo.ring_friend(me);
        until([&mut leo, &mut bia], "tocar", |_, _| service().rings.len() == 1);
        drop((phone, leo, bia));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Depois de duas semanas, o celular também vincula e desvincula, e o computador fica sabendo.
    #[test]
    fn the_phone_manages_devices_after_two_weeks() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown};
        let folders = ["mesa", "outro", "app"].map(|it| place(&format!("quem-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[1]);
        let first = ana.computers.first(ana.seed.unwrap(), "aqui").unwrap();
        let (locked, code) = devices::lock(first.keeper.as_ref().unwrap()).unwrap();
        assert!(ana.set_links(Some(devices::protect(first, locked, &code))));
        let seed = ana.seed.unwrap();
        let (mut mine, mut theirs) = ana.computers.with(seed, ("Celular", "aqui"), &code).unwrap();
        let luggage = ana.luggage_with(Some(theirs.clone()), false).unwrap();
        let luggage = Luggage::open(&luggage.0, &luggage.1).unwrap();
        let store = Store::at(&folders[2]);
        assert!(luggage.settle(&store).is_some());
        assert!(ana.set_links(Some(mine.clone())));
        settle(&mut ana);
        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        let open = || {
            tap(Tap::Open {
                folder: folders[2].to_str().unwrap().to_owned(),
                plays: Vec::new(),
                key: String::new(),
                language: "pt".into(),
            })
        };
        // Recém-chegado, ainda não pode, nem com o código.
        let me = open().me.unwrap();
        assert!(!me.can_manage && me.manages_from.is_some() && me.devices.len() == 2);
        let shown = tap(Tap::Lend { name: "Tablet".into(), code: code.clone() });
        assert!(shown.trouble.is_some() && !shown.is_lending);

        // Duas semanas depois.
        for links in [&mut mine, &mut theirs] {
            links.computers.iter_mut().for_each(|it| it.since -= devices::TRUST + 60);
        }
        assert!(ana.set_links(Some(mine)));
        phone.replace(Phone::at(ana.servers[0].clone()));
        store.save_links(Some(&theirs)).unwrap();
        assert!(open().me.unwrap().can_manage);
        until([&mut ana, &mut leo], "se acharem", |ana, _| {
            tap(Tap::Look);
            ana.computers.list.is_told()
        });
        let shown = tap(Tap::Lend { name: "Tablet".into(), code: code.clone() });
        // Com o ponto de encontro neste computador, o código às vezes já está na tela.
        assert!(shown.is_lending || shown.paper.is_some(), "{:?}", shown.trouble);
        until([&mut ana, &mut leo], "o terceiro no computador", |ana, _| {
            sees(&|it| it.me.as_ref().unwrap().devices.len() == 3)
                && ana.computers.shown.all.len() == 3
        });
        assert_eq!(ana.computers.shown.all[2].1.name, "Tablet");
        tap(Tap::Fold);
        // O computador o tira, e o celular fica sabendo.
        let gone = ana.computers.shown.all[2].0;
        let links = ana.computers.without(seed, gone, &code);
        assert!(links.is_some() && ana.set_links(links));
        until([&mut ana, &mut leo], "sair do celular", |_, _| {
            sees(&|it| it.me.as_ref().unwrap().devices.len() == 2)
        });
        drop((phone, ana, leo));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// O perfil muda em um e aparece no outro, com um servidor em comum ou sem nenhum. A ordem dos servidores, o que
    /// está silenciado, a idade confirmada e as insígnias também.
    #[test]
    fn the_profile_and_the_choices_are_the_same_on_every_device() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown, Words};
        use nekoyobu_network::{Award, Medals, Mint};
        const FACE: &[u8] = include_bytes!("../../../server/examples/faixa.jpg");
        let folders = ["mesa", "outro", "app"].map(|it| place(&format!("perfil-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mint = Mint::random().unwrap();
        ana.portraits.medals = Medals::trusting(&mint);
        let me = ana.identity.as_ref().unwrap().key();
        let servers = ["Toca", "Beco"].map(|name| {
            let setup = nekoyobu_hub::Setup::new(name, Some(me)).unwrap();
            let setup = nekoyobu_hub::Setup { port: 0, home: Some(false), ..setup };
            let here = [std::net::Ipv4Addr::LOCALHOST.into()];
            std::fs::create_dir_all(folders[1].join(name)).unwrap();
            nekoyobu_server::Server::start(&folders[1].join(name), &setup, &here).unwrap()
        });
        let (file, code) = link(&mut ana, "Notebook");
        let mut other = someone("Outra", &folders[1]);
        assert!(other.adopt(Luggage::open(&file, &code).unwrap()));
        other.portraits.medals = Medals::trusting(&mint);
        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[2])).is_some());
        settle(&mut ana);
        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        let wear = |words: Words| tap(Tap::Wear { words });
        let open = || {
            tap(Tap::Open {
                folder: folders[2].to_str().unwrap().to_owned(),
                plays: Vec::new(),
                key: String::new(),
                language: "pt".into(),
            })
        };
        open();
        until([&mut ana, &mut other], "se acharem", |ana, other| {
            tap(Tap::Look);
            ana.computers.list.is_told() && other.computers.list.is_told()
        });

        // Sem servidor nenhum: o nome, a frase e o status vão assim mesmo, e a insígnia.
        let shown = wear(Words {
            name: Some("  Ana   Lu ".into()),
            phrase: Some("no celular".into()),
            mood: Some("ocupado".into()),
        });
        let mine = shown.me.unwrap();
        assert_eq!(
            (mine.name.as_str(), mine.phrase.as_str(), mine.mood),
            ("Ana Lu", "no celular", "ocupado")
        );
        until([&mut ana, &mut other], "o perfil nos outros", |ana, other| {
            tap(Tap::Look);
            [ana, other].iter().all(|it| {
                let me = &it.settings.interface;
                (me.nickname.as_str(), me.phrase.as_str(), me.mood.as_str())
                    == ("Ana Lu", "no celular", "ocupado")
            })
        });
        ana.mint = Some(Arc::new(mint));
        let id = nekoyobu_network::code(me);
        let _ = ana.update(Message::Medal(super::super::MedalMessage::Give(id, 2)));
        let has_medal = |app: &App| app.portraits.medals.of(me) == [Award { kind: 2, number: 1 }];
        until([&mut ana, &mut other], "a insígnia", |ana, other| {
            tap(Tap::Look);
            has_medal(ana) && has_medal(other)
        });

        // Com dois servidores: a ordem escolhida em um vale em todos, com o que está aberto junto.
        for server in &servers {
            let address = format!("127.0.0.1:{}", server.address.port());
            let _ = ana.update(Message::Hub(HubMessage::Address(address)));
            let _ = ana.update(Message::Hub(HubMessage::Enter));
        }
        let names = |app: &App| -> Vec<String> {
            app.settings.servers.iter().map(|it| it.name.clone()).collect()
        };
        let live = |app: &App| -> Vec<String> {
            app.hubs.lives.iter().map(|it| it.state.server.clone()).collect()
        };
        let on_phone =
            || -> Vec<String> { tap(Tap::Look).hubs.into_iter().map(|hub| hub.name).collect() };
        until([&mut ana, &mut other], "os servidores em todos", |ana, other| {
            on_phone() == ["Toca", "Beco"]
                && [ana, other].iter().all(|it| {
                    live(it) == ["Toca", "Beco"]
                        && it.settings.servers.iter().all(|it| !it.key.is_empty())
                })
        });
        let ids: Vec<_> = tap(Tap::Look).hubs.into_iter().map(|hub| hub.id).collect();
        other.hubs.page = Some(HubPage::Talk(0));
        ana.move_hub(1, 0);
        ana.persist();
        until([&mut ana, &mut other], "a ordem nos outros", |ana, other| {
            on_phone() == ["Beco", "Toca"]
                && [ana, other]
                    .iter()
                    .all(|it| names(it) == ["Beco", "Toca"] && live(it) == names(it))
        });
        let swapped: Vec<_> = tap(Tap::Look).hubs.into_iter().map(|hub| hub.id).collect();
        assert_eq!(swapped, [ids[1].clone(), ids[0].clone()]);
        assert_eq!(other.hubs.page, Some(HubPage::Talk(1)), "a tela continua no mesmo");

        // Silenciar um canal e confirmar a idade.
        let channel = ana.hubs.lives[1].state.channels[0].id;
        ana.quiet_channel(1, Some(channel), Some(3600));
        nekoyobu_core::adult::confirm(
            &mut ana.settings.servers[1],
            nekoyobu_hub::Sign::Text(channel),
        );
        ana.persist();
        let saved = |folder: &std::path::Path| Store::at(folder).load().servers[1].clone();
        until([&mut ana, &mut other], "as escolhas nos outros", |ana, other| {
            tap(Tap::Look);
            let mine = &ana.settings.servers[1];
            [other.settings.servers[1].clone(), saved(&folders[2])]
                .iter()
                .all(|it| it.quiet == mine.quiet && it.adult == mine.adult && !it.quiet.is_empty())
        });

        // A foto que o celular escolhe chega aos computadores, e a de um computador, ao celular.
        let path = folders[2].join("nova.jpg");
        std::fs::write(&path, FACE).unwrap();
        let shown = tap(Tap::Photo { path: path.to_str().unwrap().to_owned() });
        assert!(shown.trouble.is_none() && shown.me.unwrap().face.is_some());
        until([&mut ana, &mut other], "a foto nos computadores", |ana, other| {
            tap(Tap::Look);
            [ana, other].iter().all(|it| it.portraits.mine().0.as_deref() == Some(FACE))
        });
        let photo: Vec<u8> = FACE.iter().copied().chain([0; 9]).collect();
        let made =
            crate::portraits::Made { photo: photo.clone(), motion: Some(b"quadros".to_vec()) };
        ana.change_photo(Some(made));
        let hash = nekoyobu_hub::sha256(&photo);
        until([&mut ana, &mut other], "a foto no celular", |_, _| {
            sees(&|it| {
                let me = it.me.as_ref().unwrap();
                me.face.as_ref() == Some(&hash) && me.motion.is_some()
            })
        });
        // Uma que não é foto não troca a que há.
        std::fs::write(&path, b"nada").unwrap();
        let shown = tap(Tap::Photo { path: path.to_str().unwrap().to_owned() });
        assert!(shown.trouble.is_some() && shown.me.unwrap().face.as_ref() == Some(&hash));
        tap(Tap::Photo { path: String::new() });
        until([&mut ana, &mut other], "sem foto em nenhum", |ana, other| {
            tap(Tap::Look);
            [ana, other].iter().all(|it| it.portraits.mine().0.is_none())
        });
        // Ninguém fica repetindo a mesma notícia ao outro.
        until([&mut ana, &mut other], "calma", |ana, other| {
            tap(Tap::Look);
            ana.computers.list.is_told() && other.computers.list.is_told()
        });
        // Com o celular fechado, ele fica sabendo ao abrir.
        drop(phone.replace(Phone::at(ana.servers[0].clone())));
        let _ = ana.update(Message::Nickname("Ana Maria".into()));
        until([&mut ana, &mut other], "o nome no outro computador", |_, other| {
            other.settings.interface.nickname == "Ana Maria"
        });
        open();
        until([&mut ana, &mut other], "ao abrir", |_, _| {
            sees(&|it| it.me.as_ref().unwrap().name == "Ana Maria")
        });
        drop((phone, ana, other, servers));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Uma sala em que se entra pelo celular aparece no computador, e o que se faz com ela em um vale no outro.
    #[test]
    fn rooms_are_the_same_on_every_device() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Place, Stage as Step};
        use nekoyobu_network::{Network, Room, Sink};
        struct Deaf;
        impl Sink for Deaf {
            fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
                0
            }
        }
        let folders = ["mesa", "app"].map(|it| place(&format!("salas-{it}")));
        let mut ana = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[1].join("leo"));
        let network = Network { meeting: ana.servers.clone(), ..Network::default() };
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let host = Room::host("Bia", "Jogatina", (false, false), network, sinks).unwrap();
        until([&mut ana, &mut leo], "abrir", |_, _| host.snapshot().invite.is_some());
        let invite = host.snapshot().invite.unwrap().to_string();

        let (file, code) = link(&mut ana, "Celular");
        assert!(Luggage::open(&file, &code).unwrap().settle(&Store::at(&folders[1])).is_some());
        settle(&mut ana);
        let phone = std::cell::RefCell::new(Phone::at(ana.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let on_phone = || -> Vec<Place> { tap(Tap::Look).rooms };
        tap(Tap::Open {
            folder: folders[1].to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        assert!(on_phone().is_empty());
        let is_in = |it: &nekoyobu_mobile::Shown| it.stage == Step::InCall && it.people.len() == 2;
        tap(Tap::Join { invite: invite.clone(), name: String::new(), pin: String::new() });
        until([&mut ana, &mut leo], "entrar", |_, _| is_in(&tap(Tap::Look)));
        tap(Tap::Leave);
        let rooms = on_phone();
        assert!(rooms.len() == 1 && rooms[0].name == "Jogatina" && rooms[0].people == ["Bia"]);
        assert!(!rooms[0].is_saved && rooms[0].is_direct && rooms[0].last > 0);
        until([&mut ana, &mut leo], "aparecer no computador", |ana, _| {
            on_phone();
            ana.settings.rooms.len() == 1 && ana.settings.rooms[0].name == "Jogatina"
        });
        // Salva pelo computador, com uma pergunta aberta sobre outra coisa.
        let _ = ana.update(Message::Favorite(0));
        until([&mut ana, &mut leo], "salva no celular", |_, _| on_phone()[0].is_saved);
        ana.forgetting = Some(0);
        let id = on_phone()[0].id.clone();
        tap(Tap::Keep { room: id.clone(), on: false });
        until([&mut ana, &mut leo], "tirar das salvas", |ana, _| {
            on_phone();
            !ana.settings.rooms[0].favorite
        });
        assert!(ana.forgetting.is_none());

        // A conversa da sala, nos dois sentidos, com um arquivo e a rádio de quem a abriu.
        let shown = tap(Tap::Reopen { room: id.clone(), pin: String::new() });
        assert!(shown.chat.is_some_and(|it| it.lines.is_empty() && it.unread == 0));
        until([&mut ana, &mut leo], "voltar para conversar", |_, _| is_in(&tap(Tap::Look)));
        let is_here = || host.snapshot().people.iter().any(|it| it.connected);
        until([&mut ana, &mut leo], "Bia ver", |_, _| is_here());
        host.say(None, "bem-vinda".into());
        let chat = || tap(Tap::Look).chat.unwrap();
        until([&mut ana, &mut leo], "por ler", |_, _| chat().unread == 1);
        assert!(chat().lines.is_empty(), "fechada, a conversa não pesa");
        tap(Tap::Chat { on: true });
        let line = chat().lines.remove(0);
        assert_eq!((&*line.text, &*line.name, line.is_mine), ("bem-vinda", "Bia", false));
        assert_eq!(chat().unread, 0);
        std::fs::write(folders[1].join("mapa.zip"), b"mapa").unwrap();
        let path = folders[1].join("mapa.zip");
        let files = vec![nekoyobu_mobile::Outgoing { path, small: None }];
        tap(Tap::Tell { text: "olha o mapa".into(), files });
        let mut heard = Vec::new();
        until([&mut ana, &mut leo], "chegar a Bia", |_, _| {
            tap(Tap::Look);
            heard.extend(std::iter::from_fn(|| host.poll()));
            let said = heard.iter().any(
                |it| matches!(it, nekoyobu_network::Event::Said { text, .. } if text == "olha o mapa"),
            );
            let is_mine = |it: &nekoyobu_network::Event| matches!(it, nekoyobu_network::Event::FileOffered { name, .. } if name == "mapa.zip");
            said && heard.iter().any(is_mine)
        });
        assert_eq!(chat().lines.len(), 3);
        std::fs::write(folders[1].join("foto.png"), b"foto").unwrap();
        host.offer_file(None, folders[1].join("foto.png"), 4, 0);
        until([&mut ana, &mut leo], "a oferta", |_, _| chat().lines.len() == 4);
        // De quem não conheço, nem a imagem vem sozinha.
        let file = chat().lines.pop().unwrap().file.unwrap();
        assert!(file.path.is_none() && file.percent.is_none());
        tap(Tap::Take { key: file.key });
        until([&mut ana, &mut leo], "o arquivo", |_, _| {
            chat().lines[3].file.as_ref().unwrap().path.is_some()
        });
        let music = serde_json::json!({
            "voice": 0, "by": PublicKey([9; 32]), "title": "Samba", "sha256": "", "size": 0,
            "lasts": 0, "live": true,
        });
        host.radio(None, nekoyobu_network::RadioNote::Bill(music.to_string()));
        until([&mut ana, &mut leo], "a rádio", |_, _| {
            tap(Tap::Look).tune.is_some_and(|it| it.title == "Samba" && it.by == "Bia")
                && phone.borrow().is_music_playing()
        });
        host.radio(None, nekoyobu_network::RadioNote::Over);
        until([&mut ana, &mut leo], "a rádio parar", |_, _| tap(Tap::Look).tune.is_none());
        let shown = tap(Tap::Leave);
        assert!(shown.chat.is_none() && !phone.borrow().is_music_playing());

        // Pela lista, ou pelo mesmo convite, volta à mesma sala.
        for again in [
            Tap::Reopen { room: id.clone(), pin: String::new() },
            Tap::Join { invite, name: String::new(), pin: String::new() },
        ] {
            tap(again);
            until([&mut ana, &mut leo], "voltar", |_, _| is_in(&tap(Tap::Look)));
            tap(Tap::Leave);
            assert_eq!(on_phone().len(), 1);
        }
        let _ = ana.update(Message::Forget(0));
        until([&mut ana, &mut leo], "sair do celular", |_, _| on_phone().is_empty());
        let shown = tap(Tap::Reopen { room: id, pin: String::new() });
        assert_eq!(shown.trouble, Some(nekoyobu_mobile::Trouble::NoRoom));
        drop((phone, ana, leo, host));
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    #[test]
    fn an_account_works_on_two_computers_until_one_is_unlinked() {
        let folders = ["principal", "segundo", "amigo"].map(|it| place(&format!("vinculo-{it}")));
        let mut main = someone("Ana", &folders[0]);
        let mut leo = someone("Leo", &folders[2]);
        let (a, l) = (main.identity.as_ref().unwrap().key(), leo.identity.as_ref().unwrap().key());
        let _ = main.update(Message::Friends(Said::Draft(leo.code.clone().unwrap())));
        let _ = main.update(Message::Friends(Said::Add));
        let wants =
            |app: &App| app.settings.friends.iter().any(|it: &Friend| it.bond == Bond::Wants);
        until([&mut main, &mut leo], "pedido", |_, leo| wants(leo));
        let _ = leo.update(Message::Friends(Said::Answer(main.code.clone().unwrap(), true)));
        let online = |app: &App, key| app.circle.lives.get(&key).is_some_and(|it| it.is_online());
        until([&mut main, &mut leo], "amigos", |main, leo| online(main, l) && online(leo, a));

        // Sem vincular nada, nada aparece e nada muda.
        assert!(main.computers.shown.all.is_empty() && main.computers.shown.is_main);
        let (file, code) = link(&mut main, "Notebook");
        assert_eq!(main.computers.shown.all.len(), 2);
        assert_eq!(main.computers.shown.all[1].1.name, "Notebook");
        until([&mut main, &mut leo], "a lista", |_, leo| leo.computers.rosters().len() == 1);

        // O outro importa o arquivo, e passa a ser Ana também. Ele não muda a lista.
        let mut other = someone("Outra", &folders[1]);
        assert!(other.adopt(Luggage::open(&file, &code).unwrap()));
        assert_eq!(other.identity.as_ref().unwrap().key(), a);
        let shown = &other.computers.shown;
        assert!(!shown.is_main && shown.all.len() == 2 && shown.all[1].2);
        let main_key = shown.all[0].0;
        assert!(other.computers.without(other.seed.unwrap(), main_key, "").is_none());
        assert!(other.computers.with(other.seed.unwrap(), ("x", "y"), "").is_none());
        // O que se salvou vale ao abrir de novo.
        let saved = Computers::load(other.store.as_ref(), Some(a));
        assert!(saved.shown.all == other.computers.shown.all && !saved.shown.is_main);

        // Vinculados, os dois ficam abertos, e os dois com Leo.
        settle(&mut main);
        until([&mut main, &mut other], "os dois com Leo", |main, other| {
            online(main, l) && online(other, l)
        });
        // O que se escreve em um aparece no outro, como meu, uma vez só.
        let write = |app: &mut App, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.update(Message::Friend(l, message));
            }
        };
        let mine = |app: &App| -> Vec<String> {
            let lines = app.circle.talk(l).unwrap().chat.lines.iter();
            let lines = lines.filter(|line| matches!(line.author, Author::Me(_)));
            lines.map(|line| line.text.clone()).collect()
        };
        write(&mut other, "do outro");
        until([&mut main, &mut other], "aparecer no principal", |main, _| {
            mine(main) == ["do outro"]
        });
        write(&mut main, "do principal");
        until([&mut main, &mut other], "aparecer no outro", |_, other| {
            mine(other) == ["do outro", "do principal"]
        });
        until([&mut main, &mut leo], "Leo ler", |main, leo| {
            mine(main).len() == 2 && leo.circle.talk(a).unwrap().chat.lines.len() == 2
        });
        assert!(!main.computers.elsewhere && !other.computers.elsewhere);
        let is_me = |app: &App| app.identity.as_ref().is_some_and(|it| it.key() == a);
        assert!(is_me(&main) && is_me(&other) && !gave_place(&main) && !gave_place(&other));
        until([&mut other, &mut leo], "no outro", |other, leo| online(other, l) && online(leo, a));
        // O que muda na lista de um aparece no outro, mesmo com ele fechado.
        let bia = Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let bia = nekoyobu_network::code(bia.key());
        let _ = other.update(Message::Friends(Said::Draft(bia.clone())));
        let _ = other.update(Message::Friends(Said::Add));
        until([&mut other, &mut leo], "deixar a lista", |other, _| other.computers.list.is_told());
        drop(main);
        let mut main = again(&folders[0]);
        let has = |app: &App| app.settings.friends.iter().any(|friend| friend.code == bia);
        assert!(!has(&main));
        settle(&mut other);
        until([&mut main, &mut other], "de volta", |main, other| {
            online(main, l) && online(other, l)
        });
        assert!(main.gate.is_none() && other.gate.is_none());
        until([&mut main, &mut leo], "a lista do outro", |main, _| has(main));
        until([&mut main, &mut leo], "com Leo", |main, leo| online(main, l) && online(leo, a));

        // Uma imagem mandada de um aparece no outro como minha, e abre sozinha.
        let picture = folders[0].join("gato.png");
        image::RgbaImage::from_pixel(8, 8, image::Rgba([9, 9, 9, 255])).save(&picture).unwrap();
        let size = std::fs::metadata(&picture).unwrap().len();
        let name = "gato.png".to_owned();
        let file = Attachment { path: picture, name, size, picture: None };
        let _ = main.update(Message::Friend(l, ChatMessage::Attached(vec![file])));
        let _ = main.update(Message::Friend(l, ChatMessage::Send));
        let shows = |app: &App| {
            let lines = &app.circle.talk(l).unwrap().chat.lines;
            let last = lines.last().filter(|line| matches!(line.author, Author::Me(_)));
            last.and_then(|line| Some(line.files.first()?.name.clone()))
        };
        until([&mut main, &mut other], "a imagem no outro", |_, other| {
            shows(other).as_deref() == Some("gato.png")
        });
        // Um deles atende Leo, e o outro pede a ele o que quer ver: a imagem vai nos dois sentidos.
        let has = |app: &App| {
            let live = &app.circle.lives[&l];
            let line = live.talk.chat.lines.last().and_then(|line| line.files.first());
            line.and_then(|file| file.here(&live.snapshot)).is_some_and(std::path::Path::is_file)
        };
        until([&mut main, &mut other], "chegar inteira", |_, other| has(other));
        let copy = folders[1].join("outro.png");
        std::fs::copy(folders[0].join("gato.png"), &copy).unwrap();
        let file = Attachment { path: copy, name: "outro.png".into(), size, picture: None };
        let _ = other.update(Message::Friend(l, ChatMessage::Attached(vec![file])));
        let _ = other.update(Message::Friend(l, ChatMessage::Send));
        until([&mut main, &mut other], "e de volta", |main, _| {
            shows(main).as_deref() == Some("outro.png") && has(main)
        });

        // Em uma sala privada em um, entrar em outra no outro pergunta antes. Aceitando, a voz passa.
        let _ = other.update(Message::PrepareRoom);
        let _ = other.update(Message::Enter);
        until([&mut main, &mut other], "saber da sala", |main, _| main.speaks_elsewhere());
        let _ = main.update(Message::PrepareRoom);
        assert!(matches!(main.stage, Stage::Home), "entrou sem perguntar");
        let _ = main.update(Message::Hub(HubMessage::Switch));
        let _ = main.update(Message::Enter);
        until([&mut main, &mut other], "a voz passar", |main, other| {
            matches!(main.stage, Stage::Call(_)) && matches!(other.stage, Stage::Home)
        });
        let _ = main.handle(Message::Leave);
        until([&mut main, &mut other], "ninguém em chamada", |_, other| !other.speaks_elsewhere());

        // O código de recuperação foi oferecido, e fica para depois.
        let _ = main.recovery(RecoveryMessage::Later);
        // Desvincular pergunta antes. O principal não sai da própria lista.
        let laptop = main.computers.shown.all[1].0;
        let _ = main.recovery(RecoveryMessage::Ask(Some(Out::One(laptop))));
        assert!(main.has_dialog() && main.computers.shown.all.len() == 2);
        assert!(main.computers.without(main.seed.unwrap(), main_key, "").is_none());
        let _ = main.recovery(RecoveryMessage::Remove);
        assert!(!main.has_dialog() && main.computers.shown.all.len() == 1);
        until([&mut main, &mut leo], "lista nova", |_, leo| {
            leo.computers.rosters().values().all(|roster| roster.devices.len() == 1)
        });
        for thread in main.circle.close() {
            let _ = thread.join();
        }
        until([&mut leo, &mut App::new(Default::default(), None, None)], "Ana saiu", |leo, _| {
            !online(leo, a)
        });
        drop(other);
        // O outro entra de novo, Leo recusa, e ele fecha a conta e diz por quê.
        let mut other = again(&folders[1]);
        until([&mut other, &mut leo], "recusado", |other, leo| {
            assert!(!online(leo, a), "Leo aceitou quem foi desvinculado");
            other.gate.as_ref().is_some_and(|gate| matches!(gate.step, Step::Unlinked))
        });
        assert!(other.store.is_none() && Store::at(&folders[1]).is_unlinked());
        // Nada do que havia nele foi apagado.
        assert!(!Store::at(&folders[1]).load().friends.is_empty());
        for folder in folders {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}
