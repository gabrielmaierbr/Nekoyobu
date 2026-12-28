//! Um número por cima de algo: quantas mensagens há por ler em um canal. Em um com imagem, na borda de cima,
//! um pouco para fora. Não muda o tamanho nem o lugar do que está embaixo.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Renderer as _, Shell, overlay, renderer};
use iced::{Element, Event, Length, Point, Rectangle, Renderer, Size, Theme, Vector, mouse};

/// Quanto do número sai pela borda.
const OUTSIDE: f32 = 0.38;

/// `right`: a distância até a borda direita. `is_out`: na borda de cima, e não no meio.
pub fn pin<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
    mark: impl Into<Element<'a, Message>>,
    right: f32,
    is_out: bool,
) -> Element<'a, Message> {
    Element::new(Pin { parts: [content.into(), mark.into()], right, is_out })
}

struct Pin<'a, Message> {
    parts: [Element<'a, Message>; 2],
    right: f32,
    is_out: bool,
}

impl<Message> Widget<Message, Theme, Renderer> for Pin<'_, Message> {
    fn children(&self) -> Vec<Tree> {
        self.parts.iter().map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(&self.parts);
    }

    fn size(&self) -> Size<Length> {
        self.parts[0].as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let [content, mark] = &mut self.parts;
        let [below, above] = tree.children.as_mut_slice() else {
            return layout::Node::new(Size::ZERO);
        };
        let content = content.as_widget_mut().layout(below, renderer, limits);
        let size = content.size();
        let limits = layout::Limits::new(Size::ZERO, size);
        let mark = mark.as_widget_mut().layout(above, renderer, &limits);
        let tall = mark.size().height;
        let y = if self.is_out { -tall * OUTSIDE } else { (size.height - tall) / 2.0 };
        let at = Point::new(size.width - mark.size().width - self.right, y.round());
        layout::Node::with_children(size, vec![content, mark.move_to(at)])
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
        // O número por último a ser desenhado é o primeiro a ouvir o clique.
        let parts = self.parts.iter_mut().zip(&mut tree.children).zip(layout.children());
        for ((part, tree), layout) in parts.collect::<Vec<_>>().into_iter().rev() {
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
        let parts = self.parts.iter().zip(&tree.children).zip(layout.children());
        for (at, ((part, tree), layout)) in parts.enumerate() {
            let part = part.as_widget();
            if at == 0 {
                part.draw(tree, renderer, theme, style, layout, cursor, viewport);
            } else {
                // Por cima da imagem e do nome do canal, sem sair da lista.
                renderer.with_layer(*viewport, |renderer| {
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
        let parts = self.parts.iter_mut().zip(&mut tree.children).zip(layout.children());
        let all = parts.filter_map(|((part, tree), layout)| {
            part.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
        });
        let all: Vec<_> = all.collect();
        (!all.is_empty()).then(|| overlay::Group::with_children(all).overlay())
    }
}
