//! Um texto que não cabe na linha: espera, anda até o fim, espera e volta.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, renderer};
use iced::mouse::Cursor;
use iced::widget::{Text, text};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, window};

use super::motion;

/// Tempo parado em cada ponta, para se ler.
const REST: Duration = Duration::from_millis(1800);
/// Pontos por segundo, na ida e na volta.
const SPEED: f32 = 28.0;
const BACK: f32 = 110.0;
/// Um passo de cada vez. Mais do que isto não se nota, e a placa agradece.
const STEP: Duration = Duration::from_millis(33);

/// `is_still`: com outro programa na frente, ele fica no começo.
pub fn marquee<'a, Message: 'a>(
    words: String,
    style: impl Fn(Text<'a, Theme>) -> Text<'a, Theme>,
    is_still: bool,
) -> Element<'a, Message> {
    let content = style(text(words.clone()).wrapping(text::Wrapping::None));
    Element::new(Marquee { words, content: content.into(), is_still })
}

struct Marquee<'a, Message> {
    words: String,
    content: Element<'a, Message>,
    is_still: bool,
}

struct State {
    words: String,
    since: Instant,
    /// Onde está agora. Só muda entre um desenho e outro.
    at: f32,
}

/// Onde ele está depois deste tempo, se sobram `over` pontos, e em quanto tempo isso muda.
fn place(elapsed: Duration, over: f32) -> (f32, Duration) {
    if over <= 0.0 {
        return (0.0, Duration::MAX);
    }
    let (rest, there, back) = (REST.as_secs_f32(), over / SPEED, over / BACK);
    let time = elapsed.as_secs_f32() % (2.0 * rest + there + back);
    let wait = |left: f32| Duration::from_secs_f32(left.max(0.0)).max(STEP);
    if time < rest {
        (0.0, wait(rest - time))
    } else if time < rest + there {
        ((time - rest) * SPEED, STEP)
    } else if time < 2.0 * rest + there {
        (over, wait(2.0 * rest + there - time))
    } else {
        ((over - (time - 2.0 * rest - there) * BACK).max(0.0), STEP)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Marquee<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let words = self.words.clone();
        tree::State::new(State { words, since: Instant::now(), at: 0.0 })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.words != self.words {
            *state = State { words: self.words.clone(), since: Instant::now(), at: 0.0 };
        }
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        // Em uma linha, quem está ao lado escolhe o lugar primeiro, e este fica com o que sobrar.
        Size::new(Length::Fill, Length::Shrink)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let whole = layout::Limits::new(Size::ZERO, Size::INFINITE);
        let child = self.content.as_widget_mut();
        let child = child.layout(&mut tree.children[0], renderer, &whole);
        // Curto, ocupa só o que precisa, e o que vem depois dele fica ao lado.
        let width = child.size().width.min(limits.max().width);
        let size = Size::new(width, child.size().height);
        layout::Node::with_children(size, vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let Some(content) = layout.children().next() else { return };
        self.content.as_widget_mut().operate(&mut tree.children[0], content, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _: Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let Event::Window(window::Event::RedrawRequested(now)) = event else { return };
        let state = tree.state.downcast_mut::<State>();
        if self.is_still || !motion::is_on() {
            (state.since, state.at) = (*now, 0.0);
            return;
        }
        let Some(content) = layout.children().next() else { return };
        let over = content.bounds().width - layout.bounds().width;
        let (at, next) = place(now.saturating_duration_since(state.since), over);
        state.at = at;
        if next < Duration::MAX {
            shell.request_redraw_at(*now + next);
        }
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
        let Some(content) = layout.children().next() else { return };
        let at = tree.state.downcast_ref::<State>().at;
        let Some(bounds) = layout.bounds().intersection(viewport) else { return };
        let seen = Rectangle { x: bounds.x + at, ..bounds };
        renderer.with_layer(bounds, |renderer| {
            renderer.with_translation(Vector::new(-at, 0.0), |renderer| {
                let (child, tree) = (self.content.as_widget(), &tree.children[0]);
                child.draw(tree, renderer, theme, style, content, cursor, &seen);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_words_go_to_the_end_and_come_back() {
        let at = |seconds: f32| place(Duration::from_secs_f32(seconds), 56.0);
        assert_eq!(at(0.0).0, 0.0);
        // Parado, só se olha de novo quando ele for andar.
        assert!((at(0.8).1.as_secs_f32() - 1.0).abs() < 0.01);
        assert!((at(2.8).0 - 28.0).abs() < 0.1 && at(2.8).1 == STEP);
        assert_eq!(at(4.0).0, 56.0);
        let coming = at(5.8).0;
        assert!(coming > 0.0 && coming < 56.0);
        // E recomeça.
        assert_eq!(at(6.2).0, 0.0);
        // Cabendo, nunca anda.
        assert_eq!(place(Duration::from_secs(9), -4.0), (0.0, Duration::MAX));
    }
}
