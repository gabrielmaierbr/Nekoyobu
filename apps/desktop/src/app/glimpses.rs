//! A imagem parada de quem transmite, para quem ainda não entrou no canal de voz.
//!
//! Vai pelo servidor do grupo, que não a grava: a transmissão de verdade continua direta e fechada.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use image::codecs::jpeg::JpegEncoder;
use image::imageops::{self, FilterType};
use image::{DynamicImage, RgbaImage};
use nekoyobu_hub::{Ask, Glimpse, Phase};
use nekoyobu_network::PublicKey;
use nekoyobu_video::{Region, Source, SourceId, preview};

use super::{App, Stage};
use crate::pictures::open_small;

/// O maior tamanho dela.
const SIZE: (u32, u32) = (384, 216);
/// Uma do outro lado pode ser um pouco maior, em outra versão.
const LARGEST: u32 = 640;
/// Uma transmissão longa muda de assunto.
const EVERY: Duration = Duration::from_secs(10 * 60);
/// O que começou agora ainda pode estar abrindo. E o servidor recusa duas seguidas.
const FIRST: Duration = Duration::from_secs(4);
const AGAIN: Duration = Duration::from_secs(30);

/// O servidor e a pessoa.
type Place = (PublicKey, PublicKey);
type Looks = (SourceId, Option<Region>);

#[derive(Default)]
pub struct Glimpses {
    /// Com o que veio, para só abrir de novo quando mudar.
    shown: HashMap<Place, (Arc<[u8]>, Handle)>,
    /// O que mostrei por último, e quando mostrar outra.
    mine: Option<(Looks, Instant)>,
    taking: Option<Receiver<Option<String>>>,
    /// Nos testes, não há tela de verdade.
    #[cfg(test)]
    pub fake: Option<Vec<u8>>,
}

impl Glimpses {
    pub fn of(&self, server: PublicKey, who: PublicKey) -> Option<&Handle> {
        self.shown.get(&(server, who)).map(|(_, handle)| handle)
    }

    /// Em qualquer servidor.
    pub fn anywhere(&self, who: PublicKey) -> Option<&Handle> {
        self.shown.iter().find(|((_, key), _)| *key == who).map(|(_, (_, handle))| handle)
    }

    #[cfg(test)]
    pub fn put(&mut self, server: PublicKey, who: PublicKey, handle: Handle) {
        self.shown.insert((server, who), (Arc::default(), handle));
    }
}

/// Uma imagem pequena do que está sendo compartilhado agora, já escrita. Leva até alguns segundos.
fn take(source: &Source, region: Option<Region>) -> Option<String> {
    let part = region.unwrap_or(Region { x: 0.0, y: 0.0, width: 1.0, height: 1.0 });
    // Só um pedaço da tela: a imagem inteira precisa ser maior, para ele não ficar borrado.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let grown = |side: u32, part: f32| (side as f32 / part.clamp(0.2, 1.0)) as u32;
    let whole = preview(source, (grown(SIZE.0, part.width), grown(SIZE.1, part.height)))?;
    let whole = RgbaImage::from_raw(whole.size.0, whole.size.1, whole.pixels)?;
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
    let at = |part: f32, side: u32| (part.clamp(0.0, 1.0) * side as f32) as u32;
    let (width, height) = whole.dimensions();
    let size = (at(part.width, width).max(1), at(part.height, height).max(1));
    let cut = imageops::crop_imm(&whole, at(part.x, width), at(part.y, height), size.0, size.1);
    let cut = DynamicImage::ImageRgba8(cut.to_image());
    let cut = cut.resize(SIZE.0, SIZE.1, FilterType::Triangle).into_rgb8();
    // Com muito detalhe, menos qualidade em vez de nenhuma imagem.
    [72, 55, 35].into_iter().find_map(|quality| {
        let mut out = Cursor::new(Vec::new());
        JpegEncoder::new_with_quality(&mut out, quality).encode_image(&cut).ok()?;
        Glimpse::write(out.get_ref())
    })
}

impl App {
    pub(super) fn follow_glimpses(&mut self) {
        self.show_glimpses();
        self.send_glimpse();
    }

    /// Abre as que chegaram, uma por vez, e esquece as que acabaram.
    fn show_glimpses(&mut self) {
        let glimpses = &mut self.hubs.glimpses;
        let came = self.hubs.lives.iter().filter_map(|live| {
            let server = live.state.key?;
            Some((server, live.state.glimpses.as_ref()?))
        });
        let came: Vec<_> = came
            .flat_map(|(server, all)| all.iter().map(move |(who, it)| ((server, *who), &it.1)))
            .collect();
        glimpses.shown.retain(|place, _| came.iter().any(|(it, _)| it == place));
        let is_new = |place: &Place, data: &Arc<[u8]>| {
            glimpses.shown.get(place).is_none_or(|(known, _)| !Arc::ptr_eq(known, data))
        };
        let new = came.into_iter().find(|(place, data)| is_new(place, data));
        if let Some((place, data)) = new {
            // O que não abre fica vazio, e não é tentado de novo.
            let handle = open_small(data, LARGEST).map(|(handle, _)| handle);
            let handle = handle.unwrap_or_else(|| Handle::from_rgba(1, 1, vec![0; 4]));
            glimpses.shown.insert(place, (data.clone(), handle));
        }
    }

    fn send_glimpse(&mut self) {
        let place = self.voice_place().map(|(index, _)| index);
        let live = place.and_then(|index| self.hubs.lives.get(index));
        let live = live.filter(|it| it.state.phase == Phase::Open && it.state.glimpses.is_some());
        let sharing = match &self.stage {
            Stage::Call(call) => call.sharing(),
            _ => None,
        };
        let (Some(live), Some(sharing)) = (live, sharing) else {
            // O servidor esquece a dele sozinho.
            (self.hubs.glimpses.mine, self.hubs.glimpses.taking) = (None, None);
            return;
        };
        let glimpses = &mut self.hubs.glimpses;
        // A janela da rádio é escondida: a prévia sairia preta.
        let is_radio = self.station.as_ref().is_some_and(super::station::Station::is_shared);
        if !self.settings.video.glimpse || is_radio {
            if glimpses.mine.take().is_some() {
                live.ask(Ask::Glimpse(String::new()));
            }
            glimpses.taking = None;
            return;
        }
        let now = Instant::now();
        let choice = &sharing.choice;
        let looks = (choice.source.id, choice.region);
        let (known, due) = *glimpses.mine.get_or_insert((looks, now + FIRST));
        if known != looks {
            // Outra janela: a imagem da anterior não vale mais, e nem pode continuar à mostra.
            live.ask(Ask::Glimpse(String::new()));
            (glimpses.mine, glimpses.taking) = (Some((looks, now + FIRST)), None);
            return;
        }
        if let Some(taking) = &glimpses.taking {
            let Ok(picture) = taking.try_recv() else { return };
            glimpses.taking = None;
            let wait = if picture.is_some() { EVERY } else { AGAIN };
            glimpses.mine = Some((looks, now + wait));
            if let Some(picture) = picture {
                live.ask(Ask::Glimpse(picture));
            }
        } else if now >= due {
            let (sender, taking) = channel();
            let (source, region) = (choice.source.clone(), choice.region);
            #[cfg(test)]
            if let Some(fake) = &glimpses.fake {
                let _ = sender.send(Glimpse::write(fake));
                glimpses.taking = Some(taking);
                return;
            }
            std::thread::spawn(move || sender.send(take(&source, region)));
            glimpses.taking = Some(taking);
        }
    }
}
