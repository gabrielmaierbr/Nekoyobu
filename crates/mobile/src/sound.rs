//! O que toca na chamada além das vozes: a música de um robô ou da rádio de alguém da sala, e os sons do grupo.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nekoyobu_audio::{Music as Playing, Speakers, Volume, jingle, note};
use nekoyobu_hub::{Music, Piece, Sound, Stream, fetch};
use nekoyobu_network::{PeerId, RadioNote};
use serde::Serialize;

use crate::pictures::Source;

/// Quanto o que toca aqui pode se afastar do que toca nos outros, em milésimos.
const APART: u64 = 1200;
/// Um som que demora mais que isto para chegar já perdeu a graça.
const LATE: Duration = Duration::from_secs(3);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O que toca, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tune {
    pub title: String,
    /// Quem a toca.
    pub by: String,
    pub face: Option<String>,
    /// De 0 a 100, só para mim.
    pub volume: u8,
}

/// A rádio de alguém desta sala. Uma por sala: a primeira.
#[derive(Default)]
pub struct Radio(Option<(PeerId, Music, Stream)>);

impl Radio {
    pub fn heed(&mut self, from: PeerId, note: RadioNote) {
        let is_theirs = self.0.as_ref().is_none_or(|(it, ..)| *it == from);
        match note {
            _ if !is_theirs => {}
            RadioNote::Bill(text) => {
                let Ok(music) = serde_json::from_str::<Music>(&text) else { return };
                let sleeve = music.sleeve.map(|it| Box::new(it.fitting()));
                let music = Music { live: true, sleeve, ..music }.tidy();
                let stream = self.0.take().map(|(.., stream)| stream).unwrap_or_default();
                self.0 = Some((from, music, stream));
            }
            RadioNote::Sound(text) => {
                if let (Some((.., stream)), Some(piece)) = (&self.0, Piece::read(&text)) {
                    piece.pour(stream);
                }
            }
            RadioNote::Over => self.0 = None,
            // É para quem a ligou.
            RadioNote::Skip => {}
        }
    }

    pub fn keep_if(&mut self, is_here: impl Fn(PeerId) -> bool) {
        self.0.take_if(|(from, ..)| !is_here(*from));
    }

    pub fn now(&self) -> Option<(PeerId, &Music, &Stream)> {
        self.0.as_ref().map(|(from, music, stream)| (*from, music, stream))
    }
}

/// O que deve tocar agora, e em que milésimo está.
pub struct Now<'a> {
    pub music: &'a Music,
    pub at: u64,
    pub stream: Option<&'a Stream>,
}

/// O arquivo de uma música, pelo resumo. `None` dentro: não veio.
type Arrived = Arc<Mutex<Option<(String, Option<Arc<Vec<u8>>>)>>>;

#[derive(Default)]
pub struct Jukebox {
    volume: Volume,
    playing: Option<(String, Playing)>,
    live: Option<(Stream, Playing)>,
    kept: Option<(String, Arc<Vec<u8>>)>,
    /// A última que pedi: uma tentativa por música.
    loading: Option<String>,
    arrived: Arrived,
    sounds: Sounds,
    heard: Arc<AtomicUsize>,
}

#[derive(Default, Clone)]
struct Sounds {
    /// Como vieram, pelo resumo do arquivo.
    packed: Arc<Mutex<HashMap<String, Arc<Vec<u8>>>>>,
    loading: Arc<Mutex<HashSet<String>>>,
}

impl Jukebox {
    pub fn stop(&mut self) {
        (self.playing, self.live) = (None, None);
    }

    #[must_use]
    pub const fn is_playing(&self) -> bool {
        self.playing.is_some() || self.live.is_some()
    }

    pub fn heard(&self) -> usize {
        self.heard.load(Ordering::Relaxed)
    }

    /// Toca o que toca onde estou, no ponto em que está para todos. `from`: de onde vem o arquivo dela.
    pub fn follow(
        &mut self,
        speakers: &Speakers,
        now: Option<Now<'_>>,
        volume: u8,
        from: impl FnOnce() -> Option<Source>,
    ) {
        self.volume.set_percent(volume.into());
        let Some(Now { music, at, stream }) = now else { return self.stop() };
        if music.live {
            self.playing = None;
            let is_same =
                |it: &&Stream| self.live.as_ref().is_some_and(|(old, _)| Arc::ptr_eq(old, it));
            if let Some(stream) = stream.filter(|it| !is_same(it)) {
                let playing = speakers.play_live(stream.clone(), self.volume.clone());
                self.live = Some((stream.clone(), playing));
            }
            return;
        }
        self.live = None;
        if let Some((sha256, Some(data))) = lock(&self.arrived).take() {
            self.kept = Some((sha256, data));
        }
        if let Some((_, playing)) = self.playing.as_ref().filter(|it| it.0 == music.sha256) {
            let here = u64::try_from(playing.position().as_millis()).unwrap_or(0);
            // No começo ela ainda está enchendo: um instante de atraso é normal.
            if here == 0 || here.abs_diff(at) < APART {
                return;
            }
        }
        self.playing = None;
        if let Some((_, data)) = self.kept.as_ref().filter(|(sha256, _)| *sha256 == music.sha256) {
            if let Some(sound) = note::Sound::read(data) {
                let from = Duration::from_millis(at);
                let playing = speakers.play_music(sound, self.volume.clone(), from);
                self.playing = Some((music.sha256.clone(), playing));
            }
            return;
        }
        if self.loading.as_ref() == Some(&music.sha256) {
            return;
        }
        let Some(from) = from() else { return };
        self.loading = Some(music.sha256.clone());
        let (arrived, sha256) = (self.arrived.clone(), music.sha256.clone());
        std::thread::spawn(move || {
            let place = (&from.address, &*from.me, from.server);
            let data = fetch(place, &sha256, Music::BIGGEST).ok();
            *lock(&arrived) = Some((sha256, data.map(Arc::new)));
        });
    }

    /// Traz antes da hora os sons do canal em que estou.
    pub fn gather(&self, all: &[Sound], from: impl FnOnce() -> Option<Source>) {
        let mut packed = lock(&self.sounds.packed);
        packed.retain(|hash, _| all.iter().any(|it| it.sha256 == *hash));
        let is_here = |hash: &String| packed.contains_key(hash);
        let mut loading = lock(&self.sounds.loading);
        let missing = all.iter().map(|it| &it.sha256);
        let missing: Vec<_> =
            missing.filter(|it| !is_here(it) && !loading.contains(*it)).cloned().collect();
        let Some(from) = (!missing.is_empty()).then(from).flatten() else { return };
        loading.extend(missing.iter().cloned());
        drop((loading, packed));
        let sounds = self.sounds.clone();
        std::thread::spawn(move || {
            let place = (&from.address, &*from.me, from.server);
            for hash in missing {
                match fetch(place, &hash, Sound::BIGGEST) {
                    Ok(data) => _ = lock(&sounds.packed).insert(hash.clone(), Arc::new(data)),
                    // Não insiste sem parar: tenta de novo mais tarde.
                    Err(_) => std::thread::sleep(Duration::from_secs(20)),
                }
                lock(&sounds.loading).remove(&hash);
            }
        });
    }

    /// Alguém tocou este no canal em que estou.
    pub fn play(&self, speakers: Speakers, sound: &Sound, from: Option<Source>, volume: u8) {
        if volume == 0 {
            return;
        }
        let (packed, hash) = (self.sounds.packed.clone(), sound.sha256.clone());
        let heard = self.heard.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            let known = lock(&packed).get(&hash).cloned();
            let data = known.or_else(|| {
                let from = from?;
                let place = (&from.address, &*from.me, from.server);
                let data = Arc::new(fetch(place, &hash, Sound::BIGGEST).ok()?);
                lock(&packed).insert(hash, data.clone());
                Some(data)
            })?;
            let samples = jingle::unpack(&data)?;
            if start.elapsed() < LATE {
                let level = Volume::default();
                level.set_percent(volume.into());
                heard.fetch_add(1, Ordering::Relaxed);
                speakers.play_once(&samples, level);
            }
            Some(())
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O que vem é de outra pessoa: só a primeira rádio vale, e um recado estragado não faz nada.
    #[test]
    fn only_the_first_radio_of_a_room_plays() {
        let bill = |title: &str| {
            let words = serde_json::json!({
                "voice": 0, "by": nekoyobu_network::PublicKey([1; 32]), "title": title, "sha256": "",
                "size": 0, "lasts": 0,
            });
            RadioNote::Bill(words.to_string())
        };
        let (ana, leo) = (PeerId(1), PeerId(2));
        let mut radio = Radio::default();
        radio.heed(ana, RadioNote::Bill("isto não é".into()));
        radio.heed(ana, RadioNote::Sound("nem isto".into()));
        assert!(radio.now().is_none());
        radio.heed(ana, bill(" Samba \n da Ana"));
        radio.heed(leo, bill("Outra"));
        radio.heed(leo, RadioNote::Over);
        radio.heed(ana, RadioNote::Sound(Piece(vec![vec![1; 30]; 4]).write()));
        let (from, music, stream) = radio.now().unwrap();
        assert_eq!((from, music.title.as_str(), music.live), (ana, "Samba da Ana", true));
        assert_eq!(lock(stream).len(), 4);
        // A seguinte continua no mesmo som.
        let stream = stream.clone();
        radio.heed(ana, bill("Choro"));
        assert!(radio.now().is_some_and(|(.., it)| Arc::ptr_eq(it, &stream)));
        radio.keep_if(|id| id != ana);
        assert!(radio.now().is_none());
    }
}
