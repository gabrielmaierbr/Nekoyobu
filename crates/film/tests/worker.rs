//! A cópia presa abrindo vídeos de verdade, e vídeos estragados. Este arquivo é o programa e a cópia: por
//! isso não usa a bancada comum de testes.
//!
//! `NEKO_FILMES=<pasta> cargo test --release -p nekoyobu-film --test worker`. Com `NEKO_FOTOS=<pasta>`,
//! grava um quadro de cada um, em BMP.

use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nekoyobu_film::{Answer, IS_HERE, WORD, Worker, letters, serve, usual_words};

const MOST: (u32, u32) = (2560, 1440);

fn main() {
    if std::env::args().nth(1).as_deref() == Some(WORD) {
        return serve();
    }
    let Some(folder) = std::env::var_os("NEKO_FILMES").filter(|_| IS_HERE) else {
        println!("sem vídeos, ou sem o FFmpeg: nada a provar");
        return;
    };
    let mut files: Vec<_> =
        Path::new(&folder).read_dir().unwrap().map(|it| it.unwrap().path()).collect();
    files.retain(|it| it.extension().is_some_and(|it| it == "mkv" || it == "mp4"));
    files.sort();
    for path in &files {
        let name = path.file_stem().unwrap().to_string_lossy().into_owned();
        let bytes = Arc::new(std::fs::read(path).unwrap());
        let (count, spent, photo, jumped) =
            watch(&bytes, true).unwrap_or_else(|why| panic!("{name}: {why}"));
        let speed = f64::from(count) / spent.as_secs_f64();
        println!("certo {name}: {count} quadros em {spent:.1?}, {speed:.0} por segundo");
        if let Some(to) = std::env::var_os("NEKO_FOTOS") {
            let (size, pixels) = photo.unwrap();
            save(&Path::new(&to).join(format!("{name}.bmp")), size, &pixels);
            let (size, pixels) = jumped.unwrap();
            save(&Path::new(&to).join(format!("{name}-pulo.bmp")), size, &pixels);
        }
    }
    // Estragados de todo jeito: a cópia pode desistir ou cair, e quem a chamou continua de pé.
    let (mut opened, mut refused) = (0, 0);
    let mut dice = 7_u64;
    for round in 0..60 {
        let bytes = std::fs::read(&files[round % files.len()]).unwrap();
        let mut bytes = bytes[..bytes.len().min(1_500_000)].to_vec();
        for _ in 0..=(round * 7) {
            dice = dice
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            // Metade no começo, onde o arquivo diz como é.
            let len = if dice & 1 == 0 { bytes.len() } else { 6000 };
            let at = (dice >> 20) as usize % len;
            bytes[at] = (dice >> 50) as u8;
        }
        match watch(&Arc::new(bytes), false) {
            Ok(_) => opened += 1,
            Err(_) => refused += 1,
        }
    }
    println!("estragados: {opened} abertos até onde dava, {refused} recusados");
}

type Photo = ((u32, u32), Vec<u8>);
type Seen = (u32, Duration, Option<Photo>, Option<Photo>);

fn watch(bytes: &Arc<Vec<u8>>, whole: bool) -> Result<Seen, String> {
    let file = bytes.clone();
    let source = Box::new(move |at: u64, to: &mut [u8]| {
        let from = usize::try_from(at).ok().and_then(|at| file.get(at..)).unwrap_or_default();
        let len = from.len().min(to.len());
        to[..len].copy_from_slice(&from[..len]);
        Some(len)
    });
    // As mesmas que o programa entrega.
    let fonts = letters();
    let fonts: Vec<_> = fonts.iter().map(|(name, font)| (*name, font.as_slice())).collect();
    let text = |error: std::io::Error| error.to_string();
    let (worker, about) = Worker::open(bytes.len() as u64, MOST, &fonts, source).map_err(text)?;
    worker.choose_words(usual_words(&about.words, &["por"], &[])).map_err(text)?;
    let start = Instant::now();
    let (mut count, mut photo, mut last) = (0, None, Duration::ZERO);
    let most = if whole { u32::MAX } else { 40 };
    for _ in 0..3 {
        worker.ask_picture().map_err(text)?;
    }
    while count < most {
        match worker.next().map_err(text)? {
            Answer::Picture { at, size, pixels, .. } => {
                if whole {
                    assert!(at >= last, "fora de ordem: {at:?} depois de {last:?}");
                    last = at;
                }
                count += 1;
                if count == 30 {
                    photo = Some((size, pixels));
                }
                worker.ask_picture().map_err(text)?;
            }
            Answer::End { is_picture: true, .. } => break,
            _ => {}
        }
    }
    let spent = start.elapsed();
    let mut jumped = None;
    if whole {
        // Pular para o meio, com e sem a legenda, e voltar ao começo.
        for (turn, to) in [(1, about.length / 2), (2, about.length / 2), (3, Duration::ZERO)] {
            if turn == 2 {
                worker.choose_words(None).map_err(text)?;
            }
            worker.go(turn, to).map_err(text)?;
            worker.ask_picture().map_err(text)?;
            loop {
                match worker.next().map_err(text)? {
                    Answer::Picture { turn: now, at, size, pixels } if now == turn => {
                        if turn == 1 {
                            jumped = Some((size, pixels));
                        } else if turn == 2 && !about.words.is_empty() {
                            // A fala pede uma letra que não veio no vídeo.
                            let below = pixels.len() * 4 / 5;
                            let with = &jumped.as_ref().unwrap().1[below..];
                            let count = with.iter().zip(&pixels[below..]).filter(|(a, b)| a != b);
                            if count.count() < 2000 {
                                return Err("a legenda não apareceu".into());
                            }
                        }
                        assert!(
                            at.abs_diff(to) < Duration::from_millis(120),
                            "{at:?} em vez de {to:?}"
                        );
                        break;
                    }
                    Answer::End { turn: now, .. } if now == turn => {
                        return Err("acabou ao pular".into());
                    }
                    _ => {}
                }
            }
        }
    }
    Ok((count, spent, photo, jumped))
}

fn save(path: &Path, (width, height): (u32, u32), pixels: &[u8]) {
    let mut file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let len = 54 + pixels.len() as u32;
    file.write_all(b"BM").unwrap();
    for number in [len, 0, 54, 40, width, height.wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
        file.write_all(&number.to_le_bytes()).unwrap();
    }
    file.write_all(pixels).unwrap();
}
