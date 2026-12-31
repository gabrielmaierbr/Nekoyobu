//! Abre uma sala de verdade por alguns segundos, para o app do celular entrar nela: fala em silêncio, conta
//! o que ouve, escreve a quem chega e diz que toca uma música. Com `imagens` no fim, também
//! manda uma tela e uma câmera, e pede a de quem chega. Uso: `sala <segundos> [imagens]`.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use nekoyobu_network::{
    Codec, Event, Feed, MEETING_POINTS, Network, Picture, RadioNote, Room, STUN, STUN_TOO, Sink,
    Stream,
};

/// 10 ms de silêncio, em Opus.
const HUSH: [u8; 3] = [0xF0, 0xFF, 0xFE];

/// O que aparece da música.
const SONG: &str = r#"{"voice":0,"by":"0000000000000000000000000000000000000000000000000000000000000000","title":"Samba da prova","sha256":"","size":0,"lasts":0,"live":true}"#;

/// Dois segundos de uma tela de mentira, em H.264.
const FILM: &[u8] = include_bytes!("tela.h264");
const FILM_FPS: u32 = 15;

struct Counts {
    voice: Arc<AtomicUsize>,
    camera: Arc<AtomicUsize>,
}

/// Cada quadro começa com esta marca.
fn frames() -> Vec<Arc<[u8]>> {
    const MARK: [u8; 5] = [0, 0, 0, 1, 9];
    let marks = FILM.windows(MARK.len()).enumerate().filter(|(_, it)| *it == MARK);
    let mut starts: Vec<_> = marks.map(|(at, _)| at).collect();
    starts.push(FILM.len());
    starts.windows(2).map(|it| FILM[it[0]..it[1]].into()).collect()
}

impl Sink for Counts {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        self.voice.fetch_add(1, Ordering::Relaxed);
        0
    }

    fn picture(&mut self, _: Feed, _: Picture) {
        self.camera.fetch_add(1, Ordering::Relaxed);
    }
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|it| it.parse().ok()).unwrap_or(60);
    let heard = Arc::<AtomicUsize>::default();
    let ear = heard.clone();
    let shows = std::env::args().nth(2).is_some_and(|it| it == "imagens");
    let (seen, frames) = (Arc::<AtomicUsize>::default(), frames());
    let eye = seen.clone();
    let network = Network {
        meeting: MEETING_POINTS.map(str::to_owned).to_vec(),
        stun: [STUN, STUN_TOO].map(str::to_owned).to_vec(),
        ..Network::default()
    };
    let sinks = Box::new(move |_| {
        Box::new(Counts { voice: ear.clone(), camera: eye.clone() }) as Box<dyn Sink>
    });
    let room =
        Room::host(if shows { "Duda" } else { "Ana" }, "Sala", (false, false), network, sinks)
            .expect("a sala não abriu");
    let media = room.media();
    let (start, mut next, mut turn) = (Instant::now(), Instant::now(), 0_u32);
    let mut is_told = false;
    let mut at = 0;
    if shows {
        let stream = Stream { size: (640, 360), fps: 60, has_sound: false };
        room.share(Feed::Screen, Some(stream), 400_000);
        room.share(Feed::Camera, Some(stream), 400_000);
    }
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
                    "{} s: {} ligado={} mudo={} vistos={} ouvidos={} quadros={}",
                    start.elapsed().as_secs(),
                    one.name,
                    one.connected,
                    one.mic_muted,
                    seen.load(Ordering::Relaxed),
                    heard.load(Ordering::Relaxed),
                    one.taste.fps.unwrap_or(0)
                );
            }
        }
        while let Some(event) = room.poll() {
            match event {
                Event::Joined(_) => _ = room.say(None, "boas-vindas".to_owned()),
                Event::ShareStarted(feed, who) if shows => room.watch(feed, who, true),
                // A primeira é sempre completa.
                Event::KeyframeWanted(_) => at = 0,
                Event::Said { text, .. } => println!("escrito: {text}"),
                _ => {}
            }
        }
        // Quem chega depois também fica sabendo dela.
        if turn.is_multiple_of(500) && !shown.people.is_empty() {
            room.radio(None, RadioNote::Bill(SONG.to_owned()));
        }
        if shows && turn.is_multiple_of(100 / FILM_FPS) {
            let frame = &frames[at % frames.len()];
            for feed in Feed::ALL {
                media.picture(feed, nekoyobu_clock::now(), Codec::H264, frame.clone());
            }
            at += 1;
        }
        turn += 1;
        next += Duration::from_millis(10);
        std::thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    room.close();
}
