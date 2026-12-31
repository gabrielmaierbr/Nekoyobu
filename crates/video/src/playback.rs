//! Vídeo do chat: o que é igual em todos os sistemas.

use std::ffi::OsString;
use std::fs::File;
use std::io;
use std::path::Path;
use std::time::Duration;

/// Por onde sai o som do vídeo: dois canais intercalados, em 48 kHz.
pub trait Sound: Send {
    /// Quantas amostras ainda cabem.
    fn free(&self) -> usize;
    /// Guarda o que couber e diz quanto foi.
    fn push(&mut self, samples: &[f32]) -> usize;
    /// Pares já tocados.
    fn played(&self) -> u64;
    /// Joga fora o que não tocou.
    fn clear(&mut self);
    fn hold(&mut self, on: bool);
}

/// O arquivo, já aberto, que pode ainda estar chegando. Aberto, ele pode até mudar de nome.
#[derive(Debug)]
pub struct Film {
    pub file: File,
    pub name: OsString,
    /// Tamanho quando estiver completo.
    pub size: u64,
}

impl Film {
    /// # Errors
    /// Quando o arquivo não existe mais, ou não pode ser lido.
    pub fn open(path: &Path, size: u64) -> io::Result<Self> {
        let name = path.file_name().unwrap_or_default().to_owned();
        Ok(Self { file: File::open(path)?, name, size })
    }
}

/// Como o vídeo está agora.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Playback {
    /// `None` enquanto não abriu.
    pub size: Option<(u32, u32)>,
    pub length: Duration,
    pub position: Duration,
    pub paused: bool,
    pub ended: bool,
    /// Falta chegar o próximo pedaço.
    pub waiting: bool,
    /// Por que não toca.
    pub trouble: Option<String>,
    /// O que falta para tocar, quando se sabe.
    pub lack: Option<Lack>,
    /// Há som no arquivo, em um formato que não se abre aqui: só a imagem toca.
    pub is_silent: bool,
    /// As faixas do arquivo, quando se pode escolher, e as que valem.
    pub sounds: Vec<Track>,
    pub sound: Option<i32>,
    pub words: Vec<Track>,
    pub word: Option<i32>,
}

/// Uma faixa de som ou de legenda.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub stream: i32,
    /// Como o arquivo diz: `por`, `jpn`.
    pub language: String,
    pub title: String,
}

/// Como abrir um vídeo.
#[derive(Debug, Clone, Default)]
pub struct Manner {
    /// Primeiro com o tocador do programa, que escreve as legendas. Sem isto, ele só entra quando o
    /// Windows não abre o vídeo.
    pub with_words: bool,
    /// A língua das legendas, nos nomes que os arquivos usam.
    pub languages: &'static [&'static str],
    /// Pedaços do título da que é do país da pessoa, quando há mais de uma na língua dela.
    pub near: &'static [&'static str],
}

/// O que há no arquivo que este Windows não abre.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lack {
    /// Falta a extensão da Microsoft.
    Hevc,
    /// H.264 com dez bits por cor. O Windows não abre de jeito nenhum.
    TenBits,
}
