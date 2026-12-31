//! No Android, um app não cria uma cópia presa de si mesmo assim: há um jeito próprio, com um serviço
//! isolado, que ainda não é usado. Quem pede uma recebe que não dá, e abre o som aqui mesmo.

use std::fs::File;
use std::io::{self, ErrorKind};

pub struct Cage(());

impl Cage {
    /// No resto dos sistemas, quem abre vídeos ainda não passa por aqui.
    ///
    /// # Errors
    /// Sempre.
    pub fn start_roomy(_: &str, _: usize) -> io::Result<Self> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn start(_: &str) -> io::Result<Self> {
        Err(ErrorKind::Unsupported.into())
    }

    pub const fn pipes(&mut self) -> Option<(File, File)> {
        None
    }
}

pub const fn confine() -> bool {
    false
}
