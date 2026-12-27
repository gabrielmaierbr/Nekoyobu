//! Nekoyobu: recomeça o desenho quando a placa ou a memória falham, sem fechar o programa.
//!
//! O wgpu entra em pânico quando não consegue memória, ou quando o Windows reinicia a placa. Aqui o
//! pânico é contido, tudo o que a janela tem na placa é solto e, um pouco depois, criado de novo.
use crate::graphics::compositor::Information;

use std::cell::{Cell, RefCell};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Quanto esperar antes de tentar outra vez.
pub const PAUSE: Duration = Duration::from_secs(2);
/// Mais que isto em [`WINDOW`], e não é passageiro.
const MOST: usize = 8;
const WINDOW: Duration = Duration::from_secs(120);
/// Tentativas até aceitar o que houver. Dá um minuto para um driver que está sendo trocado.
pub(crate) const PATIENCE: u32 = 30;

/// Se o que desenha agora serve no lugar do de antes. Enquanto o driver não volta, o Windows oferece
/// uma placa de mentira, que é o processador.
pub(crate) fn is_same(usual: &Information, now: &Information) -> bool {
    let is_fake = |it: &Information| it.adapter.starts_with("Microsoft Basic");
    now.backend == usual.backend && (is_fake(usual) || !is_fake(now))
}

thread_local! {
    static DRAWING: Cell<bool> = const { Cell::new(false) };
    static FALLS: RefCell<Vec<Instant>> = const { RefCell::new(Vec::new()) };
}
static PRETEND: AtomicBool = AtomicBool::new(false);
static REST: AtomicBool = AtomicBool::new(false);

/// As janelas que ninguém vê soltam o que têm na placa. Pode ser pedido de qualquer lugar do programa.
pub fn rest() {
    REST.store(true, Ordering::Relaxed);
}

pub(crate) fn wants_rest() -> bool {
    REST.swap(false, Ordering::Relaxed)
}

/// O pânico desta thread será contido, e o programa segue. Quem anota as falhas pergunta aqui antes de
/// fechar.
pub fn is_contained() -> bool {
    let is_rare = || {
        FALLS.with_borrow_mut(|falls| {
            falls.retain(|at| at.elapsed() < WINDOW);
            falls.len() < MOST
        })
    };
    DRAWING.get() && is_rare()
}

/// Para testes: o próximo desenho falha como se não houvesse memória.
pub fn pretend() {
    PRETEND.store(true, Ordering::Relaxed);
}

/// `None` quando falhou.
pub(crate) fn contain<T>(work: impl FnOnce() -> T) -> Option<T> {
    DRAWING.set(true);
    let result = catch_unwind(AssertUnwindSafe(|| {
        assert!(
            !PRETEND.swap(false, Ordering::Relaxed),
            "wgpu error: Out of Memory (de teste)"
        );
        work()
    }));
    DRAWING.set(false);
    if result.is_err() {
        FALLS.with_borrow_mut(|falls| falls.push(Instant::now()));
    }
    result.ok()
}
