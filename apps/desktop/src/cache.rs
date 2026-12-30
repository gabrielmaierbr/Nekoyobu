//! O que o programa deixa no disco e refaz sozinho: imagens das conversas que já acabaram e versões
//! baixadas, também com o nome antigo. Conta, amigos, conversas e preferências nunca entram aqui.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Mexido há menos que isto, pode ser de outra cópia do programa que está aberta.
const FRESH: Duration = Duration::from_secs(3600);

pub use nekoyobu_core::shelf::Shelf;

/// As imagens salvas. Devolve quantos bytes saíram.
pub fn clear_shelf(shelf: &Shelf) -> u64 {
    remove(shelf.folder())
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
