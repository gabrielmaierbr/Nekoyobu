//! Um vídeo que todos veem ao mesmo tempo. Cada programa toca o arquivo que tem: aqui só se combina
//! em que ponto ele está.

use std::time::Instant;

use nekoyobu_protocol::{Control, PeerId, Reel, clean_text};

use super::Node;
use crate::snapshot::FileId;

/// Nenhum vídeo dura mais que isto, em milésimos.
const LONGEST: u64 = 24 * 3600 * 1000;

/// O que alguém faz com o vídeo.
#[derive(Debug, Clone)]
pub enum Cue {
    /// O arquivo já foi oferecido, com este número.
    Start {
        title: String,
        size: u64,
        file: u32,
    },
    At {
        at: u64,
        paused: bool,
    },
    /// Os outros também mexem nele, ou só eu.
    Share(bool),
    End,
}

/// O grupo de um arquivo oferecido para isto: ele não é uma mensagem, e não aparece na conversa. Um
/// programa de antes da 0.24.0 o mostra como um arquivo comum.
pub const TOGETHER: u32 = u32::MAX;

/// O vídeo, e quem mexeu nele por último.
#[derive(Debug)]
pub struct Rolling {
    pub reel: Reel,
    pub since: Instant,
    from: PeerId,
}

impl Rolling {
    fn new(reel: Reel, from: PeerId) -> Self {
        Self { reel, since: Instant::now(), from }
    }

    /// Onde ele está agora.
    fn moved(&self) -> Reel {
        let passed = if self.reel.paused { 0 } else { self.since.elapsed().as_millis() };
        Reel { at: self.reel.at + u64::try_from(passed).unwrap_or(0), ..self.reel.clone() }
    }
}

impl Node {
    pub(super) fn cue(&mut self, cue: Cue) {
        let me = self.me.id;
        let reel = match (cue, self.reel.as_ref().map(|it| &it.reel)) {
            (Cue::Start { title, size, file }, None) => {
                Reel { by: me, title, size, file, at: 0, paused: true, turn: 0, shared: false }
            }
            (Cue::At { at, paused }, Some(reel)) if reel.by == me || reel.shared => {
                Reel { at: at.min(LONGEST), paused, turn: reel.turn + 1, ..reel.clone() }
            }
            (Cue::Share(shared), Some(reel)) if reel.by == me => {
                // O ponto vai junto: quem ouve isto recomeça a contar daqui.
                let now = self.reel.as_ref().map(Rolling::moved).unwrap_or(reel.clone());
                Reel { shared, turn: reel.turn + 1, ..now }
            }
            (Cue::End, Some(reel)) if reel.by == me => {
                let file = reel.file;
                self.reel = None;
                self.has_ended_reel = true;
                self.broadcast(&Control::Together(None));
                // Ninguém mais o vê: o que falta do arquivo não precisa chegar.
                return self.stop_file(FileId { owner: None, number: file });
            }
            _ => return,
        };
        self.broadcast(&Control::Together(Some(reel.clone())));
        self.reel = Some(Rolling::new(reel, me));
    }

    /// A quem acabou de se ligar, só quem o começou conta.
    pub(super) fn show_reel(&mut self, id: PeerId) {
        let mine = self.reel.as_ref().filter(|it| it.reel.by == self.me.id).map(Rolling::moved);
        // Quem estava sem ligação quando o meu acabou ainda o vê parado.
        if mine.is_some() || self.has_ended_reel {
            self.send(id, &Control::Together(mine));
        }
    }

    pub(super) fn hear_reel(&mut self, from: PeerId, reel: Option<Reel>) {
        let now = self.reel.as_ref().map(|it| (&it.reel, it.from));
        let Some(reel) = reel else {
            if now.is_some_and(|(now, _)| now.by == from) {
                self.reel = None;
            }
            return;
        };
        // Só quem começou muda, a não ser que tenha deixado os outros. E só ele deixa.
        if now.is_some_and(|(now, _)| {
            from != now.by && (!now.shared || reel.shared != now.shared || reel.title != now.title)
        }) {
            return;
        }
        let is_it = |now: &Reel| (now.by, now.file) == (reel.by, reel.file);
        let is_news = match now {
            // Dois mexendo ao mesmo tempo: vale o de número menor, para todos ficarem iguais.
            Some((now, last)) if is_it(now) => {
                reel.turn > now.turn || (reel.turn == now.turn && from < last)
            }
            Some((now, _)) => now.by == from && reel.by == from,
            None => reel.by == from,
        };
        if is_news {
            let title = clean_text(&reel.title).chars().take(200).collect();
            let at = reel.at.min(LONGEST);
            self.reel = Some(Rolling::new(Reel { title, at, ..reel }, from));
        }
    }

    /// Sem quem o começou, ele acaba.
    pub(super) fn follow_reel(&mut self) {
        let is_here = |id| self.members.iter().any(|member| member.id == id);
        if self.reel.as_ref().is_some_and(|it| !is_here(it.reel.by)) {
            self.reel = None;
        }
    }
}
