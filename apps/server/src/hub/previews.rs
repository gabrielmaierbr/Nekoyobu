//! A prévia de um link, feita pelo servidor. Feita por quem manda, um programa alterado daria a ela o título que
//! quisesse. Só em uma máquina na internet: na casa de alguém, o link de um membro abriria páginas pela rede dessa casa.

use std::io::Cursor;
use std::sync::atomic::Ordering;
use std::time::Duration;

use image::{ImageReader, Limits};
use nekoyobu_hub::{LinkPreview, Tell, sha256};
use nekoyobu_links::{Reader, find};
use nekoyobu_protocol::PublicKey;

use super::{Hub, lock, now};

/// Lado maior da imagem, e quantos links esperam a vez. Cheio, o novo fica sem prévia.
const SIDE: u32 = 520;
const MOST_WAITING: usize = 100;
/// De uma mesma pessoa, na fila.
const MOST_EACH: usize = 3;
const TURN: Duration = Duration::from_millis(200);
const PREVIEWS: &str = "previas";

/// Uma página a abrir.
#[derive(Debug)]
pub(super) struct Waiting {
    id: i64,
    author: PublicKey,
    /// A assinatura da mensagem.
    of: String,
    link: String,
}

/// Uma imagem de fora, pequena e refeita aqui: nada do arquivo original passa adiante.
fn reduce(data: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(data)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(8000), Some(8000));
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture = if picture.width().max(picture.height()) > SIDE {
        picture.thumbnail(SIDE, SIDE)
    } else {
        picture
    };
    let picture = picture.into_rgb8();
    let most = usize::try_from(LinkPreview::MOST_PICTURE).ok()?;
    [82, 65, 45].into_iter().find_map(|quality| {
        let mut out = Vec::new();
        let encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality);
        picture.write_with_encoder(encoder).ok()?;
        (out.len() <= most).then_some(out)
    })
}

impl Hub {
    /// Se é o servidor que as faz. `None` onde não pode ser.
    pub(super) fn makes_previews(&self) -> Option<bool> {
        let can = self.switch.is_some() && !self.is_home;
        let chosen = || lock(&self.store).fact(PREVIEWS).ok().flatten();
        can.then(|| chosen().as_deref() != Some("0"))
    }

    pub(super) fn set_previews(&self, on: bool) -> super::Answer {
        let words = if on { "1" } else { "0" };
        lock(&self.store).set_fact(PREVIEWS, words).map_err(super::broken)
    }

    /// Alguém escreveu, ou mudou, esta mensagem.
    pub(super) fn want_preview(&self, id: i64, author: PublicKey, of: &str, text: &str) {
        let Some(range) = find(text).into_iter().next() else { return };
        if self.makes_previews() != Some(true) {
            return;
        }
        let mut waiting = lock(&self.links);
        let is_his = waiting.iter().filter(|it| it.author == author).count();
        if waiting.len() < MOST_WAITING && is_his < MOST_EACH {
            let (of, link) = (of.to_owned(), text[range].to_owned());
            waiting.push_back(Waiting { id, author, of, link });
        }
    }

    /// Abre as páginas, uma por vez, até o servidor fechar.
    pub fn read_links(&self) {
        let reader = Reader::alone(self.setup.reads_home);
        while !self.is_closed.load(Ordering::Relaxed) {
            let next = lock(&self.links).pop_front();
            match next {
                Some(next) => _ = self.make_preview(&reader, &next),
                None => std::thread::park_timeout(TURN),
            }
        }
    }

    fn make_preview(&self, reader: &Reader, it: &Waiting) -> Option<()> {
        let page = reader.look(&it.link)?;
        let title: String = page.title.chars().take(LinkPreview::MOST_TITLE).collect();
        let picture = page.picture.and_then(|data| reduce(&data));
        let picture = picture.and_then(|data| {
            let name = sha256(&data);
            self.files.put(&name, &data).ok()?;
            lock(&self.store).add_file(&name, data.len() as u64, now()).ok()?;
            Some(name)
        });
        let key = self.setup.key()?;
        let preview = LinkPreview::write(&key, (self.key, &it.of), it.link.clone(), title, picture);
        let store = lock(&self.store);
        // Apagada, ou mudada, enquanto a página abria.
        let said = store.said(it.id).ok()??;
        if !said.text().contains(&it.link) || !store.set_preview(it.id, &preview).ok()? {
            return None;
        }
        drop(store);
        let (id, channel) = (it.id, said.post.channel);
        self.tell_channel(&Tell::Previewed { id, channel, preview }, channel, said.whose);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_from_outside_is_made_again_and_small() {
        let big = image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([x as u8, y as u8, 90]));
        let mut png = Vec::new();
        big.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let small = reduce(&png).unwrap();
        assert!(
            small.starts_with(&[0xFF, 0xD8]) && small.len() as u64 <= LinkPreview::MOST_PICTURE
        );
        let seen = image::load_from_memory(&small).unwrap();
        assert!(seen.width() == SIDE && seen.height() < SIDE);
        assert!(reduce(b"<html>").is_none());
    }
}
