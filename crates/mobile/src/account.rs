//! A conta neste celular: vem do computador, por um código que ele mostra, e fica na pasta do app.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

use nekoyobu_core::devices::{self, Heard, linked};
use nekoyobu_core::farewell::{self, Leaving};
use nekoyobu_core::journal::{Who, seconds};
use nekoyobu_core::luggage::Luggage;
use nekoyobu_core::people::{blocked, known};
use nekoyobu_core::same_list::{Account as State, News, SameList};
use nekoyobu_core::same_talks::{self, SameTalks};
use nekoyobu_core::trust;
use nekoyobu_core::{looks, same_more, same_servers};
use nekoyobu_hub::{Face, Key, sha256};
use nekoyobu_network::{
    Award, Found, Identity, Linked, Look, Medals, Mood, Nap, Network, PublicKey, Roster, Rosters,
    Standing, Tidings, Vault, clean_name, clean_phrase, shown_id,
};
use nekoyobu_storage::{KnownRoster, Links, Record, Settings, Stamp, Store, pin};
use serde::{Deserialize, Serialize};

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
    /// A conta começou neste.
    pub is_main: bool,
    /// Este vincula e tira os outros.
    pub can_manage: bool,
    /// Ou quando vai poder, em segundos desde 1970.
    pub manages_from: Option<u64>,
    /// Ainda não tem o código de recuperação.
    pub needs_code: bool,
    pub has_pin: bool,
    /// Quando a conta some, em segundos desde 1970, se pediram a exclusão.
    pub leaves_at: Option<u64>,
    pub phrase: String,
    /// O status que escolhi.
    pub mood: &'static str,
    /// As minhas insígnias.
    pub medals: Vec<Award>,
}

/// O que se muda do meu perfil. O que não vem fica como está.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct Words {
    pub name: Option<String>,
    pub phrase: Option<String>,
    pub mood: Option<String>,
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
    links: Option<Links>,
    /// A lista de dispositivos mudou em outro, e as ligações abertas ainda mostram a de antes.
    pub has_news: bool,
    /// O que as ligações olham para saber se poupam o aparelho.
    pub nap: Nap,
    /// Outro me tirou dela.
    pub is_unlinked: bool,
    /// O dia de excluir a conta chegou: daqui não sai mais nada para os outros dispositivos.
    pub is_leaving: bool,
    /// A lista de amigos, igual em todos os dispositivos.
    list: SameList,
    pub medals: Medals,
    /// A minha foto, e a animada.
    pub photo: Look,
    pub me: Me,
}

impl Account {
    /// A que está salva nesta pasta, se houver.
    pub fn open(folder: &Path) -> Option<Self> {
        let store = Store::at(folder);
        let seed = store.secret()?.parse::<PublicKey>().ok()?.0;
        let identity = Arc::new(Identity::from_seed(&seed)?);
        let mut settings = store.load();
        looks::settle(&mut settings.interface);
        let links = store.links();
        let linked = links.as_ref().and_then(|links| linked(links, identity.key()));
        let me = Me {
            name: settings.interface.nickname.trim().to_owned(),
            id: shown_id(identity.key()),
            face: None,
            motion: None,
            is_main: false,
            can_manage: false,
            manages_from: None,
            needs_code: false,
            has_pin: pin::is_set(folder),
            leaves_at: None,
            devices: Vec::new(),
            phrase: String::new(),
            mood: "",
            medals: Vec::new(),
        };
        let mut medals = Medals::default();
        for news in settings.medals.iter().filter_map(|text| serde_json::from_str(text).ok()) {
            medals.learn(news);
        }
        let photo =
            Look { still: store.photo().map(Into::into), motion: store.motion().map(Into::into) };
        let device = store.device()?;
        let folder = folder.to_owned();
        let mut account = Self {
            folder,
            store,
            settings,
            seed,
            identity,
            device,
            linked,
            links,
            has_news: false,
            nap: Nap::default(),
            is_unlinked: false,
            is_leaving: false,
            list: SameList::default(),
            medals,
            photo,
            me,
        };
        account.show_devices();
        account.show();
        Some(account)
    }

    /// Tira a conta deste celular. Na lista dela, ele continua até alguém o desvincular.
    pub fn forget(folder: &Path) -> bool {
        std::fs::remove_dir_all(folder).is_ok()
    }

    pub fn links(&self) -> Option<Links> {
        self.links.clone()
    }

    pub fn linked(&self) -> Option<Arc<Linked>> {
        self.linked.clone()
    }

    /// O pedido para excluir a conta.
    pub fn leaving(&self) -> Option<Leaving> {
        farewell::leaving(self.links.as_ref()?, self.key())
    }

    /// Os que podem usar a conta, e se este pode mudar a lista deles.
    fn show_devices(&mut self) {
        let here = self.linked.as_ref().map(|it| it.device.public().to_string());
        let all = self.links.iter().flat_map(|links| &links.computers).map(|it| Device {
            name: it.name.clone(),
            is_here: Some(&it.key) == here.as_ref(),
            key: it.key.clone(),
        });
        self.me.devices = all.collect();
        self.me.is_main = self.me.devices.first().is_some_and(|it| it.is_here);
        self.me.leaves_at = self.leaving().map(|it| it.due);
        self.me.needs_code = self.links.as_ref().is_some_and(|it| it.keeper.is_some());
        let from = self.links.as_ref().and_then(devices::manages_from);
        self.me.can_manage = from.is_some_and(|from| from <= seconds());
        self.me.manages_from = from.filter(|_| !self.me.can_manage);
    }

    /// As ligações abertas ainda mostram a de antes: ver `App::renew`.
    pub fn set_links(&mut self, links: &Links) -> Result<(), Trouble> {
        self.store.save_links(Some(links)).map_err(|_| Trouble::NotSaved)?;
        self.links = Some(links.clone());
        self.show_devices();
        self.list.touch();
        Ok(())
    }

    /// Outro dispositivo mudou a lista deles, ou trouxe a chave dela.
    fn hear_devices(&mut self, words: &str) {
        let Some(links) = &self.links else { return };
        match devices::hear(links, self.key(), words) {
            Some(Heard::New(links)) => {
                if self.set_links(&links).is_ok() {
                    self.linked = linked(&links, self.key());
                    self.show_devices();
                    self.has_news = true;
                }
            }
            Some(Heard::Out(roster)) => self.is_unlinked |= self.is_out(&roster),
            None => {}
        }
    }

    /// O que há nela, para levar a outro dispositivo.
    pub fn luggage(&self, links: Option<Links>, is_copy: bool) -> Option<Luggage> {
        Luggage::of(&self.store, &self.settings, links, is_copy, Vec::new())
    }

    /// A chave com que falo com os servidores.
    pub fn hub_key(&self) -> Option<Key> {
        let me = Key::from_seed(self.seed)?.on_device(&self.device).on_phone();
        let born = self.settings.born.clone();
        let born = born.map(|(at, signature)| nekoyobu_network::Birth { at, signature });
        Some(me.linked_by(self.linked.clone()).born_at(born))
    }

    pub fn identity(&self) -> Arc<Identity> {
        self.identity.clone()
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
        self.show();
    }

    fn show(&mut self) {
        let it = &self.settings.interface;
        it.nickname.trim().clone_into(&mut self.me.name);
        it.phrase.clone_into(&mut self.me.phrase);
        self.me.mood = Mood::from_code(&it.mood).code();
        self.me.medals = self.medals.shown(self.key());
    }

    /// Passo a aparecer assim, em todos os dispositivos da conta.
    pub fn write(&mut self, words: Words) {
        let it = &mut self.settings.interface;
        if let Some(name) = words.name.map(|it| clean_name(&it)).filter(|it| !it.is_empty()) {
            it.nickname = name;
        }
        if let Some(phrase) = words.phrase {
            it.phrase = clean_phrase(&phrase);
        }
        if let Some(mood) = words.mood {
            Mood::from_code(&mood).code().clone_into(&mut it.mood);
            it.mood_until = None;
        }
        looks::note(it, seconds());
        self.save();
    }

    /// O status tinha um prazo, e ele venceu: não é uma escolha minha.
    pub fn end_mood(&mut self) {
        let it = &mut self.settings.interface;
        if it.mood_until.take_if(|until| *until <= seconds()).is_some() {
            Mood::Online.code().clone_into(&mut it.mood);
            looks::settle(it);
            self.save();
        }
    }

    /// A minha foto, pelo resumo de cada parte.
    pub fn face(&self) -> Option<Face> {
        let motion = self.photo.motion.as_ref().map(|it| sha256(it));
        Some(Face { still: sha256(self.photo.still.as_ref()?), motion })
    }

    /// De quando é a foto daqui. `None` se ela não é a que devia ser: a cópia que vincula vem sem a animada.
    pub fn photo_at(&self) -> Option<u64> {
        let stamp = self.settings.interface.looks.get(looks::PHOTO)?;
        let value = looks::photo_value(self.face().as_ref());
        (stamp.is == sha256(value.as_bytes())).then_some(stamp.at)
    }

    /// Em outro dispositivo há uma mais nova, ou a mesma, inteira.
    pub fn lacks_photo(&self, at: u64, value: &str) -> bool {
        let here = self.settings.interface.looks.get(looks::PHOTO).map_or(0, |it| it.at);
        let is_mine = || looks::photo_value(self.face().as_ref()) == value;
        at > here || (at == here && self.photo_at().is_none() && !is_mine())
    }

    /// Troca a foto, que é a de `at`. Sem `still`, tira. Falso se não deu para salvar.
    pub fn wear_photo(
        &mut self,
        still: Option<Vec<u8>>,
        motion: Option<Vec<u8>>,
        at: u64,
        pictures: &mut Pictures,
    ) -> bool {
        if self.store.save_photo(still.as_deref(), motion.as_deref()).is_err() {
            return false;
        }
        self.photo = Look { still: still.map(Into::into), motion: motion.map(Into::into) };
        let is = sha256(looks::photo_value(self.face().as_ref()).as_bytes());
        self.settings.interface.looks.insert(looks::PHOTO.to_owned(), Stamp { at, is });
        self.show_photo(pictures);
        true
    }

    /// A que escolhi neste celular. `None` tira a que há.
    pub fn choose_photo(
        &mut self,
        photo: Option<&Path>,
        pictures: &mut Pictures,
    ) -> Result<(), Trouble> {
        let read = |path: &Path| {
            let data = std::fs::read(path).map_err(|_| Trouble::NotSaved)?;
            // É o que os outros programas sabem mostrar.
            let is_jpeg = data.starts_with(&[0xFF, 0xD8, 0xFF]);
            let fits = data.len() as u64 <= Face::MOST_STILL;
            if is_jpeg && fits { Ok(data) } else { Err(Trouble::TooBig) }
        };
        let still = photo.map(read).transpose()?;
        let old = self.settings.interface.looks.get(looks::PHOTO).map_or(0, |it| it.at);
        if !self.wear_photo(still, None, seconds().max(old + 1), pictures) {
            return Err(Trouble::NotSaved);
        }
        self.save();
        Ok(())
    }

    /// Aprende estas insígnias. Verdadeiro se alguma é nova.
    pub fn learn(&mut self, all: impl IntoIterator<Item = Tidings>) -> bool {
        let me = self.key();
        let before = self.medals.told_of(me);
        let is_new = all.into_iter().fold(false, |is_new, it| self.medals.learn(it) | is_new);
        if is_new {
            let texts = self.medals.tidings();
            let texts = texts.into_iter().filter_map(|it| serde_json::to_string(&it).ok());
            self.settings.medals = texts.collect();
            if self.medals.told_of(me) != before {
                self.list.touch();
            }
            self.save();
        }
        is_new
    }

    /// Deixa a minha foto onde a tela a acha.
    pub fn show_photo(&mut self, pictures: &mut Pictures) {
        self.me.face = self.photo.still.as_ref().and_then(|photo| pictures.keep(photo));
        self.me.motion = self.photo.motion.as_ref().and_then(|photo| pictures.keep(photo));
    }

    /// Outro dispositivo da conta acabou de se ligar a este.
    pub const fn meet(&mut self) {
        self.list.meet();
    }

    /// Outro dispositivo aberto mudou a lista agora. Verdadeiro se ela mudou aqui também.
    pub fn hear_note(&mut self, page: Vec<u8>) -> bool {
        let (me, blocked) = (self.identity.clone(), blocked(&self.settings.people));
        let links = self.links.clone();
        let state = State {
            me: &me,
            blocked: &blocked,
            servers: &[],
            medals: &self.medals,
            links: links.as_ref(),
            is_answering: true,
        };
        let news = self.list.hear(&mut self.settings, &state, page);
        self.heed(&news);
        news.is_new
    }

    /// Lê o que mudou na lista em outro dispositivo, e deixa o que mudou aqui. O que devolve é para contar
    /// já aos que estão abertos.
    pub fn follow_list(&mut self, servers: &[String]) -> News {
        let is_answering = self.linked.is_some() && !self.is_leaving;
        let (me, blocked) = (self.identity.clone(), blocked(&self.settings.people));
        let links = self.links.clone();
        let state = State {
            me: &me,
            blocked: &blocked,
            servers,
            medals: &self.medals,
            links: links.as_ref(),
            is_answering,
        };
        let news = self.list.follow(&mut self.settings, &state);
        self.heed(&news);
        news
    }

    /// O que mudou em outro dispositivo.
    fn heed(&mut self, news: &News) {
        if let Some(order) = &news.order {
            let places = same_more::arranged(&self.settings.servers, order);
            let old = std::mem::take(&mut self.settings.servers);
            let mut old: Vec<_> = old.into_iter().map(Some).collect();
            self.settings.servers =
                places.into_iter().filter_map(|at| old.get_mut(at)?.take()).collect();
        }
        // Saí destes em outro dispositivo.
        self.settings.servers.retain(|saved| !same_servers::leaves(saved, &news.leaves));
        self.learn(news.medals.iter().filter_map(|text| serde_json::from_str(text).ok()));
        if let Some(words) = &news.devices {
            self.hear_devices(words);
        }
        let heard = news.farewell.as_ref().zip(self.links.as_ref());
        if let Some(links) =
            heard.and_then(|(words, links)| farewell::hear(links, self.key(), words))
        {
            let _ = self.set_links(&links);
        }
        if news.is_new {
            self.show();
        }
    }

    /// As conversas acompanham a conta. `talks` é de quem as mostra.
    pub fn follow_talks(
        &self,
        talks: &mut SameTalks,
        servers: &[String],
        is_away: bool,
    ) -> Vec<same_talks::News> {
        let Some(linked) = self.linked.as_ref().filter(|_| !self.is_unlinked) else {
            return Vec::new();
        };
        talks.follow(&same_talks::State {
            me: &self.identity,
            linked,
            record: &self.record(),
            store: &self.store,
            servers,
            friends: &self.settings.friends,
            is_away,
        })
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

    pub fn rosters(&self) -> Rosters {
        let read =
            |it: KnownRoster| Some((it.key.parse().ok()?, serde_json::from_str(&it.roster).ok()?));
        self.store.rosters().into_iter().filter_map(read).collect()
    }

    /// Com ela, os outros sabem quem entrou.
    pub fn dress(&self, network: Network) -> Network {
        let blocked = self.blocked();
        Network {
            identity: Some(self.identity.clone()),
            linked: self.linked.clone(),
            known: known(&self.settings.people, &self.settings.friends),
            close: trust::trusted(&self.settings),
            blocked,
            photo: self.photo.still.clone(),
            motion: self.photo.motion.clone(),
            medals: self.medals.clone(),
            phrase: self.settings.interface.phrase.clone(),
            presence: self.standing(),
            is_phone: true,
            nap: self.nap.clone(),
            rosters: self.rosters(),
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
