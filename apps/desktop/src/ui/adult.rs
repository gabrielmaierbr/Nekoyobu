//! O aviso de +18: no lugar da conversa, ou antes de entrar em um canal de voz.

use iced::widget::{center, column, container, responsive, row, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_hub::Sign;

use super::button::{button, mark};
use super::fonts;
use super::hubs::{HubView, send};
use super::icons::Icon;
use super::theme::{self, Kind};
use super::widgets::option;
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

/// O quadro, e a parte de cima dele, como no desenho.
const CARD: f32 = 514.0;
const HEAD: f32 = 140.0;
/// Mais estreito que isto, os botões ficam um em cima do outro.
const SLIM: f32 = 440.0;

/// Uma parte do desenho: o gato, com as ondas ou sozinho.
fn art<'a>(part: &str, is_alone: bool) -> iced::widget::Svg<'a, iced::Theme> {
    let sizes: Vec<f32> = part.split(' ').filter_map(|it| it.parse().ok()).collect();
    let (left, right) = (sizes[0], sizes[0] + sizes[2]);
    let whole = include_str!("../../../../assets/brand/maior-de-18.svg");
    let parts = whole.split_once("<!--fundo-->").zip(whole.split_once("<!--/fundo-->"));
    let whole = match parts.filter(|_| is_alone) {
        Some(((before, _), (_, after))) => format!("{before}{after}"),
        None => whole.to_owned(),
    };
    // Os cantos de cima são os do quadro, seja qual for a largura.
    let whole = whole.replacen("0 0 514 140", part, 1).replace("@L", &left.to_string());
    let whole = whole.replace("@M", &(left + 13.0).to_string());
    let whole = whole.replace("@N", &(right - 13.0).to_string());
    let whole = whole.replace("@R", &right.to_string());
    iced::widget::Svg::new(iced::widget::svg::Handle::from_memory(whole.into_bytes()))
}

const fn adult(message: AdultMessage) -> Message {
    send(HubMessage::Adult(message))
}

impl<'a> HubView<'a> {
    /// `width`: o lugar que há. `is_low`: não há altura para o desenho grande.
    pub fn age_card(
        self,
        (index, of): (usize, Sign),
        voice: Option<i64>,
        width: f32,
        is_low: bool,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let (name, words) = match (of, voice) {
            (Sign::Server, None) => (t.adult_server, t.adult_server_text),
            (Sign::Server, Some(_)) => (t.adult_server, t.adult_server_voice),
            (_, None) => (t.adult_title, t.adult_text),
            (_, Some(_)) => (t.adult_voice, t.adult_voice_text),
        };
        let width = width.min(CARD);
        let is_slim = width < SLIM;
        let out = if voice.is_some() {
            text(self.t.actions.cancel).size(15).font(fonts::BOLD).into()
        } else {
            let back = text(self.t.settings.back).size(15).font(fonts::BOLD);
            Element::from(row![mark(Icon::Back, 14.0), back].spacing(10).align_y(Center))
        };
        let leave = match voice {
            Some(_) => send(HubMessage::Open(None)),
            None => adult(AdultMessage::Back),
        };
        let big = |label: Element<'a, Message>, kind, message| {
            button(center(label)).kind(kind).padding(0).height(46).on_press(message)
        };
        let out = big(out, Kind::Secondary, leave);
        let yes = text(t.adult_yes).size(15).font(fonts::BOLD).into();
        let yes = big(yes, Kind::Primary, adult(AdultMessage::Confirm(index, of, voice)));
        let buttons: Element<'a, Message> = if is_slim {
            column![yes.width(Fill), out.width(Fill)].spacing(10).into()
        } else {
            let out = out.width(iced::Length::FillPortion(2));
            row![out, yes.width(iced::Length::FillPortion(3))].spacing(12).into()
        };
        let name = text(name).size(20).font(fonts::BOLD);
        // Duas coisas a dizer, cada uma na linha dela.
        let words = words.replacen(". ", ".\n", usize::from(!is_low));
        let words = text(words).size(14).style(theme::tinted(|c| c.secondary));
        let content: Element<'a, Message> = if is_low {
            // Só o gato, ao lado das palavras.
            let cat = art("212 23 90 90", true).width(66).height(66);
            let words = column![name, words].spacing(6);
            let head = row![cat, words].spacing(16).align_y(Center);
            column![head, buttons].spacing(18).padding(22).into()
        } else {
            let from = ((CARD - width) / 2.0).round();
            let top = art(&format!("{from} 0 {} {HEAD}", CARD - 2.0 * from), false);
            let words =
                column![name, words.center().width(if of == Sign::Server { 420 } else { 330 })]
                    .spacing(8)
                    .align_x(Center);
            let below = column![container(words).center_x(Fill), buttons].spacing(24);
            let sides = if is_slim { 20.0 } else { 26.0 };
            let below = container(below).padding(Padding::from([0.0, sides]).top(124).bottom(26));
            iced::widget::stack![below].push_under(top.width(Fill).height(HEAD)).into()
        };
        container(content).width(width).style(theme::sheet).into()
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
        // Com o aviso de um canal de voz por cima, dois parecidos confundiriam.
        if matches!(self.hubs.dialog, Some(crate::app::HubDialog::Adult(..))) {
            return Some(container(iced::widget::space()).center(Fill).into());
        }
        let page = responsive(move |space| {
            let (width, is_low) = (space.width - 32.0, space.height < 350.0);
            let card = self.age_card((index, needed), None, width, is_low);
            container(card).center(Fill).into()
        });
        Some(page.into())
    }

    pub fn age_dialog(self, index: usize, of: Sign, voice: i64) -> Element<'a, Message> {
        self.age_card((index, of), Some(voice), CARD, false)
    }

    /// Para marcar um lugar. Um servidor de antes da 0.32.0 não sabe disto.
    pub fn age_mark(self, live: &'a HubLive, of: Sign) -> Option<Element<'a, Message>> {
        live.state.rules.as_ref()?.adult.as_ref()?;
        let mark = move |on| adult(AdultMessage::Mark(of, on));
        Some(option(self.t.hub.adult, "", is_marked(live, of), mark))
    }
}
