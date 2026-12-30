//! O que se diz antes de uma ligação direta, e antes de confiar em alguém: a outra pessoa pode ver o IP.

use iced::Task;

use nekoyobu_network::PublicKey;

use super::{App, Goal, Message, Stage};

/// À espera da resposta. Depois do sim, o pedido é feito outra vez.
pub struct Caution {
    again: Box<Message>,
    /// Não avisar mais.
    pub never: bool,
    /// Em quem se vai confiar. `None` é uma ligação que vai começar.
    pub trusts: Option<String>,
}

impl App {
    /// Ainda falta avisar? Então pergunta, e o pedido espera.
    pub(super) fn cautions(&mut self, is_direct: bool, again: Message) -> bool {
        let is_needed = is_direct && self.settings.interface.warn_direct && !self.is_warned;
        if is_needed {
            self.caution = Some(Caution { again: Box::new(again), never: false, trusts: None });
        }
        is_needed
    }

    /// Confiando um no outro, os dois passam a se ligar direto. Diz isso todas as vezes.
    pub(super) fn cautions_trust(&mut self, key: PublicKey) -> bool {
        if !self.is_warned {
            let name = self.known_name(key).unwrap_or_default();
            let again = Box::new(Message::Checked(key, true));
            self.caution = Some(Caution { again, never: false, trusts: Some(name) });
        }
        !self.is_warned
    }

    /// Nesta sala os computadores se ligam um ao outro. Em uma aberta pela VPS de alguém, não.
    fn is_goal_direct(&self, goal: &Goal) -> bool {
        match goal {
            Goal::Join(invite) => invite.lent.is_none(),
            Goal::Reopen(key, _) => key.invite.lent.is_none(),
            Goal::Create => !self.lends_now(),
        }
    }

    /// A sala que está para abrir pede o aviso.
    pub(super) fn cautions_lobby(&mut self) -> bool {
        let Stage::Lobby(waiting) = &self.stage else { return false };
        let is_direct = self.is_goal_direct(&waiting.goal);
        self.cautions(is_direct, Message::Enter)
    }

    /// Os canais de voz deste servidor ligam as pessoas direto: ele fica no computador de alguém.
    pub(super) fn cautions_voice(&mut self, index: usize, again: Message) -> bool {
        let is_in = self.voice_place().is_some_and(|(at, _)| at == index);
        let live = self.hubs.lives.get(index);
        let is_direct = live.is_some_and(|live| !super::voice::is_hidden(&live.state));
        // Quem já está em um canal dele já aceitou.
        self.cautions(is_direct && !is_in, again)
    }

    /// Esc, ou fora do quadro. Falso se não havia nenhum.
    pub(super) fn drop_caution(&mut self) -> bool {
        let had = self.caution.is_some();
        drop(self.answer_caution(false));
        had
    }

    pub(super) fn answer_caution(&mut self, yes: bool) -> Task<Message> {
        let Some(caution) = self.caution.take() else { return Task::none() };
        if !yes {
            // Quem pula a tela de antes não a pediu.
            let is_call = caution.trusts.is_none();
            if is_call
                && self.settings.interface.skip_lobby
                && matches!(self.stage, Stage::Lobby(_))
            {
                self.stage = Stage::Home;
            }
            return Task::none();
        }
        if caution.never {
            self.settings.interface.warn_direct = false;
            self.persist();
        }
        self.is_warned = true;
        let task = self.update(*caution.again);
        self.is_warned = false;
        task
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;

    #[test]
    fn a_direct_call_says_so_before_it_starts() {
        let mut app = app("Ana");
        app.settings.interface.warn_direct = true;
        let is_in = |app: &App| matches!(app.stage, Stage::Call(_));
        let say = |app: &mut App, message| drop(app.handle(message));
        say(&mut app, Message::PrepareRoom);
        say(&mut app, Message::Enter);
        assert!(app.caution.is_some() && !is_in(&app));
        // Desistir deixa tudo como estava, e a próxima vez avisa de novo.
        say(&mut app, Message::Caution(false));
        assert!(app.caution.is_none() && matches!(app.stage, Stage::Lobby(_)));
        say(&mut app, Message::Enter);
        say(&mut app, Message::Caution(true));
        assert!(app.caution.is_none() && is_in(&app));
        say(&mut app, Message::Leave);
        // Sem a tela de antes, ela também não fica para trás. Esc desiste.
        app.settings.interface.skip_lobby = true;
        app.focused = true;
        say(&mut app, Message::PrepareRoom);
        assert!(app.caution.is_some() && !is_in(&app));
        say(&mut app, Message::Escape);
        assert!(app.caution.is_none() && matches!(app.stage, Stage::Home));
        // E “não mostrar novamente”.
        say(&mut app, Message::PrepareRoom);
        say(&mut app, Message::NeverCaution(true));
        say(&mut app, Message::Caution(true));
        assert!(is_in(&app) && !app.settings.interface.warn_direct);
        say(&mut app, Message::Leave);
        say(&mut app, Message::PrepareRoom);
        assert!(app.caution.is_none() && is_in(&app));
    }
}
