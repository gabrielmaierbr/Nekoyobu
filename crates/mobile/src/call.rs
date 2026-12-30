//! Uma chamada de voz: a sala, o microfone e as vozes.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nekoyobu_audio::{Engine, Level, Speaker, Speakers, Volume};
use nekoyobu_hub::Doing;
use nekoyobu_network::{
    About, End, Event, Invite, Keeping, Key, Network, PeerId, PublicKey, Room, Sink, Sinks,
    Snapshot,
};

use crate::Face;
use crate::hubs::Entry;
use crate::pictures::Pictures;

/// O volume de cada voz que chega.
type Voices = Arc<Mutex<HashMap<PeerId, Level>>>;

struct Incoming(Option<Speaker>);

impl Sink for Incoming {
    fn voice(&mut self, sequence: u64, packet: &[u8], captured_at: u64) -> u32 {
        self.0.as_mut().map_or(0, |voice| voice.play(sequence, packet, captured_at))
    }
}

fn lock(voices: &Voices) -> MutexGuard<'_, HashMap<PeerId, Level>> {
    voices.lock().unwrap_or_else(PoisonError::into_inner)
}

fn sinks(speakers: Speakers, voices: Voices) -> Sinks {
    Box::new(move |id| {
        let level = Level::default();
        lock(&voices).insert(id, level.clone());
        Box::new(Incoming(speakers.add(level, Volume::default(), Volume::default()).ok()))
    })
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
}

impl Call {
    /// Entra com um convite. `None` se o som não abre.
    pub fn join(invite: Invite, name: &str, network: Network) -> Option<Self> {
        Self::open(name, |sinks| Room::join(invite, name, (false, false), network, sinks))
    }

    /// Volta a uma sala. Entra se houver alguém nela, e se não, a abre.
    pub fn reopen((key, about): (Key, About), name: &str, network: Network) -> Option<Self> {
        Self::open(name, |sinks| Room::reopen(key, about, name, (false, false), network, sinks))
    }

    /// Abre uma sala daqui, para chamar um amigo.
    pub fn host(about: About, name: &str, network: Network) -> Option<Self> {
        Self::try_open(name, |sinks| Room::host(name, about, (false, false), network, sinks).ok())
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
    pub fn sit(entry: Entry, name: &str) -> Option<Self> {
        let Entry { key, about, network } = entry;
        Self::open(name, |sinks| Room::reopen(key, about, name, (false, false), network, sinks))
    }

    fn open(name: &str, enter: impl FnOnce(Sinks) -> Room) -> Option<Self> {
        Self::try_open(name, |sinks| Some(enter(sinks)))
    }

    fn try_open(name: &str, enter: impl FnOnce(Sinks) -> Option<Room>) -> Option<Self> {
        let engine = Engine::start(None, None).ok()?;
        // Sem fone, a voz dos outros sai do alto-falante e volta pelo microfone.
        engine.set_cleaning(true, true);
        let voices = Voices::default();
        let sinks = sinks(engine.speakers(), voices.clone());
        let room = enter(sinks)?;
        let media = room.media();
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
        })
    }

    /// Devolve por que acabou, se acabou.
    pub fn follow(&mut self) -> Option<End> {
        while let Some(event) = self.room.poll() {
            match event {
                Event::Over(end) => return Some(end),
                Event::Left(id) => _ = lock(&self.voices).remove(&id),
                _ => {}
            }
        }
        None
    }

    pub fn snapshot(&self) -> Snapshot {
        self.room.snapshot()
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

    /// O que os outros membros veem de mim na lista de canais.
    pub fn doing(&self) -> Doing {
        Doing { muted: self.is_muted, deaf: self.is_deafened, ..Doing::default() }
    }

    pub fn set_only(&self, only: Vec<PublicKey>, secret: String) {
        self.room.set_only(only, secret);
    }

    /// Quem a administração calou: o programa de cada um os ignora, e não só o deles.
    pub fn hush(&mut self, keys: &[PublicKey], is_me: bool) {
        if std::mem::replace(&mut self.is_hushed, is_me) != is_me {
            self.apply();
        }
        let people = self.room.snapshot().people;
        let is_in = |key: Option<PublicKey>| key.is_some_and(|key| keys.contains(&key));
        let unheard = people.iter().filter(|it| is_in(it.identity)).map(|it| it.id).collect();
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
        };
        let voices = lock(&self.voices);
        let others = snapshot.people.iter().map(|person| Face {
            name: person.name.clone(),
            face: person.photo.as_ref().and_then(|photo| pictures.keep(photo)),
            motion: person.motion.as_ref().and_then(|motion| pictures.keep(motion)),
            is_me: false,
            connected: person.connected,
            speaking: !person.mic_muted && voices.get(&person.id).is_some_and(Level::is_speaking),
            muted: person.mic_muted,
            deafened: person.deafened,
            delay: u32::try_from(person.round_trip.as_millis()).unwrap_or(u32::MAX),
        });
        std::iter::once(me).chain(others).collect()
    }

    pub fn leave(self) {
        self.room.leave();
    }
}
