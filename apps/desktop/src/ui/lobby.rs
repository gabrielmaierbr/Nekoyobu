//! Antes de entrar: conferir o som e, se a pessoa quiser, já chegar com a câmera ligada.

use iced::widget::{column, container, progress_bar, responsive, row};
use iced::{Center, Element, Fill, Padding, Shrink, Theme};
use nekoyobu_hub::is_pin;
use nekoyobu_i18n::Texts;
use nekoyobu_storage::{Audio, Video};
use nekoyobu_window::Firewall;

use super::button::Button;
use super::camera::{self, CameraMessage, CameraPage};
use super::frame::bar;
use super::icons::{self, Icon};
use super::motion::enter;
use super::theme::{self, Kind};
use super::widgets::{
    action, alert, caption, card, field, footer, input, option, scroll, select, title, volume,
    with_icon,
};
use crate::app::{DeviceChoice, Message};
use crate::camera::MyCamera;

const TWO_COLUMNS: f32 = 700.0;
/// Com a janela grande, os cartões também crescem.
const WIDE: f32 = 1440.0;
const WIDEST: f32 = 1200.0;
/// Altura do cartão do som, e do da câmera ao lado dele.
const CARDS: f32 = 480.0;
/// Entre as colunas do último cartão: o que separa os de cima, com a margem de dentro deles.
const BETWEEN: f32 = 56.0;
const OPTIONS: f32 = 12.0;
/// O cartão do som inteiro, e a folga em cima e embaixo de tudo.
const AUDIO: f32 = 504.0;
const MARGIN: f32 = 10.0;

#[derive(Debug, Clone, Copy)]
pub struct Lobby<'a> {
    pub t: &'a Texts,
    pub nickname: &'a str,
    pub creating: bool,
    /// A sala é minha, nova ou guardada.
    pub owns: bool,
    /// Guardar a sala nova, e deixar os outros abrirem a que é minha.
    pub keep: bool,
    pub guests: bool,
    /// Nome escolhido para a sala nova. Vazio usa o de sempre.
    pub room_name: &'a str,
    /// O PIN da sala nova. Vazio, ela não tem.
    pub pin: &'a str,
    pub inputs: &'a [DeviceChoice],
    pub outputs: &'a [DeviceChoice],
    pub input: Option<&'a str>,
    pub output: Option<&'a str>,
    /// De 0 a 1.
    pub level: f32,
    pub has_microphone: bool,
    pub muted: bool,
    /// Em porcentagem, como os outros volumes.
    pub mic_volume: u16,
    pub auto_gain: bool,
    pub even_voices: bool,
    pub cancel_echo: bool,
    pub reduce_noise: bool,
    /// Em decibéis.
    pub threshold: Option<i16>,
    /// Da próxima vez, entra sem passar por aqui.
    pub skips: bool,
    pub output_volume: u16,
    /// O maior volume que os controles mostram.
    pub limit: u16,
    pub firewall: Firewall,
    /// A câmera, e se a pessoa vai entrar com ela.
    pub video: &'a Video,
    pub cameras: &'a CameraPage,
    pub camera_on: bool,
    pub preview: Option<&'a MyCamera>,
}

/// Voltar, sempre no topo à esquerda.
pub fn back(label: &str) -> Button<'_, Message> {
    with_icon(Icon::Back, label, (12.0, 6.0), Kind::Quiet, (theme::SMALL, theme::CONTROL_SMALL))
}

fn chosen(list: &[DeviceChoice], id: Option<&str>) -> Option<DeviceChoice> {
    list.iter().find(|choice| choice.id.as_deref() == id).or(list.first()).cloned()
}

/// Microfone e medidor. Os filtros ficam nas Preferências.
fn microphone(lobby: Lobby<'_>) -> Element<'_, Message> {
    let t = &lobby.t.lobby;
    let level = progress_bar(0.0..=1.0, lobby.level).girth(10).style(theme::meter);
    let level = field(t.level, level);
    let missing = (!lobby.has_microphone).then(|| alert(|c| c.warning, "", t.no_microphone, None));
    column![field(
        t.microphone,
        select(lobby.inputs.to_vec(), chosen(lobby.inputs, lobby.input), Message::Input),
    )]
    .push(missing)
    .push(volume(t.mic_volume, lobby.mic_volume, lobby.limit, Message::MicVolume))
    .push(option(t.auto_gain, "", lobby.auto_gain, Message::AutoGain))
    .push(level)
    .spacing(16)
    .into()
}

/// Saída e o volume do que se ouve.
fn listening(lobby: Lobby<'_>) -> Element<'_, Message> {
    let t = &lobby.t.lobby;
    column![
        field(
            t.output,
            select(lobby.outputs.to_vec(), chosen(lobby.outputs, lobby.output), Message::Output),
        ),
        volume(t.output_volume, lobby.output_volume, lobby.limit, Message::OutputVolume),
    ]
    .push(option(t.boost, t.boost_hint, lobby.limit > Audio::USUAL_LIMIT, Message::Boost))
    .spacing(16)
    .into()
}

impl<'a> Lobby<'a> {
    pub fn view(self) -> Element<'a, Message> {
        let t = &self.t.lobby;
        let top = row![back(self.t.settings.back).on_press(Message::Back), title(t.title),]
            .spacing(12)
            .align_y(Center);
        let body = responsive(move |size| {
            let widest = if size.width > WIDE { WIDEST } else { 880.0 };
            let devices: Element<'_, Message> = if size.width < TWO_COLUMNS {
                column![self.audio(), self.camera().height(CARDS)].spacing(16).into()
            } else {
                // O som dá a altura, e a imagem ocupa o que sobra ao lado dele.
                row![self.audio(), self.camera().height(Fill)].spacing(16).height(Shrink).into()
            };
            let last = self.last(size.width >= TWO_COLUMNS);
            let content = if size.width >= TWO_COLUMNS && size.height >= self.height() {
                let all = column![devices, last].spacing(16).max_width(widest);
                container(all).padding([MARGIN, 24.0]).center(Fill)
            } else {
                // Sem altura para tudo, só o de cima rola: o botão de entrar fica à vista.
                let all = column![scroll(devices), last].spacing(12).max_width(widest);
                container(all).padding(Padding::from([12, 24]).top(0)).center_x(Fill)
            };
            content.into()
        });
        column![bar(top), enter(2_u64, body)].into()
    }

    /// Quanto tudo ocupa, sem rolar.
    fn height(self) -> f32 {
        let missing = if self.has_microphone { 0.0 } else { 72.0 };
        let last = if self.creating {
            196.0
        } else if self.owns {
            160.0
        } else {
            124.0
        };
        AUDIO + missing + last + 16.0 + 2.0 * MARGIN
    }

    fn audio(self) -> Element<'a, Message> {
        let muted = option(self.t.lobby.join_muted, "", self.muted, Message::JoinMuted);
        let all = column![microphone(self), muted, listening(self)];
        card(all.spacing(16)).width(Fill).into()
    }

    /// Entrar já com a câmera, depois de conferir a imagem.
    fn camera(self) -> iced::widget::Container<'a, Message, Theme> {
        let t = &self.t.lobby;
        let has_none = self.cameras.cameras.as_ref().is_some_and(Vec::is_empty);
        let picture = if self.camera_on || has_none {
            let preview = self.preview.map(|camera| camera.screen.clone());
            let trouble = self.preview.and_then(MyCamera::trouble);
            camera::picture(self.t, self.cameras, preview, trouble.as_ref(), false)
        } else {
            let words = column![
                icons::icon(Icon::CameraOff, 28.0, |c| c.secondary),
                caption(t.camera_off),
            ];
            container(words.spacing(10).align_x(Center)).center(Fill).style(theme::inset).into()
        };
        let switch = (!has_none).then(|| {
            option(t.join_camera, "", self.camera_on, |_| Message::Camera(CameraMessage::Toggle))
        });
        let content = column![container(picture).height(Fill)]
            .push(switch)
            .push(camera::device(self.t, self.cameras, self.video))
            .extend(camera::measures(
                self.t,
                self.video,
                &self.preview.map(MyCamera::modes).unwrap_or_default(),
            ));
        card(content.spacing(16)).width(Fill)
    }

    /// O que vale para a sala, e entrar. As colunas seguem as dos cartões de cima.
    fn last(self, is_wide: bool) -> Element<'a, Message> {
        let t = &self.t.lobby;
        let name = self.creating.then(|| {
            let usual = (self.t.room.name)(self.nickname);
            let name = input(&usual, self.room_name, Message::RoomName).on_submit(Message::Enter);
            field(self.t.room.room_name, name)
        });
        let pin = self.creating.then(|| {
            let lock = |pin| Message::Lock(crate::app::LockMessage::New(pin));
            let pin = input("", self.pin, lock).secure(true);
            field(t.pin, pin.on_submit(Message::Enter))
        });
        let is_ready = !self.creating || self.pin.is_empty() || is_pin(self.pin);
        // Curto demais, a sala não abre: diz por quê.
        let note = if is_ready { t.kept_note } else { self.t.profiles.pin_size };
        let names = self.creating.then(|| row![].push(name).push(pin).spacing(12));
        let keep = self.creating.then(|| option(t.keep, "", self.keep, Message::KeepRoom));
        let guests = (self.owns && (self.keep || !self.creating))
            .then(|| option(t.guests, "", self.guests, Message::GuestsReopen));
        let again = option(t.dont_show, "", self.skips, Message::SkipLobby);
        let about = column![].push(names).push(caption(note)).spacing(10).width(Fill);
        let choices = column![].push(keep).push(guests).push(again).spacing(OPTIONS).width(Fill);
        let room: Element<'a, Message> = if is_wide {
            row![about, choices].spacing(BETWEEN).align_y(Center).into()
        } else {
            column![about, choices].spacing(16).into()
        };
        let buttons = footer(
            action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(Message::Back),
            action(t.enter, Kind::Primary, theme::LARGE)
                .on_press_maybe(is_ready.then_some(Message::Enter)),
        );
        card(column![room, buttons].spacing(16)).width(Fill).into()
    }
}
