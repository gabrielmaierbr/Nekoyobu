//! O aviso de +18: no lugar da conversa, ou antes de entrar em um canal de voz.

use iced::widget::{column, container, row, text};
use iced::{Center, Element, Fill};
use nekoyobu_hub::Sign;

use super::fonts;
use super::hubs::{HubView, send};
use super::theme::{self, Kind};
use super::widgets::{action, card, footer, option, quiet, title};
use crate::app::adult::{AdultMessage, missing};
use crate::app::{HubLive, HubMessage, Message};
use nekoyobu_storage::SavedServer;

/// Ao lado do nome do que é impróprio para menores.
pub fn tag<'a>(is_adult: bool) -> Option<Element<'a, Message>> {
    let words = text("+18").size(10).font(fonts::BOLD).wrapping(text::Wrapping::None);
    let tag = container(words).padding([1, 5]).style(theme::badge(|c| c.danger));
    is_adult.then(|| tag.into())
}

/// Se este lugar tem a marca. O que está em um servidor marcado não a repete.
pub fn is_marked(live: &HubLive, of: Sign) -> bool {
    let all = live.state.rules.as_ref().and_then(|it| it.adult.as_ref());
    all.is_some_and(|all| all.contains(&of))
}

const fn adult(message: AdultMessage) -> Message {
    send(HubMessage::Adult(message))
}

impl<'a> HubView<'a> {
    fn age_card(
        self,
        (index, of): (usize, Sign),
        voice: Option<i64>,
        cancel: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let mark = text("+18").size(15).font(fonts::BOLD);
        let mark = container(mark).center(44).style(theme::badge(|c| c.danger));
        let head = row![mark, title(t.adult_title)].spacing(14).align_y(Center);
        let yes = action(t.adult_yes, Kind::Primary, theme::LARGE);
        let yes = yes.on_press(adult(AdultMessage::Confirm(index, of, voice)));
        let buttons: Element<'a, Message> = match cancel {
            Some(cancel) => footer(cancel, yes).into(),
            None => container(yes).align_right(Fill).into(),
        };
        column![head, quiet(t.adult_text), buttons].spacing(18).into()
    }

    /// No lugar da conversa, enquanto a pessoa não confirma.
    pub fn age_page(
        self,
        saved: &'a SavedServer,
        live: &'a HubLive,
        of: Sign,
    ) -> Option<Element<'a, Message>> {
        let index = self.hubs.lives.iter().position(|it| std::ptr::eq(it, live))?;
        let needed = missing(saved, live, of)?;
        let form = card(self.age_card((index, needed), None, None)).max_width(440);
        Some(container(form).padding(24).center(Fill).into())
    }

    pub fn age_dialog(self, index: usize, of: Sign, voice: i64) -> Element<'a, Message> {
        self.age_card((index, of), Some(voice), Some(self.cancel().into()))
    }

    /// Para marcar um lugar. Um servidor de antes da 0.32.0 não sabe disto.
    pub fn age_mark(self, live: &'a HubLive, of: Sign) -> Option<Element<'a, Message>> {
        live.state.rules.as_ref()?.adult.as_ref()?;
        let mark = move |on| adult(AdultMessage::Mark(of, on));
        Some(option(self.t.hub.adult, "", is_marked(live, of), mark))
    }
}
