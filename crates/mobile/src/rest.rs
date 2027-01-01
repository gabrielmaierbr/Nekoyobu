//! O cochilo: com o app fora da tela e nada acontecendo, o celular solta o processador e o rádio, e só o que chega
//! ou o despertador do Android o acordam. Ver `WatchService.kt`.

use std::time::{Duration, Instant};

use crate::App;

/// Fora da tela por este tempo, cochila.
const SETTLES: Duration = Duration::from_secs(60);
/// Acordado por algo que chegou, volta a cochilar depois deste.
const AGAIN: Duration = Duration::from_secs(12);
/// Sem servidor nenhum que peça antes, o sinal de vida é a cada tanto: um roteador esquece uma ligação parada.
const BEAT: Duration = Duration::from_secs(5 * 60);

#[derive(Default)]
pub struct Rest {
    /// A última vez que houve o que fazer.
    since: Option<Instant>,
    /// O processador pode dormir.
    is_on: bool,
    /// Já cochilou desde que a pessoa saiu: as ligações com os amigos acabaram, e os servidores só mandam avisos.
    has_napped: bool,
    beats: u64,
}

impl App {
    pub(crate) fn follow_rest(&mut self) {
        let Some(account) = &self.account else {
            self.rest = Rest::default();
            return;
        };
        if !self.is_away {
            if self.rest.has_napped {
                account.nap.set(false);
                self.hubs.doze(account, false);
                self.circle.doze(false);
                // Quem esperava dormindo volta a olhar.
                nekoyobu_clock::stir();
            }
            self.rest = Rest::default();
            return;
        }
        // Sem avisos, quem desliga tudo é outro: ver `is_deaf`.
        let is_busy = std::mem::take(&mut self.circle.has_stirred)
            || self.is_deaf
            || self.call.is_some()
            || self.bringing.is_some()
            || self.care.is_lending()
            || self.circle.is_busy()
            || self.hubs.is_busy();
        let since = *self.rest.since.get_or_insert_with(Instant::now);
        if is_busy {
            self.rest.since = Some(Instant::now());
            self.rest.is_on = false;
            return;
        }
        let wait = if self.rest.has_napped { AGAIN } else { SETTLES };
        let wait = if self.is_hasty { Duration::from_secs(4) } else { wait };
        if self.rest.is_on || since.elapsed() < wait {
            return;
        }
        account.nap.set(true);
        self.hubs.doze(account, true);
        self.circle.doze(true);
        (self.rest.is_on, self.rest.has_napped) = (true, true);
    }

    /// A pessoa fez algo com o app fora da tela: volta tudo por um tempo, como se ele tivesse aberto.
    pub(crate) fn rouse(&mut self) {
        if let Some(account) = self.account.as_ref().filter(|_| self.rest.has_napped) {
            account.nap.set(false);
            self.hubs.doze(account, false);
            self.circle.doze(false);
            nekoyobu_clock::stir();
        }
        self.rest = Rest::default();
    }

    /// Chegou algo: fica acordado até ver o que é.
    pub(crate) fn stir(&mut self) {
        if let Some(account) = self.account.as_ref().filter(|_| self.rest.is_on) {
            account.nap.set(false);
            (self.rest.is_on, self.rest.since) = (false, Some(Instant::now()));
        }
    }

    pub(crate) fn beat(&mut self) {
        self.rest.beats += 1;
        if let Some(account) = &self.account {
            account.nap.beat();
        }
        self.hubs.beat(self.rest.beats);
        if self.rest.is_on && self.hubs.is_busy() {
            // Olhar um servidor na casa de alguém leva um tempo.
            nekoyobu_clock::stir();
        }
    }

    pub(crate) fn rests(&self) -> Option<u64> {
        let wait = self.hubs.patience().map_or(BEAT, |it| it.min(BEAT));
        self.rest.is_on.then_some(wait.as_secs())
    }
}
