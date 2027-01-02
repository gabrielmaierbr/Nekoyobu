//! O perfil que vai para outro dispositivo: ID, nome, foto, amigos, bloqueios e salas.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_network::{Identity, PublicKey, pack, unpack};
use nekoyobu_storage::pin::{self, Carried};
use nekoyobu_storage::{
    Folder, Friend, KnownPerson, Links, SavedRoom, SavedServer, Settings, Stamp, Store,
};
use serde::{Deserialize, Serialize};

use crate::looks;

/// Uma imagem e a versão animada dela.
pub type Image = (Vec<u8>, Option<Vec<u8>>);

/// Como passo a aparecer. As datas só valem depois de as imagens serem trocadas.
#[derive(Default)]
pub struct Worn {
    pub photo: Option<Image>,
    pub banner: Option<Image>,
    pub effect: Option<Image>,
    pub looks: BTreeMap<String, Stamp>,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Luggage {
    /// O segredo da identidade, em hexadecimal.
    secret: String,
    nickname: String,
    phrase: String,
    mood: String,
    mood_until: Option<u64>,
    /// `None` nas versões até a 0.18.0.
    show_game: Option<bool>,
    /// `None` nas versões até a 0.20.0.
    show_music: Option<bool>,
    /// De quando é cada parte do perfil.
    looks: BTreeMap<String, Stamp>,
    photo: Option<Vec<u8>>,
    motion: Option<Vec<u8>>,
    banner: Option<Vec<u8>>,
    moving_banner: Option<Vec<u8>>,
    #[serde(default)]
    effect: Option<Vec<u8>>,
    #[serde(default)]
    moving_effect: Option<Vec<u8>>,
    friends: Vec<Friend>,
    people: Vec<KnownPerson>,
    rooms: Vec<SavedRoom>,
    servers: Vec<SavedServer>,
    /// Os computadores da conta. As versões até a 0.16.1 a ignoram.
    links: Option<Links>,
    /// É uma cópia da conta, e não o arquivo que vincula um computador. As versões até a 0.23.0 não
    /// o mandam: nelas, só a cópia levava a chave da lista.
    is_copy: bool,
    /// Desde quando a conta existe. Desde a 0.38.1.
    born: Option<(u64, String)>,
    /// Em que pasta fica cada amigo já vai com ele.
    folders: Vec<Folder>,
    /// O nome e o conteúdo, em base64.
    stickers: Vec<(String, String)>,
    /// As versões até a 0.18.0 o ignoram, e não o mandam.
    pin: Option<Carried>,
}

impl Luggage {
    /// O que há neste perfil. `None` quando a identidade não está guardada.
    pub fn of(
        store: &Store,
        settings: &Settings,
        links: Option<Links>,
        is_copy: bool,
        stickers: Vec<(String, Vec<u8>)>,
    ) -> Option<Self> {
        let (banner, moving_banner) = store.banner();
        let (effect, moving_effect) = store.effect();
        let me = &settings.interface;
        Some(Self {
            secret: store.secret()?,
            nickname: me.nickname.clone(),
            phrase: me.phrase.clone(),
            mood: me.mood.clone(),
            mood_until: me.mood_until,
            show_game: Some(me.show_game),
            show_music: Some(me.show_music),
            looks: me.looks.clone(),
            photo: store.photo(),
            motion: store.motion(),
            banner,
            moving_banner,
            effect,
            moving_effect,
            friends: settings.friends.clone(),
            people: settings.people.clone(),
            born: settings.born.clone(),
            rooms: settings.rooms.clone(),
            // O que fica aqui continua aqui. De lá, chega-se pelo código.
            servers: settings.servers.iter().cloned().map(away).collect(),
            // Uma cópia aberta muito depois não pode trazer de volta um pedido de que já se desistiu.
            links: links.map(|links| Links { farewell: None, ..links }),
            is_copy,
            folders: settings.folders.clone(),
            stickers: stickers.into_iter().map(|(name, it)| (name, STANDARD.encode(it))).collect(),
            pin: store.folder().as_deref().and_then(pin::pack),
        })
    }

    /// `None` com o código errado, ou um arquivo que não é um perfil.
    pub fn open(file: &[u8], code: &str) -> Option<Self> {
        serde_json::from_slice(&unpack(file, code)?).ok()
    }

    pub fn identity(&self) -> Option<(PublicKey, Identity)> {
        let secret = self.secret.parse::<PublicKey>().ok()?;
        Some((secret, Identity::from_seed(&secret.0)?))
    }

    pub const fn take_pin(&mut self) -> Option<Carried> {
        self.pin.take()
    }

    /// Veio do computador principal, para vincular este.
    pub fn is_link(&self) -> bool {
        !self.is_copy && self.links.as_ref().is_some_and(|links| links.keeper.is_none())
    }

    /// O arquivo, e o código que o abre.
    pub fn seal(&self) -> Option<(Vec<u8>, String)> {
        pack(&serde_json::to_vec(self).ok()?).ok()
    }

    /// Para a cópia na internet, sem o que pesa: da mais completa à menor, vale a primeira que couber.
    pub fn light(mut self) -> Option<Vec<Vec<u8>>> {
        (self.motion, self.moving_banner, self.moving_effect) = Default::default();
        self.stickers.clear();
        let first = serde_json::to_vec(&self).ok()?;
        (self.banner, self.effect) = Default::default();
        let second = serde_json::to_vec(&self).ok()?;
        self.photo = None;
        Some(vec![first, second, serde_json::to_vec(&self).ok()?])
    }

    /// Vira a conta de um lugar em que ainda não havia nenhuma. `None` se não dá para salvar, ou se não é
    /// um perfil. O PIN de lá não vem.
    pub fn settle(mut self, store: &Store) -> Option<Settings> {
        self.identity()?;
        let mut settings = store.load();
        let worn = self.wear(&mut settings);
        settings.interface.looks = worn.looks;
        self.unpack_into(&mut settings);
        store.adopt(&self.secret).ok()?;
        store.save_links(self.links.as_ref()).ok()?;
        store.save(&settings).ok()?;
        // Sem as imagens, a conta é a mesma.
        let part = |it: &Option<Image>| {
            it.as_ref()
                .map_or((None, None), |(still, moving)| (Some(still.clone()), moving.clone()))
        };
        let (photo, banner, effect) = (part(&worn.photo), part(&worn.banner), part(&worn.effect));
        let _ = store.save_photo(photo.0.as_deref(), photo.1.as_deref());
        let _ = store.save_banner(banner.0.as_deref(), banner.1.as_deref());
        let _ = store.save_effect(effect.0.as_deref(), effect.1.as_deref());
        Some(settings)
    }

    pub const fn take_links(&mut self) -> Option<Links> {
        self.links.take()
    }

    pub const fn has_links(&self) -> bool {
        self.links.is_some()
    }

    pub fn secret(&self) -> &str {
        &self.secret
    }

    pub fn take_stickers(&mut self) -> Vec<(String, Vec<u8>)> {
        let open = |(name, it): (String, String)| Some((name, STANDARD.decode(it).ok()?));
        std::mem::take(&mut self.stickers).into_iter().filter_map(open).collect()
    }

    /// Aparece como no arquivo, no que ele não for mais velho que o daqui.
    pub fn wear(&mut self, settings: &mut Settings) -> Worn {
        let it = &mut settings.interface;
        let mine = std::mem::take(&mut it.looks);
        let theirs = std::mem::take(&mut self.looks);
        let at = |all: &BTreeMap<String, Stamp>, part| all.get(part).map_or(0, |it| it.at);
        let wins = |part| at(&theirs, part) >= at(&mine, part);
        if wins(looks::NAME) && !self.nickname.trim().is_empty() {
            it.nickname = std::mem::take(&mut self.nickname);
        }
        if wins(looks::PHRASE) {
            it.phrase = std::mem::take(&mut self.phrase);
        }
        if wins(looks::MOOD) {
            it.mood = std::mem::take(&mut self.mood);
            it.mood_until = self.mood_until;
        }
        if let Some(shows) = self.show_game.filter(|_| wins(looks::GAME)) {
            it.show_game = shows;
        }
        if let Some(shows) = self.show_music.filter(|_| wins(looks::MUSIC)) {
            it.show_music = shows;
        }
        let with = |still: Option<Vec<u8>>, moving: Option<Vec<u8>>, part| {
            still.filter(|_| wins(part)).map(|still| (still, moving))
        };
        let photo = with(self.photo.take(), self.motion.take(), looks::PHOTO);
        let banner = with(self.banner.take(), self.moving_banner.take(), looks::BANNER);
        let effect = with(self.effect.take(), self.moving_effect.take(), looks::EFFECT);
        let mut all = mine;
        for (part, stamp) in theirs {
            if all.get(&part).is_none_or(|it| it.at <= stamp.at) {
                all.insert(part, stamp);
            }
        }
        Worn { photo, banner, effect, looks: all }
    }

    /// Amigos, bloqueios, salas e servidores.
    pub fn unpack_into(&mut self, settings: &mut Settings) {
        if let Some(born) = self.born.take() {
            settings.born = Some(born);
        }
        merge(&mut settings.friends, std::mem::take(&mut self.friends), |it| it.code.clone());
        settings.friends.truncate(Friend::MOST);
        merge(&mut settings.folders, std::mem::take(&mut self.folders), |it| it.name.clone());
        settings.folders.truncate(Folder::MOST);
        merge(&mut settings.people, std::mem::take(&mut self.people), |it| it.key.clone());
        merge(&mut settings.rooms, std::mem::take(&mut self.rooms), |it| it.key.clone());
        settings.sort_rooms();
        merge(&mut settings.servers, std::mem::take(&mut self.servers), |it| {
            (it.address.clone(), it.key.clone())
        });
        settings.servers.truncate(SavedServer::MOST);
    }
}

/// O resumo de um perfil, para saber se ele mudou desde a última cópia.
pub fn mark(content: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Junta o que veio ao que já havia aqui. Repetido, vale o que veio.
fn merge<T: Clone, K: PartialEq>(here: &mut Vec<T>, came: Vec<T>, key: impl Fn(&T) -> K) {
    here.retain(|old| came.iter().all(|new| key(new) != key(old)));
    here.splice(0..0, came);
}

/// O que é deste computador fica nele.
fn away(server: SavedServer) -> SavedServer {
    SavedServer { here: false, folder: None, ..server }
}
