//! A rádio da chamada, pedida em qualquer canal de texto do servidor. Quem a liga é o computador que toca. Para todos, o som vai pelo robô Aeri e aparece na barra de música. Para quem pediu sozinho, vai
//! como o de uma tela compartilhada.

use std::collections::{HashSet, VecDeque};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use image::ImageReader;
use nekoyobu_hub::{Access, BotKey, Key, Mode, Role, Said, Sleeve, Verse};
use nekoyobu_network::PublicKey;
use nekoyobu_video::{Device, Quality};

use super::{App, Stage};
use crate::booth::{Bill, Booth, News, keys};
use crate::pictures;
use crate::radio::{Ask, Found, Now, Order, Radio, State, Wish, wish};
use crate::sharing::{Choice, Sound};

/// Uma imagem pequena e lenta: o que importa é o som.
const QUALITY: Quality = Quality { height: Some(480), fps: 10 };
const BITRATE: u32 = 600_000;
/// Mais que isto na fila, espera.
const MOST: usize = 30;
const LOOKS: Duration = Duration::from_millis(500);
/// Quanto se espera o servidor aceitar o robô novo.
const ACCEPTS: Duration = Duration::from_secs(8);
const NAME: &str = "Aeri";
/// Lado da capa, em pontos: basta para uma tela com escala.
const COVER: u32 = 112;
/// O ponto da música pode variar isto antes de se contar de novo onde ela está.
const DRIFT: Duration = Duration::from_millis(700);

/// Calada por este tempo, pausada ou sem mais nada na fila, ela se desliga.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A frase de um robô que cuida da rádio sozinho, como o de `bots/radio-vps`. Com o nome de um canal de voz
/// depois, só a dele.
const KEEPER: &str = "!aeri";

/// O que se achou da música que toca, pelo código dela.
type Dressed = (String, Sleeve);

/// Um comando que alguém escreveu, e em que canal.
pub struct Line {
    id: i64,
    channel: i64,
    author: PublicKey,
    text: String,
}

impl From<&Said> for Line {
    fn from(said: &Said) -> Self {
        let (channel, text) = (said.post.channel, said.post.text.clone());
        Self { id: said.id, channel, author: said.author, text }
    }
}

/// Os comandos já lidos desde que entrei neste canal de voz deste servidor.
pub struct Read {
    place: (PublicKey, i64),
    since: i64,
    done: HashSet<i64>,
}

pub struct Station {
    radio: Radio,
    folder: PathBuf,
    /// O servidor, o canal de voz e a conversa dele.
    server: PublicKey,
    voice: i64,
    talk: i64,
    /// Quem pediu para ouvir pela transmissão. `None`: todos, se não há robô.
    listeners: Option<Vec<PublicKey>>,
    /// A janela dele está no ar.
    is_shared: bool,
    looked: Instant,
    /// O robô, e a chave de um que o servidor ainda não aceitou.
    booth: Option<Booth>,
    fresh: Option<(BotKey, Instant)>,
    /// A barra já toca para todos.
    is_public: bool,
    /// A última música de que se contou no chat, pelo código.
    told: String,
    /// A capa e a letra da música deste código, e de onde chegam.
    sleeve: Dressed,
    dressing: Option<Receiver<Dressed>>,
    /// Quando a de agora teria começado.
    began: Option<Instant>,
    /// Desde quando nada toca.
    quiet: Option<Instant>,
    /// Em que canal se fez cada pedido que ainda não teve resposta, na ordem.
    asked: VecDeque<i64>,
    /// As que a última busca mostrou.
    shown: Vec<String>,
    /// Quem quer pular, e que música.
    votes: (String, Vec<PublicKey>),
}

/// Quantos votos pulam a música: mais da metade da chamada.
const fn majority(people: usize) -> usize {
    people / 2 + 1
}

impl Station {
    pub const fn is_shared(&self) -> bool {
        self.is_shared
    }

    /// `at`: o canal em que se pediu, onde vai a resposta.
    fn ask(&mut self, ask: Ask, at: i64) {
        self.radio.ask(ask);
        self.asked.push_back(at);
    }
}

impl App {
    /// A conversa do canal de voz em que estou: o servidor, o canal e a conversa.
    fn call_talk(&self) -> Option<(usize, PublicKey, i64, i64)> {
        let (index, voice) = self.voice_place()?;
        let state = &self.hubs.lives.get(index)?.state;
        let talk = state.voices.iter().find(|it| it.id == voice)?.talk.as_ref()?.id;
        Some((index, state.key?, voice, talk))
    }

    /// O único canal de texto em que ela atende, se quem administra escolheu um.
    fn radio_room(&self) -> Option<i64> {
        let (index, ..) = self.call_talk()?;
        self.hubs.lives[index].state.rules.as_ref()?.radio_room()
    }

    /// Onde se conta o que é de todos da chamada: no canal da rádio ou, sem ele, na conversa dela.
    fn radio_place(&self) -> Option<i64> {
        self.radio_room().or_else(|| self.call_talk().map(|it| it.3))
    }

    fn radio_says(&mut self, text: String) {
        if let Some(place) = self.radio_place() {
            self.radio_answers(place, text);
        }
    }

    /// Onde a pessoa escreveu. Pelo robô, se ele já está no servidor. Em um canal em que nem todos
    /// escrevem ele não entra: no da rádio, responde quem a ligou, e nos outros, a conversa da chamada.
    fn radio_answers(&mut self, at: i64, text: String) {
        let Some((index, server, _, talk)) = self.call_talk() else { return };
        let channels = &self.hubs.lives[index].state.channels;
        let is_open = channels.iter().find(|it| it.id == at).is_some_and(|it| {
            matches!(it.access, None | Some(Access::Everyone))
                && matches!(it.mode, None | Some(Mode::Open))
                && it.circle.is_none()
                && it.locked.is_none()
                && it.slow.unwrap_or(0) == 0
        });
        let is_radio = self.radio_room() == Some(at);
        let at = if is_open || is_radio { at } else { talk };
        let booth = self.station.as_ref().and_then(|it| it.booth.as_ref());
        if let Some(booth) = booth.filter(|_| is_open || !is_radio) {
            booth.say(at, text);
        } else {
            self.post_in_hub(server, at, text, Vec::new(), None);
        }
    }

    /// Os comandos escritos desde a última olhada, meus ou dos outros, na ordem em que chegaram ao
    /// servidor: é a ordem dos pedidos. Vale qualquer canal de texto dele, para quem está na minha chamada.
    fn read_talk(&mut self) {
        let inbox = std::mem::take(&mut self.radio_inbox);
        let Some((index, server, voice, talk)) = self.call_talk() else {
            self.radio_read = None;
            return;
        };
        let state = &self.hubs.lives[index].state;
        let place = (server, voice);
        // O que já estava escrito ao entrar não conta.
        let mut read = self.radio_read.take().filter(|it| it.place == place).unwrap_or_else(|| {
            let talks = state.voices.iter().filter_map(|it| it.talk.as_ref());
            let last = state.channels.iter().chain(talks).map(|it| it.last).max();
            Read { place, since: last.unwrap_or(0), done: HashSet::new() }
        });
        let shown = state.pages.values().flat_map(|it| &it.all);
        let shown = shown.filter(|it| it.id > read.since && it.post.text.starts_with('!'));
        let others = inbox.into_iter().filter(|it| it.0 == server).map(|it| it.1);
        let mut new: Vec<Line> = shown.map(Line::from).chain(others).collect();
        new.retain(|it| it.id > read.since && read.done.insert(it.id));
        new.sort_by_key(|it| it.id);
        let people = state.voices.iter().find(|it| it.id == voice).map(|it| &it.people);
        new.retain(|it| it.channel == talk || people.is_some_and(|all| all.contains(&it.author)));
        self.radio_read = Some(read);
        let room = self.radio_room();
        for line in new {
            if room.is_none_or(|room| room == line.channel) {
                self.radio_hears(&line);
            } else if wish(&line.text) == Some(Wish::Turn) && self.is_me(line.author) {
                self.radio_points(room, line.channel);
            }
        }
    }

    fn is_me(&self, who: PublicKey) -> bool {
        self.identity.as_ref().is_some_and(|it| it.key() == who)
    }

    /// Diz a quem tentou ligá-la em outro lugar onde é.
    fn radio_points(&mut self, room: Option<i64>, at: i64) {
        let Some((index, ..)) = self.call_talk() else { return };
        let channel = room.and_then(|id| self.hubs.lives[index].state.channel(id));
        if let Some(name) = channel.map(|it| it.name.clone()) {
            self.radio_answers(at, (self.t().radio.elsewhere)(&name));
        }
    }

    fn radio_hears(&mut self, line: &Line) {
        let (who, at) = (line.author, line.channel);
        let Some(wish) = wish(&line.text) else { return };
        if self.blocked.iter().any(|(key, _)| *key == who) {
            return;
        }
        let is_mine = self.is_me(who);
        match wish {
            Wish::Turn | Wish::Stop if is_mine && self.station.is_some() => {
                self.close_radio();
                self.radio_answers(at, self.t().radio.off.to_owned());
            }
            Wish::Turn if is_mine => self.open_radio(at),
            wish => self.radio_does(wish, who, is_mine, at),
        }
    }

    fn open_radio(&mut self, at: i64) {
        let Some((index, server, voice, talk)) = self.call_talk() else { return };
        let state = &self.hubs.lives[index].state;
        // Um robô ligado em outro computador, como uma VPS, cuida dela: é ele quem responde.
        let name = state.voices.iter().find(|it| it.id == voice).map(|it| it.name.as_str());
        let keeps = |phrase: &str| {
            let place = phrase.trim().strip_prefix(KEEPER).map(str::trim);
            place.is_some_and(|place| place.is_empty() || Some(place) == name)
        };
        if state.members.iter().any(|it| it.made && it.online && keeps(&it.phrase)) {
            return;
        }
        // A de outra pessoa: uma por chamada.
        if state.music(voice).is_some_and(|(it, _)| state.is_bot(it.by)) {
            self.radio_answers(at, self.t().radio.already.to_owned());
            return;
        }
        let folder = self.store.as_ref().and_then(nekoyobu_storage::Store::folder);
        let folder = folder.unwrap_or_else(|| std::env::temp_dir().join("nekoyobu-radio"));
        let radio = match Radio::open(&folder) {
            Ok(radio) => radio,
            Err(fault) => {
                let t = &self.t().radio;
                self.radio_answers(at, (t.stopped)(fault.words(t)));
                return;
            }
        };
        let folder = folder.join("Aeri");
        self.station = Some(Station {
            radio,
            server,
            voice,
            talk,
            listeners: Some(Vec::new()),
            is_shared: false,
            looked: Instant::now(),
            booth: None,
            fresh: None,
            is_public: false,
            told: String::new(),
            sleeve: Dressed::default(),
            dressing: None,
            began: None,
            quiet: None,
            asked: VecDeque::new(),
            shown: Vec::new(),
            votes: (String::new(), Vec::new()),
            folder,
        });
        self.find_booth(index);
        self.radio_answers(at, self.t().radio.on.to_owned());
    }

    /// O robô deste servidor. Quem o administra cria um na primeira vez.
    fn find_booth(&mut self, index: usize) {
        let place = self.place_of(index);
        let (Some(station), Some(place)) = (&mut self.station, place) else { return };
        let state = &self.hubs.lives[index].state;
        let is_member = |key: &BotKey| {
            let key = key.key().map(|it| it.public());
            state.members.iter().any(|it| it.made && Some(it.key) == key)
        };
        if let Some(key) = keys::find(&station.folder, station.server).filter(is_member) {
            let process = station.radio.process();
            station.booth = Some(Booth::open(place, key, station.voice, process));
            return;
        }
        if state.role < Role::Admin {
            return;
        }
        let Ok(seed) = Key::random_seed() else { return };
        let key = BotKey { address: place.to_string(), server: station.server, seed };
        let Some(public) = key.key().map(|it| it.public()) else { return };
        if keys::save(&station.folder, &key).is_ok() {
            let grades = Vec::new();
            self.hubs.lives[index].ask(nekoyobu_hub::Ask::NewBot {
                key: public,
                name: NAME.into(),
                grades,
            });
            station.fresh = Some((key, Instant::now()));
        }
    }

    pub(super) fn close_radio(&mut self) {
        let Some(station) = self.station.take() else { return };
        if let Stage::Call(call) = &mut self.stage {
            // Se a pessoa já trocou por outra tela, ela continua.
            let sound = call.sharing().map(|it| it.choice.sound.clone());
            if sound == Some(Sound::Programs(vec![station.radio.process()])) {
                call.stop_sharing();
            }
            call.room().set_audience(None);
        }
        self.refresh_tiles();
    }

    fn radio_does(&mut self, wish: Wish, who: PublicKey, is_mine: bool, at: i64) {
        let Some(station) = &self.station else { return };
        let is_public = station.is_public || station.listeners.is_none();
        let is_order = matches!(
            wish,
            Wish::Turn
                | Wish::Stop
                | Wish::Join
                | Wish::JoinGroup
                | Wish::Leave
                | Wish::Volume(_)
                | Wish::Pause
        );
        // Quem ligou a rádio é quem manda nela. Os outros pedem músicas, quando ela toca para todos.
        if !is_mine && (is_order || !is_public) {
            let name = self.identity.as_ref().and_then(|it| self.known_name(it.key()));
            let name = name.unwrap_or_else(|| self.settings.interface.nickname.clone());
            let t = &self.t().radio;
            let words = if is_order { (t.only_owner)(&name) } else { t.not_yet.to_owned() };
            self.radio_answers(at, words);
            return;
        }
        if wish == Wish::Next {
            self.vote(who, Some(at));
            return;
        }
        let t = &self.t().radio;
        let Some(station) = &mut self.station else { return };
        let now = match station.radio.state() {
            State::On(now) => now,
            _ => Now::default(),
        };
        let has_booth = station.booth.is_some() || station.fresh.is_some();
        let is_full = now.up_next.len() >= MOST;
        let mut reply = String::new();
        match wish {
            Wish::Turn | Wish::Stop | Wish::Next => return,
            Wish::Volume(percent) => station.radio.order(Order::Volume(percent)),
            Wish::Join if station.is_public => reply = t.is_public.to_owned(),
            Wish::Join => station.radio.set_aloud(true),
            Wish::JoinGroup if has_booth => {
                station.is_public = true;
                station.listeners = Some(Vec::new());
                station.radio.set_aloud(false);
            }
            Wish::JoinGroup => {
                station.listeners = None;
                station.radio.set_aloud(true);
                reply = t.watch.to_owned();
            }
            Wish::Leave => station.radio.set_aloud(false),
            Wish::Play(_) | Wish::Find(_) | Wish::Pick(_) if is_full => {
                reply = t.full.to_owned();
            }
            Wish::Play(id) => station.ask(Ask::Song(id), at),
            Wish::Find(words) => station.ask(Ask::Find(words), at),
            Wish::Look(words) => station.ask(Ask::Look(words), at),
            Wish::Pick(number) => match station.shown.get(number - 1).cloned() {
                Some(id) => station.ask(Ask::Song(id), at),
                None => reply = t.no_choice.to_owned(),
            },
            Wish::BadLink => {
                reply = t.how.to_owned();
            }
            Wish::Pause => station.radio.order(Order::Pause),
            Wish::Queue if now.up_next.is_empty() => reply = t.empty.to_owned(),
            Wish::Queue => {
                let all = now.up_next.iter().take(10).enumerate();
                let lines = all.map(|(at, it)| format!("{}. {}", at + 1, named(it)));
                reply = lines.collect::<Vec<_>>().join("\n");
            }
        }
        let is_silent = !is_public && !station.is_public && !station.radio.is_aloud();
        if is_silent && reply.is_empty() && matches!(station.radio.state(), State::On(_)) {
            reply = t.nobody.to_owned();
        }
        // Vale só para a janela da rádio: uma tela que a pessoa mostre é de todos.
        if let Some(listeners) = station.is_shared.then(|| station.listeners.clone()) {
            self.with_room(|room| room.set_audience(listeners));
        }
        if !reply.is_empty() {
            self.radio_answers(at, reply);
        }
    }

    /// Várias vezes por segundo, durante a chamada.
    pub(super) fn follow_radio(&mut self) {
        self.read_talk();
        let Some(station) = &self.station else { return };
        let place = self.call_talk().map(|(_, server, voice, _)| (server, voice));
        let is_here = place == Some((station.server, station.voice));
        if !is_here || !matches!(self.stage, Stage::Call(_)) {
            self.close_radio();
            return;
        }
        let state = station.radio.state();
        if let State::Over(why) = state {
            self.close_radio();
            let t = &self.t().radio;
            self.radio_says((t.stopped)(why.words(t)));
            return;
        }
        let State::On(now) = state else { return };
        let Some(station) = &mut self.station else { return };
        let quiet = *station.quiet.get_or_insert_with(Instant::now);
        if now.playing {
            station.quiet = None;
        } else if quiet.elapsed() > IDLE {
            self.close_radio();
            self.radio_says(self.t().radio.off.to_owned());
            return;
        }
        self.dress(&now);
        self.follow_booth(&now);
        self.follow_search();
        let Some(station) = &self.station else { return };
        // Sem ninguém para ouvir por ela, a janela não vai ao ar.
        if station.listeners.as_ref().is_none_or(|it| !it.is_empty()) || station.is_shared {
            self.share_radio();
        }
        let Some(station) = &mut self.station else { return };
        let id = now.song.id.clone().unwrap_or_default();
        if station.votes.0 != id {
            station.votes = (id.clone(), Vec::new());
        }
        if now.playing && !now.song.title.is_empty() && station.told != id {
            station.told = id;
            self.radio_says(announced(&now.song));
        }
        self.count_votes(None);
    }

    /// Procura a capa e a letra de cada música nova, e acompanha em que ponto ela está.
    fn dress(&mut self, now: &Now) {
        let Some(station) = &mut self.station else { return };
        if let Some(found) = station.dressing.as_ref().and_then(|it| it.try_recv().ok()) {
            (station.sleeve, station.dressing) = (found, None);
        }
        let began = Instant::now().checked_sub(Duration::from_millis(now.at()));
        let id = now.song.id.clone().unwrap_or_default();
        let is_near = station.began.zip(began).is_some_and(|(old, new)| {
            old.max(new).duration_since(old.min(new)) < DRIFT && station.sleeve.0 == id
        });
        if !now.playing {
            station.began = None;
        } else if !is_near {
            station.began = began;
        }
        // A duração chega um instante depois do nome.
        if id.is_empty() || station.sleeve.0 == id || now.duration == 0 {
            return;
        }
        station.sleeve = (id.clone(), Sleeve::default());
        let ((tell, found), song, lasts) = (channel(), now.song.clone(), now.duration);
        station.dressing = Some(found);
        std::thread::spawn(move || {
            let reader = nekoyobu_links::Reader::default();
            let mut sleeve = Sleeve::default();
            let cover = song.cover_url.as_deref().and_then(|it| small(&reader.picture(it)?));
            if let Some(cover) = cover {
                sleeve.set_cover(&cover);
            }
            let album = song.album.as_deref().unwrap_or_default();
            let verses = reader.verses((&song.title, &song.artist, album), lasts);
            let verse = |it: nekoyobu_links::Verse| Verse(it.at, it.ends, it.pieces);
            sleeve.verses = verses.unwrap_or_default().into_iter().map(verse).collect();
            let _ = tell.send((id, sleeve.fitting()));
        });
    }

    fn follow_booth(&mut self, now: &Now) {
        let index = self.call_talk().map(|(index, ..)| index);
        let place = index.and_then(|index| self.place_of(index));
        let Some(station) = &mut self.station else { return };
        if let (Some((key, since)), Some(index), Some(place)) = (&station.fresh, index, place) {
            let public = key.key().map(|it| it.public());
            let members = &self.hubs.lives[index].state.members;
            if members.iter().any(|it| Some(it.key) == public) {
                let process = station.radio.process();
                station.booth = Some(Booth::open(place, key.clone(), station.voice, process));
                station.fresh = None;
            } else if since.elapsed() > ACCEPTS {
                (station.fresh, station.is_public) = (None, false);
                let t = &self.t().radio;
                self.radio_says((t.stopped)(t.refused));
                return;
            }
        }
        let Some(booth) = station.booth.as_ref().filter(|_| station.is_public) else { return };
        let title = if now.song.title.is_empty() { NAME.into() } else { named(&now.song) };
        let is_told = now.song.id.as_ref() == Some(&station.sleeve.0);
        let sleeve = if is_told { station.sleeve.1.clone() } else { Sleeve::default() };
        let sleeve =
            Sleeve { at: if now.playing { 0 } else { now.at() }, paused: !now.playing, ..sleeve };
        let next = now.up_next.iter().map(named).collect();
        booth.play(Bill { title, next, sleeve, began: station.began });
        match booth.news() {
            Some(News::Skip(who)) => self.vote(who, None),
            Some(News::Over(why)) => {
                station.booth = None;
                self.close_radio();
                let t = &self.t().radio;
                let off = || t.off.to_owned();
                self.radio_says(why.map_or_else(off, |it| (t.stopped)(it.words(t))));
            }
            None => {}
        }
    }

    /// Alguém da chamada quer pular a música de agora. `at`: onde escreveu, se não foi pela barra.
    fn vote(&mut self, who: PublicKey, at: Option<i64>) {
        let Some(station) = &mut self.station else { return };
        let is_playing = matches!(station.radio.state(), State::On(now) if now.song.id.is_some());
        if is_playing && !station.votes.1.contains(&who) {
            station.votes.1.push(who);
            self.count_votes(Some(at));
        }
    }

    /// Só contam os que estão na chamada agora. Se alguém sai, a conta muda. `voted`: houve
    /// um voto, e onde. A conta aparece para todos, e também para quem votou de outro canal.
    fn count_votes(&mut self, voted: Option<Option<i64>>) {
        let Some((index, _, voice, _)) = self.call_talk() else { return };
        let place = self.radio_place();
        let state = &self.hubs.lives[index].state;
        let people = state.voices.iter().find(|it| it.id == voice).map(|it| &it.people);
        let people: Vec<_> =
            people.into_iter().flatten().filter(|it| !state.is_bot(**it)).copied().collect();
        let Some(station) = &mut self.station else { return };
        let count = station.votes.1.iter().filter(|it| people.contains(it)).count();
        let needed = majority(people.len());
        let words = if count >= needed {
            station.votes.1.clear();
            station.radio.order(Order::Next);
            self.t().radio.skipped.to_owned()
        } else if voted.is_some() {
            (self.t().radio.vote)(&count.to_string(), &needed.to_string())
        } else {
            return;
        };
        if let Some(at) = voted.flatten().filter(|at| Some(*at) != place) {
            self.radio_answers(at, words.clone());
        }
        self.radio_says(words);
    }

    fn follow_search(&mut self) {
        let place = self.radio_place();
        let t = &self.t().radio;
        let Some(station) = &mut self.station else { return };
        let Some(found) = station.radio.found() else { return };
        let at = station.asked.pop_front().unwrap_or(station.talk);
        let reply = match found {
            Found::Silent => t.silent.to_owned(),
            Found::Nothing => t.nothing.to_owned(),
            // A que já toca é contada na chamada quando começa.
            Found::Queued(0, _) if Some(at) == place => return,
            Found::Queued(0, song) => announced(&song),
            Found::Queued(place, song) => (t.queued)(&place.to_string(), &named(&song)),
            Found::Listed(songs) => {
                let songs: Vec<_> = songs.into_iter().take(5).collect();
                let line = |(place, it): (usize, &nekoyobu_links::Song)| {
                    format!("{}. {} · {}", place + 1, it.title, it.about)
                };
                let lines: Vec<_> = songs.iter().enumerate().map(line).collect();
                station.shown = songs.into_iter().map(|it| it.id).collect();
                format!("{}\n{}", lines.join("\n"), t.choose)
            }
        };
        self.radio_answers(at, reply);
    }

    /// Põe a janela dele no ar, uma vez. Se a pessoa trocar por outra tela, só a rádio por ela sai.
    fn share_radio(&mut self) {
        let (Some(station), Stage::Call(call)) = (&mut self.station, &mut self.stage) else {
            return;
        };
        let sound = Sound::Programs(vec![station.radio.process()]);
        let is_mine = call.sharing().is_some_and(|it| it.choice.sound == sound);
        if station.is_shared {
            let is_empty = station.listeners.as_ref().is_some_and(Vec::is_empty);
            if is_mine && !is_empty {
                return;
            }
            // Ninguém mais ouve por ela, ou a pessoa quis mostrar outra coisa.
            if is_mine {
                call.stop_sharing();
            }
            (station.is_shared, station.listeners) = (false, Some(Vec::new()));
            call.room().set_audience(None);
            self.refresh_tiles();
            return;
        }
        if station.looked.elapsed() < LOOKS {
            return;
        }
        station.looked = Instant::now();
        // Uma tela que a pessoa já mostra fica.
        if call.sharing().is_some() {
            station.listeners = Some(Vec::new());
            self.radio_says(self.t().radio.sharing.to_owned());
            return;
        }
        let process = Some(station.radio.process());
        let Some(source) = nekoyobu_video::list().into_iter().find(|it| it.process == process)
        else {
            return;
        };
        station.is_shared = true;
        call.room().set_audience(station.listeners.clone());
        let video = &self.settings.video;
        call.share(Choice {
            source,
            region: None,
            quality: QUALITY,
            format: video.format,
            device: Device::Automatic,
            sound,
            upload: video.upload * 1_000_000,
            bitrate: BITRATE,
            picture: None,
            veil: None,
        });
        self.refresh_tiles();
    }
}

/// O meio da capa, pequeno, como vai a quem ouve.
fn small(cover: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(cover)).with_guessed_format().ok()?;
    reader.limits(pictures::limits());
    let cover = reader.decode().ok()?;
    let side = cover.width().min(cover.height());
    let corner = ((cover.width() - side) / 2, (cover.height() - side) / 2);
    let cover = cover.crop_imm(corner.0, corner.1, side, side).thumbnail_exact(COVER, COVER);
    // Escrita em base64, ela cresce um terço.
    pictures::jpeg(&cover.into_rgba8(), Sleeve::MOST_COVER / 4 * 3)
}

fn announced(song: &crate::radio::Song) -> String {
    match song.artist.as_str() {
        "" => format!("♪ **{}**", song.title),
        artist => format!("♪ **{}** · {artist}", song.title),
    }
}

fn named(song: &crate::radio::Song) -> String {
    match song.artist.as_str() {
        "" => song.title.clone(),
        artist => format!("{} · {artist}", song.title),
    }
}
