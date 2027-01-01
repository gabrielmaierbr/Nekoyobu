//! O que o programa avisa: o que aconteceu, o que falta e quem está chamando.

use std::time::Instant;

use iced::Task;
use nekoyobu_network::{Look, PeerId, Phase, PublicKey, shown_id};
use nekoyobu_storage::Settings;
use nekoyobu_window::Firewall;

use super::managing::Section;
use super::{
    App, CallPlace, DangerMessage, HubMessage, HubPage, Message, MoreMessage, RecoveryMessage,
    Stage, Strange, VaultMessage, now,
};
use crate::people::is_namesake;
use crate::ui::call::Side;
use crate::ui::friends::FriendsMessage;
use crate::ui::icons::Icon;
use crate::ui::theme::{Kind, Pick};
use crate::ui::toast::Toast;
use crate::ui::widgets::shorten;
use crate::update::Status;

/// Quantos avisos do sistema ainda levam a algum lugar, na central do Windows.
const MOST_LEADS: usize = 30;

/// Sobre o que é um aviso. Cada assunto tem a sua cor e o seu desenho, para se reconhecer sem ler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Topic {
    /// Pedido de amizade, amizade aceita, amigo que chegou.
    Friend,
    /// Quem quer entrar na sala, e quem manda nela.
    Room,
    /// O que acontece em um servidor: pedido para entrar, denúncia, canal.
    Server,
    /// Chamadas, perdidas e feitas, e o que se faz nelas.
    Call,
    /// Alguém escreveu.
    Message,
    Reminder,
    /// Uma versão nova.
    Update,
    /// Salvo, copiado, enviado.
    Done,
    /// Não deu, ou pede atenção.
    Trouble,
    /// O programa ou um aparelho falhou.
    Fault,
}

/// Desde quando um aviso está à vista, sobre o que é, e aonde leva quem clica nele.
#[derive(Debug, Clone, Copy)]
pub struct Since {
    pub at: Instant,
    pub topic: Topic,
    pub lead: Option<Lead>,
}

/// O lugar de que um aviso fala. Um servidor vai pela chave: a lista pode mudar enquanto isso.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lead {
    /// A conversa com este amigo.
    Friend(PublicKey),
    /// Um servidor e, nele, um canal.
    Hub(PublicKey, Option<i64>),
    /// Onde se cuida dele.
    Manage(PublicKey, Section),
    /// A chamada em que estou.
    Call,
    /// Quem está nela.
    People,
}

impl Topic {
    /// Conforme deu certo ou não.
    pub const fn done(is_done: bool) -> Self {
        if is_done { Self::Done } else { Self::Trouble }
    }

    /// Um aviso que some sozinho.
    pub fn tell(self, words: impl Into<String>) -> Option<(String, Since)> {
        Some((words.into(), Since { at: Instant::now(), topic: self, lead: None }))
    }

    /// O mesmo, que ao ser clicado leva ao lugar de que fala.
    pub fn lead(self, words: impl Into<String>, to: Lead) -> Option<(String, Since)> {
        Some((words.into(), Since { at: Instant::now(), topic: self, lead: Some(to) }))
    }

    pub const fn color(self) -> Pick {
        match self {
            Self::Friend => |c| c.accent,
            Self::Room => |c| c.info,
            Self::Server => |c| c.hushed,
            Self::Call => |c| c.success,
            Self::Message => |c| c.avatars[1].1,
            Self::Reminder => |c| c.avatars[2].1,
            Self::Update => |c| c.fresh,
            Self::Done => |c| c.secondary,
            Self::Trouble => |c| c.warning,
            Self::Fault => |c| c.danger,
        }
    }

    const fn icon(self) -> Icon {
        match self {
            Self::Friend => Icon::Friend,
            Self::Room => Icon::Enter,
            Self::Server => Icon::People,
            Self::Call => Icon::Headphones,
            Self::Message => Icon::Chat,
            Self::Reminder => Icon::Clock,
            Self::Update => Icon::Refresh,
            Self::Done => Icon::Check,
            Self::Trouble => Icon::Warning,
            Self::Fault => Icon::Alert,
        }
    }

    pub fn toast<'a>(self, words: impl Into<String>) -> Toast<'a> {
        Toast::new(self.color(), words).icon(self.icon())
    }
}

/// Avisos que continuam valendo, e que a pessoa já fechou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Told {
    Update(String),
    Microphone,
    Output,
    Firewall,
    NotSaved,
}

impl App {
    pub(super) fn toasts(&self) -> Vec<Toast<'_>> {
        let t = self.t();
        let mut all = Vec::new();
        // Um por vez. Os outros também estão na lista de amigos.
        if let Some((_, friend)) = self.circle.fresh.iter().find_map(|code| self.request(code)) {
            let (code, name) = (friend.code.clone(), shorten(&friend.name, 26));
            let send = Message::Friends;
            all.push(
                Topic::Friend
                    .toast((t.friends.asked_you)(&name))
                    .press(send(FriendsMessage::Consider(code.clone())))
                    .close(send(FriendsMessage::Later(code))),
            );
        }
        // Um pedido por vez.
        let call = match &self.stage {
            Stage::Call(call) => Some(call),
            _ => None,
        };
        if let Some(arrival) = call.and_then(|call| call.snapshot.arrivals.first()) {
            let answer = |yes| Message::Decide(arrival.id, yes);
            let Settings { people, friends, .. } = &self.settings;
            let is_doubtful = is_namesake(people, friends, &arrival.name, arrival.key);
            let code = arrival.key.map(|key| (t.room.their_code)(&shown_id(key)));
            // Com o nome de alguém que conheço, o motivo e o ID vêm antes dos botões.
            let doubt = is_doubtful.then(|| t.room.namesake.to_owned());
            let words = [Some((t.room.wants_in)(&shorten(&arrival.name, 24))), doubt, code];
            let words = words.into_iter().flatten().collect::<Vec<_>>().join("\n");
            let toast =
                if is_doubtful { Topic::Trouble.toast(words) } else { Topic::Room.toast(words) };
            all.push(
                toast
                    .icon(Icon::Enter)
                    .press(Message::Lead(Lead::People))
                    .action(t.room.refuse, Kind::Secondary, answer(false))
                    .action(t.room.accept, Kind::Primary, answer(true)),
            );
        }
        if let Some(Strange { name, key, .. }) = &self.strange {
            let words = (t.room.strange_host)(&shorten(name, 24), &shown_id(*key));
            all.push(
                Topic::Trouble
                    .toast(words)
                    .icon(Icon::Shield)
                    .action(t.room.stay_out, Kind::Secondary, Message::Stranger(false))
                    .action(t.room.enter_anyway, Kind::Primary, Message::Stranger(true)),
            );
        }
        if self.computers.shown.waiting.is_some_and(|it| it.is_doubtful) {
            let answer = |message| Message::Recovery(message);
            all.push(
                Topic::Trouble
                    .toast(t.vault.asked)
                    .icon(Icon::Shield)
                    .action(t.vault.was_me, Kind::Secondary, answer(RecoveryMessage::Trust))
                    .action(t.vault.stop, Kind::Danger, answer(RecoveryMessage::Refuse)),
            );
        }
        if let Some(leaving) = self.leaving().filter(|_| !self.farewell.is_hidden) {
            let words = crate::ui::danger::when(t, leaving, now());
            let cancel = Message::Danger(DangerMessage::Cancel);
            all.push(
                Topic::Trouble
                    .toast(words)
                    .icon(Icon::Warning)
                    .close(Message::Danger(DangerMessage::Hide))
                    .action(t.danger.cancel, Kind::Secondary, cancel),
            );
        }
        if self.invites_vault {
            all.push(
                Topic::Done
                    .toast(t.vault.invite)
                    .icon(Icon::Shield)
                    .close(Message::Vault(VaultMessage::NotNow))
                    .action(
                        t.vault.turn_on,
                        Kind::Primary,
                        Message::Vault(VaultMessage::Turn(true)),
                    ),
            );
        }
        if crate::crash::has_news() {
            all.push(
                Topic::Fault
                    .toast(t.crash.minor)
                    .action(t.crash.see, Kind::Secondary, Message::Fault(true))
                    .close(Message::Fault(false)),
            );
        }
        if self.clip.is_some() {
            all.push(
                Topic::Done
                    .toast(t.share.clip_saved)
                    .icon(Icon::Film)
                    .action(t.files.show, Kind::Secondary, Message::ShowClip(true))
                    .close(Message::ShowClip(false)),
            );
        }
        if let Some((at, reminder)) = self.due() {
            let more = |message| Message::Hub(HubMessage::More(message));
            let words =
                format!("{} · {}", shorten(&reminder.name, 24), shorten(&reminder.text, 90));
            all.push(
                Topic::Reminder
                    .toast((t.chat.reminded)(&words))
                    .press(more(MoreMessage::Remember(at)))
                    .close(more(MoreMessage::Forget(at))),
            );
        }
        if let Some(notice) = &self.notice {
            all.push(Topic::Trouble.toast(notice).close(Message::DismissNotice));
        }
        if let Some((news, since)) = &self.news {
            let toast = since.topic.toast(news).close(Message::DismissNotice);
            let toast = toast.lasting(since.at, super::NEWS);
            // O que veio de alguém brilha. O que eu mesmo fiz, como salvar, não precisa.
            let calls = matches!(
                since.topic,
                Topic::Friend | Topic::Room | Topic::Server | Topic::Message | Topic::Reminder
            );
            let toast = if calls { toast.shining(since.at) } else { toast };
            all.push(match since.lead {
                Some(lead) => toast.press(Message::Lead(lead)),
                None => toast,
            });
        }
        let other = self.other_account.as_ref();
        if let Some(name) = other.filter(|_| matches!(self.stage, Stage::Home)) {
            let words = (t.settings.other_account)(&shorten(name, 24));
            all.push(
                Topic::Done
                    .toast(words)
                    .icon(Icon::Person)
                    .action(t.settings.keep_this, Kind::Secondary, Message::OtherAccount(false))
                    .action(t.settings.use_other, Kind::Primary, Message::OtherAccount(true)),
            );
        }
        let still = [self.call_alerts(), self.other_alerts()];
        all.extend(still.into_iter().flatten().filter_map(|(told, toast)| {
            let Some(told) = told else { return Some(toast) };
            (!self.told.contains(&told)).then(|| toast.close(Message::Dismiss(told)))
        }));
        all
    }

    /// Leva ao lugar de que o aviso falava.
    /// Uma mensagem só para mim, ou que me marca, com outro programa na frente: também avisa pelo sistema.
    /// Na tela, ocupado, ou para quem quer só os sons, não.
    pub(super) fn notify_system(
        &mut self,
        name: &str,
        words: &str,
        lead: Lead,
        face: Option<Look>,
    ) {
        if self.focused || self.is_busy() || !self.settings.interface.system_notices {
            return;
        }
        let name = if name.is_empty() { "Nekoyobu" } else { name };
        let words = crate::marks::plain(words).split_whitespace().collect::<Vec<_>>().join(" ");
        let (title, text) = (shorten(name, 60), shorten(&words, 120));
        let number = self.leads.back().map_or(1, |(last, _)| last + 1);
        // As provas não enchem a tela de ninguém.
        if !cfg!(test) {
            let words = (title.clone(), text.clone());
            crate::tray::notify(self.tray.as_ref(), words, face, number);
        }
        self.leads.push_back((number, lead));
        if self.leads.len() > MOST_LEADS {
            self.leads.pop_front();
        }
        self.noticed = Some((title, text, lead));
    }

    /// Aonde leva este aviso do sistema. Zero: o último.
    pub(super) fn lead_of(&mut self, number: u64) -> Option<Lead> {
        let last = self.noticed.take().map(|(.., lead)| lead);
        if number == 0 {
            return last;
        }
        self.leads.iter().find(|(it, _)| *it == number).map(|(_, lead)| *lead)
    }

    /// A foto de alguém para um aviso do sistema: a parada e, se houver, a animada.
    pub(super) fn face_for(&self, id: Option<PeerId>, key: Option<PublicKey>) -> Option<Look> {
        let still = Some(self.portraits.file(id, key)?);
        let friend = key.and_then(|key| self.circle.lives.get(&key));
        let friend = || friend?.snapshot.people.first()?.motion.clone();
        Some(Look { still, motion: self.portraits.motion(id, key).or_else(friend) })
    }

    pub(super) fn follow_lead(&mut self, lead: Lead) -> Task<Message> {
        self.news = self.news.take().filter(|(_, since)| since.lead != Some(lead));
        if self.tab.is_some() {
            self.close_settings();
        }
        (self.page, self.menu, self.hubs.dialog) = (None, None, None);
        self.close_profile();
        let full = self.set_full_screen(false);
        let index = |app: &Self, key| app.hub_index(key);
        let there = match lead {
            Lead::Friend(key) => self.friends(FriendsMessage::Expand(key)),
            Lead::Hub(key, channel) => match (index(self, key), channel) {
                (Some(index), Some(id)) => self.hub(HubMessage::OpenChannel(index, id)),
                (Some(index), None) => {
                    // Quem pede algo aparece na lista de membros.
                    self.hubs.friends = false;
                    self.hub(HubMessage::Go(Some(HubPage::Talk(index))))
                }
                (None, _) => Task::none(),
            },
            Lead::Manage(key, section) => match index(self, key) {
                Some(index) => {
                    self.hubs.managing.open(&self.settings.servers[index].key, section);
                    self.hub(HubMessage::Go(Some(HubPage::Manage(index))))
                }
                None => Task::none(),
            },
            Lead::Call | Lead::People => {
                if matches!(self.stage, Stage::Call(_)) {
                    self.place_call(CallPlace::Large);
                    self.side = (lead == Lead::People).then_some(Side::People);
                }
                Task::none()
            }
        };
        Task::batch([full, there])
    }

    /// Da chamada. Sem um nome, o aviso não se fecha: ele some quando se resolver.
    fn call_alerts(&self) -> Vec<(Option<Told>, Toast<'_>)> {
        let t = &self.t().room;
        let Stage::Call(call) = &self.stage else { return Vec::new() };
        let mut all = Vec::new();
        let words = |title: &str, text: &str| format!("{title}\n{text}");
        let other = || (t.choose_other, Kind::Secondary, Message::OpenVoice);
        if call.snapshot.phase == Phase::Reconnecting {
            let words = words(t.reconnecting_title, t.reconnecting_text);
            let toast = Topic::Trouble.toast(words).busy();
            all.push((None, toast.press(Message::Lead(Lead::Call))));
        }
        if !call.engine().has_microphone() {
            let toast = Topic::Fault.toast(words(t.missing_title, t.missing_text));
            let mut toast = toast.icon(Icon::MicOff);
            toast.actions.push(other());
            all.push((Some(Told::Microphone), toast));
        }
        if !call.engine().has_output() {
            let toast = Topic::Fault.toast(words(t.silent_title, t.silent_text));
            let mut toast = toast.icon(Icon::SoundOff);
            toast.actions.push(other());
            all.push((Some(Told::Output), toast));
        }
        all
    }

    fn other_alerts(&self) -> Vec<(Option<Told>, Toast<'_>)> {
        let t = self.t();
        let mut all = Vec::new();
        if matches!(self.stage, Stage::Lobby(..)) {
            let s = &t.settings;
            match self.firewall {
                Firewall::Open => {}
                Firewall::Unasked => {
                    all.push((Some(Told::Firewall), Topic::Trouble.toast(s.firewall_ask)));
                }
                Firewall::Blocked => {
                    let toast = Topic::Trouble.toast(s.firewall_note);
                    let toast =
                        toast.action(s.firewall_open, Kind::Secondary, Message::AllowFirewall);
                    all.push((Some(Told::Firewall), toast));
                }
            }
        }
        if self.not_saved {
            let toast = Topic::Trouble.toast(t.settings.not_saved);
            all.push((Some(Told::NotSaved), toast));
        }
        if matches!(self.stage, Stage::Home) && self.tab.is_none() {
            all.extend(self.update_alert().map(|(told, toast)| (Some(told), toast)));
        }
        all
    }

    fn update_alert(&self) -> Option<(Told, Toast<'_>)> {
        let u = &self.t().update;
        let (version, words, label, message) = match &self.update {
            Status::Found(version) => {
                (version, (u.found_note)(version), u.get, Message::DownloadUpdate)
            }
            Status::Ready(version) => {
                (version, (u.ready_note)(version), u.install, Message::InstallUpdate)
            }
            _ => return None,
        };
        let toast = Topic::Update.toast(words);
        Some((Told::Update(version.clone()), toast.action(label, Kind::Primary, message)))
    }

    /// Na escolha do perfil só cabe a versão nova. Ninguém precisa entrar para instalá-la.
    pub(super) fn gate_toasts(&self) -> Vec<Toast<'_>> {
        let update = self.update_alert().filter(|(told, _)| !self.told.contains(told));
        update.into_iter().map(|(told, toast)| toast.close(Message::Dismiss(told))).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;
    use crate::app::Gate;

    /// Na escolha do perfil, a versão nova aparece e se instala. O resto espera alguém entrar.
    #[test]
    fn nobody_needs_to_enter_to_update() {
        let mut app = app("Ana");
        app.gate = Some(Gate::default());
        app.not_saved = true;
        let _ = app.handle(Message::Updated(Status::Ready("9.9.9".into())));
        assert_eq!(app.update, Status::Ready("9.9.9".into()));
        let is_shown = iced_test::simulator(app.view()).find(app.t().update.install).is_ok();
        assert!(is_shown, "o botão está à vista");
        assert_eq!(app.gate_toasts().len(), 1);
        assert!(App::passes_gate(&Message::InstallUpdate));
        let _ = app.handle(Message::Dismiss(Told::Update("9.9.9".into())));
        assert!(app.gate_toasts().is_empty());
        let _ = app.handle(Message::Dismiss(Told::NotSaved));
        assert!(!app.told.contains(&Told::NotSaved), "o que é de um perfil não passa");
    }

    #[test]
    fn alerts_come_go_and_stay_closed() {
        let mut app = app("Ana");
        assert!(app.toasts().is_empty());
        app.not_saved = true;
        app.update = Status::Found("9.9.9".into());
        app.notice = Some("acabou".into());
        assert_eq!(app.toasts().len(), 3);
        let _ = app.handle(Message::DismissNotice);
        let _ = app.handle(Message::Dismiss(Told::Update("9.9.9".into())));
        assert_eq!(app.toasts().len(), 1);
        // A versão seguinte é outra notícia.
        app.update = Status::Ready("9.9.10".into());
        assert_eq!(app.toasts().len(), 2);
    }
}
