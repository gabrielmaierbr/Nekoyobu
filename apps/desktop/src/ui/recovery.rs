//! O código de recuperação, e a pergunta antes de tirar alguém da conta.

use iced::widget::image::Handle;
use iced::widget::{column, container, row, text};
use iced::{Center, Element, Fill};
use nekoyobu_i18n::Texts;

use super::fonts;
use super::icons::Icon;
use super::theme::{self, Kind};
use super::widgets::{action, caption, card, footer, input, quiet, shorten};
use crate::app::{Asking, Message, Out, Recovery, RecoveryMessage};

const fn send(message: RecoveryMessage) -> Message {
    Message::Recovery(message)
}

/// O campo em que se repete o código.
pub const REPEAT: &str = "repetir-codigo";

/// Mostra o código e, depois, pede que a pessoa o digite: só vale quando ela mostra que o tem.
pub fn code<'a>(
    t: &'a Texts,
    recovery: &'a Recovery,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let s = &t.settings;
    let title = text(s.recovery).size(18).font(fonts::BOLD);
    let content = match &recovery.repeated {
        None => {
            let copy = send(RecoveryMessage::Copy);
            let copy = (Icon::Copy, recovery.copied, t.friends.copy, theme::CONTROL, copy);
            let copy = super::done::done(copy.0, copy.1, copy.2, copy.3, copy.4);
            let code = text(&recovery.code).size(18).font(fonts::BOLD).width(Fill);
            let code = container(row![code, copy].spacing(12).align_y(Center));
            let way = |icon, label, message| {
                let size = (0.0, theme::CONTROL);
                super::widgets::with_icon(icon, label, (14.0, 8.0), Kind::Secondary, size)
                    .width(Fill)
                    .on_press(send(message))
            };
            let ways = row![
                way(Icon::Mail, s.code_mail, RecoveryMessage::ToMail),
                way(Icon::Document, s.code_file, RecoveryMessage::ToFile),
            ];
            let later = action(s.code_later, Kind::Secondary, theme::MEDIUM);
            let go = action(s.code_keep, Kind::Primary, theme::MEDIUM);
            column![
                title,
                quiet(s.recovery_text),
                code.padding([10, 12]).width(Fill).style(theme::inset),
                ways.spacing(10),
                caption(s.recovery_note).style(theme::tinted(|c| c.warning)),
                footer(
                    later.on_press(send(RecoveryMessage::Later)),
                    go.on_press(send(RecoveryMessage::Check(true))),
                )
            ]
        }
        Some(typed) => {
            let ready = (!typed.trim().is_empty()).then(|| send(RecoveryMessage::Keep));
            let field = input("", typed, |typed| send(RecoveryMessage::Repeat(typed)));
            let wrong =
                recovery.is_wrong.then(|| caption(s.code_wrong).style(theme::tinted(|c| c.danger)));
            let back = action(s.back, Kind::Secondary, theme::MEDIUM);
            let go = action(s.code_confirm, Kind::Primary, theme::MEDIUM);
            column![title, quiet(s.code_check)]
                .push(field.id(REPEAT).on_submit_maybe(ready.clone()))
                .push(wrong)
                .push(footer(
                    back.on_press(send(RecoveryMessage::Check(false))),
                    go.on_press_maybe(ready),
                ))
        }
    };
    let content = card(content.spacing(14)).width(Fill);
    super::dialog::over(frost, container(content).width(460), None)
}

/// `name` é o de quem sai. `is_locked`: a mudança pede o código.
pub fn remove<'a>(
    t: &'a Texts,
    asking: &'a Asking,
    name: &str,
    is_locked: bool,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let s = &t.settings;
    let (title, words, label) = match asking.out {
        Out::One(_) => ((s.unlink_ask)(&shorten(name, 24)), s.unlink_text, s.unlink),
        Out::Others => (s.others_ask.to_owned(), s.others_text, s.others_go),
    };
    let close = send(RecoveryMessage::Ask(None));
    let ready =
        (!is_locked || !asking.typed.trim().is_empty()).then(|| send(RecoveryMessage::Remove));
    let typed = is_locked.then(|| {
        input(s.recovery, &asking.typed, |typed| send(RecoveryMessage::Typed(typed)))
            .on_submit_maybe(ready.clone())
    });
    let wrong = asking.is_wrong.then(|| caption(s.carry_wrong).style(theme::tinted(|c| c.danger)));
    let buttons = footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(close.clone()),
        action(label, Kind::Danger, theme::MEDIUM).on_press_maybe(ready),
    );
    let content = column![text(title).size(18).font(fonts::BOLD), quiet(words)];
    let content = content.push(typed).push(wrong).push(buttons);
    let content = card(content.spacing(14)).width(Fill);
    super::dialog::over(frost, container(content).width(440), Some(close))
}
