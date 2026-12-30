//! O app do celular, sem telas. Quem as desenha é o Kotlin, em `apps/android`: ele pede algo, em JSON, e
//! recebe como tudo está. Assim a mesma parte roda nas provas, em qualquer computador.

mod account;
#[cfg(target_os = "android")]
mod bridge;
mod call;
mod hubs;

use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use nekoyobu_network::{End, Invite, MEETING_POINTS, Network, Phase, STUN, STUN_TOO};
use serde::{Deserialize, Serialize};

use account::Bringing;
pub use account::{Account, Device, Me};
use call::Call;
use hubs::{Change, Hubs};
pub use hubs::{Group, Shown as HubShown, Standing, Talker, VoiceRoom};

/// O que a tela pede.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Ask {
    /// Só quer saber como está.
    Look,
    /// A pasta do app. Sem ela, não há conta.
    Open {
        folder: String,
    },
    /// Traz a conta com o que o computador mostra.
    Bring {
        code: String,
    },
    /// Tira a conta daqui.
    Forget,
    /// Também a minha foto, que não vai sempre.
    Photo,
    /// O app saiu da tela, ou voltou.
    Away {
        on: bool,
    },
    /// Entra em um canal de voz. `hub` é o lugar do servidor na lista.
    Sit {
        hub: usize,
        channel: i64,
    },
    /// O PIN de um canal.
    Unlock {
        hub: usize,
        channel: i64,
        pin: String,
    },
    /// O código da segunda verificação de um servidor.
    Prove {
        hub: usize,
        code: String,
    },
    Join {
        invite: String,
        name: String,
    },
    Mute {
        on: bool,
    },
    Deafen {
        on: bool,
    },
    Leave,
}

/// Como tudo está.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub stage: Stage,
    pub room: String,
    /// Eu primeiro.
    pub people: Vec<Face>,
    pub muted: bool,
    pub deafened: bool,
    /// O microfone abriu.
    pub has_microphone: bool,
    /// Por que a última chamada acabou, ou não começou.
    pub trouble: Option<Trouble>,
    /// `None` sem uma conta neste celular.
    pub me: Option<Me>,
    /// A conta está vindo do computador.
    pub is_bringing: bool,
    /// Em base64, e só quando pedida.
    pub photo: Option<String>,
    pub hubs: Vec<HubShown>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Home,
    /// Procurando a sala.
    Entering,
    /// Quem abriu a sala precisa aceitar.
    Waiting,
    InCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    BadInvite,
    /// O convite não abre nenhuma sala agora.
    NoRoom,
    Refused,
    NoPath,
    Closed,
    Lost,
    NoSound,
    /// Não é um código, ou não há nada à espera com ele.
    BadCode,
    /// É o de recuperação, e não o de vincular.
    NotForLinking,
    Offline,
    NotSaved,
    WrongPin,
    WrongCode,
    NotAllowed,
    /// A voz passou para outro dispositivo meu.
    Elsewhere,
    /// Tirado do canal.
    Expelled,
    /// A conta foi desvinculada deste celular.
    Unlinked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    pub name: String,
    pub is_me: bool,
    pub connected: bool,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Ida e volta, em milésimos.
    pub delay: u32,
}

#[derive(Default)]
pub struct App {
    call: Option<Call>,
    trouble: Option<Trouble>,
    /// Outros pontos de encontro, nas provas.
    meeting: Vec<String>,
    folder: Option<PathBuf>,
    account: Option<Account>,
    bringing: Option<Bringing>,
    hubs: Hubs,
}

const fn why(end: &End) -> Option<Trouble> {
    Some(match end {
        End::Mine => return None,
        End::Refused(nekoyobu_network::Refusal::WrongInvite) | End::Unreachable | End::Asleep => {
            Trouble::NoRoom
        }
        End::NoDirectPath(_) => Trouble::NoPath,
        End::Refused(_) | End::Removed => Trouble::Refused,
        End::Closed => Trouble::Closed,
        _ => Trouble::Lost,
    })
}

impl App {
    /// Para as provas, com um ponto de encontro neste computador.
    #[must_use]
    pub fn at(meeting: String) -> Self {
        Self { meeting: vec![meeting], ..Self::default() }
    }

    fn network(&self) -> Network {
        let known = || MEETING_POINTS.map(str::to_owned).to_vec();
        let (meeting, stun) = if self.meeting.is_empty() {
            (known(), [STUN, STUN_TOO].map(str::to_owned).to_vec())
        } else {
            (self.meeting.clone(), Vec::new())
        };
        let network = Network { meeting, stun, ..Network::default() };
        match &self.account {
            Some(account) => account.dress(network),
            None => network,
        }
    }

    pub fn answer(&mut self, ask: Ask) -> Shown {
        match ask {
            Ask::Look => {}
            Ask::Open { folder } => {
                let folder = PathBuf::from(folder);
                // A tela pode ser refeita no meio de uma chamada: a conta é a mesma.
                if self.account.is_none() || self.folder.as_ref() != Some(&folder) {
                    self.account = Account::open(&folder);
                    self.folder = Some(folder);
                }
            }
            Ask::Bring { code } => self.bring(&code),
            Ask::Forget => {
                if self.call.is_none() {
                    self.forget();
                }
            }
            Ask::Away { on } => self.hubs.set_away(on),
            Ask::Sit { hub, channel } => self.sit(hub, channel),
            Ask::Unlock { hub, channel, pin } => self.hubs.unlock(hub, channel, pin),
            Ask::Prove { hub, code } => self.hubs.prove(hub, code),
            Ask::Photo => {
                let photo = self.account.as_ref().and_then(Account::photo);
                return Shown { photo, ..self.look() };
            }
            Ask::Join { invite, name } => self.join(&invite, &name),
            Ask::Mute { on } => {
                if let Some(call) = &mut self.call {
                    call.mute(on);
                }
            }
            Ask::Deafen { on } => {
                if let Some(call) = &mut self.call {
                    call.deafen(on);
                }
            }
            Ask::Leave => {
                self.trouble = None;
                self.hubs.stand();
                if let Some(call) = self.call.take() {
                    call.leave();
                }
            }
        }
        self.look()
    }

    fn hang_up(&mut self) {
        self.hubs.stand();
        if let Some(call) = self.call.take() {
            // A despedida leva um instante, e quem pediu pode ser a tela.
            std::thread::spawn(move || call.leave());
        }
    }

    fn forget(&mut self) {
        self.hubs = Hubs::default();
        let is_gone = || self.folder.as_deref().is_some_and(Account::forget);
        if self.account.take().is_some() && !is_gone() {
            self.trouble = Some(Trouble::NotSaved);
        }
    }

    fn sit(&mut self, hub: usize, channel: i64) {
        self.trouble = None;
        let Some(name) = self.account.as_ref().map(|it| it.me.name.clone()) else { return };
        self.hang_up();
        let network = self.network();
        let Some(entry) = self.hubs.sit(hub, channel, &network) else { return };
        self.call = Call::sit(entry, &name);
        if self.call.is_none() {
            self.hubs.stand();
            self.trouble = Some(Trouble::NoSound);
        }
    }

    fn follow_hubs(&mut self) {
        if self.account.is_none() {
            return;
        }
        let network = self.network();
        if let Some(account) = &mut self.account {
            self.hubs.follow(account, &network);
        }
        if self.hubs.is_unlinked {
            self.hang_up();
            self.forget();
            self.trouble = Some(Trouble::Unlinked);
            return;
        }
        if self.call.is_none() {
            self.trouble = self.hubs.why_fell().or(self.trouble);
        }
        let (Some(call), true) = (&mut self.call, self.hubs.is_seated()) else { return };
        let Some(me) = self.account.as_ref().map(Account::key) else { return };
        let (hushed, is_me) = self.hubs.hushed(me);
        call.hush(&hushed, is_me);
        let snapshot = call.snapshot();
        let secret = snapshot.invite.filter(|_| snapshot.is_host).map(|invite| invite.secret);
        match self.hubs.follow_voice(call.doing(), secret.as_deref()) {
            Some(Change::Only(only, secret)) => call.set_only(only, secret),
            Some(Change::Over(trouble)) => {
                self.hang_up();
                self.trouble = trouble;
            }
            Some(Change::Move(hub, channel)) => self.sit(hub, channel),
            None => {}
        }
    }

    fn bring(&mut self, code: &str) {
        // Uma por vez, e nunca por cima de outra.
        if self.bringing.is_some() || self.account.is_some() || self.folder.is_none() {
            return;
        }
        self.trouble = None;
        match Bringing::start(code, self.network().meeting) {
            Ok(bringing) => self.bringing = Some(bringing),
            Err(trouble) => self.trouble = Some(trouble),
        }
    }

    fn follow_bringing(&mut self) {
        let Some(result) = self.bringing.as_ref().and_then(Bringing::look) else { return };
        let (Some(bringing), Some(folder)) = (self.bringing.take(), &self.folder) else { return };
        let servers = self.network().meeting;
        match result.and_then(|content| bringing.settle(&content, folder, servers)) {
            Ok(account) => self.account = Some(account),
            Err(trouble) => self.trouble = Some(trouble),
        }
    }

    fn join(&mut self, invite: &str, name: &str) {
        self.trouble = None;
        self.hang_up();
        let Ok(invite) = invite.trim().parse::<Invite>() else {
            self.trouble = Some(Trouble::BadInvite);
            return;
        };
        // Com uma conta, o nome é o dela.
        let name = self.account.as_ref().map_or(name, |it| &it.me.name);
        match Call::join(invite, name, self.network()) {
            Some(call) => self.call = Some(call),
            None => self.trouble = Some(Trouble::NoSound),
        }
    }

    fn look(&mut self) -> Shown {
        self.follow_bringing();
        self.follow_hubs();
        let shown = self.look_at_call();
        let me = self.account.as_ref().map(|it| it.me.clone());
        let hubs = self.account.as_ref().map(|it| self.hubs.shown(it)).unwrap_or_default();
        Shown { me, is_bringing: self.bringing.is_some(), hubs, ..shown }
    }

    fn look_at_call(&mut self) -> Shown {
        if let Some(end) = self.call.as_mut().and_then(Call::follow) {
            self.trouble = why(&end);
            self.call = None;
            self.hubs.fall();
        }
        let Some(call) = &self.call else {
            return Shown { trouble: self.trouble, ..Shown::default() };
        };
        let snapshot = call.snapshot();
        Shown {
            stage: match snapshot.phase {
                Phase::Waiting => Stage::Waiting,
                Phase::InRoom => Stage::InCall,
                _ => Stage::Entering,
            },
            people: call.faces(&snapshot),
            room: snapshot.room,
            muted: call.is_muted,
            deafened: call.is_deafened,
            has_microphone: call.has_microphone(),
            trouble: None,
            ..Shown::default()
        }
    }
}

/// O app de verdade. Há um só por processo, e o serviço que segura a chamada fala com o mesmo que a tela.
static APP: Mutex<Option<App>> = Mutex::new(None);

/// Atende um pedido em JSON. O que não entende é como só olhar: a tela pode ser mais nova.
pub fn call(words: &str) -> String {
    let mut app = APP.lock().unwrap_or_else(PoisonError::into_inner);
    let ask = serde_json::from_str(words).unwrap_or(Ask::Look);
    let shown = app.get_or_insert_with(App::default).answer(ask);
    serde_json::to_string(&shown).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use nekoyobu_meeting_point::Server;
    use nekoyobu_network::{Room, Sink};

    use super::*;

    struct Deaf;

    impl Sink for Deaf {
        fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
            0
        }
    }

    fn until(app: &mut App, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
        let start = Instant::now();
        loop {
            let shown = app.answer(Ask::Look);
            if done(&shown) {
                return shown;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "não aconteceu: {what} {shown:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Entra com o convite, aparece para os outros, silencia, sai, e diz por que não deu.
    #[test]
    fn a_phone_joins_a_room_with_an_invite() {
        nekoyobu_audio::silence();
        let server = Server::start();
        let network = Network { meeting: vec![server.address.clone()], ..Network::default() };
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let host = Room::host("Ana", "Sala", (false, false), network, sinks).unwrap();
        let mut app = App::at(server.address.clone());
        assert_eq!(app.answer(Ask::Look), Shown::default());
        let shown = app.answer(Ask::Join { invite: "isto não é".into(), name: "Lia".into() });
        assert_eq!(shown.trouble, Some(Trouble::BadInvite));

        let start = Instant::now();
        let invite = loop {
            if let Some(invite) = host.snapshot().invite {
                break invite;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        };
        app.answer(Ask::Join { invite: format!(" {invite} \n"), name: "Lia".into() });
        let shown = until(&mut app, "entrar", |it| {
            it.stage == Stage::InCall && it.people.len() == 2 && it.people[1].connected
        });
        assert_eq!((shown.room.as_str(), shown.people[1].name.as_str()), ("Sala", "Ana"));
        assert!(shown.people[0].is_me && shown.trouble.is_none());
        app.answer(Ask::Mute { on: true });
        let start = Instant::now();
        while !host.snapshot().people.iter().any(|it| it.name == "Lia" && it.mic_muted) {
            assert!(start.elapsed() < Duration::from_secs(10), "Ana não soube");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Não ouvir também silencia, e falar de novo volta a ouvir.
        let shown = app.answer(Ask::Deafen { on: true });
        assert!(shown.muted && shown.deafened);
        let shown = app.answer(Ask::Mute { on: false });
        assert!(!shown.muted && !shown.deafened);
        assert_eq!(app.answer(Ask::Leave), Shown::default());

        // A sala fecha com ele dentro: volta ao início, e diz por quê.
        app.answer(Ask::Join { invite: invite.to_string(), name: "Lia".into() });
        until(&mut app, "voltar", |it| it.people.len() == 2 && it.people[1].connected);
        host.close();
        let shown = until(&mut app, "fechar", |it| it.stage == Stage::Home);
        assert_eq!(shown.trouble, Some(Trouble::Closed));
    }

    /// A tela só conhece estes nomes: mudar um sem mudar o Kotlin a deixaria cega.
    #[test]
    fn the_screen_and_the_rest_agree_on_the_words() {
        let shown = call(r#"{"do":"join","invite":"x","name":"Lia"}"#);
        assert_eq!(
            shown,
            r#"{"stage":"home","room":"","people":[],"muted":false,"deafened":false,"has_microphone":false,"trouble":"bad_invite","me":null,"is_bringing":false,"photo":null,"hubs":[]}"#
        );
        assert_eq!(call(r#"{"do":"algo novo"}"#), shown);
    }
}
