//! O que se mexe na barra da rádio: o disco atrás da capa, o espectro do som e a letra.
//!
//! Só se redesenha 30 vezes por segundo, e com outro programa na frente tudo para: a letra ainda anda, devagar.

use std::sync::{Arc, LazyLock};
use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::text::{self, Paragraph as _, Renderer as _};
use iced::advanced::widget::{Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, image, renderer};
use iced::widget::image::Handle;
use iced::{
    Color, Element, Event, Length, Point, Radians, Rectangle, Renderer, Size, Theme, border, mouse,
    window,
};
use nekoyobu_audio::{BANDS, Bands};
use nekoyobu_hub::Verse;

use super::{fonts, motion, theme};

const FRAME: Duration = Duration::from_millis(33);
/// A letra, quando o resto está parado.
const SLOW: Duration = Duration::from_millis(250);

type Paragraph = <Renderer as text::Renderer>::Paragraph;

/// Pede o próximo quadro, se algo ainda se mexe.
fn keep_moving<Message>(event: &Event, shell: &mut Shell<'_, Message>, every: Option<Duration>) {
    if let (Event::Window(window::Event::RedrawRequested(now)), Some(every)) = (event, every) {
        shell.request_redraw_at(*now + every);
    }
}

/// Lado da capa, e quanto do disco aparece ao lado dela.
pub const COVER: f32 = 40.0;
const PEEK: f32 = 14.0;
/// Uma volta do disco.
const TURN: f32 = 4.0;

/// O disco, visto de cima: sulcos, dois brilhos que giram com ele e o miolo.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
static VINYL: LazyLock<Handle> = LazyLock::new(|| {
    const SIDE: u32 = 160;
    let middle = SIDE as f32 / 2.0;
    let picture = ::image::RgbaImage::from_fn(SIDE, SIDE, |x, y| {
        let (x, y) = (x as f32 + 0.5 - middle, y as f32 + 0.5 - middle);
        let (far, turn) = (x.hypot(y), y.atan2(x));
        let groove = if far > 32.0 { (far * 1.9).sin() * 5.0 } else { 0.0 };
        let shine = (turn * 2.0).cos().max(0.0).powi(6) * 62.0;
        let light = match far {
            far if far < 5.0 => 12.0,
            far if far < 28.0 => 58.0,
            _ => 24.0 + groove + shine,
        };
        let edge = (middle - 1.0 - far).clamp(0.0, 1.0);
        let light = light as u8;
        ::image::Rgba([light, light, light + 6, (edge * 255.0) as u8])
    });
    Handle::from_rgba(SIDE, SIDE, picture.into_raw())
});

/// A capa, com o disco girando atrás dela. Sem capa, só a cor.
pub fn disc<'a, Message: 'a>(
    cover: Option<Handle>,
    tint: Option<Color>,
    is_moving: bool,
) -> Element<'a, Message> {
    Element::new(Disc { cover, tint, is_moving })
}

struct Disc {
    cover: Option<Handle>,
    tint: Option<Color>,
    is_moving: bool,
}

/// Quanto já girou, em voltas, e desde quando gira.
#[derive(Default)]
struct Spin {
    done: f32,
    since: Option<Instant>,
}

impl Spin {
    fn now(&self) -> f32 {
        self.done + self.since.map_or(0.0, |it| it.elapsed().as_secs_f32() / TURN)
    }
}

impl<Message> Widget<Message, Theme, Renderer> for Disc {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Spin>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Spin::default())
    }

    fn size(&self) -> Size<Length> {
        Size::new((COVER + PEEK).into(), COVER.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(COVER + PEEK, COVER))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let (spin, turns) = (tree.state.downcast_mut::<Spin>(), self.is_moving && motion::is_on());
        if turns != spin.since.is_some() {
            // Parado, fica onde estava.
            spin.done = spin.now().fract();
            spin.since = turns.then(Instant::now);
        }
        keep_moving(event, shell, turns.then_some(FRAME));
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (bounds, c) = (layout.bounds(), theme::colors(theme));
        let side = COVER - 2.0;
        let at = Point::new(bounds.x + bounds.width - side, bounds.y + 1.0);
        let vinyl = Rectangle::new(at, Size::new(side, side));
        let turn = tree.state.downcast_ref::<Spin>().now().fract() * std::f32::consts::TAU;
        let picture = image::Image::new(VINYL.clone()).rotation(Radians(turn));
        image::Renderer::draw_image(renderer, picture, vinyl, *viewport);
        let cover = Rectangle::new(bounds.position(), Size::new(COVER, COVER));
        renderer.with_layer(*viewport, |renderer| {
            let quad = renderer::Quad {
                bounds: cover,
                border: border::rounded(theme::SMALL_RADIUS),
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, motion::mix(c.elevated, self.tint.unwrap_or(c.accent), 0.45));
            if let Some(handle) = &self.cover {
                let picture = image::Image {
                    border_radius: border::radius(theme::SMALL_RADIUS),
                    ..image::Image::new(handle.clone())
                };
                image::Renderer::draw_image(renderer, picture, cover, cover);
            }
        });
    }
}

/// Altura do espectro e largura de cada traço, com o espaço até o seguinte.
const TALL: f32 = 26.0;
const BAR: f32 = 2.0;
const STEP: f32 = 5.0;
/// Quantos traços de cada lado do meio.
const SIDES: usize = 28;

/// O som de agora: o grave no meio, o agudo nas pontas, igual dos dois lados.
pub fn spectrum<'a, Message: 'a>(
    bands: Option<Arc<Bands>>,
    is_moving: bool,
) -> Element<'a, Message> {
    Element::new(Spectrum { bands, is_moving })
}

struct Spectrum {
    bands: Option<Arc<Bands>>,
    is_moving: bool,
}

impl<Message> Widget<Message, Theme, Renderer> for Spectrum {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, TALL.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(limits.max().width, TALL))
    }

    fn update(
        &mut self,
        _: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        let moves = self.is_moving && self.bands.is_some() && motion::is_on();
        keep_moving(event, shell, moves.then_some(FRAME));
    }

    #[allow(clippy::cast_precision_loss)]
    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        _: &Rectangle,
    ) {
        let (bounds, c) = (layout.bounds(), theme::colors(theme));
        let all = self.bands.as_ref().map_or([0.0; BANDS], |it| it.now());
        // Parado, uma linha de pontos.
        let is_flat = !self.is_moving;
        for at in 0..=2 * SIDES {
            let far = at.abs_diff(SIDES);
            let x = bounds.center_x() + (at as f32 - SIDES as f32) * STEP;
            if x < bounds.x || x + BAR > bounds.x + bounds.width {
                continue;
            }
            let level = if is_flat { 0.0 } else { all[(far * BANDS / (SIDES + 1)).min(BANDS - 1)] };
            let height = 3.0 + (TALL - 3.0) * level;
            let bar = Rectangle { x, y: bounds.center_y() - height / 2.0, width: BAR, height };
            // As pontas somem aos poucos.
            let fade = 1.0 - (far as f32 / (SIDES + 1) as f32).powi(2) * 0.9;
            let border = border::rounded(BAR / 2.0);
            let quad = renderer::Quad { bounds: bar, border, ..renderer::Quad::default() };
            renderer.fill_quad(quad, c.accent.scale_alpha(fade * (0.55 + 0.45 * level)));
        }
    }
}

/// Tamanho da linha de agora, e da seguinte.
const NOW: f32 = 14.0;
const AFTER: f32 = 12.0;
const LYRIC: f32 = 38.0;

/// A linha que se canta, pintada até onde já foi, e a seguinte embaixo.
pub fn lyrics<'a, Message: 'a>(
    verses: &'a [Verse],
    at: u64,
    is_paused: bool,
    is_still: bool,
) -> Element<'a, Message> {
    Element::new(Lyrics { verses, at, seen: Instant::now(), is_paused, is_still })
}

struct Lyrics<'a> {
    verses: &'a [Verse],
    /// Em que milésimo a música estava em `seen`.
    at: u64,
    seen: Instant,
    is_paused: bool,
    is_still: bool,
}

/// Que linha está à vista, já medida.
#[derive(Default)]
struct Sung {
    line: Option<usize>,
    now: Option<Paragraph>,
    after: Option<Paragraph>,
    width: f32,
    pieces: Vec<Rectangle>,
}

impl Lyrics<'_> {
    fn time(&self) -> u64 {
        let since = if self.is_paused { 0 } else { self.seen.elapsed().as_millis() };
        self.at + u64::try_from(since).unwrap_or(0)
    }

    /// A linha de agora. Antes da primeira, ela já espera, sem nada pintado.
    fn line(&self) -> usize {
        self.verses.iter().rposition(|it| it.0 <= self.time()).unwrap_or(0)
    }
}

/// Quanto de cada pedaço já se cantou, de 0 a 1.
pub fn sung(verse: &Verse, time: u64) -> Vec<f32> {
    let Verse(_, ends, pieces) = verse;
    let part = |at: usize| {
        let from = pieces[at].0;
        let to = pieces.get(at + 1).map_or(*ends, |it| it.0).max(from + 1);
        #[allow(clippy::cast_precision_loss)]
        let part = time.saturating_sub(from) as f32 / (to - from) as f32;
        part.min(1.0)
    };
    (0..pieces.len()).map(part).collect()
}

fn measured(pieces: &[&str], size: f32) -> Paragraph {
    let spans: Vec<text::Span<'_, ()>> = pieces.iter().map(|it| text::Span::new(*it)).collect();
    Paragraph::with_spans(text::Text {
        content: &spans[..],
        bounds: Size::INFINITE,
        size: size.into(),
        line_height: text::LineHeight::default(),
        font: fonts::SEMIBOLD,
        align_x: text::Alignment::Left,
        align_y: iced::alignment::Vertical::Top,
        shaping: text::Shaping::Advanced,
        wrapping: text::Wrapping::None,
    })
}

/// A linha seguinte, com reticências no que não cabe.
fn fitting(mut words: String, width: f32) -> Paragraph {
    let mut line = measured(&[&words], AFTER);
    while line.min_bounds().width > width && words.chars().count() > 4 {
        let kept = words.chars().count() * 9 / 10;
        words = words.chars().take(kept.saturating_sub(1)).collect();
        words.truncate(words.trim_end().len());
        words.push('…');
        line = measured(&[&words], AFTER);
    }
    line
}

impl<Message> Widget<Message, Theme, Renderer> for Lyrics<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Sung>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Sung::default())
    }

    fn diff(&self, tree: &mut Tree) {
        // Outra música pode ter outra letra no mesmo lugar.
        tree.state.downcast_mut::<Sung>().line = None;
    }

    fn size(&self) -> Size<Length> {
        Size::new(Length::Fill, LYRIC.into())
    }

    fn layout(&mut self, tree: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        let (state, width) = (tree.state.downcast_mut::<Sung>(), limits.max().width);
        if (state.width - width).abs() > 0.5 {
            (state.width, state.line) = (width, None);
        }
        self.measure(state);
        layout::Node::new(Size::new(width, LYRIC))
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        _: Layout<'_>,
        _: mouse::Cursor,
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _: &Rectangle,
    ) {
        self.measure(tree.state.downcast_mut::<Sung>());
        let every = if self.is_still || !motion::is_on() { SLOW } else { FRAME };
        keep_moving(event, shell, (!self.is_paused).then_some(every));
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        _: &renderer::Style,
        layout: Layout<'_>,
        _: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let (bounds, c) = (layout.bounds(), theme::colors(theme));
        let state = tree.state.downcast_ref::<Sung>();
        let Some(seen) = bounds.intersection(viewport) else { return };
        let (Some(line), Some(now)) = (state.line, &state.now) else { return };
        let verse = &self.verses[line];
        // Até onde se pinta: o fim do último pedaço que já começou.
        let done = sung(verse, self.time());
        let mut edge = 0.0_f32;
        for (piece, part) in state.pieces.iter().zip(done) {
            if part > 0.0 {
                edge = edge.max(piece.x + piece.width * part);
            }
        }
        let width = now.min_bounds().width;
        // Uma linha que não cabe anda para o que se canta ficar à vista.
        let extra = (width - bounds.width).max(0.0);
        let left = if extra > 0.0 {
            bounds.x - (edge - bounds.width / 2.0).clamp(0.0, extra)
        } else {
            bounds.center_x() - width / 2.0
        };
        let at = Point::new(left, bounds.y);
        let split = left + edge;
        let painted = Rectangle { width: (split - seen.x).clamp(0.0, seen.width), ..seen };
        let rest =
            Rectangle { x: seen.x + painted.width, width: seen.width - painted.width, ..seen };
        if painted.width > 0.0 {
            renderer.fill_paragraph(now, at, c.accent, painted);
        }
        if rest.width > 0.0 {
            renderer.fill_paragraph(now, at, c.text, rest);
        }
        if let Some(after) = &state.after {
            let width = after.min_bounds().width.min(bounds.width);
            let at = Point::new(bounds.center_x() - width / 2.0, bounds.y + 21.0);
            renderer.fill_paragraph(after, at, c.secondary, seen);
        }
    }
}

impl Lyrics<'_> {
    fn measure(&self, state: &mut Sung) {
        let line = self.line();
        if self.verses.is_empty() || state.line == Some(line) {
            return;
        }
        let pieces: Vec<_> = self.verses[line].2.iter().map(|it| it.1.as_str()).collect();
        let now = measured(&pieces, NOW);
        let whole = |all: Vec<Rectangle>| {
            all.into_iter().reduce(|a, b| a.union(&b)).unwrap_or(Rectangle::with_size(Size::ZERO))
        };
        state.pieces = (0..pieces.len()).map(|at| whole(now.span_bounds(at))).collect();
        state.now = Some(now);
        let after = self.verses.get(line + 1).map(Verse::text);
        state.after = after.map(|it| fitting(it, state.width));
        state.line = Some(line);
    }
}
