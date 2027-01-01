//! A cópia do perfil que volta quando se perde o computador. Fica cifrada no ponto de encontro, e só o
//! código de recuperação a encontra e a abre.

use std::time::{Duration, Instant};

use iced::Task;
use iced::widget::operation;
use nekoyobu_core::devices;
use nekoyobu_core::luggage::mark;
use nekoyobu_network::{Found, Vault};
use nekoyobu_storage::{Links, Store, pin, place, profiles};

use super::alerts::Topic;
use super::carry::Luggage;
use super::{App, Message, in_background, now};
use crate::ui::vault::FIELD;

/// De quanto em quanto se olha se algo mudou, e se tenta de novo sem internet.
const LOOK: Duration = Duration::from_secs(60 * 60);
const AGAIN: Duration = Duration::from_secs(5 * 60);
/// Sem mudar nada, ela é renovada de tempos em tempos: sem isto por um ano, o servidor a apaga.
const RENEW: u64 = 30 * 24 * 60 * 60;

#[derive(Debug, Clone)]
pub enum VaultMessage {
    /// Liga ou desliga a cópia. Para ligar, é preciso ter o código.
    Turn(bool),
    /// Agora não quero ligar a cópia.
    NotNow,
    /// Traz um perfil de volta.
    Rescue,
    Close,
    Code(String),
    Enter,
    Found(Option<Found>),
    /// A cópia ficou no servidor, com este resumo.
    Kept(bool, String),
    Gone(bool),
}

/// O código sendo digitado, para ligar a cópia ou para trazer um perfil.
#[derive(Debug, Clone, Default)]
pub struct VaultForm {
    pub is_rescue: bool,
    pub code: String,
    /// Procurando.
    pub is_busy: bool,
    pub trouble: Option<VaultTrouble>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VaultTrouble {
    Wrong,
    /// Nenhum perfil com este código.
    Nothing,
    Offline,
}

/// Em que pé está a cópia.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VaultState {
    #[default]
    Off,
    /// Ligada, e ainda não chegou ao servidor.
    Waiting,
    /// De quando é, em segundos desde 1970.
    Kept(u64),
}

/// A próxima vez de olhar.
pub struct Keeping {
    next: Instant,
    is_busy: bool,
}

impl Default for Keeping {
    fn default() -> Self {
        Self { next: Instant::now(), is_busy: false }
    }
}

impl App {
    fn my_vault(&self) -> Option<Vault> {
        Vault::read(self.computers.links.as_ref()?.vault.as_ref()?)
    }

    pub(super) fn vault_state(&self) -> VaultState {
        match (self.my_vault(), self.settings.interface.vault_at) {
            (None, _) => VaultState::Off,
            (_, 0) => VaultState::Waiting,
            (_, at) => VaultState::Kept(at),
        }
    }

    /// A cópia que vale agora é outra, ou nenhuma: recomeça.
    pub(super) fn renew_vault(&mut self) {
        let it = &mut self.settings.interface;
        (it.vault_at, it.vault_mark) = Default::default();
        self.keeping = Keeping::default();
        self.persist();
    }

    /// Renova a cópia, se o perfil mudou ou se faz tempo.
    pub(super) fn follow_vault(&mut self) -> Task<Message> {
        let is_early = self.keeping.is_busy || Instant::now() < self.keeping.next;
        if is_early || self.gate.is_some() || self.parting.is_some() {
            return Task::none();
        }
        let Some(vault) = self.my_vault() else { return Task::none() };
        self.keeping.next = Instant::now() + LOOK;
        let Some(copies) = self.light_luggage(self.computers.links.clone(), true) else {
            return Task::none();
        };
        let mark = copies.first().map(|it| mark(it)).unwrap_or_default();
        let (it, now) = (&self.settings.interface, now());
        if it.vault_mark == mark && now.saturating_sub(it.vault_at) < RENEW {
            return Task::none();
        }
        self.keeping.is_busy = true;
        let servers = self.servers.clone();
        in_background(move || {
            vault.pack(copies, now).is_some_and(|sealed| vault.keep(&servers, &sealed))
        })
        .map(move |done| Message::Vault(VaultMessage::Kept(done == Some(true), mark.clone())))
    }

    pub(super) fn vault(&mut self, message: VaultMessage) -> Task<Message> {
        match message {
            VaultMessage::NotNow => self.invites_vault = false,
            VaultMessage::Turn(true) => {
                self.invites_vault = false;
                // Quem ainda não tem o código o recebe agora, e a cópia começa quando ele o confirmar.
                if self.computers.links.as_ref().is_some_and(|links| links.keeper.is_some()) {
                    return self.recovery(super::RecoveryMessage::Show);
                }
                self.vault_form = Some(VaultForm::default());
                return operation::focus(FIELD);
            }
            VaultMessage::Turn(false) => {
                let Some(vault) = self.my_vault() else { return Task::none() };
                self.keeping.is_busy = true;
                let servers = self.servers.clone();
                return in_background(move || vault.forget(&servers))
                    .map(|done| Message::Vault(VaultMessage::Gone(done == Some(true))));
            }
            VaultMessage::Rescue => {
                self.vault_form = Some(VaultForm { is_rescue: true, ..VaultForm::default() });
                return operation::focus(FIELD);
            }
            VaultMessage::Close => self.vault_form = None,
            VaultMessage::Code(typed) => {
                if let Some(form) = self.vault_form.as_mut().filter(|form| !form.is_busy) {
                    (form.code, form.trouble) = (typed, None);
                }
            }
            VaultMessage::Enter => return self.enter_code(),
            VaultMessage::Found(found) => return self.rescued(found.unwrap_or(Found::Unreachable)),
            VaultMessage::Kept(done, mark) => {
                self.keeping.is_busy = false;
                if done && self.my_vault().is_some() {
                    let it = &mut self.settings.interface;
                    (it.vault_at, it.vault_mark) = (now(), mark);
                    self.persist();
                } else if !done {
                    self.keeping.next = Instant::now() + AGAIN;
                }
            }
            VaultMessage::Gone(done) => {
                self.keeping.is_busy = false;
                let t = &self.t().vault;
                let words = if done { t.gone } else { t.offline };
                self.news = Topic::done(done).tell(words);
                let links = self.computers.links.clone().filter(|_| done);
                if let Some(links) = links {
                    self.set_links(Some(Links { vault: None, ..links }));
                    self.renew_vault();
                }
            }
        }
        Task::none()
    }

    fn enter_code(&mut self) -> Task<Message> {
        let Some(form) = self.vault_form.as_mut().filter(|form| !form.is_busy) else {
            return Task::none();
        };
        let Some(vault) = Vault::of(&form.code) else {
            form.trouble = Some(VaultTrouble::Wrong);
            return Task::none();
        };
        if form.is_rescue {
            (form.is_busy, form.trouble) = (true, None);
            let servers = self.servers.clone();
            return in_background(move || vault.find(&servers))
                .map(|found| Message::Vault(VaultMessage::Found(found)));
        }
        if !self.computers.opens(&form.code) {
            form.trouble = Some(VaultTrouble::Wrong);
            return Task::none();
        }
        let code = std::mem::take(&mut form.code);
        self.vault_form = None;
        if let Some(links) = self.computers.links.clone() {
            self.set_links(Some(devices::vaulted(links, &code)));
            self.renew_vault();
        }
        Task::none()
    }

    fn rescued(&mut self, found: Found) -> Task<Message> {
        // Desistiu enquanto se procurava.
        let Some(form) = self.vault_form.as_mut().filter(|form| form.is_rescue) else {
            return Task::none();
        };
        form.is_busy = false;
        let luggage = match found {
            Found::Here(content) => serde_json::from_slice::<Luggage>(&content).ok(),
            Found::Nothing => {
                form.trouble = Some(VaultTrouble::Nothing);
                return Task::none();
            }
            Found::Unreachable => {
                form.trouble = Some(VaultTrouble::Offline);
                return Task::none();
            }
        };
        let Some(luggage) = luggage else {
            form.trouble = Some(VaultTrouble::Wrong);
            return Task::none();
        };
        // Era para vincular este dispositivo, e já chegou: não fica lá.
        let form = self.vault_form.take();
        let lent = form.filter(|_| luggage.is_link()).and_then(|form| Vault::of(&form.code));
        if let Some(vault) = lent {
            let servers = self.servers.clone();
            std::thread::spawn(move || vault.forget(&servers));
        }
        if self.gate.is_some() {
            let id = place::root().and_then(|root| profiles::create(&root).ok());
            return match id {
                Some(id) => self.arrive_with(&id, luggage),
                None => Task::none(),
            };
        }
        if self.is_blank() { self.become_it(luggage) } else { self.receive(luggage) }
    }

    /// Acabou de instalar, e ninguém usou este perfil ainda.
    fn is_blank(&self) -> bool {
        let it = &self.settings;
        let is_unnamed = it.interface.nickname.trim().is_empty();
        is_unnamed && it.friends.is_empty() && it.servers.is_empty() && it.rooms.is_empty()
    }

    /// Este perfil, ainda vazio, passa a ser o que voltou: não sobra um sem dono ao lado.
    fn become_it(&mut self, mut luggage: Luggage) -> Task<Message> {
        let carried = luggage.take_pin();
        let mut done = self.adopt(luggage);
        if let Some(carried) = carried.filter(|_| done) {
            let data = self.store.as_ref().and_then(Store::folder);
            done = data.is_some_and(|data| pin::unpack(&data, carried).is_ok());
        }
        if done {
            self.guide = None;
        }
        self.tell_carried(done, false);
        self.recall()
    }
}

#[cfg(test)]
mod tests {
    use nekoyobu_storage::{Bond, Friend};

    use super::super::tests::app;
    use super::super::{Carry, CarryMessage, RecoveryMessage};
    use super::*;

    fn say(app: &mut App, message: VaultMessage) {
        let _ = app.update(Message::Vault(message));
    }

    /// Um programa com pasta própria e os servidores deste teste.
    fn someone(name: &str, folder: &str, servers: &[String]) -> (App, std::path::PathBuf) {
        let id = std::process::id();
        let folder = std::env::temp_dir().join(format!("turma-cofre-{folder}-{id}"));
        let _ = std::fs::remove_dir_all(&folder);
        let mut app = app(name);
        app.servers = servers.to_vec();
        app.store = Some(Store::at(&folder));
        (app, folder)
    }

    /// O QR leva só um código. O perfil espera no ponto de encontro, e some de lá ao ser lido ou ao fechar.
    #[test]
    fn a_code_on_the_screen_links_another_device() {
        let server = nekoyobu_meeting_point::Server::start();
        let servers = [server.address.clone()];
        let (mut ana, old) = someone("Ana", "qr-mesa", &servers);
        let seed = ana.seed.unwrap();
        let secret = nekoyobu_network::PublicKey(seed).to_string();
        ana.store.as_ref().unwrap().adopt(&secret).unwrap();
        let links = ana.computers.first(seed, "aqui");
        assert!(ana.set_links(links));
        let carry = |app: &mut App, message| {
            run(app, |app| app.update(Message::Carry(message)));
        };
        let shows = |ana: &mut App| {
            carry(ana, CarryMessage::Link);
            carry(ana, CarryMessage::Name("Celular".into()));
            carry(ana, CarryMessage::Show);
            match &ana.carrying {
                Carry::Showing { code, .. } => code.clone(),
                other => panic!("{other:?}"),
            }
        };
        let code = shows(&mut ana);
        assert_eq!(ana.computers.shown.all.len(), 2);
        assert!(!ana.settings.interface.lent.is_empty());
        let there = |code: &str| matches!(Vault::of(code).unwrap().find(&servers), Found::Here(_));
        assert!(there(&code));

        // O outro entra com o código, e passa a ser um dispositivo da conta, sem poder mudar a lista.
        let (mut phone, new) = someone("", "qr-celular", &servers);
        phone.settings.interface.nickname.clear();
        let _ = phone.update(Message::Vault(VaultMessage::Rescue));
        say(&mut phone, VaultMessage::Code(code.clone()));
        run(&mut phone, |phone| phone.vault(VaultMessage::Enter));
        assert_eq!(phone.identity.as_ref().unwrap().key(), ana.identity.as_ref().unwrap().key());
        assert!(phone.computers.shown.all.len() == 2 && !phone.computers.shown.is_main);
        let start = Instant::now();
        while there(&code) {
            assert!(start.elapsed() < Duration::from_secs(10), "continuou lá depois de lido");
            std::thread::sleep(Duration::from_millis(20));
        }

        // Sem ninguém ler, fechar o quadro o apaga.
        let code = shows(&mut ana);
        assert!(there(&code));
        carry(&mut ana, CarryMessage::Close);
        run(&mut ana, App::follow_left_profile);
        assert!(!there(&code) && ana.settings.interface.lent.is_empty());
        drop((ana, phone));
        for folder in [old, new] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// A conta nasce no celular, e o código que ele mostra a traz para este computador, sem PIN nem arquivo.
    #[test]
    fn an_account_born_on_the_phone_comes_to_the_computer() {
        use nekoyobu_mobile::{App as Phone, Ask};
        let server = nekoyobu_meeting_point::Server::start();
        let servers = [server.address.clone()];
        let (mut desk, here) = someone("", "nasce-mesa", &servers);
        desk.settings.interface.nickname.clear();
        let there = here.with_extension("celular");
        let _ = std::fs::remove_dir_all(&there);
        std::fs::create_dir_all(&there).unwrap();
        let mut phone = Phone::at(server.address.clone());
        // Ao lado dela fica quando nasceu a última conta: as provas não dividem esse lugar.
        let folder = there.join("Data").to_str().unwrap().to_owned();
        phone.answer(Ask::Open {
            folder,
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        phone.answer(Ask::Create { name: "Ana".into(), device: "Moto".into() });
        phone.answer(Ask::Fold);
        phone.answer(Ask::Lend { name: "Mesa".into(), code: String::new() });
        let start = Instant::now();
        let shown = loop {
            let shown = phone.answer(Ask::Look);
            if shown.paper.is_some() {
                break shown;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "{shown:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        let _ = desk.update(Message::Vault(VaultMessage::Rescue));
        say(&mut desk, VaultMessage::Code(shown.paper.unwrap().code));
        run(&mut desk, |desk| desk.vault(VaultMessage::Enter));
        assert_eq!(desk.code, Some(shown.me.unwrap().id));
        assert_eq!(desk.settings.interface.nickname, "Ana");
        let names: Vec<_> =
            desk.computers.shown.all.iter().map(|(_, it, here)| (&*it.name, *here)).collect();
        assert_eq!(names, [("Moto", false), ("Mesa", true)]);
        drop((desk, phone));
        for folder in [here, there] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// O app do celular, de verdade, lê os quadradinhos: vira a mesma conta, e entra nas salas com ela.
    #[test]
    fn the_phone_app_reads_the_squares_and_is_the_same_person() {
        use nekoyobu_mobile::{App as Phone, Ask, Shown, Stage as Place, Trouble};
        use nekoyobu_network::{Network, Room, Sink};
        struct Deaf;
        impl Sink for Deaf {
            fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
                0
            }
        }
        fn until(phone: &mut Phone, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
            let start = Instant::now();
            loop {
                let shown = phone.answer(Ask::Look);
                if done(&shown) {
                    return shown;
                }
                assert!(
                    start.elapsed() < Duration::from_secs(20),
                    "não aconteceu: {what} {shown:?}"
                );
                std::thread::sleep(Duration::from_millis(10));
            }
        }
        nekoyobu_audio::silence();
        let server = nekoyobu_meeting_point::Server::start();
        let servers = [server.address.clone()];
        let (mut ana, old) = someone("Ana", "app-mesa", &servers);
        let seed = ana.seed.unwrap();
        let secret = nekoyobu_network::PublicKey(seed).to_string();
        ana.store.as_ref().unwrap().adopt(&secret).unwrap();
        ana.settings.interface.phrase = "Já volto".into();
        let links = ana.computers.first(seed, "aqui");
        assert!(ana.set_links(links));
        for message in
            [CarryMessage::Link, CarryMessage::Name("Celular".into()), CarryMessage::Show]
        {
            run(&mut ana, |app| app.update(Message::Carry(message)));
        }
        let Carry::Showing { code, .. } = &ana.carrying else { panic!("{:?}", ana.carrying) };
        let squares = super::super::carry::Code::words(code);

        let new = old.with_extension("celular");
        let _ = std::fs::remove_dir_all(&new);
        let folder = || Ask::Open {
            folder: new.to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        };
        let mut phone = Phone::at(server.address.clone());
        assert_eq!(phone.answer(folder()).me, None);
        let bring = |code: &str| Ask::Bring { code: code.to_owned(), recovers: false };
        assert_eq!(phone.answer(bring("qualquer coisa")).trouble, Some(Trouble::BadCode));
        assert!(phone.answer(bring("AAAA-BBBB-CCCC-DDDD")).is_bringing);
        until(&mut phone, "de ninguém", |it| it.trouble == Some(Trouble::BadCode));
        assert!(phone.answer(bring(&squares)).is_bringing);
        let shown = until(&mut phone, "chegar", |it| !it.is_bringing);
        let me = shown.me.expect("a conta");
        assert_eq!((me.name.as_str(), Some(&me.id)), ("Ana", ana.code.as_ref()));
        let devices: Vec<_> = me.devices.iter().map(|it| (&*it.name, it.is_here)).collect();
        assert!(devices.len() == 2 && devices[1] == ("Celular", true) && !devices[0].1);
        let start = Instant::now();
        while Vault::of(code).unwrap().find(&servers) != Found::Nothing {
            assert!(start.elapsed() < Duration::from_secs(10), "continuou lá depois de lido");
            std::thread::sleep(Duration::from_millis(20));
        }
        drop(phone);

        // Fecha e abre: continua sendo ela, e quem está na sala sabe disso.
        let mut phone = Phone::at(server.address.clone());
        assert_eq!(phone.answer(folder()).me, Some(me));
        let network = Network { meeting: servers.to_vec(), ..Network::default() };
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let leo = Room::host("Leo", "Sala", (false, false), network, sinks).unwrap();
        let invite = loop {
            if let Some(invite) = leo.snapshot().invite {
                break invite.to_string();
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        phone.answer(Ask::Join { invite, name: "outro nome".into(), pin: String::new() });
        until(&mut phone, "entrar", |it| it.stage == Place::InCall && it.people.len() == 2);
        let start = Instant::now();
        let key = ana.identity.as_ref().unwrap().key();
        loop {
            let people = leo.snapshot().people;
            if people.iter().any(|it| it.identity == Some(key) && it.phrase == "Já volto") {
                assert_eq!(people[0].name, "Ana");
                break;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "{people:#?}");
            std::thread::sleep(Duration::from_millis(20));
        }
        // Em chamada, a conta não sai. Fora dela, sai, e não sobra nada na pasta.
        assert!(phone.answer(Ask::Forget).me.is_some());
        phone.answer(Ask::Leave);
        assert_eq!(phone.answer(Ask::Forget).me, None);
        assert!(!new.exists() && phone.answer(folder()).me.is_none());
        drop(ana);
        let _ = std::fs::remove_dir_all(old);
    }

    #[test]
    fn a_formatted_computer_gets_the_profile_back() {
        let server = nekoyobu_meeting_point::Server::start();
        let servers = [server.address.clone()];
        let (mut ana, old) = someone("Ana", "velho", &servers);
        let seed = ana.seed.unwrap();
        let secret = nekoyobu_network::PublicKey(seed).to_string();
        ana.store.as_ref().unwrap().adopt(&secret).unwrap();
        ana.settings.friends =
            vec![Friend { code: "LEO".into(), bond: Bond::Friends, ..Friend::default() }];
        let links = ana.computers.first(seed, "aqui");
        assert!(ana.set_links(links) && ana.vault_state() == VaultState::Off);
        // Sem o código confirmado, nada sai daqui.
        let _ = ana.follow_vault();
        assert!(!ana.keeping.is_busy);
        say(&mut ana, VaultMessage::Turn(true));
        let code = ana.recovery.as_ref().unwrap().code.clone();
        let _ = ana.recovery(RecoveryMessage::Check(true));
        let _ = ana.recovery(RecoveryMessage::Repeat(code.clone()));
        let _ = ana.recovery(RecoveryMessage::Keep);
        assert_eq!(ana.vault_state(), VaultState::Waiting);
        let keep = |app: &mut App| {
            app.keeping.next = Instant::now();
            run(app, App::follow_vault);
        };
        keep(&mut ana);
        assert!(matches!(ana.vault_state(), VaultState::Kept(_)));
        // Nada mudou: não manda de novo. Mudou: manda.
        ana.keeping.next = Instant::now();
        let _ = ana.follow_vault();
        assert!(!ana.keeping.is_busy);
        ana.settings.interface.phrase = "de volta".into();
        keep(&mut ana);
        let key = ana.identity.as_ref().unwrap().key();
        drop(ana);

        // Tudo novo. O código errado, o de ninguém, e o certo, digitado de qualquer jeito.
        let (mut new, fresh) = someone("", "novo", &servers);
        new.settings.interface.nickname.clear();
        say(&mut new, VaultMessage::Rescue);
        let attempt = |new: &mut App, code: &str| {
            say(new, VaultMessage::Code(code.into()));
            run(new, |new| new.vault(VaultMessage::Enter));
            new.vault_form.as_ref().and_then(|form| form.trouble)
        };
        assert_eq!(attempt(&mut new, "abc"), Some(VaultTrouble::Wrong));
        assert_eq!(attempt(&mut new, "AAAA-BBBB-CCCC-DDDD"), Some(VaultTrouble::Nothing));
        new.servers = vec!["127.0.0.1:1".into()];
        assert_eq!(attempt(&mut new, &code), Some(VaultTrouble::Offline));
        new.servers = servers.to_vec();
        assert_eq!(attempt(&mut new, &code.to_lowercase().replace('-', " ")), None);
        assert!(new.vault_form.is_none() && new.identity.as_ref().unwrap().key() == key);
        let it = &new.settings;
        assert_eq!((it.interface.nickname.as_str(), it.friends.len()), ("Ana", 1));
        assert_eq!(it.interface.phrase, "de volta");
        // O mesmo código continua mudando a lista, e a cópia continua sendo feita.
        assert!(new.computers.opens(&code) && new.my_vault().is_some());
        keep(&mut new);
        assert!(matches!(new.vault_state(), VaultState::Kept(_)));

        // Desligada, ela some do servidor. O código a liga de novo.
        run(&mut new, |new| new.vault(VaultMessage::Turn(false)));
        assert_eq!(new.vault_state(), VaultState::Off);
        assert_eq!(Vault::of(&code).unwrap().find(&servers), Found::Nothing);
        say(&mut new, VaultMessage::Turn(true));
        say(&mut new, VaultMessage::Code("AAAA-BBBB-CCCC-DDDD".into()));
        say(&mut new, VaultMessage::Enter);
        assert_eq!(new.vault_form.as_ref().unwrap().trouble, Some(VaultTrouble::Wrong));
        say(&mut new, VaultMessage::Code(code));
        say(&mut new, VaultMessage::Enter);
        assert!(new.vault_form.is_none() && new.vault_state() == VaultState::Waiting);
        drop(new);
        let _ = (std::fs::remove_dir_all(old), std::fs::remove_dir_all(fresh));
    }

    /// Faz o que a tarefa faria com a janela aberta, até a resposta chegar.
    fn run(app: &mut App, start: impl FnOnce(&mut App) -> Task<Message>) {
        use iced::futures::StreamExt;
        let task = start(app);
        let Some(mut stream) = iced_test::runtime::task::into_stream(task) else { return };
        while let Some(action) = iced::futures::executor::block_on(stream.next()) {
            if let iced_test::runtime::Action::Output(message) = action {
                let _ = app.update(message);
            }
        }
    }
}
