//! O lado preso: conversa com o FFmpeg e responde pelo cano.

use std::collections::VecDeque;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::io::{self, ErrorKind, Read, StdinLock, StdoutLock};
use std::ptr;

use super::{
    DATA, END, FONT, GO, MOST_READ, MOST_TRACKS, NEED, OPEN, OPENED, PICTURE, SORRY, SOUND, VOICE,
    WORDS, Words, head, send,
};

#[repr(C)]
struct Film {
    _private: [u8; 0],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Piece {
    at: i64,
    width: i32,
    height: i32,
    len: i32,
    data: *const u8,
}

#[repr(C)]
#[derive(Default)]
struct About {
    length: i64,
    width: i32,
    height: i32,
    has_sound: i32,
    sound: i32,
    words: i32,
}

type ReadAt = unsafe extern "C" fn(*mut c_void, *mut u8, c_int) -> c_int;
type SeekTo = unsafe extern "C" fn(*mut c_void, i64, c_int) -> i64;

unsafe extern "C" {
    fn film_open(
        user: *mut c_void,
        read: ReadAt,
        seek: SeekTo,
        most_width: c_int,
        most_height: c_int,
        threads: c_int,
        about: *mut About,
    ) -> *mut Film;
    fn film_font(film: *mut Film, name: *const c_char, data: *const u8, len: c_int);
    fn film_ready(film: *mut Film, family: *const c_char);
    fn film_track(
        film: *const Film,
        kind: c_int,
        at: c_int,
        stream: *mut c_int,
        flags: *mut c_int,
        language: *mut *const c_char,
        title: *mut *const c_char,
    ) -> c_int;
    fn film_choose_words(film: *mut Film, stream: c_int);
    fn film_choose_sound(film: *mut Film, stream: c_int) -> c_int;
    fn film_go(film: *mut Film, to: i64) -> c_int;
    fn film_picture(film: *mut Film, piece: *mut Piece) -> c_int;
    fn film_sound(film: *mut Film, piece: *mut Piece) -> c_int;
}

/// `AVERROR_EOF`, e um erro qualquer de leitura.
const NO_MORE: c_int = -0x2046_4F45;
const FAILED: c_int = -5;
/// `AVSEEK_SIZE` e `AVSEEK_FORCE`.
const ASK_SIZE: c_int = 0x10000;
const FORCED: c_int = 0x20000;

/// Os dois canos, e o arquivo visto por eles.
struct Pipes {
    input: StdinLock<'static>,
    output: StdoutLock<'static>,
    /// Pedidos que chegaram enquanto se esperava um pedaço do arquivo.
    later: VecDeque<(u8, Vec<u8>)>,
    at: u64,
    size: u64,
    is_broken: bool,
}

impl Pipes {
    fn message(&mut self) -> io::Result<(u8, Vec<u8>)> {
        let (kind, len) = head(&mut self.input)?;
        let mut message = Vec::with_capacity(len);
        (&mut self.input).take(len as u64).read_to_end(&mut message)?;
        if message.len() == len {
            Ok((kind, message))
        } else {
            Err(ErrorKind::UnexpectedEof.into())
        }
    }

    fn order(&mut self) -> io::Result<(u8, Vec<u8>)> {
        self.later.pop_front().map_or_else(|| self.message(), Ok)
    }

    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let left = usize::try_from(self.size.saturating_sub(self.at)).unwrap_or(usize::MAX);
        let wanted = to.len().min(left).min(MOST_READ);
        if wanted == 0 {
            return Ok(0);
        }
        let len = u32::try_from(wanted).unwrap_or(0).to_le_bytes();
        send(&mut self.output, NEED, &[&self.at.to_le_bytes(), &len])?;
        loop {
            let (kind, message) = self.message()?;
            if kind == DATA {
                let count = message.len().min(wanted);
                to[..count].copy_from_slice(&message[..count]);
                self.at += count as u64;
                return Ok(count);
            }
            self.later.push_back((kind, message));
        }
    }
}

/// # Safety
/// `user` é o `Pipes` de `serve`, usado só por esta linha de execução, e `to` tem `len` bytes.
unsafe extern "C" fn read_at(user: *mut c_void, to: *mut u8, len: c_int) -> c_int {
    // SAFETY: ver acima.
    let (pipes, to) = unsafe {
        let len = usize::try_from(len).unwrap_or(0);
        (&mut *user.cast::<Pipes>(), std::slice::from_raw_parts_mut(to, len))
    };
    if pipes.is_broken {
        return FAILED;
    }
    match pipes.read(to) {
        Ok(0) => NO_MORE,
        Ok(count) => c_int::try_from(count).unwrap_or(FAILED),
        Err(_) => {
            pipes.is_broken = true;
            FAILED
        }
    }
}

/// # Safety
/// O mesmo de `read_at`.
unsafe extern "C" fn seek_to(user: *mut c_void, to: i64, from: c_int) -> i64 {
    // SAFETY: ver acima.
    let pipes = unsafe { &mut *user.cast::<Pipes>() };
    let start = match from & !FORCED {
        ASK_SIZE => return i64::try_from(pipes.size).unwrap_or(-1),
        0 => 0,
        1 => pipes.at,
        2 => pipes.size,
        _ => return -1,
    };
    let Some(at) = start.checked_add_signed(to) else { return -1 };
    pipes.at = at;
    i64::try_from(at).unwrap_or(-1)
}

fn text(from: *const c_char) -> Vec<u8> {
    if from.is_null() {
        return Vec::new();
    }
    // SAFETY: é um texto do FFmpeg, com fim, que vive enquanto o vídeo estiver aberto.
    let bytes = unsafe { CStr::from_ptr(from) }.to_bytes();
    bytes[..bytes.len().min(300)].to_vec()
}

fn tracks(film: *const Film, kind: c_int) -> Vec<u8> {
    let (mut count, mut all) = (0_u32, Vec::new());
    let (mut stream, mut flags) = (0, 0);
    let (mut language, mut title) = (ptr::null(), ptr::null());
    // SAFETY: as variáveis vivem durante a chamada.
    while (count as usize) < MOST_TRACKS
        && unsafe {
            film_track(
                film,
                kind,
                count.cast_signed(),
                &raw mut stream,
                &raw mut flags,
                &raw mut language,
                &raw mut title,
            )
        } != 0
    {
        all.extend(stream.to_le_bytes());
        all.extend(flags.to_le_bytes());
        for words in [text(language), text(title)] {
            all.extend(u32::try_from(words.len()).unwrap_or(0).to_le_bytes());
            all.extend(words);
        }
        count += 1;
    }
    [count.to_le_bytes().to_vec(), all].concat()
}

pub fn serve() -> io::Result<()> {
    if !nekoyobu_cage::confine() {
        return Ok(());
    }
    let mut pipes = Pipes {
        input: io::stdin().lock(),
        output: io::stdout().lock(),
        later: VecDeque::new(),
        at: 0,
        size: 0,
        is_broken: false,
    };
    // O vídeo guarda este endereço, e lê por ele a cada pedido.
    let pipes: *mut Pipes = &raw mut pipes;
    let mut fonts = Vec::new();
    let mut film: *mut Film = ptr::null_mut();
    let mut turn = 0_u32;
    loop {
        // SAFETY: uma linha de execução só. O empréstimo acaba antes de cada chamada ao FFmpeg.
        let (kind, message) = unsafe { (*pipes).order() }?;
        let mut words = Words(&message);
        if film.is_null() && !matches!(kind, FONT | OPEN) {
            return Err(ErrorKind::InvalidData.into());
        }
        match kind {
            FONT => {
                let name = CString::new(words.text()?).unwrap_or_default();
                fonts.push((name, words.0.to_vec()));
            }
            OPEN => {
                let size = words.long()?;
                let most = (words.int()?, words.int()?);
                let threads = words.int()?;
                let mut about = About::default();
                // SAFETY: `pipes` vive até o fim do processo, e os textos, durante as chamadas.
                unsafe {
                    (*pipes).size = size;
                    film = film_open(
                        pipes.cast(),
                        read_at,
                        seek_to,
                        most.0,
                        most.1,
                        threads,
                        &raw mut about,
                    );
                    if film.is_null() {
                        return send(&mut (*pipes).output, SORRY, &[]);
                    }
                    for (name, font) in &fonts {
                        let len = c_int::try_from(font.len()).unwrap_or(0);
                        film_font(film, name.as_ptr(), font.as_ptr(), len);
                    }
                    film_ready(film, fonts.first().map_or(c"Arial".as_ptr(), |it| it.0.as_ptr()));
                    send(
                        &mut (*pipes).output,
                        OPENED,
                        &[
                            &about.width.to_le_bytes(),
                            &about.height.to_le_bytes(),
                            &about.length.to_le_bytes(),
                            &about.has_sound.to_le_bytes(),
                            &about.sound.to_le_bytes(),
                            &tracks(film, 0),
                            &tracks(film, 1),
                        ],
                    )?;
                }
                fonts = Vec::new();
            }
            PICTURE | SOUND => {
                let mut piece = Piece { at: 0, width: 0, height: 0, len: 0, data: ptr::null() };
                // SAFETY: o pedaço vale até a próxima chamada, e é copiado para o cano antes dela.
                unsafe {
                    let is_picture = kind == PICTURE;
                    let made = if is_picture {
                        film_picture(film, &raw mut piece)
                    } else {
                        film_sound(film, &raw mut piece)
                    };
                    let output = &mut (*pipes).output;
                    let turn = turn.to_le_bytes();
                    if made <= 0 {
                        send(output, END, &[&turn, &u32::from(kind).to_le_bytes()])?;
                        continue;
                    }
                    let len = usize::try_from(piece.len).unwrap_or(0);
                    let data = std::slice::from_raw_parts(piece.data, len);
                    let at = piece.at.to_le_bytes();
                    let size = (piece.width.to_le_bytes(), piece.height.to_le_bytes());
                    if is_picture {
                        send(output, PICTURE, &[&turn, &at, &size.0, &size.1, data])?;
                    } else {
                        send(output, SOUND, &[&turn, &at, data])?;
                    }
                }
            }
            GO => {
                turn = words.uint()?;
                let to = i64::try_from(words.long()?).unwrap_or(0);
                // SAFETY: o vídeo está aberto.
                unsafe { film_go(film, to) };
            }
            // SAFETY: o vídeo está aberto, e uma faixa que não existe é ignorada.
            WORDS => unsafe { film_choose_words(film, words.int()?) },
            // SAFETY: o mesmo.
            VOICE => unsafe {
                film_choose_sound(film, words.int()?);
            },
            _ => {}
        }
    }
}
