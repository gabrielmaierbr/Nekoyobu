//! As regras de um servidor, e o que acontece com quem não as segue.

use iced::widget::image::Handle;
use iced::widget::{column, container, row, text, text_editor};
use iced::{Element, Fill};
use nekoyobu_hub::{Order, Penalty, Phase, Role, Sentence};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{PublicKey, shown_id};

use super::extra::up_to;
use super::fonts;
use super::hubs::{HubView, chips, send, when};
use super::icons::Icon;
use super::sheet::{head, sheet};
use super::staff::span;
use super::theme::{self, Kind};
use super::widgets::{action, caption, card, field, footer, input, shorten, small, title};
use crate::app::{FRESH, HubDialog, HubLive, HubMessage, JusticeMessage, Message, PENALTY_TERMS};

/// Altura do campo em que se escrevem as regras.
const WRITING: f32 = 170.0;

const fn justice(message: JusticeMessage) -> Message {
    send(HubMessage::Justice(message))
}

/// O nome de cada punição, para quem a dá.
pub const fn name(t: &Texts, penalty: Penalty) -> &'static str {
    let t = &t.justice;
    match penalty {
        Penalty::Warn => t.warn,
        Penalty::Mute => t.mute,
        Penalty::Kick => t.kick,
        Penalty::Ban => t.ban,
    }
}

/// Um tempo em horas, na maior unidade que o diz inteiro.
pub fn term(t: &Texts, hours: Option<u32>) -> String {
    match hours {
        None => t.justice.endless.to_owned(),
        Some(hours) if hours > 24 && hours.is_multiple_of(24) => {
            (t.hub.days)(&(hours / 24).to_string())
        }
        Some(hours) => span(u64::from(hours) * 3600),
    }
}

/// O que recebi, até eu dizer que li.
pub fn sentence<'a>(
    t: &'a Texts,
    (server, it): (&'a str, &'a Sentence),
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let read = justice(JusticeMessage::Read);
    let close = action(t.justice.read, Kind::Primary, theme::MEDIUM).on_press(read.clone());
    let content = column![title(told(t, it.penalty)), about(t, Some(server), it)];
    let content = content.push(container(close).align_right(Fill)).spacing(16);
    super::dialog::over(frost, card(content).max_width(460), Some(read))
}

const fn told(t: &Texts, penalty: Penalty) -> &'static str {
    match penalty {
        Penalty::Warn => t.justice.you_warned,
        Penalty::Mute => t.justice.you_muted,
        Penalty::Kick => t.justice.you_kicked,
        Penalty::Ban => t.justice.you_banned,
    }
}

/// O servidor, quem decidiu, até quando e por quê.
pub fn about<'a>(t: &'a Texts, server: Option<&str>, it: &'a Sentence) -> Element<'a, Message> {
    let names = [server, Some(it.by.as_str())].into_iter().flatten().filter(|it| !it.is_empty());
    let names = names.map(|it| shorten(it, 28)).collect::<Vec<_>>().join(" · ");
    let until = it.penalty.has_term().then(|| match it.until {
        Some(until) => (t.justice.until)(&when(until)),
        None => t.justice.endless.to_owned(),
    });
    let reason = (!it.reason.is_empty())
        .then(|| container(text(&it.reason).size(14)).padding(12).width(Fill).style(theme::inset));
    column![caption(names)]
        .push(until.map(|until| text(until).size(14).style(theme::tinted(|c| c.secondary))))
        .push(reason)
        .spacing(10)
        .into()
}

/// As regras de um servidor, para aceitar antes de falar nele.
pub fn agree<'a>(
    t: &'a Texts,
    (index, server): (usize, &'a str),
    order: &'a Order,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let leave = action(t.hub.leave, Kind::Secondary, theme::LARGE)
        .on_press(send(HubMessage::Open(Some(HubDialog::Leave(index)))));
    let accept = action(t.justice.accept, Kind::Primary, theme::MEDIUM)
        .on_press(justice(JusticeMessage::Accept));
    let content = column![
        column![title(t.justice.order), caption(shorten(server, 40))].spacing(2),
        up_to(340.0, text(&order.text).size(14).line_height(1.45), order.text.len() > 600),
        footer(leave, accept)
    ];
    super::dialog::over(frost, card(content.spacing(16)).max_width(560), Some(Message::Never))
}

impl<'a> HubView<'a> {
    /// O botão que leva à punição, ou só ao banimento, em um servidor de antes da 0.25.0.
    pub fn punishing(self, live: &HubLive, index: usize, key: PublicKey) -> (&'a str, HubDialog) {
        if live.state.order.is_some() {
            (self.t.justice.punish, HubDialog::Punish(index, key))
        } else {
            (self.t.hub.ban_here, HubDialog::Ban(index, key))
        }
    }

    pub fn punish_dialog(self, index: usize, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.justice;
        let it = &self.hubs.justice;
        let members = self.hubs.lives.get(index).map(|live| &live.state.members);
        let member = members.and_then(|all| all.iter().find(|member| member.key == key));
        let who = member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 24));
        let kinds = Penalty::ALL.map(|penalty| {
            let message = HubMessage::Justice(JusticeMessage::Penalty(penalty));
            (name(self.t, penalty).to_owned(), it.penalty == penalty, message)
        });
        let hint = match it.penalty {
            Penalty::Warn => t.warn_hint,
            Penalty::Mute => t.mute_hint,
            Penalty::Kick => t.kick_hint,
            Penalty::Ban => t.ban_hint,
        };
        let terms = it.penalty.has_term().then(|| {
            let terms = PENALTY_TERMS.map(|hours| {
                let message = HubMessage::Justice(JusticeMessage::Hours(hours));
                (term(self.t, hours), it.hours == hours, message)
            });
            field(t.time, chips(terms))
        });
        let go = justice(JusticeMessage::Punish(index, key));
        let reason = input(t.reason_hint, &it.reason, |it| justice(JusticeMessage::Reason(it)));
        let act = action(name(self.t, it.penalty), Kind::Danger, theme::MEDIUM).on_press(go);
        column![text((t.punish_who)(&who)).size(18).font(fonts::BOLD)]
            .push(column![chips(kinds), caption(hint)].spacing(8))
            .push(terms)
            .push(field(t.reason, reason))
            .push(footer(self.cancel(), act))
            .spacing(18)
            .into()
    }

    /// As regras do servidor à vista, para todos, e o botão de quem as escreve.
    pub fn manage_order(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        let t = &self.t.justice;
        let order = live.state.order.as_ref().filter(|_| live.state.phase == Phase::Open)?;
        let is_admin = live.state.role >= Role::Admin;
        if order.text.is_empty() && !is_admin {
            return None;
        }
        let words: Element<'a, Message> = if order.text.is_empty() {
            caption(t.none).into()
        } else {
            let words = text(&order.text).size(13).line_height(1.4);
            up_to(220.0, words, order.text.len() > 500)
        };
        let fresh = (is_admin && order.fresh > 0)
            .then(|| caption((t.fresh_now)(&(self.t.hub.days)(&order.fresh.to_string()))));
        let change = is_admin.then(|| {
            small(t.change, Kind::Secondary, 0.0)
                .width(Fill)
                .on_press(send(HubMessage::Open(Some(HubDialog::Order))))
        });
        let content = column![head(Icon::Book, t.order), words].push(fresh).push(change);
        Some(container(sheet(content.spacing(14))).max_width(720).into())
    }

    pub fn order_dialog(self) -> Element<'a, Message> {
        let t = &self.t.justice;
        let it = &self.hubs.justice;
        let writing = text_editor(&it.text)
            .placeholder(t.order_hint)
            .on_action(|action| justice(JusticeMessage::Write(action)))
            .height(WRITING)
            .padding(12)
            .size(14)
            .style(theme::editor);
        let fresh = FRESH.map(|days| {
            let label = match days {
                0 => t.fresh_off.to_owned(),
                1 => span(24 * 3600),
                days => (self.t.hub.days)(&days.to_string()),
            };
            (label, it.fresh == days, HubMessage::Justice(JusticeMessage::Fresh(days)))
        });
        let save = action(self.t.hub.save, Kind::Primary, theme::MEDIUM);
        let save = save.on_press(justice(JusticeMessage::Save));
        column![title(t.order), writing, field(t.fresh, chips(fresh))]
            .push(footer(self.cancel(), save))
            .spacing(18)
            .into()
    }

    /// Exigir aprovação só por um tempo, ou até quando ela vai.
    pub fn approval_time(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        let t = &self.t.justice;
        let order = live.state.order.as_ref()?;
        if let Some(until) = order.approval_until {
            return Some(caption((t.approval_until)(&when(until))).into());
        }
        if live.state.approval == Some(true) {
            return None;
        }
        let terms = [1, 24, 7 * 24].map(|hours| {
            let label = term(self.t, Some(hours));
            (label, false, HubMessage::Justice(JusticeMessage::ApprovalFor(hours)))
        });
        Some(row![field(t.approval_for, chips(terms))].into())
    }
}
