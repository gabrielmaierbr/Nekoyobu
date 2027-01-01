//! O decodificador do aparelho, que desenha direto na tela: a imagem aberta nunca passa por aqui.

use std::time::{Duration, Instant};

use ndk::media::media_codec::{
    DequeuedInputBufferResult, DequeuedOutputBufferInfoResult, MediaCodec, MediaCodecDirection,
};
use ndk::media::media_format::MediaFormat;
use ndk::native_window::NativeWindow;
use nekoyobu_network::{Codec, Picture};

/// Quanto se espera o aparelho aceitar mais um quadro.
const PATIENCE: Duration = Duration::from_millis(200);
const TURN: Duration = Duration::from_millis(5);
const KEY_FRAME: u32 = 1;

#[derive(Clone, PartialEq, Eq)]
pub struct Window(pub NativeWindow);

/// E se algo apareceu.
pub struct Decoder(MediaCodec, bool);

impl Decoder {
    pub fn open(codec: Codec, (width, height): (u32, u32), window: &Window) -> Option<Self> {
        let kind = match codec {
            Codec::H264 => "video/avc",
            Codec::Av1 => "video/av01",
        };
        let decoder = MediaCodec::from_decoder_type(kind)?;
        let side = |side: u32| i32::try_from(side.clamp(16, 8192)).unwrap_or(1080);
        let mut format = MediaFormat::new();
        format.set_str("mime", kind);
        format.set_i32("width", side(width));
        format.set_i32("height", side(height));
        // Uma imagem completa de uma tela cheia de texto passa do que o aparelho separaria.
        format.set_i32("max-input-size", (side(width) * side(height)).max(1 << 20));
        // Mostra cada uma assim que abre. Um Android de antes disto não liga.
        format.set_i32("low-latency", 1);
        format.set_i32("priority", 0);
        decoder.configure(&format, Some(&window.0), MediaCodecDirection::Decoder).ok()?;
        decoder.start().ok()?;
        Some(Self(decoder, false))
    }

    /// Falso se o aparelho desistiu: é preciso outro, a partir de uma imagem completa.
    pub fn feed(&mut self, picture: &Picture) -> bool {
        let start = Instant::now();
        loop {
            if !self.look() || start.elapsed() > PATIENCE {
                return false;
            }
            let mut buffer = match self.0.dequeue_input_buffer(TURN) {
                Ok(DequeuedInputBufferResult::Buffer(buffer)) => buffer,
                Ok(DequeuedInputBufferResult::TryAgainLater) => continue,
                Err(_) => return false,
            };
            let place = buffer.buffer_mut();
            let is_fitting = place.len() >= picture.data.len();
            let size = if is_fitting { picture.data.len() } else { 0 };
            for (to, from) in place.iter_mut().zip(&picture.data[..size]) {
                to.write(*from);
            }
            let flags = if picture.is_keyframe { KEY_FRAME } else { 0 };
            let is_in =
                self.0.queue_input_buffer(buffer, 0, size, picture.captured_at / 1000, flags);
            return is_in.is_ok() && is_fitting && self.look();
        }
    }

    /// Algo apareceu desde a última vez que se perguntou.
    pub const fn has_shown(&mut self) -> bool {
        std::mem::replace(&mut self.1, false)
    }

    /// Põe na tela o que já abriu.
    pub fn look(&mut self) -> bool {
        loop {
            match self.0.dequeue_output_buffer(Duration::ZERO) {
                Ok(DequeuedOutputBufferInfoResult::Buffer(buffer)) => {
                    if self.0.release_output_buffer(buffer, true).is_err() {
                        return false;
                    }
                    self.1 = true;
                }
                Ok(DequeuedOutputBufferInfoResult::TryAgainLater) => return true,
                Ok(_) => {}
                Err(_) => return false,
            }
        }
    }
}

impl Drop for Decoder {
    fn drop(&mut self) {
        let _ = self.0.stop();
    }
}
