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

pub fn code<'a>(
    t: &'a Texts,
    recovery: &'a Recovery,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let s = &t.settings;
    let copy = send(RecoveryMessage::Copy);
    let copy = super::done::done(Icon::Copy, recovery.copied, t.friends.copy, theme::CONTROL, copy);
    let code = text(&recovery.code).size(18).font(fonts::BOLD).width(Fill);
    let code = container(row![code, copy].spacing(12).align_y(Center));
    let buttons = footer(
        action(s.code_later, Kind::Secondary, theme::MEDIUM).on_press(send(RecoveryMessage::Later)),
        action(s.code_keep, Kind::Primary, theme::MEDIUM).on_press(send(RecoveryMessage::Keep)),
    );
    let content = column![
        text(s.recovery).size(18).font(fonts::BOLD),
        quiet(s.recovery_text),
        code.padding([10, 12]).width(Fill).style(theme::inset),
        caption(s.recovery_note).style(theme::tinted(|c| c.warning)),
        buttons
    ];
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
