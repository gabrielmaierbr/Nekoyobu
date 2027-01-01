//! Aproximar a tela de alguém: a roda do mouse, ou a pinça no touchpad, aumenta onde o mouse está. Arrastar leva a
//! imagem, e dois cliques a mostram inteira de novo.

use std::time::{Duration, Instant};

use iced::mouse::{self, Button, Cursor, ScrollDelta};
use iced::widget::canvas::{self, Action, Event};
use iced::{Element, Fill, Point, Rectangle, Renderer, Size, Theme, Vector, window};

use super::stage::{Owner, StageMessage};
use crate::app::Message;

/// Quanto dá para aproximar.
const MOST: f32 = 8.0;
/// Quanto muda a cada passo da roda. O touchpad manda pedaços dele.
const STEP: f32 = 1.25;
/// Pontos do touchpad que valem um passo.
const PIXELS: f32 = 60.0;
/// Em quanto tempo ela chega quase toda aonde vai.
const GLIDE: f32 = 0.045;
const TWICE: Duration = Duration::from_millis(400);

/// Quanto está aumentada, e que ponto da imagem fica no meio, de 0 a 1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Zoom {
    near: f32,
    middle: (f32, f32),
}

impl Default for Zoom {
    fn default() -> Self {
        Self { near: 1.0, middle: (0.5, 0.5) }
    }
}

impl Zoom {
    pub fn is_whole(self) -> bool {
        self.near <= 1.0
    }

    /// Onde a imagem inteira fica em uma área deste tamanho. Aumentada, sobra para fora, e nunca deixa um vão que
    /// dava para encher.
    #[allow(clippy::cast_precision_loss)]
    pub fn picture(self, size: (u32, u32), area: Size) -> Rectangle {
        let (width, height) = (size.0.max(1) as f32, size.1.max(1) as f32);
        let scale = (area.width / width).min(area.height / height) * self.near;
        let (width, height) = (width * scale, height * scale);
        let place = |room: f32, long: f32, middle: f32| {
            let centered = (room - long) / 2.0;
            if long <= room {
                centered
            } else {
                (room / 2.0 - middle * long).clamp(room - long, 0.0)
            }
        };
        Rectangle {
            x: place(area.width, width, self.middle.0),
            y: place(area.height, height, self.middle.1),
            width,
            height,
        }
    }

    /// Para as fotos, com uma imagem de 1280 × 720.
    #[cfg(test)]
    pub fn near(self, near: f32, mouse: Point, area: Size) -> Self {
        self.around(near, mouse, (1280, 720), area)
    }

    /// O mesmo, com a imagem neste lugar.
    fn at(near: f32, place: Rectangle, area: Size) -> Self {
        let middle = |room: f32, from: f32, long: f32| (room / 2.0 - from) / long.max(1.0);
        Self {
            near,
            middle: (
                middle(area.width, place.x, place.width),
                middle(area.height, place.y, place.height),
            ),
        }
    }

    /// Aumenta ou diminui, com o que está debaixo do mouse parado no lugar.
    fn around(self, near: f32, mouse: Point, size: (u32, u32), area: Size) -> Self {
        let near = near.clamp(1.0, MOST);
        let old = self.picture(size, area);
        let grown = near / self.near;
        let new = Rectangle {
            x: mouse.x - (mouse.x - old.x) * grown,
            y: mouse.y - (mouse.y - old.y) * grown,
            width: old.width * grown,
            height: old.height * grown,
        };
        Self::at(near, new, area).settled(size, area)
    }

    fn moved(self, by: Vector, size: (u32, u32), area: Size) -> Self {
        let old = self.picture(size, area);
        let new = Rectangle { x: old.x + by.x, y: old.y + by.y, ..old };
        Self::at(self.near, new, area).settled(size, area)
    }

    /// Sem o que passou da borda: senão, voltar custaria arrastar tudo isso de novo.
    fn settled(self, size: (u32, u32), area: Size) -> Self {
        Self::at(self.near, self.picture(size, area), area)
    }
}

struct Lens {
    zoom: Zoom,
    /// O tamanho da imagem.
    size: (u32, u32),
}

/// Por cima da tela de alguém, e por baixo dos traços. Não desenha nada.
pub fn lens<'a>(zoom: Zoom, size: (u32, u32)) -> Element<'a, Message> {
    canvas::Canvas::new(Lens { zoom, size }).width(Fill).height(Fill).into()
}

/// O que se pode aproximar.
pub const fn allows(owner: Owner) -> bool {
    matches!(owner, Owner::Peer(_) | Owner::Camera(Some(_)))
}

#[derive(Default)]
struct Hand {
    /// Até quanto vai, em torno de que ponto, e quando foi o último passo.
    goal: Option<(f32, Point, Instant)>,
    /// Onde o mouse estava, arrastando.
    held: Option<Point>,
    clicked: Option<Instant>,
}

impl canvas::Program<Message> for Lens {
    type State = Hand;

    fn update(
        &self,
        hand: &mut Hand,
        event: &Event,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> Option<Action<Message>> {
        let send = |zoom| Action::publish(Message::Stage(StageMessage::Zoom(zoom)));
        let area = bounds.size();
        match event {
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let mouse = cursor.position_in(bounds)?;
                let steps = match delta {
                    ScrollDelta::Lines { y, .. } => *y,
                    ScrollDelta::Pixels { y, .. } => y / PIXELS,
                };
                let from = hand.goal.map_or(self.zoom.near, |goal| goal.0);
                let near = (from * STEP.powf(steps)).clamp(1.0, MOST);
                // Inteira, e para menos: a roda é de quem está em volta.
                if near <= 1.0 && self.zoom.is_whole() {
                    hand.goal = None;
                    return None;
                }
                hand.goal = Some((near, mouse, Instant::now()));
                Some(Action::request_redraw().and_capture())
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                let (near, mouse, last) = hand.goal?;
                let passed = now.saturating_duration_since(last).as_secs_f32().min(0.05);
                let part = 1.0 - (-passed / GLIDE).exp();
                let next = self.zoom.near * (near / self.zoom.near).powf(part);
                let is_there = (next / near - 1.0).abs() < 0.002;
                hand.goal = (!is_there).then_some((near, mouse, *now));
                let next = if is_there { near } else { next };
                if next == self.zoom.near {
                    return hand.goal.map(|_| Action::request_redraw());
                }
                Some(send(self.zoom.around(next, mouse, self.size, area)))
            }
            Event::Mouse(mouse::Event::ButtonPressed(Button::Left)) if !self.zoom.is_whole() => {
                let mouse = cursor.position_in(bounds)?;
                let is_twice = hand.clicked.is_some_and(|at| at.elapsed() < TWICE);
                hand.clicked = (!is_twice).then(Instant::now);
                if is_twice {
                    (hand.held, hand.goal) = (None, Some((1.0, mouse, Instant::now())));
                    return Some(Action::request_redraw().and_capture());
                }
                (hand.held, hand.goal) = (Some(mouse), None);
                Some(Action::capture())
            }
            // Sem prender o movimento: na tela cheia, ele também mostra os controles.
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let held = hand.held?;
                let mouse = cursor.position()? - Vector::new(bounds.x, bounds.y);
                let by = mouse - held;
                hand.held = Some(mouse);
                if by.x.hypot(by.y) > 1.0 {
                    hand.clicked = None;
                }
                Some(send(self.zoom.moved(by, self.size, area)))
            }
            Event::Mouse(mouse::Event::ButtonReleased(Button::Left)) => {
                hand.held.take().map(|_| Action::capture())
            }
            _ => None,
        }
    }

    fn draw(
        &self,
        _: &Hand,
        _: &Renderer,
        _: &Theme,
        _: Rectangle,
        _: Cursor,
    ) -> Vec<canvas::Geometry> {
        Vec::new()
    }

    fn mouse_interaction(
        &self,
        hand: &Hand,
        bounds: Rectangle,
        cursor: Cursor,
    ) -> mouse::Interaction {
        if hand.held.is_some() {
            mouse::Interaction::Grabbing
        } else if !self.zoom.is_whole() && cursor.is_over(bounds) {
            mouse::Interaction::Grab
        } else {
            mouse::Interaction::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Size = Size::new(1000.0, 800.0);
    const WIDE: (u32, u32) = (2000, 1000);

    fn is_close(one: f32, other: f32) -> bool {
        (one - other).abs() < 0.01
    }

    #[test]
    fn what_is_under_the_mouse_stays_there() {
        let whole = Zoom::default().picture(WIDE, AREA);
        assert_eq!((whole.x, whole.y, whole.width, whole.height), (0.0, 150.0, 1000.0, 500.0));
        let mouse = Point::new(700.0, 400.0);
        let under = |zoom: Zoom| {
            let place = zoom.picture(WIDE, AREA);
            ((mouse.x - place.x) / place.width, (mouse.y - place.y) / place.height)
        };
        let (first, mut zoom) = (under(Zoom::default()), Zoom::default());
        for near in [2.0, 3.0, 5.0, 8.0, 4.0, 2.5] {
            zoom = zoom.around(near, mouse, WIDE, AREA);
            let now = under(zoom);
            assert!(is_close(now.0, first.0) && is_close(now.1, first.1), "{near}: {now:?}");
        }
        // De volta, a imagem inteira no meio. E nunca passa do máximo.
        let zoom = zoom.around(0.1, mouse, WIDE, AREA);
        assert!(zoom.is_whole() && zoom.picture(WIDE, AREA) == whole);
        assert!(is_close(zoom.around(99.0, mouse, WIDE, AREA).near, MOST));
    }

    #[test]
    fn dragging_never_leaves_a_gap() {
        let mouse = Point::new(500.0, 400.0);
        let zoom = Zoom::default().around(4.0, mouse, WIDE, AREA);
        let far = zoom.moved(Vector::new(9000.0, 9000.0), WIDE, AREA);
        let place = far.picture(WIDE, AREA);
        assert!(is_close(place.x, 0.0) && is_close(place.y, 0.0), "{place:?}");
        // O que passou da borda não conta na volta.
        let place = far.moved(Vector::new(-10.0, -20.0), WIDE, AREA).picture(WIDE, AREA);
        assert!(is_close(place.x, -10.0) && is_close(place.y, -20.0), "{place:?}");
        let place = far.moved(Vector::new(-9e4, -9e4), WIDE, AREA).picture(WIDE, AREA);
        assert!(is_close(place.x + place.width, 1000.0) && is_close(place.y + place.height, 800.0));
        // Um pouco aumentada, ainda cabe na altura: fica no meio.
        let place = Zoom::default().around(1.2, mouse, WIDE, AREA);
        let place = place.moved(Vector::new(0.0, 300.0), WIDE, AREA).picture(WIDE, AREA);
        assert!(is_close(place.y, 100.0), "{place:?}");
        // Em outra área, como ao abrir a tela cheia, também sem vão.
        let place = far.picture(WIDE, Size::new(1920.0, 1080.0));
        assert!(place.x <= 0.01 && place.y <= 0.01 && place.x + place.width >= 1919.9);
    }

    /// A roda, quadro a quadro, como a janela a entrega.
    #[test]
    fn the_wheel_arrives_little_by_little_and_two_clicks_go_back() {
        use canvas::Program;
        let bounds = Rectangle::new(Point::new(50.0, 20.0), AREA);
        let cursor = Cursor::Available(Point::new(750.0, 420.0));
        let (mut hand, mut zoom) = (Hand::default(), Zoom::default());
        // Devolve se alguém em volta ainda recebe o evento.
        let feed = |hand: &mut Hand, zoom: &mut Zoom, event: Event| {
            let Some(action) =
                (Lens { zoom: *zoom, size: WIDE }).update(hand, &event, bounds, cursor)
            else {
                return true;
            };
            let (message, _, status) = action.into_inner();
            if let Some(Message::Stage(StageMessage::Zoom(new))) = message {
                *zoom = new;
            }
            status == iced::event::Status::Ignored
        };
        let wheel = |y| {
            let delta = ScrollDelta::Lines { x: 0.0, y };
            Event::Mouse(mouse::Event::WheelScrolled { delta })
        };
        let settle = |hand: &mut Hand, zoom: &mut Zoom| {
            let (start, mut frames) = (Instant::now(), 0);
            while hand.goal.is_some() {
                frames += 1;
                let now = start + Duration::from_millis(11 * frames);
                feed(hand, zoom, Event::Window(window::Event::RedrawRequested(now)));
                assert!(frames < 40, "demora demais");
            }
            frames
        };
        assert!(feed(&mut hand, &mut zoom, wheel(-1.0)), "inteira, a roda é de quem está em volta");
        assert!(!feed(&mut hand, &mut zoom, wheel(1.0)) && zoom.is_whole());
        feed(&mut hand, &mut zoom, wheel(1.0));
        assert!(settle(&mut hand, &mut zoom) > 5 && is_close(zoom.near, STEP * STEP));
        // Arrastar leva a imagem, e dois cliques a mostram inteira.
        let press = Event::Mouse(mouse::Event::ButtonPressed(Button::Left));
        let release = Event::Mouse(mouse::Event::ButtonReleased(Button::Left));
        assert!(!feed(&mut hand, &mut zoom, press.clone()) && hand.held.is_some());
        feed(&mut hand, &mut zoom, release);
        assert!(hand.held.is_none());
        feed(&mut hand, &mut zoom, press.clone());
        settle(&mut hand, &mut zoom);
        assert!(zoom.is_whole());
        hand = Hand::default();
        assert!(feed(&mut hand, &mut zoom, press), "inteira, o clique é do palco");
    }
}
