//! Mais de uma pessoa, ou mais de uma conta, no mesmo computador.
//!
//! O primeiro perfil é a própria pasta dos dados, como sempre foi. Os outros ficam em `Profiles`,
//! cada um com tudo o que é dele: identidade, amigos, conversas, servidores e preferências.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::{Store, pin};

const FOLDER: &str = "Profiles";
/// O nome da pasta do último perfil usado. Vazio é o primeiro.
const LAST: &str = "last.txt";
pub const MOST: usize = 12;
/// Quando nasceu o último perfil novo neste dispositivo. Trazer de volta um que já existe não conta.
const BORN: &str = "born.txt";
const DAY: u64 = 24 * 60 * 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    /// O nome da pasta. Vazio é o primeiro.
    pub id: String,
    pub name: String,
    /// Pequena, em JPEG.
    pub photo: Option<Vec<u8>>,
    /// A versão animada dela.
    pub motion: Option<Vec<u8>>,
    pub has_pin: bool,
}

/// Só o que este programa cria: nada que leve a outro lugar.
fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 8 && id.bytes().all(|byte| byte.is_ascii_digit())
}

/// A pasta de um perfil. `root` é a do primeiro.
pub fn folder(root: &Path, id: &str) -> PathBuf {
    if is_id(id) { root.join(FOLDER).join(id) } else { root.to_owned() }
}

fn read(root: &Path, id: &str) -> Profile {
    let data = folder(root, id);
    let store = Store::at(&data);
    // Sem abrir nada que esteja cifrado.
    let name = store.nickname();
    Profile {
        id: id.to_owned(),
        name,
        photo: store.photo(),
        motion: store.motion(),
        has_pin: pin::is_set(&data),
    }
}

/// O primeiro, e os outros na ordem em que foram criados.
pub fn all(root: &Path) -> Vec<Profile> {
    let found = fs::read_dir(root.join(FOLDER)).into_iter().flatten().flatten();
    let found = found.filter(|entry| entry.path().join("Settings").is_dir());
    let mut ids: Vec<String> =
        found.filter_map(|entry| entry.file_name().into_string().ok()).collect();
    ids.retain(|id| is_id(id));
    ids.sort_by_key(|id| id.parse::<u32>().unwrap_or(u32::MAX));
    std::iter::once(String::new()).chain(ids).map(|id| read(root, &id)).collect()
}

/// Uma pasta nova e vazia. Devolve o nome dela.
///
/// # Errors
/// Quando há perfis demais, ou o disco não deixa.
pub fn create(root: &Path) -> io::Result<String> {
    if all(root).len() >= MOST {
        return Err(io::ErrorKind::QuotaExceeded.into());
    }
    // Um número já usado não volta: a pasta dele pode ter ficado pela metade.
    let used = fs::read_dir(root.join(FOLDER)).into_iter().flatten().flatten();
    let used = used.filter_map(|entry| entry.file_name().to_str()?.parse::<u32>().ok()).max();
    let id = (used.unwrap_or(1) + 1).to_string();
    fs::create_dir_all(folder(root, &id).join("Settings"))?;
    Ok(id)
}

/// Apaga tudo o que é dele neste computador. O primeiro não sai daqui: a pasta dele guarda os outros.
///
/// # Errors
/// Quando outro programa segura algum arquivo.
pub fn remove(root: &Path, id: &str) -> io::Result<()> {
    if !is_id(id) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    fs::remove_dir_all(folder(root, id))
}

/// Apaga desta pasta tudo o que é do perfil dela. Ficam os outros perfis, que moram dentro da do primeiro, e os
/// servidores de grupo criados aqui, que são também de quem está neles.
///
/// # Errors
/// Quando não é a pasta de um perfil, ou outro programa segura algum arquivo.
pub fn wipe(data: &Path) -> io::Result<()> {
    const KEPT: [&str; 3] = [FOLDER, "Servers", BORN];
    if !data.join("Settings").is_dir() {
        return Err(io::ErrorKind::NotFound.into());
    }
    let mut result = Ok(());
    for entry in fs::read_dir(data)?.flatten() {
        if KEPT.iter().any(|kept| entry.file_name() == *kept) {
            continue;
        }
        let path = entry.path();
        let remove = || {
            if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) }
        };
        // Algo ainda pode estar se fechando.
        let mut done = remove();
        for _ in 0..10 {
            if done.is_ok() || !path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
            done = remove();
        }
        if path.exists() {
            result = result.and(done);
        }
    }
    // Só some se não sobrou nada.
    let _ = fs::remove_dir(data);
    result
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |it| it.as_secs())
}

/// Quanto falta para poder nascer outro perfil neste dispositivo. `place` é a pasta que fica depois de ele ser apagado.
/// É um freio, e não uma tranca: o código é aberto, e o arquivo é de quem usa.
pub fn wait(place: &Path) -> Option<Duration> {
    let born: u64 = fs::read_to_string(place.join(BORN)).ok()?.trim().parse().ok()?;
    // Com o relógio que voltou no tempo, não prende ninguém.
    let past = now().checked_sub(born)?;
    DAY.checked_sub(past).filter(|left| *left > 0).map(Duration::from_secs)
}

/// Um perfil novo acaba de nascer.
pub fn born(place: &Path) {
    let _ = fs::write(place.join(BORN), now().to_string());
}

/// O último usado, se ainda existir.
pub fn last(root: &Path) -> String {
    let id = fs::read_to_string(root.join(FOLDER).join(LAST)).unwrap_or_default();
    let id = id.trim();
    if is_id(id) && folder(root, id).join("Settings").is_dir() {
        id.to_owned()
    } else {
        String::new()
    }
}

pub fn set_last(root: &Path, id: &str) {
    let place = root.join(FOLDER);
    // Quem tem um só não ganha uma pasta à toa.
    if place.is_dir() {
        let _ = fs::write(place.join(LAST), id);
    }
}
