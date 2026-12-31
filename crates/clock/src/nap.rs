//! O cochilo do celular: com o app fora da tela, o processador dorme até algo chegar. Quem segura e solta o
//! aparelho é o Android; aqui fica o que as threads das ligações combinam entre si.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Se quem o tem deve poupar o aparelho, e quantas vezes já se pediu um sinal de vida. As cópias são o mesmo.
#[derive(Debug, Clone, Default)]
pub struct Nap(Arc<(AtomicBool, AtomicU64)>);

impl Nap {
    pub fn is_on(&self) -> bool {
        self.0.0.load(Ordering::Relaxed)
    }

    pub fn set(&self, on: bool) {
        self.0.0.store(on, Ordering::Relaxed);
    }

    /// É hora de mostrar aos servidores que ainda estou aqui: dormindo, o relógio destas threads para.
    pub fn beat(&self) {
        self.0.1.fetch_add(1, Ordering::Relaxed);
    }

    pub fn beats(&self) -> u64 {
        self.0.1.load(Ordering::Relaxed)
    }
}

static STIRRED: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

/// Chegou algo que o app precisa ver.
pub fn stir() {
    *STIRRED.0.lock().unwrap_or_else(PoisonError::into_inner) = true;
    STIRRED.1.notify_all();
}

/// Espera algo chegar, até este tempo. Verdadeiro se chegou, também antes de esperar.
pub fn await_stir(limit: Duration) -> bool {
    let until = Instant::now() + limit;
    let mut stirred = STIRRED.0.lock().unwrap_or_else(PoisonError::into_inner);
    while !*stirred {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            break;
        }
        stirred = STIRRED.1.wait_timeout(stirred, left).unwrap_or_else(PoisonError::into_inner).0;
    }
    std::mem::take(&mut *stirred)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_arrives_wakes_the_one_who_waits() {
        assert!(!await_stir(Duration::from_millis(20)));
        stir();
        assert!(await_stir(Duration::ZERO) && !await_stir(Duration::ZERO));
        let start = Instant::now();
        std::thread::spawn(|| {
            std::thread::sleep(Duration::from_millis(50));
            stir();
        });
        assert!(await_stir(Duration::from_secs(20)) && start.elapsed() < Duration::from_secs(10));
        let nap = Nap::default();
        let other = nap.clone();
        nap.set(true);
        nap.beat();
        assert!(other.is_on() && other.beats() == 1);
    }
}
