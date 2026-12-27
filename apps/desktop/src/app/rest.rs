//! Minimizado ou só no ícone, o programa devolve a memória da placa: quem joga precisa dela.

use std::time::Duration;

use iced::Task;

use super::{App, Message, Stage};
use crate::ui::screen;

/// Quem minimiza por um instante não espera nada na volta.
const PATIENCE: Duration = Duration::from_secs(20);
/// O que a placa ainda usava quando foi solto.
const SETTLE: Duration = Duration::from_secs(1);

impl App {
    pub(super) fn set_away(&mut self, away: bool) -> Task<Message> {
        if std::mem::replace(&mut self.away, away) == away {
            return Task::none();
        }
        self.away_turn = self.away_turn.wrapping_add(1);
        let turn = self.away_turn;
        if !away {
            return Task::none();
        }
        // Só dentro da tarefa: fora dela não há quem conte o tempo.
        Task::perform(async { tokio::time::sleep(PATIENCE).await }, move |()| Message::Rest(turn))
    }

    /// `turn`: a vez em que a janela saiu da vista. Se ela já voltou, não vale mais.
    pub(super) fn rest(&mut self, turn: u32) -> Task<Message> {
        if !self.away || self.away_turn != turn {
            return Task::none();
        }
        if let Stage::Call(call) = &self.stage {
            call.let_go();
        }
        screen::let_go();
        iced_winit::rescue::rest();
        Task::future(async {
            tokio::time::sleep(SETTLE).await;
            screen::settle();
        })
        .discard()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;

    #[test]
    fn only_who_stays_away_lets_the_card_go() {
        let mut app = app("Ana");
        let _ = app.set_away(true);
        let turn = app.away_turn;
        // Minimizar de novo sem ter voltado não recomeça a contagem.
        let _ = app.set_away(true);
        assert!(app.away && app.away_turn == turn);
        let _ = app.set_away(false);
        assert!(!app.away && app.away_turn != turn);
        let _ = app.set_away(true);
        // O aviso da primeira vez chega tarde.
        let _ = app.rest(turn);
        assert!(app.away_turn == turn + 2);
    }
}
