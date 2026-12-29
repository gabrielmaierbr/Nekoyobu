//! O que pode ser impróprio para menores: quem administra marca, e cada um confirma uma vez que pode ver.

use iced::Task;
use nekoyobu_hub::{Ask, Sign};
use nekoyobu_storage::SavedServer;

use super::{App, HubDialog, HubMessage, Message};
use crate::app::hubs::Live;

#[derive(Debug, Clone, Copy)]
pub enum AdultMessage {
    /// Marca, ou tira a marca, no servidor à vista.
    Mark(Sign, bool),
    /// Posso ver isto, neste servidor da lista. Com um canal de voz, entra nele.
    Confirm(usize, Sign, Option<i64>),
    /// Prefiro não ver: volta de onde vim.
    Back,
}

/// Como a confirmação fica salva.
fn name(of: Sign) -> String {
    match of {
        Sign::Server => SavedServer::WHOLE.to_owned(),
        Sign::Text(id) => format!("t{id}"),
        Sign::Voice(id) => format!("v{id}"),
    }
}

/// O que ainda falta confirmar para ver isto: o servidor inteiro, se a marca é dele, ou só o canal.
pub fn missing(saved: &SavedServer, live: &Live, of: Sign) -> Option<Sign> {
    let rules = live.state.rules.as_ref()?;
    let whole = rules.adult.as_ref()?.contains(&Sign::Server).then_some(Sign::Server);
    let needed = whole.or_else(|| rules.is_adult(of).then_some(of))?;
    // Quem confirmou o servidor não confirma cada canal.
    let has = |of| saved.adult.contains(&name(of));
    (!has(needed) && !has(Sign::Server)).then_some(needed)
}

impl App {
    /// Antes de entrar em um canal de voz. Falso se não há o que confirmar.
    pub(super) fn asks_age(&mut self, index: usize, voice: i64) -> bool {
        let known = self.settings.servers.get(index).zip(self.hubs.lives.get(index));
        let needs = known.and_then(|(saved, live)| missing(saved, live, Sign::Voice(voice)));
        if let Some(needed) = needs {
            self.hubs.dialog = Some(HubDialog::Adult(index, needed, voice));
        }
        needs.is_some()
    }

    /// O aviso está no lugar da conversa aberta.
    pub(super) fn is_age_asked(&self) -> bool {
        let Some(super::HubPage::Talk(index)) = self.hubs.page else { return false };
        let known = self.settings.servers.get(index).zip(self.hubs.lives.get(index));
        known.is_some_and(|(saved, live)| {
            let channel = live.channel.filter(|_| live.state.found.is_none());
            channel.is_some_and(|id| missing(saved, live, Sign::Text(id)).is_some())
        })
    }

    /// Ao último lugar que não pede o mesmo, ou ao início.
    pub(super) fn leave_adult(&mut self) -> Task<Message> {
        for place in self.trail.steps() {
            let task = self.travel(place);
            if !self.is_age_asked() {
                return task;
            }
        }
        self.hub(HubMessage::Go(None))
    }

    fn confirm_adult(&mut self, index: usize, of: Sign) {
        let Some(saved) = self.settings.servers.get_mut(index) else { return };
        if !saved.adult.contains(&name(of)) {
            saved.adult.push(name(of));
            self.persist();
        }
    }

    pub(super) fn adult(&mut self, message: AdultMessage) -> Task<Message> {
        match message {
            AdultMessage::Mark(of, on) => {
                let Some(index) = self.shown() else { return Task::none() };
                if on {
                    // Quem marca sabe o que há ali.
                    self.confirm_adult(index, of);
                }
                self.hubs.lives[index].ask(Ask::Adult { of, on });
            }
            AdultMessage::Back => return self.leave_adult(),
            AdultMessage::Confirm(index, of, voice) => {
                self.confirm_adult(index, of);
                if let Some(voice) = voice {
                    self.hubs.dialog = None;
                    return self.hub(HubMessage::JoinVoice(index, voice));
                }
            }
        }
        Task::none()
    }
}
