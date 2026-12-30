//! As imagens que vieram de um servidor ou de alguém, salvas neste aparelho para não virem de novo.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use nekoyobu_hub::sha256;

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

    pub fn folder(&self) -> &Path {
        &self.0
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
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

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
        fs::remove_dir_all(home).unwrap();
    }
}
