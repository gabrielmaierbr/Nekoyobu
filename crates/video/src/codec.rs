//! O que se escolhe ao compartilhar, e o que passa de um módulo a outro.

use std::sync::Arc;
use std::time::Duration;

use crate::Screen;

pub use nekoyobu_protocol::Codec;

/// Monitor ou janela, pelo identificador do sistema.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceId {
    Monitor(isize),
    Window(isize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: SourceId,
    /// Título da janela, ou nome do monitor.
    pub name: String,
    pub size: (u32, u32),
    /// Atualizações por segundo do monitor.
    pub hertz: u32,
    /// Programa dono da janela.
    pub process: Option<u32>,
    pub is_primary: bool,
}

/// Miniatura em RGBA.
#[derive(Debug, Clone)]
pub struct Preview {
    pub size: (u32, u32),
    pub pixels: Vec<u8>,
}

/// Parte da fonte, em frações de 0 a 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Region {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Quem codifica a tela.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Device {
    /// A placa dedicada, se houver. Sem codificador na placa, o processador.
    #[default]
    Automatic,
    /// A placa com este nome. Se ela não existir mais, vale o automático.
    Card(String),
    /// Só o processador, em H.264.
    Processor,
}

/// Webcam, pelo identificador do sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CameraInfo {
    pub id: String,
    pub name: String,
}

/// Por que a webcam parou ou não abriu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraTrouble {
    /// O Windows não deixa programas usarem a câmera.
    Blocked,
    /// Outro programa está usando.
    Busy,
    /// Foi desconectada.
    Gone,
    Failed(String),
}

/// Tudo que define uma transmissão.
#[derive(Debug, Clone)]
pub struct Broadcast {
    pub source: Source,
    pub region: Option<Region>,
    pub quality: Quality,
    /// Aceitos por quem assiste, do preferido ao reserva.
    pub codecs: Vec<Codec>,
    /// Em bits por segundo.
    pub bitrate: u32,
    pub device: Device,
    /// Onde a própria pessoa vê o que está mandando.
    pub mirror: Option<Arc<Screen>>,
}

impl Broadcast {
    /// Tamanho do vídeo.
    pub fn output(&self) -> (u32, u32) {
        self.quality.output(region_size(self.region, self.source.size))
    }
}

/// O maior tamanho com a mesma forma que cabe em `limit`, sem aumentar e sem lado ímpar.
pub fn reduced((width, height): (u32, u32), limit: (u32, u32)) -> (u32, u32) {
    let (w, h) = (u64::from(width.max(1)), u64::from(height.max(1)));
    let (most_w, most_h) = (u64::from(limit.0), u64::from(limit.1));
    let (w, h) = if w <= most_w && h <= most_h {
        (w, h)
    } else if w * most_h > h * most_w {
        (most_w, h * most_w / w)
    } else {
        (w * most_h / h, most_h)
    };
    let even = |side: u64| u32::try_from(side).unwrap_or(2).max(2) & !1;
    (even(w), even(h))
}

/// Tamanho da parte escolhida.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn region_size(region: Option<Region>, size: (u32, u32)) -> (u32, u32) {
    let Some(region) = region else { return size };
    let of = |fraction: f32, whole: u32| (fraction.clamp(0.0, 1.0) * whole as f32).round() as u32;
    (of(region.width, size.0), of(region.height, size.1))
}

/// Tamanho e ritmo do vídeo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Quality {
    /// Linhas da imagem. `None` usa as da fonte.
    pub height: Option<u32>,
    pub fps: u32,
}

/// Largura máxima do H.264 nas placas comuns.
const MAX_WIDTH: u32 = 4096;
/// Abaixo disto alguns codificadores recusam.
const MIN_SIZE: (u32, u32) = (256, 144);

/// Os tamanhos que se oferecem para uma câmera.
const CAMERA_HEIGHTS: [u32; 5] = [2160, 1440, 1080, 720, 480];

/// Os que esta tem. Só com tamanhos fora do comum, os que cabem no maior dela. Vazio se nada se sabe.
pub fn heights(modes: &[(u32, u32)]) -> Vec<u32> {
    let has = |height: &u32| modes.iter().any(|(it, _)| it == height);
    let exact: Vec<_> = CAMERA_HEIGHTS.into_iter().filter(has).collect();
    let Some(most) = modes.iter().map(|(height, _)| *height).max().filter(|_| exact.is_empty())
    else {
        return exact;
    };
    let smaller: Vec<_> = CAMERA_HEIGHTS.into_iter().filter(|height| *height <= most).collect();
    if smaller.is_empty() { vec![most] } else { smaller }
}

impl Quality {
    /// O que uma câmera entrega de mais perto disto: um tamanho que ela tem, e um ritmo que ela tem nesse
    /// tamanho. `modes` são as linhas e o ritmo de cada formato dela.
    pub fn within(self, modes: &[(u32, u32)]) -> Self {
        let heights = heights(modes);
        let wanted = self.height.unwrap_or(u32::MAX);
        // O maior até o pedido. Se todos passam dele, o menor.
        let height = heights.iter().copied().filter(|it| *it <= wanted).max();
        let Some(height) = height.or_else(|| heights.iter().copied().min()) else { return self };
        // Uma câmera sem os tamanhos de sempre usa o formato mais perto, e a imagem diminui.
        let nearest = modes.iter().map(|(it, _)| *it).min_by_key(|it| it.abs_diff(height));
        let rates = modes.iter().filter(|(it, _)| Some(*it) == nearest).map(|(_, fps)| *fps);
        let rate = rates.min_by_key(|fps| (fps.abs_diff(self.fps), *fps)).unwrap_or(self.fps);
        // As de 29 ou 59 são de 30 ou de 60.
        let fps = if rate.abs_diff(self.fps) <= 2 { self.fps } else { rate };
        Self { height: Some(height), fps }
    }

    /// Tamanho do vídeo de uma fonte. Nunca aumenta a imagem, só reduz.
    pub fn output(self, (width, height): (u32, u32)) -> (u32, u32) {
        let (width, height) = (width.max(1), height.max(1));
        let lines = self.height.unwrap_or(height).min(height);
        let scaled = |lines: u32| {
            u32::try_from(u64::from(width) * u64::from(lines) / u64::from(height)).unwrap_or(width)
        };
        let (mut out_width, mut out_height) = (scaled(lines), lines);
        if out_width > MAX_WIDTH {
            out_height =
                u32::try_from(u64::from(out_height) * u64::from(MAX_WIDTH) / u64::from(out_width))
                    .unwrap_or(out_height);
            out_width = MAX_WIDTH;
        }
        // A cor é guardada em blocos de dois por dois.
        (out_width.max(MIN_SIZE.0) & !1, out_height.max(MIN_SIZE.1) & !1)
    }

    /// Taxa em que a imagem fica boa em jogos, em bits por segundo.
    pub fn bitrate(self, source: (u32, u32), codec: Codec) -> u32 {
        let (width, height) = self.output(source);
        let pixels = f64::from(width) * f64::from(height);
        // Pontos medidos nos ensaios: 1440p a 60 FPS pede 8 Mbps em AV1 e 12 em H.264.
        let base = match codec {
            Codec::Av1 => 8e6,
            Codec::H264 => 12e6,
        };
        let size = (pixels / (2560.0 * 1440.0)).powf(0.75);
        // Metade dos quadros não é metade da taxa: cada um muda mais.
        let pace = (f64::from(self.fps) / 60.0).powf(0.6);
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let bits = (base * size * pace).clamp(500_000.0, 40e6) as u32;
        bits
    }
}

/// Quadro codificado, pronto para enviar.
#[derive(Debug, Clone)]
pub struct Encoded {
    pub codec: Codec,
    pub data: Arc<[u8]>,
    /// Imagem completa, que não depende das anteriores.
    pub is_whole: bool,
    /// Quando a imagem foi captada, no relógio deste computador.
    pub captured_at: u64,
}

/// Quadro recebido, ainda codificado.
#[derive(Debug, Clone)]
pub struct Packet {
    pub codec: Codec,
    pub data: Arc<[u8]>,
    pub is_keyframe: bool,
    /// Nada se perdeu desde o anterior.
    pub contiguous: bool,
    /// No relógio deste computador.
    pub captured_at: u64,
}

/// Medidas de uma transmissão.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Stats {
    pub size: (u32, u32),
    /// Formato em uso, conhecido só por quem envia.
    pub codec: Option<Codec>,
    pub fps: f32,
    /// Ao enviar, da captura ao quadro codificado. Ao assistir, da captura até a janela.
    pub delay: Duration,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Cada câmera tem os pares dela, e só eles se oferecem.
    #[test]
    fn a_camera_gives_only_what_it_has() {
        let pick = |modes: &[(u32, u32)], height, fps| {
            let quality = Quality { height: Some(height), fps }.within(modes);
            (quality.height.unwrap(), quality.fps)
        };
        // 1080p a 60, e 4K só a 30.
        let modes = [(2160, 30), (1080, 60), (1080, 30), (720, 59), (480, 15)];
        assert_eq!(heights(&modes), [2160, 1080, 720, 480]);
        assert_eq!([pick(&modes, 2160, 60), pick(&modes, 1080, 60)], [(2160, 30), (1080, 60)]);
        assert_eq!(pick(&modes, 1440, 60), (1080, 60), "não tem 1440p");
        assert_eq!([pick(&modes, 720, 60), pick(&modes, 480, 30)], [(720, 60), (480, 15)]);
        // Só até 1080p30.
        let modes = [(1080, 30), (1080, 5), (720, 30)];
        assert_eq!([pick(&modes, 2160, 60), pick(&modes, 720, 60)], [(1080, 30), (720, 30)]);
        // Só 1440p, sem nenhum menor, e só a 60.
        let modes = [(1440, 60)];
        assert_eq!(heights(&modes), [1440]);
        assert_eq!(pick(&modes, 1080, 30), (1440, 60));
        // Só 25, como na Europa.
        assert_eq!(pick(&[(1080, 25)], 1080, 60), (1080, 25));
        // Tamanhos fora do comum: usa o maior, e diminui a imagem.
        assert_eq!(heights(&[(1944, 15), (960, 30)]), [1440, 1080, 720, 480]);
        assert_eq!(pick(&[(1944, 15), (960, 30)], 1080, 30), (1080, 30));
        assert_eq!((heights(&[(240, 30)]), pick(&[(240, 30)], 720, 60)), (vec![240], (240, 30)));
        // Ainda não abriu.
        assert_eq!((heights(&[]), pick(&[], 2160, 60)), (Vec::new(), (2160, 60)));
    }

    #[test]
    fn output_shrinks_and_keeps_the_shape() {
        let quality = |height| Quality { height, fps: 60 };
        assert_eq!(quality(Some(1080)).output((2560, 1440)), (1920, 1080));
        assert_eq!(quality(None).output((2560, 1440)), (2560, 1440));
        assert_eq!(quality(Some(1440)).output((1920, 1080)), (1920, 1080));
        assert_eq!(quality(Some(720)).output((3440, 1440)), (1720, 720));
        assert_eq!(quality(None).output((5120, 1440)), (4096, 1152));
        assert_eq!(quality(None).output((101, 33)), (256, 144));
        assert_eq!(quality(None).output((0, 0)), (256, 144));
        let (width, height) = quality(Some(1080)).output((1367, 769));
        assert!(width % 2 == 0 && height % 2 == 0);
    }

    #[test]
    fn bitrate_follows_size_pace_and_format() {
        let full = (2560, 1440);
        let at = |height, fps, codec| Quality { height: Some(height), fps }.bitrate(full, codec);
        assert_eq!(at(1440, 60, Codec::Av1), 8_000_000);
        assert_eq!(at(1440, 60, Codec::H264), 12_000_000);
        assert!((4_500_000..6_000_000).contains(&at(1080, 60, Codec::Av1)));
        assert!(at(1080, 30, Codec::Av1) > at(1080, 60, Codec::Av1) / 2);
        assert!(at(720, 15, Codec::H264) >= 500_000);
    }
}
