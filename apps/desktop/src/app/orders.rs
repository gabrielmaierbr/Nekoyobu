//! Os comandos que cuidam de um servidor, escritos na conversa. Ver [`nekoyobu_core::orders`].

use nekoyobu_core::orders::{Act, Scene, read};
use nekoyobu_hub::Ask;
use nekoyobu_network::PublicKey;

use super::App;
use super::alerts::Topic;
use super::hubs::HubDialog;

impl App {
    /// Obedece ao que foi escrito. Falso, se era só uma mensagem. O que não deu continua no campo.
    pub(super) fn obeys(&mut self, index: usize, channel: i64, text: &str) -> bool {
        let Some(me) = self.my_key().map(|key| key.public()) else { return false };
        let live = &mut self.hubs.lives[index];
        let answers = live.replying.as_ref().filter(|it| it.channel == channel).map(|it| it.id);
        let scene = Scene { state: &live.state, me, channel, answers };
        let Some(read) = read(text, scene, self.language) else { return false };
        let wrong = match read {
            Ok(act) => {
                self.talk.chat.draft.clear();
                self.news = None;
                match act {
                    Act::Do(ask) => {
                        if matches!(ask, Ask::Pin { .. }) {
                            live.replying = None;
                        }
                        live.ask(ask);
                    }
                    Act::Sure(ask, key) => {
                        self.hubs.order = Some(ask);
                        self.hubs.dialog = Some(HubDialog::Wipe(index, key));
                    }
                    Act::Show(key, only) => {
                        live.ask(Ask::About(key));
                        self.hubs.dialog = Some(HubDialog::About(index, key, only));
                    }
                }
                return true;
            }
            Err(wrong) => wrong,
        };
        self.news = Topic::Trouble.tell(wrong.words(&self.language.texts().orders));
        true
    }

    /// Confirmado no quadro.
    pub(super) fn wipe(&mut self, index: usize, key: PublicKey) {
        self.hubs.dialog = None;
        let order = self.hubs.order.take();
        let is_it = |ask: &Ask| matches!(ask, Ask::Punish { key: it, .. } if *it == key);
        if let Some((ask, live)) = order.filter(is_it).zip(self.hubs.lives.get(index)) {
            live.ask(ask);
        }
    }
}
