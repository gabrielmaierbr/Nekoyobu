//! O que o programa deixa no disco e refaz sozinho: imagens das conversas que já acabaram e versões
//! baixadas, também com o nome antigo. Conta, amigos, conversas e preferências nunca entram aqui.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nekoyobu_hub::sha256;

/// Mexido há menos que isto, pode ser de outra cópia do programa que está aberta.
const FRESH: Duration = Duration::from_secs(3600);

/// Quanto cabe entre as imagens salvas. Passando disto, saem as que não aparecem há mais tempo.
const MOST_PICTURES: u64 = 256 << 20;

/// As imagens dos servidores, dos canais e das pessoas, pelo resumo delas: trazê-las de um servidor longe a cada vez
/// que o programa abre leva muito tempo.
#[derive(Debug, Clone)]
pub struct Shelf(PathBuf);

impl Shelf {
    /// `folder`: a pasta da conta.
    pub fn new(folder: &Path) -> Self {
        Self(folder.join("Cache"))
    }

    /// O nome vem do servidor: só um resumo de verdade vira um arquivo.
    fn place(&self, hash: &str) -> Option<PathBuf> {
        let is_hash = hash.len() == 64 && hash.bytes().all(|it| it.is_ascii_hexdigit());
        is_hash.then(|| self.0.join(hash))
    }

    /// Só se está inteira, e é ela mesma.
    pub fn get(&self, hash: &str, most: u64) -> Option<Vec<u8>> {
        let path = self.place(hash)?;
        if fs::metadata(&path).ok()?.len() > most {
            return None;
        }
        let data = fs::read(&path).ok()?;
        if sha256(&data) != hash {
            let _ = fs::remove_file(&path);
            return None;
        }
        // Conta como usada agora.
        if let Ok(file) = fs::File::options().write(true).open(&path) {
            let _ = file.set_modified(SystemTime::now());
        }
        Some(data)
    }

    /// Sem lugar ou sem permissão, ela só não fica.
    pub fn put(&self, hash: &str, data: &[u8]) {
        let Some(path) = self.place(hash) else { return };
        let partial = path.with_extension("parte");
        let kept = fs::create_dir_all(&self.0)
            .and_then(|()| fs::write(&partial, data))
            .and_then(|()| fs::rename(&partial, &path));
        if kept.is_ok() {
            self.trim(MOST_PICTURES);
        }
    }

    fn trim(&self, most: u64) {
        let about = |item: fs::DirEntry| {
            let about = item.metadata().ok()?;
            Some((about.modified().ok()?, about.len(), item.path()))
        };
        let all = fs::read_dir(&self.0).into_iter().flatten().flatten();
        let mut all: Vec<_> = all.filter_map(about).collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.0));
        let mut used = 0;
        for (_, size, path) in all {
            used += size;
            if used > most {
                let _ = fs::remove_file(path);
            }
        }
    }

    pub fn clear(&self) -> u64 {
        remove(&self.0)
    }
}

/// Apaga tudo o que pode. Devolve quantos bytes saíram.
///
/// `keeps_update`: há uma versão nova chegando, ou pronta para instalar.
pub fn clear(keeps_update: bool) -> u64 {
    let mut waiting = Vec::new();
    let updater = crate::update::updater().filter(|_| !keeps_update);
    if let Some(updater) = updater {
        let folder = updater.waiting();
        // Só uma pasta com um dos nossos nomes: nunca a que está em volta dela.
        let names = brand::ALL.map(|brand| format!("{}-atualizacao", brand.name));
        let is_ours = folder.file_name().is_some_and(|it| names.iter().any(|name| it == &**name));
        if let Some(home) = folder.parent().filter(|_| is_ours) {
            waiting.extend(names.iter().map(|name| home.join(name)));
        }
    }
    clear_in(&std::env::temp_dir(), &waiting, SystemTime::now())
}

fn clear_in(temporary: &Path, waiting: &[PathBuf], now: SystemTime) -> u64 {
    let albums = brand::ALL.iter().map(|brand| temporary.join(brand.name));
    let mine = format!("{}-", std::process::id());
    let mut freed = 0;
    for folder in albums.chain(waiting.iter().cloned()) {
        for item in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let changed = item.metadata().and_then(|it| it.modified()).ok();
            let age = changed.and_then(|at| now.duration_since(at).ok());
            let is_mine = item.file_name().to_string_lossy().starts_with(&mine);
            if !is_mine && age.is_some_and(|age| age > FRESH) {
                freed += remove(&item.path());
            }
        }
        // Só se ficou vazia.
        let _ = fs::remove_dir(&folder);
    }
    freed
}

/// O que não sair, porque outro programa segura, fica para a próxima.
fn remove(path: &Path) -> u64 {
    let before = weight(path);
    let is_folder = fs::symlink_metadata(path).is_ok_and(|it| it.is_dir());
    let _ = if is_folder { fs::remove_dir_all(path) } else { fs::remove_file(path) };
    before - weight(path).min(before)
}

fn weight(path: &Path) -> u64 {
    let Ok(about) = fs::symlink_metadata(path) else { return 0 };
    if !about.is_dir() {
        return about.len();
    }
    fs::read_dir(path).into_iter().flatten().flatten().map(|it| weight(&it.path())).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_stay_whole_and_within_the_limit() {
        let home = std::env::temp_dir().join(format!("nekoyobu-shelf-{}", std::process::id()));
        let shelf = Shelf::new(&home);
        let pictures: Vec<_> = (0..4_u8).map(|it| vec![it; 1000]).collect();
        let hashes: Vec<_> = pictures.iter().map(|it| sha256(it)).collect();
        for (at, (hash, data)) in hashes.iter().zip(&pictures).enumerate() {
            shelf.put(hash, data);
            let old = SystemTime::now() - Duration::from_secs(100 - at as u64);
            let file = fs::File::options().write(true).open(home.join("Cache").join(hash));
            file.unwrap().set_modified(old).unwrap();
        }
        assert_eq!(shelf.get(&hashes[0], 5000).as_ref(), Some(&pictures[0]));
        assert!(shelf.get(&hashes[1], 10).is_none(), "maior que o pedido");
        // A 0 acabou de ser usada: saem a 1 e a 2.
        shelf.trim(2000);
        let has = |at: usize| shelf.get(&hashes[at], 5000).is_some();
        assert_eq!([0, 1, 2, 3].map(has), [true, false, false, true]);
        // Mexida por fora, não vale. Um nome que não é um resumo não vira arquivo.
        fs::write(home.join("Cache").join(&hashes[3]), b"outra").unwrap();
        assert!(!has(3) && !home.join("Cache").join(&hashes[3]).exists());
        shelf.put("../fora", b"x");
        assert!(!home.join("fora").exists());
        assert_eq!(shelf.clear(), 1000);
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn only_what_can_be_made_again_goes_away() {
        let home = std::env::temp_dir().join(format!("nekoyobu-cache-{}", std::process::id()));
        let _ = fs::remove_dir_all(&home);
        let put = |path: &str| {
            let path = home.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, [7; 100]).unwrap();
        };
        let here = format!("Nekoyobu/{}-0/1/foto.png", std::process::id());
        let kept = [&*here, "Outro/foto.png", "Data/Settings/identity.toml", "solto.txt"];
        let gone = [
            "Nekoyobu/1-0/1/foto.png",
            "BandoLargo/9-3/2/video.mp4",
            "Nekoyobu-atualizacao/novo.zip",
            "BandoLargo-atualizacao/anterior/velho.exe",
        ];
        kept.iter().chain(&gone).for_each(|path| put(path));
        let waiting = ["Nekoyobu-atualizacao", "BandoLargo-atualizacao"].map(|it| home.join(it));
        // Acabou de ser mexido: pode ser de outra cópia aberta.
        assert_eq!(clear_in(&home, &waiting, SystemTime::now()), 0);
        let later = SystemTime::now() + FRESH * 2;
        assert_eq!(clear_in(&home, &waiting, later), 400);
        assert!(kept.iter().all(|path| home.join(path).exists()));
        assert!(gone.iter().all(|path| !home.join(path).exists()));
        assert!(!home.join("BandoLargo").exists() && !waiting[0].exists());
        fs::remove_dir_all(home).unwrap();
    }
}
