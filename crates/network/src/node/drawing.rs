//! Desenhar por cima da tela que alguém compartilha. Só quem ela deixa.

use nekoyobu_protocol::{Control, Ink, PeerId, Pens, Sketch};

use super::Node;
use crate::snapshot::Event;

impl Node {
    /// Quem pode desenhar na minha tela.
    pub(super) fn let_draw(&mut self, pens: Pens) {
        if self.pens != pens {
            self.broadcast(&Control::Pens(pens.clone()));
            self.pens = pens;
        }
    }

    /// Quanto os desenhos ficam na minha tela, ou que os apaguei.
    pub(super) fn ink(&mut self, ink: Ink) {
        if let Ink::Stays(_) = ink {
            self.ink = Some(ink);
        }
        self.broadcast(&Control::Ink(ink));
    }

    pub(super) fn show_pens(&mut self, id: PeerId) {
        if let Some(ink) = self.ink {
            self.send(id, &Control::Ink(ink));
        }
        if self.pens != Pens::Nobody {
            self.send(id, &Control::Pens(self.pens.clone()));
        }
    }

    /// Um traço meu na tela de alguém, ou na minha. Vai a todos: quem não assiste não mostra.
    pub(super) fn sketch(&mut self, sketch: Sketch) {
        let me = self.me.id;
        if self.can_draw(sketch.on, me) && sketch.is_clean() {
            self.broadcast(&Control::Sketch(sketch));
        }
    }

    fn can_draw(&mut self, on: PeerId, who: PeerId) -> bool {
        if on == self.me.id {
            return who == on || self.pens.has(who);
        }
        who == on || self.peer(on).is_some_and(|peer| peer.pens.has(who))
    }

    pub(super) fn hear_sketch(&mut self, from: PeerId, sketch: Sketch) {
        if self.can_draw(sketch.on, from) && sketch.is_clean() {
            let on = Some(sketch.on).filter(|on| *on != self.me.id);
            self.board.tell(Event::Sketched { by: from, on, sketch });
        }
    }
}
