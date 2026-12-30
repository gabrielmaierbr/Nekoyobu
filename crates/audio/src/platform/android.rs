//! Som no Android, pelo AAudio. O sistema escolhe o aparelho: alto-falante, fone ou Bluetooth. Quando ele
//! muda, o fluxo cai, e quem o mantém o abre de novo no lugar certo.

use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use ndk::audio::{
    AudioCallbackResult, AudioContentType, AudioDirection, AudioFormat, AudioInputPreset,
    AudioPerformanceMode, AudioStream, AudioStreamBuilder, AudioUsage,
};
use nekoyobu_clock as clock;

use super::{Device, Flow, Heard, OnInput, OnOutput, Playing};
use crate::Result;
use crate::block::SAMPLE_RATE;

/// Aparelho aberto. Fecha ao ser descartado.
pub struct Stream {
    /// Só existe para ser descartado.
    _open: AudioStream,
    failed: Arc<AtomicBool>,
}

impl Stream {
    /// Parou de responder ou foi desligado.
    pub fn has_failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// Quem escolhe é o sistema.
    #[allow(clippy::unused_self)] // Nos outros sistemas ele tem nome.
    pub const fn device(&self) -> &str {
        ""
    }
}

fn builder(direction: AudioDirection, channels: i32) -> Result<AudioStreamBuilder> {
    Ok(AudioStreamBuilder::new()?
        .direction(direction)
        .format(AudioFormat::PCM_Float)
        .sample_rate(i32::try_from(SAMPLE_RATE)?)
        .channel_count(channels)
        .performance_mode(AudioPerformanceMode::LowLatency))
}

/// Abre e começa. O fluxo cai quando o fone sai, por exemplo.
fn start(
    builder: AudioStreamBuilder,
    mut on_data: impl FnMut(&AudioStream, *mut c_void, usize, usize) + Send + 'static,
) -> Result<Stream> {
    let failed = Arc::new(AtomicBool::new(false));
    let fell = failed.clone();
    let open = builder
        .data_callback(Box::new(move |stream, data, frames| {
            let frames = usize::try_from(frames).unwrap_or(0);
            let channels = usize::try_from(stream.channel_count()).unwrap_or(1).max(1);
            if !data.is_null() && frames > 0 {
                on_data(stream, data, frames, channels);
            }
            AudioCallbackResult::Continue
        }))
        .error_callback(Box::new(move |_, _| fell.store(true, Ordering::Relaxed)))
        .open_stream()?;
    open.request_start()?;
    Ok(Stream { _open: open, failed })
}

fn length(frames: usize) -> u64 {
    frames as u64 * 1_000_000_000 / u64::from(SAMPLE_RATE)
}

#[allow(unsafe_code)]
pub fn record(_: Option<&str>, mut on_input: OnInput) -> Result<Stream> {
    // O jeito de telefonema: o próprio aparelho já tira parte do eco do alto-falante.
    let builder =
        builder(AudioDirection::Input, 1)?.input_preset(AudioInputPreset::VoiceCommunication);
    start(builder, move |_, data, frames, channels| {
        // SAFETY: o sistema entrega `frames` quadros deste formato, só durante esta chamada.
        let samples = unsafe { std::slice::from_raw_parts(data.cast::<f32>(), frames * channels) };
        on_input(samples, channels, clock::now().saturating_sub(length(frames)));
    })
}

#[allow(unsafe_code)]
pub fn play(_: Option<&str>, _: u32, mut on_output: OnOutput) -> Result<Stream> {
    let builder = builder(AudioDirection::Output, 2)?
        .usage(AudioUsage::VoiceCommunication)
        .content_type(AudioContentType::Speech);
    start(builder, move |stream, data, frames, channels| {
        // SAFETY: o sistema dá espaço para `frames` quadros deste formato, só durante esta chamada.
        let samples =
            unsafe { std::slice::from_raw_parts_mut(data.cast::<f32>(), frames * channels) };
        samples.fill(0.0);
        // O que já está na fila toca antes.
        let ahead = length(usize::try_from(stream.buffer_size_in_frames()).unwrap_or(0));
        on_output(samples, channels, clock::now() + ahead);
    })
}

/// O Android não conta a um app o que os outros tocam.
pub fn listen(_: Heard, _: OnInput) -> Result<Stream> {
    Err("o Android não deixa".into())
}

pub const fn playing() -> Vec<Playing> {
    Vec::new()
}

#[allow(clippy::unnecessary_wraps)] // Nos outros sistemas, perguntar pode falhar.
pub const fn devices(_: Flow) -> Result<Vec<Device>> {
    Ok(Vec::new())
}

pub const fn default_device(_: Flow) -> Option<String> {
    None
}

pub const fn exists(_: &str) -> bool {
    false
}
