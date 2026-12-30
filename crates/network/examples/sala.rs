//! Abre uma sala de verdade por alguns segundos, para o app do celular entrar nela: fala em silêncio, e conta
//! o que ouve. Uso: `sala <segundos>`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nekoyobu_network::{MEETING_POINTS, Network, Room, STUN, STUN_TOO, Sink};

/// 10 ms de silêncio, em Opus.
const HUSH: [u8; 3] = [0xF0, 0xFF, 0xFE];

struct Counts(Arc<AtomicUsize>);

impl Sink for Counts {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        self.0.fetch_add(1, Ordering::Relaxed);
        0
    }
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|it| it.parse().ok()).unwrap_or(60);
    let heard = Arc::<AtomicUsize>::default();
    let ear = heard.clone();
    let network = Network {
        meeting: MEETING_POINTS.map(str::to_owned).to_vec(),
        stun: [STUN, STUN_TOO].map(str::to_owned).to_vec(),
        ..Network::default()
    };
    let sinks = Box::new(move |_| Box::new(Counts(ear.clone())) as Box<dyn Sink>);
    let room = Room::host("Ana", "Sala", (false, false), network, sinks).expect("a sala não abriu");
    let media = room.media();
    let (start, mut next, mut turn) = (Instant::now(), Instant::now(), 0_u32);
    let mut is_told = false;
    while start.elapsed() < Duration::from_secs(seconds) {
        media.voice(nekoyobu_clock::now(), &HUSH);
        let shown = room.snapshot();
        if let (false, Some(invite)) = (is_told, &shown.invite) {
            println!("convite {invite}");
            is_told = true;
        }
        if turn.is_multiple_of(200) {
            for one in &shown.people {
                println!(
                    "{} s: {} ligado={} mudo={} ouvidos={}",
                    start.elapsed().as_secs(),
                    one.name,
                    one.connected,
                    one.mic_muted,
                    heard.load(Ordering::Relaxed)
                );
            }
        }
        while room.poll().is_some() {}
        turn += 1;
        next += Duration::from_millis(10);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    room.close();
}
