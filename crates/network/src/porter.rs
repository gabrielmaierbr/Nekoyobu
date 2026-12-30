//! Arquivos das conversas com amigos, entre os dispositivos da mesma conta. O amigo só fala com o que
//! atende: o que outro dispositivo manda passa por ele antes, e o que outro quer ver ele recebe e repassa.
//!
//! Entre os dois dispositivos, cada um viaja como em qualquer conversa, com a conferência e a retomada de
//! sempre. O que passa por aqui fica em uma pasta que some com o programa.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use nekoyobu_protocol::PublicKey;

use crate::mirror::Step;
use crate::snapshot::{FileId, Snapshot, Transfer, TransferState};

/// Um dispositivo quer este arquivo da conversa com o amigo.
pub struct Want {
    pub device: PublicKey,
    pub key: PublicKey,
    pub number: u32,
    /// Fui eu que mandei, por aqui.
    pub mine: bool,
}

/// Um arquivo que outro dispositivo manda ao amigo.
pub struct Upload {
    pub device: PublicKey,
    pub key: PublicKey,
    /// O número dele no dispositivo de onde vem, e o da mensagem de que faz parte.
    pub number: u32,
    pub group: u32,
    pub name: String,
    /// E na ligação entre os dois.
    pub file: u32,
    /// Já oferecido ao amigo: em que ligação, com que número, e o que já contei.
    pub sent: Option<(u64, u32)>,
    pub told: Option<(Step, u64)>,
}

/// Do outro lado: um arquivo que pedi a quem atende.
pub struct Taking {
    pub key: PublicKey,
    pub id: FileId,
    pub target: PathBuf,
    pub replaces: bool,
    /// O número dele na ligação com quem atende, quando vier.
    pub file: Option<u32>,
}

#[derive(Default)]
pub struct Porter {
    pub wants: Vec<Want>,
    pub uploads: Vec<Upload>,
    pub takings: Vec<Taking>,
    /// Onde está o que mandei a cada amigo por aqui.
    pub paths: HashMap<(PublicKey, u32), PathBuf>,
    /// O número que uma mensagem ou arquivo de outro dispositivo ganhou.
    pub numbers: HashMap<(PublicKey, PublicKey, u32), u32>,
    folder: Option<PathBuf>,
    last: u32,
}

impl Porter {
    /// Um lugar novo para um arquivo com este nome. `None` se o disco não deixa.
    pub fn place(&mut self, name: &str) -> Option<PathBuf> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let new = || {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("Nekoyobu-passagem-{}-{number}", std::process::id());
            std::env::temp_dir().join(name)
        };
        let folder = self.folder.get_or_insert_with(new);
        self.last += 1;
        // O nome vai junto: é o que o amigo vê. Cada um na sua pasta, para dois iguais não brigarem.
        let place = folder.join(self.last.to_string());
        std::fs::create_dir_all(&place).ok()?;
        Some(place.join(name))
    }

    pub fn is_idle(&self) -> bool {
        self.wants.is_empty() && self.uploads.is_empty() && self.takings.is_empty()
    }
}

impl Drop for Porter {
    fn drop(&mut self) {
        if let Some(folder) = &self.folder {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// O arquivo que o outro lado desta sala ofereceu com este número.
pub fn theirs(snapshot: &Snapshot, number: u32) -> Option<&Transfer> {
    snapshot.transfers.iter().find(|it| it.id.owner.is_some() && it.id.number == number)
}

pub fn mine(snapshot: &Snapshot, number: u32) -> Option<&Transfer> {
    snapshot.transfers.iter().find(|it| it.id.owner.is_none() && it.id.number == number)
}

pub fn size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|about| about.len())
}

pub const fn is_over(state: &TransferState) -> bool {
    matches!(state, TransferState::Refused | TransferState::Cancelled | TransferState::Failed(_))
}
