//! Uma chamada de voz: a sala, o microfone e as vozes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nekoyobu_audio::{Engine, Level, Speaker, Speakers, Volume};
use nekoyobu_core::people::{is_blocked, volume_of};
use nekoyobu_hub::Doing;
use nekoyobu_network::{
    About, Codec, End, Event, Feed, Invite, Keeping, Key, Network, PeerId, Person, Picture,
    PublicKey, Room, Sink, Sinks, Snapshot, Stream, Taste,
};
use nekoyobu_storage::Settings;
use serde::Serialize;

use crate::Face;
use crate::hubs::Entry;
use crate::pictures::Pictures;
use crate::reach::{Reach, below, least, sized};
use crate::screens::Screens;

/// De cada voz que chega, o quanto ela fala, e o volume que escolhi.
type Voices = Arc<Mutex<HashMap<PeerId, (Level, Volume)>>>;

/// Da minha câmera, o que se manda por segundo para cada ponto da imagem, em centésimos de bit.
const RICHNESS: u64 = 7;
/// E o que ela pode usar da internet do celular, para todos juntos, em bits por segundo.
const MOST_SENT: u32 = 6_000_000;
const LEAST_SENT: u32 = 300_000;
/// Várias pessoas pedem uma imagem completa quase juntas: uma serve a todas.
const WHOLE_EVERY: Duration = Duration::from_millis(700);

/// O que este celular mostra, e onde.
#[derive(Clone, Default)]
pub struct Eyes {
    pub screens: Screens,
    /// Além do H.264, que todos abrem.
    pub plays: Vec<Codec>,
    /// Até onde o aparelho vai.
    pub reach: Reach,
}

/// Quem transmite demora até dez segundos para baixar: antes disso, a que chega ainda é a de antes.
const SETTLES: Duration = Duration::from_secs(14);

/// O que os outros pedem da minha câmera.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Wish {
    pub is_watched: bool,
    /// Em bits por segundo.
    pub bitrate: u32,
    /// Cresce quando alguém precisa de uma imagem completa.
    pub keyframes: u32,
}

struct Incoming {
    id: PeerId,
    voice: Option<Speaker>,
    /// Aberto só quando a tela dela traz som.
    sound: Option<Speaker>,
    speakers: Speakers,
    screens: Screens,
}

impl Sink for Incoming {
    fn voice(&mut self, sequence: u64, packet: &[u8], captured_at: u64) -> u32 {
        self.voice.as_mut().map_or(0, |voice| voice.play(sequence, packet, captured_at))
    }

    fn sound(&mut self, sequence: u64, packet: &[u8], captured_at: u64) {
        if self.sound.is_none() {
            self.sound = self.speakers.add_screen(self.screens.volume(self.id)).ok();
        }
        if let Some(sound) = &mut self.sound {
            sound.play(sequence, packet, captured_at);
        }
    }

    fn picture(&mut self, feed: Feed, picture: Picture) {
        self.screens.show((feed, self.id), picture);
    }
}

fn lock(voices: &Voices) -> MutexGuard<'_, HashMap<PeerId, (Level, Volume)>> {
    voices.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sinks(speakers: Speakers, voices: Voices, screens: Screens) -> Sinks {
    Box::new(move |id| {
        let (level, volume) = (Level::default(), Volume::default());
        lock(&voices).insert(id, (level.clone(), volume.clone()));
        Box::new(Incoming {
            id,
            voice: speakers.add(level, volume, Volume::default()).ok(),
            sound: None,
            speakers: speakers.clone(),
            screens: screens.clone(),
        })
    })
}

/// O da tela desta pessoa, como escolhi aqui ou no computador.
fn screen_volume(settings: &Settings, person: &Person) -> u16 {
    let key = person.identity.map(|key| key.to_string());
    let known = settings.people.iter().find(|known| Some(&known.key) == key.as_ref());
    known.map_or(100, |it| if it.screen_off { 0 } else { it.screen.unwrap_or(100) })
}

pub struct Call {
    room: Room,
    engine: Engine,
    voices: Voices,
    name: String,
    pub is_muted: bool,
    pub is_deafened: bool,
    /// A administração do servidor me calou.
    is_hushed: bool,
    /// Quem não se ouve.
    unheard: HashSet<PeerId>,
    /// Quem bloqueei, como contei à sala.
    blocked: Vec<PublicKey>,
    /// O que aconteceu e ainda não foi visto.
    news: Vec<Event>,
    screens: Screens,
    /// O que recebo agora, e o tamanho de cada uma.
    seen: HashMap<(Feed, PeerId), (u32, u32)>,
    /// A tela a que quero assistir: uma por vez. As câmeras aparecem sozinhas, menos estas.
    watching: Option<PeerId>,
    hidden: HashSet<PeerId>,
    /// O máximo que quero receber de cada tela, como a rede já sabe.
    taste: Taste,
    reach: Reach,
    /// O máximo de linhas da tela a que assisto, depois de ela não aparecer com mais.
    ceiling: Option<u32>,
    /// Quando pedi menos por isso.
    stepped: Option<Instant>,
    /// Nem a menor aparece.
    is_dark: bool,
    /// Já pedi a todos só H.264, até o fim da chamada.
    is_plain: bool,
    lens: Lens,
}

/// A minha câmera, como os outros a veem.
#[derive(Default)]
struct Lens {
    stream: Option<Stream>,
    /// O que já contei a eles.
    told: Option<(Stream, u32)>,
    keyframes: u32,
    /// Alguém pediu uma completa, e quando a última foi.
    is_asked: bool,
    given: Option<Instant>,
}

impl Call {
    /// Entra com um convite. `None` se o som não abre.
    pub fn join(invite: Invite, name: &str, network: Network, eyes: &Eyes) -> Option<Self> {
        Self::open(name, eyes, |sinks| Room::join(invite, name, (false, false), network, sinks))
    }

    /// Volta a uma sala. Entra se houver alguém nela, e se não, a abre.
    pub fn reopen(
        (key, about): (Key, About),
        name: &str,
        network: Network,
        eyes: &Eyes,
    ) -> Option<Self> {
        Self::open(name, eyes, |sinks| {
            Room::reopen(key, about, name, (false, false), network, sinks)
        })
    }

    /// Abre uma sala daqui, para chamar um amigo.
    pub fn host(about: About, name: &str, network: Network, eyes: &Eyes) -> Option<Self> {
        Self::try_open(name, eyes, |sinks| {
            Room::host(name, about, (false, false), network, sinks).ok()
        })
    }

    /// Com a terceira pessoa, ela vira uma sala como as outras: quem a abriu pode reabri-la.
    pub fn follow_company(&self, snapshot: &Snapshot) -> bool {
        let count = snapshot.people.iter().filter(|person| person.connected).count();
        let is_group = snapshot.is_host && count > 1;
        if is_group {
            self.room.keep(Keeping::Owner);
        }
        is_group
    }

    /// Em um canal de voz. Quem chega primeiro abre a chamada.
    pub fn sit(entry: Entry, name: &str, eyes: &Eyes) -> Option<Self> {
        let Entry { key, about, network } = entry;
        Self::open(name, eyes, |sinks| {
            Room::reopen(key, about, name, (false, false), network, sinks)
        })
    }

    fn open(name: &str, eyes: &Eyes, enter: impl FnOnce(Sinks) -> Room) -> Option<Self> {
        Self::try_open(name, eyes, |sinks| Some(enter(sinks)))
    }

    fn try_open(
        name: &str,
        eyes: &Eyes,
        enter: impl FnOnce(Sinks) -> Option<Room>,
    ) -> Option<Self> {
        let engine = Engine::start(None, None).ok()?;
        // Sem fone, a voz dos outros sai do alto-falante e volta pelo microfone.
        engine.set_cleaning(true, true);
        let voices = Voices::default();
        let sinks = sinks(engine.speakers(), voices.clone(), eyes.screens.clone());
        let room = enter(sinks)?;
        let media = room.media();
        eyes.screens.connect(room.media());
        room.set_plays([&[Codec::H264], &*eyes.plays].concat());
        engine.send_to(move |at, packet| media.voice(at, packet));
        engine.set_sending(true);
        let name = name.trim().to_owned();
        Some(Self {
            room,
            engine,
            voices,
            name,
            is_muted: false,
            is_deafened: false,
            is_hushed: false,
            unheard: HashSet::new(),
            blocked: Vec::new(),
            news: Vec::new(),
            screens: eyes.screens.clone(),
            seen: HashMap::new(),
            watching: None,
            hidden: HashSet::new(),
            taste: Taste::default(),
            reach: eyes.reach,
            ceiling: None,
            stepped: None,
            is_dark: false,
            is_plain: false,
            lens: Lens::default(),
        })
    }

    /// Devolve por que acabou, se acabou.
    pub fn follow(&mut self) -> Option<End> {
        while let Some(event) = self.room.poll() {
            match event {
                Event::Over(end) => return Some(end),
                Event::Left(id) => {
                    lock(&self.voices).remove(&id);
                    self.hidden.remove(&id);
                    self.watching.take_if(|it| *it == id);
                }
                // A que voltar depois disto é outra: espera a pessoa querer assistir.
                Event::ShareEnded(feed, id) => {
                    self.stop_seeing((feed, id));
                    if feed == Feed::Screen {
                        self.watching.take_if(|it| *it == id);
                    }
                }
                Event::KeyframeWanted(Feed::Camera) => self.lens.is_asked = true,
                event => self.news.push(event),
            }
        }
        None
    }

    pub fn set_medals(&self, medals: &nekoyobu_network::Medals) {
        self.room.set_medals(medals);
    }

    pub fn snapshot(&self) -> Snapshot {
        self.room.snapshot()
    }

    /// O que aconteceu desde a última vez.
    pub fn news(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.news)
    }

    pub const fn room(&self) -> &Room {
        &self.room
    }

    pub fn speakers(&self) -> Speakers {
        self.engine.speakers()
    }

    pub fn has_microphone(&self) -> bool {
        self.engine.has_microphone()
    }

    pub fn mute(&mut self, on: bool) {
        self.is_muted = on;
        // Falar de novo é também voltar a ouvir, como no computador.
        self.is_deafened &= on;
        self.apply();
    }

    pub fn deafen(&mut self, on: bool) {
        (self.is_deafened, self.is_muted) = (on, on);
        self.apply();
    }

    fn apply(&self) {
        let is_silent = self.is_muted || self.is_hushed;
        self.engine.set_sending(!is_silent);
        self.engine.set_hearing(!self.is_deafened);
        self.room.set_muted(is_silent, self.is_deafened);
    }

    /// Assiste à tela desta pessoa, no lugar da que houver, ou para.
    pub fn watch(&mut self, person: PeerId, on: bool) {
        self.watching = on.then_some(person);
        (self.ceiling, self.stepped, self.is_dark) = (None, None, false);
    }

    /// A minha câmera está no ar.
    pub const fn is_on_air(&self) -> bool {
        self.lens.stream.is_some()
    }

    /// Pede a próxima música a quem ligou a rádio nesta sala.
    pub fn ask_next(&self, from: PeerId) {
        self.room.radio(Some(from), nekoyobu_network::RadioNote::Skip);
    }

    /// A tela a que assisto, como ela sai de lá.
    fn watched(&self) -> Option<(PeerId, Stream, bool)> {
        let people = self.room.snapshot().people;
        let person = people.into_iter().find(|it| self.watching == Some(it.id))?;
        Some((person.id, person.stream.screen?, person.has_tastes))
    }

    /// O que a pessoa escolheu, e nunca mais do que este celular abre.
    pub fn set_taste(&mut self, taste: Taste) {
        let taste = match self.watched() {
            Some((id, stream, can_ask)) => {
                let most = self.reach.taste(stream.size, stream.fps, self.ceiling);
                let now = least(taste, most);
                let lines = now.height.unwrap_or(stream.size.1).min(stream.size.1);
                let is_dark = self.screens.is_dark((Feed::Screen, id));
                let next = below(lines).filter(|_| can_ask);
                self.is_dark = is_dark && next.is_none();
                let is_settled = self.stepped.is_none_or(|at| at.elapsed() > SETTLES);
                if is_dark && is_settled && next.is_some() {
                    // Chega, e nada aparece: pede a de um degrau abaixo.
                    (self.ceiling, self.stepped) = (next, Some(Instant::now()));
                }
                least(taste, self.reach.taste(stream.size, stream.fps, self.ceiling))
            }
            None => taste,
        };
        if std::mem::replace(&mut self.taste, taste) != taste {
            self.room.set_taste(taste);
        }
    }

    /// Vê a câmera desta pessoa, ou não. Vale também se ela desligar e ligar de novo.
    pub fn see(&mut self, person: PeerId, on: bool) {
        if on {
            self.hidden.remove(&person)
        } else {
            self.hidden.insert(person)
        };
    }

    fn stop_seeing(&mut self, id: (Feed, PeerId)) {
        if self.seen.remove(&id).is_some() {
            self.screens.set_active(id, None);
        }
    }

    /// Pede as imagens que estão à vista, e larga as outras. Fora da tela, nenhuma: seria gastar a internet
    /// do celular à toa. `is_small`: a chamada é só uma barra, sem lugar para as câmeras. A tela a que assisto
    /// continua, pelo som dela.
    pub fn follow_screens(&mut self, is_away: bool, is_small: bool) {
        let mut wanted = HashMap::new();
        for person in self.room.snapshot().people {
            let is_hidden =
                is_away || person.identity.is_some_and(|key| self.blocked.contains(&key));
            for feed in Feed::ALL {
                let is_wanted = match feed {
                    Feed::Screen => self.watching == Some(person.id),
                    Feed::Camera => !is_small && !self.hidden.contains(&person.id),
                };
                if let Some(stream) = person.stream[feed].filter(|_| is_wanted && !is_hidden) {
                    // Quem abre a imagem precisa saber o tamanho em que ela vem, e não o de onde saiu.
                    let lines =
                        self.taste.height.filter(|_| feed == Feed::Screen && person.has_tastes);
                    let size = lines.map_or(stream.size, |lines| sized(stream.size, lines));
                    wanted.insert((feed, person.id), size);
                }
            }
        }
        let old: Vec<_> =
            self.seen.keys().filter(|id| !wanted.contains_key(*id)).copied().collect();
        for id in old {
            self.stop_seeing(id);
            self.room.watch(id.0, id.1, false);
        }
        for (id, size) in wanted {
            let was = self.seen.insert(id, size);
            if was != Some(size) {
                self.screens.set_active(id, Some(size));
            }
            if was.is_none() {
                self.room.watch(id.0, id.1, true);
            }
        }
        if !self.is_plain && self.screens.is_blind() {
            self.is_plain = true;
            self.room.set_plays(vec![Codec::H264]);
        }
        for (feed, person) in self.screens.overdue() {
            self.room.watch_again(feed, person);
        }
    }

    /// A minha câmera está no ar, com este tamanho. `None` a desliga.
    pub const fn set_lens(&mut self, stream: Option<Stream>) {
        self.lens.stream = stream;
    }

    /// Conta aos outros da minha câmera, e devolve o que eles pedem dela. Fora da tela, o Android a para.
    pub fn follow_lens(&mut self, is_away: bool) -> Option<Wish> {
        let now = self.lens.stream.filter(|_| !is_away);
        let snapshot = self.room.snapshot();
        let watching = snapshot.people.iter().filter(|person| person.watches_me.camera).count();
        let target = now.map_or(0, |Stream { size, fps, .. }| {
            let points = u64::from(size.0) * u64::from(size.1) * u64::from(fps);
            u32::try_from(points * RICHNESS / 100).unwrap_or(MOST_SENT)
        });
        let told = now.map(|stream| (stream, target));
        if self.lens.told != told {
            self.room.share(Feed::Camera, now, target);
            self.lens.told = told;
        }
        now?;
        if self.lens.is_asked && self.lens.given.is_none_or(|at| at.elapsed() > WHOLE_EVERY) {
            (self.lens.is_asked, self.lens.given) = (false, Some(Instant::now()));
            self.lens.keyframes += 1;
        }
        let part = MOST_SENT / u32::try_from(watching.max(1)).unwrap_or(1);
        let limit = snapshot.video_limit.camera.unwrap_or(target);
        Some(Wish {
            is_watched: watching > 0,
            bitrate: target.min(part).min(limit).max(LEAST_SENT),
            keyframes: self.lens.keyframes,
        })
    }

    /// O que os outros membros veem de mim na lista de canais.
    pub fn doing(&self) -> Doing {
        Doing { muted: self.is_muted, deaf: self.is_deafened, ..Doing::default() }
    }

    pub fn set_only(&self, only: Vec<PublicKey>, secret: String) {
        self.room.set_only(only, secret);
    }

    /// Quem a administração calou: o programa de cada um os ignora, e não só o deles. E o que escolhi sobre
    /// cada um: quem bloqueei não se ouve, e os outros saem no volume deles.
    pub fn hush(&mut self, keys: &[PublicKey], is_me: bool, settings: &Settings) {
        if std::mem::replace(&mut self.is_hushed, is_me) != is_me {
            self.apply();
        }
        let blocked: Vec<_> = nekoyobu_core::people::blocked(&settings.people);
        let blocked: Vec<_> = blocked.into_iter().map(|(key, _)| key).collect();
        if self.blocked != blocked {
            self.room.set_blocked(blocked.clone());
            self.blocked = blocked;
        }
        let mut unheard = HashSet::new();
        let voices = lock(&self.voices);
        for person in self.room.snapshot().people {
            let is_hushed = person.identity.is_some_and(|key| keys.contains(&key));
            let volume = if is_hushed || is_blocked(&settings.people, &person) {
                0
            } else {
                volume_of(&settings.people, &settings.audio, &person)
            };
            if let Some((_, level)) = voices.get(&person.id) {
                level.set_percent(volume);
            }
            if volume == 0 {
                unheard.insert(person.id);
            }
            self.screens.volume(person.id).set_percent(screen_volume(settings, &person));
        }
        drop(voices);
        if self.unheard != unheard {
            self.room.set_unheard(unheard.clone());
            self.unheard = unheard;
        }
    }

    /// `mine` é a minha foto.
    pub fn faces(
        &self,
        snapshot: &Snapshot,
        (mine, moving): (Option<String>, Option<String>),
        pictures: &mut Pictures,
        settings: Option<&Settings>,
    ) -> Vec<Face> {
        let me = Face {
            name: self.name.clone(),
            face: mine,
            motion: moving,
            is_me: true,
            connected: true,
            speaking: !self.is_muted && self.engine.mic_level().is_speaking(),
            muted: self.is_muted,
            deafened: self.is_deafened,
            delay: 0,
            id: 0,
            key: None,
            volume: 100,
            screen: None,
            screen_fps: None,
            camera: None,
            is_watched: false,
            is_seen: false,
            screen_volume: 100,
            glimpse: None,
            is_dark: false,
        };
        let voices = lock(&self.voices);
        let is_shown =
            |it: &&Person| settings.is_none_or(|settings| !is_blocked(&settings.people, it));
        let others = snapshot.people.iter().filter(is_shown).map(|person| Face {
            name: person.name.clone(),
            face: person.photo.as_ref().and_then(|photo| pictures.keep(photo)),
            motion: person.motion.as_ref().and_then(|motion| pictures.keep(motion)),
            is_me: false,
            connected: person.connected,
            speaking: !person.mic_muted
                && voices.get(&person.id).is_some_and(|it| it.0.is_speaking()),
            muted: person.mic_muted,
            deafened: person.deafened,
            delay: u32::try_from(person.round_trip.as_millis()).unwrap_or(u32::MAX),
            id: person.id.0,
            key: person.identity.map(|key| key.to_string()),
            volume: settings.map_or(100, |it| volume_of(&it.people, &it.audio, person)),
            screen: person.stream.screen.map(|it| it.size),
            screen_fps: person.stream.screen.filter(|_| person.has_tastes).map(|it| it.fps),
            camera: person.stream.camera.map(|it| it.size),
            is_watched: self.watching == Some(person.id),
            is_seen: !self.hidden.contains(&person.id),
            screen_volume: settings.map_or(100, |it| screen_volume(it, person)),
            glimpse: None,
            is_dark: self.is_dark && self.watching == Some(person.id),
        });
        std::iter::once(me).chain(others).collect()
    }

    pub fn leave(self) {
        self.screens.disconnect();
        self.room.leave();
    }
}
