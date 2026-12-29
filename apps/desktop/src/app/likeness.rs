//! As fotos dos amigos, salvas neste computador: aparecem assim que o programa abre, também as de quem está
//! fora, e quem já mandou a animada não precisa mandá-la de novo.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use nekoyobu_hub::{Face, sha256};
use nekoyobu_network::{Look, MOST_MOTION, MOST_PHOTO, Motions, Photo, PublicKey};
use nekoyobu_storage::{Bond, Store};

use super::App;
use crate::cache::Shelf;

/// Diz de quem é cada foto salva.
const INDEX: &str = "amigos.json";
/// A animada chega depois da parada. Só se salva o que ficou assim por este tempo.
const SETTLED: Duration = Duration::from_secs(5);

type Index = HashMap<String, Face>;
type Loaded = Arc<Mutex<Vec<(PublicKey, Look)>>>;

/// A última que veio de um amigo, e se já foi salva.
struct Fresh {
    look: (Photo, Photo),
    since: Instant,
    is_kept: bool,
}

#[derive(Default)]
pub struct Likenesses {
    /// De que pasta são as abertas. Cada perfil tem as dele.
    folder: Option<PathBuf>,
    loaded: Loaded,
    fresh: HashMap<PublicKey, Fresh>,
    /// As animadas que já tenho, para as conversas novas.
    pub motions: Motions,
    /// Uma escrita por vez: a lista é uma só.
    writing: Arc<Mutex<()>>,
}

fn read_index(folder: &Path) -> Index {
    let text = std::fs::read_to_string(folder.join("Cache").join(INDEX)).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or_default()
}

fn write_index(folder: &Path, index: &Index) -> Option<()> {
    let path = folder.join("Cache").join(INDEX);
    let draft = path.with_extension("parte");
    std::fs::write(&draft, serde_json::to_string(index).ok()?).ok()?;
    std::fs::rename(draft, path).ok()
}

fn is_same(one: &Photo, other: &Photo) -> bool {
    match (one, other) {
        (Some(one), Some(other)) => Arc::ptr_eq(one, other),
        (None, None) => true,
        _ => false,
    }
}

fn load(folder: &Path, wanted: &[PublicKey], motions: &Motions, loaded: &Loaded) {
    let (shelf, index) = (Shelf::new(folder), read_index(folder));
    for key in wanted {
        let Some(face) = index.get(&key.to_string()) else { continue };
        let Some(still) = shelf.get(&face.still, MOST_PHOTO as u64) else { continue };
        let motion = face.motion.as_ref().and_then(|it| shelf.get(it, MOST_MOTION as u64));
        if let Some((motion, hash)) = motion.zip(face.motion.clone()) {
            motions.keep(*key, hash, motion.into());
        }
        // Quem está fora fica parado: abrir a animação de todos pesaria à toa.
        let look = Look { still: Some(still.into()), motion: None };
        loaded.lock().unwrap_or_else(PoisonError::into_inner).push((*key, look));
    }
}

impl App {
    /// Os amigos de verdade, pela chave.
    fn friend_keys(&self) -> Vec<PublicKey> {
        let friends = self.settings.friends.iter().filter(|it| it.bond == Bond::Friends);
        friends.filter_map(|it| it.key.parse().ok()).collect()
    }

    pub(super) fn follow_likenesses(&mut self) {
        let Some(folder) = self.store.as_ref().and_then(Store::folder) else { return };
        if self.likenesses.folder.as_ref() != Some(&folder) {
            // A mesma lista: as conversas já abertas olham para ela.
            let motions = self.likenesses.motions.clone();
            motions.clear();
            self.likenesses =
                Likenesses { folder: Some(folder.clone()), motions, ..Likenesses::default() };
            let (wanted, all) = (self.friend_keys(), &self.likenesses);
            let (motions, loaded) = (all.motions.clone(), all.loaded.clone());
            let folder = folder.clone();
            std::thread::spawn(move || load(&folder, &wanted, &motions, &loaded));
        }
        let loaded = &self.likenesses.loaded;
        let loaded = std::mem::take(&mut *loaded.lock().unwrap_or_else(PoisonError::into_inner));
        for (key, look) in loaded {
            self.portraits.set_friend(key, look.still);
        }
        self.keep_likenesses(&folder);
    }

    /// Salva as que chegaram e mudaram.
    fn keep_likenesses(&mut self, folder: &Path) {
        let fresh = &mut self.likenesses.fresh;
        for (key, live) in &self.circle.lives {
            let Some(person) = live.snapshot.people.first().filter(|it| it.connected) else {
                continue;
            };
            let look = (person.photo.clone(), person.motion.clone());
            let is_known = fresh
                .get(key)
                .is_some_and(|it| is_same(&it.look.0, &look.0) && is_same(&it.look.1, &look.1));
            if !is_known {
                fresh.insert(*key, Fresh { look, since: Instant::now(), is_kept: false });
            }
        }
        let is_ready = |it: &&mut Fresh| !it.is_kept && it.since.elapsed() > SETTLED;
        let mut ready = Vec::new();
        for (key, fresh) in fresh.iter_mut() {
            if let Some(fresh) = Some(fresh).filter(is_ready) {
                fresh.is_kept = true;
                ready.push((*key, fresh.look.clone()));
            }
        }
        if ready.is_empty() {
            return;
        }
        for (key, (still, _)) in &ready {
            self.portraits.set_friend(*key, still.clone());
        }
        let friends: Vec<_> = self.friend_keys().iter().map(ToString::to_string).collect();
        let (motions, writing) = (self.likenesses.motions.clone(), self.likenesses.writing.clone());
        let folder = folder.to_owned();
        std::thread::spawn(move || {
            let _turn = writing.lock().unwrap_or_else(PoisonError::into_inner);
            let shelf = Shelf::new(&folder);
            let mut index = read_index(&folder);
            // De quem não é mais amigo, não fica nada que diga de quem é.
            index.retain(|key, _| friends.contains(key));
            for (key, (still, motion)) in ready {
                let name = key.to_string();
                let Some(still) = still else {
                    index.remove(&name);
                    motions.forget(key);
                    continue;
                };
                let hash = sha256(&still);
                shelf.put(&hash, &still);
                let motion = motion.map(|motion| {
                    let hash = sha256(&motion);
                    shelf.put(&hash, &motion);
                    motions.keep(key, hash.clone(), motion);
                    hash
                });
                if motion.is_none() {
                    motions.forget(key);
                }
                index.insert(name, Face { still: hash, motion });
            }
            write_index(&folder, &index);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::super::Message;
    use super::super::tests::{app, until};
    use super::*;
    use crate::ui::friends::FriendsMessage;

    /// A foto de um amigo aparece ao abrir o programa, mesmo com ele fora. De quem saiu da lista, não.
    #[test]
    fn the_face_of_a_friend_waits_here() {
        let home = std::env::temp_dir().join(format!("neko-fotos-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.store = Some(Store::at(&home));
        let picture = image::RgbImage::from_pixel(64, 64, image::Rgb([200, 40, 90]));
        let mut file = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        leo.portraits.set(None, Some(file.into_inner().into()), None);
        for app in [&mut ana, &mut leo] {
            let _ = app.update(Message::Friends(FriendsMessage::Enable(true)));
        }
        let key = |app: &App| app.identity.as_ref().unwrap().key();
        let (a, l) = (key(&ana), key(&leo));
        let _ = ana.update(Message::Friends(FriendsMessage::Draft(leo.code.clone().unwrap())));
        let _ = ana.update(Message::Friends(FriendsMessage::Add));
        until([&mut ana, &mut leo], "pedido", |_, leo| leo.settings.friends.len() == 1);
        let code = ana.code.clone().unwrap();
        let _ = leo.update(Message::Friends(FriendsMessage::Answer(code, true)));
        until([&mut ana, &mut leo], "online", |ana, leo| {
            let online =
                |app: &App, key| app.circle.lives.get(&key).is_some_and(|it| it.is_online());
            online(ana, l) && online(leo, a)
        });
        let folder = ana.store.as_ref().unwrap().folder().unwrap();
        until([&mut ana, &mut leo], "salvar", |_, _| read_index(&folder).len() == 1);
        drop(leo);
        // Aberto de novo, sem ninguém por perto.
        let mut again = app("Ana");
        again.settings.friends = ana.settings.friends.clone();
        drop(ana);
        again.store = Some(Store::at(&home));
        let start = Instant::now();
        while again.portraits.of_friend(l).is_none() {
            again.follow_likenesses();
            assert!(start.elapsed() < Duration::from_secs(5), "a foto não veio do disco");
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut other = app("Ana");
        other.store = Some(Store::at(&home));
        for _ in 0..30 {
            other.follow_likenesses();
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(other.portraits.of_friend(l).is_none());
        std::fs::remove_dir_all(home).unwrap();
    }
}
