//! Microfone, voz recebida e sons do programa.
//!
//! Não decide quem está mudo: obedece ao que [`Engine::set_sending`] e
//! [`Engine::set_hearing`] mandarem.

mod bands;
pub mod block;
mod cleaner;
mod clip;
pub mod codec;
mod cues;
mod engine;
mod gate;
pub mod jingle;
mod keeper;
mod level;
mod memory;
mod microphone;
pub mod note;
pub mod outside;
mod platform;
mod player;
mod sound;
mod speaker;

pub use bands::{BANDS, Bands};
pub use clip::{Clip, ClipFeed};
pub use cues::{Cue, Cues};
pub use engine::{Engine, LIVE_DELAY, Music, Speakers, Stats, Stream, kept};
pub use level::Level;
pub use platform::{Device, Flow, Heard, Playing, devices, microphone_health, playing, silence};
pub use player::{MAX_VOLUME, Volume};
pub use sound::ScreenSound;
#[cfg(windows)]
pub use sound::hush;
pub use speaker::Speaker;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
