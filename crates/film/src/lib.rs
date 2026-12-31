//! Abre vídeos que o sistema não abre, com o FFmpeg e a libass, e escreve as legendas na imagem.
//!
//! Quem lê o arquivo dos outros é outra cópia do programa, sem permissão para nada
//! (`nekoyobu_cage`). Um vídeo feito de má-fé alcançaria um processo sem arquivos, sem rede e sem tela:
//! até os pedaços do próprio vídeo ela pede por aqui. Tudo pelo processador, sem a placa.
#![allow(unsafe_code)] // O FFmpeg é escrito em C.

use std::fs::File;
use std::io::{self, ErrorKind, Read, Write};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use nekoyobu_cage::Cage;

#[cfg(has_film)]
mod inside;

/// A palavra com que a cópia presa começa.
pub const WORD: &str = "--filme";
/// Este programa foi montado com o FFmpeg.
pub const IS_HERE: bool = cfg!(has_film);

/// O vídeo em 4K guarda umas vinte imagens de uma vez.
const MEMORY: usize = 1536 * 1024 * 1024;
/// O maior pedaço que ela pede do arquivo.
const MOST_READ: usize = 1024 * 1024;
const MOST_SOUND: usize = 8 * 1024 * 1024;
const MOST_TRACKS: usize = 64;

// O que se pede a ela.
const OPEN: u8 = 1;
const DATA: u8 = 2;
const PICTURE: u8 = 3;
const SOUND: u8 = 4;
const GO: u8 = 5;
const WORDS: u8 = 6;
const VOICE: u8 = 7;
const FONT: u8 = 8;
// O que só ela diz.
const NEED: u8 = 9;
const OPENED: u8 = 10;
const END: u8 = 11;
const SORRY: u8 = 12;

/// Uma faixa de som ou de legenda do arquivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Track {
    pub stream: i32,
    /// Como o arquivo diz: `por`, `jpn`.
    pub language: String,
    pub title: String,
    pub is_default: bool,
    /// Só as placas e os trechos em outra língua.
    pub is_forced: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct About {
    pub size: (u32, u32),
    pub length: Duration,
    /// A faixa que toca.
    pub sound: Option<i32>,
    /// Há som, e nem o FFmpeg o abre.
    pub is_silent: bool,
    pub sounds: Vec<Track>,
    pub words: Vec<Track>,
}

/// Uma resposta, com o número do pulo a que pertence: as de antes do último já não servem.
#[derive(Debug)]
pub enum Answer {
    Picture {
        turn: u32,
        at: Duration,
        size: (u32, u32),
        pixels: Vec<u8>,
    },
    Sound {
        turn: u32,
        at: Duration,
        samples: Vec<f32>,
    },
    /// Acabou a imagem, ou o som.
    End {
        turn: u32,
        is_picture: bool,
    },
}

/// Lê do arquivo neste ponto, esperando chegar se preciso. `None` encerra.
pub type Source = Box<dyn FnMut(u64, &mut [u8]) -> Option<usize> + Send>;

/// O vídeo aberto do lado de fora. Descartar encerra o processo.
pub struct Worker {
    _cage: Cage,
    to: Arc<Mutex<File>>,
    answers: Receiver<Heard>,
    size: (u32, u32),
}

enum Heard {
    Opened(About),
    Answer(Answer),
    Sorry,
}

fn send(to: &mut impl Write, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
    let len: usize = parts.iter().map(|part| part.len()).sum();
    let len = u32::try_from(len).map_err(|_| ErrorKind::InvalidInput)?;
    let mut head = [kind, 0, 0, 0, 0];
    head[1..].copy_from_slice(&len.to_le_bytes());
    to.write_all(&head)?;
    for part in parts {
        to.write_all(part)?;
    }
    to.flush()
}

/// O tipo e o tamanho do que vem.
fn head(from: &mut impl Read) -> io::Result<(u8, usize)> {
    let mut head = [0; 5];
    from.read_exact(&mut head)?;
    Ok((head[0], u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize))
}

/// Lê os números e os textos de uma mensagem, sem confiar em nada dela.
struct Words<'a>(&'a [u8]);

impl Words<'_> {
    fn take<const N: usize>(&mut self) -> io::Result<[u8; N]> {
        let (first, rest) = self.0.split_first_chunk().ok_or(ErrorKind::InvalidData)?;
        self.0 = rest;
        Ok(*first)
    }

    fn int(&mut self) -> io::Result<i32> {
        self.take().map(i32::from_le_bytes)
    }

    fn uint(&mut self) -> io::Result<u32> {
        self.take().map(u32::from_le_bytes)
    }

    fn long(&mut self) -> io::Result<u64> {
        self.take().map(u64::from_le_bytes)
    }

    fn text(&mut self) -> io::Result<String> {
        let len = self.uint()? as usize;
        let (first, rest) = self.0.split_at_checked(len).ok_or(ErrorKind::InvalidData)?;
        self.0 = rest;
        let text = String::from_utf8_lossy(first);
        Ok(text.chars().filter(|it| !it.is_control()).take(80).collect())
    }

    fn tracks(&mut self) -> io::Result<Vec<Track>> {
        let count = (self.uint()? as usize).min(MOST_TRACKS);
        (0..count)
            .map(|_| {
                let (stream, flags) = (self.int()?, self.int()?);
                let (language, title) = (self.text()?, self.text()?);
                let (is_default, is_forced) = (flags & 1 != 0, flags & 2 != 0);
                Ok(Track { stream, language, title, is_default, is_forced })
            })
            .collect()
    }
}

fn read_about(message: &[u8], most: (u32, u32)) -> io::Result<About> {
    let mut words = Words(message);
    let (width, height) = (words.uint()?, words.uint()?);
    // Deitado ou em pé, cabe no que se pediu.
    let longest = most.0.max(most.1);
    if width == 0 || height == 0 || width > longest || height > longest {
        return Err(ErrorKind::InvalidData.into());
    }
    let length = Duration::from_micros(words.long()?);
    let (has_sound, sound) = (words.int()?, words.int()?);
    Ok(About {
        size: (width, height),
        length,
        sound: (has_sound > 0).then_some(sound),
        is_silent: has_sound < 0,
        sounds: words.tracks()?,
        words: words.tracks()?,
    })
}

/// O que ela responde, até fechar. Os pedaços do arquivo são entregues daqui mesmo.
fn listen(
    from: &mut File,
    to: &Mutex<File>,
    mut source: Source,
    most: (u32, u32),
    tell: impl Fn(Heard) -> bool,
) -> io::Result<()> {
    let bad = || io::Error::from(ErrorKind::InvalidData);
    let mut size = (0, 0);
    let mut piece = Vec::new();
    loop {
        let (kind, len) = head(from)?;
        let limit = match kind {
            PICTURE => 20 + size.0 as usize * size.1 as usize * 4,
            SOUND => MOST_SOUND,
            _ => 64 * 1024,
        };
        if len > limit {
            return Err(bad());
        }
        let mut message = vec![0; if kind == PICTURE { 20.min(len) } else { len }];
        from.read_exact(&mut message)?;
        let mut words = Words(&message);
        let heard = match kind {
            NEED => {
                let (at, wanted) = (words.long()?, words.uint()? as usize);
                piece.resize(wanted.min(MOST_READ), 0);
                let Some(count) = source(at, &mut piece) else { return Ok(()) };
                let mut to = to.lock().unwrap_or_else(PoisonError::into_inner);
                send(&mut *to, DATA, &[&piece[..count.min(piece.len())]])?;
                continue;
            }
            OPENED => {
                let about = read_about(&message, most)?;
                size = about.size;
                Heard::Opened(about)
            }
            PICTURE => {
                let turn = words.uint()?;
                let at = Duration::from_micros(words.long()?);
                let now = (words.uint()?, words.uint()?);
                if now != size || len != limit {
                    return Err(bad());
                }
                let mut pixels = Vec::with_capacity(len - 20);
                from.take(len as u64 - 20).read_to_end(&mut pixels)?;
                if pixels.len() != len - 20 {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                Heard::Answer(Answer::Picture { turn, at, size: now, pixels })
            }
            SOUND => {
                let turn = words.uint()?;
                let at = Duration::from_micros(words.long()?);
                let samples = words.0.as_chunks::<4>().0.iter().map(|it| f32::from_le_bytes(*it));
                // Um número que não é número calaria a saída inteira.
                let samples =
                    samples.map(|it| if it.is_finite() { it.clamp(-1.0, 1.0) } else { 0.0 });
                Heard::Answer(Answer::Sound { turn, at, samples: samples.collect() })
            }
            END => {
                let turn = words.uint()?;
                Heard::Answer(Answer::End { turn, is_picture: words.uint()? == u32::from(PICTURE) })
            }
            SORRY => Heard::Sorry,
            _ => return Err(bad()),
        };
        if !tell(heard) {
            return Ok(());
        }
    }
}

impl Worker {
    /// `fonts` são as letras das legendas que não trazem as próprias, e a primeira é a de sempre.
    ///
    /// # Errors
    /// Quando o sistema não deixa começar, ou o arquivo não é um vídeo que se abra.
    pub fn open(
        size: u64,
        most: (u32, u32),
        fonts: &[(&str, &[u8])],
        source: Source,
    ) -> io::Result<(Self, About)> {
        if !IS_HERE {
            return Err(ErrorKind::Unsupported.into());
        }
        let mut cage = Cage::start_roomy(WORD, MEMORY)?;
        let (to, mut from) = cage.pipes().ok_or(ErrorKind::BrokenPipe)?;
        let to = Arc::new(Mutex::new(to));
        let (sender, answers) = channel();
        let mouth = to.clone();
        thread::spawn(move || {
            let result =
                listen(&mut from, &mouth, source, most, |heard| sender.send(heard).is_ok());
            if result.is_err() {
                let _ = sender.send(Heard::Sorry);
            }
        });
        // Metade dos núcleos, para quem joga enquanto assiste.
        let threads =
            thread::available_parallelism().map_or(2, |count| (count.get() / 2).clamp(1, 6));
        let mut worker = Self { _cage: cage, to, answers, size: (0, 0) };
        for (name, font) in fonts {
            let len = u32::try_from(name.len()).unwrap_or(0).to_le_bytes();
            worker.order(FONT, &[&len, name.as_bytes(), font])?;
        }
        worker.order(
            OPEN,
            &[
                &size.to_le_bytes(),
                &most.0.to_le_bytes(),
                &most.1.to_le_bytes(),
                &u32::try_from(threads).unwrap_or(1).to_le_bytes(),
            ],
        )?;
        // Sem prazo: o começo do arquivo pode ainda estar chegando. Quem desiste fecha a fonte.
        match worker.answers.recv() {
            Ok(Heard::Opened(about)) => {
                worker.size = about.size;
                Ok((worker, about))
            }
            _ => Err(ErrorKind::InvalidData.into()),
        }
    }

    fn order(&self, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
        send(&mut *self.to.lock().unwrap_or_else(PoisonError::into_inner), kind, parts)
    }

    /// Pede o próximo quadro, que chega por `next`.
    ///
    /// # Errors
    /// Quando ela caiu.
    pub fn ask_picture(&self) -> io::Result<()> {
        self.order(PICTURE, &[])
    }

    /// # Errors
    /// Quando ela caiu.
    pub fn ask_sound(&self) -> io::Result<()> {
        self.order(SOUND, &[])
    }

    /// As respostas passam a trazer `turn`.
    ///
    /// # Errors
    /// Quando ela caiu.
    pub fn go(&self, turn: u32, to: Duration) -> io::Result<()> {
        let to = u64::try_from(to.as_micros()).unwrap_or(0);
        self.order(GO, &[&turn.to_le_bytes(), &to.to_le_bytes()])
    }

    /// `None` tira as legendas. Vale do próximo quadro pedido em diante.
    ///
    /// # Errors
    /// Quando ela caiu.
    pub fn choose_words(&self, stream: Option<i32>) -> io::Result<()> {
        self.order(WORDS, &[&stream.unwrap_or(-1).to_le_bytes()])
    }

    /// Precisa de um `go` em seguida.
    ///
    /// # Errors
    /// Quando ela caiu.
    pub fn choose_sound(&self, stream: i32) -> io::Result<()> {
        self.order(VOICE, &[&stream.to_le_bytes()])
    }

    /// Espera a próxima resposta.
    ///
    /// # Errors
    /// Quando ela caiu, ou a fonte encerrou.
    pub fn next(&self) -> io::Result<Answer> {
        match self.answers.recv() {
            Ok(Heard::Answer(answer)) => Ok(answer),
            _ => Err(ErrorKind::BrokenPipe.into()),
        }
    }
}

/// A vida da cópia presa: abre o vídeo que lhe entregam aos pedaços, até o programa fechar.
pub fn serve() {
    #[cfg(has_film)]
    let _ = inside::serve();
}

/// O nome da letra reserva, como a libass a procura: não é o do arquivo.
const FAMILY: &str = "Arial";

/// As letras das legendas que pedem uma que não veio no vídeo.
pub fn letters() -> Vec<(&'static str, Vec<u8>)> {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    let folder = std::path::Path::new(&root).join("Fonts");
    let files = ["arial.ttf", "arialbd.ttf", "ariali.ttf", "arialbi.ttf"];
    files.iter().filter_map(|name| Some((FAMILY, std::fs::read(folder.join(name)).ok()?))).collect()
}

/// Qual legenda aparece sem ninguém escolher: a da língua da pessoa, com as falas todas e, se o arquivo
/// diz, do país dela. Sem nenhuma, a que ele marcou. `near` são pedaços do título, em minúsculas.
pub fn usual_words(tracks: &[Track], wanted: &[&str], near: &[&str]) -> Option<i32> {
    /// Só placas e músicas, sem as falas. Nem todo arquivo as marca como tal.
    const PARTS: [&str; 9] =
        ["sign", "song", "forced", "placa", "música", "musica", "karaok", "forçad", "letreiro"];
    let title = |it: &Track| it.title.to_lowercase();
    let speaks = |it: &&Track| wanted.iter().any(|one| it.language.eq_ignore_ascii_case(one));
    let is_part = |it: &Track| it.is_forced || PARTS.iter().any(|part| title(it).contains(part));
    let is_near = |it: &Track| near.iter().any(|part| title(it).contains(part));
    let mine = tracks.iter().filter(speaks);
    // `min_by_key` fica com o primeiro entre iguais.
    let best = mine.min_by_key(|it| (is_part(it), !is_near(it)));
    let marked = || tracks.iter().find(|it| it.is_default);
    best.or_else(marked).or_else(|| tracks.first()).map(|it| it.stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(stream: i32, language: &str, is_default: bool, is_forced: bool) -> Track {
        Track { stream, language: language.into(), title: String::new(), is_default, is_forced }
    }

    #[test]
    fn the_words_are_in_my_language() {
        let all = [
            track(2, "eng", true, false),
            track(3, "por", false, true),
            track(4, "POR", false, false),
        ];
        assert_eq!(usual_words(&all, &["por", "pob", "pt"], &[]), Some(4));
        assert_eq!(usual_words(&all[..2], &["por"], &[]), Some(3));
        assert_eq!(usual_words(&all, &["spa"], &[]), Some(2));
        assert_eq!(usual_words(&[], &["por"], &[]), None);
        // Três em português: só as placas, a de Portugal e a do Brasil.
        let named = |stream, title: &str| Track {
            title: title.into(),
            ..track(stream, "por", false, false)
        };
        let all = [
            named(2, "Signs & Songs"),
            named(3, "Português"),
            named(4, "Português (Brasil)"),
            named(5, "Português (Brasil) Placas"),
        ];
        assert_eq!(usual_words(&all, &["por"], &["bras", "braz"]), Some(4));
        assert_eq!(usual_words(&all[..2], &["por"], &["bras"]), Some(3));
    }

    /// Ela pode ter sido tomada por um vídeo de má-fé: nada do que diz é aceito sem conferir.
    #[test]
    fn a_lie_from_the_other_side_is_refused() {
        let say = |width: u32| {
            let mut message = Vec::new();
            message.extend(width.to_le_bytes());
            message.extend(1080_u32.to_le_bytes());
            message.extend(5_000_000_u64.to_le_bytes());
            message.extend([1_i32, 1, 0, 0].iter().flat_map(|it| it.to_le_bytes()));
            message
        };
        let most = (2560, 1440);
        let about = read_about(&say(1920), most).unwrap();
        assert_eq!((about.size, about.sound), ((1920, 1080), Some(1)));
        assert!(read_about(&say(60_000), most).is_err());
        assert!(read_about(&say(1920)[..20], most).is_err());
        let mut long = 1_u32.to_le_bytes().to_vec();
        long.extend([0; 8]);
        long.extend(u32::MAX.to_le_bytes());
        assert!(Words(&long).tracks().is_err());
    }
}
