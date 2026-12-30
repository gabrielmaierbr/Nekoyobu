//! Uma chamada de voz: a sala, o microfone e as vozes.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use nekoyobu_audio::{Engine, Level, Speaker, Speakers, Volume};
use nekoyobu_network::{End, Event, Invite, Network, PeerId, Room, Sink, Sinks, Snapshot};

use crate::Face;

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
}

impl Call {
    /// `None` se o som não abre.
    pub fn join(invite: Invite, name: &str, network: Network) -> Option<Self> {
        let engine = Engine::start(None, None).ok()?;
        // Sem fone, a voz dos outros sai do alto-falante e volta pelo microfone.
        engine.set_cleaning(true, true);
        let voices = Voices::default();
        let sinks = sinks(engine.speakers(), voices.clone());
        let room = Room::join(invite, name, (false, false), network, sinks);
        let media = room.media();
        engine.send_to(move |at, packet| media.voice(at, packet));
        engine.set_sending(true);
        let name = name.trim().to_owned();
        Some(Self { room, engine, voices, name, is_muted: false, is_deafened: false })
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
        self.engine.set_sending(!self.is_muted);
        self.engine.set_hearing(!self.is_deafened);
        self.room.set_muted(self.is_muted, self.is_deafened);
    }

    pub fn faces(&self, snapshot: &Snapshot) -> Vec<Face> {
        let me = Face {
            name: self.name.clone(),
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
