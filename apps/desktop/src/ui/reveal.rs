//! Um botão que só aparece com o mouse em cima do que ele fecha.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};

/// `over` ocupa o mesmo lugar que `content`, por cima dele.
pub fn reveal<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    over: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Reveal { children: [content.into(), over.into()] })
}

struct Reveal<'a, Message> {
    children: [Element<'a, Message>; 2],
}

/// O mouse está em cima.
#[derive(Default)]
struct Hover(bool);

impl<Message> Widget<Message, Theme, Renderer> for Reveal<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Hover>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Hover::default())
    }

    fn children(&self) -> Vec<Tree> {
        self.children.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.children);
    }

    fn size(&self) -> Size<Length> {
        self.children[0].as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let [content, over] = &mut self.children;
        let content = content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        let size = content.size();
        let limits = layout::Limits::new(size, size);
        let over = over.as_widget_mut().layout(&mut tree.children[1], renderer, &limits);
        layout::Node::with_children(size, vec![content, over])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let all = self.children.iter_mut().zip(&mut tree.children).zip(layout.children());
        for ((child, tree), layout) in all {
            child.as_widget_mut().operate(tree, layout, renderer, operation);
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
        let is_over = cursor.is_over(layout.bounds());
        let hover = tree.state.downcast_mut::<Hover>();
        if std::mem::replace(&mut hover.0, is_over) != is_over {
            shell.request_redraw();
        }
        // O de cima primeiro: o clique nele não passa para o que está embaixo.
        let all = self.children.iter_mut().zip(&mut tree.children).zip(layout.children());
        for ((child, tree), layout) in all.collect::<Vec<_>>().into_iter().rev() {
            let child = child.as_widget_mut();
            child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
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
        let all = self.children.iter().zip(&tree.children).zip(layout.children());
        let all = all.map(|((child, tree), layout)| {
            child.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
        });
        let all: Vec<_> = all.collect();
        all.into_iter().rev().find(|it| *it != mouse::Interaction::None).unwrap_or_default()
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
        use iced::advanced::Renderer as _;
        let shown = if tree.state.downcast_ref::<Hover>().0 { 2 } else { 1 };
        let all = self.children.iter().zip(&tree.children).zip(layout.children()).take(shown);
        for ((child, tree), layout) in all {
            renderer.with_layer(*viewport, |renderer| {
                child.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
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
        overlay::from_children(&mut self.children, tree, layout, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use iced::widget::{button, container, space};
    use iced::{Point, Size};

    use super::*;

    /// O que está por cima só aparece com o mouse, e o clique nele não chega ao que está embaixo.
    #[test]
    fn the_button_above_takes_the_click() {
        let screen = || -> Element<'static, u8> {
            let below = button(space()).width(200).height(100).on_press(1);
            let above = button(space()).width(20).height(20).on_press(2);
            reveal(below, container(above).align_right(iced::Fill))
        };
        for (at, sent) in [((190.0, 10.0), 2), ((20.0, 60.0), 1)] {
            let settings = iced::Settings::default();
            let mut screen =
                iced_test::Simulator::with_size(settings, Size::new(300.0, 200.0), screen());
            screen.point_at(Point::new(at.0, at.1));
            let _ = screen.simulate(iced_test::simulator::click());
            assert_eq!(screen.into_messages().collect::<Vec<_>>(), [sent], "{at:?}");
        }
    }
}
