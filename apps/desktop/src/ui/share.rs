//! Compartilhar tela: o que, com que som e em que qualidade.

use std::collections::BTreeSet;
use std::fmt;

use iced::widget::image::{self, Handle};
use iced::widget::{checkbox, column, container, grid, radio, responsive, row, stack, text};
use iced::{Center, ContentFit, Element, Fill, Size};
use nekoyobu_i18n::Texts;
use nekoyobu_storage::{Encoder, SharedSound, Video, VideoFormat};
use nekoyobu_video::{
    Device, Quality, Region, SYSTEM_PICKS, Source, SourceId, list, measure, preview,
};

use super::button::button;
use super::icons::{self, Icon};
use super::motion::enter;
use super::reach::toggle;
use super::theme::{self, Kind};
use super::widgets::{
    action, alert, caption, field, measured, quiet, scroll, select, shorten, slide, with_icon,
};
use super::{dialog, fonts, region};
use crate::app::Message;
use crate::sharing::{Choice, Sound};

/// Miniatura de janela, e de monitor, que também serve para marcar a região.
const WINDOW_PICTURE: (u32, u32) = (480, 270);
const MONITOR_PICTURE: (u32, u32) = (1280, 720);
/// O tamanho do quadro, com lugar na janela.
const LARGEST: iced::Size = iced::Size::new(1300.0, 780.0);
/// Com esta largura, as opções ficam ao lado.
const WIDE: f32 = 860.0;
const OPTIONS: f32 = 350.0;
const PADDING: f32 = 22.0;
/// Largura mínima para três cartões por linha.
const THREE: f32 = 600.0;
/// Letras do nome que cabem em um cartão.
const LONGEST_NAME: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kinds {
    Windows,
    Monitors,
    Region,
}

/// Que som vai junto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SoundChoice {
    Nothing,
    Window,
    Computer,
    Programs,
}

#[derive(Debug, Clone)]
pub struct Choosable {
    pub source: Source,
    pub picture: Option<Handle>,
}

/// O que a procura em segundo plano encontrou.
#[derive(Debug, Clone)]
pub struct Found {
    pub sources: Vec<Choosable>,
    /// Este sistema separa o som por programa.
    pub sound: bool,
    /// Programas cujo som pode ir junto, uma vez cada.
    pub programs: Vec<(u32, String)>,
    /// Quem mostra a lista de telas e janelas é o sistema.
    pub system_picks: bool,
}

#[derive(Debug, Clone)]
pub enum ShareMessage {
    Open,
    Close,
    Kinds(Kinds),
    Refresh,
    /// Pede ao sistema para a pessoa escolher.
    Choose,
    /// O sistema não ofereceu a escolha.
    Refused(String),
    Found(Found),
    Pick(SourceId),
    Region(Region),
    /// Marcar a região de novo.
    Reset,
    Sound(SoundChoice),
    Program(u32, bool),
    Height(u32),
    Rate(u32),
    Encoder(Encoder),
    Format(VideoFormat),
    Upload(u32),
    /// Em kbps.
    Bitrate(u32),
    Glimpse(bool),
    Start,
    Stop,
    ToggleSound,
    /// Compartilha esta janela já, sem passar pela escolha.
    Quick(Found, SourceId),
}

/// Lista o que dá para compartilhar, com miniaturas. Leva até alguns segundos.
pub fn find() -> Found {
    let picture = |source: &Source| {
        let limit = if matches!(source.id, SourceId::Monitor(_)) {
            MONITOR_PICTURE
        } else {
            WINDOW_PICTURE
        };
        let preview = preview(source, limit)?;
        Some(Handle::from_rgba(preview.size.0, preview.size.1, preview.pixels))
    };
    let sources = list().into_iter().map(|source| {
        let picture = picture(&source);
        // No Linux o tamanho de verdade só se sabe depois da primeira imagem.
        let size = measure(source.id).unwrap_or(source.size);
        Choosable { picture, source: Source { size, ..source } }
    });
    let sources: Vec<_> = sources.collect();
    let mut seen = BTreeSet::new();
    let windows =
        sources.iter().filter_map(|it| Some((it.source.process?, it.source.name.clone())));
    let sounding = nekoyobu_audio::playing().into_iter().map(|it| (it.process, it.name));
    let programs = windows.chain(sounding).filter(|(id, _)| seen.insert(*id)).collect();
    let sound = nekoyobu_audio::ScreenSound::is_supported();
    Found { sources, sound, programs, system_picks: SYSTEM_PICKS }
}

/// Quem codifica, como escolhido em Preferências.
pub fn device(video: &Video) -> Device {
    match &video.encoder {
        Encoder::Automatic => Device::Automatic,
        Encoder::Processor => Device::Processor,
        Encoder::Card(name) => Device::Card(name.clone()),
    }
}

/// Escolhas ainda não confirmadas.
#[derive(Debug, Clone)]
pub struct Page {
    kinds: Kinds,
    found: Option<Found>,
    window: Option<SourceId>,
    monitor: Option<SourceId>,
    region: Option<Region>,
    sound: SoundChoice,
    programs: BTreeSet<u32>,
    /// Por que o sistema não abriu a escolha.
    refused: Option<String>,
}

impl Page {
    /// `current` é o que já está sendo compartilhado.
    pub fn new(preferred: SharedSound, current: Option<&Choice>) -> Self {
        let sound = match preferred {
            SharedSound::Nothing => SoundChoice::Nothing,
            SharedSound::Window => SoundChoice::Window,
            SharedSound::Computer => SoundChoice::Computer,
        };
        let mut page = Self {
            kinds: Kinds::Windows,
            found: None,
            window: None,
            monitor: None,
            region: None,
            sound,
            programs: BTreeSet::new(),
            refused: None,
        };
        if let Some(choice) = current {
            page.region = choice.region;
            (page.kinds, page.window, page.monitor) = match (choice.source.id, choice.region) {
                (id @ SourceId::Window(_), _) => (Kinds::Windows, Some(id), None),
                (id, None) => (Kinds::Monitors, None, Some(id)),
                (id, Some(_)) => (Kinds::Region, None, Some(id)),
            };
            page.sound = match &choice.sound {
                Sound::Nothing => SoundChoice::Nothing,
                Sound::Computer => SoundChoice::Computer,
                Sound::Programs(ids)
                    if Some(ids.as_slice()) == choice.source.process.as_slice().into() =>
                {
                    SoundChoice::Window
                }
                Sound::Programs(ids) => {
                    page.programs.extend(ids);
                    SoundChoice::Programs
                }
            };
        }
        page
    }

    /// O que muda só nesta página. O resto é preferência gravada.
    pub fn update(&mut self, message: ShareMessage) {
        match message {
            ShareMessage::Kinds(kinds) => self.kinds = kinds,
            ShareMessage::Found(found) => {
                let is_there = |id: SourceId| found.sources.iter().any(|it| it.source.id == id);
                self.window = self.window.filter(|id| is_there(*id));
                let first = |windows| {
                    let mut all = found.sources.iter().map(|it| it.source.id);
                    all.find(|id| matches!(id, SourceId::Window(_)) == windows)
                };
                self.monitor = self.monitor.filter(|id| is_there(*id)).or(first(false));
                if found.system_picks {
                    // A mais nova vem primeiro: é a que a pessoa acabou de escolher.
                    let monitor = first(false);
                    if self.monitor != monitor {
                        self.region = None;
                    }
                    (self.window, self.monitor) = (first(true), monitor);
                }
                self.refused = None;
                self.found = Some(found);
            }
            ShareMessage::Refused(reason) => self.refused = Some(reason),
            ShareMessage::Pick(id @ SourceId::Window(_)) => self.window = Some(id),
            ShareMessage::Pick(id) => {
                if self.monitor != Some(id) {
                    self.region = None;
                }
                self.monitor = Some(id);
            }
            ShareMessage::Region(region) => self.region = Some(region),
            ShareMessage::Reset => self.region = None,
            ShareMessage::Sound(sound) => self.sound = sound,
            ShareMessage::Program(id, true) => {
                self.programs.insert(id);
            }
            ShareMessage::Program(id, false) => {
                self.programs.remove(&id);
            }
            _ => {}
        }
    }

    /// Escolhe esta janela, se a pessoa ainda não escolheu nenhuma.
    pub fn prefer(&mut self, id: SourceId) {
        let found = self.found.as_ref();
        if self.window.is_none()
            && found.is_some_and(|found| found.sources.iter().any(|it| it.source.id == id))
        {
            self.window = Some(id);
        }
    }

    #[cfg(test)]
    pub const fn found(&self) -> Option<&Found> {
        self.found.as_ref()
    }

    fn chosen(&self) -> Option<&Choosable> {
        let id = if self.kinds == Kinds::Windows { self.window } else { self.monitor }?;
        self.found.as_ref()?.sources.iter().find(|it| it.source.id == id)
    }

    /// O sistema diz de que programa é a janela escolhida?
    fn has_window_sound(&self) -> bool {
        self.kinds == Kinds::Windows && self.found.as_ref().is_none_or(|found| !found.system_picks)
    }

    /// O tipo que a pessoa está procurando.
    pub fn wants_window(&self) -> bool {
        self.kinds == Kinds::Windows
    }

    /// Só o que é possível aqui. Nunca troca por algo mais amplo do que a pessoa pediu.
    pub fn sound(&self) -> SoundChoice {
        let supported = self.found.as_ref().is_none_or(|found| found.sound);
        match self.sound {
            _ if !supported => SoundChoice::Nothing,
            SoundChoice::Window if !self.has_window_sound() => SoundChoice::Nothing,
            sound => sound,
        }
    }

    /// `None` enquanto falta escolher algo.
    pub fn choice(&self, video: &Video) -> Option<Choice> {
        let chosen = self.chosen()?;
        let region = match self.kinds {
            Kinds::Region => Some(self.region?),
            Kinds::Windows | Kinds::Monitors => None,
        };
        let sound = match self.sound() {
            SoundChoice::Nothing => Sound::Nothing,
            SoundChoice::Computer => Sound::Computer,
            SoundChoice::Window => Sound::Programs(vec![chosen.source.process?]),
            SoundChoice::Programs if self.programs.is_empty() => Sound::Nothing,
            SoundChoice::Programs => Sound::Programs(self.programs.iter().copied().collect()),
        };
        Some(Choice {
            source: chosen.source.clone(),
            region,
            quality: Quality {
                height: Some(video.height).filter(|height| *height > 0),
                fps: video.fps,
            },
            format: video.format,
            device: device(video),
            sound,
            upload: video.upload * 1_000_000,
            bitrate: video.bitrate * 1000,
            picture: chosen.picture.clone(),
            veil: chosen.picture.as_ref().and_then(crate::pictures::veiled),
        })
    }
}

/// Opção de lista com o nome já traduzido.
#[derive(Debug, Clone, PartialEq)]
struct Named<T>(T, String);

impl<T> fmt::Display for Named<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.1)
    }
}

fn named<'a, T: Clone + PartialEq + 'a>(
    label: &'a str,
    options: impl IntoIterator<Item = (T, String)>,
    selected: &T,
    on_select: impl Fn(T) -> ShareMessage + 'a,
) -> Element<'a, Message> {
    let options: Vec<_> = options.into_iter().map(|(value, name)| Named(value, name)).collect();
    let selected = options.iter().find(|option| option.0 == *selected).cloned();
    let list =
        select(options, selected, move |option: Named<T>| Message::Share(on_select(option.0)));
    field(label, list).width(Fill).into()
}

pub fn height_name(t: &Texts, height: u32) -> String {
    match height {
        0 => t.share.native.to_owned(),
        2160 => "4K (2160p)".to_owned(),
        height => format!("{height}p"),
    }
}

/// O que vale do que foi escolhido, em um monitor desta altura: a imagem nunca aumenta.
pub fn within(height: u32, most: Option<u32>) -> u32 {
    let fits = |it: &u32| most.is_none_or(|most| *it <= most);
    if height == 0 || fits(&height) {
        return height;
    }
    Video::HEIGHTS.into_iter().filter(|it| *it > 0 && fits(it)).max().unwrap_or(0)
}

/// Resolução e taxa de quadros, iguais aqui e em Preferências. `most`: a altura do monitor. Um tamanho
/// maior que ele não se oferece.
pub fn quality<'a>(t: &'a Texts, video: &Video, most: Option<u32>) -> Element<'a, Message> {
    let heights = Video::HEIGHTS.into_iter().filter(|it| within(*it, most) == *it);
    let heights = heights.map(|height| (height, height_name(t, height)));
    let height = within(video.height, most);
    let rates = Video::RATES.map(|rate| (rate, format!("{rate} FPS")));
    row![
        named(t.share.resolution, heights, &height, ShareMessage::Height),
        named(t.share.rate, rates, &video.fps, ShareMessage::Rate),
    ]
    .spacing(12)
    .into()
}

/// Quem transmite escolhe a taxa. Não há automática.
pub fn bitrate<'a>(t: &'a Texts, video: &Video) -> Element<'a, Message> {
    let t = &t.share;
    let send = |rate| Message::Share(ShareMessage::Bitrate(rate));
    let bar = slide(Video::BITRATE, video.bitrate, 250, send);
    let usual = send(Video::default().bitrate);
    measured(t.bitrate, format!("{} kbps", video.bitrate), 98.0, usual, bar)
}

pub fn encoder<'a>(t: &'a Texts, video: &Video, cards: &[String]) -> Element<'a, Message> {
    let mut options = vec![(Encoder::Automatic, t.share.encoder_auto.to_owned())];
    options.extend(cards.iter().map(|card| (Encoder::Card(card.clone()), card.clone())));
    options.push((Encoder::Processor, t.share.encoder_cpu.to_owned()));
    // Uma placa que saiu do computador volta ao automático.
    let known = options.iter().any(|(value, _)| *value == video.encoder);
    let selected = if known { video.encoder.clone() } else { Encoder::Automatic };
    named(t.share.encoder, options, &selected, ShareMessage::Encoder)
}

pub fn format<'a>(t: &'a Texts, video: &Video) -> Element<'a, Message> {
    let options = [
        (VideoFormat::Automatic, t.share.automatic.to_owned()),
        (VideoFormat::Av1, "AV1".to_owned()),
        (VideoFormat::H264, "H.264".to_owned()),
    ];
    named(t.share.format, options, &video.format, ShareMessage::Format)
}

#[derive(Clone, Copy)]
pub struct Share<'a> {
    pub t: &'a Texts,
    pub page: &'a Page,
    pub video: &'a Video,
    pub cards: &'a [String],
    /// A altura do maior monitor.
    pub tallest: Option<u32>,
    /// Já está compartilhando.
    pub live: bool,
    /// Outras pessoas na sala.
    pub others: usize,
    /// A imagem parada vai ao servidor. `None` fora de um canal de voz.
    pub glimpse: Option<bool>,
    /// A tela de trás, desfocada.
    pub frost: Option<&'a Handle>,
}

impl<'a> Share<'a> {
    /// Por cima da chamada, que continua atrás.
    pub fn view(self) -> Element<'a, Message> {
        let close = Message::Share(ShareMessage::Close);
        let body = responsive(move |size| {
            let is_wide = size.width >= WIDE;
            let beside = if is_wide { OPTIONS } else { 0.0 };
            let room = Size::new(size.width - beside - 2.0 * PADDING - 4.0, size.height);
            let left = enter(3 + self.page.kinds as u64, self.left(room));
            let left = container(left).padding(PADDING).width(Fill);
            let right = container(self.right()).padding(PADDING);
            if is_wide {
                let edge = container(iced::widget::space()).width(1).height(Fill);
                let edge = edge.style(theme::plain(|c| c.edge));
                let right = container(scroll(right.width(Fill))).width(OPTIONS);
                row![container(scroll(left)).width(Fill), edge, right].into()
            } else {
                scroll(column![left, super::shell::line(), right.width(Fill)])
            }
        });
        let card = dialog::framed(
            (Icon::Screen, self.t.share.title),
            close.clone(),
            container(body).height(Fill),
            self.foot(),
        );
        let card = card.max_width(LARGEST.width).max_height(LARGEST.height);
        dialog::over(self.frost, card, Some(close))
    }

    fn left(self, room: Size) -> Element<'a, Message> {
        let t = &self.t.share;
        let send = |message| Message::Share(message);
        let is_free = self.page.found.as_ref().is_some_and(|found| !found.system_picks);
        let tool = |icon, label| {
            with_icon(icon, label, (12.0, 8.0), Kind::Secondary, (150.0, theme::CONTROL_SMALL))
        };
        let tool = match self.page.kinds {
            Kinds::Windows if is_free => {
                Some(tool(Icon::Refresh, t.refresh).on_press(send(ShareMessage::Refresh)))
            }
            Kinds::Region => {
                let reset = self.page.region.map(|_| send(ShareMessage::Reset));
                Some(tool(Icon::Refresh, t.reset).on_press_maybe(reset))
            }
            _ => None,
        };
        let tabs = container(self.tabs()).width(Fill).max_width(460);
        let top = row![container(tabs).width(Fill)].push(tool).spacing(12).align_y(Center);
        column![top, self.sources(room)].spacing(18).into()
    }

    fn tabs(self) -> Element<'a, Message> {
        let t = &self.t.share;
        let tabs = [
            (Kinds::Windows, Icon::Window, t.window),
            (Kinds::Monitors, Icon::Screen, t.monitor),
            (Kinds::Region, Icon::Crop, t.region),
        ];
        let tabs = tabs.map(|(kinds, icon, label)| {
            let kind = if kinds == self.page.kinds { Kind::Selected } else { Kind::Quiet };
            with_icon(icon, label, (13.0, 8.0), kind, (0.0, 34.0))
                .padding(0)
                .width(Fill)
                .on_press(Message::Share(ShareMessage::Kinds(kinds)))
                .into()
        });
        container(row(tabs).spacing(4)).padding(4).style(theme::inset).into()
    }

    /// O nome de um grupo ou de um monitor, e algo à direita.
    fn caption(
        words: impl text::IntoFragment<'a>,
        beside: impl Into<Element<'a, Message>>,
    ) -> iced::widget::Row<'a, Message> {
        row![text(words).size(15).font(fonts::BOLD), beside.into()].spacing(8).align_y(Center)
    }

    fn sources(self, room: Size) -> Element<'a, Message> {
        let t = &self.t.share;
        let Some(found) = &self.page.found else {
            return container(quiet(t.loading)).center_x(Fill).center_y(132).into();
        };
        if found.system_picks {
            return self.system_pick(room);
        }
        let wants_windows = self.page.kinds == Kinds::Windows;
        let sources: Vec<_> = found
            .sources
            .iter()
            .filter(|it| matches!(it.source.id, SourceId::Window(_)) == wants_windows)
            .collect();
        if !wants_windows && let [only] = sources[..] {
            return self.monitor(only, room);
        }
        if sources.is_empty() {
            return quiet(t.no_windows).into();
        }
        let count = text(sources.len().to_string()).size(12).font(fonts::SEMIBOLD);
        let count = container(count).padding([1, 7]).style(theme::note);
        let head = wants_windows.then(|| Self::caption(t.windows, count));
        let columns = if wants_windows && room.width >= THREE { 3 } else { 2 };
        #[allow(clippy::cast_precision_loss)]
        let width = (room.width - 14.0 * (columns - 1) as f32) / columns as f32;
        let cards = sources.into_iter().map(|it| self.source(it, width));
        let grid = grid(cards)
            .columns(columns)
            .spacing(14)
            .height(iced::widget::grid::Sizing::EvenlyDistribute(iced::Shrink));
        let is_region = self.page.kinds == Kinds::Region;
        let chosen = self.page.chosen().filter(|_| is_region);
        column![]
            .push(head)
            .push(grid)
            .push(chosen.map(|it| self.area(it, room)))
            .push((self.page.kinds == Kinds::Monitors).then(|| Self::hint(t.whole)))
            .spacing(12)
            .into()
    }

    fn hint(words: &'a str) -> Element<'a, Message> {
        let icon = icons::icon(Icon::Info, 15.0, |c| c.accent);
        row![icon, caption(words)].spacing(9).align_y(Center).into()
    }

    /// O nome dele na lista.
    fn name(self, it: &Source) -> String {
        let t = &self.t.share;
        let is_monitor = matches!(it.id, SourceId::Monitor(_));
        let found = self.page.found.as_ref();
        if found.is_some_and(|found| found.system_picks) {
            return if is_monitor { t.monitor } else { t.window }.to_owned();
        }
        if !is_monitor {
            return shorten(&it.name, LONGEST_NAME);
        }
        let monitors = found.into_iter().flat_map(|found| &found.sources);
        let mut monitors = monitors.filter(|it| matches!(it.source.id, SourceId::Monitor(_)));
        let number = monitors.position(|other| other.source.id == it.id).unwrap_or(0) + 1;
        let name = if it.is_primary { t.main_monitor } else { t.monitor_name };
        name(&number.to_string())
    }

    fn measures(it: &Source) -> String {
        let (width, height) = it.size;
        if matches!(it.id, SourceId::Monitor(_)) && it.hertz > 0 {
            let hertz = it.hertz.next_multiple_of(5).min(it.hertz + 1);
            return format!("{width} × {height} · {hertz} Hz");
        }
        format!("{width} × {height}")
    }

    /// Um monitor só: a imagem dele ocupa o lugar da lista.
    fn monitor(self, it: &'a Choosable, room: Size) -> Element<'a, Message> {
        let t = &self.t.share;
        let measures = container(caption(Self::measures(&it.source))).align_right(Fill);
        let head = Self::caption(self.name(&it.source), measures);
        let (shown, hint) = if self.page.kinds == Kinds::Region {
            (self.area(it, room), t.draw)
        } else {
            let size = Self::fitting(&it.source, room);
            let picture = Self::picture(it, size.width, size.height);
            let chosen = container(picture).padding(2).style(theme::elected);
            (iced::widget::stack![chosen, Self::tick()].into(), t.whole)
        };
        let shown = container(shown).center_x(Fill);
        column![head, shown, Self::hint(hint)].spacing(12).into()
    }

    /// O maior tamanho na forma deste monitor, sem precisar rolar.
    fn fitting(it: &Source, room: Size) -> Size {
        #[allow(clippy::cast_precision_loss)]
        let shape = it.size.1.max(1) as f32 / it.size.0.max(1) as f32;
        let height = (room.height - 2.0 * PADDING - 124.0).max(120.0);
        let width = (room.width - 4.0).min(height / shape);
        Size::new(width.floor(), (width * shape).floor())
    }

    fn picture(it: &'a Choosable, width: f32, height: f32) -> Element<'a, Message> {
        let picture: Element<'_, Message> = match &it.picture {
            Some(handle) => image::Image::new(handle.clone())
                .width(Fill)
                .height(Fill)
                .content_fit(ContentFit::Contain)
                .border_radius(theme::SMALL_RADIUS)
                .into(),
            None => icons::icon(Icon::Screen, 30.0, |c| c.muted).into(),
        };
        container(picture).center_x(width).center_y(height).style(theme::note).into()
    }

    /// No canto de cima do que está escolhido.
    fn tick() -> Element<'a, Message> {
        let tick = icons::icon(Icon::Check, 14.0, |c| c.on_accent);
        let tick = container(tick).center(24).style(theme::chosen);
        container(tick).align_right(Fill).padding(10).into()
    }

    /// No Linux só o sistema conhece as telas e janelas, e é ele que pergunta.
    fn system_pick(self, room: Size) -> Element<'a, Message> {
        let t = &self.t.share;
        let chosen = self.page.chosen();
        let label = if chosen.is_some() { t.pick_again } else { t.pick };
        let kind = if chosen.is_some() { Kind::Secondary } else { Kind::Primary };
        let pick = action(label, kind, theme::LARGE).on_press(Message::Share(ShareMessage::Choose));
        let refused = self.page.refused.as_deref();
        let refused = refused.map(|reason| alert(|c| c.warning, "", (t.pick_failed)(reason), None));
        let is_region = self.page.kinds == Kinds::Region;
        let card =
            chosen.filter(|_| !is_region).map(|it| container(self.source(it, 300.0)).width(300));
        column![row![pick, quiet(t.pick_hint)].spacing(12).align_y(Center)]
            .push(refused)
            .push(card)
            .push(chosen.filter(|_| is_region).map(|it| self.area(it, room)))
            .spacing(12)
            .into()
    }

    fn source(self, it: &'a Choosable, width: f32) -> Element<'a, Message> {
        let id = it.source.id;
        let name = text(self.name(&it.source)).size(14).font(fonts::BOLD);
        let is_chosen = self.page.chosen().is_some_and(|chosen| chosen.source.id == id);
        let picture = Self::picture(it, width - 10.0, ((width - 10.0) * 9.0 / 16.0).floor());
        let picture = iced::widget::stack![picture].push(is_chosen.then(Self::tick));
        let nothing = it.picture.is_none().then(|| {
            let words = caption(self.t.share.no_preview);
            container(words).center_x(Fill).align_bottom(Fill).padding(14)
        });
        let words =
            column![name.wrapping(text::Wrapping::None), caption(Self::measures(&it.source))];
        let words = container(words.spacing(2)).padding([8, 10]).width(Fill).clip(true);
        button(column![picture.push(nothing), words])
            .padding(5)
            .width(Fill)
            .kind(if is_chosen { Kind::Selected } else { Kind::Secondary })
            .on_press(Message::Share(ShareMessage::Pick(id)))
            .into()
    }

    /// A imagem do monitor escolhido, para arrastar em cima.
    fn area(self, it: &'a Choosable, room: Size) -> Element<'a, Message> {
        let size = Self::fitting(&it.source, room);
        let picture = it.picture.clone().map(|handle| {
            image::Image::new(handle).width(Fill).height(Fill).content_fit(ContentFit::Fill)
        });
        let picker =
            region::picker(self.page.region, |region| Message::Share(ShareMessage::Region(region)));
        let area = stack![].push(picture).push(picker).width(size.width).height(size.height);
        container(area).style(theme::inset).padding(2).into()
    }

    fn sound(self) -> Element<'a, Message> {
        let t = &self.t.share;
        let supported = self.page.found.as_ref().is_none_or(|found| found.sound);
        let selected = self.page.sound();
        let choice = |value: SoundChoice, label: &'a str| -> Element<'a, Message> {
            let possible = match value {
                SoundChoice::Nothing => true,
                SoundChoice::Window => supported && self.page.has_window_sound(),
                SoundChoice::Computer | SoundChoice::Programs => supported,
            };
            if possible {
                let on_pick = |value| Message::Share(ShareMessage::Sound(value));
                let choice = radio(label, value, Some(selected), on_pick)
                    .size(18)
                    .text_size(14)
                    .style(theme::choice);
                toggle(choice, on_pick(value))
            } else {
                // Impossível aqui: aparece apagado, no mesmo lugar.
                row![
                    icons::icon(Icon::Forbidden, 18.0, |c| c.muted),
                    text(label).size(14).style(theme::tinted(|c| c.muted))
                ]
                .spacing(8)
                .align_y(Center)
                .into()
            }
        };
        let content = column![
            Self::heading(Icon::Sound, t.sound),
            choice(SoundChoice::Nothing, t.sound_none),
            choice(SoundChoice::Window, t.sound_window),
            choice(SoundChoice::Computer, t.sound_all),
            choice(SoundChoice::Programs, t.sound_pick),
        ]
        .push((selected == SoundChoice::Programs).then(|| self.programs()))
        .push((!supported).then(|| caption(t.sound_unsupported)))
        .spacing(12);
        content.into()
    }

    /// Programas com janela aberta, ou tocando algo.
    fn programs(self) -> Element<'a, Message> {
        let programs = self.page.found.iter().flat_map(|found| &found.programs);
        let boxes = programs.map(|(id, name)| {
            let id = *id;
            let on = self.page.programs.contains(&id);
            let message = move |on| Message::Share(ShareMessage::Program(id, on));
            let check = checkbox(on)
                .label(shorten(name, 48))
                .on_toggle(message)
                .size(18)
                .text_size(13)
                .text_wrapping(text::Wrapping::None)
                .style(theme::check);
            toggle(container(check).width(Fill).clip(true), message(!on))
        });
        let mut boxes: Vec<Element<'_, Message>> = boxes.collect();
        if boxes.is_empty() {
            boxes.push(quiet(self.t.share.no_programs).into());
        }
        container(column(boxes).spacing(8)).padding(12).width(Fill).style(theme::inset).into()
    }

    fn heading(icon: Icon, words: &'a str) -> Element<'a, Message> {
        let icon = icons::icon(icon, 18.0, |c| c.accent);
        let words = text(words).size(15).font(fonts::BOLD);
        row![icon, super::widgets::level(words)].spacing(10).align_y(Center).into()
    }

    /// A altura do monitor escolhido. De uma janela, a do maior: ela pode ir para ele.
    fn most(self) -> Option<u32> {
        let chosen = self.page.chosen().map(|it| &it.source);
        let monitor = chosen.filter(|it| matches!(it.id, SourceId::Monitor(_)));
        monitor.map(|it| it.size.1).filter(|it| *it > 0).or(self.tallest)
    }

    /// O som, a qualidade e o que o servidor mostra.
    fn right(self) -> Element<'a, Message> {
        let quality = column![
            Self::heading(Icon::Sliders, self.t.share.quality),
            quality(self.t, self.video, self.most()),
            bitrate(self.t, self.video),
            encoder(self.t, self.video, self.cards),
        ];
        let glimpse = self.glimpse.map(|on| {
            let t = &self.t.share;
            let send = |on| Message::Share(ShareMessage::Glimpse(on));
            let option = super::widgets::option(t.glimpse, t.glimpse_hint, on, send);
            column![super::shell::line(), option].spacing(18)
        });
        column![self.sound(), super::shell::line(), quality.spacing(12)]
            .push(glimpse)
            .spacing(18)
            .into()
    }

    /// Cabe na conexão? Mostrar antes, e não depois de travar.
    /// Só quando a internet não dá para todos. Se dá, não há o que avisar.
    fn capacity(self) -> Option<Element<'a, Message>> {
        let t = &self.t.share;
        // Sem nada escolhido, conta com a resolução pedida.
        let fits = self.page.choice(self.video).map(|choice| choice.capacity())?;
        if usize::try_from(fits).unwrap_or(0) >= self.others.max(1) {
            return None;
        }
        let limit = self.video.upload.to_string();
        let words = match fits {
            0 => (t.fits_none)(&limit),
            1 => (t.fits_one)(&limit),
            fits => (t.fits)(&limit, &fits.min(99).to_string()),
        };
        Some(alert(|c| c.warning, "", format!("{words} {}", t.too_many), None))
    }

    /// O que vai ser mostrado, com que som e em que qualidade.
    fn summary(self) -> Element<'a, Message> {
        let t = &self.t.share;
        let video = self.video;
        let chosen = self.page.choice(video);
        let (icon, missing) = match self.page.kinds {
            Kinds::Windows => (Icon::Window, t.needs_window),
            Kinds::Monitors => (Icon::Screen, t.needs_monitor),
            Kinds::Region => (Icon::Crop, t.needs_region),
        };
        let name = chosen.as_ref().map_or_else(|| missing.to_owned(), |it| self.name(&it.source));
        let is_silent = chosen.is_some_and(|it| it.sound == Sound::Nothing);
        let sound = match self.page.sound() {
            _ if is_silent => t.sound_none,
            SoundChoice::Nothing => t.sound_none,
            SoundChoice::Window => t.sound_window,
            SoundChoice::Computer => t.sound_all,
            SoundChoice::Programs => t.sound_pick,
        };
        let shown = within(video.height, self.most());
        let height = height_name(self.t, shown);
        let height = if shown == 0 { height } else { (t.up_to)(&height) };
        let detail = format!("{sound} · {height} · {} FPS", video.fps);
        let one = |words: text::Text<'a, iced::Theme>| words.wrapping(text::Wrapping::None);
        let words = column![one(text(name).size(14).font(fonts::BOLD)), one(caption(detail))];
        let words = container(words.spacing(1)).width(Fill).clip(true);
        row![dialog::badge(icon, 36.0), words].spacing(12).align_y(Center).width(Fill).into()
    }

    fn foot(self) -> Element<'a, Message> {
        let t = &self.t.share;
        let send = Message::Share;
        let cancel = action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM)
            .on_press(send(ShareMessage::Close));
        let label = if self.live { t.update } else { t.start };
        let ready = self.page.choice(self.video).is_some();
        let size = (theme::LARGE, theme::CONTROL);
        let main = with_icon(Icon::Screen, label, (14.0, 9.0), Kind::Primary, size)
            .on_press_maybe(ready.then_some(send(ShareMessage::Start)));
        let last = row![self.summary(), cancel, main].spacing(12).align_y(Center);
        column![].push(self.capacity()).push(last).spacing(10).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(id: SourceId, process: Option<u32>) -> Choosable {
        let source = Source {
            id,
            name: "Jogo".into(),
            size: (1920, 1080),
            hertz: 60,
            process,
            is_primary: false,
        };
        Choosable { source, picture: None }
    }

    fn page(sound: SharedSound, supported: bool) -> Page {
        let mut page = Page::new(sound, None);
        page.update(ShareMessage::Found(Found {
            sources: vec![
                source(SourceId::Monitor(1), None),
                source(SourceId::Window(2), Some(20)),
                source(SourceId::Window(3), Some(30)),
            ],
            sound: supported,
            programs: vec![(20, "Jogo".into()), (30, "Jogo".into())],
            system_picks: false,
        }));
        page
    }

    #[test]
    fn sound_is_never_wider_than_asked() {
        let video = Video::default();
        let mut page = page(SharedSound::Window, true);
        assert!(page.choice(&video).is_none(), "nenhuma janela escolhida ainda");
        page.update(ShareMessage::Pick(SourceId::Window(3)));
        assert_eq!(page.choice(&video).unwrap().sound, Sound::Programs(vec![30]));
        // Sair da janela para o monitor não passa a mandar o som do computador.
        page.update(ShareMessage::Kinds(Kinds::Monitors));
        assert_eq!(page.choice(&video).unwrap().sound, Sound::Nothing);
        page.update(ShareMessage::Sound(SoundChoice::Programs));
        assert_eq!(page.choice(&video).unwrap().sound, Sound::Nothing);
        page.update(ShareMessage::Program(20, true));
        assert_eq!(page.choice(&video).unwrap().sound, Sound::Programs(vec![20]));
        let old = self::page(SharedSound::Computer, false);
        assert_eq!(old.sound(), SoundChoice::Nothing);
    }

    #[test]
    fn newest_system_pick_is_used_and_never_takes_sound_by_itself() {
        let video = Video::default();
        let mut page = Page::new(SharedSound::Window, None);
        let found = |sources: Vec<Choosable>| {
            let (sound, programs, system_picks) = (true, vec![(7, "Música".into())], true);
            ShareMessage::Found(Found { sources, sound, programs, system_picks })
        };
        page.update(found(Vec::new()));
        assert!(page.choice(&video).is_none());
        page.update(ShareMessage::Refused("sem portal".into()));
        page.update(found(vec![source(SourceId::Window(1), None)]));
        assert!(page.refused.is_none());
        page.update(found(vec![
            source(SourceId::Monitor(3), None),
            source(SourceId::Window(2), None),
            source(SourceId::Window(1), None),
        ]));
        let choice = page.choice(&video).unwrap();
        // O sistema não diz de quem é a janela: nada de som, em vez de som de mais.
        assert_eq!((choice.source.id, choice.sound), (SourceId::Window(2), Sound::Nothing));
        page.update(ShareMessage::Sound(SoundChoice::Programs));
        page.update(ShareMessage::Program(7, true));
        page.update(ShareMessage::Kinds(Kinds::Monitors));
        let choice = page.choice(&video).unwrap();
        assert_eq!(
            (choice.source.id, choice.sound),
            (SourceId::Monitor(3), Sound::Programs(vec![7]))
        );
    }

    #[test]
    fn region_needs_drawing_and_reopening_keeps_the_choice() {
        let video = Video { height: 0, ..Video::default() };
        let mut page = page(SharedSound::Computer, true);
        page.update(ShareMessage::Kinds(Kinds::Region));
        assert!(page.choice(&video).is_none());
        let region = Region { x: 0.0, y: 0.0, width: 0.5, height: 0.5 };
        page.update(ShareMessage::Region(region));
        let choice = page.choice(&video).unwrap();
        assert_eq!((choice.region, choice.quality.height), (Some(region), None));
        let again = Page::new(SharedSound::Nothing, Some(&choice));
        assert_eq!((again.kinds, again.sound), (Kinds::Region, SoundChoice::Computer));
        assert_eq!((again.region, again.monitor), (Some(region), Some(SourceId::Monitor(1))));
        page.update(ShareMessage::Kinds(Kinds::Windows));
        page.update(ShareMessage::Pick(SourceId::Window(2)));
        page.update(ShareMessage::Sound(SoundChoice::Window));
        let again = Page::new(SharedSound::Nothing, page.choice(&video).as_ref());
        assert_eq!((again.kinds, again.sound), (Kinds::Windows, SoundChoice::Window));
    }
}
