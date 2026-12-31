//! Os últimos segundos da tela a que se assiste, para salvar quando algo bom acontece.
//!
//! O vídeo fica como chegou, comprimido: guardar não gasta placa nem processador, e o que se salva é
//! exatamente o que se viu.

mod film;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use nekoyobu_protocol::Codec;

pub use film::write;

/// Quanto se salva, mais ou menos. O arquivo começa na imagem completa mais perto disso: se ele levasse
/// quadros a pular, muitos programas o abririam no meio, com o som adiantado.
pub const LENGTH: Duration = Duration::from_secs(30);
const SPAN: u64 = LENGTH.as_nanos() as u64;
/// Quanto o trecho pode ser mais curto ou mais comprido, para começar em uma imagem completa.
const LOOSE: u64 = 5_000_000_000;
/// Memória que os quadros de todas as telas podem ocupar juntos. Com uma taxa muito alta, o trecho fica mais curto.
pub const MOST: usize = 64 << 20;
/// Mesmo com muitas telas, cada uma guarda alguns segundos.
const LEAST: usize = 16 << 20;
/// Um vídeo só começa em uma imagem completa. Com tanto desde a última, vale pedir outra.
const HEAVY: usize = 24 << 20;
const BETWEEN_ASKS: u64 = 5_000_000_000;
/// Sem nenhuma, nada se salva: insiste mais.
const BETWEEN_FIRST: u64 = 3_000_000_000;
/// A hora de um quadro depende do que se sabe do relógio de quem transmite, e isso melhora com o tempo. Só voltar
/// mais do que isto é outra transmissão.
const ANOTHER: u64 = 5_000_000_000;
/// Com esta idade, a última imagem completa já deixaria o próximo trecho comprido demais.
const OLD: u64 = 10_000_000_000;

#[derive(Debug, Clone)]
struct Picture {
    data: Arc<[u8]>,
    is_keyframe: bool,
    captured_at: u64,
    came_at: u64,
}

/// O que chegou de uma tela.
#[derive(Debug, Default)]
pub struct Recent {
    codec: Option<Codec>,
    pictures: VecDeque<Picture>,
    size: usize,
    /// Desde a última imagem completa.
    since_key: usize,
    asked_at: u64,
    /// O último cabeçalho visto, com as marcas dele.
    opening: Vec<u8>,
    /// Quantas telas dividem a memória com esta, contando com ela.
    sharing: usize,
}

/// O trecho escolhido, ainda sem o som.
#[derive(Debug, Clone)]
pub struct Cut {
    codec: Codec,
    /// Cada quadro, se é uma imagem completa, e quando aparece, em nanossegundos do relógio daqui.
    pictures: Vec<(Arc<[u8]>, bool, u64)>,
    /// Quando aparece o primeiro quadro. O som começa junto.
    pub from: u64,
    pub length: Duration,
}

impl Recent {
    /// Quantas telas se assistem agora: a memória é uma só para todas.
    pub const fn share(&mut self, screens: usize) {
        self.sharing = screens;
    }

    fn most(&self) -> usize {
        (MOST / self.sharing.max(1)).max(LEAST)
    }

    /// Guarda um quadro. Verdadeiro quando é hora de pedir uma imagem completa a quem transmite.
    pub fn push(
        &mut self,
        codec: Codec,
        (mut data, is_keyframe): (Arc<[u8]>, bool),
        mut captured_at: u64,
        now: u64,
    ) -> bool {
        let last = self.pictures.back().map_or(0, |it| it.captured_at);
        let goes_back = last.saturating_sub(captured_at) > ANOTHER;
        // Outra transmissão começou.
        if self.codec != Some(codec) || goes_back {
            let (asked_at, sharing) = (self.asked_at, self.sharing);
            *self = Self { codec: Some(codec), asked_at, sharing, ..Self::default() };
        } else {
            captured_at = captured_at.max(last);
        }
        if self.pictures.is_empty() && !is_keyframe {
            // Quem transmite pode nunca mais mandar uma sem que se peça.
            let wants = now.saturating_sub(self.asked_at) > BETWEEN_FIRST;
            if wants {
                self.asked_at = now;
            }
            return wants;
        }
        if is_keyframe {
            match film::opening(codec, &data) {
                Some(opening) => self.opening = opening,
                // Uma placa que só o manda no começo.
                None => data = [&self.opening, &*data].concat().into(),
            }
        }
        self.size += data.len();
        self.since_key = if is_keyframe { 0 } else { self.since_key + data.len() };
        self.pictures.push_back(Picture { data, is_keyframe, captured_at, came_at: now });
        self.trim(now);
        let last_key = self.pictures.iter().rev().find(|it| it.is_keyframe);
        let is_old = last_key.is_some_and(|it| now.saturating_sub(it.came_at) > OLD);
        let wants = (is_old || self.since_key > HEAVY.min(self.most() / 2))
            && now.saturating_sub(self.asked_at) > BETWEEN_ASKS;
        if wants {
            self.asked_at = now;
        }
        wants
    }

    /// Tira do começo o que já não serve: tudo antes da imagem completa que ainda cobre o trecho.
    fn trim(&mut self, now: u64) {
        let oldest = now.saturating_sub(SPAN - LOOSE);
        let most = self.most();
        loop {
            let next = self.pictures.iter().skip(1).position(|it| it.is_keyframe);
            let Some(next) = next.map(|at| at + 1) else {
                // Nem uma imagem completa a mais: sem ela, o resto não abriria. Quem transmite as ignora, ou a rede as
                // perde: melhor ficar sem o trecho do que tomar a memória da pessoa.
                if self.size > most + most / 2 {
                    let opening = std::mem::take(&mut self.opening);
                    let (codec, sharing) = (self.codec, self.sharing);
                    *self = Self { codec, opening, sharing, ..Self::default() };
                }
                return;
            };
            if self.pictures[next].came_at > oldest && self.size <= most {
                return;
            }
            self.size -= self.pictures.drain(..next).map(|it| it.data.len()).sum::<usize>();
        }
    }

    /// Os últimos segundos. `None` se quase nada chegou ainda.
    pub fn cut(&self, now: u64) -> Option<Cut> {
        let codec = self.codec?;
        // O relógio de quem transmite não treme como a rede: vale ele, com o menor atraso visto.
        let late = |it: &Picture| i128::from(it.came_at) - i128::from(it.captured_at);
        let mut all: Vec<_> = self.pictures.iter().map(late).collect();
        all.sort_unstable();
        // Um quadro com a hora errada não pode levar todos os outros junto.
        let shift = *all.get(all.len() / 10)?;
        // Nenhum aparece depois do fim.
        let shown =
            |it: &Picture| u64::try_from(i128::from(it.captured_at) + shift).unwrap_or(0).min(now);
        // Se o tamanho da imagem mudou no meio, o vídeo começa daí: ele só tem um.
        let head = |it: &Picture| film::head(codec, &it.data);
        let last = self.pictures.iter().rev().find(|it| it.is_keyframe).and_then(head)?;
        let mut start = 0;
        for (index, picture) in self.pictures.iter().enumerate().filter(|(_, it)| it.is_keyframe) {
            if head(picture).as_ref() != Some(&last) {
                start = index + 1;
            }
        }
        let rest = self.pictures.iter().skip(start).position(|it| it.is_keyframe)?;
        let start = start + rest;
        let goal = now.saturating_sub(SPAN).max(shown(&self.pictures[start]));
        // A imagem completa mais perto do começo, antes ou depois dele.
        let whole = self.pictures.iter().enumerate().skip(start).filter(|(_, it)| it.is_keyframe);
        let first = whole.min_by_key(|(_, it)| shown(it).abs_diff(goal))?.0;
        let from = shown(&self.pictures[first]);
        let pictures: Vec<_> = self
            .pictures
            .iter()
            .skip(first)
            .map(|it| (it.data.clone(), it.is_keyframe, shown(it)))
            .collect();
        let length = Duration::from_nanos(now.saturating_sub(from));
        (length >= Duration::from_secs(1)).then_some(Cut { codec, pictures, from, length })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: u64 = 1_000_000_000;

    fn h264(is_key: bool, number: u8, sps: u8) -> (Arc<[u8]>, bool) {
        let mut data = Vec::new();
        if is_key {
            data.extend([0, 0, 0, 1, 0x67, 0x64, 0, sps, 0xac, 0, 0, 0, 1, 0x68, 0xee, 0x3c]);
        }
        data.extend([0, 0, 1, if is_key { 0x65 } else { 0x41 }, number, 7]);
        (data.into(), is_key)
    }

    /// Dez quadros por segundo, com uma imagem completa quando pedida.
    fn watch(recent: &mut Recent, seconds: std::ops::Range<u64>, sps: u8) -> u32 {
        let (mut wants, mut asked) = (recent.pictures.is_empty(), 0);
        for step in seconds.start * 10..seconds.end * 10 {
            // Quem transmite está em outro relógio, e a rede atrasa um pouco cada quadro.
            let captured = 5 * SECOND + step * SECOND / 10;
            let came = 100 * SECOND + step * SECOND / 10 + (step % 4) * 3_000_000;
            let picture = h264(wants, (step % 200) as u8, sps);
            wants = recent.push(Codec::H264, picture, captured, came);
            asked += u32::from(wants);
        }
        asked
    }

    /// A diferença entre os relógios é uma estimativa, que melhora: um quadro pode parecer mais antigo que o de antes.
    #[test]
    fn a_better_guess_of_the_other_clock_loses_nothing() {
        let mut recent = Recent::default();
        let mut wants = false;
        for step in 0..400_u64 {
            let better = if step < 5 { 60_000_000 } else { 0 };
            let captured = 5 * SECOND + step * SECOND / 60 + better;
            let came = 100 * SECOND + step * SECOND / 60;
            // Quem transmite só manda uma completa no começo.
            wants |= recent.push(Codec::H264, h264(step == 0, 1, 40), captured, came);
        }
        let cut = recent.cut(100 * SECOND + 400 * SECOND / 60).expect("não há o que salvar");
        assert_eq!(cut.pictures.len(), 400);
        assert!(cut.length > Duration::from_secs(6) && !wants);
        assert!(cut.pictures.windows(2).all(|it| it[0].2 <= it[1].2));
    }

    /// Entrou no meio, ou perdeu tudo: pede uma completa, sem insistir a cada quadro.
    #[test]
    fn with_nothing_to_start_from_it_asks() {
        let mut recent = Recent::default();
        let mut asked = 0;
        for step in 0..600_u64 {
            let at = 100 * SECOND + step * SECOND / 60;
            asked += u32::from(recent.push(Codec::H264, h264(false, 1, 40), at, at));
        }
        assert!((3..=4).contains(&asked), "{asked}");
        let at = 111 * SECOND;
        recent.push(Codec::H264, h264(true, 1, 40), at, at);
        for step in 1..90 {
            let at = at + step * SECOND / 60;
            recent.push(Codec::H264, h264(false, 1, 40), at, at);
        }
        assert!(recent.cut(at + 90 * SECOND / 60).is_some());
    }

    /// De uma versão antiga, em uma placa que só explica o vídeo no começo.
    #[test]
    fn a_whole_picture_without_its_header_still_opens() {
        let mut recent = Recent::default();
        for step in 0..60 * 50_u64 {
            let at = 100 * SECOND + step * SECOND / 60;
            let is_whole = step % 600 == 0;
            let (mut data, _) = h264(is_whole && step == 0, 1, 40);
            if is_whole && step > 0 {
                data = [0, 0, 1, 0x65, 1, 7].into();
            }
            recent.push(Codec::H264, (data, is_whole), at, at);
        }
        let cut = recent.cut(150 * SECOND).expect("não há o que salvar");
        assert!(cut.length >= LENGTH && film::head(Codec::H264, &cut.pictures[0].0).is_some());
    }

    /// Uma placa que nunca manda outra imagem completa, em uma taxa alta, e várias telas ao mesmo tempo.
    #[test]
    fn nobody_loses_their_memory_to_a_clip() {
        for (screens, most) in [(1, MOST), (3, MOST / 3), (9, LEAST)] {
            let mut recent = Recent::default();
            recent.share(screens);
            let (mut biggest, mut asked) = (0, 0);
            for step in 0..60 * 120_u64 {
                let at = 100 * SECOND + step * SECOND / 60;
                let (mut data, _) = (h264(step == 0, 1, 40).0.to_vec(), ());
                // 20 Mbps, a 60 quadros por segundo.
                data.resize(41_600, 1);
                asked += u32::from(recent.push(Codec::H264, (data.into(), step == 0), at, at));
                biggest = biggest.max(recent.size);
            }
            assert!(biggest <= most + most / 2 + 41_600, "{screens}: {} MB", biggest >> 20);
            assert!((10..=45).contains(&asked), "{asked}");
        }
    }

    #[test]
    fn half_a_minute_is_kept_and_little_is_asked() {
        let mut recent = Recent::default();
        // Em dois minutos, uma imagem completa a mais a cada dez segundos.
        let asked = watch(&mut recent, 0..120, 40);
        assert!((10..=12).contains(&asked), "{asked}");
        assert!(recent.pictures.len() <= 420, "{}", recent.pictures.len());
        let now = 220 * SECOND;
        let cut = recent.cut(now).unwrap();
        // Nada antes do começo: quem não sabe pular quadros abriria o vídeo no meio, sem o som junto.
        assert!(cut.pictures[0].1 && cut.pictures[0].2 == cut.from);
        // Seja quando for, perto dos trinta segundos.
        for more in 0..12 {
            watch(&mut recent, 120 + more..121 + more, 40);
            let length = recent.cut((221 + more) * SECOND).unwrap().length;
            assert!(length.abs_diff(LENGTH) < Duration::from_secs(6), "{length:?}");
        }
        // Sem o tremor da rede.
        assert!(cut.pictures.windows(2).all(|it| it[1].2 - it[0].2 == SECOND / 10));
    }

    /// Um quadro com a hora errada não tira os outros do lugar.
    #[test]
    fn one_wrong_clock_does_not_move_the_rest() {
        let mut recent = Recent::default();
        watch(&mut recent, 0..10, 40);
        let late = 15 * SECOND + SECOND / 2;
        recent.push(Codec::H264, h264(false, 1, 40), late, 110 * SECOND);
        let cut = recent.cut(110 * SECOND + 1).unwrap();
        assert!(cut.from.abs_diff(100 * SECOND) < 10_000_000, "{}", cut.from);
    }

    #[test]
    fn a_new_size_or_another_screen_starts_again() {
        let mut recent = Recent::default();
        assert!(recent.cut(SECOND).is_none());
        // Sem uma imagem completa, nada abre.
        assert!(!recent.push(Codec::H264, h264(false, 1, 40), 1, 1));
        assert!(recent.pictures.is_empty());
        watch(&mut recent, 0..10, 40);
        recent.push(Codec::H264, h264(true, 0, 42), 15 * SECOND, 110 * SECOND);
        watch(&mut recent, 11..15, 42);
        let cut = recent.cut(115 * SECOND).unwrap();
        assert_eq!(cut.length, Duration::from_secs(5));
        // Outro formato, ou um relógio que voltou: é outra transmissão.
        recent.push(Codec::H264, h264(true, 0, 42), SECOND, 116 * SECOND);
        assert_eq!(recent.pictures.len(), 1);
    }

    #[test]
    fn memory_has_a_limit() {
        let mut recent = Recent::default();
        let heavy: Arc<[u8]> = vec![1; 1 << 20].into();
        for step in 0..600_u64 {
            let picture = (heavy.clone(), step % 100 == 0);
            recent.push(Codec::H264, picture, step, step * SECOND / 30);
            assert!(recent.size <= MOST + (101 << 20));
        }
        // Sem nunca vir outra imagem completa, também.
        for step in 600..1200_u64 {
            recent.push(Codec::H264, (heavy.clone(), false), step, step * SECOND / 30);
            assert!(recent.size <= 2 * MOST + (1 << 20));
        }
    }
}
