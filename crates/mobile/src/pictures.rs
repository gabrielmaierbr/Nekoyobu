//! As fotos e imagens no celular. O Rust as traz e as salva pelo resumo, e a tela abre o arquivo.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nekoyobu_core::shelf::Shelf;
use nekoyobu_hub::{Address, Key, fetch, sha256};
use nekoyobu_network::PublicKey;

use crate::files::Drawer;

/// Imagens pedidas ao mesmo tempo.
const AT_ONCE: usize = 4;
/// Espera para pedir de novo a que não veio.
const AGAIN: Duration = Duration::from_secs(60);
/// Fotos que chegaram por uma ligação, já com o resumo.
const MOST_KNOWN: usize = 64;

/// De onde uma imagem vem.
#[derive(Clone)]
pub struct Source {
    pub address: Address,
    pub me: Arc<Key>,
    pub server: PublicKey,
}

struct Wanted {
    from: Source,
    hash: String,
    most: u64,
}

#[derive(Default)]
pub struct Pictures {
    shelf: Option<Shelf>,
    /// As que já estão salvas aqui.
    ready: HashSet<String>,
    asked: HashMap<String, Instant>,
    queue: Arc<Mutex<VecDeque<Wanted>>>,
    arrived: Arc<Mutex<Vec<String>>>,
    working: Arc<AtomicUsize>,
    known: Vec<(Arc<[u8]>, String)>,
    /// E os arquivos das conversas.
    pub files: Drawer,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Pictures {
    pub fn at(folder: &Path) -> Self {
        Self { shelf: Some(Shelf::new(folder)), files: Drawer::at(folder), ..Self::default() }
    }

    /// O resumo, se a imagem já pode ser mostrada.
    pub fn ready(&self, hash: &str) -> Option<String> {
        self.ready.contains(hash).then(|| hash.to_owned())
    }

    /// O conteúdo de uma que já está aqui.
    pub fn whole(&self, hash: &str, most: u64) -> Option<Vec<u8>> {
        self.shelf.as_ref().filter(|_| self.ready.contains(hash))?.get(hash, most)
    }

    /// Uma que chegou inteira por uma ligação.
    pub fn keep(&mut self, data: &Arc<[u8]>) -> Option<String> {
        if let Some((_, hash)) = self.known.iter().find(|(known, _)| Arc::ptr_eq(known, data)) {
            return Some(hash.clone());
        }
        let hash = sha256(data);
        self.shelf.as_ref()?.put(&hash, data);
        self.ready.insert(hash.clone());
        self.known.push((data.clone(), hash.clone()));
        let over = self.known.len().saturating_sub(MOST_KNOWN);
        self.known.drain(..over);
        Some(hash)
    }

    /// Traz esta, se ainda não estiver aqui.
    pub fn want(&mut self, from: &Source, hash: &str, most: u64) {
        if self.ready.contains(hash) || self.asked.get(hash).is_some_and(|at| at.elapsed() < AGAIN)
        {
            return;
        }
        let Some(shelf) = &self.shelf else { return };
        if shelf.get(hash, most).is_some() {
            self.ready.insert(hash.to_owned());
            return;
        }
        self.asked.insert(hash.to_owned(), Instant::now());
        lock(&self.queue).push_back(Wanted { from: from.clone(), hash: hash.to_owned(), most });
        if self.working.fetch_add(1, Ordering::SeqCst) >= AT_ONCE {
            self.working.fetch_sub(1, Ordering::SeqCst);
            return;
        }
        let (queue, arrived) = (self.queue.clone(), self.arrived.clone());
        let (working, shelf) = (self.working.clone(), shelf.clone());
        std::thread::spawn(move || {
            loop {
                let next = lock(&queue).pop_front();
                let Some(Wanted { from, hash, most }) = next else { break };
                if let Ok(data) = fetch((&from.address, &from.me, from.server), &hash, most) {
                    shelf.put(&hash, &data);
                    lock(&arrived).push(hash);
                }
            }
            working.fetch_sub(1, Ordering::SeqCst);
        });
    }

    /// Recebe as que chegaram.
    pub fn follow(&mut self) {
        self.ready.extend(std::mem::take(&mut *lock(&self.arrived)));
    }
}
