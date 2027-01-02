//! A página da equipe do Nekoyobu, em Preferências, e as mensagens de uma denúncia.

use iced::widget::{column, container, row, text};
use iced::{Center, Element, Fill};
use nekoyobu_core::cases::{Act, Case, Opened, Seen, Step};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{BanReason, Crew, PublicKey, code, shown_id};

use super::button::button;
use super::sheet::{counted, group, ruled, sheet};
use super::theme::{self, Kind};
use super::widgets::{action, caption, card, footer, quiet, shorten, small};
use super::{dialog, fonts, hubs};
use crate::app::{BAN_TERMS, Bureau, BureauMessage, Message};

/// Passos do registro à vista.
const MOST: usize = 60;

const fn send(message: BureauMessage) -> Message {
    Message::Bureau(message)
}

/// O alto de um caso, o meio e os botões.
type Parts<'a> = (Element<'a, Message>, Element<'a, Message>, Element<'a, Message>);

/// A mesa, com quem eu sou nela.
#[derive(Clone, Copy)]
pub struct Desk<'a> {
    pub bureau: &'a Bureau,
    pub me: PublicKey,
    pub crew: &'a Crew,
}

pub fn reason(t: &Texts, why: BanReason) -> &'static str {
    let at = BanReason::ALL.iter().position(|it| *it == why).unwrap_or(BanReason::ALL.len() - 1);
    t.profiles.ban_reasons[at]
}

fn head_of<'a>(words: String) -> Element<'a, Message> {
    text(words).size(20).font(fonts::BOLD).into()
}

fn term(t: &Texts, days: Option<u32>) -> String {
    match days {
        None => t.staff.forever.to_owned(),
        Some(1) => t.vault.one_day.to_owned(),
        Some(days) => (t.vault.days)(&days.to_string()),
    }
}

/// Uma mensagem, como a equipe a lê. As marcadas ficam em destaque.
fn said<'a>(t: &'a Texts, it: &Seen) -> Element<'a, Message> {
    let name = text(shorten(&it.name, 24)).size(12).font(fonts::BOLD);
    let doubt =
        (!it.is_proven).then(|| caption(t.staff.unproven).style(theme::tinted(|c| c.warning)));
    let head = row![name, caption(hubs::when(it.at))].push(doubt).spacing(8).align_y(Center);
    let words = text(it.text.clone()).size(13).wrapping(text::Wrapping::WordOrGlyph);
    let style = if it.is_marked { theme::accused } else { theme::note };
    container(column![head, words].spacing(3)).padding([8, 10]).width(Fill).style(style).into()
}

/// Tudo o que foi dito, com o que foi marcado em destaque.
pub fn lines<'a>(t: &'a Texts, opened: &Opened) -> Element<'a, Message> {
    let place = opened.place.as_ref().map(|place| caption(place.clone()));
    let reason = (!opened.reason.is_empty())
        .then(|| text(opened.reason.clone()).size(14).wrapping(text::Wrapping::WordOrGlyph));
    let partial = opened.is_partial.then(|| caption(t.staff.partial));
    let all = opened.lines.iter().map(|it| said(t, it));
    column![].push(place).push(reason).push(partial).push(column(all).spacing(6)).spacing(10).into()
}

impl<'a> Desk<'a> {
    pub fn view(self, t: &'a Texts) -> Element<'a, Message> {
        if let Some(case) = self.bureau.shown() {
            return self.case(t, &case);
        }
        let s = &t.staff;
        let cases = self.bureau.ledger.cases();
        let open: Vec<_> =
            cases.iter().filter(|it| it.is_open()).map(|it| arrival(t, it)).collect();
        let waiting: Element<'a, Message> = if open.is_empty() {
            quiet(s.none).into()
        } else {
            let count = open.len();
            column![counted(s.open, count), ruled(open, 12.0)].spacing(12).into()
        };
        let banned = self.banned();
        let banned = (!banned.is_empty()).then(|| {
            let count = banned.len();
            let rows = banned.into_iter().map(|(id, name, until, why)| {
                let who = text(shorten(name, 28)).size(14).font(fonts::SEMIBOLD);
                let until = until.map_or_else(|| s.forever.to_owned(), |at| hubs::when(at * 1000));
                let words = caption(format!("{} · {until}", reason(t, why)));
                let pardon = small(s.pardon, Kind::Secondary, theme::SMALL);
                let pardon =
                    pardon.on_press(send(BureauMessage::Pardon(id.to_owned(), name.to_owned())));
                row![column![who, words].spacing(2).width(Fill), pardon]
                    .spacing(12)
                    .align_y(Center)
                    .into()
            });
            sheet(column![counted(s.banned, count), ruled(rows, 12.0)].spacing(12))
        });
        let steps = self.bureau.ledger.steps();
        let log = (!steps.is_empty()).then(|| {
            let rows = steps.iter().rev().take(MOST).map(|it| step(t, it));
            sheet(column![group(s.log), ruled(rows, 10.0)].spacing(12))
        });
        column![sheet(waiting)].push(banned).push(log).spacing(16).into()
    }

    /// Quem está banido agora, pelo registro.
    fn banned(self) -> Vec<(&'a str, &'a str, Option<u64>, BanReason)> {
        let now = crate::journal::now() / 1000;
        let mut all: Vec<(&str, &str, Option<u64>, BanReason)> = Vec::new();
        for step in self.bureau.ledger.steps() {
            match &step.act {
                Act::Banned { id, name, until, why } => {
                    all.retain(|it| it.0 != id);
                    all.push((id, name, *until, *why));
                }
                Act::Pardoned { id, .. } => all.retain(|it| it.0 != id),
                _ => {}
            }
        }
        all.retain(|it| it.2.is_none_or(|until| now < until));
        all.reverse();
        all
    }

    fn case(self, t: &'a Texts, case: &Case<'a>) -> Element<'a, Message> {
        let s = &t.staff;
        let may = case.is_open() && self.bureau.ledger.may_judge(case, self.me, self.crew);
        let back = small(t.settings.back, Kind::Secondary, theme::SMALL);
        let back = back.on_press(send(BureauMessage::Show(None)));
        let steps = case.steps.iter().map(|it| step(t, it));
        let steps =
            (!case.steps.is_empty()).then(|| column![group(s.log), ruled(steps, 10.0)].spacing(12));
        let (head, body, buttons) = match &case.arrival.act {
            Act::Appealed { from, text: words, .. } => self.appeal(t, (*from, words), may),
            _ => self.report(t, may),
        };
        let buttons = case.is_open().then_some(buttons);
        let content = column![row![back], head, body].push(steps).push(buttons).spacing(16);
        sheet(content).into()
    }

    fn report(self, t: &'a Texts, may: bool) -> Parts<'a> {
        let s = &t.staff;
        let opened = self.bureau.showing.as_ref().and_then(|it| it.opened.as_ref());
        let found = opened.and_then(Option::as_ref);
        let head: Element<'a, Message> = match (opened, found) {
            (_, Some(it)) => {
                let id = caption(shown_id(it.about.key));
                column![head_of(shorten(&it.about.name, 28)), id].spacing(4).into()
            }
            (Some(_), None) => quiet(s.gone).into(),
            (None, _) => quiet(s.opening).into(),
        };
        let body = found.map_or_else(|| column![].into(), |it| lines(t, it));
        let close = action(s.close, Kind::Secondary, theme::MEDIUM);
        let close =
            close.on_press_maybe((may && opened.is_some()).then(|| send(BureauMessage::Close)));
        let ban = action(s.ban, Kind::Danger, theme::MEDIUM);
        let ban =
            ban.on_press_maybe((may && found.is_some()).then(|| send(BureauMessage::AskBan(true))));
        (head, body, footer(close, ban))
    }

    fn appeal(self, t: &'a Texts, (from, words): (PublicKey, &str), may: bool) -> Parts<'a> {
        let s = &t.staff;
        let id = code(from);
        let ban = self.bureau.ledger.ban_of(&id);
        let name = match ban.map(|it| &it.act) {
            Some(Act::Banned { name, .. }) => name.clone(),
            _ => shown_id(from),
        };
        let see = ban.filter(|it| !it.case.is_empty()).map(|it| {
            let see = small(s.see_report, Kind::Secondary, theme::MEDIUM);
            see.on_press(send(BureauMessage::Show(Some(it.case.clone()))))
        });
        let head = column![head_of((s.appeal_of)(&shorten(&name, 24))), caption(shown_id(from))];
        let words = text(words.to_owned()).size(14).wrapping(text::Wrapping::WordOrGlyph);
        let words = container(words).padding([10, 12]).width(Fill).style(theme::note);
        let own = (!may).then(|| caption(s.own_ban).style(theme::tinted(|c| c.warning)));
        let body = column![words].push(ban.map(|it| step(t, it))).push(see).push(own).spacing(12);
        let keep = action(s.keep_ban, Kind::Secondary, theme::LARGE);
        let keep = keep.on_press_maybe(may.then(|| send(BureauMessage::Close)));
        let pardon = action(s.pardon, Kind::Primary, theme::MEDIUM);
        let pardon = pardon.on_press_maybe(may.then(|| send(BureauMessage::Pardon(id, name))));
        (head.spacing(4).into(), body.into(), footer(keep, pardon))
    }
}

/// Por quanto tempo, e por quê.
pub fn banning<'a>(
    t: &'a Texts,
    bureau: &Bureau,
    frost: Option<&'a iced::widget::image::Handle>,
) -> Element<'a, Message> {
    let s = &t.staff;
    let name = bureau.accused().map(|it| it.1).unwrap_or_default();
    let chip = |label: String, is_on: bool, message: BureauMessage| {
        let label = text(label).size(12).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
        button(container(label).center_y(Fill))
            .kind(if is_on { Kind::Selected } else { Kind::Secondary })
            .padding([0, 12])
            .height(theme::CONTROL_SMALL)
            .on_press(send(message))
            .into()
    };
    let terms =
        BAN_TERMS.map(|days| chip(term(t, days), days == bureau.term, BureauMessage::Term(days)));
    let whys = BanReason::ALL
        .map(|why| chip(reason(t, why).to_owned(), why == bureau.why, BureauMessage::Why(why)));
    let chips = |all: Vec<Element<'a, Message>>| row(all).spacing(6).wrap().vertical_spacing(6);
    let cancel = action(t.actions.cancel, Kind::Secondary, theme::MEDIUM);
    let ban = action(s.ban, Kind::Danger, theme::MEDIUM).on_press(send(BureauMessage::Ban));
    let content = column![
        head_of((s.ban_ask)(&shorten(&name, 24))),
        chips(terms.into()),
        chips(whys.into()),
        footer(cancel.on_press(send(BureauMessage::AskBan(false))), ban)
    ];
    let card = card(content.spacing(16)).width(Fill);
    dialog::over(frost, container(card).width(480), Some(send(BureauMessage::AskBan(false))))
}

/// Um caso à espera.
fn arrival<'a>(t: &'a Texts, case: &Case<'_>) -> Element<'a, Message> {
    let s = &t.staff;
    let (words, from) = match &case.arrival.act {
        Act::Appealed { from, .. } => (s.appeal, *from),
        Act::Filed { from, .. } => (s.report, *from),
        _ => (s.report, case.arrival.by),
    };
    let when = hubs::when(case.arrival.at * 1000);
    let about = column![
        text(words).size(14).font(fonts::SEMIBOLD),
        caption(format!("{} · {when}", (s.from)(&shown_id(from))))
    ];
    let open = small(s.see, Kind::Secondary, theme::SMALL);
    let open = open.on_press(send(BureauMessage::Show(Some(case.key.to_owned()))));
    row![about.spacing(2).width(Fill), open].spacing(12).align_y(Center).into()
}

/// Uma linha do registro: quem fez o quê, e quando.
fn step<'a>(t: &'a Texts, it: &Step) -> Element<'a, Message> {
    let s = &t.staff;
    let words = match &it.act {
        Act::Filed { .. } => s.did_arrive.to_owned(),
        Act::Appealed { .. } => s.did_appeal.to_owned(),
        Act::Closed => (s.did_close)(&shorten(&it.name, 20)),
        Act::Banned { name, until, why, .. } => {
            let days = until.map(|until| until.saturating_sub(it.at) / (24 * 60 * 60));
            let days = days.map(|days| u32::try_from(days).unwrap_or(u32::MAX));
            let words = (s.did_ban)(&shorten(&it.name, 20), &shorten(name, 20));
            format!("{words} · {} · {}", term(t, days), reason(t, *why))
        }
        Act::Pardoned { name, .. } => (s.did_pardon)(&shorten(&it.name, 20), &shorten(name, 20)),
    };
    let words = text(words).size(13).wrapping(text::Wrapping::WordOrGlyph);
    row![words.width(Fill), caption(hubs::when(it.at * 1000))].spacing(12).align_y(Center).into()
}

/// Uma frase que se marca para denunciar.
pub fn pick<'a>(when: u64, words: &str, is_on: bool, message: Message) -> Element<'a, Message> {
    let words = text(shorten(words, 120)).size(13).wrapping(text::Wrapping::WordOrGlyph);
    let words = column![caption(hubs::when(when)), words].spacing(2).width(Fill);
    let line = row![super::widgets::tick(is_on), words].spacing(10).align_y(Center);
    button(line).kind(Kind::Quiet).padding([6, 8]).width(Fill).on_press(message).into()
}
