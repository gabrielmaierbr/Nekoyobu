//! A rádio no chat da chamada. Quem a liga é o computador que toca. Para todos, o som vai pelo robô Aeri e aparece na barra de música. Para quem pediu sozinho, vai
//! como o de uma tela compartilhada.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use nekoyobu_hub::{BotKey, Key, Role};
use nekoyobu_network::PublicKey;
use nekoyobu_video::{Device, Quality};

use super::{App, Stage};
use crate::booth::{Bill, Booth, News, keys};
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
}

impl App {
    /// A conversa do canal de voz em que estou: o servidor, o canal e a conversa.
    fn call_talk(&self) -> Option<(usize, PublicKey, i64, i64)> {
        let (index, voice) = self.voice_place()?;
        let state = &self.hubs.lives.get(index)?.state;
        let talk = state.voices.iter().find(|it| it.id == voice)?.talk.as_ref()?.id;
        Some((index, state.key?, voice, talk))
    }

    /// Pelo robô, se ele já está no servidor.
    fn radio_says(&mut self, text: String) {
        let booth = self.station.as_ref().and_then(|it| Some((it.booth.as_ref()?, it.talk)));
        if let Some((booth, talk)) = booth {
            booth.say(talk, text);
        } else if let Some((_, server, _, talk)) = self.call_talk() {
            self.post_in_hub(server, talk, text, Vec::new(), None);
        }
    }

    /// O que se escreveu no chat da minha chamada desde a última olhada, meu ou dos outros, na ordem em
    /// que aparece nele: é a ordem dos pedidos.
    fn read_talk(&mut self) {
        let Some((index, server, _, talk)) = self.call_talk() else {
            self.radio_read = None;
            return;
        };
        let Some(pages) = self.hubs.lives[index].state.pages.get(&talk).filter(|it| it.ready)
        else {
            return;
        };
        let last = pages.all.iter().map(|it| it.id).max().unwrap_or(0);
        let place = (server, talk);
        // O que já estava escrito ao entrar não conta.
        let seen = self.radio_read.filter(|(it, _)| *it == place).map_or(last, |(_, seen)| seen);
        self.radio_read = Some((place, last.max(seen)));
        let new = pages.all.iter().filter(|it| it.id > seen);
        let mut new: Vec<_> = new.map(|it| (it.id, it.author, it.post.text.clone())).collect();
        new.sort_by_key(|it| it.0);
        for (_, who, text) in new {
            self.radio_hears(who, &text);
        }
    }

    fn radio_hears(&mut self, who: PublicKey, text: &str) {
        let Some(wish) = wish(text) else { return };
        if self.blocked.iter().any(|(key, _)| *key == who) {
            return;
        }
        let is_mine = self.identity.as_ref().is_some_and(|it| it.key() == who);
        match wish {
            Wish::Turn if is_mine && self.station.is_some() => {
                self.close_radio();
                self.radio_says(self.t().radio.off.to_owned());
            }
            Wish::Turn if is_mine => self.open_radio(),
            wish => self.radio_does(wish, who, is_mine),
        }
    }

    fn open_radio(&mut self) {
        let Some((index, server, voice, talk)) = self.call_talk() else { return };
        // A de outra pessoa: uma por chamada.
        let state = &self.hubs.lives[index].state;
        if state.music(voice).is_some_and(|(it, _)| state.is_bot(it.by)) {
            self.radio_says(self.t().radio.already.to_owned());
            return;
        }
        let folder = self.store.as_ref().and_then(nekoyobu_storage::Store::folder);
        let folder = folder.unwrap_or_else(|| std::env::temp_dir().join("nekoyobu-radio"));
        let radio = match Radio::open(&folder) {
            Ok(radio) => radio,
            Err(fault) => {
                let t = &self.t().radio;
                self.radio_says((t.stopped)(fault.words(t)));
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
            shown: Vec::new(),
            votes: (String::new(), Vec::new()),
            folder,
        });
        self.find_booth(index);
        self.radio_says(self.t().radio.on.to_owned());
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

    fn radio_does(&mut self, wish: Wish, who: PublicKey, is_mine: bool) {
        let Some(station) = &self.station else { return };
        let is_public = station.is_public || station.listeners.is_none();
        let is_order = matches!(
            wish,
            Wish::Turn | Wish::Join | Wish::JoinGroup | Wish::Leave | Wish::Volume(_) | Wish::Pause
        );
        // Quem ligou a rádio é quem manda nela. Os outros pedem músicas, quando ela toca para todos.
        if !is_mine && (is_order || !is_public) {
            let name = self.identity.as_ref().and_then(|it| self.known_name(it.key()));
            let name = name.unwrap_or_else(|| self.settings.interface.nickname.clone());
            let t = &self.t().radio;
            let words = if is_order { (t.only_owner)(&name) } else { t.not_yet.to_owned() };
            self.radio_says(words);
            return;
        }
        if wish == Wish::Next {
            self.vote(who);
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
            Wish::Turn | Wish::Next => return,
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
            Wish::Play(id) => station.radio.ask(Ask::Song(id)),
            Wish::Find(words) => station.radio.ask(Ask::Find(words)),
            Wish::Look(words) => station.radio.ask(Ask::Look(words)),
            Wish::Pick(at) => match station.shown.get(at - 1) {
                Some(id) => station.radio.ask(Ask::Song(id.clone())),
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
            self.radio_says(reply);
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
            self.radio_says(match now.song.artist.as_str() {
                "" => format!("♪ **{}**", now.song.title),
                artist => format!("♪ **{}** · {artist}", now.song.title),
            });
        }
        self.count_votes(false);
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
        booth.play(Bill { title, next: now.up_next.iter().map(named).collect() });
        match booth.news() {
            Some(News::Skip(who)) => self.vote(who),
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

    /// Alguém da chamada quer pular a música de agora.
    fn vote(&mut self, who: PublicKey) {
        let Some(station) = &mut self.station else { return };
        let is_playing = matches!(station.radio.state(), State::On(now) if now.song.id.is_some());
        if is_playing && !station.votes.1.contains(&who) {
            station.votes.1.push(who);
            self.count_votes(true);
        }
    }

    /// Só contam os que estão na chamada agora. Se alguém sai, a conta muda. `tells`: houve um voto.
    fn count_votes(&mut self, tells: bool) {
        let Some((index, _, voice, _)) = self.call_talk() else { return };
        let state = &self.hubs.lives[index].state;
        let people = state.voices.iter().find(|it| it.id == voice).map(|it| &it.people);
        let people: Vec<_> =
            people.into_iter().flatten().filter(|it| !state.is_bot(**it)).copied().collect();
        let Some(station) = &mut self.station else { return };
        let count = station.votes.1.iter().filter(|it| people.contains(it)).count();
        let needed = majority(people.len());
        if count >= needed {
            station.votes.1.clear();
            station.radio.order(Order::Next);
            self.radio_says(self.t().radio.skipped.to_owned());
        } else if tells {
            let vote = self.t().radio.vote;
            self.radio_says(vote(&count.to_string(), &needed.to_string()));
        }
    }

    fn follow_search(&mut self) {
        let t = &self.t().radio;
        let Some(station) = &mut self.station else { return };
        let Some(found) = station.radio.found() else { return };
        let reply = match found {
            Found::Silent => t.silent.to_owned(),
            Found::Nothing => t.nothing.to_owned(),
            // A que já toca é contada quando começa.
            Found::Queued(0, _) => return,
            Found::Queued(at, song) => (t.queued)(&at.to_string(), &named(&song)),
            Found::Listed(songs) => {
                let songs: Vec<_> = songs.into_iter().take(5).collect();
                let line = |(at, it): (usize, &nekoyobu_links::Song)| {
                    format!("{}. {} · {}", at + 1, it.title, it.about)
                };
                let lines: Vec<_> = songs.iter().enumerate().map(line).collect();
                station.shown = songs.into_iter().map(|it| it.id).collect();
                format!("{}\n{}", lines.join("\n"), t.choose)
            }
        };
        self.radio_says(reply);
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

fn named(song: &crate::radio::Song) -> String {
    match song.artist.as_str() {
        "" => song.title.clone(),
        artist => format!("{} · {artist}", song.title),
    }
}
