//! Botões por cima de uma imagem ou vídeo, que aparecem com suavidade ao passar o mouse.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::text::{self, Renderer as _};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Renderer as _, Shell, renderer};
use iced::alignment::Vertical;
use iced::{
    Border, Color, Element, Event, Length, Pixels, Point, Rectangle, Renderer, Size, Theme, border,
    mouse, window,
};

use super::fonts;
use super::icons::Icon;
use super::motion::{mix, progress};
use super::theme;

const APPEAR: Duration = Duration::from_millis(180);
/// Com o mouse parado em cima por este tempo, some tudo, como em qualquer tocador.
const STILL: Duration = Duration::from_millis(2500);
const SMALL: f32 = 32.0;
const LARGE: f32 = 48.0;
const GAP: f32 = 8.0;
const STRIP: f32 = 30.0;
const TRACK: f32 = 4.0;
/// O alto-falante e a linha do volume, no fim da faixa.
const SPEAKER: f32 = 16.0;
const LOUD: f32 = 52.0;
const LETTER: f32 = 11.0;
/// Mais estreito que isto, só a barra cabe.
const ROOMY: f32 = 170.0;
/// E mais estreito que isto, o volume é só o alto-falante, que cala e devolve o som.
const WIDE: f32 = 290.0;

/// A barra em pé que sobe do alto-falante onde a deitada não cabe.
const RISE: Size = Size::new(28.0, 92.0);
const RISE_EDGE: f32 = 12.0;

/// Sobre qualquer imagem, nos dois temas.
const FACE: Color = Color::from_rgb8(0x0D, 0x0D, 0x12);
const LIT: Color = Color::from_rgb8(0x3A, 0x3A, 0x48);
const OPACITY: f32 = 0.78;

pub struct Bar<'a, Message> {
    /// De 0 a 1.
    pub part: f32,
    pub label: String,
    pub on_seek: Box<dyn Fn(f32) -> Message + 'a>,
    /// De 0 a 1.
    pub volume: f32,
    pub on_volume: Box<dyn Fn(f32) -> Message + 'a>,
    /// Falso onde há outra barra de volume por perto.
    pub has_volume: bool,
}

pub struct Cover<'a, Message> {
    content: Element<'a, Message>,
    on_press: Message,
    /// No canto de cima, da direita para a esquerda.
    corner: Vec<(Icon, Message)>,
    /// No meio. Com `true`, fica à vista mesmo sem o mouse.
    middle: Option<(Icon, bool)>,
    bar: Option<Bar<'a, Message>>,
    /// No lugar do botão do meio.
    note: Option<&'a str>,
    /// Em cima, à esquerda.
    title: Option<&'a str>,
    /// Quem manda é outra pessoa: clicar no vídeo e na barra não faz nada.
    is_locked: bool,
}

/// Clicar fora dos botões, ou no do meio, manda `on_press`.
pub fn cover<'a, Message>(
    content: impl Into<Element<'a, Message>>,
    on_press: Message,
) -> Cover<'a, Message> {
    let (corner, middle, bar, note, title) = (Vec::new(), None, None, None, None);
    Cover { content: content.into(), on_press, corner, middle, bar, note, title, is_locked: false }
}

impl<'a, Message> Cover<'a, Message> {
    pub fn corner(mut self, icon: Icon, message: Message) -> Self {
        self.corner.push((icon, message));
        self
    }

    /// Antes dos outros, bem no canto.
    pub fn first(mut self, icon: Icon, message: Message) -> Self {
        self.corner.insert(0, (icon, message));
        self
    }

    pub const fn middle(mut self, icon: Icon, always: bool) -> Self {
        self.middle = Some((icon, always));
        self
    }

    pub fn bar(mut self, bar: Option<Bar<'a, Message>>) -> Self {
        self.bar = bar;
        self
    }

    pub const fn locked(mut self, on: bool) -> Self {
        self.is_locked = on;
        self
    }

    /// A faixa tem o volume.
    fn is_loud(&self) -> bool {
        self.bar.as_ref().is_some_and(|bar| bar.has_volume)
    }

    pub const fn title(mut self, title: &'a str) -> Self {
        self.title = Some(title);
        self
    }

    pub const fn note(mut self, note: Option<&'a str>) -> Self {
        self.note = note;
        self
    }

    fn spot(&self, bounds: Rectangle, at: Point, is_open: bool) -> Option<Spot> {
        // Aberta, ela vale mais que o que está embaixo, e o caminho até ela também é dela.
        if let Some(tall) = rise(bounds).filter(|_| is_open && self.is_loud())
            && (Rectangle { height: tall.height + 6.0, ..tall }).contains(at)
        {
            return Some(Spot::Loud);
        }
        let corner = (0..self.corner.len()).find(|index| corner(bounds, *index).contains(at));
        let on_bar = (self.bar.is_some() && strip(bounds).contains(at)).then(|| {
            let is_in = |it: Rectangle| at.x >= it.x - 5.0 && at.x <= it.x + it.width + 5.0;
            match loud(bounds).filter(|_| self.is_loud()) {
                Some((speaker, _)) if is_in(speaker) => Spot::Speaker,
                Some((_, Some(line))) if is_in(line) => Spot::Loud,
                _ => Spot::Bar,
            }
        });
        corner.map(Spot::Corner).or(on_bar).or_else(|| {
            let is_middle = self.middle.is_some() && middle(bounds).contains(at);
            is_middle.then_some(Spot::Middle)
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    Corner(usize),
    Middle,
    Bar,
    Speaker,
    Loud,
}

struct State {
    is_over: bool,
    /// Onde o mouse está, e desde quando.
    rests: Option<(Point, Instant)>,
    since: Option<Instant>,
    /// Botão sob o mouse, o anterior, e quando mudou.
    spot: Option<Spot>,
    before: Option<Spot>,
    moved: Option<Instant>,
    /// Arrastando a barra, até onde.
    drag: Option<f32>,
    /// Arrastando o volume.
    is_tuning: bool,
    /// A barra em pé está à vista.
    is_open: bool,
    /// O volume de antes de calar.
    usual: f32,
}

fn part_of(since: Option<Instant>) -> f32 {
    since.map_or(1.0, |since| progress(since, APPEAR))
}

impl State {
    fn shown(&self) -> f32 {
        let part = part_of(self.since);
        if self.is_over || self.drag.is_some() || self.is_tuning { part } else { 1.0 - part }
    }

    fn lit(&self, spot: Spot) -> f32 {
        let part = part_of(self.moved);
        if self.spot == Some(spot) {
            part
        } else if self.before == Some(spot) {
            1.0 - part
        } else {
            0.0
        }
    }
}

fn corner(bounds: Rectangle, index: usize) -> Rectangle {
    #[allow(clippy::cast_precision_loss)]
    let from_edge = (SMALL + GAP) * (index + 1) as f32;
    let at = Point::new(bounds.x + bounds.width - from_edge, bounds.y + GAP);
    Rectangle::new(at, Size::new(SMALL, SMALL))
}

fn middle(bounds: Rectangle) -> Rectangle {
    let center = bounds.center();
    // Em uma foto pequena, ele também encolhe.
    let side = LARGE.min(bounds.width * 0.62);
    let at = Point::new(center.x - side / 2.0, center.y - side / 2.0);
    Rectangle::new(at, Size::new(side, side))
}

fn strip(bounds: Rectangle) -> Rectangle {
    Rectangle { y: bounds.y + bounds.height - STRIP, height: STRIP, ..bounds }
}

/// Quanto o volume ocupa no fim da faixa.
fn after(bounds: Rectangle) -> f32 {
    match bounds.width {
        width if width >= WIDE => SPEAKER + LOUD + 18.0,
        width if width >= ROOMY => SPEAKER + 10.0,
        _ => 0.0,
    }
}

/// O alto-falante, e a linha do volume quando cabe.
fn loud(bounds: Rectangle) -> Option<(Rectangle, Option<Rectangle>)> {
    if bounds.width < ROOMY {
        return None;
    }
    let (strip, end) = (strip(bounds), bounds.x + bounds.width - 10.0);
    let line = (bounds.width >= WIDE).then(|| {
        let at = Point::new(end - LOUD, strip.center_y() - TRACK / 2.0);
        Rectangle::new(at, Size::new(LOUD, TRACK))
    });
    let x = line.map_or(end, |it| it.x - 8.0) - SPEAKER;
    let at = Point::new(x, strip.center_y() - SPEAKER / 2.0);
    Some((Rectangle::new(at, Size::new(SPEAKER, SPEAKER)), line))
}

/// O lugar da barra em pé, acima do alto-falante.
fn rise(bounds: Rectangle) -> Option<Rectangle> {
    let (speaker, None) = loud(bounds)? else { return None };
    let bottom = strip(bounds).y - 2.0;
    let height = RISE.height.min(bottom - bounds.y - 4.0);
    let at = Point::new(speaker.center_x() - RISE.width / 2.0, bottom - height);
    (height > 4.0 * RISE_EDGE).then(|| Rectangle::new(at, Size::new(RISE.width, height)))
}

/// A linha, dentro da faixa, com o tempo ao lado quando ele cabe.
#[allow(clippy::cast_precision_loss)]
fn track(bounds: Rectangle, letters: usize, is_loud: bool) -> Rectangle {
    let strip = strip(bounds);
    let label = if bounds.width >= ROOMY { letters as f32 * 6.2 + 10.0 } else { 0.0 };
    let label = label + if is_loud { after(bounds) } else { 0.0 };
    Rectangle {
        x: strip.x + 10.0,
        y: strip.center_y() - TRACK / 2.0,
        width: (strip.width - 20.0 - label).max(1.0),
        height: TRACK,
    }
}

impl<Message: Clone> Widget<Message, Theme, Renderer> for Cover<'_, Message> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        let (spot, before, moved, drag) = (None, None, None, None);
        tree::State::new(State {
            is_over: false,
            rests: None,
            since: None,
            spot,
            before,
            moved,
            drag,
            is_tuning: false,
            is_open: false,
            usual: 1.0,
        })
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
        _: &Renderer,
        _: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let bounds = layout.bounds();
        let is_redraw = matches!(event, Event::Window(window::Event::RedrawRequested(_)));
        let has_left = matches!(event, Event::Mouse(mouse::Event::CursorLeft));
        let seen = bounds.intersection(viewport).unwrap_or_default();
        let at = cursor.position_over(seen).filter(|_| !has_left);
        if matches!(event, Event::Mouse(_)) || is_redraw {
            let now = Instant::now();
            let was_at = state.rests.map(|(at, _)| at);
            // Só os vídeos têm o que esconder: uma imagem parada fica com os botões dela.
            let is_press = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)));
            if at != was_at || is_press {
                state.rests = at.map(|at| (at, now));
            }
            let is_still = self.bar.is_some()
                && state.rests.is_some_and(|(_, since)| now.duration_since(since) >= STILL);
            let is_over = at.is_some() && !is_still;
            if is_over != state.is_over {
                (state.is_over, state.since) = (is_over, Some(now));
                shell.request_redraw();
            }
            if let Some((_, since)) = state.rests.filter(|_| is_over && self.bar.is_some()) {
                shell.request_redraw_at(window::RedrawRequest::At(since + STILL));
            }
            let spot = at.and_then(|at| self.spot(bounds, at, state.is_open));
            let is_on = matches!(spot, Some(Spot::Speaker | Spot::Loud));
            state.is_open = is_over && is_on || state.is_tuning;
            if spot != state.spot {
                (state.before, state.spot) = (state.spot, spot);
                state.moved = Some(Instant::now());
                shell.request_redraw();
            }
        }
        if is_redraw && (part_of(state.since) < 1.0 || part_of(state.moved) < 1.0) {
            shell.request_redraw();
        }
        let letters = self.bar.as_ref().map_or(0, |bar| bar.label.len());
        let track = track(bounds, letters, self.is_loud());
        let part = |at: Point| ((at.x - track.x) / track.width).clamp(0.0, 1.0);
        let tuned = |at: Point| {
            if let Some(tall) = rise(bounds) {
                let length = tall.height - 2.0 * RISE_EDGE;
                return Some((1.0 - (at.y - tall.y - RISE_EDGE) / length).clamp(0.0, 1.0));
            }
            let line = loud(bounds)?.1?;
            Some(((at.x - line.x) / line.width).clamp(0.0, 1.0))
        };
        if let Some(bar) = self.bar.as_ref().filter(|bar| bar.volume > 0.0 && !state.is_tuning) {
            state.usual = bar.volume;
        }
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let Some(at) = at else { return };
                match self.spot(bounds, at, state.is_open) {
                    Some(Spot::Corner(index)) => shell.publish(self.corner[index].1.clone()),
                    Some(Spot::Bar | Spot::Middle) | None if self.is_locked => {}
                    Some(Spot::Bar) => state.drag = Some(part(at)),
                    Some(Spot::Speaker) => {
                        if let Some(bar) = &self.bar {
                            let to = if bar.volume > 0.0 { 0.0 } else { state.usual };
                            shell.publish((bar.on_volume)(to));
                        }
                    }
                    Some(Spot::Loud) => {
                        state.is_tuning = true;
                        if let (Some(bar), Some(to)) = (&self.bar, tuned(at)) {
                            shell.publish((bar.on_volume)(to));
                        }
                    }
                    Some(Spot::Middle) | None => shell.publish(self.on_press.clone()),
                }
                shell.request_redraw();
                shell.capture_event();
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.drag.is_some() => {
                if let Some(at) = cursor.position() {
                    state.drag = Some(part(at));
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) if state.is_tuning => {
                let to = cursor.position().and_then(tuned);
                if let (Some(bar), Some(to)) = (&self.bar, to) {
                    shell.publish((bar.on_volume)(to));
                    shell.request_redraw();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if std::mem::take(&mut state.is_tuning) {
                    let spot = at.and_then(|at| self.spot(bounds, at, state.is_open));
                    state.is_open = matches!(spot, Some(Spot::Speaker | Spot::Loud));
                    shell.capture_event();
                    shell.request_redraw();
                }
                if let (Some(part), Some(bar)) = (state.drag.take(), &self.bar) {
                    shell.publish((bar.on_seek)(part));
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }

    fn mouse_interaction(
        &self,
        _: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        _: &Renderer,
    ) -> mouse::Interaction {
        let seen = layout.bounds().intersection(viewport).unwrap_or_default();
        if cursor.is_over(seen) { mouse::Interaction::Pointer } else { mouse::Interaction::None }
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
        let state = tree.state.downcast_ref::<State>();
        let bounds = layout.bounds();
        if let Some(layout) = layout.children().next() {
            let child = self.content.as_widget();
            child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        }
        let Some(seen) = bounds.intersection(viewport) else { return };
        let shown = state.shown();
        renderer.with_layer(seen, |renderer| {
            if shown > 0.0 {
                if let Some(title) = self.title {
                    #[allow(clippy::cast_precision_loss)]
                    let taken = (SMALL + GAP) * self.corner.len() as f32 + 2.0 * GAP;
                    heading(renderer, title, bounds, (taken, shown));
                }
                for (index, (icon, _)) in self.corner.iter().enumerate() {
                    let lit = state.lit(Spot::Corner(index));
                    face(renderer, corner(bounds, index), *icon, (shown, lit));
                }
                if let Some(bar) = &self.bar {
                    let part = state.drag.unwrap_or(bar.part);
                    line(renderer, theme, bounds, bar, (part, shown));
                    if bar.has_volume {
                        sound(renderer, bounds, bar.volume, (shown, state.lit(Spot::Speaker)));
                    }
                }
            }
            if let Some(note) = self.note {
                let clip = bounds;
                write(renderer, note, 12.0, bounds.center(), (text::Alignment::Center, 1.0), clip);
            } else if let Some((icon, always)) = self.middle {
                let shown = if always { 1.0 } else { shown };
                let lit = state.lit(Spot::Middle);
                // Sozinho sobre o fundo escuro, precisa aparecer.
                let lit = if always { 0.5 + lit / 2.0 } else { lit };
                face(renderer, middle(bounds), icon, (shown, lit));
            }
            if let (Some(bar), Some(tall)) = (&self.bar, rise(bounds))
                && bar.has_volume
            {
                let lit = state.lit(Spot::Speaker) + state.lit(Spot::Loud);
                let lit = if state.is_tuning { 1.0 } else { lit.min(1.0) };
                tower(renderer, tall, bar.volume, shown * lit);
            }
        });
    }
}

fn face(renderer: &mut Renderer, bounds: Rectangle, icon: Icon, (shown, lit): (f32, f32)) {
    if shown <= 0.0 {
        return;
    }
    let border = Border::default().rounded(theme::RADIUS);
    let quad = renderer::Quad { bounds, border, ..renderer::Quad::default() };
    let fill = Color { a: 1.0, ..mix(FACE, LIT, lit) };
    renderer.fill_quad(quad, fill.scale_alpha(shown * (OPACITY + (0.96 - OPACITY) * lit)));
    let side = bounds.width * 0.5;
    let at = Point::new(bounds.center_x() - side / 2.0, bounds.center_y() - side / 2.0);
    let picture = svg::Svg::new(icon.handle()).color(Color::WHITE).opacity(shown);
    renderer.draw_svg(picture, Rectangle::new(at, Size::new(side, side)), bounds);
}

/// O nome, sobre uma sombra que some para baixo: lê-se em qualquer imagem.
fn heading(renderer: &mut Renderer, title: &str, bounds: Rectangle, (taken, shown): (f32, f32)) {
    let area = Rectangle { height: (SMALL + 2.0 * GAP).min(bounds.height), ..bounds };
    let border = border::rounded(border::Radius::default().top(theme::SMALL_RADIUS));
    let shade = iced::gradient::Linear::new(iced::Degrees(180.0))
        .add_stop(0.0, FACE.scale_alpha(shown * OPACITY))
        .add_stop(1.0, FACE.scale_alpha(0.0));
    let quad = renderer::Quad { bounds: area, border, ..renderer::Quad::default() };
    renderer.fill_quad(quad, iced::Background::Gradient(shade.into()));
    // Uma letra tem perto de meia altura de largura.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let letters = ((bounds.width - taken - 12.0) / 6.6).max(0.0) as usize;
    if letters < 4 {
        return;
    }
    let at = Point::new(bounds.x + 12.0, area.center_y());
    let title = super::widgets::shorten(title, letters);
    write(renderer, &title, 12.0, at, (text::Alignment::Left, shown), area);
}

fn line<Message>(
    renderer: &mut Renderer,
    theme: &Theme,
    bounds: Rectangle,
    bar: &Bar<'_, Message>,
    (part, shown): (f32, f32),
) {
    let (strip, track) = (strip(bounds), track(bounds, bar.label.len(), bar.has_volume));
    let rounded = border::rounded(border::Radius::default().bottom(theme::SMALL_RADIUS));
    let quad = |bounds, border| renderer::Quad { bounds, border, ..renderer::Quad::default() };
    renderer.fill_quad(quad(strip, rounded), FACE.scale_alpha(shown * OPACITY));
    let round = border::rounded(TRACK / 2.0);
    renderer.fill_quad(quad(track, round), Color::WHITE.scale_alpha(shown * 0.28));
    let done = Rectangle { width: track.width * part, ..track };
    let accent = theme::colors(theme).accent;
    renderer.fill_quad(quad(done, round), accent.scale_alpha(shown));
    let knob = 10.0;
    let at = Point::new(track.x + done.width - knob / 2.0, track.center_y() - knob / 2.0);
    let knob = Rectangle::new(at, Size::new(knob, knob));
    renderer.fill_quad(quad(knob, border::rounded(3.0)), accent.scale_alpha(shown));
    if bounds.width >= ROOMY {
        let after = if bar.has_volume { after(bounds) } else { 0.0 };
        let at = Point::new(strip.x + strip.width - 10.0 - after, strip.center_y());
        write(renderer, &bar.label, LETTER, at, (text::Alignment::Right, shown), strip);
    }
}

fn sound(renderer: &mut Renderer, bounds: Rectangle, volume: f32, (shown, lit): (f32, f32)) {
    let Some((speaker, line)) = loud(bounds) else { return };
    let icon = if volume > 0.0 { Icon::Sound } else { Icon::SoundOff };
    let picture = svg::Svg::new(icon.handle()).color(Color::WHITE);
    renderer.draw_svg(picture.opacity(shown * (0.8 + 0.2 * lit)), speaker, bounds);
    let Some(line) = line else { return };
    let border = border::rounded(TRACK / 2.0);
    let quad = |bounds| renderer::Quad { bounds, border, ..renderer::Quad::default() };
    renderer.fill_quad(quad(line), Color::WHITE.scale_alpha(shown * 0.28));
    let done = Rectangle { width: line.width * volume.clamp(0.0, 1.0), ..line };
    renderer.fill_quad(quad(done), Color::WHITE.scale_alpha(shown));
}

/// A barra em pé: o fim dela, em cima, é o som inteiro.
fn tower(renderer: &mut Renderer, bounds: Rectangle, volume: f32, shown: f32) {
    if shown <= 0.0 {
        return;
    }
    let quad = |bounds, round| renderer::Quad {
        bounds,
        border: border::rounded(round),
        ..renderer::Quad::default()
    };
    renderer.fill_quad(quad(bounds, theme::RADIUS), FACE.scale_alpha(shown * 0.96));
    let volume = volume.clamp(0.0, 1.0);
    let line = Rectangle {
        x: bounds.center_x() - TRACK / 2.0,
        y: bounds.y + RISE_EDGE,
        width: TRACK,
        height: bounds.height - 2.0 * RISE_EDGE,
    };
    renderer.fill_quad(quad(line, TRACK / 2.0), Color::WHITE.scale_alpha(shown * 0.28));
    let top = line.y + line.height * (1.0 - volume);
    let done = Rectangle { y: top, height: line.height * volume, ..line };
    renderer.fill_quad(quad(done, TRACK / 2.0), Color::WHITE.scale_alpha(shown));
    let knob =
        Rectangle::new(Point::new(bounds.center_x() - 5.0, top - 5.0), Size::new(10.0, 10.0));
    renderer.fill_quad(quad(knob, 3.0), Color::WHITE.scale_alpha(shown));
}

fn write(
    renderer: &mut Renderer,
    words: &str,
    size: f32,
    at: Point,
    (align_x, shown): (text::Alignment, f32),
    clip: Rectangle,
) {
    let words = text::Text {
        content: words.to_owned(),
        bounds: clip.size(),
        size: Pixels(size),
        line_height: text::LineHeight::default(),
        font: fonts::SEMIBOLD,
        align_x,
        align_y: Vertical::Center,
        shaping: text::Shaping::Basic,
        wrapping: text::Wrapping::None,
    };
    renderer.fill_text(words, at, Color::WHITE.scale_alpha(shown), clip);
}

impl<'a, Message: Clone + 'a> From<Cover<'a, Message>> for Element<'a, Message> {
    fn from(cover: Cover<'a, Message>) -> Self {
        Self::new(cover)
    }
}
