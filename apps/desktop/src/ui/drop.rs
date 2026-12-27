//! Uma lista que se abre junto de algo, por cima de tudo. O que está embaixo não muda de tamanho.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::mouse::{self, Cursor, Interaction};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector};

/// Distância até aquilo de que ela sai, e até a borda da janela.
const GAP: f32 = 6.0;

/// Mostra `list`, se houver, embaixo de `content`, ou em cima quando não cabe. Um clique fora manda
/// `close`.
pub fn drop<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    list: Option<Element<'a, Message>>,
    close: Message,
) -> Element<'a, Message> {
    Element::new(Drop { content: content.into(), list, close })
}

struct Drop<'a, Message> {
    content: Element<'a, Message>,
    list: Option<Element<'a, Message>>,
    close: Message,
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Drop<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        std::iter::once(&self.content).chain(&self.list).map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let all: Vec<_> = std::iter::once(&self.content).chain(&self.list).collect();
        tree.diff_children(&all);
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
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let (child, tree) = (self.content.as_widget_mut(), &mut tree.children[0]);
        child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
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
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let child = self.content.as_widget();
        child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let (content, rest) = tree.children.split_first_mut()?;
        let child = self.content.as_widget_mut();
        let inner = child.overlay(content, layout, renderer, viewport, translation);
        let list = self.list.as_mut().zip(rest.first_mut()).map(|(list, tree)| {
            let (target, close) = (layout.bounds() + translation, self.close.clone());
            overlay::Element::new(Box::new(List { list, tree, target, close }))
        });
        let all: Vec<_> = inner.into_iter().chain(list).collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}

struct List<'a, 'b, Message> {
    list: &'b mut Element<'a, Message>,
    tree: &'b mut Tree,
    /// De onde ela sai.
    target: Rectangle,
    close: Message,
}

impl<Message: Clone> overlay::Overlay<Message, Theme, Renderer> for List<'_, '_, Message> {
    fn layout(&mut self, renderer: &Renderer, window: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::ZERO, window.expand(Size::new(-GAP, -GAP) * 2.0));
        let list = self.list.as_widget_mut().layout(self.tree, renderer, &limits);
        let at = place(list.size(), self.target, window);
        list.move_to(at)
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &Renderer, operation: &mut dyn Operation) {
        self.list.as_widget_mut().operate(self.tree, layout, renderer, operation);
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
    ) {
        let bounds = layout.bounds();
        let list = self.list.as_widget_mut();
        list.update(self.tree, event, layout, cursor, renderer, clipboard, shell, &bounds);
        if shell.is_event_captured()
            || !matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)))
        {
            return;
        }
        // Só ela fecha: o que está embaixo não recebe este clique.
        if !cursor.is_over(bounds) {
            shell.publish(self.close.clone());
        }
        shell.capture_event();
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
    ) -> Interaction {
        let bounds = layout.bounds();
        self.list.as_widget().mouse_interaction(self.tree, layout, cursor, &bounds, renderer)
    }

    fn draw(
        &self,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
    ) {
        let bounds = layout.bounds();
        self.list.as_widget().draw(self.tree, renderer, theme, style, layout, cursor, &bounds);
    }
}

/// Embaixo, ou em cima quando ali não cabe, e sempre dentro da janela.
fn place(size: Size, target: Rectangle, window: Size) -> Point {
    let x = target.x.min(window.width - size.width - GAP).max(GAP);
    let (above, below) = (target.y - GAP - size.height, target.y + target.height + GAP);
    let fits_below = below + size.height + GAP <= window.height;
    let y = if fits_below || above < GAP { below } else { above };
    let y = y.min(window.height - size.height - GAP).max(GAP);
    Point::new(x.round(), y.round())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_goes_where_it_fits() {
        let (window, size) = (Size::new(800.0, 600.0), Size::new(184.0, 160.0));
        let target = |y| Rectangle { x: 100.0, y, width: 90.0, height: 36.0 };
        assert_eq!(place(size, target(200.0), window), Point::new(100.0, 242.0));
        // Perto do pé da janela, abre para cima, sem tapar de onde saiu.
        assert_eq!(place(size, target(520.0), window), Point::new(100.0, 354.0));
        // Em uma janela baixa demais para os dois lados, fica dentro dela.
        let low = Size::new(800.0, 220.0);
        assert_eq!(place(size, target(100.0), low), Point::new(100.0, 54.0));
    }
}
