//! As regras de um servidor, e as punições: as que dou e as que recebo.

use iced::Task;
use iced::widget::text_editor;
use nekoyobu_hub::{Ask, Order, Penalty, Sentence};
use nekoyobu_network::PublicKey;

use super::hubs::{HubDialog, HubMessage, HubPage};
use super::{App, Message};

#[derive(Debug, Clone)]
pub enum JusticeMessage {
    Penalty(Penalty),
    Hours(Option<u32>),
    Reason(String),
    /// Pune esta pessoa, neste servidor da lista.
    Punish(usize, PublicKey),
    Pardon(usize, PublicKey),
    /// Li o que recebi.
    Read,
    Write(text_editor::Action),
    /// Por quantos dias quem chega não manda links nem arquivos.
    Fresh(u32),
    Save,
    /// Aceito as regras do servidor à vista.
    Accept,
    /// A administração aceita quem chega, por estas horas.
    ApprovalFor(u32),
}

/// O que se escolhe nos quadros, e o que ainda não li.
pub struct Justice {
    pub penalty: Penalty,
    pub hours: Option<u32>,
    pub reason: String,
    /// O servidor, e o que aconteceu nele.
    pub unread: Vec<(String, Sentence)>,
    pub text: text_editor::Content,
    pub fresh: u32,
}

impl Default for Justice {
    fn default() -> Self {
        Self {
            penalty: Penalty::Warn,
            hours: Some(24),
            reason: String::new(),
            unread: Vec::new(),
            text: text_editor::Content::new(),
            fresh: 0,
        }
    }
}

/// Prazos de uma punição, em horas. `None` vale até alguém mudar de ideia.
pub const TERMS: [Option<u32>; 5] = [Some(1), Some(24), Some(7 * 24), Some(30 * 24), None];
/// Dias em que quem chegou não manda links nem arquivos.
pub const FRESH: [u32; 5] = [0, 1, 3, 7, 14];

impl App {
    pub(super) fn justice(&mut self, message: JusticeMessage) -> Task<Message> {
        let index = self.shown();
        let ask = |app: &Self, index: Option<usize>, ask| {
            if let Some(live) = index.and_then(|index| app.hubs.lives.get(index)) {
                live.ask(ask);
            }
        };
        let mine = &mut self.hubs.justice;
        match message {
            JusticeMessage::Penalty(penalty) => mine.penalty = penalty,
            JusticeMessage::Hours(hours) => mine.hours = hours,
            JusticeMessage::Reason(reason) => {
                mine.reason = reason.chars().take(Sentence::LONGEST_REASON).collect();
            }
            JusticeMessage::Punish(index, key) => {
                let hours = mine.hours.filter(|_| mine.penalty.has_term());
                let (penalty, reason) = (mine.penalty, mine.reason.clone());
                ask(self, Some(index), Ask::Punish { key, penalty, hours, reason, erase: false });
                return self.hub(HubMessage::Open(None));
            }
            JusticeMessage::Pardon(index, key) => ask(self, Some(index), Ask::Pardon(key)),
            JusticeMessage::Read => {
                if !mine.unread.is_empty() {
                    mine.unread.remove(0);
                }
            }
            JusticeMessage::Write(action) => {
                let is_full = action.is_edit() && mine.text.text().chars().count() > Order::LONGEST;
                let removes = matches!(
                    action,
                    text_editor::Action::Edit(
                        text_editor::Edit::Backspace | text_editor::Edit::Delete
                    )
                );
                if !is_full || removes {
                    mine.text.perform(action);
                }
            }
            JusticeMessage::Fresh(days) => mine.fresh = days,
            JusticeMessage::Save => {
                let text: String = mine.text.text().chars().take(Order::LONGEST).collect();
                let fresh = mine.fresh;
                ask(self, index, Ask::Order { text: text.trim().to_owned(), fresh });
                return self.hub(HubMessage::Open(None));
            }
            JusticeMessage::Accept => ask(self, index, Ask::Accept),
            JusticeMessage::ApprovalFor(hours) => ask(self, index, Ask::ApprovalFor(hours)),
        }
        Task::none()
    }

    /// O servidor à vista tem regras que ainda não aceitei.
    pub(super) fn unagreed(&self) -> Option<(usize, &Order)> {
        let Some(HubPage::Talk(index)) = self.hubs.page.filter(|_| self.is_hub_shown()) else {
            return None;
        };
        let live = self.hubs.lives.get(index)?;
        let is_open = live.state.phase == nekoyobu_hub::Phase::Open;
        let order = live.state.order.as_ref().filter(|_| is_open)?;
        (!order.agreed && !order.text.is_empty()).then_some((index, order))
    }
}

/// Ao abrir um quadro, ele começa do que vale agora.
pub(super) fn open(app: &mut App, dialog: Option<HubDialog>) {
    match dialog {
        Some(HubDialog::Punish(..)) => {
            let unread = std::mem::take(&mut app.hubs.justice.unread);
            app.hubs.justice = Justice { unread, ..Justice::default() };
        }
        Some(HubDialog::Order) => {
            let live = app.shown().and_then(|index| app.hubs.lives.get(index));
            let order = live.and_then(|live| live.state.order.clone()).unwrap_or_default();
            app.hubs.justice.text = text_editor::Content::with_text(&order.text);
            app.hubs.justice.fresh = order.fresh;
        }
        _ => {}
    }
}
