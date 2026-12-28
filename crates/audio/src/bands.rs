//! A força de cada faixa do som, do grave ao agudo, para desenhar um espectro.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};

use crate::block::{Block, SAMPLE_RATE};

/// Quantas faixas.
pub const BANDS: usize = 28;
/// Amostras olhadas de cada vez. Uma potência de dois.
const WINDOW: usize = 1024;
/// Do grave ao agudo, em hertz.
const LOWEST: f32 = 50.0;
const HIGHEST: f32 = 11_000.0;
/// Do cheio ao vazio, em decibéis. O cheio é o mais forte dos últimos segundos: uma música baixa também se
/// mexe por inteiro.
const REACH: f32 = 44.0;
/// Abaixo disto é silêncio, e não uma música baixa.
const QUIET: f32 = -100.0;
/// Quanto o cheio desce por olhada, enquanto nada o alcança.
const FORGET: f32 = 0.06;
/// Quanto cada faixa cai por olhada. Subir é na hora.
const FALL: f32 = 0.09;

/// De 0 a 1 em cada faixa. Quem toca escreve, e a tela lê.
#[derive(Debug, Default)]
pub struct Bands([AtomicU32; BANDS]);

impl Bands {
    pub fn of(all: [f32; BANDS]) -> Self {
        Self(all.map(|it| AtomicU32::new(it.to_bits())))
    }

    pub fn now(&self) -> [f32; BANDS] {
        std::array::from_fn(|at| f32::from_bits(self.0[at].load(Ordering::Relaxed)))
    }

    fn set(&self, all: &[f32; BANDS]) {
        for (to, value) in self.0.iter().zip(all) {
            to.store(value.to_bits(), Ordering::Relaxed);
        }
    }
}

/// Mede o que vai tocar. O que se mostra espera o som chegar ao fone.
pub struct Meter {
    window: VecDeque<f32>,
    /// Uma olhada a cada dois quadros, 50 por segundo.
    is_even: bool,
    shown: [f32; BANDS],
    /// O mais forte, em decibéis.
    full: f32,
    waiting: VecDeque<[f32; BANDS]>,
    late: usize,
}

impl Meter {
    /// `late`: quantos quadros o som ainda espera antes de sair.
    pub fn new(late: usize) -> Self {
        let window = std::iter::repeat_n(0.0, WINDOW).collect();
        Self {
            window,
            is_even: false,
            shown: [0.0; BANDS],
            full: QUIET,
            waiting: VecDeque::new(),
            late: late / 2,
        }
    }

    /// Um quadro com dois lados.
    pub fn hear(&mut self, block: &Block, bands: &Bands) {
        for sides in block.samples().as_chunks::<2>().0 {
            self.window.push_back(f32::midpoint(sides[0], sides[1]));
        }
        let extra = self.window.len() - WINDOW;
        self.window.drain(..extra);
        self.is_even = !self.is_even;
        if self.is_even {
            return;
        }
        let new = spectrum(self.window.make_contiguous());
        let loudest = new.iter().fold(QUIET, |most, it| most.max(*it));
        self.full = loudest.max(self.full - FORGET);
        for (shown, new) in self.shown.iter_mut().zip(new) {
            let is_heard = self.full > QUIET + 6.0;
            let level = if is_heard { 1.0 + (new - self.full) / REACH } else { 0.0 };
            *shown = level.max(*shown - FALL).clamp(0.0, 1.0);
        }
        self.waiting.push_back(self.shown);
        if self.waiting.len() > self.late
            && let Some(all) = self.waiting.pop_front()
        {
            bands.set(&all);
        }
    }
}

/// Em decibéis.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn spectrum(samples: &[f32]) -> [f32; BANDS] {
    let mut parts: Vec<(f32, f32)> = samples
        .iter()
        .enumerate()
        .map(|(at, sample)| {
            let turn = std::f32::consts::TAU * at as f32 / WINDOW as f32;
            (sample * (0.5 - 0.5 * turn.cos()), 0.0)
        })
        .collect();
    transform(&mut parts);
    let edge = |at: usize| LOWEST * (HIGHEST / LOWEST).powf(at as f32 / BANDS as f32);
    let spot = |hertz: f32| (hertz * WINDOW as f32 / SAMPLE_RATE as f32) as usize;
    std::array::from_fn(|at| {
        let from = spot(edge(at)).max(1);
        let to = spot(edge(at + 1)).max(from + 1).min(WINDOW / 2);
        let power = |part: &(f32, f32)| part.0 * part.0 + part.1 * part.1;
        let most = parts[from..to].iter().map(power).fold(0.0, f32::max);
        // Uma onda cheia dá um quarto da janela, por causa do contorno dela.
        let level = most.sqrt() / (WINDOW as f32 / 4.0);
        // O agudo tem menos força, e o ouvido compensa.
        20.0 * level.max(1e-6).log10() + 12.0 * at as f32 / BANDS as f32
    })
}

/// A transformada de Fourier, em uma lista com uma potência de dois de partes.
#[allow(clippy::cast_precision_loss)]
fn transform(all: &mut [(f32, f32)]) {
    let len = all.len();
    let mut other = 0;
    for at in 1..len {
        let mut bit = len >> 1;
        while other & bit != 0 {
            other ^= bit;
            bit >>= 1;
        }
        other |= bit;
        if at < other {
            all.swap(at, other);
        }
    }
    let mut size = 2;
    while size <= len {
        let turns: Vec<_> = (0..size / 2)
            .map(|at| (-std::f32::consts::TAU * at as f32 / size as f32).sin_cos())
            .collect();
        for group in all.chunks_exact_mut(size) {
            let (low, high) = group.split_at_mut(size / 2);
            for ((a, b), (sin, cos)) in low.iter_mut().zip(high).zip(&turns) {
                let turned = (b.0 * cos - b.1 * sin, b.0 * sin + b.1 * cos);
                (*a, *b) = ((a.0 + turned.0, a.1 + turned.1), (a.0 - turned.0, a.1 - turned.1));
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::cast_precision_loss)]
    fn heard(hertz: f32, loud: f32) -> [f32; BANDS] {
        let (bands, mut meter) = (Bands::default(), Meter::new(0));
        let mut time = 0;
        for _ in 0..20 {
            let mut block = Block::empty();
            block.len = 960;
            for pair in block.samples[..960].as_chunks_mut::<2>().0 {
                let turn = time as f32 * hertz * std::f32::consts::TAU / SAMPLE_RATE as f32;
                pair.fill(turn.sin() * loud);
                time += 1;
            }
            meter.hear(&block, &bands);
        }
        bands.now()
    }

    #[test]
    fn a_note_shows_in_its_own_place() {
        let highest =
            |all: [f32; BANDS]| (0..BANDS).max_by(|a, b| all[*a].total_cmp(&all[*b])).unwrap();
        let [low, middle, high] = [80.0, 1000.0, 8000.0].map(|it| heard(it, 0.15));
        assert!(highest(low) < highest(middle) && highest(middle) < highest(high));
        assert!(highest(high) > BANDS - 5 && low[BANDS - 1] < 0.1, "{low:?}");
        assert!(heard(1000.0, 0.0).iter().all(|it| *it == 0.0));
        // Baixinha, aparece igual.
        let (loud, low) = (heard(1000.0, 0.3), heard(1000.0, 0.003));
        assert!(loud.iter().zip(low).all(|(a, b)| (a - b).abs() < 0.05), "{loud:?} {low:?}");
    }
}
