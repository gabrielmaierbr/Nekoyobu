//! As peças das telas grandes: o título, os cartões com ícone, a busca e as linhas com um controle.

use std::sync::LazyLock;

use iced::widget::image::{Handle, Image};
use iced::widget::{Text, column, container, row, stack, text};
use iced::{Center, ContentFit, Element, Fill, Padding, Theme};

use super::fonts;
use super::icons::{self, Icon};
use super::theme;
use super::widgets::{caption, input};

/// Dentro de um cartão, e entre um e outro.
pub const INSIDE: f32 = 21.0;
pub const BETWEEN: f32 = 16.0;

/// O nome da tela.
pub fn heading(label: &str) -> Text<'_, Theme> {
    text(label).size(27).font(fonts::BOLD).wrapping(text::Wrapping::None)
}

pub fn sheet<'a, Message: 'a>(
    content: impl Into<Element<'a, Message>>,
) -> iced::widget::Container<'a, Message, Theme> {
    container(content).padding(INSIDE).width(Fill).style(theme::sheet)
}

/// O assunto de um cartão, com o ícone dele.
pub fn head<'a, Message: 'a>(icon: Icon, label: &'a str) -> Element<'a, Message> {
    let label = text(label).size(17).font(fonts::BOLD);
    row![icons::icon(icon, 20.0, |c| c.accent), label].spacing(10).align_y(Center).into()
}

/// O mesmo, com uma linha que o explica.
pub fn head_with<'a, Message: 'a>(
    icon: Icon,
    label: &'a str,
    hint: &'a str,
) -> Element<'a, Message> {
    column![head(icon, label), caption(hint)].spacing(8).into()
}

/// O nome de um grupo, em letras pequenas.
pub fn group<'a, Message: 'a>(label: impl Into<String>) -> Element<'a, Message> {
    let label = text(label.into().to_uppercase()).size(11).font(fonts::BOLD);
    let label = label.wrapping(text::Wrapping::None);
    label.style(theme::tinted(|c| c.muted)).into()
}

/// O mesmo, com quantos há.
pub fn counted<'a, Message: 'a>(label: &str, count: usize) -> Element<'a, Message> {
    group(format!("{label} · {count}"))
}

/// Um campo de busca, com a lupa dentro.
pub fn find<'a, Message: Clone + 'a>(
    hint: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    within(Icon::Search, input(hint, value, on_input).size(13), None)
}

/// O mesmo, na altura das listas e dos botões ao lado.
pub fn seek<'a, Message: Clone + 'a>(
    hint: &str,
    value: &str,
    on_input: impl Fn(String) -> Message + 'a,
) -> Element<'a, Message> {
    let field = input(hint, value, on_input);
    let field = field.padding(Padding::from([super::widgets::FIELD[0], 12.0]).left(38));
    let icon = container(icons::icon(Icon::Search, 16.0, |c| c.secondary));
    stack![field, icon.center_y(Fill).padding(Padding::ZERO.left(13))].into()
}

/// Um campo com um ícone dentro, no começo, e talvez um botão no fim.
pub fn within<'a, Message: Clone + 'a>(
    icon: Icon,
    field: iced::widget::TextInput<'a, Message, Theme>,
    end: Option<Element<'a, Message>>,
) -> Element<'a, Message> {
    let right = if end.is_some() { 44.0 } else { 12.0 };
    let field = field.padding(Padding::from([9.0, right]).left(38));
    let icon = container(icons::icon(icon, 16.0, |c| c.secondary));
    let icon = icon.center_y(Fill).padding(Padding::ZERO.left(13));
    let end = end.map(|end| container(end).align_right(Fill).center_y(Fill).padding([0, 5]));
    stack![field, icon].push(end).into()
}

/// O nome de um grupo com quantos há, que o recolhe.
pub fn folding<'a>(
    label: impl Into<String>,
    is_shut: bool,
    press: crate::app::Message,
) -> super::button::Button<'a, crate::app::Message> {
    let arrow = if is_shut { Icon::Forward } else { Icon::ChevronDown };
    let line = row![container(group(label)).width(Fill), super::button::mark(arrow, 12.0)];
    let head = super::button::button(container(line.align_y(Center)).center_y(Fill));
    let head = head.kind(theme::Kind::Quiet).padding([0, 8]).width(Fill).height(28);
    head.on_press(press)
}

/// Onde ainda não há nada: um ícone, o que é, e uma linha sobre isso.
pub fn nothing<'a, Message: 'a>(
    icon: Icon,
    label: Option<String>,
    words: &'a str,
) -> Element<'a, Message> {
    let mark = container(icons::icon(icon, 34.0, |c| c.accent)).padding(20);
    let mark = mark.style(theme::badge(|c| c.accent));
    let label = label.map(|label| text(label).size(19).font(fonts::BOLD).center());
    let words = super::widgets::quiet(words).center();
    let all = column![mark].push(label).push(words).spacing(12).align_x(Center);
    container(container(all).max_width(420)).padding(24).center(Fill).into()
}

/// Um assunto, o que há sobre ele e o controle à direita.
pub fn entry<'a, Message: 'a>(
    label: &'a str,
    detail: Option<Element<'a, Message>>,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    let words = column![text(label).size(14).font(fonts::SEMIBOLD)].push(detail).spacing(3);
    row![words.width(Fill), control.into()].spacing(14).align_y(Center).into()
}

/// Uma tecla.
pub fn key<'a, Message: 'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    let label = text(label).size(12).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
    container(label).padding([4, 9]).style(theme::key).into()
}

/// Linhas com um traço entre elas.
pub fn ruled<'a>(
    rows: impl IntoIterator<Item = Element<'a, crate::app::Message>>,
    gap: f32,
) -> Element<'a, crate::app::Message> {
    let mut all = column![].spacing(gap);
    for (at, line) in rows.into_iter().enumerate() {
        all = all.push((at > 0).then(super::shell::line)).push(line);
    }
    all.into()
}

/// Duas colunas ou, sem espaço, uma. `parts` diz quanto cada uma ocupa.
pub fn columns<'a, Message: 'a>(
    is_wide: bool,
    parts: (u16, u16),
    [left, right]: [Vec<Element<'a, Message>>; 2],
) -> Element<'a, Message> {
    if !is_wide || right.is_empty() {
        return column(left.into_iter().chain(right)).spacing(BETWEEN).into();
    }
    let side = |cards, part| column(cards).spacing(BETWEEN).width(iced::Length::FillPortion(part));
    row![side(left, parts.0), side(right, parts.1)].spacing(BETWEEN).into()
}

fn open(file: &'static [u8]) -> Handle {
    let Ok(image) = image::load_from_memory(file) else {
        return Handle::from_rgba(1, 1, vec![0, 0, 0, 255]);
    };
    // Até este tamanho ela aparece já no primeiro quadro. Maior, a placa a recebe depois.
    const LONGEST: u32 = 960;
    let image = if image.width().max(image.height()) > LONGEST {
        image.resize(LONGEST, LONGEST, image::imageops::FilterType::Lanczos3)
    } else {
        image
    };
    let image = image.into_rgba8();
    Handle::from_rgba(image.width(), image.height(), image.into_raw())
}

/// A arte da marca, em Sobre.
static NIGHT: LazyLock<Handle> =
    LazyLock::new(|| open(include_bytes!("../../../../assets/art/noite.webp")));
/// Um jogo de mentira, para as amostras.
static GAME: LazyLock<Handle> =
    LazyLock::new(|| open(include_bytes!("../../../../assets/art/jogo.webp")));

fn art<'a, Message: 'a>(handle: &Handle) -> Element<'a, Message> {
    let art = Image::new(handle.clone()).width(Fill).height(Fill);
    art.content_fit(ContentFit::Cover).border_radius(theme::SHEET - 1.0).into()
}

pub fn night<'a, Message: 'a>() -> Element<'a, Message> {
    art(&NIGHT)
}

pub fn game<'a, Message: 'a>() -> Element<'a, Message> {
    art(&GAME)
}

/// A cidade à noite, encostada à direita, com esta altura e no máximo esta largura.
pub fn landscape<'a, Message: 'a>(height: f32, room: f32) -> Element<'a, Message> {
    const WHOLE: (f32, f32) = (700.0, 144.0);
    let file = include_str!("../../../../assets/art/paisagem.svg");
    let shown = (room / height * WHOLE.1).min(WHOLE.0).floor();
    // Sem lugar para toda ela, some o começo, que é quase só escuro. O canto continua redondo.
    let from = WHOLE.0 - shown;
    let file = file.replacen(
        "0 0 700 144\" width=\"700\"",
        &format!("{from} 0 {shown} 144\" width=\"{shown}\""),
        1,
    );
    let corner = format!("M{from} 13a13 13 0 0 1 13-13H687a13 13 0 0 1 13 13V144H{from}z");
    let file = file.replacen("M0 13a13 13 0 0 1 13-13H687a13 13 0 0 1 13 13V144H0z", &corner, 1);
    let art = iced::widget::svg::Handle::from_memory(file.into_bytes());
    let art = iced::widget::Svg::<Theme>::new(art).width(height * shown / WHOLE.1).height(height);
    container(art).align_right(Fill).height(height).clip(true).into()
}
