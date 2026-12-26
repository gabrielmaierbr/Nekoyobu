//! Desenhar por cima de uma tela compartilhada. Quem compartilha escolhe quem pode, e o traço some
//! sozinho em pouco tempo.

use std::time::{Duration, Instant};

use nekoyobu_network::{PeerId, Pens, Sketch};
use nekoyobu_video::{Ink, Region, Trace, place_of};

use super::{App, Stage};

/// Quanto um traço fica inteiro depois do último ponto, e quando já sumiu.
const STAYS: Duration = Duration::from_millis(2500);
const GONE: Duration = Duration::from_millis(3000);
/// Um traço muito longo perde o começo, e muitos traços perdem os primeiros.
const MOST_POINTS: usize = 1500;
const MOST_STROKES: usize = 120;
/// Pontos que saem juntos.
const TOGETHER: usize = 12;

/// As cores, uma por pessoa. Fortes, para se ver por cima de qualquer jogo.
pub const COLORS: [[u8; 3]; 6] = [
    [255, 77, 77],
    [255, 176, 32],
    [64, 220, 110],
    [64, 190, 255],
    [190, 120, 255],
    [255, 110, 200],
];

#[derive(Debug, Clone)]
pub enum DrawingMessage {
    /// Pega ou solta o lápis.
    Pencil,
    /// Começa um traço na tela desta pessoa. De 0 a 1 em cada lado.
    Start(PeerId, (f32, f32)),
    Move((f32, f32)),
    End,
    /// Quem pode desenhar na minha.
    Allow(Pens),
    /// Todos podem, ou ninguém. E uma pessoa só.
    AllowAll(bool),
    AllowOne(PeerId, bool),
    /// Apaga tudo e desliga.
    Clear,
}

#[derive(Debug)]
pub struct Stroke {
    /// Na tela de quem. `None`, na minha.
    pub on: Option<PeerId>,
    /// `None`, eu.
    by: Option<PeerId>,
    line: u32,
    pub color: [u8; 3],
    pub points: Vec<(f32, f32)>,
    at: Instant,
}

impl Stroke {
    pub fn alpha(&self) -> f32 {
        let passed = self.at.elapsed();
        let left = GONE.saturating_sub(passed).as_secs_f32() / (GONE - STAYS).as_secs_f32();
        left.clamp(0.0, 1.0)
    }
}

#[derive(Debug, Default)]
pub struct Drawing {
    pub strokes: Vec<Stroke>,
    /// Estou com o lápis na mão.
    pub has_pencil: bool,
    /// Quem pode desenhar na minha tela.
    pub pens: Pens,
    line: u32,
    /// O traço que faço agora: na tela de quem, e o que ainda não saiu.
    now: Option<(PeerId, Vec<(u16, u16)>)>,
    ink: Ink,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn pack((x, y): (f32, f32)) -> (u16, u16) {
    let part = |value: f32| (value.clamp(0.0, 1.0) * 65535.0) as u16;
    (part(x), part(y))
}

fn unpack((x, y): (u16, u16)) -> (f32, f32) {
    (f32::from(x) / 65535.0, f32::from(y) / 65535.0)
}

/// A parte da área que está sendo mostrada.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
fn part_of([left, top, right, bottom]: [i32; 4], region: Option<Region>) -> [i32; 4] {
    let Some(region) = region else { return [left, top, right, bottom] };
    let (wide, tall) = ((right - left) as f32, (bottom - top) as f32);
    let (x, y) = (left + (region.x * wide) as i32, top + (region.y * tall) as i32);
    [x, y, x + (region.width * wide) as i32, y + (region.height * tall) as i32]
}

impl Drawing {
    fn add(
        &mut self,
        (on, by, line): (Option<PeerId>, Option<PeerId>, u32),
        tint: u8,
        points: impl IntoIterator<Item = (f32, f32)>,
    ) {
        let is_it = |it: &Stroke| (it.on, it.by, it.line) == (on, by, line);
        let stroke = match self.strokes.iter().rposition(is_it) {
            Some(at) => &mut self.strokes[at],
            None => {
                let color = COLORS[usize::from(tint) % COLORS.len()];
                let new = Stroke { on, by, line, color, points: Vec::new(), at: Instant::now() };
                self.strokes.push(new);
                let extra = self.strokes.len().saturating_sub(MOST_STROKES);
                self.strokes.drain(..extra);
                let last = self.strokes.len() - 1;
                &mut self.strokes[last]
            }
        };
        stroke.points.extend(points);
        stroke.at = Instant::now();
        let extra = stroke.points.len().saturating_sub(MOST_POINTS);
        stroke.points.drain(..extra);
    }

    pub fn has_on(&self, on: Option<PeerId>) -> bool {
        self.strokes.iter().any(|stroke| stroke.on == on)
    }
}

impl App {
    /// A minha cor, a mesma em todas as telas.
    fn my_tint(&self) -> u8 {
        self.identity.as_ref().map_or(0, |it| it.key().0[0] % 6)
    }

    fn send_strokes(&mut self) {
        let tint = self.my_tint();
        let line = self.drawing.line;
        let Some((on, waiting)) = &mut self.drawing.now else { return };
        if waiting.is_empty() {
            return;
        }
        let (on, points) = (*on, std::mem::take(waiting));
        self.with_room(|room| room.sketch(Sketch { on, line, tint, points: points.clone() }));
    }

    pub(super) fn draw(&mut self, message: DrawingMessage) {
        match message {
            DrawingMessage::Pencil => self.drawing.has_pencil = !self.drawing.has_pencil,
            DrawingMessage::Start(on, point) => {
                self.drawing.line = self.drawing.line.wrapping_add(1);
                self.drawing.now = Some((on, vec![pack(point)]));
                let (key, tint) = ((Some(on), None, self.drawing.line), self.my_tint());
                self.drawing.add(key, tint, [point]);
            }
            DrawingMessage::Move(point) => {
                let Some((on, waiting)) = &mut self.drawing.now else { return };
                waiting.push(pack(point));
                let (on, is_full) = (*on, waiting.len() >= TOGETHER);
                let (key, tint) = ((Some(on), None, self.drawing.line), self.my_tint());
                self.drawing.add(key, tint, [point]);
                if is_full {
                    self.send_strokes();
                }
            }
            DrawingMessage::End => {
                self.send_strokes();
                self.drawing.now = None;
            }
            DrawingMessage::Allow(pens) => {
                self.drawing.pens = pens.clone();
                self.with_room(|room| room.let_draw(pens.clone()));
            }
            DrawingMessage::AllowAll(on) => {
                let pens = if on { Pens::All } else { Pens::Nobody };
                self.draw(DrawingMessage::Allow(pens));
            }
            DrawingMessage::AllowOne(id, on) => {
                let Stage::Call(call) = &self.stage else { return };
                // Tirar uma de “todos” deixa as outras.
                let all = call.snapshot.people.iter().map(|person| person.id);
                let mut some: Vec<_> = all.filter(|it| self.drawing.pens.has(*it)).collect();
                some.retain(|it| *it != id);
                if on {
                    some.push(id);
                }
                let pens = if some.is_empty() { Pens::Nobody } else { Pens::Some(some) };
                self.draw(DrawingMessage::Allow(pens));
            }
            DrawingMessage::Clear => {
                self.drawing.strokes.clear();
                (self.drawing.now, self.drawing.has_pencil) = (None, false);
                self.drawing.ink.hide();
                if self.drawing.pens != Pens::Nobody {
                    self.draw(DrawingMessage::Allow(Pens::Nobody));
                }
            }
        }
    }

    /// Alguém desenhou. A rede já conferiu se ele pode.
    pub(super) fn heard_sketch(&mut self, by: PeerId, on: Option<PeerId>, sketch: &Sketch) {
        let points = sketch.points.iter().copied().map(unpack);
        self.drawing.add((on, Some(by), sketch.line), sketch.tint, points);
    }

    pub(super) fn follow_drawing(&mut self) {
        self.send_strokes();
        self.drawing.strokes.retain(|stroke| stroke.at.elapsed() < GONE);
        let shared = match &self.stage {
            Stage::Call(call) => call.sharing().map(|it| (it.choice.source.id, it.choice.region)),
            _ => None,
        };
        if shared.is_none() {
            // A rede já esqueceu: cada transmissão começa sem ninguém.
            self.drawing.pens = Pens::Nobody;
        }
        if self.drawing.has_pencil && !self.can_draw() {
            (self.drawing.has_pencil, self.drawing.now) = (false, None);
        }
        // Por cima do jogo, só para quem quer algo por cima dele.
        let place = shared.filter(|_| self.settings.interface.overlay);
        let place = place.filter(|_| self.drawing.has_on(None));
        let place = place.and_then(|(id, region)| Some(part_of(place_of(id)?, region)));
        let Some(place) = place else { return self.drawing.ink.hide() };
        #[allow(clippy::cast_precision_loss)]
        let [left, top, right, bottom] = place.map(|it| it as f32);
        let at = |(x, y): &(f32, f32)| (left + x * (right - left), top + y * (bottom - top));
        let mine = self.drawing.strokes.iter().filter(|stroke| stroke.on.is_none());
        let traces = mine.map(|stroke| Trace {
            color: stroke.color,
            alpha: stroke.alpha(),
            points: stroke.points.iter().map(at).collect(),
        });
        let traces = traces.collect();
        self.drawing.ink.show(place, traces);
    }

    /// Alguma tela que vejo me deixa desenhar.
    fn can_draw(&self) -> bool {
        let Stage::Call(call) = &self.stage else { return false };
        call.snapshot.people.iter().any(|person| person.lets_draw && person.watched.screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_of_one_line_stay_together() {
        let mut drawing = Drawing::default();
        let (ana, leo) = (Some(PeerId(1)), Some(PeerId(2)));
        drawing.add((None, ana, 1), 0, [(0.1, 0.1)]);
        drawing.add((None, leo, 1), 1, [(0.5, 0.5)]);
        drawing.add((None, ana, 1), 0, [(0.2, 0.2), (0.3, 0.3)]);
        assert_eq!((drawing.strokes.len(), drawing.strokes[0].points.len()), (2, 3));
        assert!(drawing.has_on(None) && !drawing.has_on(ana));
        for line in 0..500 {
            drawing.add((None, ana, line), 0, [(0.1, 0.1)]);
        }
        assert_eq!(drawing.strokes.len(), MOST_STROKES);
        assert_eq!(unpack(pack((2.0, -1.0))), (1.0, 0.0));
    }

    #[test]
    fn a_region_is_a_part_of_the_monitor() {
        let region = Region { x: 0.5, y: 0.0, width: 0.5, height: 0.25 };
        assert_eq!(part_of([1000, 0, 3000, 1000], Some(region)), [2000, 0, 3000, 250]);
        assert_eq!(part_of([1, 2, 3, 4], None), [1, 2, 3, 4]);
    }
}
