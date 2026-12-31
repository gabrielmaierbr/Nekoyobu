//! Leva o perfil para outro computador: ID, nome, foto, amigos, bloqueios e salas.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use iced::{Task, clipboard};
pub use nekoyobu_core::luggage::Luggage;
use nekoyobu_network::{Roster, Vault, clean_name, code, new_code};
use nekoyobu_storage::{Links, Store, pin, place, profiles};

use super::alerts::Topic;
use super::looks::Looks;
use super::{App, Message, Stage, blocked, dialog, in_background};
use crate::portraits::Made;
use crate::stickers;

/// Como termina o nome do arquivo. O outro nome também abre.
const KIND: &str = brand::NOW.file;
/// Muito acima de qualquer perfil, com a foto animada.
const MOST: u64 = 32 * 1024 * 1024;
/// Quanto vai da coleção de stickers.
const STICKERS: usize = 10 * 1024 * 1024;

#[derive(Debug, Clone)]
pub enum CarryMessage {
    Export,
    /// Dá um nome ao computador que vai ser vinculado.
    Link,
    Name(String),
    /// O código de recuperação, que muda a lista.
    Key(String),
    /// Salva o arquivo que o vincula.
    Make,
    /// Ou mostra o código que o outro lê.
    Show,
    /// O perfil está à espera do outro, com este código. `None` se não deu.
    Shown(Option<String>),
    /// Ninguém mais vai lê-lo: este foi apagado de lá, ou não deu.
    Returned(Option<String>),
    /// Salvo, com o código que o abre. `None` se não deu.
    Saved(Option<String>),
    Copy,
    Import,
    /// O arquivo escolhido. `None` se não deu para ler.
    Read(Option<Arc<Vec<u8>>>),
    Code(String),
    Open,
    Close,
}

/// Em que pé está.
#[derive(Debug, Clone, Default)]
pub enum Carry {
    #[default]
    Idle,
    Naming {
        name: String,
        /// O código de recuperação, se a lista o pede.
        key: String,
        is_wrong: bool,
        /// Deixando o perfil à espera do outro.
        is_busy: bool,
    },
    /// O outro dispositivo lê isto, ou alguém digita o código nele.
    Showing {
        code: String,
        picture: Code,
        since: Instant,
    },
    Saved {
        code: String,
        copied: Option<Instant>,
        /// Vincula um computador. Senão, é uma cópia da conta.
        links: bool,
    },
    Opening {
        file: Arc<Vec<u8>>,
        code: String,
        is_wrong: bool,
    },
}

/// O código, em quadradinhos.
#[derive(Clone)]
pub struct Code(pub Rc<iced::widget::qr_code::Data>);

impl std::fmt::Debug for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Code")
    }
}

impl Code {
    /// O que o celular lê: de quem é o código, para outro programa não o confundir, e ele.
    pub fn words(code: &str) -> String {
        format!("{}:perfil:{code}", brand::NOW.name)
    }

    pub fn of(code: &str) -> Option<Self> {
        iced::widget::qr_code::Data::new(Self::words(code)).ok().map(|it| Self(Rc::new(it)))
    }
}

/// Quanto o código fica à vista.
const SHOWN: std::time::Duration = std::time::Duration::from_secs(10 * 60);
/// Sem internet, tenta apagar de novo depois disto.
const AGAIN: std::time::Duration = std::time::Duration::from_secs(60);

/// Pergunta qual é o arquivo, e o lê. `None` se não deu. Desistir não responde nada.
pub fn choose(main: Option<iced::window::Id>) -> Task<Option<Arc<Vec<u8>>>> {
    let chosen = dialog(main, |dialog| {
        dialog.add_filter(brand::NOW.name, &brand::ALL.map(|it| it.file)).pick_file()
    });
    chosen.and_then(|chosen| {
        let path = PathBuf::from(chosen.path());
        in_background(move || {
            let is_small = std::fs::metadata(&path).ok()?.len() <= MOST;
            is_small.then(|| std::fs::read(path).ok()).flatten().map(Arc::new)
        })
        .map(Option::flatten)
    })
}

impl App {
    /// Vincular, exportar ou importar, no meio do caminho.
    pub(super) const fn is_carrying(&self) -> bool {
        !matches!(self.carrying, Carry::Idle)
    }

    pub(super) fn stop_carrying(&mut self) -> bool {
        !matches!(std::mem::take(&mut self.carrying), Carry::Idle)
    }

    pub(super) fn carry(&mut self, message: CarryMessage) -> Task<Message> {
        match message {
            CarryMessage::Export => {
                self.new_links = None;
                let luggage = self.luggage();
                return self.save_luggage(luggage);
            }
            CarryMessage::Link if self.computers.is_full() => {
                let words = (self.t().settings.link_full)(&Roster::MOST.to_string());
                self.news = Topic::Trouble.tell(words);
            }
            CarryMessage::Link => {
                let (name, key) = Default::default();
                self.carrying = Carry::Naming { name, key, is_wrong: false, is_busy: false };
            }
            CarryMessage::Name(typed) => {
                if let Carry::Naming { name, .. } = &mut self.carrying {
                    *name = typed.chars().take(32).collect();
                }
            }
            CarryMessage::Key(typed) => {
                if let Carry::Naming { key, is_wrong, .. } = &mut self.carrying {
                    (*key, *is_wrong) = (typed, false);
                }
            }
            CarryMessage::Show => {
                let Some(theirs) = self.make_links() else { return Task::none() };
                let copies = self.light_luggage(theirs, false);
                let all = copies.zip(new_code()).and_then(|(all, code)| {
                    let vault = Vault::of(&code)?;
                    Some((vault.pack(all, super::now())?, vault, code))
                });
                let Some((sealed, vault, code)) = all else {
                    return self.carry(CarryMessage::Saved(None));
                };
                if let Carry::Naming { is_busy, .. } = &mut self.carrying {
                    *is_busy = true;
                }
                // Salvo antes de ir: se o programa fechar agora, ao abrir ele o apaga de lá.
                self.settings.interface.lent = vault.saved();
                self.persist();
                let servers = self.servers.clone();
                return in_background(move || vault.keep(&servers, &sealed).then_some(code))
                    .map(|code| Message::Carry(CarryMessage::Shown(code.flatten())));
            }
            CarryMessage::Shown(code) => {
                // Desistiu enquanto ele ia: some sozinho, logo adiante.
                if !matches!(self.carrying, Carry::Naming { is_busy: true, .. }) {
                    self.new_links = None;
                    return Task::none();
                }
                let shown = code.and_then(|code| Some((Code::of(&code)?, code)));
                let links = self.new_links.take();
                let (Some((picture, code)), Some(links)) = (shown, links) else {
                    self.carrying = Carry::Idle;
                    return self.carry(CarryMessage::Saved(None));
                };
                if !self.set_links(Some(links)) {
                    self.carrying = Carry::Idle;
                    return self.carry(CarryMessage::Saved(None));
                }
                self.carrying = Carry::Showing { code, picture, since: Instant::now() };
            }
            CarryMessage::Returned(gone) => {
                self.lent_tried = Some(Instant::now());
                // Outro pode ter ido para lá nesse meio-tempo.
                if gone.is_some_and(|gone| gone == self.settings.interface.lent) {
                    self.settings.interface.lent.clear();
                    self.lent_tried = None;
                    self.persist();
                }
            }
            CarryMessage::Make => {
                let Some(theirs) = self.make_links() else { return Task::none() };
                let theirs = theirs.map(Some);
                let luggage = theirs.and_then(|theirs| self.luggage_with(theirs, false));
                return self.save_luggage(luggage);
            }
            // Só vale depois de o arquivo existir: antes, a lista teria um computador que ninguém usa.
            CarryMessage::Saved(Some(code)) => {
                let links = self.new_links.take();
                let is_link = links.is_some();
                if links.is_some_and(|links| !self.set_links(Some(links))) {
                    return self.carry(CarryMessage::Saved(None));
                }
                self.carrying = Carry::Saved { code, copied: None, links: is_link };
            }
            CarryMessage::Saved(None) | CarryMessage::Read(None) => {
                self.news = Topic::Trouble.tell(self.t().settings.carry_failed);
            }
            CarryMessage::Copy => {
                if let Carry::Saved { code, copied, .. } = &mut self.carrying {
                    *copied = Some(Instant::now());
                    return clipboard::write(code.clone());
                }
            }
            CarryMessage::Import => {
                return choose(self.main).map(|file| Message::Carry(CarryMessage::Read(file)));
            }
            CarryMessage::Read(Some(file)) => {
                self.carrying = Carry::Opening { file, code: String::new(), is_wrong: false };
            }
            CarryMessage::Code(typed) => {
                if let Carry::Opening { code, is_wrong, .. } = &mut self.carrying {
                    (*code, *is_wrong) = (typed, false);
                }
            }
            CarryMessage::Open => {
                let Carry::Opening { file, code, .. } = &self.carrying else {
                    return Task::none();
                };
                let Some(luggage) = Luggage::open(file, code) else {
                    if let Carry::Opening { is_wrong, .. } = &mut self.carrying {
                        *is_wrong = true;
                    }
                    return Task::none();
                };
                return self.receive(luggage);
            }
            CarryMessage::Close => self.carrying = Carry::Idle,
        }
        Task::none()
    }

    /// A lista com o dispositivo que está sendo nomeado. A minha espera em `new_links`, e volta a dele, se
    /// deu. `None` com o código de recuperação errado.
    #[allow(clippy::option_option)]
    fn make_links(&mut self) -> Option<Option<Links>> {
        let Carry::Naming { name, key, is_wrong, .. } = &mut self.carrying else { return None };
        if !self.computers.opens(key) {
            *is_wrong = true;
            return None;
        }
        let key = key.clone();
        let (name, here) = (clean_name(name), self.t().settings.link_here);
        let both = self.seed.and_then(|seed| self.computers.with(seed, (&name, here), &key));
        let (mine, theirs) = both.unzip();
        self.new_links = mine;
        Some(theirs)
    }

    /// O perfil que esperava por outro dispositivo é apagado quando o código sai da tela.
    pub(super) fn follow_left_profile(&mut self) -> Task<Message> {
        if let Carry::Showing { since, .. } = &self.carrying
            && since.elapsed() > SHOWN
        {
            self.carrying = Carry::Idle;
        }
        let is_shown = match &self.carrying {
            Carry::Showing { .. } => true,
            Carry::Naming { is_busy, .. } => *is_busy,
            _ => false,
        };
        let is_early = self.lent_tried.is_some_and(|at| at.elapsed() < AGAIN);
        if is_shown || is_early || self.gate.is_some() {
            return Task::none();
        }
        let Some(vault) = Vault::read(&self.settings.interface.lent) else { return Task::none() };
        self.lent_tried = Some(Instant::now());
        let servers = self.servers.clone();
        in_background(move || vault.forget(&servers).then(|| vault.saved()))
            .map(|gone| Message::Carry(CarryMessage::Returned(gone.flatten())))
    }

    /// O arquivo e o código. `None` quando a identidade não está guardada.
    pub(super) fn luggage(&self) -> Option<(Vec<u8>, String)> {
        self.luggage_with(self.computers.links.clone(), true)
    }

    fn save_luggage(&mut self, luggage: Option<(Vec<u8>, String)>) -> Task<Message> {
        let Some((file, code)) = luggage else {
            return self.carry(CarryMessage::Saved(None));
        };
        let (file, code) = (Arc::new(file), Arc::new(code));
        let chosen = dialog(self.main, |dialog| {
            dialog
                .set_file_name(format!("perfil.{KIND}"))
                .add_filter(brand::NOW.name, &[KIND])
                .save_file()
        });
        chosen.and_then(move |chosen| {
            let (path, file) = (PathBuf::from(chosen.path()), file.clone());
            let code = code.clone();
            in_background(move || std::fs::write(path, &*file).ok().map(|()| code.to_string()))
                .map(|code| Message::Carry(CarryMessage::Saved(code.flatten())))
        })
    }

    /// Para a cópia na internet, da mais completa à menor.
    pub(super) fn light_luggage(
        &self,
        links: Option<Links>,
        is_copy: bool,
    ) -> Option<Vec<Vec<u8>>> {
        let store = self.store.as_ref()?;
        Luggage::of(store, &self.settings, links, is_copy, Vec::new())?.light()
    }

    /// Aparece como no arquivo, no que ele não for mais velho que o daqui.
    fn wear_luggage(&mut self, luggage: &mut Luggage) {
        let made = |(photo, motion)| Made { photo, motion };
        let worn = luggage.wear(&mut self.settings);
        if let Some(photo) = worn.photo {
            self.change_photo(Some(made(photo)));
        }
        if let Some(banner) = worn.banner {
            self.change_banner(Some(made(banner)));
        }
        if let Some(effect) = worn.effect {
            self.change_effect(Some(made(effect)));
        }
        self.settings.interface.looks = worn.looks;
    }

    pub(super) fn luggage_with(
        &self,
        links: Option<Links>,
        is_copy: bool,
    ) -> Option<(Vec<u8>, String)> {
        let store = self.store.as_ref()?;
        let stickers = store.folder().map(|data| stickers::pack(&data, STICKERS));
        let stickers = stickers.unwrap_or_default();
        Luggage::of(store, &self.settings, links, is_copy, stickers)?.seal()
    }

    /// Um arquivo aberto com um perfil em uso. Só a mesma conta se junta a ele: outra vira outro
    /// perfil, e o de agora fica inteiro.
    pub(super) fn receive(&mut self, luggage: Luggage) -> Task<Message> {
        // Em uma chamada, os outros me conhecem por quem eu sou agora.
        let came = luggage.identity().filter(|_| !matches!(self.stage, Stage::Call(_)));
        let Some((_, came)) = came else {
            return self.carry(CarryMessage::Read(None));
        };
        if self.identity.as_ref().is_some_and(|mine| mine.key() == came.key()) {
            let is_link = luggage.is_link();
            let done = self.adopt(luggage);
            self.carrying = Carry::Idle;
            self.tell_carried(done, is_link);
            return self.recall();
        }
        let Some(id) = place::root().and_then(|root| profiles::create(&root).ok()) else {
            return self.carry(CarryMessage::Read(None));
        };
        let left = self.leave_profile();
        Task::batch([left, self.arrive_with(&id, luggage)])
    }

    /// Entra no perfil recém-criado `id`, que passa a ser o que veio no arquivo, com o PIN dele.
    pub(super) fn arrive_with(&mut self, id: &str, mut luggage: Luggage) -> Task<Message> {
        let entered = self.enter_profile(id);
        let (carried, is_link) = (luggage.take_pin(), luggage.is_link());
        let mut done = self.adopt(luggage);
        if let Some(carried) = carried.filter(|_| done) {
            let data = self.store.as_ref().and_then(Store::folder);
            done = data.is_some_and(|data| pin::unpack(&data, carried).is_ok());
        }
        self.tell_carried(done, is_link);
        Task::batch([entered, self.recall()])
    }

    pub(super) fn tell_carried(&mut self, done: bool, is_link: bool) {
        let t = &self.t().settings;
        let words = match (done, is_link) {
            (false, _) => t.carry_failed,
            (true, true) => t.link_done,
            (true, false) => t.carry_done,
        };
        self.news = Topic::done(done).tell(words);
    }

    /// O perfil aberto passa a ser quem veio no arquivo. Falso, e nada muda, se ele não servir.
    pub(super) fn adopt(&mut self, mut luggage: Luggage) -> bool {
        // Em uma chamada, os outros me conhecem por quem eu era.
        if matches!(self.stage, Stage::Call(_)) {
            return false;
        }
        let Some((secret, identity)) = luggage.identity() else {
            return false;
        };
        if self.store.as_ref().is_none_or(|store| store.adopt(luggage.secret()).is_err()) {
            return false;
        }
        for thread in self.circle.close() {
            let _ = thread.join();
        }
        // De outra conta, tudo vem do arquivo. Da mesma, só o que lá for mais novo.
        let known = self.identity.as_ref().is_some_and(|mine| mine.key() == identity.key());
        if !known {
            self.settings.interface.looks.clear();
            self.settings.interface.look_at = 0;
        }
        self.looks = Looks::default();
        self.seed = Some(secret.0);
        self.reopen_hubs();
        self.code = Some(code(identity.key()));
        self.identity = Some(Arc::new(identity));
        self.circle.erased.clear();
        // A lista que valia aqui era a da outra conta. Da mesma, um arquivo sem lista não a tira.
        if !known || luggage.has_links() {
            self.set_links(luggage.take_links());
        }
        self.wear_luggage(&mut luggage);
        luggage.unpack_into(&mut self.settings);
        self.blocked = blocked(&self.settings.people);
        if let Some(data) = self.store.as_ref().and_then(Store::folder) {
            stickers::unpack(&data, &luggage.take_stickers());
            self.stickers = None;
        }
        self.persist();
        true
    }
}

#[cfg(test)]
mod tests {
    use nekoyobu_network::PublicKey;
    use nekoyobu_storage::{Friend, KnownPerson, SavedRoom};

    use super::super::tests::app;
    use super::*;

    #[test]
    fn a_profile_moves_to_another_computer() {
        let place = |name: &str| {
            let name = format!("turma-leva-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            folder
        };
        let (old, new) = (place("velho"), place("novo"));
        let mut open = Vec::new();
        for (folder, name) in [(&old, "Ana"), (&new, "Outra")] {
            let mut app = app(name);
            let store = nekoyobu_storage::Store::at(folder);
            app.identity = super::super::identity(Some(&store)).map(|(it, _)| Arc::new(it));
            app.code = app.identity.as_ref().map(|it| code(it.key()));
            app.store = Some(store);
            open.push(app);
        }
        let [ana, other] = &mut open[..] else { unreachable!() };
        let friend = |code: &str, name: &str| Friend {
            code: code.into(),
            name: name.into(),
            ..Friend::default()
        };
        ana.settings.friends = vec![friend("AAAA", "Leo"), friend("BBBB", "Bia")];
        ana.settings.people = vec![KnownPerson {
            key: PublicKey([3; 32]).to_string(),
            blocked: true,
            ..KnownPerson::default()
        }];
        ana.settings.rooms = vec![SavedRoom { key: "sala".into(), ..SavedRoom::default() }];
        other.settings.friends = vec![friend("BBBB", "nome velho"), friend("CCCC", "Zé")];
        ana.settings.interface.phrase = "Já volto".into();
        ana.settings.interface.mood = "ocupado".into();
        ana.settings.interface.show_game = false;
        assert_ne!(ana.code, other.code);

        let (file, code) = ana.luggage().unwrap();
        let _ = other.carry(CarryMessage::Read(Some(Arc::new(file.clone()))));
        let _ = other.carry(CarryMessage::Code("errado".into()));
        let _ = other.carry(CarryMessage::Open);
        assert!(matches!(&other.carrying, Carry::Opening { is_wrong: true, .. }));
        assert_ne!(ana.code, other.code);
        // Abrir daqui criaria um perfil na pasta de verdade: isso é provado em `gate`.
        assert!(other.adopt(Luggage::open(&file, &code.to_lowercase()).unwrap()));
        assert_eq!(ana.code, other.code);
        assert_eq!(other.settings.interface.nickname, "Ana");
        let it = &other.settings.interface;
        assert_eq!(
            (it.phrase.as_str(), it.mood.as_str(), it.show_game),
            ("Já volto", "ocupado", false)
        );
        let names: Vec<_> = other.settings.friends.iter().map(|it| it.name.as_str()).collect();
        assert_eq!(names, ["Leo", "Bia", "Zé"]);
        assert!(other.settings.rooms.len() == 1 && other.blocked.len() == 1);
        // Ao abrir de novo, continua sendo a mesma pessoa.
        let (again, _) = super::super::identity(other.store.as_ref()).unwrap();
        assert_eq!(Some(nekoyobu_network::code(again.key())), ana.code);
        for folder in [old, new] {
            std::fs::remove_dir_all(folder).unwrap();
        }
    }
}
