//! As ligações por onde passam fotos, imagens e arquivos.
//!
//! Abrir uma custa umas quatro idas e voltas antes do primeiro byte: em um servidor longe, quase um
//! segundo. Por isso a mesma serve para um arquivo depois do outro, e poucas ficam abertas de uma vez.

use std::collections::HashMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use nekoyobu_protocol::PublicKey;

use crate::line::Packet;
use crate::{Address, Ask, Key, Line, Purpose, Result, Tell};

/// Ligações de coisas pequenas ao mesmo tempo, com cada servidor.
const MOST: usize = 4;
/// Sem uso por este tempo, fecha. O servidor também desiste, depois de um minuto.
const KEPT: Duration = Duration::from_secs(20);
/// Quanto espera por uma livre.
const PATIENCE: Duration = Duration::from_secs(60);

/// Por conta: um computador pode ter mais de um perfil, e o servidor sabe quem é quem pela ligação.
type Place = (String, PublicKey, PublicKey);

#[derive(Default)]
struct Lines {
    idle: Vec<(Place, Line, Instant)>,
    busy: HashMap<Place, usize>,
    /// Há quem feche as paradas.
    is_swept: bool,
}

static LINES: Mutex<Option<Lines>> = Mutex::new(None);
static FREE: Condvar = Condvar::new();

fn lines() -> MutexGuard<'static, Option<Lines>> {
    LINES.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Lines {
    fn close_old(&mut self) {
        self.idle.retain(|(_, _, since)| since.elapsed() < KEPT);
    }
}

/// O lugar entre as poucas de uma vez. Descartar dá a vez a outra.
struct Turn(Place);

impl Turn {
    fn take(place: &Place) -> Result<Self> {
        let until = Instant::now() + PATIENCE;
        let mut all = lines();
        loop {
            let now = all.get_or_insert_default().busy.entry(place.clone()).or_default();
            if *now < MOST {
                *now += 1;
                return Ok(Self(place.clone()));
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err("todas as ligações estão ocupadas".into());
            }
            all = FREE.wait_timeout(all, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        let mut all = lines();
        let busy = &mut all.get_or_insert_default().busy;
        if let Some(now) = busy.get_mut(&self.0) {
            *now -= 1;
            if *now == 0 {
                busy.remove(&self.0);
            }
        }
        FREE.notify_one();
    }
}

/// Uma ligação pronta para um arquivo.
pub struct Borrowed {
    pub line: Line,
    /// De onde o arquivo começa.
    pub from: u64,
    /// O servidor aceita outro depois deste.
    is_lasting: bool,
    place: Place,
    _turn: Option<Turn>,
}

impl Borrowed {
    /// Acabou bem, e nada ficou no caminho: fica para a próxima vez.
    pub fn give_back(self) {
        if !self.is_lasting {
            return self.line.close();
        }
        let mut all = lines();
        let lines = all.get_or_insert_default();
        lines.close_old();
        lines.idle.push((self.place, self.line, Instant::now()));
        if !std::mem::replace(&mut lines.is_swept, true) {
            std::thread::spawn(sweep);
        }
    }
}

/// Fecha as que ninguém mais usou, e para quando não há nenhuma.
fn sweep() {
    loop {
        std::thread::sleep(KEPT / 4);
        let mut all = lines();
        let lines = all.get_or_insert_default();
        lines.close_old();
        if lines.idle.is_empty() {
            lines.is_swept = false;
            return;
        }
    }
}

/// O que o servidor respondeu ao pedido.
enum Answer {
    Ready(u64, bool),
    Sorry(String),
}

fn answer(line: &mut Line, limit: Duration) -> Result<Answer> {
    match line.wait::<Tell>(limit)? {
        Packet::Message(Tell::Ready { from, more }) => Ok(Answer::Ready(from, more)),
        Packet::Message(Tell::Sorry { why, .. }) => Ok(Answer::Sorry(format!("{why:?}"))),
        _ => Err("o servidor não aceitou o arquivo".into()),
    }
}

/// Uma ligação para isto: uma que esteja parada ou, sem ela, uma nova. `is_small`: espera a vez entre as
/// poucas de cada servidor. Um arquivo grande não prende o lugar das fotos.
pub fn borrow(
    (address, me, server): (&Address, &Key, PublicKey),
    purpose: &Purpose,
    is_small: bool,
    limit: Duration,
    open: impl Fn(Purpose) -> Result<Line>,
) -> Result<Borrowed> {
    let place = (address.to_string(), server, me.public());
    let turn = if is_small { Some(Turn::take(&place)?) } else { None };
    loop {
        let idle = {
            let mut all = lines();
            let lines = all.get_or_insert_default();
            lines.close_old();
            let at = lines.idle.iter().rposition(|(of, ..)| *of == place);
            at.map(|at| lines.idle.swap_remove(at).1)
        };
        let is_new = idle.is_none();
        let line = match idle {
            None => open(purpose.clone())?,
            // Uma parada pode ter caído sem avisar: tenta a próxima.
            Some(mut line) => match line.send(&Ask::Next(purpose.clone())) {
                Ok(()) => line,
                Err(_) => continue,
            },
        };
        let mut line = line;
        match answer(&mut line, limit) {
            Ok(Answer::Ready(from, is_lasting)) => {
                return Ok(Borrowed { line, from, is_lasting, place, _turn: turn });
            }
            Ok(Answer::Sorry(why)) => {
                // Só um servidor que aceita vários continua depois de um não.
                let kept = Borrowed { line, from: 0, is_lasting: !is_new, place, _turn: turn };
                kept.give_back();
                return Err(why.into());
            }
            Err(error) if is_new => return Err(error),
            Err(_) => {}
        }
    }
}
