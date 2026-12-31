//! A conta neste celular: vem do computador, por um código que ele mostra, e fica na pasta do app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use nekoyobu_core::devices::linked;
use nekoyobu_core::journal::{Who, seconds};
use nekoyobu_core::luggage::Luggage;
use nekoyobu_core::people::{blocked, known};
use nekoyobu_core::same_list::{Account as State, News, SameList};
use nekoyobu_core::same_servers;
use nekoyobu_hub::Key;
use nekoyobu_network::{
    Found, Identity, Linked, Mood, Network, PublicKey, Roster, Standing, Vault, shown_id,
};
use nekoyobu_storage::{Bond, KnownRoster, Links, Record, Settings, Store, pin};
use serde::Serialize;

use crate::Trouble;
use crate::pictures::Pictures;

/// Contas de que se guarda a lista de dispositivos. As mais antigas saem.
const MOST_ROSTERS: usize = 300;

/// Um dispositivo da conta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub name: String,
    pub is_here: bool,
    pub key: String,
}

/// Quem eu sou, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Me {
    pub name: String,
    pub id: String,
    pub face: Option<String>,
    /// A animada, quando um servidor já a trouxe.
    pub motion: Option<String>,
    pub devices: Vec<Device>,
    /// A conta começou neste: é por ele que se vinculam e se tiram os outros.
    pub is_main: bool,
    /// Ainda não tem o código de recuperação.
    pub needs_code: bool,
    pub has_pin: bool,
}

pub struct Account {
    folder: PathBuf,
    store: Store,
    pub settings: Settings,
    pub seed: [u8; 32],
    identity: Arc<Identity>,
    /// Por onde um servidor reconhece este celular.
    device: String,
    linked: Option<Arc<Linked>>,
    /// A lista de amigos, igual em todos os dispositivos.
    list: SameList,
    pub me: Me,
}

impl Account {
    /// A que está salva nesta pasta, se houver.
    pub fn open(folder: &Path) -> Option<Self> {
        let store = Store::at(folder);
        let seed = store.secret()?.parse::<PublicKey>().ok()?.0;
        let identity = Arc::new(Identity::from_seed(&seed)?);
        let settings = store.load();
        let links = store.links();
        let linked = links.as_ref().and_then(|links| linked(links, identity.key()));
        let here = linked.as_ref().map(|it| it.device.public().to_string());
        let devices = links.iter().flat_map(|links| &links.computers).map(|it| Device {
            name: it.name.clone(),
            is_here: Some(&it.key) == here.as_ref(),
            key: it.key.clone(),
        });
        let devices: Vec<_> = devices.collect();
        let me = Me {
            name: settings.interface.nickname.trim().to_owned(),
            id: shown_id(identity.key()),
            face: None,
            motion: None,
            is_main: devices.first().is_some_and(|it| it.is_here),
            needs_code: links.as_ref().is_some_and(|it| it.keeper.is_some()),
            has_pin: pin::is_set(folder),
            devices,
        };
        let device = store.device()?;
        let folder = folder.to_owned();
        Some(Self {
            folder,
            store,
            settings,
            seed,
            identity,
            device,
            linked,
            list: SameList::default(),
            me,
        })
    }

    /// Tira a conta deste celular. Na lista dela, ele continua até alguém o desvincular.
    pub fn forget(folder: &Path) -> bool {
        std::fs::remove_dir_all(folder).is_ok()
    }

    pub fn links(&self) -> Option<Links> {
        self.store.links()
    }

    /// As ligações abertas ainda mostram a de antes: ver `App::renew`.
    pub fn set_links(&mut self, links: &Links) -> Result<(), Trouble> {
        self.store.save_links(Some(links)).map_err(|_| Trouble::NotSaved)?;
        self.me.needs_code = links.keeper.is_some();
        Ok(())
    }

    /// O que há nela, para levar a outro dispositivo.
    pub fn luggage(&self, links: Option<Links>, is_copy: bool) -> Option<Luggage> {
        Luggage::of(&self.store, &self.settings, links, is_copy, Vec::new())
    }

    /// A chave com que falo com os servidores.
    pub fn hub_key(&self) -> Option<Key> {
        let me = Key::from_seed(self.seed)?.on_device(&self.device).on_phone();
        Some(me.linked_by(self.linked.clone()))
    }

    pub fn key(&self) -> PublicKey {
        self.identity.key()
    }

    /// Esta lista é da minha conta, vem depois da daqui, e este celular não está nela.
    pub fn is_out(&self, roster: &Roster) -> bool {
        let here = self.linked.as_ref();
        roster.is_from(self.key())
            && here.is_some_and(|it| crate::hubs::is_out(roster, &it.roster, it.device.public()))
    }

    /// Não deu para salvar: vale até o app fechar.
    pub fn save(&mut self) {
        self.list.mark(&mut self.settings);
        let _ = self.store.save(&self.settings);
        self.settings.interface.nickname.trim().clone_into(&mut self.me.name);
    }

    /// Deixa a minha foto onde a tela a acha.
    pub fn show_photo(&mut self, pictures: &mut Pictures) {
        self.me.face = self.store.photo().and_then(|photo| pictures.keep(&photo.into()));
    }

    /// Outro dispositivo da conta acabou de se ligar a este.
    pub const fn meet(&mut self) {
        self.list.meet();
    }

    /// Outro dispositivo aberto mudou a lista agora. Verdadeiro se ela mudou aqui também.
    pub fn hear_note(&mut self, page: Vec<u8>) -> bool {
        let (me, blocked) = (self.identity.clone(), blocked(&self.settings.people));
        let state = State { me: &me, blocked: &blocked, servers: &[], is_answering: true };
        let news = self.list.hear(&mut self.settings, &state, page);
        self.leave_servers(&news);
        news.is_new
    }

    /// Lê o que mudou na lista em outro dispositivo, e deixa o que mudou aqui. O que devolve é para contar
    /// já aos que estão abertos.
    pub fn follow_list(&mut self, servers: &[String]) -> News {
        let is_answering = self.linked.is_some();
        let (me, blocked) = (self.identity.clone(), blocked(&self.settings.people));
        let state = State { me: &me, blocked: &blocked, servers, is_answering };
        let news = self.list.follow(&mut self.settings, &state);
        self.leave_servers(&news);
        news
    }

    /// Saí deles em outro dispositivo.
    fn leave_servers(&mut self, news: &News) {
        self.settings.servers.retain(|saved| !same_servers::leaves(saved, &news.leaves));
    }

    /// Onde ficam as conversas.
    pub fn record(&self) -> Record {
        Record::at(&self.folder)
    }

    pub fn who(&self) -> Who {
        crate::circle::myself(&self.me.name, self.key())
    }

    pub fn blocked(&self) -> Vec<PublicKey> {
        blocked(&self.settings.people).into_iter().map(|(key, _)| key).collect()
    }

    /// A lista de dispositivos de outra conta. Já veio conferida.
    pub fn know(&mut self, key: PublicKey, roster: Roster) {
        let mut all = self.store.rosters();
        let hex = key.to_string();
        let old = all.iter().position(|it| it.key == hex);
        let known = old.and_then(|at| serde_json::from_str::<Roster>(&all[at].roster).ok());
        if known.is_some_and(|known| !roster.follows(&known, seconds())) {
            return;
        }
        let Ok(roster) = serde_json::to_string(&roster) else { return };
        old.map(|at| all.remove(at));
        all.push(KnownRoster { key: hex, roster });
        let over = all.len().saturating_sub(MOST_ROSTERS);
        all.drain(..over);
        let _ = self.store.save_rosters(all);
    }

    /// Como apareço para os amigos.
    pub fn standing(&self) -> Standing {
        let mood = Mood::from_code(&self.settings.interface.mood);
        Standing { mood, on_phone: true, ..Standing::default() }
    }

    /// Com ela, os outros sabem quem entrou.
    pub fn dress(&self, network: Network) -> Network {
        let blocked = self.blocked();
        let friends = self.settings.friends.iter().filter(|it| it.bond == Bond::Friends);
        let friends = friends.map(|it| &it.key);
        let checked = self.settings.people.iter().filter(|it| it.checked).map(|it| &it.key);
        let close = friends.chain(checked).filter_map(|key| key.parse().ok());
        let rosters =
            self.store.rosters().into_iter().filter_map(|it| {
                Some((it.key.parse().ok()?, serde_json::from_str(&it.roster).ok()?))
            });
        Network {
            identity: Some(self.identity.clone()),
            linked: self.linked.clone(),
            known: known(&self.settings.people, &self.settings.friends),
            close: close.filter(|key| !blocked.contains(key)).collect(),
            blocked,
            photo: self.store.photo().map(Into::into),
            phrase: self.settings.interface.phrase.clone(),
            presence: self.standing(),
            is_phone: true,
            rosters: rosters.collect(),
            ..network
        }
    }
}

/// O que o computador mostra em quadradinhos, ou o código que alguém digitou.
fn code(words: &str) -> &str {
    let words = words.trim();
    let mark =
        brand::ALL.iter().find_map(|it| words.strip_prefix(it.name)?.strip_prefix(":perfil:"));
    mark.unwrap_or(words)
}

/// A conta a caminho.
pub struct Bringing {
    came: Receiver<Result<Vec<u8>, Trouble>>,
    vault: Vault,
    recovers: bool,
}

impl Bringing {
    pub fn start(words: &str, recovers: bool, servers: Vec<String>) -> Result<Self, Trouble> {
        let vault = Vault::of(code(words)).ok_or(Trouble::BadCode)?;
        let (sender, receiver) = channel();
        let place = vault.clone();
        std::thread::spawn(move || {
            sender.send(match place.find(&servers) {
                Found::Here(content) => Ok(content),
                Found::Nothing => Err(Trouble::BadCode),
                Found::Unreachable => Err(Trouble::Offline),
            })
        });
        Ok(Self { came: receiver, vault, recovers })
    }

    /// `None` enquanto não chega.
    pub fn look(&self) -> Option<Result<Vec<u8>, Trouble>> {
        match self.came.try_recv() {
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(Trouble::Offline)),
            Ok(result) => Some(result),
        }
    }

    /// Salva o que chegou nesta pasta, e o apaga de onde esperava: já não serve a ninguém.
    pub fn settle(
        self,
        content: &[u8],
        folder: &Path,
        servers: Vec<String>,
    ) -> Result<Account, Trouble> {
        let luggage: Luggage = serde_json::from_slice(content).map_err(|_| Trouble::BadCode)?;
        // O código de recuperação acha a cópia da conta: ela não põe este celular na lista, e toma o lugar do
        // dispositivo de antes.
        let is_link = luggage.is_link();
        if !is_link && !self.recovers {
            return Err(Trouble::NotForLinking);
        }
        let account = Self::adopt(luggage, folder)?;
        if is_link {
            std::thread::spawn(move || self.vault.forget(&servers));
        }
        Ok(account)
    }

    /// A conta passa a ser a deste celular.
    pub fn adopt(luggage: Luggage, folder: &Path) -> Result<Account, Trouble> {
        let saved = luggage.settle(&Store::at(folder)).and_then(|_| Account::open(folder));
        saved.filter(|it| it.linked.is_some()).ok_or(Trouble::NotSaved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_squares_are_read_as_a_code() {
        assert_eq!(code(" Nekoyobu:perfil:AAAA-BBBB "), "AAAA-BBBB");
        assert_eq!(code("AAAA BBBB"), "AAAA BBBB");
        assert!(Bringing::start("https://exemplo.com", false, Vec::new()).is_err());
    }
}
