//! Stickers: uma coleção na pasta do perfil, feita de imagens da pessoa ou dos que ela recebeu.
//!
//! Vão pelo chat como uma imagem comum, com um nome que os reconhece. Um programa antigo mostra a
//! imagem.

use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{fs, io};

use image::{ExtendedColorType, ImageEncoder, Rgba, RgbaImage};
use nekoyobu_hub::sha256;

use crate::pictures::{self, Picture, is_picture};
use crate::portraits::{Cut, Draft, cut_frames, cut_out};

/// Lado de um que se faz aqui, em pontos.
pub const SIDE: u32 = 320;
/// Quantos cabem na coleção.
pub const MOST: usize = 200;
/// O maior que se guarda, em bytes. Um animado é o que mais pesa.
const LARGEST: u64 = 5 * 1024 * 1024;
const NAME: &str = "sticker-";

/// O recorte de um sticker.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Form {
    /// Como a imagem é, com a transparência que tiver.
    #[default]
    Whole,
    Rounded,
    Circle,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Look {
    pub form: Form,
    /// Contorno branco, como um adesivo de papel.
    pub outline: bool,
}

/// Um da coleção.
#[derive(Debug, Clone)]
pub struct Sticker {
    pub path: PathBuf,
    pub picture: Picture,
}

pub fn is_sticker(name: &str) -> bool {
    name.starts_with(NAME) && is_picture(name)
}

fn folder(data: &Path) -> PathBuf {
    data.join("Stickers")
}

/// Os caminhos, do mais novo ao mais antigo.
fn paths(data: &Path) -> Vec<PathBuf> {
    let files = fs::read_dir(folder(data)).into_iter().flatten().flatten();
    let mut all: Vec<_> = files
        .filter(|file| is_sticker(&file.file_name().to_string_lossy()))
        .filter_map(|file| Some((file.metadata().ok()?.modified().ok()?, file.path())))
        .collect();
    all.sort_by(|a, b| b.cmp(a));
    all.truncate(MOST);
    all.into_iter().map(|(_, path)| path).collect()
}

/// Abre a coleção inteira. Demora um pouco: chame fora da janela.
pub fn all(data: &Path) -> Vec<Sticker> {
    let open = |path: PathBuf| Some(Sticker { picture: pictures::load_tiny(&path)?, path });
    paths(data).into_iter().filter_map(open).collect()
}

/// Guarda na coleção, com um nome que sai do conteúdo: o mesmo não entra duas vezes.
pub fn keep(data: &Path, content: &[u8], kind: &str) -> io::Result<PathBuf> {
    if content.len() as u64 > LARGEST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let folder = folder(data);
    fs::create_dir_all(&folder)?;
    let path = folder.join(format!("{NAME}{}.{kind}", &sha256(content)[..16]));
    if !path.exists() {
        fs::write(&path, content)?;
    }
    Ok(path)
}

/// O mesmo, de um arquivo que já existe.
pub fn keep_file(data: &Path, from: &Path) -> io::Result<PathBuf> {
    if fs::metadata(from)?.len() > LARGEST {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let kind = from.extension().map(|kind| kind.to_string_lossy().to_lowercase());
    keep(data, &fs::read(from)?, kind.as_deref().unwrap_or("png"))
}

/// Para levar a outro computador: os mais novos, até este total de bytes.
pub fn pack(data: &Path, most: usize) -> Vec<(String, Vec<u8>)> {
    let mut left = most;
    let mut all = Vec::new();
    for path in paths(data) {
        let Some(name) = path.file_name() else { continue };
        let Ok(content) = fs::read(&path) else { continue };
        let Some(rest) = left.checked_sub(content.len()) else { break };
        left = rest;
        all.push((name.to_string_lossy().into_owned(), content));
    }
    all
}

/// Os que vieram de outro computador. O nome sai de novo do conteúdo.
pub fn unpack(data: &Path, all: &[(String, Vec<u8>)]) {
    for (name, content) in all.iter().rev().filter(|(name, _)| is_sticker(name)) {
        let kind = name.rsplit_once('.').map_or("png", |(_, kind)| kind);
        let _ = keep(data, content, kind);
    }
}

/// O sticker pronto, com `side` pontos de lado.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn make(draft: &Draft, cut: Cut, look: Look, side: u32) -> RgbaImage {
    dressed(cut_out(draft, cut, side - 2 * edge_of(look, side)), look, side)
}

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn edge_of(look: Look, side: u32) -> u32 {
    if look.outline { (side as f32 * 0.03).round() as u32 } else { 0 }
}

/// O formato e o contorno.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn dressed(mut part: RgbaImage, look: Look, side: u32) -> RgbaImage {
    let edge = edge_of(look, side);
    let inner = side - 2 * edge;
    let half = inner as f32 / 2.0;
    let radius = match look.form {
        Form::Whole => 0.0,
        Form::Rounded => inner as f32 * 0.16,
        Form::Circle => half,
    };
    if radius > 0.0 {
        for (x, y, pixel) in part.enumerate_pixels_mut() {
            // Quanto o ponto passa do canto arredondado.
            let over = |at: u32| ((at as f32 + 0.5 - half).abs() - (half - radius)).max(0.0);
            let far = over(x).hypot(over(y)) - radius;
            let inside = (0.5 - far).clamp(0.0, 1.0);
            pixel.0[3] = (f32::from(pixel.0[3]) * inside) as u8;
        }
    }
    if edge == 0 {
        return part;
    }
    let mut whole = RgbaImage::new(side, side);
    image::imageops::overlay(&mut whole, &part, edge.into(), edge.into());
    outlined(&whole, edge)
}

/// Branco em volta de tudo o que não é transparente, com `edge` pontos.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn outlined(from: &RgbaImage, edge: u32) -> RgbaImage {
    let reach = edge as f32;
    let near: Vec<(i64, i64)> = (0..32)
        .flat_map(|turn| {
            let (sin, cos) = (turn as f32 / 32.0 * std::f32::consts::TAU).sin_cos();
            [1.0, 0.66, 0.33].map(|part| {
                ((cos * reach * part).round() as i64, (sin * reach * part).round() as i64)
            })
        })
        .collect();
    let (width, height) = from.dimensions();
    let alpha = |x: i64, y: i64| {
        let inside = (0..i64::from(width)).contains(&x) && (0..i64::from(height)).contains(&y);
        if !inside {
            return 0;
        }
        #[allow(clippy::cast_sign_loss)]
        let pixel = from.get_pixel(x as u32, y as u32);
        pixel.0[3]
    };
    RgbaImage::from_fn(width, height, |x, y| {
        let Rgba([r, g, b, a]) = *from.get_pixel(x, y);
        if a == 255 {
            return Rgba([r, g, b, 255]);
        }
        let (x, y) = (i64::from(x), i64::from(y));
        let around = near.iter().map(|(dx, dy)| alpha(x + dx, y + dy)).max().unwrap_or(0).max(a);
        // A imagem por cima do branco.
        let over = |part: u8| {
            let (part, a) = (u32::from(part), u32::from(a));
            u8::try_from((part * a + 255 * (255 - a)) / 255).unwrap_or(255)
        };
        Rgba([over(r), over(g), over(b), around])
    })
}

pub fn png(picture: &RgbaImage) -> Option<Vec<u8>> {
    let mut file = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new_with_quality(
        &mut file,
        image::codecs::png::CompressionType::Best,
        image::codecs::png::FilterType::Adaptive,
    );
    let (width, height) = picture.dimensions();
    encoder.write_image(picture, width, height, ExtendedColorType::Rgba8).ok()?;
    Some(file)
}

/// Uma imagem animada, com cada quadro recortado, em GIF. `None` se ela for parada, ou se nem pequena
/// couber.
pub fn make_moving(draft: &Draft, cut: Cut, look: Look) -> Option<Vec<u8>> {
    use image::codecs::gif::{GifEncoder, Repeat};
    /// Mais que isto, e o arquivo cresce sem que se note.
    const PACE: Duration = Duration::from_millis(40);
    const MOST_FRAMES: usize = 400;
    if cut_frames(draft, cut, 8).take(2).count() < 2 {
        return None;
    }
    [SIDE, 256, 200, 160].into_iter().find_map(|side| {
        let mut file = Vec::new();
        let mut gif = GifEncoder::new_with_speed(&mut file, 10);
        gif.set_repeat(Repeat::Infinite).ok()?;
        let inner = side - 2 * edge_of(look, side);
        let mut waiting: Option<(RgbaImage, Duration)> = None;
        let mut write = |(part, pace): (RgbaImage, Duration)| {
            let mut frame = dressed(part, look, side);
            // Um GIF não tem meio transparente.
            frame.pixels_mut().for_each(|it| it.0[3] = if it.0[3] > 127 { 255 } else { 0 });
            let pace = image::Delay::from_saturating_duration(pace);
            gif.encode_frame(image::Frame::from_parts(frame, 0, 0, pace)).ok()
        };
        for (part, pace) in cut_frames(draft, cut, inner).take(MOST_FRAMES) {
            match &mut waiting {
                // O quadro à vista dura mais, e este não entra.
                Some((_, lasts)) if *lasts < PACE => *lasts += pace,
                _ => {
                    if let Some(done) = waiting.replace((part, pace)) {
                        write(done)?;
                    }
                }
            }
        }
        write(waiting?)?;
        drop(gif);
        (file.len() as u64 <= LARGEST).then_some(file)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::portraits::{Shape, open};

    /// De um GIF, o sticker continua se mexendo, no formato escolhido, com o mesmo tempo no total.
    #[test]
    fn a_moving_picture_becomes_a_moving_sticker() {
        use image::codecs::gif::{GifEncoder, Repeat};
        let place = std::env::temp_dir().join(format!("turma-mexe-{}", std::process::id()));
        let _ = fs::remove_dir_all(&place);
        fs::create_dir_all(&place).unwrap();
        let from = place.join("gato.gif");
        let mut gif = GifEncoder::new(fs::File::create(&from).unwrap());
        gif.set_repeat(Repeat::Infinite).unwrap();
        for turn in 0..10_u32 {
            // Uma faixa que anda, em 20 ms cada quadro.
            let picture = RgbaImage::from_fn(200, 100, |x, _| {
                if x / 20 == turn { Rgba([240, 30, 30, 255]) } else { Rgba([20, 20, 200, 255]) }
            });
            let pace = image::Delay::from_saturating_duration(Duration::from_millis(20));
            gif.encode_frame(image::Frame::from_parts(picture, 0, 0, pace)).unwrap();
        }
        drop(gif);
        let draft = open(&from).unwrap();
        let solid = Cut { zoom: 200, ..Cut::new(Shape::Sticker) };
        let look = Look { form: Form::Circle, outline: false };
        let file = make_moving(&draft, solid, look).unwrap();
        let kept = keep(&place, &file, "gif").unwrap();
        let frames: Vec<_> = pictures::each_frame(&kept).collect();
        assert_eq!(frames.len(), 5, "dois quadros rápidos viram um");
        let all: Duration = frames.iter().map(|(_, pace)| *pace).sum();
        assert_eq!(all, Duration::from_millis(200));
        for (frame, _) in &frames {
            assert_eq!(frame.dimensions(), (SIDE, SIDE));
            assert_eq!((frame.get_pixel(1, 1).0[3], frame.get_pixel(160, 160).0[3]), (0, 255));
        }
        assert!(frames[1].0 != frames[2].0, "os quadros são diferentes");
        assert!(is_sticker(&kept.file_name().unwrap().to_string_lossy()));
        // Parada, ela segue o caminho de sempre.
        let still = place.join("parado.png");
        RgbaImage::new(50, 50).save(&still).unwrap();
        assert!(make_moving(&open(&still).unwrap(), solid, look).is_none());
        fs::remove_dir_all(place).unwrap();
    }

    #[test]
    fn a_sticker_is_cut_kept_once_and_carried() {
        let place = std::env::temp_dir().join(format!("turma-sticker-{}", std::process::id()));
        let _ = fs::remove_dir_all(&place);
        fs::create_dir_all(&place).unwrap();
        // Um quadrado vermelho sobre nada.
        let picture = RgbaImage::from_fn(400, 200, |x, y| {
            let inside = (100..300).contains(&x) && (50..150).contains(&y);
            if inside { Rgba([200, 20, 20, 255]) } else { Rgba([0, 0, 0, 0]) }
        });
        let from = place.join("gato.png");
        picture.save(&from).unwrap();
        let draft = open(&from).unwrap();
        let cut = Cut::new(Shape::Sticker).whole(draft.size);
        let plain = make(&draft, cut, Look::default(), 200);
        assert_eq!(plain.dimensions(), (200, 200));
        assert_eq!(plain.get_pixel(100, 100).0, [200, 20, 20, 255]);
        assert_eq!([plain.get_pixel(5, 5).0[3], plain.get_pixel(100, 20).0[3]], [0, 0]);
        let paper = make(&draft, cut, Look { outline: true, ..Look::default() }, 200);
        // Logo acima do vermelho há branco, e longe dele, nada.
        let top = (0..200).find(|y| paper.get_pixel(100, *y).0[3] > 200).unwrap();
        assert_eq!(paper.get_pixel(100, top + 1).0[..3], [255; 3]);
        assert!(top < (0..200).find(|y| plain.get_pixel(100, *y).0[3] > 200).unwrap());
        assert_eq!(paper.get_pixel(100, 3).0[3], 0);
        let solid = Cut { zoom: 200, ..Cut::new(Shape::Sticker) };
        let round = make(&draft, solid, Look { form: Form::Circle, outline: false }, 200);
        assert_eq!((round.get_pixel(1, 1).0[3], round.get_pixel(100, 100).0[3]), (0, 255));

        let file = png(&plain).unwrap();
        let kept = keep(&place, &file, "png").unwrap();
        assert_eq!(keep(&place, &file, "png").unwrap(), kept);
        assert!(is_sticker(&kept.file_name().unwrap().to_string_lossy()));
        assert!(!is_sticker("gato.png") && !is_sticker("sticker-1.exe"));
        assert_eq!(keep_file(&place, &kept).unwrap(), kept, "guardar de novo não dobra");
        assert_eq!(all(&place).len(), 1);
        assert!(keep(&place, &vec![0; 6_000_000], "png").is_err());

        let (bag, other) = (pack(&place, 1_000_000), place.join("outro"));
        unpack(&other, &bag);
        assert_eq!(all(&other).len(), 1);
        assert!(pack(&place, 10).is_empty());
        fs::remove_dir_all(place).unwrap();
    }
}
