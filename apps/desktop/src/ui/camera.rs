//! Ligar a câmera: escolher, conferir a prévia e só então mostrar aos outros.

use std::fmt;
use std::sync::Arc;

use iced::widget::image::Handle;
use iced::widget::{center, column, container, row, stack, text};
use iced::{Center, Color, Element, Fill};
use nekoyobu_i18n::Texts;
use nekoyobu_storage::Video;
use nekoyobu_video::{CameraInfo, CameraTrouble, Quality, Screen};

use super::button::button;
use super::icons::{self, Icon};
use super::theme::{self, Kind};
use super::widgets::{action, caption, field, select, small, with_icon};
use super::{dialog, fonts, screen};
use crate::app::Message;

const PREVIEW: f32 = 256.0;
/// O título, os botões e as linhas do quadro.
const AROUND: f32 = 124.0;
/// A imagem em 16 por 9, e as opções ao lado.
const WIDTH: f32 = 816.0;
const OPTIONS: f32 = 285.0;

/// Câmera no seletor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice(pub CameraInfo);

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.name)
    }
}

#[derive(Debug, Clone)]
pub enum CameraMessage {
    /// Desliga, ou abre a escolha.
    Toggle,
    Search,
    Found(Vec<CameraInfo>),
    Pick(Choice),
    Height(u32),
    Rate(u32),
    Start,
    Cancel,
}

/// Escolha em andamento. `None` enquanto procura.
#[derive(Debug, Clone, Default)]
pub struct CameraPage {
    pub cameras: Option<Vec<CameraInfo>>,
}

impl CameraPage {
    /// A última usada, se ainda estiver ligada ao computador, ou a primeira.
    pub fn chosen<'a>(&'a self, video: &Video) -> Option<&'a CameraInfo> {
        let all = self.cameras.as_ref()?;
        all.iter().find(|camera| Some(&camera.id) == video.camera.as_ref()).or(all.first())
    }
}

pub const fn quality(video: &Video) -> Quality {
    Quality { height: Some(video.camera_height), fps: video.camera_fps }
}

pub fn explain(t: &Texts, trouble: &CameraTrouble) -> String {
    let t = &t.camera;
    match trouble {
        CameraTrouble::Blocked if cfg!(windows) => t.blocked.to_owned(),
        CameraTrouble::Blocked => t.not_allowed.to_owned(),
        CameraTrouble::Busy => t.busy.to_owned(),
        CameraTrouble::Gone => t.gone.to_owned(),
        CameraTrouble::Failed(reason) => (t.failed)(reason),
    }
}

/// A imagem dela, ou por que ainda não há uma.
pub fn picture<'a>(
    t: &'a Texts,
    page: &CameraPage,
    preview: Option<Arc<Screen>>,
    trouble: Option<&CameraTrouble>,
    retry: bool,
) -> Element<'a, Message> {
    let state = match (&page.cameras, trouble, &preview) {
        (None, ..) => Some(t.camera.searching.to_owned()),
        (Some(cameras), ..) if cameras.is_empty() => Some(t.camera.none.to_owned()),
        (_, Some(trouble), _) => Some(explain(t, trouble)),
        (_, None, Some(preview)) if preview.latest().is_some() => None,
        _ => Some(t.camera.opening.to_owned()),
    };
    let picture = preview.filter(|_| state.is_none());
    let picture = picture.map(|preview| screen::View::new(preview).mirrored().view());
    let has_failed = page.cameras.as_ref().is_some_and(Vec::is_empty) || trouble.is_some();
    let again = (retry && has_failed).then(|| {
        with_icon(Icon::Refresh, t.camera.search, (12.0, 8.0), Kind::Secondary, (170.0, 34.0))
            .on_press(Message::Camera(CameraMessage::Search))
    });
    let words = state.map(|state| {
        let words = text(state).size(14).color(Color::WHITE).center();
        let words = column![words].push(again).spacing(14).align_x(Center);
        container(words).padding(24).center(Fill)
    });
    container(stack![].push(picture).push(words).width(Fill).height(Fill))
        .clip(true)
        .style(|_| container::Style {
            border: iced::border::rounded(theme::RADIUS),
            ..container::background(Color::BLACK)
        })
        .into()
}

/// Qual câmera, ou procurar de novo quando não há nenhuma.
pub fn device<'a>(t: &'a Texts, page: &CameraPage, video: &Video) -> Element<'a, Message> {
    let cameras = page.cameras.clone().unwrap_or_default();
    let device: Element<'_, Message> = if cameras.is_empty() {
        let search = page.cameras.is_some().then_some(Message::Camera(CameraMessage::Search));
        small(t.camera.search, Kind::Secondary, 0.0).width(Fill).on_press_maybe(search).into()
    } else {
        let chosen = page.chosen(video).cloned().map(Choice);
        let all = cameras.into_iter().map(Choice).collect();
        select(all, chosen, |choice| Message::Camera(CameraMessage::Pick(choice)))
    };
    field(t.camera.device, device).into()
}

/// Resolução e quadros por segundo. `modes` é o que a câmera aberta entrega: só aparecem os tamanhos dela,
/// e um ritmo que ela não tem naquele tamanho fica apagado.
pub fn measures<'a>(
    t: &'a Texts,
    video: &Video,
    modes: &[(u32, u32)],
) -> [Element<'a, Message>; 2] {
    let now = quality(video).within(modes);
    let has = nekoyobu_video::heights(modes);
    let height = now.height.unwrap_or(video.camera_height);
    let is_there = |it: u32| match has.is_empty() {
        // Ainda abrindo: os que toda câmera costuma ter, e o que já estava escolhido.
        true => it <= 1080 || it == height,
        false => has.contains(&it),
    };
    let heights = Video::CAMERA_HEIGHTS.into_iter().filter(|(it, _)| is_there(*it));
    let mut heights: Vec<_> = heights.map(|(it, label)| (it, label.to_owned())).collect();
    if heights.is_empty() {
        heights.push((height, format!("{height}p")));
    }
    let heights = heights
        .into_iter()
        .map(|(it, label)| choice(label, it == height, Some(CameraMessage::Height(it))));
    let reaches = |fps| Quality { height: Some(height), fps }.within(modes).fps == fps;
    let mut rates: Vec<_> = Video::CAMERA_RATES
        .into_iter()
        .map(|(fps, label)| {
            let press = reaches(fps).then_some(CameraMessage::Rate(fps));
            choice(label.to_owned(), fps == now.fps, press)
        })
        .collect();
    // Nem 60 nem 30: o que ela tem.
    if !Video::CAMERA_RATES.iter().any(|(fps, _)| *fps == now.fps) {
        // Escolher a única não muda nada.
        let same = CameraMessage::Rate(video.camera_fps);
        rates = vec![choice(format!("{} FPS", now.fps), true, Some(same))];
    }
    let all = |buttons| container(row(buttons).spacing(4)).padding(4).style(theme::inset);
    let heights = all(heights.collect::<Vec<_>>());
    [field(t.share.resolution, heights).into(), field(t.share.rate, all(rates)).into()]
}

/// Uma entre poucas. Sem `press`, a câmera não a tem.
fn choice<'a>(label: String, is_on: bool, press: Option<CameraMessage>) -> Element<'a, Message> {
    let kind = if is_on { Kind::Selected } else { Kind::Quiet };
    let label = text(label).size(12).font(fonts::BOLD).wrapping(text::Wrapping::None);
    let button = button(center(label)).kind(kind).padding(0).width(Fill);
    let button = button.height(theme::CONTROL_SMALL);
    button.on_press_maybe(press.map(Message::Camera)).into()
}

#[derive(Clone)]
pub struct CameraView<'a> {
    pub t: &'a Texts,
    pub page: &'a CameraPage,
    pub video: &'a Video,
    pub preview: Option<Arc<Screen>>,
    /// O que a câmera aberta entrega.
    pub modes: Vec<(u32, u32)>,
    pub trouble: Option<CameraTrouble>,
    /// A tela de trás, desfocada.
    pub frost: Option<&'a Handle>,
}

impl<'a> CameraView<'a> {
    /// Por cima da chamada, que continua atrás.
    pub fn view(self) -> Element<'a, Message> {
        iced::widget::responsive(move |space| self.clone().within(space)).into()
    }

    fn within(self, space: iced::Size) -> Element<'a, Message> {
        let t = &self.t.camera;
        let send = Message::Camera;
        // Em uma janela baixa, a prévia e os espaços encolhem, e os botões continuam à vista.
        let left = dialog::room(space).height - AROUND;
        let is_low = left < PREVIEW + 32.0;
        let (edge, gap) = if is_low { (6.0, 8.0) } else { (16.0, 16.0) };
        let tall = PREVIEW.min(left - 2.0 * edge).max(120.0);
        let is_ready = self.trouble.is_none()
            && self.preview.as_ref().is_some_and(|preview| preview.latest().is_some());
        let cancel = send(CameraMessage::Cancel);
        let start = with_icon(
            Icon::Camera,
            t.start,
            (14.0, 9.0),
            Kind::Primary,
            (theme::LARGE, theme::CONTROL),
        );
        let start = start.on_press_maybe(is_ready.then_some(send(CameraMessage::Start)));
        let stop = action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM);
        let private = row![icons::icon(Icon::Lock, 16.0, |c| c.secondary), caption(t.private)];
        let foot = row![
            private.spacing(9).align_y(Center).width(Fill),
            stop.on_press(cancel.clone()),
            start
        ];
        let shown = picture(self.t, self.page, self.preview.clone(), self.trouble.as_ref(), true);
        let has_any = self.page.cameras.as_ref().is_some_and(|all| !all.is_empty());
        let options = column![]
            .push(has_any.then(|| device(self.t, self.page, self.video)))
            .extend(measures(self.t, self.video, &self.modes))
            .spacing(gap)
            .width(OPTIONS);
        let middle = row![container(shown).width(Fill).height(tall), options];
        let middle = container(middle.spacing(24).align_y(Center)).padding([edge, 24.0]);
        let card = dialog::framed(
            (Icon::Camera, t.title),
            cancel.clone(),
            middle,
            foot.spacing(12).align_y(Center),
        );
        dialog::over(self.frost, card.max_width(WIDTH), Some(cancel))
    }
}
