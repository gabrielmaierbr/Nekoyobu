//! Entrega à janela cada imagem que a placa terminou, sem parar quem a pediu.
//!
//! Com um jogo usando a placa inteira, cada uma demora mais de 60 ms. Quem espera é outra thread:
//! assim várias andam juntas, e o vídeo não se acumula atrás de uma só.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Duration;

use nekoyobu_clock as clock;

use crate::texture::{End, SharedTexture};
use crate::{Frame, Screen};

/// Imagem pedida à placa, que ainda pode não ter terminado.
struct Drawn {
    size: (u32, u32),
    texture: Arc<SharedTexture>,
    end: End,
    /// `None` quando não há atraso a mostrar.
    captured_at: Option<u64>,
}

pub struct Outlet {
    ready: Sender<Drawn>,
    /// Quantas a placa ainda não terminou.
    waiting: Arc<AtomicUsize>,
    most: usize,
}

impl Outlet {
    /// Até `most` imagens na placa ao mesmo tempo.
    pub fn new(screen: Arc<Screen>, most: usize) -> Self {
        let (ready, pictures) = channel::<Drawn>();
        let waiting = Arc::new(AtomicUsize::new(0));
        let left = waiting.clone();
        thread::spawn(move || {
            for Drawn { size, texture, end, captured_at } in pictures {
                match end.wait() {
                    Ok(()) => {
                        let now = clock::now();
                        let captured_at = captured_at.unwrap_or(now);
                        let delay = Duration::from_nanos(now.saturating_sub(captured_at));
                        screen.publish(Frame { size, texture, captured_at }, delay);
                    }
                    Err(error) => screen.fail(error.to_string()),
                }
                left.fetch_sub(1, Ordering::Relaxed);
            }
        });
        Self { ready, waiting, most }
    }

    pub fn is_full(&self) -> bool {
        self.waiting.load(Ordering::Relaxed) >= self.most
    }

    /// Sem textura livre, a janela ainda desenha as anteriores.
    pub fn send(
        &self,
        size: (u32, u32),
        written: Option<(Arc<SharedTexture>, End)>,
        captured_at: Option<u64>,
    ) {
        if let Some((texture, end)) = written {
            self.waiting.fetch_add(1, Ordering::Relaxed);
            let _ = self.ready.send(Drawn { size, texture, end, captured_at });
        }
    }
}
