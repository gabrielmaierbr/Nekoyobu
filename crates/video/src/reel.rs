//! O vídeo aberto do lado de fora (`nekoyobu_film`), com uns quadros sempre pedidos à frente.

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use nekoyobu_film::{About, Answer, Worker};

use crate::Result;
use crate::arriving::{Arriving, Gate};
use crate::playback::Film;

/// Pedidos feitos antes da hora. Cada quadro em 1440p ocupa 15 MB.
const AHEAD: usize = 3;
/// As letras de quando o vídeo não traz as dele.
const FONTS: [&str; 4] = ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"];

/// O que veio, já pronto para mostrar ou tocar.
pub enum Piece {
    Pixels(Vec<u8>),
    Samples(Vec<f32>),
}

#[derive(Default)]
struct Lane {
    asked: usize,
    ready: VecDeque<(Duration, Piece)>,
    has_ended: bool,
}

pub struct Reel {
    worker: Worker,
    turn: u32,
    pictures: Lane,
    sounds: Lane,
}

impl Reel {
    pub fn open(film: &Film, gate: Arc<Gate>, most: (u32, u32)) -> Result<(Self, About)> {
        let arriving = Arriving::new(film.file.try_clone()?, film.size, gate);
        let folder = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let folder = std::path::Path::new(&folder).join("Fonts");
        let fonts: Vec<_> = FONTS
            .iter()
            .filter_map(|name| Some((*name, std::fs::read(folder.join(name)).ok()?)))
            .collect();
        let fonts: Vec<_> = fonts.iter().map(|(name, font)| (*name, font.as_slice())).collect();
        let source = Box::new(move |at, target: &mut [u8]| arriving.read_at(at, target));
        let (worker, about) = Worker::open(film.size, most, &fonts, source)?;
        let (pictures, sounds) = (Lane::default(), Lane::default());
        Ok((Self { worker, turn: 0, pictures, sounds }, about))
    }

    const fn lane(&mut self, is_picture: bool) -> &mut Lane {
        if is_picture { &mut self.pictures } else { &mut self.sounds }
    }

    /// O próximo quadro, ou pedaço de som. `None` quando acabou.
    pub fn next(&mut self, is_picture: bool) -> Result<Option<(Duration, Piece)>> {
        loop {
            let lane = self.lane(is_picture);
            let missing = if lane.has_ended {
                0
            } else {
                AHEAD.saturating_sub(lane.asked + lane.ready.len().saturating_sub(1))
            };
            let found = lane.ready.pop_front();
            lane.asked += missing;
            let has_ended = lane.has_ended;
            for _ in 0..missing {
                if is_picture { self.worker.ask_picture()? } else { self.worker.ask_sound()? }
            }
            if found.is_some() || has_ended {
                return Ok(found);
            }
            self.hear()?;
        }
    }

    fn hear(&mut self) -> Result<()> {
        let (turn, is_picture, piece) = match self.worker.next()? {
            Answer::Picture { turn, at, pixels, .. } => {
                (turn, true, Some((at, Piece::Pixels(pixels))))
            }
            Answer::Sound { turn, at, samples } => {
                (turn, false, Some((at, Piece::Samples(samples))))
            }
            Answer::End { turn, is_picture } => (turn, is_picture, None),
        };
        // De antes de pular.
        if turn != self.turn {
            return Ok(());
        }
        let lane = self.lane(is_picture);
        lane.asked = lane.asked.saturating_sub(1);
        lane.has_ended |= piece.is_none();
        lane.ready.extend(piece);
        Ok(())
    }

    pub fn go(&mut self, to: Duration) -> Result<()> {
        self.turn = self.turn.wrapping_add(1);
        (self.pictures, self.sounds) = (Lane::default(), Lane::default());
        Ok(self.worker.go(self.turn, to)?)
    }

    pub fn choose_words(&self, stream: Option<i32>) -> Result<()> {
        Ok(self.worker.choose_words(stream)?)
    }

    pub fn choose_sound(&self, stream: i32) -> Result<()> {
        Ok(self.worker.choose_sound(stream)?)
    }
}
