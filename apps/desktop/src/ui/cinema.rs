//! O vídeo que a chamada vê junta: a imagem no meio, e uma faixa em cima dos controles.

use iced::widget::{column, container, responsive, row, text};
use iced::{Center, Element, Fill};
use nekoyobu_i18n::Texts;
use nekoyobu_network::Together;
use nekoyobu_video::PLAYS_FILMS;

use super::cover::{Bar, cover};
use super::files::{get_hevc, why_not};
use super::fonts;
use super::icons::{self, Icon};
use super::screen::View;
use super::stage::StageMessage;
use super::theme::{self, Kind};
use super::widgets::{caption, shorten, small};
use crate::app::{CinemaMessage, Message};
use crate::film::{Showing, clock};

/// Largura do volume.
const VOLUME: f32 = 110.0;

#[derive(Clone, Copy)]
pub struct CinemaView<'a> {
    pub t: &'a Texts,
    pub together: &'a Together,
    /// Quem começou.
    pub by: &'a str,
    /// Estou vendo também.
    pub is_in: bool,
    pub showing: Option<&'a Showing>,
    pub volume: u16,
    pub is_full: bool,
}

const fn send(message: CinemaMessage) -> Message {
    Message::Cinema(message)
}

impl<'a> CinemaView<'a> {
    /// A imagem, com os controles em cima dela. Vale para todos.
    pub fn film(self) -> Element<'a, Message> {
        let state = self.showing.map(Showing::state);
        let open = state.as_ref().filter(|it| it.size.is_some() && it.trouble.is_none());
        let bar = open.map(|state| Bar {
            part: state.position.as_secs_f32() / state.length.as_secs_f32().max(0.001),
            label: format!("{} / {}", clock(state.position), clock(state.length)),
            on_seek: Box::new(|part| send(CinemaMessage::GoTo(part))),
            volume: f32::from(self.volume) / 100.0,
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            on_volume: Box::new(|part| send(CinemaMessage::Volume((part * 100.0).round() as u16))),
        });
        let is_paused = self.together.reel.paused;
        let icon = if is_paused { Icon::Play } else { Icon::Pause };
        let is_loading = open.is_none_or(|state| state.waiting && !state.paused);
        let has_trouble = state.as_ref().is_some_and(|state| state.trouble.is_some());
        let note = match (has_trouble, is_loading) {
            (true, _) => Some(why_not(self.t, state.as_ref().and_then(|state| state.lack))),
            (_, true) => Some(self.t.files.loading),
            _ => None,
        };
        let size = open.and_then(|state| state.size).unwrap_or((16, 9));
        let screen = self.showing.and_then(Showing::screen).cloned();
        let full = Message::Stage(StageMessage::FullScreen(!self.is_full));
        let content = responsive(move |space| {
            #[allow(clippy::cast_precision_loss)]
            let shape = size.1 as f32 / size.0.max(1) as f32;
            let wide = space.width.min(space.height / shape);
            let picture = screen.clone().map(|screen| View::new(screen).view());
            let picture = container(column![].push(picture)).width(wide).height(wide * shape);
            container(picture).center(Fill).into()
        });
        let content = container(content).width(Fill).height(Fill).style(theme::film);
        cover(content, send(CinemaMessage::Toggle))
            .corner(Icon::Expand, full)
            .middle(icon, is_paused && note.is_none())
            .note(note)
            .bar(bar)
            .into()
    }

    /// O que está passando, e como entrar ou sair.
    pub fn strip(self) -> Element<'a, Message> {
        let s = &self.t.share;
        let title = text(shorten(&self.together.reel.title, 48)).size(13).font(fonts::SEMIBOLD);
        let title = title.wrapping(text::Wrapping::None);
        let by = if self.together.is_mine { s.together } else { self.by };
        let below =
            if self.together.is_mine { by.to_owned() } else { (s.together_by)(&shorten(by, 20)) };
        let state = self.showing.map(Showing::state);
        // Só eu fico sem o som: o arquivo de cada um pode ser outro.
        let below = match &state {
            Some(state) if state.is_silent && state.trouble.is_none() => {
                self.t.files.no_sound.into()
            }
            _ => below,
        };
        // Sem nada para ouvir, o volume dá lugar ao que resolve.
        let is_quiet =
            state.as_ref().is_some_and(|state| state.trouble.is_some() || state.is_silent);
        let lack = state.and_then(|state| state.lack);
        let words = column![title, caption(below).wrapping(text::Wrapping::None)].spacing(1);
        let button =
            |label, kind, message| small(label, kind, theme::MEDIUM).on_press(send(message)).into();
        let actions: Vec<Element<'a, Message>> = if self.is_in {
            let slider = super::widgets::grip(self.volume, 100, |percent| {
                send(CinemaMessage::Volume(percent))
            });
            let slider = container(slider).width(VOLUME);
            let slider =
                super::hint::hint(slider, self.t.files.film_volume, super::hint::Side::Above);
            let label = if self.together.is_mine { s.together_end } else { s.together_leave };
            let leave = button(label, Kind::Secondary, CinemaMessage::Leave);
            if is_quiet { vec![leave] } else { vec![slider, leave] }
        } else if PLAYS_FILMS {
            vec![
                button(s.together_mine, Kind::Secondary, CinemaMessage::HaveIt),
                button(s.together_join, Kind::Primary, CinemaMessage::Join),
            ]
        } else {
            // Só o Windows toca vídeos dentro do programa.
            Vec::new()
        };
        let line = row![icons::icon(Icon::Play, 16.0, |c| c.info)]
            .push(container(words).width(Fill).clip(true))
            .push(get_hevc(self.t, lack))
            .extend(actions);
        let line = container(line.spacing(12).align_y(Center)).padding([8, 14]);
        line.width(Fill).style(theme::block).into()
    }
}
