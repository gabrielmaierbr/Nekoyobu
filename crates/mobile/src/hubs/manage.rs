//! Gerenciar um servidor pelo celular: o que se vê na tela dele, e o que se pede. O que cada um pode é a
//! mesma regra do computador, e o servidor confere de novo.

use nekoyobu_hub::{
    Access, Ask, Ceiling, Grade, Member, Penalty, Phase, Power, Role, Rules, Shout, Sign,
};
use nekoyobu_network::{PublicKey, clean_name, clean_text};
use nekoyobu_storage::SavedServer;
use serde::{Deserialize, Serialize};

use super::{Hub, Hubs};
use crate::Trouble;
use crate::account::Account;
use crate::pictures::Pictures;

/// O que se faz em Gerenciar.
#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "deed", rename_all = "snake_case")]
pub enum Deed {
    /// Aceita ou recusa quem espera.
    Admit {
        key: String,
        yes: bool,
    },
    /// Dá a administração, ou tira. Só o dono.
    Raise {
        key: String,
        on: bool,
    },
    /// Os cargos da pessoa passam a ser estes.
    Grant {
        key: String,
        grades: Vec<i64>,
    },
    /// Leva a outro canal de voz.
    Carry {
        key: String,
        channel: i64,
    },
    /// Ninguém a ouve em nenhum canal, ou volta a ouvir.
    Hush {
        key: String,
        on: bool,
    },
    /// Tira do canal de voz.
    Expel {
        key: String,
    },
    Punish {
        key: String,
        penalty: Penalty,
        #[serde(default)]
        hours: Option<u32>,
        #[serde(default)]
        reason: String,
    },
    /// Acaba com o castigo.
    Pardon {
        key: String,
    },
    /// Pode voltar.
    Unban {
        key: String,
    },
    NewGrade {
        name: String,
    },
    ChangeGrade {
        id: i64,
        name: String,
        color: u8,
        powers: Vec<Power>,
    },
    DropGrade {
        id: i64,
    },
    Invite {
        #[serde(default)]
        hours: Option<u32>,
        #[serde(default)]
        uses: Option<u32>,
        #[serde(default)]
        grade: Option<i64>,
    },
    DropInvite {
        code: String,
    },
    /// Os membros podem abrir salas de voz.
    Rooms {
        on: bool,
    },
    /// Quem vê o que é +18. Vazio, quem confirmar a idade.
    AdultFor {
        grades: Vec<i64>,
    },
    /// Quantas pessoas novas de uma mesma rede entram direto por dia. Zero, sem limite.
    Arrivals {
        most: u32,
    },
    /// Contas com menos dias que isto esperam alguém as aceitar.
    Age {
        days: u32,
    },
    /// Quanto do espaço cabe a uma pessoa, em porcento.
    Share {
        percent: u32,
    },
    /// É o servidor que faz as prévias dos links.
    Previews {
        on: bool,
    },
    /// Até onde vão as telas. Zeros, sem limite.
    Screens {
        height: u32,
        fps: u32,
    },
    /// Quem chega precisa ser aceito.
    Approval {
        on: bool,
    },
    NewChannel {
        name: String,
        is_text: bool,
    },
    RenameChannel {
        id: i64,
        is_text: bool,
        name: String,
    },
    DropChannel {
        id: i64,
        is_text: bool,
    },
    /// As regras. Vazio, não há.
    Rules {
        text: String,
    },
    /// Põe um aviso no megafone. Sem `seconds`, fica até alguém o tirar.
    Shout {
        text: String,
        #[serde(default)]
        seconds: Option<u32>,
    },
    HushShout,
    CloseReport {
        id: i64,
    },
    RenameServer {
        name: String,
    },
}

/// Alguém, na lista de membros ou à porta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Human {
    pub key: String,
    pub name: String,
    pub face: Option<String>,
    pub role: &'static str,
    pub is_me: bool,
    pub is_bot: bool,
    pub is_online: bool,
    pub grades: Vec<i64>,
    /// Estou acima dela, e cuido das pessoas.
    pub can_rule: bool,
    /// Posso mudar os cargos dela.
    pub can_grant: bool,
    /// Posso dar ou tirar a administração.
    pub can_raise: bool,
    /// De castigo.
    pub is_punished: bool,
    /// Ninguém a ouve em nenhum canal.
    pub is_hushed: bool,
    /// O canal de voz em que está, e aonde posso levá-la.
    pub voice: Option<String>,
    pub ways: Vec<Way>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Way {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Badge {
    pub id: i64,
    pub name: String,
    pub color: u8,
    pub powers: Vec<Power>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pass {
    pub code: String,
    /// O endereço com ele, para mandar a alguém.
    pub link: String,
    pub by: String,
    /// Em segundos desde 1970.
    pub until: Option<u64>,
    pub left: Option<u32>,
    pub grade: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Spot {
    pub id: i64,
    pub is_text: bool,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Complaint {
    pub id: i64,
    /// Em segundos desde 1970.
    pub at: u64,
    pub by: String,
    pub about: String,
    pub place: String,
    pub text: String,
    pub reason: String,
}

/// Tudo o que a tela de Gerenciar mostra. O que não me cabe vem vazio, e o que o servidor não tem, `None`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Desk {
    pub name: String,
    pub image: Option<String>,
    pub can_people: bool,
    pub can_channels: bool,
    pub is_admin: bool,
    pub waiting: Vec<Human>,
    pub members: Vec<Human>,
    pub grades: Vec<Badge>,
    pub banned: Vec<Human>,
    pub invites: Vec<Pass>,
    pub has_invites: bool,
    pub approval: Option<bool>,
    pub channels: Vec<Spot>,
    /// Se os membros podem abrir salas de voz. `None` se não cabe a mim, ou se o servidor não as conhece.
    pub rooms: Option<bool>,
    /// O que o servidor confere por si. `None` se não cabe a mim, ou não vale nele.
    pub adult_for: Option<Vec<i64>>,
    pub arrivals: Option<u32>,
    pub age: Option<u32>,
    pub share: Option<u32>,
    pub previews: Option<bool>,
    pub screens: Option<Ceiling>,
    /// O que dá para escolher nas telas.
    pub ceilings: Vec<Ceiling>,
    pub rules: Option<String>,
    pub shout: Option<String>,
    pub has_megaphone: bool,
    pub reports: Vec<Complaint>,
    pub trouble: Option<Trouble>,
}

fn has_power(hub: &Hub, member: &Member) -> bool {
    let has = |grade: &Grade| member.grades.contains(&grade.id) && !grade.powers.is_empty();
    hub.state.grades.iter().any(has)
}

impl Hub {
    /// Se cuido das pessoas daqui, e estou acima desta.
    fn can_rule(&self, me: PublicKey, member: &Member) -> bool {
        let role = self.state.role;
        let is_below = if role >= Role::Admin {
            member.role < role
        } else {
            member.role == Role::Member && !has_power(self, member)
        };
        self.state.can(Some(me), Power::People) && is_below && member.key != me
    }

    /// Há algo em Gerenciar para mim.
    pub(super) fn can_manage(&self, me: PublicKey) -> bool {
        self.state.phase == Phase::Open
            && Power::ALL.into_iter().any(|power| self.state.can(Some(me), power))
    }

    fn human(&self, me: PublicKey, member: &Member, pictures: &Pictures) -> Human {
        let state = &self.state;
        let here = state.voices.iter().find(|voice| voice.people.contains(&member.key));
        let can_rule = self.can_rule(me, member);
        let fits = |voice: &&nekoyobu_hub::VoiceChannel| {
            voice.allowed.is_empty() || voice.allowed.contains(&member.key)
        };
        let ways = state.voices.iter().filter(|it| here.is_some_and(|here| here.id != it.id));
        Human {
            key: member.key.to_string(),
            name: member.name.clone(),
            face: member.face.as_ref().and_then(|face| pictures.ready(&face.still)),
            role: match member.role {
                Role::Owner => "owner",
                Role::Admin => "admin",
                Role::Member => "member",
            },
            is_me: member.key == me,
            is_bot: member.bot,
            is_online: member.online,
            grades: member.grades.clone(),
            can_rule,
            can_grant: state.role >= Role::Admin && !state.grades.is_empty(),
            can_raise: state.role == Role::Owner && member.key != me && !member.bot,
            is_punished: member.muted.is_some(),
            is_hushed: member.hushed.contains(&Member::EVERYWHERE),
            voice: here.map(|voice| voice.name.clone()),
            ways: ways
                .filter(|_| can_rule || member.key == me)
                .filter(fits)
                .map(|voice| Way { id: voice.id, name: voice.name.clone() })
                .collect(),
        }
    }

    fn desk(&self, me: PublicKey, saved: &SavedServer, pictures: &Pictures) -> Desk {
        let state = &self.state;
        let is_admin = state.role >= Role::Admin;
        let valid = state.rules.as_ref().filter(|_| is_admin);
        let can_people = state.can(Some(me), Power::People);
        let all = |members: &[Member]| {
            members.iter().map(|it| self.human(me, it, pictures)).collect::<Vec<_>>()
        };
        let mut members = all(&state.members);
        // Quem manda primeiro, e depois pelo nome.
        let rank = |role: &str| ["owner", "admin", "member"].iter().position(|it| *it == role);
        members.sort_by_cached_key(|it| (rank(it.role), it.name.to_lowercase()));
        let channels = state.line_up().into_iter().filter_map(|of| match of {
            Sign::Text(id) => {
                let name = state.channels.iter().find(|it| it.id == id)?.name.clone();
                Some(Spot { id, is_text: true, name })
            }
            Sign::Voice(id) => {
                let name = self.voice(id)?.name.clone();
                Some(Spot { id, is_text: false, name })
            }
            Sign::Server => None,
        });
        let can_channels = state.can(Some(me), Power::Channels);
        Desk {
            name: saved.name.clone(),
            image: state.image.as_ref().and_then(|it| pictures.ready(&it.still)),
            can_people,
            can_channels,
            is_admin,
            waiting: if can_people { all(&state.waiting) } else { Vec::new() },
            members,
            grades: state
                .grades
                .iter()
                .map(|it| Badge {
                    id: it.id,
                    name: it.name.clone(),
                    color: it.color,
                    powers: it.powers.clone(),
                })
                .collect(),
            banned: all(&state.banned),
            invites: state
                .invites
                .iter()
                .map(|it| Pass {
                    code: it.code.clone(),
                    link: format!("{}#{}", saved.address, it.code),
                    by: it.by.name.clone(),
                    until: it.until.map(|until| until / 1000),
                    left: it.left,
                    grade: it.grade.and_then(|id| {
                        Some(state.grades.iter().find(|grade| grade.id == id)?.name.clone())
                    }),
                })
                .collect(),
            has_invites: can_people && state.is_newest,
            approval: state.approval.filter(|_| is_admin),
            channels: if can_channels { channels.collect() } else { Vec::new() },
            rooms: valid.and_then(|it| it.rooms),
            adult_for: valid.and_then(|it| it.adult_for.clone()),
            arrivals: valid.and_then(|it| it.arrivals),
            age: valid.and_then(|it| it.age),
            share: valid.and_then(|it| it.share),
            previews: valid.and_then(|it| it.previews),
            screens: valid.and_then(|it| it.screens),
            ceilings: valid.map(Rules::ceilings).unwrap_or_default(),
            rules: state.order.as_ref().filter(|_| is_admin).map(|it| it.text.clone()),
            shout: state.shout.as_ref().map(|it| it.text.clone()),
            has_megaphone: is_admin && state.has_megaphone,
            reports: state
                .reports
                .iter()
                .map(|it| Complaint {
                    id: it.id,
                    at: it.at / 1000,
                    by: it.by.name.clone(),
                    about: it.about.name.clone(),
                    place: it.place.clone(),
                    text: it.text.clone(),
                    reason: it.reason.clone(),
                })
                .collect(),
            trouble: self.trouble,
        }
    }

    /// O pedido certo para o servidor. `None` quando não há o que pedir.
    fn order_of(&self, deed: Deed) -> Option<Ask> {
        let key = |key: &str| key.parse::<PublicKey>().ok();
        let named = |name: &str| Some(clean_name(name)).filter(|name| !name.is_empty());
        let state = &self.state;
        Some(match deed {
            Deed::Admit { key: it, yes } => Ask::Admit { key: key(&it)?, yes },
            Deed::Raise { key: it, on } => {
                Ask::SetRole { key: key(&it)?, role: if on { Role::Admin } else { Role::Member } }
            }
            Deed::Grant { key: it, mut grades } => {
                grades.retain(|id| state.grades.iter().any(|grade| grade.id == *id));
                Ask::Grant { key: key(&it)?, grades }
            }
            Deed::Carry { key: it, channel } => Ask::Carry { key: key(&it)?, channel, keep: true },
            Deed::Hush { key: it, on } => Ask::Hush { key: key(&it)?, voice: None, on },
            Deed::Expel { key: it } => Ask::Expel(key(&it)?),
            // Um servidor de antes da 0.25.0 só sabe banir.
            Deed::Punish { key: it, penalty: Penalty::Ban, .. } if state.order.is_none() => {
                Ask::Ban { key: key(&it)?, on: true }
            }
            Deed::Punish { key: it, penalty, hours, reason } => {
                let hours = hours.filter(|_| penalty.has_term());
                Ask::Punish {
                    key: key(&it)?,
                    penalty,
                    hours,
                    reason: reason.trim().to_owned(),
                    erase: false,
                }
            }
            Deed::Pardon { key: it } => Ask::Pardon(key(&it)?),
            Deed::Unban { key: it } => Ask::Ban { key: key(&it)?, on: false },
            Deed::NewGrade { name } => Ask::NewGrade { name: named(&name)? },
            Deed::ChangeGrade { id, name, color, powers } => {
                let now = state.grades.iter().find(|grade| grade.id == id)?;
                let color = color.min(Grade::COLORS - 1);
                Ask::ChangeGrade(Grade { name: named(&name)?, color, powers, ..now.clone() })
            }
            Deed::DropGrade { id } => Ask::DropGrade { id },
            Deed::Invite { hours, uses, grade } => Ask::Invite { hours, uses, grade },
            Deed::DropInvite { code } => Ask::DropInvite { code },
            Deed::Approval { on } => Ask::Approval(on),
            Deed::Rooms { on } => Ask::Rooms(on),
            Deed::AdultFor { grades } => Ask::AdultFor(grades),
            Deed::Arrivals { most } => Ask::Arrivals(most),
            Deed::Age { days } => Ask::Age(days),
            Deed::Share { percent } => Ask::Share(percent),
            Deed::Previews { on } => Ask::Previews(on),
            Deed::Screens { height, fps } => Ask::Screens(Ceiling { height, fps }),
            Deed::NewChannel { name, is_text: true } => Ask::NewChannel { name: named(&name)? },
            Deed::NewChannel { name, .. } => Ask::NewVoice { name: named(&name)? },
            Deed::RenameChannel { id, is_text: true, name } => {
                let now = state.channels.iter().find(|channel| channel.id == id)?;
                Ask::ChangeChannel(nekoyobu_hub::Channel { name: named(&name)?, ..now.clone() })
            }
            // O resto do canal continua como está.
            Deed::RenameChannel { id, name, .. } => {
                let access = self.voice(id)?.access.clone().unwrap_or(Access::Everyone);
                Ask::ChangeVoice { id, name: named(&name)?, access }
            }
            Deed::DropChannel { id, is_text: true } => Ask::DropChannel { id },
            Deed::DropChannel { id, .. } => Ask::DropVoice { id },
            Deed::Rules { text } => {
                let fresh = state.order.as_ref()?.fresh;
                Ask::Order { text: clean_text(&text), fresh }
            }
            Deed::Shout { text, seconds } => {
                let text: String = text.trim().chars().take(Shout::MOST).collect();
                (!text.is_empty()).then_some(Ask::Shout { text: Some(text), seconds })?
            }
            Deed::HushShout => Ask::Shout { text: None, seconds: None },
            Deed::CloseReport { id } => Ask::CloseReport { id },
            Deed::RenameServer { name } => Ask::RenameServer { name: named(&name)? },
        })
    }
}

impl Hubs {
    /// A tela de Gerenciar deste servidor abriu, ou fechou.
    pub fn manage(&mut self, account: &Account, index: Option<usize>) {
        let hub = index.and_then(|index| self.all.get_mut(index));
        self.desk = hub.map(|hub| {
            hub.trouble = None;
            if hub.state.can(Some(account.key()), Power::Messages) {
                hub.ask(Ask::Reports);
            }
            hub.address.clone()
        });
    }

    pub fn deed(&mut self, index: usize, deed: Deed) {
        let Some(hub) = self.all.get_mut(index) else { return };
        hub.trouble = None;
        if let Some(ask) = hub.order_of(deed) {
            hub.ask(ask);
        }
    }

    pub fn desk(&self, account: &Account, pictures: &Pictures) -> Option<Desk> {
        let address = self.desk.as_ref()?;
        let saved = account.settings.servers.iter().filter(|it| !it.here);
        let (hub, saved) = self.all.iter().zip(saved).find(|(hub, _)| hub.address == *address)?;
        // Perdi o que me trazia aqui, ou a ligação: a tela fecha.
        hub.can_manage(account.key()).then(|| hub.desk(account.key(), saved, pictures))
    }
}
