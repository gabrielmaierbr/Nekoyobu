//! O cartão de alguém: aparece ao parar o mouse em cima da pessoa, e some quando ele sai. Nos servidores,
//! também ao clicar nela, e aí fica até um clique fora.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::mouse::{self, Cursor, Interaction};
use iced::{Element, Event, Fill, Length, Point, Rectangle, Renderer, Size, Theme, Vector, window};
use nekoyobu_network::{PeerId, PublicKey};

use crate::app::Message;

/// Quanto o mouse precisa ficar parado em cima. Só de passar, nada aparece.
pub const WAIT: Duration = Duration::from_millis(800);
/// Até a borda da janela, e até a pessoa.
const MARGIN: f32 = 8.0;

/// De quem é. Na chamada, só se sabe a chave de quem já provou a sua.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Whom {
    Key(PublicKey),
    /// `None` sou eu.
    Peer(Option<PeerId>),
}

/// O cartão que está à vista, e o lugar da pessoa na janela.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Peek {
    pub whom: Whom,
    pub beside: Rectangle,
    /// Abriu com um clique: fica, e o que há nele responde.
    pub is_kept: bool,
}

/// O que um botão manda para mostrar o cartão. O lugar, quem sabe é o [`peek`] em volta dele.
pub fn keep(key: PublicKey) -> Message {
    let beside = Rectangle::default();
    Message::Peek(Some(Peek { whom: Whom::Key(key), beside, is_kept: true }))
}

/// Um texto com nomes marcados, cada um um link que pede o cartão com [`keep`]. Parar o mouse em um
/// deles o mostra, e clicar o deixa aberto, ao lado do nome.
pub fn named<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Named(content.into()))
}

struct Named<'a>(Element<'a, Message>);

impl Named<'_> {
    /// De quem é o nome neste ponto. Só o próprio texto sabe onde cada link está: a resposta é o que ele
    /// diria a um clique ali, que ninguém mais recebe.
    fn whom(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        at: Point,
        renderer: &Renderer,
    ) -> Option<Whom> {
        let cursor = Cursor::Available(at);
        let bounds = layout.bounds();
        let mut said = Vec::new();
        for event in [
            mouse::Event::ButtonPressed(mouse::Button::Left),
            mouse::Event::ButtonReleased(mouse::Button::Left),
        ] {
            let mut shell = Shell::new(&mut said);
            let clipboard = &mut iced::advanced::clipboard::Null;
            let content = self.0.as_widget_mut();
            let event = Event::Mouse(event);
            content.update(tree, &event, layout, cursor, renderer, clipboard, &mut shell, &bounds);
        }
        said.into_iter().find_map(|message| match message {
            Message::Peek(Some(peek)) => Some(peek.whom),
            _ => None,
        })
    }

    /// O nome inteiro, na mesma linha, em volta deste ponto.
    fn around(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        at: Point,
        renderer: &Renderer,
    ) -> Option<(Whom, Rectangle)> {
        const STEP: f32 = 3.0;
        const MOST: u16 = 120;
        const LINE: f32 = 18.0;
        let whom = self.whom(tree, layout, at, renderer)?;
        // De três em três pontos, sempre os mesmos: o mesmo nome dá o mesmo lugar, onde quer que se
        // clique nele.
        let from = layout.bounds().x + ((at.x - layout.bounds().x) / STEP).floor() * STEP;
        let is_in = self.whom(tree, layout, Point::new(from, at.y), renderer) == Some(whom);
        let from = if is_in { from } else { from + STEP };
        let mut edge = |by: f32| {
            let mut x = from;
            for _ in 0..MOST {
                let next = Point::new(x + by, at.y);
                if self.whom(tree, layout, next, renderer) != Some(whom) {
                    break;
                }
                x = next.x;
            }
            x
        };
        let (left, right) = (edge(-STEP), edge(STEP));
        // Por último, o ponto de verdade: é nele que o mouse está.
        self.whom(tree, layout, at, renderer);
        let line = ((at.y - layout.bounds().y) / LINE).floor() * LINE + layout.bounds().y;
        let (x, width) = (left - STEP, right - left + 2.0 * STEP);
        Some((whom, Rectangle { x, y: line, width, height: LINE }))
    }
}

impl Widget<Message, Theme, Renderer> for Named<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Watch>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Watch::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.0)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.0));
    }

    fn size(&self) -> Size<Length> {
        self.0.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.0.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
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
        let watch = tree.state.downcast_mut::<Watch>();
        let child = &mut tree.children[0];
        let over = cursor.position_over(layout.bounds());
        if let Event::Mouse(mouse::Event::CursorMoved { position }) = event {
            watch.at = *position;
            watch.rolled = over.map_or(Vector::ZERO, |inside| *position - inside);
        }
        let rolled = watch.rolled;
        // O texto primeiro: é ele que sabe se o mouse está em um nome.
        let mut said = Vec::new();
        let mut inner = Shell::new(&mut said);
        let content = self.0.as_widget_mut();
        content.update(child, event, layout, cursor, renderer, clipboard, &mut inner, viewport);
        // O pedido do cartão sai dele sem o lugar.
        let mut place = None;
        if !inner.is_empty()
            && let Some(inside) = over
        {
            place = self.around(child, layout, inside, renderer).map(|(_, name)| name + rolled);
        }
        shell.merge(inner, |message| match message {
            Message::Peek(Some(peek)) => {
                Message::Peek(Some(Peek { beside: place.unwrap_or(peek.beside), ..peek }))
            }
            message => message,
        });
        match event {
            Event::Mouse(mouse::Event::CursorMoved { .. } | mouse::Event::CursorLeft) => {
                let content = self.0.as_widget();
                let is_name = over.is_some()
                    && content.mouse_interaction(child, layout, cursor, viewport, renderer)
                        == Interaction::Pointer;
                if !is_name {
                    (watch.since, watch.is_done) = (None, false);
                } else if watch.since.is_none() {
                    let now = Instant::now();
                    watch.since = Some(now);
                    shell.request_redraw_at(now + WAIT);
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. }) => {
                watch.is_done = true;
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let (Some(since), Some(inside), false) = (watch.since, over, watch.is_done) {
                    if now.saturating_duration_since(since) >= WAIT {
                        watch.is_done = true;
                        if let Some((whom, name)) = self.around(child, layout, inside, renderer) {
                            let peek = Peek { whom, beside: name + rolled, is_kept: false };
                            shell.publish(Message::Peek(Some(peek)));
                        }
                    } else {
                        shell.request_redraw_at(since + WAIT);
                    }
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
        let child = &tree.children[0];
        self.0.as_widget().mouse_interaction(child, layout, cursor, viewport, renderer)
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
        let child = &tree.children[0];
        self.0.as_widget().draw(child, renderer, theme, style, layout, cursor, viewport);
    }
}

/// Parar o mouse aqui mostra quem é.
pub fn peek<'a>(content: impl Into<Element<'a, Message>>, whom: Whom) -> Element<'a, Message> {
    Element::new(Peeked { content: content.into(), whom })
}

struct Peeked<'a> {
    content: Element<'a, Message>,
    whom: Whom,
}

#[derive(Default)]
struct Watch {
    /// Desde quando o mouse está em cima.
    since: Option<Instant>,
    /// Já apareceu, ou a pessoa clicou: só de novo depois de sair e voltar.
    is_done: bool,
    /// Onde o mouse está na janela. Dentro de uma lista que rola, o que se recebe é outro lugar.
    at: Point,
    /// Do lugar na lista ao lugar na janela.
    rolled: Vector,
}

impl Widget<Message, Theme, Renderer> for Peeked<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Watch>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Watch::default())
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
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let watch = tree.state.downcast_mut::<Watch>();
        let over = cursor.position_over(layout.bounds());
        match event {
            Event::Mouse(mouse::Event::CursorLeft) => *watch = Watch::default(),
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                watch.at = *position;
                if let Some(inside) = over {
                    watch.rolled = *position - inside;
                }
                if over.is_none() {
                    *watch = Watch { at: *position, ..Watch::default() };
                } else if watch.since.is_none() {
                    let now = Instant::now();
                    watch.since = Some(now);
                    shell.request_redraw_at(now + WAIT);
                }
            }
            // Quem clica ou rola a lista está fazendo outra coisa.
            Event::Mouse(mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. })
                if over.is_some() =>
            {
                watch.is_done = true;
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let (Some(since), Some(inside), false) = (watch.since, over, watch.is_done) {
                    if now.saturating_duration_since(since) >= WAIT {
                        watch.is_done = true;
                        // Do lugar na lista ao lugar na janela.
                        let beside = layout.bounds() + (watch.at - inside);
                        let peek = Peek { whom: self.whom, beside, is_kept: false };
                        shell.publish(Message::Peek(Some(peek)));
                    } else {
                        shell.request_redraw_at(since + WAIT);
                    }
                }
            }
            _ => {}
        }
        // O pedido do cartão sai do conteúdo sem o lugar, que só se sabe aqui.
        let beside = layout.bounds() + watch.rolled;
        let child = &mut tree.children[0];
        let mut said = Vec::new();
        let mut inner = Shell::new(&mut said);
        let content = self.content.as_widget_mut();
        content.update(child, event, layout, cursor, renderer, clipboard, &mut inner, viewport);
        shell.merge(inner, |message| match message {
            Message::Peek(Some(peek)) => Message::Peek(Some(Peek { beside, ..peek })),
            message => message,
        });
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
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
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let child = &tree.children[0];
        self.content.as_widget().draw(child, renderer, theme, style, layout, cursor, viewport);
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

/// Onde pôr um cartão, depois de saber o tamanho dele.
#[derive(Debug, Clone, Copy)]
pub enum Spot {
    /// Onde o mouse clicou. Sem isto, no meio.
    At(Option<Point>),
    /// Ao lado da pessoa. Só para olhar: nada nele responde, e some quando o mouse sai dela.
    Beside(Rectangle),
    /// Ao lado dela também, mas fica: responde, e some com um clique fora.
    Kept(Rectangle),
}

/// Um cartão por cima da janela inteira, sem sair dela.
pub fn float<'a>(content: impl Into<Element<'a, Message>>, spot: Spot) -> Element<'a, Message> {
    Element::new(Floating { content: content.into(), spot })
}

struct Floating<'a> {
    content: Element<'a, Message>,
    spot: Spot,
}

fn place(size: Size, spot: Spot, window: Size) -> Point {
    let fit = |at: f32, part: f32, whole: f32, first: f32| {
        at.min(whole - part - MARGIN).max(first).round()
    };
    let (x, y) = match spot {
        Spot::At(at) => {
            let middle =
                Point::new((window.width - size.width) / 2.0, (window.height - size.height) / 2.0);
            let at = at.unwrap_or(middle);
            (at.x, at.y)
        }
        Spot::Beside(target) | Spot::Kept(target) => {
            let right = target.x + target.width + MARGIN;
            let left = target.x - MARGIN - size.width;
            let has_room = right + size.width + MARGIN <= window.width;
            (if has_room || left < MARGIN { right } else { left }, target.y)
        }
    };
    let first = super::frame::below(MARGIN);
    let (x, y) =
        (fit(x, size.width, window.width, MARGIN), fit(y, size.height, window.height, first));
    Point::new(x, y)
}

/// Meia altura da ponta que mostra de quem é o cartão.
const TIP: f32 = 7.0;

/// A ponta, na altura da pessoa, do lado em que ela está.
fn tip(
    renderer: &mut Renderer,
    theme: &Theme,
    card: Rectangle,
    target: Rectangle,
    clip: Rectangle,
) {
    use iced::advanced::Renderer as _;
    use iced::advanced::svg::{Handle, Renderer as _, Svg};
    const LEFT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 7 14"><path d="M7 0 0 7l7 7z" fill="#fff"/></svg>"##;
    const RIGHT: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 7 14"><path d="M0 0l7 7-7 7z" fill="#fff"/></svg>"##;
    let y = target.center_y();
    // Encostada em um canto redondo, ela não teria de onde sair.
    let least = super::theme::RADIUS + TIP;
    if y < card.y + least || y > card.y + card.height - least {
        return;
    }
    let is_right = card.x >= target.x + target.width;
    let is_left = card.x + card.width <= target.x;
    if !is_right && !is_left {
        return;
    }
    let c = super::theme::colors(theme);
    let (shape, x, by) =
        if is_right { (LEFT, card.x - TIP, 1.5) } else { (RIGHT, card.x + card.width, -1.5) };
    renderer.with_layer(clip, |renderer| {
        for (color, by) in [(c.strong_edge, 0.0), (c.surface, by)] {
            let place = Rectangle { x: x + by, y: y - TIP, width: TIP, height: 2.0 * TIP };
            let sign = Svg::new(Handle::from_memory(shape)).color(color);
            renderer.draw_svg(sign, place, clip);
        }
    });
}

impl Widget<Message, Theme, Renderer> for Floating<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        Size::new(Fill, Fill)
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        let window = limits.max();
        let first = super::frame::below(MARGIN);
        let most = Size::new(window.width - 2.0 * MARGIN, window.height - first - MARGIN);
        let limits = layout::Limits::new(Size::ZERO, most);
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, &limits);
        let at = place(child.size(), self.spot, window);
        layout::Node::with_children(window, vec![child.move_to(at)])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let Some(inside) = layout.children().next() else { return };
        self.content.as_widget_mut().operate(&mut tree.children[0], inside, renderer, operation);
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
        let Some(inside) = layout.children().next() else { return };
        let child = &mut tree.children[0];
        let content = self.content.as_widget_mut();
        let Spot::Beside(target) = self.spot else {
            content.update(child, event, inside, cursor, renderer, clipboard, shell, viewport);
            if let Spot::Kept(target) = self.spot {
                let presses = matches!(
                    event,
                    Event::Mouse(
                        mouse::Event::ButtonPressed(_) | mouse::Event::WheelScrolled { .. }
                    )
                );
                // O clique na própria pessoa também o fecha, mas quem faz isso é ela.
                if presses && !cursor.is_over(inside.bounds()) && !cursor.is_over(target) {
                    shell.publish(Message::Peek(None));
                }
            }
            return;
        };
        let is_over = match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => target.contains(*position),
            // Ao soltar, e não ao apertar: se o clique é para deixá-lo aberto, ele não pisca.
            Event::Mouse(
                mouse::Event::CursorLeft
                | mouse::Event::ButtonReleased(_)
                | mouse::Event::WheelScrolled { .. },
            )
            | Event::Window(window::Event::Unfocused) => false,
            _ => true,
        };
        if !is_over {
            shell.publish(Message::Peek(None));
        }
        // Só o movimento dele: o mouse e o teclado são de quem está embaixo.
        if matches!(event, Event::Window(window::Event::RedrawRequested(_))) {
            let away = Cursor::Unavailable;
            content.update(child, event, inside, away, renderer, clipboard, shell, viewport);
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
        let inside = layout.children().next().filter(|_| !matches!(self.spot, Spot::Beside(_)));
        let Some(inside) = inside else { return Interaction::None };
        let child = &tree.children[0];
        self.content.as_widget().mouse_interaction(child, inside, cursor, viewport, renderer)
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
        let Some(inside) = layout.children().next() else { return };
        let child = &tree.children[0];
        self.content.as_widget().draw(child, renderer, theme, style, inside, cursor, viewport);
        if let Spot::Beside(target) | Spot::Kept(target) = self.spot {
            tip(renderer, theme, inside.bounds(), target, *viewport);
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
        let inside = layout.children().next()?;
        let child = &mut tree.children[0];
        self.content.as_widget_mut().overlay(child, inside, renderer, viewport, translation)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_card_stays_beside_the_person_and_inside_the_window() {
        let (window, size) = (Size::new(840.0, 440.0), Size::new(300.0, 260.0));
        let beside = |x, y, width| {
            place(size, Spot::Beside(Rectangle { x, y, width, height: 40.0 }), window)
        };
        assert_eq!(beside(10.0, 60.0, 200.0), Point::new(218.0, 60.0));
        // Na lista da direita, vai para a esquerda. Embaixo, sobe.
        assert_eq!(beside(600.0, 60.0, 230.0), Point::new(292.0, 60.0));
        assert_eq!(beside(10.0, 400.0, 200.0), Point::new(218.0, 172.0));
        // Sem lugar dos dois lados, fica na borda.
        assert_eq!(beside(100.0, 60.0, 700.0).x, 532.0);
        let at = |x, y| place(size, Spot::At(Some(Point::new(x, y))), window);
        assert_eq!(at(20.0, 430.0), Point::new(20.0, 172.0));
        assert_eq!(place(size, Spot::At(None), window), Point::new(270.0, 90.0));
    }

    /// Um nome marcado no meio de um texto: parar o mouse mostra o cartão ao lado dele, e clicar o deixa
    /// aberto, no mesmo lugar em qualquer letra do nome. No resto do texto, nada.
    #[test]
    fn a_marked_name_shows_whose_it_is() {
        use iced::widget::{rich_text, span};
        let who = PublicKey([3; 32]);
        let sent = |x: f32, clicks: bool| {
            let words = rich_text([
                span("vem jogar, "),
                span("@Ana Clara").link("quem".to_owned()),
                span(" e os outros"),
            ]);
            let words: Element<'_, Message> =
                named(words.size(13).on_link_click(move |_: String| keep(who)));
            let mut screen = iced_test::simulator(words);
            let position = Point::new(x, 8.0);
            screen.point_at(position);
            let _ = screen.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
            if clicks {
                let button = mouse::Button::Left;
                let _ = screen.simulate([
                    Event::Mouse(mouse::Event::ButtonPressed(button)),
                    Event::Mouse(mouse::Event::ButtonReleased(button)),
                ]);
            } else {
                let redraw = window::Event::RedrawRequested(Instant::now() + WAIT);
                let _ = screen.simulate([Event::Window(redraw)]);
            }
            screen.into_messages().collect::<Vec<_>>()
        };
        let card = |sent: &[Message]| match sent {
            [Message::Peek(Some(peek))] => Some((peek.whom, peek.is_kept, peek.beside)),
            _ => None,
        };
        let (whom, is_kept, beside) = card(&sent(100.0, false)).unwrap();
        assert!(whom == Whom::Key(who) && !is_kept);
        assert!(beside.x > 50.0 && beside.width > 40.0 && beside.width < 90.0, "{beside:?}");
        let (one, other) = (sent(90.0, true), sent(110.0, true));
        let (one, other) = (card(&one).unwrap(), card(&other).unwrap());
        assert!(one.1 && other.1 && one.2 == other.2, "{one:?} {other:?}");
        assert!(sent(20.0, false).is_empty() && sent(20.0, true).is_empty());
    }

    /// Só de passar o mouse, nada aparece. Parado, sim, e uma vez só. Quem clica não quer ver.
    #[test]
    fn it_takes_a_while_with_the_mouse_still() {
        let who = Whom::Key(PublicKey([3; 32]));
        let sent = |after: Duration, clicks: bool| {
            let person = iced::widget::space().width(200).height(40);
            let list = iced::widget::column![iced::widget::space().height(50), peek(person, who)];
            let mut screen = iced_test::simulator(list);
            let position = Point::new(20.0, 60.0);
            screen.point_at(position);
            let _ = screen.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
            if clicks {
                let press = mouse::Event::ButtonPressed(mouse::Button::Left);
                let _ = screen.simulate([Event::Mouse(press)]);
            }
            for _ in 0..2 {
                let redraw = window::Event::RedrawRequested(Instant::now() + after);
                let _ = screen.simulate([Event::Window(redraw)]);
            }
            screen.into_messages().collect::<Vec<_>>()
        };
        assert!(sent(WAIT / 2, false).is_empty() && sent(WAIT, true).is_empty());
        let shown = sent(WAIT, false);
        let [Message::Peek(Some(Peek { whom, beside, is_kept: false }))] = shown[..] else {
            panic!("{shown:?}")
        };
        let place = Rectangle { x: 0.0, y: 50.0, width: 200.0, height: 40.0 };
        assert_eq!((whom, beside), (who, place));
    }

    /// O clique diz onde a pessoa está. O cartão que ele abre fica, até um clique fora.
    #[test]
    fn a_click_keeps_it_open() {
        let key = PublicKey([3; 32]);
        let place = Rectangle { x: 0.0, y: 50.0, width: 200.0, height: 40.0 };
        let click = |screen: &mut iced_test::Simulator<'_, Message>, position| {
            screen.point_at(position);
            let _ = screen.simulate([
                Event::Mouse(mouse::Event::CursorMoved { position }),
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
            ]);
        };
        let person = iced::widget::button("").width(200).height(40).on_press(keep(key));
        let list =
            iced::widget::column![iced::widget::space().height(50), peek(person, Whom::Key(key))];
        let mut screen = iced_test::simulator(list);
        click(&mut screen, Point::new(20.0, 60.0));
        let sent: Vec<_> = screen.into_messages().collect();
        let kept = Peek { whom: Whom::Key(key), beside: place, is_kept: true };
        assert!(matches!(sent[..], [Message::Peek(Some(it))] if it == kept), "{sent:?}");
        // Dentro do cartão, quem responde é ele.
        let sent = |position| {
            let card = iced::widget::button("").width(100).height(100).on_press(Message::Tick);
            let mut screen = iced_test::simulator(float(card, Spot::Kept(place)));
            click(&mut screen, position);
            screen.into_messages().collect::<Vec<_>>()
        };
        assert!(matches!(sent(Point::new(230.0, 80.0))[..], [Message::Tick]));
        assert!(sent(Point::new(20.0, 60.0)).is_empty());
        assert!(matches!(sent(Point::new(20.0, 300.0))[..], [Message::Peek(None)]));
    }

    /// O cartão some assim que o mouse sai da pessoa.
    #[test]
    fn it_goes_away_with_the_mouse() {
        let beside = Rectangle { x: 0.0, y: 50.0, width: 200.0, height: 40.0 };
        let sent = |position| {
            let card = iced::widget::space().width(100).height(100);
            let mut screen = iced_test::simulator(float(card, Spot::Beside(beside)));
            screen.point_at(position);
            let _ = screen.simulate([Event::Mouse(mouse::Event::CursorMoved { position })]);
            screen.into_messages().count()
        };
        assert_eq!((sent(Point::new(30.0, 60.0)), sent(Point::new(30.0, 95.0))), (0, 1));
    }
}
