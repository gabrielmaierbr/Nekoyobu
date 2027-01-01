//! A Área perigosa do perfil: o que não dá para desfazer, longe do resto.

use iced::widget::image::Handle;
use iced::widget::{column, container, text};
use iced::{Center, Element, Fill};
use nekoyobu_core::farewell::Leaving;
use nekoyobu_i18n::Texts;

use super::fonts;
use super::icons::Icon;
use super::theme::{self, Kind};
use super::widgets::{action, caption, card, footer, input, option, quiet};
use crate::app::{Danger, DangerMessage, DangerStep, Message, Out, RecoveryMessage};

pub const FIELD: &str = "codigo-de-exclusao";

const fn send(message: DangerMessage) -> Message {
    Message::Danger(message)
}

/// O que muda o que aparece.
#[derive(Debug, Clone, Copy)]
pub struct About {
    pub leaving: Option<Leaving>,
    pub now: u64,
    /// Há outros dispositivos na conta, e se este pode tirá-los.
    pub has_others: bool,
    pub can_unlink: bool,
    /// A mudança pede o código de recuperação.
    pub is_locked: bool,
    /// Algum servidor é meu.
    pub owns: bool,
    pub in_call: bool,
}

/// Em quantos dias o perfil some.
pub fn when(t: &Texts, leaving: Leaving, now: u64) -> String {
    match leaving.days(now) {
        0 => t.danger.today.to_owned(),
        1 => (t.danger.pending)(t.vault.one_day),
        days => (t.danger.pending)(&(t.vault.days)(&days.to_string())),
    }
}

/// Uma das opções: o que é, o que faz, e o botão.
fn choice<'a>(
    name: &'a str,
    words: String,
    label: &'a str,
    kind: Kind,
    press: Option<Message>,
) -> Element<'a, Message> {
    let words = column![text(name).size(14).font(fonts::SEMIBOLD), caption(words)].spacing(2);
    let go = action(label, kind, theme::LARGE).on_press_maybe(press);
    let line = iced::widget::row![words.width(Fill), go].spacing(14).align_y(Center);
    container(line).padding(12).width(Fill).style(theme::inset).into()
}

pub fn view<'a>(
    t: &'a Texts,
    danger: &'a Danger,
    about: About,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let (d, s) = (&t.danger, &t.settings);
    let close = send(DangerMessage::Close);
    let title = |words: &'a str| text(words).size(18).font(fonts::BOLD);
    let back = || {
        action(s.back, Kind::Secondary, theme::MEDIUM)
            .on_press(send(DangerMessage::Step(DangerStep::Menu)))
    };
    let content = match danger.step {
        DangerStep::Menu => {
            let step = |step| (!about.in_call).then(|| send(DangerMessage::Step(step)));
            let others = (about.has_others && about.can_unlink).then(|| {
                let ask = Message::Recovery(RecoveryMessage::Ask(Some(Out::Others)));
                choice(s.others, s.others_text.to_owned(), s.unlink, Kind::Danger, Some(ask))
            });
            let here = choice(
                d.here,
                d.here_short.to_owned(),
                d.remove,
                Kind::Danger,
                step(DangerStep::Here),
            );
            let delete = match about.leaving {
                Some(leaving) => {
                    let words = when(t, leaving, about.now);
                    choice(
                        d.delete,
                        words,
                        d.cancel,
                        Kind::Secondary,
                        Some(send(DangerMessage::Cancel)),
                    )
                }
                None => choice(
                    d.delete,
                    d.delete_short.to_owned(),
                    d.delete_go,
                    Kind::Danger,
                    step(DangerStep::Delete),
                ),
            };
            let done = action(t.profiles.done, Kind::Secondary, theme::MEDIUM);
            let done = container(done.on_press(close.clone())).align_right(Fill);
            let head = super::sheet::head(Icon::Warning, d.title);
            column![head].push(others).push(here).push(delete).push(done)
        }
        DangerStep::Here => {
            let words = if about.has_others { d.here_text } else { d.here_alone };
            let go = action(d.remove, Kind::Danger, theme::MEDIUM);
            let go = go.on_press(send(DangerMessage::RemoveHere));
            column![title(d.here), quiet(words), footer(back(), go)]
        }
        DangerStep::Delete => {
            let ready = (!about.is_locked || !danger.typed.trim().is_empty())
                .then(|| send(DangerMessage::Ask));
            let typed = about.is_locked.then(|| {
                input(s.recovery, &danger.typed, |typed| send(DangerMessage::Typed(typed)))
                    .id(FIELD)
                    .on_submit_maybe(ready.clone())
            });
            let wrong =
                danger.is_wrong.then(|| caption(t.vault.wrong).style(theme::tinted(|c| c.danger)));
            let owns = about.owns.then(|| caption(d.owner).style(theme::tinted(|c| c.warning)));
            let erases = option(d.erases, "", danger.erases, |on| send(DangerMessage::Erases(on)));
            let go = action(d.ask, Kind::Danger, theme::LARGE).on_press_maybe(ready);
            column![title(d.delete), quiet(d.delete_text)]
                .push(owns)
                .push(erases)
                .push(typed)
                .push(wrong)
                .push(footer(back(), go))
        }
    };
    let content = card(content.spacing(14)).width(Fill);
    super::dialog::over(frost, container(content).width(480), Some(close))
}
