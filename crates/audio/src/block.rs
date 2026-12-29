//! Pedaços de áudio de duração fixa, com o instante em que foram captados.

pub const SAMPLE_RATE: u32 = 48_000;
/// Um canal com 20 ms em 48 kHz, ou dois com 10 ms.
pub const MAX_SAMPLES: usize = 960;
/// Canais de um microfone. Os que passarem disto são ignorados.
const MAX_CHANNELS: usize = 8;

/// Quadro de voz, em mono, ou do som da tela, com os dois lados intercalados. Tamanho fixo,
/// para trafegar entre threads sem alocar.
#[derive(Debug, Clone, Copy)]
pub struct Block {
    /// Instante da primeira amostra, em nanossegundos do relógio de áudio.
    pub captured_at: u64,
    pub len: usize,
    pub samples: [f32; MAX_SAMPLES],
}

impl Block {
    pub const fn empty() -> Self {
        Self { captured_at: 0, len: 0, samples: [0.0; MAX_SAMPLES] }
    }

    pub fn samples(&self) -> &[f32] {
        &self.samples[..self.len]
    }

    pub fn scale(&mut self, by: f32) {
        for sample in &mut self.samples[..self.len] {
            *sample *= by;
        }
    }
}

pub fn samples_to_nanos(samples: usize) -> u64 {
    samples as u64 * 1_000_000_000 / u64::from(SAMPLE_RATE)
}

/// Junta o áudio do microfone, em mono, até completar um quadro.
pub struct Framer {
    frame_len: usize,
    block: Block,
    /// Força de cada canal, que sobe na hora e desce em alguns segundos.
    strength: [f32; MAX_CHANNELS],
    used: [bool; MAX_CHANNELS],
    /// Quanto da força de um canal sobra na soma deles. Perto de zero, um desfaz o outro.
    agreement: f32,
    /// Por quanto cada canal é multiplicado agora. `None` antes da primeira entrega.
    weights: Option<[f32; MAX_CHANNELS]>,
}

/// Quanto o peso de um canal muda em cada amostra: 10 ms de nada a tudo. De uma vez, daria um estalo.
const SLIDE: f32 = 1.0 / 480.0;
/// Um canal entra na soma até vinte decibéis abaixo do mais forte, e só sai dela bem mais fraco: um que
/// fica no limite não entra e sai a toda hora.
const JOINS: f32 = 100.0;
const LEAVES: f32 = 400.0;
/// Com menos que isto na soma, os canais estão ao contrário um do outro. Mais que a segunda, voltaram a
/// concordar.
const AGAINST: f32 = 0.08;
const AGREED: f32 = 0.25;

impl Framer {
    pub fn new(frame_len: usize) -> Self {
        assert!(frame_len <= MAX_SAMPLES);
        Self {
            frame_len,
            block: Block::empty(),
            strength: [0.0; MAX_CHANNELS],
            used: [false; MAX_CHANNELS],
            agreement: 1.0,
            weights: None,
        }
    }

    /// Por quanto multiplicar cada canal.
    ///
    /// Muitos aparelhos de dois canais usam um só: a média com o vazio cortaria a voz ao meio. Em
    /// alguns, um canal é o contrário do outro, e a soma não teria quase nada.
    #[allow(clippy::cast_precision_loss)]
    fn wanted(&mut self, data: &[f32], channels: usize) -> [f32; MAX_CHANNELS] {
        let frames = (data.len() / channels).max(1) as f32;
        let known = channels.min(MAX_CHANNELS);
        // Meia-vida de uns três segundos, qualquer que seja o tamanho da entrega.
        let decay = 0.5_f32.powf(frames / SAMPLE_RATE as f32 / 3.0);
        for (index, strength) in self.strength[..known].iter_mut().enumerate() {
            let energy = data.iter().skip(index).step_by(channels).map(|s| s * s).sum::<f32>();
            *strength = (*strength * decay).max(energy / frames);
        }
        let most = self.strength[..known].iter().copied().fold(0.0, f32::max);
        for (used, strength) in self.used.iter_mut().zip(&self.strength[..known]) {
            *used = *strength * if *used { LEAVES } else { JOINS } >= most;
        }
        self.used[known..].fill(false);
        let count = self.used.iter().filter(|used| **used).count().max(1) as f32;
        let mut weights = self.used.map(|used| f32::from(used) / count);
        if count < 2.0 {
            self.agreement = 1.0;
            return weights;
        }
        // Só o que soa agora diz se eles concordam: o silêncio não conta.
        let sums = data.chunks_exact(channels);
        let sums = sums.map(|frame| frame.iter().zip(weights).map(|(s, by)| s * by).sum::<f32>());
        let mixed = sums.map(|sum| sum * sum).sum::<f32>() / frames;
        let squares = data.iter().map(|sample| sample * sample).sum::<f32>();
        let alone = squares / frames / count;
        if alone > 1e-6 {
            let part = (frames / SAMPLE_RATE as f32 * 5.0).min(1.0);
            self.agreement += (mixed / alone - self.agreement) * part;
        }
        let was_against =
            self.weights.is_some_and(|it| it.iter().filter(|by| **by > 0.0).count() == 1);
        let limit = if was_against { AGREED } else { AGAINST };
        if self.agreement < limit {
            let strengths = self.strength[..known].iter().enumerate();
            let best = strengths.max_by(|a, b| a.1.total_cmp(b.1)).map_or(0, |it| it.0);
            // O que já se usa continua, a não ser que outro seja bem mais forte.
            let now = self.weights.and_then(|it| it.iter().position(|by| *by >= 1.0));
            let best = now
                .filter(|now| was_against && self.strength[*now] * 4.0 > self.strength[best])
                .unwrap_or(best);
            weights = std::array::from_fn(|index| f32::from(index == best));
        }
        weights
    }

    /// `captured_at` é o instante da primeira amostra de `data`.
    pub fn push(
        &mut self,
        data: &[f32],
        channels: usize,
        captured_at: u64,
        mut on_block: impl FnMut(Block),
    ) {
        let wanted = self.wanted(data, channels);
        let mut weights = self.weights.unwrap_or(wanted);
        for (index, frame) in data.chunks_exact(channels).enumerate() {
            if self.block.len == 0 {
                self.block.captured_at = captured_at + samples_to_nanos(index);
            }
            for (now, wanted) in weights.iter_mut().zip(wanted) {
                *now += (wanted - *now).clamp(-SLIDE, SLIDE);
            }
            let sum: f32 = frame.iter().zip(weights).map(|(sample, by)| sample * by).sum();
            self.block.samples[self.block.len] = sum;
            self.block.len += 1;
            if self.block.len == self.frame_len {
                on_block(self.block);
                self.block.len = 0;
            }
        }
        self.weights = Some(weights);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_channel_does_not_halve_the_voice() {
        let mut framer = Framer::new(480);
        let one_side: Vec<f32> = [0.4, 0.0].repeat(480);
        let mut voice = Vec::new();
        framer.push(&one_side, 2, 0, |block| voice.extend_from_slice(block.samples()));
        assert!(voice.iter().all(|sample| (sample - 0.4).abs() < 1e-6));
        // Nos dois lados, a mesma voz continua igual.
        let mut framer = Framer::new(480);
        let mut both = Vec::new();
        framer.push(&[0.4; 960], 2, 0, |block| both.extend_from_slice(block.samples()));
        assert!(both.iter().all(|sample| (sample - 0.4).abs() < 1e-6));
    }

    /// O maior salto de uma amostra para a seguinte, além do que a própria voz dá.
    fn largest_step(sides: impl Fn(usize) -> [f32; 2]) -> (f32, f32) {
        let mut framer = Framer::new(480);
        let mut heard = Vec::new();
        for turn in 0..2000 {
            let data: Vec<f32> = (0..128).flat_map(|at| sides(turn * 128 + at)).collect();
            framer.push(&data, 2, 0, |block| heard.extend_from_slice(block.samples()));
        }
        let step = heard.windows(2).map(|it| (it[1] - it[0]).abs()).fold(0.0, f32::max);
        let late = &heard[heard.len() / 2..];
        (step, late.iter().map(|it| it.abs()).fold(0.0, f32::max))
    }

    #[allow(clippy::cast_precision_loss)]
    fn wave(at: usize) -> f32 {
        (at as f32 * 0.02).sin() * 0.5
    }

    /// Um canal que fica no limite, ora um pouco acima, ora um pouco abaixo, não faz a voz estalar.
    #[test]
    #[allow(clippy::cast_precision_loss)]
    fn a_channel_near_the_limit_does_not_click() {
        // Uma onda destas anda 0,01 por amostra.
        let sides = |at: usize| {
            let faint = 0.1 + 0.02 * (at as f32 * 0.000_05).sin();
            [wave(at), wave(at) * faint]
        };
        let (step, _) = largest_step(sides);
        assert!(step < 0.014, "{step}");
    }

    /// Um canal que é o contrário do outro: a voz sai inteira, e não quase nada.
    #[test]
    fn opposite_channels_do_not_cancel_the_voice() {
        let (step, loudest) = largest_step(|at| [wave(at), -wave(at) * 0.97]);
        assert!(loudest > 0.45, "{loudest}");
        assert!(step < 0.014, "{step}");
        // Dois canais iguais continuam sendo a média deles.
        let (_, loudest) = largest_step(|at| [wave(at), wave(at)]);
        assert!((loudest - 0.5).abs() < 0.01, "{loudest}");
    }

    #[test]
    fn frames_keep_capture_time_across_callbacks() {
        let mut framer = Framer::new(480);
        let mut blocks = Vec::new();
        // Duas entregas de 360 amostras estéreo formam um quadro e meio.
        framer.push(&[0.5; 720], 2, 1_000_000, |block| blocks.push(block));
        assert!(blocks.is_empty());
        framer.push(&[0.5; 720], 2, 8_500_000, |block| blocks.push(block));
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].captured_at, 1_000_000);
        assert!(blocks[0].samples().iter().all(|sample| (sample - 0.5).abs() < 1e-6));
        framer.push(&[0.5; 480], 2, 16_000_000, |block| blocks.push(block));
        // O segundo quadro começou 120 amostras (2,5 ms) depois da segunda entrega.
        assert_eq!(blocks[1].captured_at, 11_000_000);
    }
}
