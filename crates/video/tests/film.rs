//! O tocador do programa, de ponta a ponta. Este arquivo é o programa e a cópia presa: por isso não usa
//! a bancada comum de testes.
//!
//! `NEKO_FILMES=<pasta> cargo test -p nekoyobu-video --test film` toca os vídeos desta pasta, diz quanto
//! custou e grava em `NEKO_FOTOS` um quadro de cada um. Sem a pasta, ou sem o FFmpeg, não faz nada.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    if std::env::args().nth(1).as_deref() == Some(nekoyobu_video::FILM_WORD) {
        return nekoyobu_video::serve_film();
    }
    let folder = std::env::var("NEKO_FILMES").ok();
    let Some(folder) = folder.filter(|_| nekoyobu_video::HAS_FILM) else {
        println!("sem vídeos, ou sem o FFmpeg: nada a provar");
        return;
    };
    ours::plays_every_file(folder.as_ref());
}

#[cfg(windows)]
mod ours {
    use std::collections::VecDeque;
    use std::path::Path;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    use nekoyobu_video::{Film, Manner, Playback, Player, Sound};

    /// Um fone de mentira, no ritmo certo.
    #[derive(Default)]
    struct Ear {
        waiting: VecDeque<f32>,
        played: u64,
        since: Option<Instant>,
        peak: f32,
    }

    impl Ear {
        fn listen(&mut self) {
            let Some(since) = &mut self.since else { return };
            let pairs = (since.elapsed().as_micros() * 48 / 1000) as usize;
            *since += Duration::from_micros(pairs as u64 * 1000 / 48);
            let pairs = pairs.min(self.waiting.len() / 2);
            self.waiting.drain(..pairs * 2);
            self.played += pairs as u64;
        }
    }

    struct Heard(Arc<Mutex<Ear>>);

    impl Sound for Heard {
        fn free(&self) -> usize {
            let mut ear = self.0.lock().unwrap();
            ear.listen();
            48_000_usize.saturating_sub(ear.waiting.len())
        }

        fn push(&mut self, samples: &[f32]) -> usize {
            let len = samples.len().min(self.free()) / 2 * 2;
            let mut ear = self.0.lock().unwrap();
            ear.peak = samples[..len].iter().fold(ear.peak, |peak, it| peak.max(it.abs()));
            ear.waiting.extend(&samples[..len]);
            len
        }

        fn played(&self) -> u64 {
            let mut ear = self.0.lock().unwrap();
            ear.listen();
            ear.played
        }

        fn clear(&mut self) {
            self.0.lock().unwrap().waiting.clear();
        }

        fn hold(&mut self, on: bool) {
            let mut ear = self.0.lock().unwrap();
            ear.listen();
            ear.since = (!on).then(Instant::now);
        }
    }

    fn until(
        player: &Player,
        what: &str,
        is_it: impl Fn(&Playback) -> bool,
    ) -> Result<Duration, String> {
        let started = Instant::now();
        loop {
            let state = player.state();
            if is_it(&state) {
                return Ok(started.elapsed());
            }
            if state.trouble.is_some() || started.elapsed() > Duration::from_secs(10) {
                return Err(format!("{what}: {state:?}"));
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn try_file(path: &Path) -> Result<String, String> {
        let size = path.metadata().unwrap().len();
        let film = Film::open(path, size).unwrap();
        let ear = Arc::new(Mutex::new(Ear::default()));
        let manner = Manner { with_words: true, languages: &["por", "pt"], near: &["bras"] };
        let player = Player::open(film, Box::new(Heard(ear.clone())), manner);
        let opened = until(&player, "abrir", |now| now.size.is_some())?;
        until(&player, "andar", |now| now.position > Duration::from_millis(900))?;
        let length = player.state().length;
        let half = length / 2;
        player.seek(half);
        std::thread::sleep(Duration::from_millis(50));
        let jumped = until(&player, "pular", |now| {
            now.position > half + Duration::from_millis(100)
                && now.position < half + Duration::from_secs(4)
        })?;
        let state = player.state();
        // No ritmo: em um segundo, anda um segundo.
        let before = player.state().position;
        std::thread::sleep(Duration::from_millis(900));
        let pace = player.state().position.saturating_sub(before);
        let has_picture = player.screen.latest().is_some();
        let peak = ear.lock().unwrap().peak;
        if !has_picture || !(700..1200).contains(&pace.as_millis()) {
            return Err(format!("imagem {has_picture}, andou {pace:?}"));
        }
        if state.sound.is_some() && peak < 0.01 {
            return Err("sem som".into());
        }
        Ok(format!(
            "{:?} de {length:.1?}, abriu em {opened:.0?}, pulou em {jumped:.0?}, som {peak:.2}, {} legenda(s) {:?}",
            state.size.unwrap(),
            state.words.len(),
            state.word
        ))
    }

    pub fn plays_every_file(folder: &Path) {
        let mut names: Vec<_> = folder.read_dir().unwrap().map(|it| it.unwrap().path()).collect();
        names.retain(|it| it.extension().is_some_and(|it| it == "mkv" || it == "mp4"));
        names.sort();
        let mut failed = 0;
        for path in names {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            match try_file(&path) {
                Ok(what) => println!("certo  {name}: {what}"),
                Err(why) => {
                    failed += 1;
                    println!("FALHOU {name}: {why}");
                }
            }
        }
        assert_eq!(failed, 0);
    }
}
