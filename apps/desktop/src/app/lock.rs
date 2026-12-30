//! O PIN de uma sala: criar com um, trocar durante a chamada, e digitar para entrar. Vale para todos,
//! inclusive para quem a criou.

use iced::Task;
use iced::widget::{Id, operation};
use nekoyobu_hub::is_pin;
use nekoyobu_network::{pin_fits, seal_pin};
use nekoyobu_session::MuteState;

use super::alerts::Topic;
use super::{App, Goal, Message, Stage};
use crate::ui::doors::PIN;

#[derive(Debug, Clone)]
pub enum LockMessage {
    /// O PIN de uma sala nova, ou o novo da sala em que estou.
    New(String),
    Save,
    Remove,
    /// O que se digita para entrar.
    Typed(String),
    Enter,
    Cancel,
}

/// Falta o PIN para entrar em uma sala.
pub struct Locked {
    /// Para onde ir com ele. `None` é a sala da tela de antes de entrar.
    goal: Option<Goal>,
    /// Como eu estava ao tentar entrar.
    mute: Option<MuteState>,
    pub name: String,
    pub typed: String,
    pub is_wrong: bool,
    is_focused: bool,
}

#[cfg(test)]
impl Locked {
    pub const fn shown(name: String, is_wrong: bool) -> Self {
        Self::new(None, name, is_wrong)
    }
}

impl Locked {
    pub(super) const fn new(goal: Option<Goal>, name: String, is_wrong: bool) -> Self {
        Self { goal, mute: None, name, typed: String::new(), is_wrong, is_focused: false }
    }
}

impl App {
    pub(super) fn lock(&mut self, message: LockMessage) -> Task<Message> {
        match message {
            LockMessage::New(pin) => self.new_pin = pin,
            LockMessage::Save => {
                let pin = std::mem::take(&mut self.new_pin);
                if is_pin(&pin)
                    && let Ok(sealed) = seal_pin(&pin)
                {
                    self.with_room(|room| room.lock(Some(sealed)));
                    self.news = Topic::Done.tell(self.t().profiles.pin_saved);
                }
            }
            LockMessage::Remove => {
                self.with_room(|room| room.lock(None));
                self.news = Topic::Done.tell(self.t().profiles.pin_removed);
            }
            LockMessage::Typed(pin) => {
                if let Some(locked) = &mut self.locked {
                    (locked.typed, locked.is_wrong) = (pin, false);
                }
            }
            LockMessage::Enter => {
                let Some(locked) = self.locked.take() else { return Task::none() };
                self.given_pin = locked.typed;
                if let Some(goal) = locked.goal {
                    self.kept_mute = locked.mute;
                    self.prepare(goal);
                }
                self.enter();
            }
            LockMessage::Cancel => self.locked = None,
        }
        Task::none()
    }

    /// Falta digitar o PIN, ou o que foi digitado não serve: pergunta, e devolve verdadeiro.
    pub(super) fn wants_pin(&mut self) -> bool {
        let Stage::Lobby(waiting) = &mut self.stage else { return false };
        let Goal::Reopen(key, about) = &*waiting.goal else { return false };
        let Some(sealed) = &about.pin else { return false };
        if pin_fits(sealed, &self.given_pin) {
            return false;
        }
        // Quem a criou pode ter trocado o PIN desde a última vez. Com alguém lá, é essa pessoa que
        // confere.
        if is_pin(&self.given_pin) && self.open_rooms.contains(&key.to_string()) {
            waiting.goal = std::sync::Arc::new(Goal::Join(key.invite.clone()));
            return false;
        }
        let name = about.name.clone();
        let is_wrong = !std::mem::take(&mut self.given_pin).is_empty();
        self.locked = Some(Locked::new(None, name, is_wrong));
        true
    }

    /// O anfitrião pediu o PIN, ou recusou o que mandei.
    pub(super) fn refused_pin(&mut self) {
        let mute = self.kept_mute.take();
        let Some(goal) = self.tried.take() else { return };
        let name = match &goal {
            Goal::Reopen(_, about) => about.name.clone(),
            Goal::Join(_) | Goal::Create => String::new(),
        };
        // A sala salva não sabe do PIN de agora: quem confere é quem está lá.
        let goal = match goal {
            Goal::Reopen(key, _) => Goal::Join(key.invite),
            goal => goal,
        };
        let is_wrong = self.sent_pin;
        self.locked = Some(Locked { mute, ..Locked::new(Some(goal), name, is_wrong) });
    }

    /// Com a pergunta na tela, dá para digitar sem clicar antes.
    pub(super) fn follow_lock(&mut self) -> Task<Message> {
        let is_ready = self.is_dialog_ready();
        match &mut self.locked {
            Some(locked) if is_ready && !locked.is_focused => {
                locked.is_focused = true;
                operation::focus(Id::new(PIN))
            }
            _ => Task::none(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, call, until};
    use super::super::*;
    use super::*;

    /// A sala que aparece com gente é vista logo de novo, para sumir quando esvazia. As outras esperam.
    #[test]
    fn an_open_room_is_looked_at_again_soon() {
        let mut ana = app("Ana");
        let room = |key: &str| SavedRoom { key: key.into(), ..SavedRoom::default() };
        ana.settings.rooms = vec![room("uma"), room("outra")];
        (ana.focused, ana.rooms_seen) = (true, Some(Instant::now()));
        let looks = |app: &mut App| app.follow_rooms().units() > 0;
        let ago = |seconds| Instant::now().checked_sub(Duration::from_secs(seconds)).unwrap();
        ana.open_seen = ago(200);
        assert!(!looks(&mut ana), "sem nenhuma aberta, nada a ver antes da hora");
        let _ = ana.update(Message::RoomsOpen(HashSet::from(["uma".to_owned()])));
        assert!(!looks(&mut ana));
        ana.open_seen = ago(11);
        assert!(looks(&mut ana) && !looks(&mut ana));
        // Cada vez mais espaçado, até um minuto.
        ana.open_seen = ago(11);
        assert!(!looks(&mut ana));
        for seconds in [21, 41, 61, 61] {
            ana.open_seen = ago(seconds);
            assert!(looks(&mut ana), "{seconds}");
        }
        ana.open_seen = ago(59);
        assert!(!looks(&mut ana));
        // Com o programa atrás de outra janela, ninguém pergunta.
        (ana.open_seen, ana.focused) = (ago(200), false);
        assert!(!looks(&mut ana));
        let _ = ana.update(Message::RoomsOpen(HashSet::new()));
        assert!(ana.open_rooms.is_empty() && ana.open_wait == OPEN_ROOMS[0]);
    }

    /// Ana cria com PIN. Leo entra pelo convite, sai, e os dois só voltam digitando.
    #[test]
    fn a_room_with_a_pin_asks_even_who_made_it() {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let type_pin = |app: &mut App, pin: &str| {
            let _ = app.update(Message::Lock(LockMessage::Typed(pin.into())));
            let _ = app.update(Message::Lock(LockMessage::Enter));
        };
        let _ = ana.update(Message::PrepareRoom);
        // Curto demais, a sala não abre: melhor que abrir sem o PIN que a pessoa quis.
        let _ = ana.update(Message::Lock(LockMessage::New("12".into())));
        let _ = ana.update(Message::Enter);
        assert!(matches!(ana.stage, Stage::Lobby(_)));
        let _ = ana.update(Message::Lock(LockMessage::New("4321".into())));
        let _ = ana.update(Message::Enter);
        assert!(ana.new_pin.is_empty());
        until([&mut ana, &mut leo], "convite", |ana, _| call(ana).snapshot.invite.is_some());
        let invite = call(&ana).snapshot.invite.clone().unwrap().to_string();
        let _ = leo.update(Message::Pasted(Some(invite)));
        let _ = leo.update(Message::PrepareJoin);
        let _ = leo.update(Message::Enter);
        // Quem se calou enquanto entrava continua mudo depois de digitar o PIN.
        let _ = leo.update(Message::ToggleMic);
        assert!(call(&leo).mute().chose_silence());
        until([&mut ana, &mut leo], "o pedido do PIN", |_, leo| leo.locked.is_some());
        assert!(!leo.locked.as_ref().unwrap().is_wrong && leo.notice.is_none());
        type_pin(&mut leo, "1234");
        until([&mut ana, &mut leo], "PIN errado", |_, leo| {
            leo.locked.as_ref().is_some_and(|it| it.is_wrong)
        });
        type_pin(&mut leo, "4321");
        let met = |app: &App| matches!(&app.stage, Stage::Call(call) if call.snapshot.people.iter().any(|it| it.connected));
        until([&mut ana, &mut leo], "juntos", |ana, leo| met(ana) && met(leo));
        assert!(call(&leo).mute().chose_silence() && !call(&ana).mute().chose_silence());
        until([&mut ana, &mut leo], "salva com o PIN", |ana, leo| {
            [ana, leo].iter().all(|it| it.settings.rooms.first().is_some_and(|it| it.pin.is_some()))
        });
        let _ = ana.update(Message::Leave);
        let _ = leo.update(Message::Leave);
        let key: RoomKey = ana.settings.rooms[0].key.parse().unwrap();
        until([&mut ana, &mut leo], "vazia", |ana, _| {
            is_open(&ana.servers, &key.invite.secret) == Some(false)
        });
        // Nem quem a criou abre sem ele, e desistir não deixa nada aberto.
        let reopen = |app: &mut App| {
            let _ = app.update(Message::Reopen(0));
            let _ = app.update(Message::Enter);
        };
        reopen(&mut ana);
        assert!(ana.locked.is_some() && !matches!(ana.stage, Stage::Call(_)));
        type_pin(&mut ana, "9999");
        assert!(ana.locked.as_ref().is_some_and(|it| it.is_wrong));
        let _ = ana.update(Message::Lock(LockMessage::Cancel));
        assert!(ana.locked.is_none() && !matches!(ana.stage, Stage::Call(_)));
        let _ = ana.update(Message::Back);
        reopen(&mut ana);
        type_pin(&mut ana, "4321");
        until(
            [&mut ana, &mut leo],
            "aberta de novo",
            |ana, _| matches!(&ana.stage, Stage::Call(call) if call.snapshot.is_host && call.snapshot.pin.is_some()),
        );
        // Trocado enquanto Leo está fora: vale o novo.
        let _ = ana.update(Message::Lock(LockMessage::New("5678".into())));
        let _ = ana.update(Message::Lock(LockMessage::Save));
        until([&mut ana, &mut leo], "no ar", |ana, _| {
            call(ana).snapshot.reach == nekoyobu_network::Reach::Meeting
        });
        leo.open_rooms.insert(leo.settings.rooms[0].key.clone());
        reopen(&mut leo);
        type_pin(&mut leo, "5678");
        until([&mut ana, &mut leo], "com o novo", |ana, leo| met(ana) && met(leo));
        // Sem PIN, volta a ser como as outras.
        let _ = ana.update(Message::Lock(LockMessage::Remove));
        until([&mut ana, &mut leo], "sem PIN", |ana, leo| {
            [ana, leo].iter().all(|it| it.settings.rooms[0].pin.is_none())
        });
    }
}
