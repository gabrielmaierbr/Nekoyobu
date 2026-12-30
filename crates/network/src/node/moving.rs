//! A conversa continua quando a rede do aparelho muda no meio dela: o Wi-Fi pelo 4G, o cabo pelo Wi-Fi.
//!
//! As portas são de um endereço, e ele deixa de existir com a rede. Abrir outras leva alguns segundos, à parte:
//! enquanto isso, o que ainda estiver ligado pelas antigas segue.

use std::thread;
use std::time::{Duration, Instant};

use super::{Command, Node};
use crate::sockets::Sockets;

/// Entre uma troca e outra, para uma rede que vai e volta não dar trabalho sem parar.
const AGAIN: Duration = Duration::from_secs(5);
/// Duas redes podem dar o mesmo endereço. Sem ninguém há este tempo, abre outras portas assim mesmo.
const LOST: Duration = Duration::from_secs(8);
const LOST_AGAIN: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Moving {
    is_busy: bool,
    last: Option<Instant>,
}

impl Moving {
    pub const fn is_busy(&self) -> bool {
        self.is_busy
    }
}

impl Node {
    pub(super) fn follow_network(&mut self, now: Instant) {
        // Ainda entrando, quem cuida é a entrada.
        if self.moving.is_busy || !self.entered || self.sockets.unplugged {
            return;
        }
        let rested = |wait| self.moving.last.is_none_or(|at| now.duration_since(at) > wait);
        let is_lost = self.lost_for(now) > LOST && rested(LOST_AGAIN);
        if !is_lost && !(rested(AGAIN) && self.sockets.has_left()) {
            return;
        }
        (self.moving.is_busy, self.moving.last) = (true, Some(now));
        let (mut network, commands) = (self.network.clone(), self.commands.clone());
        network.hidden = self.sockets.hidden;
        thread::spawn(move || {
            let sockets = Sockets::open(&network).ok().map(|mut sockets| {
                sockets.explore(&network);
                Box::new(sockets)
            });
            let _ = commands.send(Command::Moved(sockets));
        });
    }

    pub(super) fn moved(&mut self, sockets: Option<Box<Sockets>>) {
        self.moving.is_busy = false;
        let Some(sockets) = sockets else { return };
        let was_elsewhere = self.sockets.has_left();
        let Ok(has_kept) = self.sockets.move_to(*sockets) else { return };
        // Os que ainda se formavam só conhecem as portas de antes.
        self.peers.retain(|peer| peer.connected);
        self.try_again_now();
        if was_elsewhere
            && !has_kept
            && let Some(hosting) = &mut self.hosting
        {
            hosting.part();
            self.meet();
        }
    }
}
