//! Aparelhos de som do sistema.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use crate::Result;

#[cfg(windows)]
mod level;
#[cfg(windows)]
pub use level::set_level;
#[cfg(windows)]
mod loopback;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use loopback::listen;
#[cfg(windows)]
use windows::play as sound;
#[cfg(windows)]
pub use windows::{Priority, Stream, default_device, devices, exists, record};

#[cfg(target_os = "macos")]
mod mac;
#[cfg(target_os = "macos")]
use mac::play as sound;
#[cfg(target_os = "macos")]
pub use mac::{Stream, default_device, devices, exists, listen, playing, record};

#[cfg(target_os = "linux")]
mod pulse;
#[cfg(target_os = "linux")]
use pulse::play as sound;
#[cfg(target_os = "linux")]
pub use pulse::{Stream, default_device, devices, exists, listen, playing, record};

#[cfg(target_os = "android")]
mod android;
#[cfg(target_os = "android")]
use android::play as sound;
#[cfg(target_os = "android")]
pub use android::{Stream, default_device, devices, exists, listen, playing, record};

/// Nos outros sistemas, quem prepara a voz não precisa pedir a vez.
#[cfg(not(windows))]
pub struct Priority;

#[cfg(not(windows))]
impl Priority {
    pub const fn raise() -> Self {
        Self
    }
}

/// Como vai a captura do microfone, para o registro. Um aparelho de cada vez.
#[derive(Debug, Default)]
pub struct Health {
    channels: AtomicU32,
    period: AtomicU32,
    /// Quantas vezes o Windows disse que faltou um pedaço, e quantos quadros o programa não venceu.
    cuts: AtomicU32,
    lost: AtomicU32,
}

pub static HEALTH: Health = Health {
    channels: AtomicU32::new(0),
    period: AtomicU32::new(0),
    cuts: AtomicU32::new(0),
    lost: AtomicU32::new(0),
};

impl Health {
    #[cfg(windows)]
    fn opened(&self, channels: usize, period: u32) {
        self.channels.store(u32::try_from(channels).unwrap_or(0), Ordering::Relaxed);
        self.period.store(period, Ordering::Relaxed);
    }

    #[cfg(windows)]
    fn cut(&self) {
        self.cuts.fetch_add(1, Ordering::Relaxed);
    }

    pub fn lose(&self) {
        self.lost.fetch_add(1, Ordering::Relaxed);
    }
}

/// Canais, amostras por entrega, pedaços que faltaram e quadros perdidos, desde que o programa abriu.
pub fn microphone_health() -> [u32; 4] {
    let Health { channels, period, cuts, lost } = &HEALTH;
    [channels, period, cuts, lost].map(|it| it.load(Ordering::Relaxed))
}

static IS_SILENT: AtomicBool = AtomicBool::new(false);

/// Daqui em diante, nada deste programa sai no fone. Tudo o mais segue igual. É para os testes, que montam
/// chamadas com o microfone de verdade: quem está no computador ouviria o próprio quarto.
pub fn silence() {
    IS_SILENT.store(true, Ordering::Relaxed);
}

/// Toca o que `on_output` preencher, neste aparelho.
pub fn play(device: Option<&str>, periods: u32, mut on_output: OnOutput) -> Result<Stream> {
    let quiet = move |data: &mut [f32], channels, at| {
        on_output(data, channels, at);
        if IS_SILENT.load(Ordering::Relaxed) {
            data.fill(0.0);
        }
    };
    sound(device, periods, Box::new(quiet))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flow {
    /// Microfones.
    Input,
    /// Fones e caixas.
    Output,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    pub id: String,
    pub name: String,
}

/// Programa que está tocando algo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    pub process: u32,
    pub name: String,
}

/// No Windows os programas são escolhidos pelas janelas.
#[cfg(windows)]
pub const fn playing() -> Vec<Playing> {
    Vec::new()
}

/// Que programas ouvir, com os processos que eles abriram.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Heard {
    Only(u32),
    AllBut(u32),
}

/// Recebe amostras intercaladas, a quantidade de canais e quando a primeira foi captada.
pub type OnInput = Box<dyn FnMut(&[f32], usize, u64) + Send>;
/// Preenche amostras intercaladas. O instante é quando a primeira vai sair no fone.
pub type OnOutput = Box<dyn FnMut(&mut [f32], usize, u64) + Send>;
