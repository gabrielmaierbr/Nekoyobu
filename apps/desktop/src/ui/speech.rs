//! O que alguém disse, do lado de quem disse, com os botões dele logo ao lado. Eles só aparecem com o mouse
//! na linha, e só passam por cima do balão quando não há mais lugar.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, overlay, renderer};
use iced::{
    Element, Event, Fill, Length, Point, Rectangle, Renderer, Shrink, Size, Theme, Vector, mouse,
};

/// Entre o balão e os botões.
const GAP: f32 = 6.0;

pub fn speech<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    acts: impl Into<Element<'a, Message>>,
    is_mine: bool,
) -> Element<'a, Message> {
    Element::new(Speech { parts: [content.into(), acts.into()], is_mine })
}

struct Speech<'a, Message> {
    /// O que se disse, e os botões.
    parts: [Element<'a, Message>; 2],
    is_mine: bool,
}

/// Se o mouse está na linha.
#[derive(Default)]
struct Hover(bool);

/// Onde ficam os botões, em uma linha desta largura.
fn beside(width: f32, content: Size, acts: Size, is_mine: bool) -> Point {
    let x = if is_mine {
        (width - content.width - GAP - acts.width).max(0.0)
    } else {
        (content.width + GAP).min(width - acts.width).max(0.0)
    };
    // No meio de um balão de uma linha, e no alto dos maiores.
    Point::new(x, ((content.height - acts.height) / 2.0).clamp(0.0, 5.0))
}

impl<Message> Widget<Message, Theme, Renderer> for Speech<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hover>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Hover::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let width = limits.max().width;
        let limits = layout::Limits::new(Size::ZERO, Size::new(width, f32::INFINITY));
        let mut nodes = self.parts.iter_mut().zip(&mut tree.children);
        let mut next = || {
            let (part, tree) = nodes.next()?;
            Some(part.as_widget_mut().layout(tree, renderer, &limits))
        };
        let (Some(content), Some(acts)) = (next(), next()) else {
            return layout::Node::new(Size::ZERO);
        };
        let (size, at) = (content.size(), beside(width, content.size(), acts.size(), self.is_mine));
        let left = if self.is_mine { width - size.width } else { 0.0 };
        let nodes = vec![content.move_to(Point::new(left, 0.0)), acts.move_to(at)];
        layout::Node::with_children(Size::new(width, size.height), nodes)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let parts = self.parts.iter_mut().zip(&mut tree.children).zip(layout.children());
        for ((part, tree), layout) in parts {
            part.as_widget_mut().operate(tree, layout, renderer, operation);
        }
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
        let hover = tree.state.downcast_mut::<Hover>();
        let has_left = matches!(event, Event::Mouse(mouse::Event::CursorLeft));
        let is_over = !has_left && cursor.is_over(layout.bounds());
        let was_over = std::mem::replace(&mut hover.0, is_over);
        if is_over != was_over {
            shell.invalidate_layout();
            shell.request_redraw();
        }
        // Os botões primeiro: podem estar por cima. Ao sair, ainda ficam sabendo.
        let parts = self.parts.iter_mut().zip(&mut tree.children).zip(layout.children());
        for (at, ((part, tree), layout)) in parts.enumerate().collect::<Vec<_>>().into_iter().rev()
        {
            if at == 1 && !is_over && !was_over {
                continue;
            }
            let part = part.as_widget_mut();
            part.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
            if shell.is_event_captured() {
                return;
            }
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        let all = parts.map(|((part, tree), layout)| {
            part.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
        });
        let all: Vec<_> = all.collect();
        let is_over = cursor.is_over(layout.bounds());
        let all = all.into_iter().rev().filter(|_| is_over);
        all.into_iter().find(|it| *it != mouse::Interaction::None).unwrap_or_default()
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
        let Some(bounds) = layout.bounds().intersection(viewport) else { return };
        let is_over = cursor.is_over(layout.bounds());
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        for (at, ((part, tree), layout)) in parts.enumerate() {
            let part = part.as_widget();
            if at == 0 {
                part.draw(tree, renderer, theme, style, layout, cursor, viewport);
            } else if is_over {
                renderer.with_layer(bounds, |renderer| {
                    part.draw(tree, renderer, theme, style, layout, cursor, viewport);
                });
            }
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
        // Sem o mouse na linha, nem as dicas deles.
        let is_over = tree.state.downcast_ref::<Hover>().0;
        let parts = self.parts.iter_mut().zip(&mut tree.children).zip(layout.children());
        let parts = parts.take(if is_over { 2 } else { 1 });
        let all = parts.filter_map(|((part, tree), layout)| {
            part.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
        });
        let all: Vec<_> = all.collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buttons_stay_beside_the_bubble_while_there_is_room() {
        let (bubble, acts) = (Size::new(200.0, 34.0), Size::new(80.0, 26.0));
        assert_eq!(beside(600.0, bubble, acts, false), Point::new(206.0, 4.0));
        assert_eq!(beside(600.0, bubble, acts, true), Point::new(314.0, 4.0));
        // Sem lugar, encostam na borda do lado de fora do balão.
        let wide = Size::new(560.0, 90.0);
        assert_eq!(beside(600.0, wide, acts, false), Point::new(520.0, 5.0));
        assert_eq!(beside(600.0, wide, acts, true), Point::new(0.0, 5.0));
    }
}
