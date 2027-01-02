//! Os amigos no celular: quem está online, os pedidos, as conversas e as chamadas deles.

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use nekoyobu_core::journal::{Entry, Journal, What, Who, seconds};
use nekoyobu_core::marks;
use nekoyobu_core::past::{entries, partner};
use nekoyobu_core::people::set_checked;
use nekoyobu_core::same_talks::{News, SameTalks, Waiting};
use nekoyobu_core::trust;
use nekoyobu_i18n::Language;
use nekoyobu_network::{
    Book, Contact, Content, End, Event, FileId, FriendEvent, Friends, Invite, Lent, Look, Mood,
    Network, Path as Way, PeerId, Person, PublicKey, Room, Snapshot, Transfer, TransferState,
    clean_name, clean_text, code, read_code, shown_code,
};
use nekoyobu_storage::{Bond, Friend};
use serde::Serialize;

use crate::Trouble;
use crate::account::Account;
use crate::alerts::{About, Alert, lasts};
use crate::files::{File, Outgoing, of_friend, percent};
use crate::hubs::Hubs;
use crate::pictures::Pictures;

/// Quanto de cada conversa fica à mão.
const MOST: usize = 200;
/// Pedidos à espera de resposta.
const MOST_WANTS: usize = 50;
/// Os arquivos de amigos se chamam assim. Os de servidores, pelo resumo.
pub const MINE: &str = "a:";
/// Quanto se leva para achar de novo os amigos, ao acordar.
const WAKES: Duration = Duration::from_secs(15);
/// Quando quem atende muda sozinho, pode levar mais isto.
const MOVES: Duration = Duration::from_secs(15);
/// De quanto em quanto se insiste com quem cochila.
const PRESSES: Duration = Duration::from_secs(15);
/// Quanto tempo uma chamada toca.
const RINGS: Duration = Duration::from_secs(45);

/// Uma mensagem de uma conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Line {
    pub is_mine: bool,
    pub text: String,
    /// Em segundos desde 1970.
    pub at: u64,
    /// Ainda não chegou à pessoa.
    pub is_waiting: bool,
    pub file: Option<File>,
    /// Em uma sala, quem escreveu. Em uma conversa a dois, vazio.
    pub name: String,
    pub face: Option<String>,
    /// A chave de quem escreveu, para a bloquear.
    pub by: Option<String>,
    /// Só para mim.
    pub is_private: bool,
    /// O número dela nesta ligação, das minhas.
    #[serde(skip)]
    pub(crate) number: u32,
    /// O arquivo dela nesta ligação, enquanto não chegou inteiro ao outro lado.
    #[serde(skip)]
    pub(crate) going: Option<FileId>,
    /// Espera em outro dispositivo meu, e é ele que a manda.
    #[serde(skip)]
    pub(crate) is_beyond: bool,
}

impl Line {
    pub(crate) const fn new(is_mine: bool, text: String, at: u64) -> Self {
        Self {
            is_mine,
            text,
            at,
            is_waiting: false,
            file: None,
            name: String::new(),
            face: None,
            by: None,
            is_private: false,
            number: 0,
            going: None,
            is_beyond: false,
        }
    }

    pub(crate) const fn is_going(&self) -> bool {
        self.going.is_some()
    }

    /// O arquivo com esta chave, se ainda dá para pedi-lo. O que mandei por outro dispositivo também se pede.
    pub(crate) fn wanted(&self, key: &str) -> Option<(FileId, &File)> {
        let file = self.file.as_ref().filter(|it| it.key == key && it.path.is_none())?;
        Some((self.going.filter(|_| file.percent.is_none())?, file))
    }

    /// O arquivo não vai mais chegar.
    fn lose(&mut self) {
        if self.going.take().is_some()
            && let Some(file) = &mut self.file
        {
            (file.percent, file.is_gone) = (None, true);
        }
    }

    /// Em que ponto está o arquivo.
    pub(crate) fn follow(&mut self, all: &[Transfer]) {
        let Some((file, id)) = self.file.as_mut().zip(self.going) else { return };
        let Some(now) = all.iter().find(|it| it.id == id) else { return };
        match now.state {
            TransferState::Offered => {}
            TransferState::Running | TransferState::Paused { .. } => {
                file.percent = Some(percent(now.done, file.size));
            }
            TransferState::Kept => {
                if let Some(path) = &now.path {
                    let key = std::mem::take(&mut file.key);
                    *file = of_friend(key, (&file.name.clone(), file.size), Some(path));
                }
                (file.percent, self.going) = (None, None);
            }
            _ => self.lose(),
        }
    }
}

/// Alguém da lista.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// Com ele se pede qualquer coisa sobre a pessoa.
    pub code: String,
    /// Como aparece para quem lê.
    pub id: String,
    /// Vazia enquanto só se conhece o ID.
    pub key: String,
    pub name: String,
    pub face: Option<String>,
    pub bond: Standing,
    /// `None` está fora.
    pub mood: Option<&'static str>,
    /// Só pelo celular.
    pub on_phone: bool,
    /// O que joga, ou a frase dela.
    pub about: String,
    pub unread: u32,
    /// Confio nela: a conversa pode ir direto de um ao outro.
    pub is_trusted: bool,
    /// Só falta isso para conversar.
    pub needs_trust: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Friends,
    /// Eu pedi.
    Asked,
    /// Ela pediu.
    Wants,
}

/// Um amigo me chama para uma sala.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Ring {
    pub code: String,
    pub name: String,
    pub room: String,
}

#[derive(Default)]
struct Live {
    link: Option<(u64, Room)>,
    /// Só com ela, e só depois de provar quem é.
    snapshot: Snapshot,
    /// Como aparecia por último, se o celular dela cochila ou se é este que acaba de acordar.
    asleep: Option<Person>,
    /// Quando pedi que acordasse.
    roused: Option<Instant>,
    peer: Option<PeerId>,
    /// Está aqui, e só falta confiarmos um no outro para conversar.
    is_apart: bool,
    /// A foto, desde que ela chegou.
    face: Option<String>,
    lines: Vec<Line>,
    unread: u32,
    /// O número da última mensagem dela: os arquivos que vêm com o texto são a mesma.
    heard: u32,
    journal: Journal,
}

impl Live {
    fn mood(&self) -> Option<Mood> {
        Some(self.person()?.mood).filter(|mood| mood.is_visible())
    }

    fn person(&self) -> Option<&Person> {
        let here = self.snapshot.people.iter().find(|person| person.connected);
        // Um celular que parou de responder quase sempre só dormiu: enquanto a ligação espera por ele, continua aqui.
        let quiet = || self.snapshot.people.iter().find(|it| it.on_phone && self.link.is_some());
        here.or(self.asleep.as_ref()).or_else(quiet)
    }

    /// Põe no lugar certo o que foi dito em outro dispositivo meu. O que já está aqui fica como está.
    fn join(&mut self, line: Line) {
        let is_it = |old: &Line| {
            let name = |it: &Line| it.file.as_ref().map(|file| file.name.clone());
            (old.at, old.is_mine, &old.text) == (line.at, line.is_mine, &line.text)
                && name(old) == name(&line)
        };
        if self.lines.iter().any(is_it) {
            return;
        }
        let is_before = |old: &Line| !old.is_waiting && old.at <= line.at;
        let place = self.lines.iter().rposition(is_before).map_or(0, |it| it + 1);
        self.lines.insert(place, line);
        let over = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..over);
    }

    fn add(&mut self, line: Line) {
        self.lines.push(line);
        let over = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..over);
    }
}

/// O amigo que estou chamando.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Calling {
    pub name: String,
    pub face: Option<String>,
    /// Está tocando lá.
    pub is_ringing: bool,
}

struct Dialed {
    key: PublicKey,
    at: Instant,
    /// O convite já foi.
    is_sent: bool,
    is_ringing: bool,
    has_declined: bool,
}

struct Called {
    key: PublicKey,
    room: String,
    invite: Invite,
    at: Instant,
}

#[derive(Default)]
pub struct Circle {
    /// Outro dispositivo da conta está aberto, em um computador.
    is_beside: bool,
    /// Quando este celular acordou: até acharem de novo quem estava online, aparecem como antes.
    woke: Option<Instant>,
    /// Alguém acaba de se ligar a mim: ainda não é hora de dormir.
    pub has_stirred: bool,
    desk: Option<Friends>,
    lives: HashMap<PublicKey, Live>,
    /// A conversa à vista.
    open: Option<PublicKey>,
    called: Vec<Called>,
    dialed: Option<Dialed>,
    /// Quantos arquivos já apareceram, para cada um ter o seu nome na tela.
    count: u32,
    /// O que os outros dispositivos sabem da minha voz.
    told: Option<String>,
    /// A sala em que outro dispositivo meu acaba de entrar.
    pub speaks: Option<String>,
    /// A sala em que ele está agora.
    pub elsewhere: Option<String>,
    pub is_unlinked: bool,
    has_changed: bool,
    /// As conversas, iguais em todos os dispositivos da conta.
    talks: SameTalks,
    /// O que escrevi em outro deles, e ainda espera por alguém lá.
    beyond: Vec<Waiting>,
}

fn key_of(friend: &Friend) -> Option<PublicKey> {
    friend.key.parse().ok()
}

/// Como a conversa particular se chama no registro.
fn place() -> &'static str {
    Language::PortugueseBrazil.texts().friends.room
}

impl Circle {
    /// A conta vai sair deste celular: ninguém mais escreve na pasta dela.
    pub fn stop_talks(&mut self) {
        self.talks.stop();
    }

    /// Fica fora. As despedidas não seguram ninguém.
    pub fn close(&mut self) {
        self.desk = None;
        self.talks.near(Vec::new());
        self.elsewhere = None;
        self.told = None;
        for live in self.lives.values_mut() {
            Self::unlink(live);
            if let Some((_, room)) = live.link.take() {
                std::thread::spawn(move || room.leave());
            }
        }
    }

    /// Os meus outros dispositivos já sabem que a voz está aqui.
    pub const fn speaks_here(&self) -> bool {
        self.told.is_some()
    }

    /// A ligação acabou: o que não chegou espera pela próxima.
    fn unlink(live: &mut Live) {
        let late = std::mem::take(&mut live.snapshot).undelivered;
        for line in live.lines.iter_mut().filter(|line| line.number > 0) {
            line.is_waiting |= late.iter().any(|(number, _)| *number == line.number);
            line.number = 0;
        }
        live.lines.iter_mut().for_each(Line::lose);
        live.peer = None;
    }

    fn next_key(count: &mut u32) -> String {
        *count += 1;
        format!("{MINE}{count}")
    }

    /// Põe em dia quem está na lista.
    pub fn sync(&mut self, account: &Account) {
        let all = &account.settings.friends;
        let is_shown = |it: &&Friend| matches!(it.bond, Bond::Friends | Bond::Asked | Bond::Wants);
        let keys: Vec<_> = all.iter().filter(is_shown).filter_map(key_of).collect();
        self.lives.retain(|key, _| keys.contains(key));
        let new: Vec<_> = keys.into_iter().filter(|key| !self.lives.contains_key(key)).collect();
        if !new.is_empty() {
            let mut past = recall(account);
            for key in new {
                let mut lines = past.remove(&key).unwrap_or_default();
                let friend = all.iter().find(|friend| key_of(friend) == Some(key));
                // O que ficou esperando da última vez.
                lines.extend(friend.into_iter().flat_map(|it| &it.waiting).map(|text| Line {
                    is_waiting: true,
                    ..Line::new(true, text.clone(), seconds())
                }));
                let journal = Journal::at(account.record(), Vec::new());
                self.lives.insert(key, Live { lines, journal, ..Live::default() });
            }
            self.show_beyond();
        }
        if let Some(desk) = &self.desk {
            desk.set_book(book(account));
        }
    }

    /// Liga-se aos amigos, e ouve o que eles contam. `room` é onde a minha voz está.
    pub fn follow(
        &mut self,
        account: &mut Account,
        network: &Network,
        hubs: &mut Hubs,
        pictures: &mut Pictures,
        (room, is_away, is_deaf): (Option<String>, bool, bool),
    ) {
        if self.lives.is_empty() && !account.settings.friends.is_empty() {
            self.sync(account);
        }
        self.follow_talks(account, network, is_away);
        // Sem avisos e sem chamada, nada fica ligado: é a bateria da pessoa.
        if is_deaf && room.is_none() {
            if self.desk.is_some() {
                self.close();
            }
            return;
        }
        let has_settled = trust::settle(&mut account.settings, seconds());
        if trust::keep(&mut account.settings, seconds()) || has_settled {
            self.has_changed = true;
        }
        let news = account.follow_list(&network.meeting);
        self.has_changed |= news.is_new;
        if self.desk.is_none() {
            let network = Network { photo: network.photo.clone(), ..network.clone() };
            self.desk = Friends::open(&account.me.name, network, book(account));
            self.told = None;
            hubs.forget_reach();
        }
        let Some(desk) = &self.desk else { return };
        if self.told != room {
            desk.speak(room.clone());
            self.told = room;
        }
        news.pages.into_iter().for_each(|page| desk.note(page));
        hubs.reach(desk);
        hubs.pave(desk, account, |key| self.lives.contains_key(&key));
        let events: Vec<_> = std::iter::from_fn(|| desk.poll()).collect();
        for event in events {
            self.heed(event, account, hubs);
        }
        let keys: Vec<_> = self.lives.keys().copied().collect();
        for key in keys {
            self.follow_friend(key, account, pictures, is_away);
            self.press(key);
            if let Some(live) = self.lives.get_mut(&key) {
                let photo = live.snapshot.people.first().and_then(|it| it.photo.clone());
                live.face = photo.and_then(|it| pictures.keep(&it)).or(live.face.take());
            }
        }
        self.called.retain(|called| called.at.elapsed() < RINGS);
        if self.woke.is_some_and(|at| at.elapsed() > WAKES) {
            self.woke = None;
            // Quem não se achou de novo, e não é um celular que cochila, saiu nesse meio-tempo.
            for live in self.lives.values_mut().filter(|live| live.link.is_none()) {
                live.asleep.take_if(|it| !it.on_phone);
            }
        }
        if std::mem::take(&mut self.has_changed) {
            account.save();
            self.sync(account);
        }
    }

    fn heed(&mut self, event: FriendEvent, account: &mut Account, hubs: &Hubs) {
        match event {
            FriendEvent::Wants(contact) => self.wanted(&contact, account),
            FriendEvent::Accepted(contact) => {
                let id = code(contact.key);
                let friend = account.settings.friends.iter_mut().find(|it| it.code == id);
                if let Some(friend) = friend {
                    friend.key = contact.key.to_string();
                    friend.mailbox = contact.mailbox.to_string();
                    friend.name.clone_from(&contact.name);
                    friend.bond = Bond::Friends;
                    self.has_changed = true;
                    // Já: a ligação com ele pode estar entre as próximas novidades.
                    self.sync(account);
                }
            }
            FriendEvent::Carry { to, data } => hubs.whisper(to, &data),
            // Quem já está ligado comigo também fica sabendo.
            FriendEvent::Beside(on) => {
                self.is_beside = on;
                self.tell_presence(account);
            }
            FriendEvent::Bridge(lent) => hubs.cross(&lent),
            FriendEvent::Apart(key) => {
                if let Some(live) = self.lives.get_mut(&key) {
                    live.is_apart = true;
                }
            }
            // As conversas se refazem por outro dispositivo: até lá, todos aparecem como estavam.
            FriendEvent::Moving => {
                self.woke = Some(Instant::now() + MOVES);
                for live in self.lives.values_mut().filter(|live| live.link.is_some()) {
                    let person = live.snapshot.people.iter().find(|it| it.connected);
                    live.asleep = person.cloned().or(live.asleep.take());
                }
            }
            FriendEvent::Medals(news) => {
                if account.learn([news])
                    && let Some(desk) = &self.desk
                {
                    desk.set_medals(&account.medals);
                }
            }
            FriendEvent::Speaks(room) => {
                self.elsewhere.clone_from(&room);
                self.speaks = room;
            }
            FriendEvent::Note(page) => self.has_changed |= account.hear_note(page),
            FriendEvent::Met => account.meet(),
            FriendEvent::Near(all) => self.talks.near(all),
            FriendEvent::Talks { from, words } => self.talks.heard(from, words),
            FriendEvent::Unlinked(roster) => self.is_unlinked |= account.is_out(&roster),
            FriendEvent::Vanished(key) => {
                if let Some(live) = self.lives.get_mut(&key) {
                    live.asleep = None;
                }
            }
            FriendEvent::Linked { key, link, room } => match self.lives.get_mut(&key) {
                Some(live) => {
                    Self::unlink(live);
                    live.link = Some((link, room));
                    live.is_apart = false;
                    self.has_stirred = true;
                }
                None => {
                    drop(room);
                    if let Some(desk) = &self.desk {
                        desk.ended(key, link, false, false);
                    }
                }
            },
            FriendEvent::Delivered(_)
            | FriendEvent::Elsewhere(_)
            | FriendEvent::Changing(_)
            | FriendEvent::Full(_) => {}
        }
    }

    /// Saí da tela, e o Android pode fechar o app quando quiser. Ou voltei.
    pub fn set_away(&self, on: bool) {
        if on { self.talks.hurry() } else { self.talks.look() }
    }

    /// As conversas acompanham a conta: o que foi dito em outro dispositivo aparece aqui, e o daqui, nele.
    fn follow_talks(&mut self, account: &Account, network: &Network, is_away: bool) {
        for news in account.follow_talks(&mut self.talks, &network.meeting, is_away) {
            match news {
                News::Tell(to, words) => {
                    if let Some(desk) = &self.desk {
                        desk.tell_talks(to, words);
                    }
                }
                News::Came(entries) => {
                    for (key, lines) in gather(entries, account.key()) {
                        if let Some(live) = self.lives.get_mut(&key) {
                            lines.into_iter().for_each(|line| live.join(line));
                        }
                    }
                }
                News::Waits(all) => {
                    self.beyond = all;
                    self.show_beyond();
                }
                News::Erased(key, until) => {
                    if let Some(live) = self.lives.get_mut(&key) {
                        live.lines.retain(|line| line.is_waiting || line.at > until / 1000);
                        live.unread = 0;
                    }
                }
            }
        }
    }

    /// O que escrevi em outro dispositivo e ainda espera pela pessoa. Quem manda é ele.
    fn show_beyond(&mut self) {
        for (key, live) in &mut self.lives {
            let new = self.beyond.iter().filter(|it| it.to == *key).map(|it| &it.text);
            let old = live.lines.iter().filter(|it| it.is_beyond).map(|it| &it.text);
            if old.eq(new.clone()) {
                continue;
            }
            live.lines.retain(|line| !line.is_beyond);
            for text in new {
                let line = Line::new(true, text.clone(), seconds());
                live.add(Line { is_waiting: true, is_beyond: true, ..line });
            }
        }
    }

    fn tell_presence(&self, account: &Account) {
        let presence =
            nekoyobu_network::Standing { on_phone: !self.is_beside, ..account.standing() };
        let rooms = self.lives.values().filter_map(|live| live.link.as_ref());
        rooms.for_each(|(_, room)| room.set_presence(presence.clone()));
    }

    /// Quem está ligado fica sabendo da lista nova de dispositivos.
    pub fn tell_links(&self, account: &Account) {
        let (linked, rosters) = (account.linked(), account.rosters());
        if let Some(desk) = &self.desk {
            desk.set_links(linked.clone(), rosters.clone());
        }
        let rooms = self.lives.values().filter_map(|live| live.link.as_ref());
        rooms.for_each(|(_, room)| room.set_links(linked.clone(), rosters.clone()));
    }

    /// Conta aos amigos como apareço agora.
    pub fn tell_me(&self, account: &Account) {
        let Some(desk) = &self.desk else { return };
        let (photo, phrase) = (&account.photo, &account.settings.interface.phrase);
        desk.set_me(&account.me.name, photo.clone(), Look::default(), Look::default());
        desk.set_phrase(phrase);
        desk.set_presence(account.standing());
        for (_, room) in self.lives.values().filter_map(|live| live.link.as_ref()) {
            room.set_photo(photo.still.clone(), photo.motion.clone());
            room.set_phrase(phrase);
        }
        self.tell_presence(account);
    }

    /// Quem recusei não volta a aparecer, e quem já está na lista a rede resolve.
    fn wanted(&mut self, contact: &Contact, account: &mut Account) {
        let id = code(contact.key);
        let all = &mut account.settings.friends;
        let wants = all.iter().filter(|friend| friend.bond == Bond::Wants).count();
        if all.iter().any(|it| it.code == id) || wants >= MOST_WANTS || all.len() >= Friend::MOST {
            return;
        }
        all.push(Friend {
            code: id,
            key: contact.key.to_string(),
            mailbox: contact.mailbox.to_string(),
            name: contact.name.clone(),
            bond: Bond::Wants,
            ..Friend::default()
        });
        self.has_changed = true;
    }

    /// Um arquivo dela, ou meu, mandado por outro dispositivo. As imagens vêm sozinhas.
    fn arrive(
        live: &mut Live,
        count: &mut u32,
        pictures: &mut Pictures,
        (id, name, size): (FileId, &str, u64),
        (is_mine, path): (bool, Option<&Path>),
    ) {
        let place = path.is_none().then(|| pictures.files.for_friend(name, size, false)).flatten();
        if let Some((place, (_, room))) = place.zip(live.link.as_ref()) {
            room.take_file(id, place, false);
        }
        let file = of_friend(Self::next_key(count), (name, size), path);
        let going = path.is_none().then_some(id);
        live.add(Line { file: Some(file), going, ..Line::new(is_mine, String::new(), seconds()) });
    }

    /// Fica no registro, só o nome e o tamanho.
    fn note_file(
        live: &mut Live,
        (who, to): (Option<Who>, Option<Who>),
        (number, name, size): (u32, &str, u64),
    ) {
        live.journal.start();
        live.journal.follow(place(), &live.snapshot.people);
        if let Some(who) = who {
            live.journal.note(place(), What::File { who, to, number, name: name.to_owned(), size });
        }
    }

    #[allow(clippy::too_many_lines)]
    fn follow_friend(
        &mut self,
        key: PublicKey,
        account: &mut Account,
        pictures: &mut Pictures,
        is_away: bool,
    ) {
        let is_open = self.open == Some(key) && !is_away;
        let Some(live) = self.lives.get_mut(&key) else { return };
        // De volta à tela, a conversa aberta está lida.
        if is_open {
            live.unread = 0;
        }
        let Some((link, room)) = &live.link else { return };
        let link = *link;
        // Nesta ordem, o retrato nunca é mais velho que o que aconteceu.
        let events: Vec<_> = std::iter::from_fn(|| room.poll()).collect();
        let mut snapshot = room.snapshot();
        // Só vale quem provou ter a chave do meu amigo.
        snapshot.people.retain(|person| person.identity == Some(key));
        snapshot.people.truncate(1);
        live.snapshot = snapshot;
        for line in live.lines.iter_mut().filter(|line| line.going.is_some()) {
            line.follow(&live.snapshot.transfers);
        }
        if let Some(person) = live.snapshot.people.first().cloned()
            && live.peer != Some(person.id)
        {
            live.peer = Some(person.id);
            live.asleep = None;
            // O que ficou pelo caminho na ligação anterior.
            for line in live.lines.iter_mut().filter(|line| line.is_waiting && !line.is_beyond) {
                line.is_waiting = false;
                line.number = room.say(Some(person.id), line.text.clone());
            }
            let hex = key.to_string();
            let friend = account.settings.friends.iter_mut().find(|it| it.key == hex);
            if let Some(friend) = friend
                && (friend.name != person.name || !friend.waiting.is_empty())
            {
                friend.name = person.name;
                friend.waiting.clear();
                self.has_changed = true;
            }
        }
        let peer = live.peer;
        for event in events {
            match event {
                Event::Said { from, number, text, proof, .. } if Some(from) == peer => {
                    live.journal.start();
                    live.journal.follow(place(), &live.snapshot.people);
                    if let Some(who) = live.journal.who(from).cloned() {
                        let to = Some(account.who());
                        live.journal
                            .note(place(), What::Said { who, to, text: text.clone(), proof });
                    }
                    live.heard = number;
                    live.add(Line::new(false, text, seconds()));
                    live.unread += u32::from(!is_open);
                }
                // Escrita em outro dispositivo meu.
                Event::Echoed { text, .. } => {
                    // Quem responde já leu.
                    live.unread = 0;
                    live.add(Line::new(true, text, seconds()));
                }
                Event::EchoedFile { id, name, size, path, .. } => {
                    live.unread = 0;
                    let to = peer.and_then(|peer| live.journal.who(peer).cloned());
                    Self::note_file(live, (Some(account.who()), to), (id.number, &name, size));
                    let how = (true, path.as_deref());
                    Self::arrive(live, &mut self.count, pictures, (id, &name, size), how);
                }
                Event::FileOffered { id, name, size, group, .. }
                    if peer.is_some() && id.owner == peer =>
                {
                    let to = Some(account.who());
                    live.journal.start();
                    live.journal.follow(place(), &live.snapshot.people);
                    let who = peer.and_then(|peer| live.journal.who(peer).cloned());
                    Self::note_file(live, (who, to), (id.number, &name, size));
                    let part = if group == 0 { id.number } else { group };
                    let is_new = std::mem::replace(&mut live.heard, part) != part;
                    live.unread += u32::from(!is_open && is_new);
                    let how = (false, None);
                    Self::arrive(live, &mut self.count, pictures, (id, &name, size), how);
                }
                Event::FileProven { proof, .. } => {
                    live.journal.note(place(), What::Proven(proof));
                }
                Event::Dozing => {
                    live.asleep = live.snapshot.people.first().cloned();
                    if let Some(desk) = &self.desk {
                        desk.slept(key);
                    }
                }
                Event::Ringing => {
                    if let Some(dialed) = self.dialed.as_mut().filter(|it| it.key == key) {
                        dialed.is_ringing = true;
                    }
                }
                Event::Declined => {
                    if let Some(dialed) = self.dialed.as_mut().filter(|it| it.key == key) {
                        dialed.has_declined = true;
                    }
                }
                Event::Spoke { to: Some(to), proof } if Some(to) == peer => {
                    live.journal.start();
                    live.journal.follow(place(), &live.snapshot.people);
                    if let Content::Text(text) = proof.statement.content.clone() {
                        let (who, to) = (account.who(), live.journal.who(to).cloned());
                        live.journal
                            .note(place(), What::Said { who, to, text, proof: Some(proof) });
                    }
                }
                Event::Called { invite, room } if peer.is_some() => {
                    self.called.retain(|called| called.key != key);
                    self.called.push(Called { key, room, invite, at: Instant::now() });
                }
                // Desistiu, ou atendi em outro dispositivo.
                Event::CallOff | Event::Answered => self.called.retain(|it| it.key != key),
                Event::Listed(key, roster) => account.know(key, *roster),
                Event::Unlinked(roster) => self.is_unlinked |= account.is_out(&roster),
                Event::Over(end) => {
                    self.called.retain(|called| called.key != key);
                    // Um celular que some sem se despedir quase sempre só dormiu. A porta dele diz se foi isso.
                    let person = live.snapshot.people.first();
                    let asleep = person.filter(|it| it.on_phone && end == End::Lost).cloned();
                    if let Some(desk) = &self.desk {
                        if asleep.is_some() {
                            desk.slept(key);
                        }
                        desk.ended(key, link, peer.is_some(), end == End::Closed);
                    }
                    live.asleep = asleep.or(live.asleep.take());
                    live.journal.leave(place());
                    Self::unlink(live);
                    live.link = None;
                    return;
                }
                _ => {}
            }
        }
    }

    pub fn shown(&self, account: &Account, hubs: &Hubs, pictures: &Pictures) -> Vec<Shown> {
        let mut all: Vec<_> = account
            .settings
            .friends
            .iter()
            .filter_map(|friend| {
                let bond = match friend.bond {
                    Bond::Friends => Standing::Friends,
                    Bond::Asked => Standing::Asked,
                    Bond::Wants => Standing::Wants,
                    Bond::Refused => return None,
                };
                let live = key_of(friend).and_then(|key| self.lives.get(&key));
                // A ligação entre nós pode demorar ou cair, e a pessoa continua em um servidor comigo.
                let seen = key_of(friend).and_then(|key| hubs.seen(key));
                let mood = live.and_then(Live::mood).or(seen.map(|(mood, _)| mood));
                let person = live.and_then(Live::person).filter(|_| mood.is_some());
                let about = person.map(|it| match &it.playing {
                    Some(playing) => playing.name.clone(),
                    None => it.phrase.clone(),
                });
                let id = shown_code(&friend.code).to_owned();
                let is_trusted = trust::vouches(&account.settings, &friend.code);
                // Fora, a de um servidor em que os dois estão.
                let face = live.and_then(|live| live.face.clone());
                let face = face.or_else(|| hubs.face_of(key_of(friend)?, pictures));
                Some(Shown {
                    face,
                    code: friend.code.clone(),
                    key: friend.key.clone(),
                    name: if friend.name.is_empty() { id.clone() } else { friend.name.clone() },
                    id,
                    bond,
                    mood: mood.map(Mood::code),
                    on_phone: person.map_or(seen.is_some_and(|it| it.1), |it| it.on_phone),
                    about: about.unwrap_or_default(),
                    unread: live.map_or(0, |live| live.unread),
                    is_trusted,
                    needs_trust: !is_trusted && live.is_some_and(|live| live.is_apart),
                })
            })
            .collect();
        // Quem espera resposta, quem está aqui, e o resto. Dentro de cada parte, pelo nome.
        all.sort_by_cached_key(|it| {
            let part = match (it.bond, it.mood) {
                (Standing::Wants, _) => 0,
                (Standing::Friends, Some(_)) => 1,
                (Standing::Friends, None) => 2,
                (Standing::Asked, _) => 3,
            };
            (part, it.name.to_lowercase())
        });
        all
    }

    /// A conversa à vista.
    pub fn lines(&self) -> Vec<Line> {
        let live = self.open.and_then(|key| self.lives.get(&key));
        live.map(|live| live.lines.clone()).unwrap_or_default()
    }

    /// As insígnias mudaram, e com elas quem está banido.
    pub fn set_medals(&self, medals: &nekoyobu_network::Medals) {
        if let Some(desk) = &self.desk {
            desk.set_medals(medals);
        }
        for (_, room) in self.lives.values().filter_map(|live| live.link.as_ref()) {
            room.set_medals(medals);
        }
    }

    /// Quem escreveu e ainda não li, e quem quer ser meu amigo.
    pub fn alerts(&self, account: &Account) -> Vec<Alert> {
        let alert = |friend: &Friend| {
            let live = self.lives.get(&key_of(friend)?);
            let (about, place, text, count, stamp) = match friend.bond {
                Bond::Wants => (About::Wants, "wants", String::new(), 1, 0),
                Bond::Friends if !lasts(friend.quiet_until.as_ref()) => {
                    let live = live.filter(|live| live.unread > 0)?;
                    let last = live.lines.iter().rev().find(|line| !line.is_mine)?;
                    let text = match &last.file {
                        Some(file) => file.name.clone(),
                        None => marks::plain(&last.text),
                    };
                    // No mesmo segundo, a conta também muda.
                    let stamp = last.at * 1000 + u64::from(live.unread % 1000);
                    (About::Friend, "friend", text, live.unread, stamp)
                }
                _ => return None,
            };
            let name = &friend.name;
            Some(Alert {
                place: format!("{place}:{}", friend.code),
                about,
                title: if name.is_empty() {
                    shown_code(&friend.code).to_owned()
                } else {
                    name.clone()
                },
                text,
                face: live.and_then(|live| live.face.clone()),
                count,
                stamp,
                code: friend.code.clone(),
                hub: None,
                channel: None,
            })
        };
        account.settings.friends.iter().filter_map(alert).collect()
    }

    pub fn rings(&self, account: &Account) -> Vec<Ring> {
        let ring = |called: &Called| {
            let id = code(called.key);
            let friend = account.settings.friends.iter().find(|it| it.code == id)?;
            Some(Ring { code: id, name: friend.name.clone(), room: called.room.clone() })
        };
        self.called.iter().filter_map(ring).collect()
    }

    fn key(account: &Account, id: &str) -> Option<PublicKey> {
        key_of(account.settings.friends.iter().find(|friend| friend.code == id)?)
    }

    /// Abre a conversa com esta pessoa. Vazio, fecha a que houver.
    pub fn talk(&mut self, account: &Account, id: &str) {
        self.open = Self::key(account, id);
        if let Some(live) = self.open.and_then(|key| self.lives.get_mut(&key)) {
            live.unread = 0;
            // Quem abre a conversa quase sempre tem algo a dizer.
            if live.asleep.is_some()
                && let Some((desk, key)) = self.desk.as_ref().zip(self.open)
            {
                desk.rouse(key);
            }
        }
    }

    /// Há algo no meio do caminho: este celular não pode cochilar agora.
    pub fn is_busy(&self) -> bool {
        // Uma ligação que ainda se forma traz o que me acordou.
        let goes = |live: &Live| {
            live.link.is_some() && (live.peer.is_none() || live.lines.iter().any(Line::is_going))
        };
        !self.called.is_empty() || self.dialed.is_some() || self.lives.values().any(goes)
    }

    /// Algo espera por quem cochila: o celular dela pode ter dormido de novo antes de receber.
    fn press(&mut self, key: PublicKey) {
        let Some((live, desk)) = self.lives.get_mut(&key).zip(self.desk.as_ref()) else { return };
        if live.asleep.is_none() || live.link.is_some() {
            live.roused = None;
        } else if live.lines.iter().any(|line| line.is_waiting && !line.is_beyond)
            && live.roused.is_none_or(|at| at.elapsed() > PRESSES)
        {
            live.roused = Some(Instant::now());
            desk.rouse(key);
        }
    }

    /// Vou cochilar, ou acordei para a pessoa.
    pub fn doze(&mut self, on: bool) {
        self.woke = (!on).then(Instant::now);
        let Some(desk) = &self.desk else { return };
        if on {
            for (key, live) in &mut self.lives {
                let Some((link, room)) = live.link.take() else { continue };
                let (was_here, person) = (live.peer.is_some(), live.snapshot.people.first());
                live.asleep = person.filter(|it| it.connected).cloned().or(live.asleep.take());
                Self::unlink(live);
                desk.ended(*key, link, was_here, true);
                // A despedida leva um instante.
                std::thread::spawn(move || room.doze());
            }
        }
        desk.doze(on);
    }

    /// Escreve na conversa aberta. Com a pessoa fora, o texto espera por ela. Os arquivos vão direto de um para
    /// o outro: só com ela aqui.
    pub fn say(
        &mut self,
        account: &mut Account,
        text: &str,
        files: Vec<Outgoing>,
    ) -> Result<(), Trouble> {
        let text = clean_text(text);
        let Some(live) = self.open.and_then(|key| self.lives.get_mut(&key)) else { return Ok(()) };
        let peer = live.peer.filter(|_| live.link.is_some());
        // Quem acabou de cair ainda tem a ligação por um instante, e o arquivo iria para ninguém.
        let is_here = peer.is_some() && live.snapshot.people.iter().any(|it| it.connected);
        if !files.is_empty() && !is_here {
            return Err(Trouble::NotSent);
        }
        let mut group = 0;
        if !text.is_empty() {
            let line = live.link.as_ref().zip(peer);
            group = line.map_or(0, |((_, room), peer)| room.say(Some(peer), text.clone()));
            let is_waiting = group == 0;
            if is_waiting {
                let hex = self.open.map(|key| key.to_string()).unwrap_or_default();
                let friend = account.settings.friends.iter_mut().find(|it| it.key == hex);
                let friend = friend.filter(|it| it.waiting.len() < Friend::MOST_WAITING);
                friend.ok_or(Trouble::NotSent)?.waiting.push(text.clone());
                account.save();
                if live.asleep.is_some()
                    && let Some((desk, key)) = self.desk.as_ref().zip(self.open)
                {
                    desk.rouse(key);
                }
            }
            live.add(Line { is_waiting, number: group, ..Line::new(true, text, seconds()) });
        }
        for file in files {
            let Some(size) = file.size() else { return Err(Trouble::NotSent) };
            let Some((_, room)) = &live.link else { break };
            let id = room.offer_file(peer, file.path.clone(), size, group);
            if group == 0 {
                group = id.number;
            }
            let to = peer.and_then(|peer| live.journal.who(peer).cloned());
            let name = file.name();
            Self::note_file(live, (Some(account.who()), to), (id.number, &name, size));
            let shown = of_friend(Self::next_key(&mut self.count), (&name, size), Some(&file.path));
            let line = Line::new(true, String::new(), seconds());
            live.add(Line { file: Some(shown), going: Some(id), ..line });
        }
        Ok(())
    }

    /// Responde a este amigo sem abrir a conversa dele. Quem responde já leu.
    pub fn reply(&mut self, account: &mut Account, id: &str, text: &str) -> Result<(), Trouble> {
        let Some(key) = Self::key(account, id) else { return Ok(()) };
        let was = self.open.replace(key);
        let said = self.say(account, text, Vec::new());
        self.open = was;
        if let Some(live) = self.lives.get_mut(&key).filter(|_| said.is_ok()) {
            live.unread = 0;
        }
        said
    }

    /// Aceita este arquivo da conversa aberta.
    pub fn take(&mut self, pictures: &mut Pictures, key: &str) {
        let Some(live) = self.open.and_then(|key| self.lives.get_mut(&key)) else { return };
        let found = live.lines.iter().find_map(|line| line.wanted(key));
        let Some(((id, file), (_, room))) = found.zip(live.link.as_ref()) else { return };
        if let Some(place) = pictures.files.for_friend(&file.name, file.size, true) {
            room.take_file(id, place, false);
        }
    }

    /// Chama este amigo para a sala que vai abrir. Falso se ele não está aqui.
    pub fn dial(&mut self, account: &Account, id: &str) -> bool {
        let key = Self::key(account, id);
        let is_here = |key: &PublicKey| {
            self.lives.get(key).is_some_and(|live| {
                live.asleep.is_some() || (live.link.is_some() && live.peer.is_some())
            })
        };
        let key = key.filter(is_here);
        if let Some((desk, key)) = self.desk.as_ref().zip(key) {
            // Sem efeito em quem já está ligado.
            desk.rouse(key);
        }
        self.dialed = key.map(|key| Dialed {
            key,
            at: Instant::now(),
            is_sent: false,
            is_ringing: false,
            has_declined: false,
        });
        key.is_some()
    }

    /// Leva a chamada até ele. `Err` diz por que ela acaba.
    pub fn follow_dialed(&mut self, room: &Snapshot) -> Result<(), Trouble> {
        let Some(dialed) = &mut self.dialed else { return Ok(()) };
        if room.people.iter().any(|person| person.connected) {
            self.dialed = None;
            return Ok(());
        }
        let live = self.lives.get(&dialed.key).filter(|live| live.peer.is_some());
        let line = live.and_then(|live| live.link.as_ref());
        if let (false, Some(invite), Some((_, line))) = (dialed.is_sent, &room.invite, line) {
            line.call(invite, &room.room);
            dialed.is_sent = true;
        }
        if dialed.has_declined {
            self.dialed = None;
            return Err(Trouble::Declined);
        }
        if dialed.at.elapsed() > RINGS {
            self.call_off();
            return Err(Trouble::NoAnswer);
        }
        Ok(())
    }

    /// Desisto da chamada: lá, para de tocar.
    pub fn call_off(&mut self) {
        let Some(dialed) = self.dialed.take().filter(|it| it.is_sent) else { return };
        if let Some((_, room)) = self.lives.get(&dialed.key).and_then(|live| live.link.as_ref()) {
            room.call_off();
        }
    }

    pub fn calling(&self, account: &Account, hubs: &Hubs, pictures: &Pictures) -> Option<Calling> {
        let dialed = self.dialed.as_ref()?;
        let id = code(dialed.key);
        let friend = account.settings.friends.iter().find(|friend| friend.code == id)?;
        let face = self.lives.get(&dialed.key).and_then(|live| live.face.clone());
        Some(Calling {
            name: friend.name.clone(),
            face: face.or_else(|| hubs.face_of(dialed.key, pictures)),
            is_ringing: dialed.is_ringing,
        })
    }

    /// Uma amizade nova com quem não está em nenhum servidor comigo só conversa direto: antes, a pessoa diz se confia.
    fn weighs(account: &mut Account, hubs: &Hubs, id: &str, trusts: bool) -> Result<(), Trouble> {
        // Antes dela: esta já não é das que valiam só por serem amigas.
        trust::settle(&mut account.settings, seconds());
        let is_fine = trusts || hubs.has_bypass(id) || trust::vouches(&account.settings, id);
        if is_fine { Ok(()) } else { Err(Trouble::NeedsTrust) }
    }

    /// Passo a confiar nesta pessoa, ou deixo de confiar. Vale também para a conversa aberta.
    pub fn trust(&mut self, account: &mut Account, id: &str, on: bool) {
        let Some(key) = Self::key(account, id) else { return };
        let friend = account.settings.friends.iter().find(|it| it.code == id);
        let name = friend.map(|it| it.name.clone()).unwrap_or_default();
        set_checked(&mut account.settings.people, (key, &name), on, seconds());
        account.save();
        self.sync(account);
    }

    /// A sala em que vou chamar este amigo. Se a conversa com ele passa por um servidor, ela também.
    pub fn lent(&self, account: &Account, hubs: &Hubs, id: &str) -> Option<Lent> {
        let key = Self::key(account, id)?;
        let person = self.lives.get(&key)?.snapshot.people.first()?;
        let is_relayed = person.path == Some(Way::Relayed);
        is_relayed.then(|| hubs.lend(account, key)).flatten()
    }

    /// Pede amizade a quem tem este ID.
    pub fn befriend(
        &mut self,
        account: &mut Account,
        hubs: &Hubs,
        (words, trusts): (&str, bool),
    ) -> Result<(), Trouble> {
        let id = read_code(words).ok_or(Trouble::BadId)?;
        if id == code(account.key()) {
            return Err(Trouble::OwnId);
        }
        Self::weighs(account, hubs, &id, trusts)?;
        let all = &mut account.settings.friends;
        let is_full = all.len() >= Friend::MOST;
        match all.iter_mut().find(|friend| friend.code == id) {
            // Ela já tinha pedido: basta aceitar.
            Some(friend) if matches!(friend.bond, Bond::Wants | Bond::Refused) => {
                friend.bond = Bond::Friends;
            }
            Some(_) => return Err(Trouble::Already),
            None if is_full => return Err(Trouble::NotSaved),
            None => all.push(Friend { code: id.clone(), bond: Bond::Asked, ..Friend::default() }),
        }
        if trusts {
            trust::vouch(&mut account.settings, &id);
        }
        account.save();
        self.sync(account);
        Ok(())
    }

    /// Responde a um pedido, desiste do meu, ou desfaz a amizade.
    pub fn answer(
        &mut self,
        account: &mut Account,
        hubs: &Hubs,
        id: &str,
        (yes, trusts): (bool, bool),
    ) -> Result<(), Trouble> {
        let all = &account.settings.friends;
        let Some(at) = all.iter().position(|friend| friend.code == id) else { return Ok(()) };
        if yes && all[at].bond == Bond::Wants {
            Self::weighs(account, hubs, id, trusts)?;
            if trusts {
                trust::vouch(&mut account.settings, id);
            }
        }
        let all = &mut account.settings.friends;
        match (all[at].bond, yes) {
            (Bond::Wants, true) => all[at].bond = Bond::Friends,
            // Lembrado, para o mesmo pedido não voltar.
            (Bond::Wants, false) => all[at].bond = Bond::Refused,
            (Bond::Asked | Bond::Friends, false) => drop(all.remove(at)),
            _ => return Ok(()),
        }
        account.save();
        self.sync(account);
        Ok(())
    }

    /// Atende a chamada deste amigo, ou não. Devolve por onde entrar.
    pub fn pick_up(&mut self, account: &Account, id: &str, yes: bool) -> Option<Invite> {
        let key = Self::key(account, id)?;
        let at = self.called.iter().position(|called| called.key == key)?;
        let called = self.called.remove(at);
        if let Some((_, room)) = self.lives.get(&key).and_then(|live| live.link.as_ref()) {
            if yes { room.answered() } else { room.decline() }
        }
        yes.then_some(called.invite)
    }
}

fn book(account: &Account) -> Book {
    let all = &account.settings.friends;
    let friends = all.iter().filter(|friend| friend.bond == Bond::Friends);
    let friends = friends.filter_map(|it| Some((key_of(it)?, it.mailbox.parse().ok()?)));
    let asked = all.iter().filter(|friend| friend.bond == Bond::Asked);
    Book {
        friends: friends.collect(),
        asked: asked.map(|friend| friend.code.clone()).collect(),
        blocked: account.blocked(),
        wary: trust::wary(&account.settings),
        vouched: trust::vouched(&account.settings),
    }
}

/// O que já se conversou neste celular, com cada pessoa.
fn recall(account: &Account) -> HashMap<PublicKey, Vec<Line>> {
    let all = entries(&account.record()).collect();
    gather(all, account.key())
}

/// As conversas destas linhas. As que vieram de outro dispositivo podem estar fora da ordem.
fn gather(mut entries: Vec<Entry>, me: PublicKey) -> HashMap<PublicKey, Vec<Line>> {
    entries.sort_by_key(|entry| entry.at);
    let mut all: HashMap<PublicKey, Vec<Line>> = HashMap::new();
    for entry in entries {
        let Some(key) = partner(&entry, me) else { continue };
        let (who, text, file) = match entry.what {
            What::Said { who, text, .. } => (who, text, None),
            // O registro nunca tem o conteúdo.
            What::File { who, name, size, .. } => {
                let file = of_friend(String::new(), (&name, size), None);
                (who, String::new(), Some(File { is_gone: true, ..file }))
            }
            _ => continue,
        };
        let line = Line { file, ..Line::new(who.key == Some(me), text, entry.at / 1000) };
        all.entry(key).or_default().push(line);
    }
    for lines in all.values_mut() {
        let over = lines.len().saturating_sub(MOST);
        lines.drain(..over);
    }
    all
}

/// Eu, como o registro me conhece.
pub fn myself(name: &str, key: PublicKey) -> Who {
    Who { name: clean_name(name), key: Some(key), address: None, mine: true }
}
