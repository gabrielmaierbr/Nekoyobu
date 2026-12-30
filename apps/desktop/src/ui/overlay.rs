//! Por cima do jogo: quem está na chamada, apagado, e aceso quem fala.

use std::time::Instant;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, renderer};
use iced::mouse::Cursor;
use iced::widget::{column, container, row, space, text};
use iced::{
    Center, Element, Event, Fill, Length, Rectangle, Renderer, Size, Theme, border, window,
};
use nekoyobu_network::PeerId;
use nekoyobu_window::Corner;

use super::fonts;
use super::motion::{SCREEN, progress};
use super::theme::{self, Voice};
use super::widgets::{avatar, shorten};
use crate::app::Message;
use crate::portraits::Portraits;

const WIDTH: f32 = 176.0;
const FACE: f32 = 24.0;
const GAP: f32 = 6.0;
const PADDING: f32 = 8.0;
/// Quanto se vê de quem está calado.
const DIM: f32 = 0.42;
/// Quantos cabem sem tapar o jogo.
pub const MOST: usize = 10;
/// Só com quem fala: com todos falando juntos, os primeiros bastam.
pub const MOST_TALKING: usize = 5;

/// Quem aparece: o lugar, que dá a cor das iniciais, quem é, o nome e se está falando.
pub type Talker<'a> = (usize, Option<PeerId>, &'a str, bool);

/// O tamanho da janela com tantas pessoas.
#[allow(clippy::cast_precision_loss)]
pub fn size(people: usize) -> Size {
    let people = people.clamp(1, MOST) as f32;
    Size::new(WIDTH, 2.0 * PADDING + people * FACE + (people - 1.0) * GAP)
}

pub fn view<'a>(people: Vec<Talker<'a>>, portraits: &'a Portraits) -> Element<'a, Message> {
    let rows = people.into_iter().map(|(index, id, name, is_lit)| {
        let face = avatar(name, index, FACE, Voice::Quiet, portraits.of(id));
        let name = text(shorten(name, 16)).size(13).font(fonts::SEMIBOLD);
        let name = name.wrapping(text::Wrapping::None);
        let line = row![face, name].spacing(8).align_y(Center).width(Fill);
        (id, lit(line, FACE, is_lit))
    });
    container(iced::widget::keyed_column(rows).spacing(GAP))
        .padding(PADDING)
        .width(Fill)
        .height(Fill)
        .style(theme::plain(|c| c.background))
        .into()
}

/// Uma linha que acende e apaga com suavidade. `face`: o lado da foto, que ganha a borda de quem fala.
fn lit<'a>(line: impl Into<Element<'a, Message>>, face: f32, is_on: bool) -> Element<'a, Message> {
    Element::new(Lit { line: line.into(), face, is_on })
}

struct Lit<'a> {
    line: Element<'a, Message>,
    face: f32,
    is_on: bool,
}

/// De quanta luz ela saiu, e quando.
struct Light {
    is_on: bool,
    from: f32,
    since: Instant,
}

impl Light {
    fn now(&self) -> f32 {
        let to = if self.is_on { 1.0 } else { 0.0 };
        self.from + (to - self.from) * progress(self.since, SCREEN)
    }

    /// Mudar no meio do caminho continua de onde está.
    fn turn(&mut self, on: bool) {
        if self.is_on != on {
            *self = Self { from: self.now(), is_on: on, since: Instant::now() };
        }
    }
}

impl Widget<Message, Theme, Renderer> for Lit<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Light>()
    }

    fn state(&self) -> tree::State {
        // Quem acaba de aparecer também acende aos poucos.
        tree::State::new(Light { is_on: self.is_on, from: 0.0, since: Instant::now() })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.line)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.state.downcast_mut::<Light>().turn(self.is_on);
        tree.diff_children(std::slice::from_ref(&self.line));
    }

    fn size(&self) -> Size<Length> {
        self.line.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.line.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let light = tree.state.downcast_ref::<Light>();
        if matches!(event, Event::Window(window::Event::RedrawRequested(_)))
            && progress(light.since, SCREEN) < 1.0
        {
            shell.request_redraw();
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
        use iced::advanced::Renderer as _;

        let (light, bounds, c) =
            (tree.state.downcast_ref::<Light>().now(), layout.bounds(), theme::colors(theme));
        let line = self.line.as_widget();
        line.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        renderer.with_layer(bounds, |renderer| {
            if light < 1.0 {
                let veil = c.background.scale_alpha((1.0 - DIM) * (1.0 - light));
                renderer.fill_quad(renderer::Quad { bounds, ..renderer::Quad::default() }, veil);
            }
            if light > 0.0 {
                let bounds = Rectangle {
                    y: bounds.y + (bounds.height - self.face) / 2.0,
                    width: self.face,
                    height: self.face,
                    ..bounds
                };
                let border = border::rounded(theme::RADIUS).width(2);
                let border = border.color(c.success.scale_alpha(light));
                let ring = renderer::Quad { bounds, border, ..renderer::Quad::default() };
                renderer.fill_quad(ring, iced::Color::TRANSPARENT);
            }
        });
    }
}

/// Uma amostra nas preferências, em um jogo de mentira: dois nomes neste canto, com esta opacidade.
/// `None` com a opção desligada.
pub fn sample<'a>(
    people: [&'a str; 2],
    shown: Option<(Corner, f32, bool)>,
) -> Element<'a, Message> {
    const FACE: f32 = 18.0;
    const TALL: f32 = 250.0;
    let panel = shown.map(|(corner, opacity, has_everyone)| {
        let part = move |pick: theme::Pick, part: f32| {
            move |theme: &iced::Theme| pick(theme::colors(theme)).scale_alpha(opacity * part)
        };
        let faded = move |pick| part(pick, 1.0);
        // O segundo está calado: apagado ou, só com quem fala, nem aparece.
        let count = if has_everyone { 2 } else { 1 };
        let rows = people.into_iter().take(count).enumerate().map(|(at, name)| {
            let ink = if at == 0 { 1.0 } else { DIM };
            let edge = part(if at == 0 { |c| c.success } else { |c| c.accent }, ink);
            let back = part(|c| c.accent, ink);
            let face = container(space()).width(FACE).height(FACE).style(move |theme| {
                let border = border::rounded(theme::SMALL_RADIUS).color(edge(theme)).width(2);
                container::Style { border, ..container::background(back(theme)) }
            });
            let color = part(|c| c.text, ink);
            let name = text(shorten(name, 16)).size(12).font(fonts::SEMIBOLD);
            let name = name.style(move |theme| text::Style { color: Some(color(theme)) });
            row![face, name.wrapping(text::Wrapping::None)].spacing(6).align_y(Center).into()
        });
        let back = faded(|c| c.background);
        let panel = container(column(rows).spacing(5)).padding(7).width(132).style(move |theme| {
            let border = border::rounded(theme::RADIUS);
            container::Style { border, ..container::background(back(theme)) }
        });
        let place = container(panel).padding(14).width(Fill).height(Fill);
        match corner {
            Corner::TopLeft => place,
            Corner::TopRight => place.align_right(Fill),
            Corner::BottomLeft => place.align_bottom(Fill),
            Corner::BottomRight => place.align_right(Fill).align_bottom(Fill),
        }
    });
    let game = iced::widget::stack![super::sheet::game()].push(panel);
    container(game).width(Fill).height(TALL).into()
}
