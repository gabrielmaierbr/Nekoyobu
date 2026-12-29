//! De onde veio o último aviso: o lugar dele brilha por três segundos, e volta ao normal.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, overlay, renderer};
use iced::{
    Border, Color, Element, Event, Length, Rectangle, Renderer, Shadow, Size, Theme, Vector,
    border, mouse, window,
};
use nekoyobu_network::PublicKey;

use super::motion::is_on;
use super::theme;

/// Quanto dura, e quanto leva para aparecer e para sumir.
pub const SHINES: Duration = Duration::from_secs(3);
const IN: Duration = Duration::from_millis(180);
const OUT: Duration = Duration::from_millis(700);
const SPREAD: f32 = 14.0;

/// Um lugar que pode avisar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// A conversa com este amigo.
    Friend(PublicKey),
    /// Um pedido na lista de amigos.
    Friends,
    /// Um servidor e, nele, um canal.
    Hub(PublicKey, Option<i64>),
    /// O chat da chamada.
    Call,
}

/// Desde quando brilha, e o último aviso dali. Vários seguidos não fazem piscar: só duram mais.
#[derive(Debug, Clone, Copy)]
pub struct Light {
    since: Instant,
    last: Instant,
}

impl Light {
    pub fn new() -> Self {
        let now = Instant::now();
        Self { since: now, last: now }
    }

    /// O de algo que apareceu neste instante.
    pub const fn at(since: Instant) -> Self {
        Self { since, last: since }
    }

    fn is_over(self) -> bool {
        self.last.elapsed() >= SHINES
    }

    fn strength(self) -> f32 {
        if self.is_over() {
            return 0.0;
        }
        if !is_on() {
            return 1.0;
        }
        let part = |time: Duration, whole: Duration| time.as_secs_f32() / whole.as_secs_f32();
        let left = SHINES.saturating_sub(self.last.elapsed());
        part(self.since.elapsed(), IN).min(part(left, OUT)).min(1.0)
    }
}

/// Todos os que brilham agora.
#[derive(Debug, Default)]
pub struct Lights(Vec<(Place, Light)>);

impl Lights {
    pub fn shine(&mut self, place: Place) {
        self.0.retain(|(_, light)| !light.is_over());
        match self.0.iter_mut().find(|(it, _)| *it == place) {
            Some((_, light)) => light.last = Instant::now(),
            None => self.0.push((place, Light::new())),
        }
    }

    pub fn of(&self, place: Place) -> Option<Light> {
        let is_it = |it: &Place| match (it, place) {
            // O servidor brilha por qualquer canal dele.
            (Place::Hub(one, _), Place::Hub(other, None)) => *one == other,
            _ => *it == place,
        };
        let all = self.0.iter().filter(|(it, light)| is_it(it) && !light.is_over());
        all.map(|(_, light)| *light).max_by_key(|light| light.last)
    }

    /// O botão dos amigos brilha por qualquer um deles.
    pub fn of_friends(&self) -> Option<Light> {
        let is_it = |it: &Place| matches!(it, Place::Friend(_) | Place::Friends);
        let all = self.0.iter().filter(|(it, light)| is_it(it) && !light.is_over());
        all.map(|(_, light)| *light).max_by_key(|light| light.last)
    }
}

/// Em volta de `content`, sem mudar o tamanho dele. A árvore é a mesma com e sem o brilho.
pub fn glow<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    light: Option<Light>,
) -> Element<'a, Message> {
    Element::new(Glow { content: content.into(), light })
}

struct Glow<'a, Message> {
    content: Element<'a, Message>,
    light: Option<Light>,
}

struct Mark;

impl<Message> Widget<Message, Theme, Renderer> for Glow<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Mark>()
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
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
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
            && let Some(light) = self.light.filter(|light| !light.is_over())
        {
            // No meio, aceso e parado, não há o que redesenhar.
            let fades = light.last + SHINES - OUT;
            let next = if !is_on() {
                window::RedrawRequest::At(light.last + SHINES)
            } else if light.since.elapsed() > IN && Instant::now() < fades {
                window::RedrawRequest::At(fades)
            } else {
                window::RedrawRequest::NextFrame
            };
            shell.request_redraw_at(next);
        }
        let child = &mut tree.children[0];
        let content = self.content.as_widget_mut();
        content.update(child, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let child = &tree.children[0];
        self.content.as_widget().mouse_interaction(child, layout, cursor, viewport, renderer)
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
        let part = self.light.map_or(0.0, Light::strength);
        let accent = theme::colors(theme).accent;
        let quad = |border, shadow| renderer::Quad {
            bounds: layout.bounds(),
            border,
            shadow,
            ..renderer::Quad::default()
        };
        if part > 0.0 {
            let color = accent.scale_alpha(0.55 * part);
            let shadow = Shadow { color, offset: Vector::ZERO, blur_radius: SPREAD };
            let quad = quad(border::rounded(theme::RADIUS), shadow);
            renderer.fill_quad(quad, accent.scale_alpha(0.16 * part));
        }
        let child = &tree.children[0];
        self.content.as_widget().draw(child, renderer, theme, style, layout, cursor, viewport);
        if part > 0.0 {
            let border = Border {
                color: accent.scale_alpha(part),
                width: 1.5,
                radius: theme::RADIUS.into(),
            };
            renderer.with_layer(*viewport, |renderer| {
                renderer.fill_quad(quad(border, Shadow::default()), Color::TRANSPARENT);
            });
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let child = &mut tree.children[0];
        self.content.as_widget_mut().overlay(child, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_shines_for_any_of_its_channels_and_only_for_a_while() {
        let (one, other) = (PublicKey([1; 32]), PublicKey([2; 32]));
        let mut lights = Lights::default();
        lights.shine(Place::Hub(one, Some(4)));
        lights.shine(Place::Friend(other));
        assert!(lights.of(Place::Hub(one, None)).is_some());
        assert!(lights.of(Place::Hub(one, Some(4))).is_some());
        assert!(lights.of(Place::Hub(one, Some(5))).is_none());
        assert!(lights.of(Place::Hub(other, None)).is_none() && lights.of(Place::Call).is_none());
        assert!(lights.of_friends().is_some());
        // Outro aviso no mesmo lugar só faz durar mais.
        let old = Instant::now().checked_sub(SHINES - Duration::from_millis(500)).unwrap();
        lights.0[0].1 = Light::at(old);
        lights.shine(Place::Hub(one, Some(4)));
        assert_eq!((lights.0.len(), lights.0[0].1.since), (2, old));
        assert!(lights.0[0].1.last > old);
        lights.0[1].1 = Light::at(Instant::now().checked_sub(SHINES).unwrap());
        assert!(lights.of_friends().is_none());
    }
}
