//! Para as provas daqui e as do programa.

use nekoyobu_network::{Each, Look, Mood, Path, PeerId, Person};

/// Alguém ligado, em silêncio, sem nada de especial.
#[must_use]
pub fn person(id: PeerId, name: &str) -> Person {
    Person {
        id,
        name: name.to_owned(),
        is_host: false,
        connected: true,
        returning: false,
        path: Some(Path::Local),
        address: None,
        mic_muted: false,
        deafened: false,
        reduced: 0,
        round_trip: std::time::Duration::from_millis(14),
        voice_received: 100,
        voice_lost: 0,
        stream: Each::default(),
        mood: Mood::default(),
        phrase: String::new(),
        playing: None,
        listening: None,
        on_phone: false,
        watched: Each::default(),
        watches_me: Each::default(),
        taste: nekoyobu_network::Taste::default(),
        is_on_light: false,
        has_tastes: true,
        watchers: Vec::new(),
        lets_draw: false,
        plays: Vec::new(),
        identity: None,
        unproven: false,
        photo: None,
        motion: None,
        effect: Default::default(),
        banner: Look::default(),
    }
}
