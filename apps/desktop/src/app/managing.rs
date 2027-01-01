//! O que está à vista em Gerenciar, e um canal enquanto se muda, antes de salvar.

use std::collections::HashMap;

use iced::Task;
use iced::widget::text_editor;
use nekoyobu_hub::{Access, Ask, Channel, Phase, Power, Rest, Role, Shout, Sign};
use nekoyobu_network::PublicKey;

use super::hubs::{HubDialog, HubMessage, Live};
use super::{App, Message};

/// Cada parte de Gerenciar.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Section {
    Overview,
    Megaphone,
    Channels,
    Bots,
    Sounds,
    #[default]
    Members,
    Grades,
    Entry,
    Rules,
    /// Só enquanto há alguma.
    Reports,
    /// Só enquanto há alguém.
    Banned,
    Safety,
}

/// Que canais se veem na lista deles.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Rooms {
    #[default]
    Texts,
    Voices,
    Categories,
}

/// Que pessoas se veem na lista de membros, pelo que fazem no servidor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Duty {
    #[default]
    All,
    Staff,
    Members,
    Bots,
}

/// E por como aparecem.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Presence {
    #[default]
    All,
    Online,
    Away,
    Busy,
    Offline,
}

/// Um canal como vai ficar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Plan {
    Text(Channel),
    Voice {
        id: i64,
        name: String,
        access: Access,
        /// Se é o de quem está ausente, depois de quantos minutos.
        rest: Option<u32>,
    },
}

impl Plan {
    pub fn name(&self) -> &str {
        match self {
            Self::Text(channel) => &channel.name,
            Self::Voice { name, .. } => name,
        }
    }

    pub fn named(&self, name: String) -> Self {
        match self.clone() {
            Self::Text(channel) => Self::Text(Channel { name, ..channel }),
            Self::Voice { id, access, rest, .. } => Self::Voice { id, name, access, rest },
        }
    }
}

#[derive(Default)]
pub struct Managing {
    /// A última parte aberta de cada servidor, pela chave dele.
    sections: HashMap<String, Section>,
    pub seek: String,
    pub rooms: Rooms,
    pub duty: Duty,
    pub presence: Presence,
    pub plan: Option<Plan>,
    /// O aviso que se escreve para o megafone.
    pub shout: text_editor::Content,
    /// Por quantos segundos ele fica. `None`: até alguém o tirar.
    pub shout_time: Option<u32>,
}

impl Managing {
    pub fn section(&self, server: &str) -> Section {
        self.sections.get(server).copied().unwrap_or_default()
    }

    pub fn open(&mut self, server: &str, section: Section) {
        self.sections.insert(server.to_owned(), section);
        self.clear();
    }

    /// O que se procura não vale para outra lista.
    pub fn clear(&mut self) {
        self.seek.clear();
        (self.duty, self.presence) = Default::default();
    }
}

#[derive(Debug, Clone)]
pub enum ManageMessage {
    Section(Section),
    Rooms(Rooms),
    Seek(String),
    Duty(Duty),
    Presence(Presence),
    Plan(Plan),
    /// O canal passa a ser como está escolhido.
    Save,
    /// O que se escreve para o megafone, publicá-lo e tirá-lo.
    Shout(text_editor::Action),
    ShoutTime(Option<u32>),
    Cry,
    Hush,
}

impl Live {
    pub fn room_name(&self, of: Sign) -> Option<String> {
        match of {
            Sign::Server => None,
            Sign::Text(id) => Some(self.state.channels.iter().find(|it| it.id == id)?.name.clone()),
            Sign::Voice(id) => Some(self.state.voices.iter().find(|it| it.id == id)?.name.clone()),
        }
    }

    /// Quem vê este canal, quando são só alguns, e se ele tem PIN.
    pub fn door(&self, of: Sign) -> (Option<&Vec<PublicKey>>, Option<bool>) {
        let text = |id| self.state.channels.iter().find(|it| it.id == id);
        let voice = |id| self.state.voices.iter().find(|it| it.id == id);
        match of {
            Sign::Server => (None, None),
            Sign::Text(id) => text(id).map_or((None, None), |it| (it.circle.as_ref(), it.locked)),
            Sign::Voice(id) => voice(id).map_or((None, None), |it| (it.circle.as_ref(), it.locked)),
        }
    }

    /// Este canal como está agora.
    pub fn plan(&self, of: Sign) -> Option<Plan> {
        match of {
            Sign::Server => None,
            Sign::Text(id) => {
                self.state.channels.iter().find(|it| it.id == id).cloned().map(Plan::Text)
            }
            Sign::Voice(id) => {
                let voice = self.state.voices.iter().find(|it| it.id == id)?;
                let access = voice.access.clone().unwrap_or_default();
                let rest = self.state.rest.filter(|rest| rest.voice == id).map(|it| it.minutes);
                Some(Plan::Voice { id, name: voice.name.clone(), access, rest })
            }
        }
    }
}

impl App {
    /// O que se apagou não é contado a ninguém: pergunta de novo quanto se usou.
    pub(super) fn refresh_space(&self, index: usize) {
        let live = &self.hubs.lives[index];
        let space = live.state.rules.as_ref().and_then(|it| it.space);
        if space.is_some_and(|it| it.most.is_some()) {
            live.ask(nekoyobu_hub::Ask::Space(None));
        }
    }

    pub(super) fn manage(&mut self, message: ManageMessage) -> Task<Message> {
        let Some(index) = self.shown() else { return Task::none() };
        let managing = &mut self.hubs.managing;
        match message {
            ManageMessage::Section(section) => {
                managing.open(&self.settings.servers[index].key, section);
                (self.hubs.dropping, self.hubs.dropping_voice) = (None, None);
                if section == Section::Overview {
                    self.refresh_space(index);
                }
            }
            ManageMessage::Rooms(rooms) => {
                managing.rooms = rooms;
                managing.seek.clear();
            }
            ManageMessage::Seek(text) => managing.seek = text,
            ManageMessage::Duty(duty) => managing.duty = duty,
            ManageMessage::Presence(presence) => managing.presence = presence,
            ManageMessage::Shout(action) => {
                managing.shout.perform(action);
                // O que passa do limite não entra, venha de onde vier.
                let written = managing.shout.text();
                if written.trim().chars().count() > Shout::MOST {
                    let fits: String = written.trim_start().chars().take(Shout::MOST).collect();
                    managing.shout = text_editor::Content::with_text(&fits);
                    managing
                        .shout
                        .perform(text_editor::Action::Move(text_editor::Motion::DocumentEnd));
                }
            }
            ManageMessage::Cry => {
                let seconds = managing.shout_time;
                let text = std::mem::take(&mut managing.shout).text();
                self.hubs.lives[index].ask(Ask::Shout { text: Some(text), seconds });
            }
            ManageMessage::Hush => {
                self.hubs.lives[index].ask(Ask::Shout { text: None, seconds: None })
            }
            ManageMessage::ShoutTime(time) => managing.shout_time = time,
            ManageMessage::Plan(plan) => managing.plan = Some(plan),
            ManageMessage::Save => {
                if let Some(plan) = managing.plan.take() {
                    self.carry_out(index, plan);
                }
                return self.hub(HubMessage::Open(None));
            }
        }
        Task::none()
    }

    /// Pede só o que mudou. O resto do canal pode ter mudado enquanto se escolhia, e fica como está.
    fn carry_out(&self, index: usize, plan: Plan) {
        let Some(live) = self.hubs.lives.get(index) else { return };
        let plan = plan.named(plan.name().trim().to_owned());
        match plan {
            Plan::Text(plan) => {
                let Some(Plan::Text(now)) = live.plan(Sign::Text(plan.id)) else { return };
                let Channel { name, keep_days, slow, mode, access, .. } = plan;
                let next = Channel { name, keep_days, slow, mode, access, ..now.clone() };
                if next != now {
                    live.ask(Ask::ChangeChannel(next));
                }
            }
            Plan::Voice { id, name, access, rest } => {
                let now = live.plan(Sign::Voice(id));
                let Some(Plan::Voice { name: before, access: old, rest: was, .. }) = now else {
                    return;
                };
                if (&name, &access) != (&before, &old) {
                    live.ask(Ask::ChangeVoice { id, name, access });
                }
                if rest != was {
                    let rest = rest.map(|minutes| Rest { voice: id, minutes });
                    live.ask(Ask::Rest(rest));
                }
            }
        }
    }

    /// O que se mudava some quando deixo de poder mudar, ou quando não existe mais.
    pub(super) fn drop_stale_dialog(&mut self) {
        let Some(live) = self.shown().and_then(|index| self.hubs.lives.get(index)) else { return };
        let me = self.identity.as_ref().map(|identity| identity.key());
        let state = &live.state;
        let is_open = state.phase == Phase::Open;
        let is_admin = is_open && state.role >= Role::Admin;
        let can = |power| is_open && state.can(me, power);
        let has = |key| state.members.iter().any(|it| it.key == key);
        let still = match self.hubs.dialog {
            Some(HubDialog::Room(of)) => can(Power::Channels) && live.plan(of).is_some(),
            Some(HubDialog::NewRoom) => can(Power::Channels),
            Some(HubDialog::Category(id)) => {
                can(Power::Channels) && state.categories.iter().any(|it| it.id == id)
            }
            Some(HubDialog::Grade(id)) => is_admin && state.grades.iter().any(|it| it.id == id),
            Some(HubDialog::NewGrade) => is_admin,
            Some(HubDialog::Unguard(key)) => is_admin && has(key),
            Some(HubDialog::Give(key)) => is_open && state.role == Role::Owner && has(key),
            _ => true,
        };
        if !still {
            self.hubs.dialog = None;
        }
    }
}
