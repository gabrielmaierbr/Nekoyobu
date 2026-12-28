//! O código de recuperação sendo digitado: para trazer um perfil de volta, ou para ligar a cópia dele.

use iced::widget::image::Handle;
use iced::widget::{Id, column, container, text};
use iced::{Element, Fill};
use nekoyobu_i18n::Texts;

use super::fonts;
use super::theme::{self, Kind};
use super::widgets::{action, caption, card, footer, input, quiet};
use crate::app::{Message, VaultForm, VaultMessage, VaultTrouble};

pub const FIELD: &str = "codigo-do-cofre";

const fn send(message: VaultMessage) -> Message {
    Message::Vault(message)
}

pub fn form<'a>(t: &'a Texts, form: &'a VaultForm, frost: Option<&Handle>) -> Element<'a, Message> {
    let v = &t.vault;
    let (title, words, label) = if form.is_rescue {
        (v.rescue, v.rescue_text, if form.is_busy { v.busy } else { v.rescue_go })
    } else {
        (v.title, v.turn_text, v.turn_on)
    };
    let ready = (!form.is_busy && !form.code.trim().is_empty()).then(|| send(VaultMessage::Enter));
    let typed = input(t.settings.recovery, &form.code, |code| send(VaultMessage::Code(code)))
        .id(Id::new(FIELD))
        .on_submit_maybe(ready.clone());
    let trouble = form.trouble.map(|it| {
        let words = match it {
            VaultTrouble::Wrong => v.wrong,
            VaultTrouble::Nothing => v.nothing,
            VaultTrouble::Offline => v.offline,
        };
        caption(words).style(theme::tinted(|c| c.danger))
    });
    let close = send(VaultMessage::Close);
    let buttons = footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(close.clone()),
        action(label, Kind::Primary, theme::MEDIUM).on_press_maybe(ready),
    );
    let fields = column![typed].push(trouble).spacing(8);
    let content = column![text(title).size(18).font(fonts::BOLD), quiet(words), fields, buttons];
    let content = card(content.spacing(14)).width(Fill);
    super::dialog::over(frost, container(content).width(440), Some(close))
}
