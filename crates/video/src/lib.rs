//! Captura, codificação e exibição da tela, do começo ao fim na placa de vídeo.

mod codec;
mod frame;
mod games;
mod playback;
mod whole;

#[cfg(windows)]
mod arriving;
#[cfg(windows)]
mod camera;
#[cfg(windows)]
mod capture;
#[cfg(windows)]
mod decoder;
#[cfg(windows)]
mod duplicate;
#[cfg(windows)]
mod encoder;
#[cfg(windows)]
mod gpu;
mod ink;
#[cfg(windows)]
mod mirror;
#[cfg(windows)]
mod nvenc;
#[cfg(windows)]
mod outlet;
mod pace;
#[cfg(windows)]
mod plain;
#[cfg(windows)]
mod player;
#[cfg(windows)]
mod publisher;
#[cfg(windows)]
mod reel;
#[cfg(windows)]
mod software;
#[cfg(windows)]
mod sources;
pub use ink::{Ink, Place, Trace, place as place_of};
#[cfg(windows)]
mod texture;
#[cfg(windows)]
mod timer;
#[cfg(windows)]
mod viewer;

#[cfg(windows)]
pub use camera::{Camera, cameras};
#[cfg(windows)]
pub use nekoyobu_film::{IS_HERE as HAS_FILM, WORD as FILM_WORD, serve as serve_film};
#[cfg(windows)]
pub use player::Player;
#[cfg(windows)]
pub use publisher::{Publisher, cards, playable, preferred_adapter, settle};
#[cfg(windows)]
pub use sources::{list, measure, pick, preview, tallest};
#[cfg(windows)]
pub use texture::{adapter, import, refresh};
#[cfg(windows)]
pub use viewer::Viewer;

#[cfg(not(windows))]
mod linux;
#[cfg(not(windows))]
pub use linux::{
    Camera, Player, Publisher, Viewer, adapter, cameras, cards, import, list, measure, pick,
    playable, preferred_adapter, preview, refresh, settle, tallest,
};

pub use codec::{
    Broadcast, CameraInfo, CameraTrouble, Codec, Device, Encoded, Packet, Preview, Quality, Region,
    Source, SourceId, Stats, heights, region_size,
};
pub use frame::{Frame, Screen, SharedTexture};
pub use games::{Game, bring_back, game, is_open};
pub use playback::{Film, Lack, Manner, Playback, Sound, Track};
pub use whole::Heads;

/// Quem mostra a lista do que compartilhar é o sistema, e não o programa.
pub const SYSTEM_PICKS: bool = cfg!(target_os = "linux");

/// Reconhece o jogo aberto.
pub const KNOWS_GAMES: bool = cfg!(windows);

/// Dá para captar a mesma tela duas vezes, para uma versão mais leve. No Linux e no Mac, o sistema perguntaria
/// de novo o que compartilhar.
pub const SPLITS: bool = cfg!(windows);

/// Os vídeos do chat tocam aqui dentro. Onde não, abrem no programa que a pessoa usa.
pub const PLAYS_FILMS: bool = cfg!(windows);

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;
