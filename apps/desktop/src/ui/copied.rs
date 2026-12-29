//! O balão de uma mensagem e, por dois segundos depois de copiada, “Copiado” ao lado dele. Nada sai do
//! lugar: a hora continua à vista, e o balão não muda de tamanho.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, overlay, renderer};
use iced::alignment::Vertical;
use iced::{
    Border, Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Theme, Vector,
    mouse, window,
};

use super::fonts;
use super::icons::Icon;
use super::motion::{is_on, mix, progress};
use super::theme::{self, Whose};

/// Quanto dura ao todo, quanto leva para aparecer e para sumir.
pub const SHOWN: Duration = Duration::from_secs(2);
const IN: Duration = Duration::from_millis(400);
const OUT: Duration = Duration::from_millis(220);
/// Quanto o fundo recua no começo.
const BACK: (f32, f32) = (2.0, 1.0);
const GAP: f32 = 10.0;
const ICON: f32 = 14.0;
const LETTER: f32 = 12.0;

/// Quando a mensagem foi copiada, e o que dizer ao lado dela.
#[derive(Debug, Clone, Copy)]
pub struct Copied<'a> {
    pub at: Option<Instant>,
    pub words: &'a str,
}

/// Só para a árvore saber que é este.
struct Mark;

struct Bubble<'a, Message> {
    content: Element<'a, Message>,
    /// De quem é, e se é o último. `None`: um anexo, que tem a própria forma.
    look: Option<(Whose, bool)>,
    is_mine: bool,
    copied: Copied<'a>,
}

pub fn bubble<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    (whose, is_mine, is_last): (Whose, bool, bool),
    copied: Copied<'a>,
) -> Element<'a, Message> {
    Element::new(Bubble { content: content.into(), look: Some((whose, is_last)), is_mine, copied })
}

/// O mesmo aviso ao lado de um anexo.
pub fn beside<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    is_mine: bool,
    copied: Copied<'a>,
) -> Element<'a, Message> {
    Element::new(Bubble { content: content.into(), look: None, is_mine, copied })
}

impl Copied<'_> {
    fn since(self) -> Option<Instant> {
        self.at.filter(|at| at.elapsed() < SHOWN)
    }
}

/// De 0 a 1 e de volta a 0, no tempo da entrada.
fn pulse(since: Instant) -> f32 {
    if !is_on() {
        return 0.0;
    }
    let part = (since.elapsed().as_secs_f32() / IN.as_secs_f32()).min(1.0);
    (part * std::f32::consts::PI).sin()
}

/// O quanto se vê: entra depressa, e sai no fim.
fn shown(since: Instant) -> f32 {
    if !is_on() {
        return 1.0;
    }
    let left = SHOWN.saturating_sub(since.elapsed()).as_secs_f32() / OUT.as_secs_f32();
    progress(since, IN).min(left.min(1.0))
}

impl<Message> Widget<Message, Theme, Renderer> for Bubble<'_, Message> {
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
            && let Some(since) = self.copied.since()
        {
            // Parado no meio do tempo, não há o que redesenhar.
            let quiet = SHOWN - OUT;
            let is_still = since.elapsed() > IN && since.elapsed() < quiet;
            shell.request_redraw_at(if is_still {
                window::RedrawRequest::At(since + quiet)
            } else {
                window::RedrawRequest::NextFrame
            });
        }
        let Some(layout) = layout.children().next() else { return };
        let child = self.content.as_widget_mut();
        let tree = &mut tree.children[0];
        child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let Some(layout) = layout.children().next() else { return mouse::Interaction::None };
        let child = self.content.as_widget();
        child.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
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
        let since = self.copied.since();
        if let Some((whose, is_last)) = self.look {
            let look = theme::bubble(whose, self.is_mine, is_last)(theme);
            let fill = look.background.unwrap_or(Color::TRANSPARENT.into());
            let part = since.map_or(0.0, pulse);
            let inner = Rectangle {
                x: bounds.x + BACK.0 * part,
                y: bounds.y + BACK.1 * part,
                width: (bounds.width - 2.0 * BACK.0 * part).max(0.0),
                height: (bounds.height - 2.0 * BACK.1 * part).max(0.0),
            };
            let border = Border { color: mix(look.border.color, c.success, part), ..look.border };
            let quad = renderer::Quad { bounds: inner, border, ..renderer::Quad::default() };
            renderer.fill_quad(quad, fill);
        }
        if let Some(layout) = layout.children().next() {
            let child = self.content.as_widget();
            child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        }
        let Some(since) = since else { return };
        let shown = shown(since);
        #[allow(clippy::cast_precision_loss)]
        let wide = self.copied.words.chars().count() as f32 * LETTER * 0.58 + 6.0;
        let room = if self.is_mine {
            bounds.x - viewport.x
        } else {
            viewport.x + viewport.width - bounds.x - bounds.width
        } - 2.0 * GAP;
        let has_words = room >= ICON + wide;
        let whole = if has_words { ICON + wide } else { ICON };
        // Sem lugar ao lado, no canto de cima, como o visto de quem escolhe mensagens.
        let (left, middle) = match (room >= ICON, self.is_mine) {
            (true, true) => (bounds.x - GAP - whole, bounds.center_y()),
            (true, false) => (bounds.x + bounds.width + GAP, bounds.center_y()),
            (false, true) => (bounds.x - ICON / 2.0, bounds.y),
            (false, false) => (bounds.x + bounds.width - ICON / 2.0, bounds.y),
        };
        renderer.with_layer(*viewport, |renderer| {
            let is_early = is_on() && since.elapsed() < IN / 3;
            let icon = if is_early { Icon::Copy } else { Icon::Check };
            let size = Size::new(ICON, ICON);
            let place = Rectangle::new(Point::new(left, middle - ICON / 2.0), size);
            let sign = svg::Svg::new(icon.handle()).color(c.success).opacity(shown);
            renderer.draw_svg(sign, place, *viewport);
            if has_words {
                let words = text::Text {
                    content: self.copied.words.to_owned(),
                    bounds: Size::new(wide + 20.0, LETTER * 2.0),
                    size: Pixels(LETTER),
                    line_height: text::LineHeight::default(),
                    font: fonts::SEMIBOLD,
                    align_x: text::Alignment::Left,
                    align_y: Vertical::Center,
                    shaping: text::Shaping::Basic,
                    wrapping: text::Wrapping::None,
                };
                let at = Point::new(left + ICON + 6.0, middle);
                renderer.fill_text(words, at, c.success.scale_alpha(shown), *viewport);
            }
        });
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let layout = layout.children().next()?;
        let child = self.content.as_widget_mut();
        child.overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}
