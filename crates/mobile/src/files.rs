//! Os arquivos das conversas: os que vêm de um servidor ou de um amigo, e os que saem daqui. Quem escolhe um e
//! quem o põe em Downloads é a tela, que conhece os lugares do Android.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime};

use nekoyobu_hub::{Attached, download};
use nekoyobu_network::clean_file_name;
use serde::{Deserialize, Serialize};

use crate::pictures::Source;

/// Uma imagem de até este tamanho vem sozinha de um amigo, como no computador.
const ALONE: u64 = 32 * 1024 * 1024;
/// E quanto pode vir assim, com o app aberto.
const MOST_ALONE: u64 = 300 * 1024 * 1024;
/// O que não foi salvo em Downloads fica por este tempo.
const KEEPS: Duration = Duration::from_secs(7 * 24 * 3600);
/// Chegou inteiro, ou não veio.
const DONE: u32 = 101;
const FAILED: u32 = 102;

/// Um arquivo que vou mandar. A tela já fez a cópia dele em uma pasta do app.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Outgoing {
    pub path: PathBuf,
    /// A versão leve de uma imagem, em JPEG.
    #[serde(default)]
    pub small: Option<PathBuf>,
}

impl Outgoing {
    pub fn name(&self) -> String {
        clean_file_name(&self.path.file_name().unwrap_or_default().to_string_lossy())
    }

    pub fn size(&self) -> Option<u64> {
        Some(fs::metadata(&self.path).ok()?.len())
    }
}

/// Um arquivo de uma mensagem.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct File {
    /// Com ela se pede este arquivo.
    pub key: String,
    pub name: String,
    pub size: u64,
    pub is_picture: bool,
    /// O que mostrar dela, quando já chegou: o resumo ou, com barras, o caminho.
    pub picture: Option<String>,
    /// Onde está, inteiro.
    pub path: Option<String>,
    /// Quanto já foi, ou já veio, de 0 a 100.
    pub percent: Option<u32>,
    /// Não dá mais para pedir.
    pub is_gone: bool,
}

pub fn is_picture(name: &str) -> bool {
    let kind = name.rsplit_once('.').map(|(_, kind)| kind.to_ascii_lowercase());
    kind.is_some_and(|kind| ["png", "jpg", "jpeg", "gif", "webp", "bmp"].contains(&kind.as_str()))
}

fn words(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

/// Quanto de um todo, de 0 a 100.
pub fn percent(done: u64, size: u64) -> u32 {
    u32::try_from(done.min(size) * 100 / size.max(1)).unwrap_or(100)
}

/// Onde ficam os que chegaram.
#[derive(Default)]
pub struct Drawer {
    folder: Option<PathBuf>,
    coming: HashMap<String, Arc<AtomicU32>>,
    /// De cada um que apareceu na tela, se já está aqui.
    seen: HashMap<String, Option<PathBuf>>,
    alone: u64,
    next: u32,
}

impl Drawer {
    /// `folder`: a pasta da conta.
    pub fn at(folder: &Path) -> Self {
        let folder = folder.join("Files");
        let is_old = |item: &fs::DirEntry| {
            let changed = item.metadata().and_then(|it| it.modified()).ok();
            let age = changed.and_then(|at| SystemTime::now().duration_since(at).ok());
            age.is_some_and(|age| age > KEEPS)
        };
        for item in fs::read_dir(&folder).into_iter().flatten().flatten().filter(is_old) {
            let _ = fs::remove_dir_all(item.path());
        }
        Self { folder: Some(folder), ..Self::default() }
    }

    fn place(&self, of: &str, name: &str) -> Option<PathBuf> {
        let folder = self.folder.as_ref()?.join(of);
        fs::create_dir_all(&folder).ok()?;
        Some(folder.join(clean_file_name(name)))
    }

    /// Um lugar para o que vem de um amigo. `is_asked`: a pessoa o quis. Senão, só o que vem sozinho.
    pub fn for_friend(&mut self, name: &str, size: u64, is_asked: bool) -> Option<PathBuf> {
        if !is_asked {
            if !is_picture(name) || size > ALONE || self.alone + size > MOST_ALONE {
                return None;
            }
            self.alone += size;
        }
        self.next += 1;
        let moment = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap_or_default();
        self.place(&format!("{}-{}", moment.as_millis(), self.next), name)
    }

    fn file(&self, file: &Attached) -> Option<PathBuf> {
        // O resumo vem do servidor: só um de verdade vira uma pasta.
        let hash = &file.sha256;
        let is_hash = hash.len() == 64 && hash.bytes().all(|it| it.is_ascii_hexdigit());
        let folder = self.folder.as_ref().filter(|_| is_hash)?;
        Some(folder.join(hash).join(clean_file_name(&file.name)))
    }

    /// Percebe se este já está aqui, inteiro. Só olha uma vez, e outra quando ele chega.
    pub fn look(&mut self, file: &Attached) {
        let state = self.coming.get(&file.sha256).map(|it| it.load(Ordering::Relaxed));
        if state == Some(DONE) {
            self.coming.remove(&file.sha256);
            self.seen.remove(&file.sha256);
        }
        if !self.seen.contains_key(&file.sha256) {
            let is_whole =
                |path: &PathBuf| fs::metadata(path).is_ok_and(|about| about.len() == file.size);
            let found = self.file(file).filter(is_whole);
            self.seen.insert(file.sha256.clone(), found);
        }
    }

    /// Para a tela.
    pub fn shown(&self, file: &Attached, picture: Option<String>) -> File {
        let state = self.coming.get(&file.sha256).map(|it| it.load(Ordering::Relaxed));
        let path = self.seen.get(&file.sha256).cloned().flatten();
        File {
            key: file.sha256.clone(),
            name: file.name.clone(),
            size: file.size,
            is_picture: is_picture(&file.name),
            picture,
            path: path.as_deref().map(words),
            percent: state.filter(|_| path.is_none()).filter(|it| *it <= 100),
            is_gone: state == Some(FAILED),
        }
    }

    /// Traz este do servidor.
    pub fn fetch(&mut self, from: Source, file: &Attached) {
        let state = self.coming.get(&file.sha256).map(|it| it.load(Ordering::Relaxed));
        if state.is_some_and(|it| it != FAILED)
            || self.seen.get(&file.sha256).is_some_and(Option::is_some)
        {
            return;
        }
        let Some(path) = self.file(file) else { return };
        if path.parent().is_none_or(|folder| fs::create_dir_all(folder).is_err()) {
            return;
        }
        let progress = Arc::new(AtomicU32::new(0));
        self.coming.insert(file.sha256.clone(), progress.clone());
        let file = file.clone();
        std::thread::spawn(move || {
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let step = |part: f32| {
                progress.store((part * 100.0).min(100.0) as u32, Ordering::Relaxed);
                true
            };
            let came = download((&from.address, &from.me, from.server), &file, &path, step);
            progress.store(if came.is_ok() { DONE } else { FAILED }, Ordering::Relaxed);
        });
    }
}

/// O arquivo de uma conversa com um amigo.
pub fn of_friend(key: String, (name, size): (&str, u64), path: Option<&Path>) -> File {
    let path = path.map(words);
    let is_picture = is_picture(name);
    File {
        key,
        name: name.to_owned(),
        size,
        is_picture,
        picture: path.clone().filter(|_| is_picture),
        path,
        ..File::default()
    }
}

/// O que está sendo mandado a um canal, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Sending {
    pub text: String,
    pub count: usize,
    pub percent: u32,
    pub has_failed: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O nome e o resumo vêm de outra pessoa: nada sai da pasta do app, e só imagens leves vêm sozinhas.
    #[test]
    fn what_comes_stays_in_its_place() {
        let folder = std::env::temp_dir().join(format!("nekoyobu-gaveta-{}", std::process::id()));
        let mut drawer = Drawer::at(&folder);
        let place = drawer.for_friend("../../fora.png", 10, false).unwrap();
        assert!(place.starts_with(folder.join("Files")) && place.parent().unwrap().is_dir());
        assert!(!place.to_string_lossy().contains(".."));
        assert_ne!(drawer.for_friend("fora.png", 10, false).unwrap(), place);
        assert!(drawer.for_friend("jogo.exe", 10, false).is_none());
        assert!(drawer.for_friend("jogo.exe", 10, true).is_some());
        assert!(drawer.for_friend("grande.png", ALONE + 1, false).is_none());
        let far = |sha256: &str| Attached { name: "a.png".into(), size: 1, sha256: sha256.into() };
        assert!(drawer.file(&far("../../x")).is_none());
        assert!(drawer.file(&far(&"a".repeat(64))).is_some());
        assert_eq!((percent(5, 10), percent(20, 10), percent(0, 0)), (50, 100, 0));
        let _ = fs::remove_dir_all(folder);
    }
}
