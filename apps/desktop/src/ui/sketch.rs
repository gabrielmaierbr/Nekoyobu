//! Os traços por cima da imagem de uma tela, e o lápis para fazê-los.

use std::cell::Cell;
use std::hash::{DefaultHasher, Hash, Hasher};

use iced::mouse::{self, Button, Cursor};
use iced::widget::canvas::{
    self, Action, Cache, Event, Frame, LineCap, LineJoin, Path, Stroke, stroke,
};
use iced::{Color, Element, Fill, Point, Rectangle, Renderer, Theme};
use nekoyobu_network::PeerId;

use crate::app::{Drawing, DrawingMessage, Message};

/// Grossura, em pixels lógicos, e a da beira escura.
const WIDE: f32 = 4.0;
const EDGE: f32 = 6.5;

struct Board<'a> {
    drawing: &'a Drawing,
    /// De quem é a tela. `None`, minha.
    on: Option<PeerId>,
    /// O tamanho da imagem, que fica inteira no meio da área.
    size: (u32, u32),
    /// Posso desenhar agora.
    is_open: bool,
}

/// Por cima da imagem de uma tela. `None` quando não há nada a mostrar nem a fazer.
pub fn board<'a>(
    drawing: &'a Drawing,
    on: Option<PeerId>,
    size: (u32, u32),
    is_open: bool,
) -> Option<Element<'a, Message>> {
    let is_open = is_open && drawing.has_pencil && on.is_some();
    (is_open || drawing.has_on(on)).then(|| {
        let board = Board { drawing, on, size, is_open };
        canvas::Canvas::new(board).width(Fill).height(Fill).into()
    })
}

impl Board<'_> {
    /// Onde a imagem está dentro da área.
    #[allow(clippy::cast_precision_loss)]
    fn picture(&self, bounds: Rectangle) -> Rectangle {
        let (width, height) = (self.size.0.max(1) as f32, self.size.1.max(1) as f32);
        let scale = (bounds.width / width).min(bounds.height / height);
        let (width, height) = (width * scale, height * scale);
        Rectangle {
            x: (bounds.width - width) / 2.0,
            y: (bounds.height - height) / 2.0,
            width,
            height,
        }
    }

    fn place(&self, bounds: Rectangle, at: Point) -> (f32, f32) {
        let picture = self.picture(bounds);
        ((at.x - picture.x) / picture.width, (at.y - picture.y) / picture.height)
    }
}

/// O que fica entre um quadro e outro.
#[derive(Default)]
struct Kept {
    /// Um traço está sendo feito.
    is_drawing: bool,
    /// Os traços prontos, já desenhados, e quais são. Podem ficar centenas deles por muito tempo.
    still: Cache,
    which: Cell<u64>,
}

impl Board<'_> {
    fn trace(&self, frame: &mut Frame, bounds: Rectangle, drawn: &crate::app::Stroke) {
        let picture = self.picture(bounds);
        let at = |(x, y): (f32, f32)| {
            Point::new(picture.x + x * picture.width, picture.y + y * picture.height)
        };
        let Some(first) = drawn.points.first() else { return };
        let path = Path::new(|path| {
            path.move_to(at(*first));
            // Um ponto só também aparece.
            path.line_to(at(*first) + iced::Vector::new(0.1, 0.0));
            drawn.points.iter().skip(1).for_each(|point| path.line_to(at(*point)));
        });
        let [red, green, blue] = drawn.color;
        let alpha = drawn.alpha();
        let line = |width, color: Color| Stroke {
            style: stroke::Style::Solid(color),
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..Stroke::default()
        };
        frame.stroke(&path, line(EDGE, Color::BLACK.scale_alpha(0.45 * alpha)));
        frame.stroke(&path, line(WIDE, Color::from_rgb8(red, green, blue).scale_alpha(alpha)));
    }
}

impl canvas::Program<Message> for Board<'_> {
    type State = Kept;

    fn update(
        &self,
        kept: &mut Kept,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let send = |message| Action::publish(Message::Drawing(message)).and_capture();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if self.is_open => {
                let (x, y) = self.place(bounds, cursor.position_in(bounds)?);
                // Fora da imagem, o clique é do que está embaixo.
                if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
                    return None;
                }
                kept.is_drawing = true;
                Some(send(DrawingMessage::Start(self.on?, (x, y))))
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if kept.is_drawing => {
                let at = cursor.position()?;
                let at = Point::new(at.x - bounds.x, at.y - bounds.y);
                Some(send(DrawingMessage::Move(self.place(bounds, at))))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) if kept.is_drawing => {
                kept.is_drawing = false;
                Some(send(DrawingMessage::End))
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        kept: &Kept,
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: Cursor,
    ) -> Vec<canvas::Geometry> {
        let all = self.drawing.strokes.iter().filter(|stroke| stroke.on == self.on);
        let (still, moving): (Vec<_>, Vec<_>) = all.partition(|stroke| stroke.is_still());
        let mut which = DefaultHasher::new();
        self.size.hash(&mut which);
        still.iter().for_each(|stroke| stroke.mark().hash(&mut which));
        if kept.which.replace(which.finish()) != which.finish() {
            kept.still.clear();
        }
        let still = kept.still.draw(renderer, bounds.size(), |frame| {
            still.iter().for_each(|stroke| self.trace(frame, bounds, stroke));
        });
        let mut frame = Frame::new(renderer, bounds.size());
        moving.iter().for_each(|stroke| self.trace(&mut frame, bounds, stroke));
        vec![still, frame.into_geometry()]
    }

    fn mouse_interaction(&self, _: &Kept, bounds: Rectangle, cursor: Cursor) -> mouse::Interaction {
        if self.is_open && cursor.is_over(bounds) {
            mouse::Interaction::Crosshair
        } else {
            mouse::Interaction::default()
        }
    }
}
