//! Avisos pequenos, por cima da tela, que não empurram nada.
//!
//! O título diz o que aconteceu, e embaixo, em cinza, quem foi ou o que muda. A cor do assunto fica só no
//! ícone: três avisos juntos não viram três molduras coloridas.

use std::time::{Duration, Instant};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Clipboard, Renderer as _, Shell, renderer};
use iced::widget::{column, container, mouse_area, opaque, row, text};
use iced::{
    Center, Element, Event, Fill, Length, Padding, Rectangle, Renderer, Size, Theme, border, mouse,
    window,
};

use super::button::{button, mark};
use super::fonts;
use super::glow::{Light, glow};
use super::icons::{self, Icon};
use super::loader::loader;
use super::motion::{passing, unfold};
use super::theme::{self, Kind, Pick};
use super::widgets::small;
use crate::app::Message;

const WIDTH: f32 = 400.0;
/// Logo abaixo da barra da janela.
const TOP: f32 = 62.0;
/// Mais que isto tomaria a tela. Os outros esperam.
const MOST: usize = 3;
const PADDING: f32 = 15.0;
/// O quadro do ícone, e o espaço até o texto.
const TILE: f32 = 36.0;
const GAP: f32 = 12.0;
const CLOSE: f32 = 24.0;

pub struct Toast<'a> {
    pub color: Pick,
    pub icon: Icon,
    /// Algo está sendo tentado: o gato no lugar do ícone.
    pub is_busy: bool,
    /// A primeira linha é o título. Entre crases, o que ganha a cor do assunto.
    pub text: String,
    /// O que dá para fazer, do menos ao mais provável.
    pub actions: Vec<(&'a str, Kind, Message)>,
    /// Clicar no próprio aviso.
    pub press: Option<Message>,
    /// Fechar sem fazer nada. Sem isto, o aviso fica enquanto valer.
    pub close: Option<Message>,
    /// Desde quando está à vista: o ícone brilha no começo.
    pub light: Option<Light>,
    /// Some sozinho: desde quando está à vista, e por quanto tempo.
    pub lasts: Option<(Instant, Duration)>,
}

/// O que se lembra de um aviso, para ele sumir com calma.
#[derive(Debug, Clone)]
pub struct Echo {
    color: Pick,
    icon: Icon,
    is_busy: bool,
    pub text: String,
}

impl Echo {
    pub fn of(toast: &Toast<'_>) -> Self {
        let Toast { color, icon, is_busy, text, .. } = toast;
        Self { color: *color, icon: *icon, is_busy: *is_busy, text: text.clone() }
    }

    fn view<'a>(&self) -> Element<'a, Message> {
        let toast = Toast::new(self.color, self.text.clone()).icon(self.icon);
        let toast = Toast { is_busy: self.is_busy, ..toast };
        passing(true, unfold(0.0, toast.view()))
    }
}

/// O título e o resto. Sem uma quebra, o título é a primeira frase.
pub fn parts(words: &str) -> (&str, &str) {
    /// Mais curto que isto, o ponto deve ser de uma abreviação.
    const FEW: usize = 11;
    let (title, rest) = match words.split_once('\n') {
        Some(parts) => parts,
        None => {
            let mut ends = words.match_indices(". ").map(|(at, _)| at);
            ends.find(|at| *at > FEW).map_or((words, ""), |at| (&words[..at], &words[at + 2..]))
        }
    };
    let is_whole = rest.is_empty() && !title.trim_end_matches('.').contains(". ");
    let title = if is_whole && !title.ends_with("..") {
        title.strip_suffix('.').unwrap_or(title)
    } else {
        title
    };
    (title, rest)
}

/// Uma linha do corpo. O ID aparece mais forte que o resto.
fn line<'a>(words: &str, color: Pick) -> Element<'a, Message> {
    let write = |words: String, font, color: Pick| {
        text(words)
            .size(13)
            .font(font)
            .wrapping(text::Wrapping::WordOrGlyph)
            .style(theme::tinted(color))
    };
    if words.matches('`').count() != 2 {
        let font = if words.starts_with("ID · ") { fonts::BOLD } else { fonts::MEDIUM };
        let line = write(words.to_owned(), font, |c| c.secondary);
        return line.wrapping(text::Wrapping::WordOrGlyph).into();
    }
    let mut is_marked = false;
    let mut all = Vec::new();
    for word in words.split_whitespace() {
        let marks = word.matches('`').count();
        let has_color = is_marked || marks > 0;
        is_marked ^= marks == 1;
        let word = word.replace('`', "");
        all.push(if has_color {
            write(word, fonts::BOLD, color).into()
        } else {
            write(word, fonts::MEDIUM, |c| c.secondary).into()
        });
    }
    iced::widget::row(all).spacing(3.5).wrap().into()
}

impl<'a> Toast<'a> {
    pub fn new(color: Pick, text: impl Into<String>) -> Self {
        let (icon, actions) = (Icon::Warning, Vec::new());
        Self {
            color,
            icon,
            is_busy: false,
            text: text.into(),
            actions,
            press: None,
            close: None,
            light: None,
            lasts: None,
        }
    }

    pub const fn icon(mut self, icon: Icon) -> Self {
        self.icon = icon;
        self
    }

    pub const fn busy(mut self) -> Self {
        self.is_busy = true;
        self
    }

    pub fn action(mut self, label: &'a str, kind: Kind, message: Message) -> Self {
        self.actions.push((label, kind, message));
        self
    }

    pub fn press(mut self, message: Message) -> Self {
        self.press = Some(message);
        self
    }

    pub fn close(mut self, message: Message) -> Self {
        self.close = Some(message);
        self
    }

    pub fn shining(mut self, since: Instant) -> Self {
        self.light = Some(Light::at(since));
        self
    }

    /// Uma linha embaixo mostra quanto falta para ele sumir.
    pub const fn lasting(mut self, since: Instant, time: Duration) -> Self {
        self.lasts = Some((since, time));
        self
    }

    /// Um botão só, com um texto curto, cabe ao lado dele.
    #[allow(clippy::cast_precision_loss)]
    fn fits_beside(&self) -> bool {
        let [(label, ..)] = &self.actions[..] else { return false };
        let (title, rest) = parts(&self.text);
        let long = |words: &str, each: f32| words.chars().count() as f32 * each;
        let widest = rest.lines().map(|it| long(it, 6.7)).fold(long(title, 7.8), f32::max);
        let close = if self.close.is_some() { CLOSE + GAP } else { 0.0 };
        let room = WIDTH - 2.0 * PADDING - TILE - 2.0 * GAP - close;
        widest + button_width(label) < room
    }

    fn view(self) -> Element<'a, Message> {
        let is_beside = self.fits_beside();
        let level = |it: Element<'a, Message>| container(it).center_y(TILE);
        let close = self.close.map(|message| {
            let close = button(iced::widget::center(mark(Icon::Close, 11.0)));
            let close = close.kind(Kind::Quiet).padding(0).width(CLOSE).height(CLOSE);
            level(close.on_press(message).into())
        });
        let icon = if self.is_busy {
            loader(TILE)
        } else {
            let icon = icons::icon(self.icon, 18.0, self.color);
            let tile = container(icon).center(TILE).style(theme::sign_tile(self.color));
            glow(tile, self.light)
        };
        let (title, rest) = parts(&self.text);
        let title = text(title.to_owned()).size(14).font(fonts::BOLD);
        let title = title.style(theme::tinted(|c| c.text)).wrapping(text::Wrapping::WordOrGlyph);
        // Só ele é um botão para o teclado. Com o mouse, vale o aviso inteiro.
        let title: Element<'a, Message> = match &self.press {
            Some(message) => {
                let arrow = icons::icon(Icon::Forward, 13.0, |c| c.secondary);
                let line = row![title, arrow].spacing(6).align_y(Center);
                button(line).kind(Kind::Link).padding(0).on_press(message.clone()).into()
            }
            None => title.into(),
        };
        let color = self.color;
        let words = column![title].extend(rest.lines().map(|it| line(it, color))).spacing(1);
        // Uma linha só fica no meio, ao lado do ícone.
        let words = if rest.is_empty() {
            container(words).align_y(Center).height(Length::Shrink)
        } else {
            container(words)
        };
        let count = self.actions.len();
        let mut buttons = self.actions.into_iter().map(|(label, kind, message)| {
            let width = if count > 1 { Fill } else { button_width(label).into() };
            small(label, kind, 0.0).width(width).on_press(message)
        });
        let beside = if is_beside { buttons.next() } else { None };
        let below: Vec<Element<'a, Message>> = buttons.map(Into::into).collect();
        let below = (!below.is_empty()).then(|| iced::widget::row(below).spacing(8));
        let align = if rest.is_empty() { Center } else { iced::Alignment::Start };
        let head = row![icon, words.width(Fill)]
            .push(beside.map(|it| level(it.into())))
            .push(close)
            .spacing(GAP)
            .align_y(align);
        let below = below.map(|it| container(it).padding(Padding::ZERO.left(TILE + GAP)));
        let content = column![head].push(below).spacing(10);
        let content = container(content).padding(PADDING).width(Fill);
        let rest = self.lasts.map(|(since, time)| {
            let line = Element::new(Rest { since, time, color });
            container(line).padding([0.0, PADDING]).align_bottom(Fill)
        });
        let card = container(iced::widget::stack![content].push(rest));
        let card = card.max_width(WIDTH).style(theme::toast);
        opaque(match self.press {
            Some(message) => Element::from(
                mouse_area(card).on_press(message).interaction(mouse::Interaction::Pointer),
            ),
            None => card.into(),
        })
    }
}

/// Quanto um botão precisa para o texto dele.
#[allow(clippy::cast_precision_loss)]
fn button_width(label: &str) -> f32 {
    (label.chars().count() as f32 * 7.4 + 28.0).max(64.0)
}

/// Quanto falta para o aviso sumir. Mede o tempo dele, e não o de algo que baixa.
pub struct Rest {
    pub since: Instant,
    pub time: Duration,
    pub color: Pick,
}

const THIN: f32 = 2.0;

impl<Message> Widget<Message, Theme, Renderer> for Rest {
    fn size(&self) -> Size<Length> {
        Size::new(Fill, THIN.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, limits: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(limits.max().width, THIN))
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
        if let Event::Window(window::Event::RedrawRequested(now)) = event
            && self.since.elapsed() < self.time
        {
            let every = if super::motion::is_on() { 33 } else { 500 };
            shell.request_redraw_at(*now + Duration::from_millis(every));
        }
    }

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
        let part = 1.0 - self.since.elapsed().as_secs_f32() / self.time.as_secs_f32().max(0.001);
        let bounds = layout.bounds();
        let bounds = Rectangle { width: bounds.width * part.clamp(0.0, 1.0), ..bounds };
        let border = border::rounded(THIN / 2.0);
        let quad = renderer::Quad { bounds, border, ..renderer::Quad::default() };
        renderer.fill_quad(quad, (self.color)(theme::colors(theme)).scale_alpha(0.8));
    }
}

/// Os primeiros, no alto e no meio. O resto da tela continua valendo cliques. `gone`: os que acabaram
/// de sair.
pub fn view<'a>(toasts: Vec<Toast<'a>>, gone: &[Echo]) -> Option<Element<'a, Message>> {
    if toasts.is_empty() && gone.is_empty() {
        return None;
    }
    let list = toasts.into_iter().take(MOST);
    let list = list.map(|toast| passing(false, unfold(0.0, toast.view())));
    let list = column(list.chain(gone.iter().take(MOST).map(Echo::view))).spacing(8);
    let place = container(list.align_x(Center)).center_x(Fill);
    Some(place.padding(Padding::from([0, 16]).top(TOP)).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_is_what_happened() {
        assert_eq!(parts("Chamada perdida\nBia ligou."), ("Chamada perdida", "Bia ligou."));
        assert_eq!(parts("Convite copiado"), ("Convite copiado", ""));
        assert_eq!(parts("Código copiado."), ("Código copiado", ""));
        assert_eq!(parts("Reconectando…"), ("Reconectando…", ""));
        let long = "O arquivo não abriu. Escolha outro. Ou tente de novo.";
        assert_eq!(parts(long), ("O arquivo não abriu", "Escolha outro. Ou tente de novo."));
        assert_eq!(parts("Sr. Gato está online"), ("Sr. Gato está online", ""));
    }

    /// Reiniciar cabe ao lado. Um texto maior desce o botão, e dois botões ficam sempre embaixo.
    #[test]
    fn a_short_action_stays_beside_the_words() {
        let toast = |words: &str| {
            let toast = Toast::new(|c| c.fresh, words).close(Message::Tick);
            toast.action("Escolher outro", Kind::Secondary, Message::Tick)
        };
        assert!(toast("Atualização pronta\nNekoyobu 0.33.0").fits_beside());
        assert!(!toast("Sem som\nVocê ouve a sala, mas ninguém ouve você.").fits_beside());
        let two = toast("Oi").action("Outro", Kind::Primary, Message::Tick);
        assert!(!two.fits_beside());
    }
}
