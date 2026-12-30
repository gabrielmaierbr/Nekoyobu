//! A conta neste celular: vem do computador, por um código que ele mostra, e fica na pasta do app.

use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_core::devices::linked;
use nekoyobu_core::luggage::Luggage;
use nekoyobu_core::people::{blocked, known};
use nekoyobu_hub::Key;
use nekoyobu_network::{Found, Identity, Linked, Network, PublicKey, Roster, Vault, shown_id};
use nekoyobu_storage::{Bond, Settings, Store};
use serde::Serialize;

use crate::Trouble;

/// Um dispositivo da conta.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Device {
    pub name: String,
    pub is_here: bool,
}

/// Quem eu sou, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Me {
    pub name: String,
    pub id: String,
    pub devices: Vec<Device>,
}

pub struct Account {
    store: Store,
    pub settings: Settings,
    pub seed: [u8; 32],
    identity: Arc<Identity>,
    /// Por onde um servidor reconhece este celular.
    device: String,
    linked: Option<Arc<Linked>>,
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
        let devices = links
            .iter()
            .flat_map(|links| &links.computers)
            .map(|it| Device { name: it.name.clone(), is_here: Some(&it.key) == here.as_ref() });
        let me = Me {
            name: settings.interface.nickname.trim().to_owned(),
            id: shown_id(identity.key()),
            devices: devices.collect(),
        };
        let device = store.device()?;
        Some(Self { store, settings, seed, identity, device, linked, me })
    }

    /// Tira a conta deste celular. Na lista dela, ele continua até alguém o desvincular.
    pub fn forget(folder: &Path) -> bool {
        std::fs::remove_dir_all(folder).is_ok()
    }

    /// A chave com que falo com os servidores.
    pub fn hub_key(&self) -> Option<Key> {
        Some(Key::from_seed(self.seed)?.on_device(&self.device).linked_by(self.linked.clone()))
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
        let _ = self.store.save(&self.settings);
        self.settings.interface.nickname.trim().clone_into(&mut self.me.name);
    }

    pub fn photo(&self) -> Option<String> {
        self.store.photo().map(|photo| STANDARD.encode(photo))
    }

    /// Com ela, os outros sabem quem entrou.
    pub fn dress(&self, network: Network) -> Network {
        let blocked: Vec<_> =
            blocked(&self.settings.people).into_iter().map(|(key, _)| key).collect();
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
pub struct Bringing(Receiver<Result<Vec<u8>, Trouble>>, Vault);

impl Bringing {
    pub fn start(words: &str, servers: Vec<String>) -> Result<Self, Trouble> {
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
        Ok(Self(receiver, vault))
    }

    /// `None` enquanto não chega.
    pub fn look(&self) -> Option<Result<Vec<u8>, Trouble>> {
        match self.0.try_recv() {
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
        // O código de recuperação acha a cópia da conta: ela não põe este celular na lista.
        if !luggage.is_link() {
            return Err(Trouble::NotForLinking);
        }
        let saved = luggage.settle(&Store::at(folder)).and_then(|_| Account::open(folder));
        let account = saved.filter(|it| it.linked.is_some()).ok_or(Trouble::NotSaved)?;
        std::thread::spawn(move || self.1.forget(&servers));
        Ok(account)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_squares_are_read_as_a_code() {
        assert_eq!(code(" Nekoyobu:perfil:AAAA-BBBB "), "AAAA-BBBB");
        assert_eq!(code("AAAA BBBB"), "AAAA BBBB");
        assert!(Bringing::start("https://exemplo.com", Vec::new()).is_err());
    }
}
