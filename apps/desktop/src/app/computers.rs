//! Os computadores que podem usar a minha conta, e as listas das contas dos outros.

use std::sync::Arc;

use iced::Task;
use nekoyobu_core::same_list::{Account, SameList};
use nekoyobu_network::{Linked, Pair, PublicKey, Roster, Rosters, clean_name};
use nekoyobu_storage::{Computer, KnownRoster, Links, Store};

use super::alerts::Topic;
use super::recovery::unlock;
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
    /// Este é o que muda a lista.
    pub is_main: bool,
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
        let is_answering = computers.links.is_some() && !computers.elsewhere && !computers.is_out();
        let account = Account { me, blocked: &self.blocked, servers: &self.servers, is_answering };
        let news = computers.list.follow(&mut self.settings, &account);
        for code in &news.gone {
            self.circle.delivered.remove(code);
        }
        if news.is_new {
            self.sync_friends();
            self.persist();
        }
    }
}

impl Default for Shown {
    fn default() -> Self {
        Self { all: Vec::new(), is_main: true, is_locked: false, waiting: None }
    }
}

fn seed(hex: &str) -> Option<[u8; 32]> {
    Some(hex.parse::<PublicKey>().ok()?.0)
}

pub(super) fn pair(hex: &str) -> Option<Pair> {
    Pair::from_seed(seed(hex)?)
}

fn hex(seed: [u8; 32]) -> String {
    PublicKey(seed).to_string()
}

fn read(links: &Links, account: PublicKey) -> Option<Arc<Linked>> {
    let roster: Roster = serde_json::from_str(&links.roster).ok()?;
    // Uma lista de outra conta não serve para esta.
    let device = pair(&links.device).filter(|_| roster.is_from(account))?;
    let change = super::keeper::known(links);
    Some(Arc::new(Linked { device, roster, change }))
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

    /// Sem lista, qualquer um pode começar uma. Com ela, só quem tem a chave que a assina a muda.
    fn is_main(&self) -> bool {
        self.links.as_ref().is_none_or(|links| links.keeper.is_some() || links.locked.is_some())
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
        Shown { all: all.collect(), is_main, is_locked, waiting }
    }

    pub fn is_full(&self) -> bool {
        self.links.as_ref().is_some_and(|links| links.computers.len() >= Roster::MOST)
    }

    /// A primeira lista, só com este.
    pub fn first(&self, account: [u8; 32], here: &str) -> Option<Links> {
        let keeper = hex(Pair::random()?.seed());
        self.signed(self.only(here)?, &keeper, &Pair::from_seed(account)?)
            .map(|links| Links { keeper: Some(keeper), ..links })
    }

    /// Este computador com uma chave nova, e mais ninguém. Falta a lista assinada.
    fn only(&self, here: &str) -> Option<Links> {
        let device = Pair::random()?;
        let key = device.public().to_string();
        let one = Computer { key, name: this_name(here), since: now() };
        Some(Links { device: hex(device.seed()), computers: vec![one], ..Links::default() })
    }

    /// A lista com mais um computador: a que fica aqui, e a que vai para ele.
    pub fn with(
        &self,
        account: [u8; 32],
        (name, here): (&str, &str),
        code: &str,
    ) -> Option<(Links, Links)> {
        let mut mine = match &self.links {
            Some(links) => links.clone(),
            None => self.first(account, here)?,
        };
        let keeper = unlock(&mine, code)?;
        let device = Pair::random()?;
        let key = device.public().to_string();
        mine.computers.push(Computer { key, name: name.to_owned(), since: now() });
        let mine = self.signed(mine, &keeper, &Pair::from_seed(account)?)?;
        // Trancada, a chave vai junto: com o código, qualquer um deles tira os outros.
        let theirs = Links { device: hex(device.seed()), keeper: None, ..mine.clone() };
        Some((mine, theirs))
    }

    /// A lista sem este. O que a muda não sai dela.
    pub fn without(&self, account: [u8; 32], key: PublicKey, code: &str) -> Option<Links> {
        let here = self.linked.as_ref()?.device.public();
        let mut mine = self.links.clone().filter(|_| key != here)?;
        let keeper = unlock(&mine, code)?;
        let gone = key.to_string();
        mine.computers.retain(|it| it.key != gone);
        self.signed(mine, &keeper, &Pair::from_seed(account)?)
    }

    /// Só este, e com uma chave nova: quem copiou a dele também fica de fora.
    pub fn alone(&self, account: [u8; 32], here: &str, code: &str) -> Option<Links> {
        let old = self.links.as_ref()?;
        let keeper = unlock(old, code)?;
        let mine = self.only(here)?;
        let (keeper_too, locked) = (old.keeper.clone(), old.locked.clone());
        let mine = Links { keeper: keeper_too, locked, vault: old.vault.clone(), ..mine };
        self.signed(mine, &keeper, &Pair::from_seed(account)?)
    }

    fn signed(&self, links: Links, keeper: &str, account: &Pair) -> Option<Links> {
        let keeper = pair(keeper)?;
        let version = self.linked.as_ref().map_or(1, |linked| linked.roster.version + 1);
        let keys = links.computers.iter().filter_map(|it| it.key.parse().ok()).collect();
        let roster = Roster::new(account, &keeper, version, keys);
        let roster = roster.is_from(account.public()).then_some(roster)?;
        // Quem a muda tem o código de sempre: não precisa mais de um novo.
        let roster = serde_json::to_string(&roster).ok()?;
        Some(Links { roster, change: None, change_seen: 0, change_ok: 0, next: None, ..links })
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
mod tests {
    use super::super::HubMessage;
    use crate::chat::{Attachment, Author, ChatMessage};
    use nekoyobu_network::Identity;
    use nekoyobu_storage::{Bond, Friend};

    use super::super::carry::{Carry, CarryMessage, Luggage};
    use super::super::gate::Step;
    use super::super::recovery::{Out, RecoveryMessage};
    use super::super::tests::{app, until};
    use super::*;
    use crate::ui::friends::FriendsMessage as Said;

    fn place(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("turma-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder
    }

    /// Alguém com onde salvar, e com os amigos ligados.
    fn someone(name: &str, folder: &std::path::Path) -> App {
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
