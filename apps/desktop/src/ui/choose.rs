//! Escolher mensagens para apagar: a linha inteira responde ao clique, e o balão escolhido recua dentro de um
//! contorno, com um visto no canto que dá para o meio da conversa.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, renderer};
use iced::{
    Border, Color, Element, Event, Length, Padding, Point, Rectangle, Renderer, Size, Theme,
    border, mouse, window,
};

use super::icons::Icon;
use super::motion::{mix, progress};
use super::theme::{self, Whose};

const IN: Duration = Duration::from_millis(180);
const OUT: Duration = Duration::from_millis(160);
/// Quanto o fundo do balão recua de cada lado, e em cima e embaixo.
const BACK: (f32, f32) = (6.0, 4.0);
/// Do que não é um balão, o contorno fica por fora: nada é coberto.
const AROUND: f32 = 4.0;
const SIGN: f32 = 22.0;
/// O anel da cor do fundo, que separa o visto do contorno.
const RING: f32 = 3.0;
pub const INSIDE: Padding = Padding { top: 8.0, right: 14.0, bottom: 8.0, left: 14.0 };

#[derive(Debug, Clone, Copy)]
pub struct Pick {
    /// Dá para escolher esta.
    pub can: bool,
    pub is_in: bool,
    /// Foi com ela que a escolha começou: o recuo se vê desde o primeiro clique.
    pub is_first: bool,
    /// À direita da conversa: o visto fica do outro lado.
    pub is_mine: bool,
}

/// O que se escolhe em uma mensagem.
struct Chosen<'a, Message> {
    content: Element<'a, Message>,
    pick: Pick,
    /// De quem é o balão, e se é o último. `None` para anexos e enquetes, que têm a própria forma.
    bubble: Option<(Whose, bool)>,
}

/// Um balão, com o que há nele.
pub fn bubble<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    look: (Whose, bool),
    pick: Pick,
) -> Element<'a, Message> {
    Element::new(Chosen { content: content.into(), pick, bubble: Some(look) })
}

/// Uma mensagem com anexos ou uma enquete, inteira.
pub fn whole<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    pick: Pick,
) -> Element<'a, Message> {
    Element::new(Chosen { content: content.into(), pick, bubble: None })
}

struct State {
    is_in: bool,
    since: Option<Instant>,
}

impl State {
    fn part(&self) -> f32 {
        let time = if self.is_in { IN } else { OUT };
        let part = self.since.map_or(1.0, |since| progress(since, time));
        if self.is_in { part } else { 1.0 - part }
    }

    fn is_moving(&self) -> bool {
        let part = self.part();
        self.since.is_some() && part > 0.0 && part < 1.0
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Chosen<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let since = (self.pick.is_first && self.pick.is_in).then(Instant::now);
        tree::State::new(State { is_in: self.pick.is_in, since })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.is_in != self.pick.is_in {
            (state.is_in, state.since) = (self.pick.is_in, Some(Instant::now()));
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let Some(layout) = layout.children().next() else { return };
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if matches!(event, Event::Window(window::Event::RedrawRequested(_)))
            && tree.state.downcast_ref::<State>().is_moving()
        {
            shell.request_redraw();
        }
        let Some(layout) = layout.children().next() else { return };
        let child = self.content.as_widget_mut();
        let tree = &mut tree.children[0];
        child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let c = theme::colors(theme);
        let bounds = layout.bounds();
        let part = tree.state.downcast_ref::<State>().part();
        let quad = |renderer: &mut Renderer, bounds, border, fill: Color| {
            renderer
                .fill_quad(renderer::Quad { bounds, border, ..renderer::Quad::default() }, fill);
        };
        let lined = |radius: border::Radius| Border {
            radius,
            width: 1.5,
            color: c.accent.scale_alpha(part),
        };
        let outline = match self.bubble {
            Some((whose, is_last)) => {
                let look = theme::bubble(whose, self.pick.is_mine, is_last)(theme);
                let fill = match look.background {
                    Some(iced::Background::Color(fill)) => fill,
                    _ => Color::TRANSPARENT,
                };
                let (x, y) = (BACK.0 * part, BACK.1 * part);
                let inner = Rectangle {
                    x: bounds.x + x,
                    y: bounds.y + y,
                    width: (bounds.width - 2.0 * x).max(0.0),
                    height: (bounds.height - 2.0 * y).max(0.0),
                };
                let lit = c.accent.scale_alpha(0.16);
                let edge = look.border.color;
                let border = Border {
                    radius: shrunk(look.border.radius, BACK.1 * part),
                    color: edge.scale_alpha(1.0 - part),
                    ..look.border
                };
                quad(renderer, inner, border, mix(fill, lit, part));
                (bounds, look.border.radius)
            }
            None => (bounds.expand(AROUND), border::radius(theme::RADIUS + AROUND)),
        };
        if let Some(layout) = layout.children().next() {
            let child = self.content.as_widget();
            child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        }
        // Com o mouse na linha: quem responde a ele é a linha, e aqui ele só passa por cima.
        let is_near = matches!(cursor, mouse::Cursor::Levitating(at)
            if at.y >= bounds.y - 24.0 && at.y <= bounds.y + bounds.height);
        let (area, radius) = outline;
        let x = if self.pick.is_mine { area.x + 2.0 } else { area.x + area.width - 2.0 };
        let center = Point::new(x, area.y + 2.0);
        let hollow = self.pick.can && is_near && part < 1.0;
        if part <= 0.0 && !hollow {
            return;
        }
        renderer.with_layer(*viewport, |renderer| {
            if part > 0.0 {
                quad(renderer, area, lined(radius), Color::TRANSPARENT);
            }
            let round = |side: f32| {
                let at = Point::new(center.x - side / 2.0, center.y - side / 2.0);
                Rectangle::new(at, Size::new(side, side))
            };
            if hollow {
                let border = border::rounded(SIGN / 2.0).width(1.5).color(c.strong_edge);
                quad(renderer, round(SIGN), border, c.surface.scale_alpha(1.0 - part));
            }
            if part > 0.0 {
                let side = SIGN * (0.6 + 0.4 * part);
                let ring = side + 2.0 * RING;
                quad(
                    renderer,
                    round(ring),
                    border::rounded(ring / 2.0),
                    c.surface.scale_alpha(part),
                );
                quad(
                    renderer,
                    round(side),
                    border::rounded(side / 2.0),
                    c.accent.scale_alpha(part),
                );
                let sign = svg::Svg::new(Icon::Check.handle()).color(c.on_accent).opacity(part);
                renderer.draw_svg(sign, round(side * 0.56), *viewport);
            }
        });
    }
}

fn shrunk(radius: border::Radius, by: f32) -> border::Radius {
    let less = |it: f32| (it - by).max(2.0);
    border::Radius {
        top_left: less(radius.top_left),
        top_right: less(radius.top_right),
        bottom_right: less(radius.bottom_right),
        bottom_left: less(radius.bottom_left),
    }
}

/// A linha de uma mensagem enquanto se escolhe: nada dentro dela responde, e o clique a escolhe.
pub fn line<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    Element::new(Line { content: content.into(), on_press })
}

struct Line<'a, Message> {
    content: Element<'a, Message>,
    on_press: Option<Message>,
}

#[derive(Default)]
struct Hover(bool);

impl<Message: Clone> Widget<Message, Theme, Renderer> for Line<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hover>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Hover::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let is_over = cursor.is_over(layout.bounds());
        let hover = tree.state.downcast_mut::<Hover>();
        if std::mem::replace(&mut hover.0, is_over) != is_over {
            shell.request_redraw();
        }
        if let Event::Mouse(mouse::Event::ButtonPressed(_)) = event
            && is_over
        {
            if let Some(message) = &self.on_press
                && matches!(event, Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)))
            {
                shell.publish(message.clone());
            }
            shell.capture_event();
            return;
        }
        // Só para as animações seguirem.
        if matches!(event, Event::Window(_))
            && let Some(layout) = layout.children().next()
        {
            let (child, tree) = (self.content.as_widget_mut(), &mut tree.children[0]);
            let cursor = mouse::Cursor::Unavailable;
            child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        if self.on_press.is_some() && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            mouse::Interaction::None
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // O que há dentro só sabe que o mouse passa por cima.
        let cursor = match cursor.position_over(layout.bounds()) {
            Some(at) => mouse::Cursor::Levitating(at),
            None => mouse::Cursor::Unavailable,
        };
        if let Some(layout) = layout.children().next() {
            let child = self.content.as_widget();
            child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        }
    }
}
