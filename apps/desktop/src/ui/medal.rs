//! As insígnias: no perfil, só os desenhos, com o nome de cada uma ao passar o mouse.
//!
//! Para criar uma:
//! 1. o desenho em `assets/insignias`, em SVG de 24 por 24, só de traço. A cor dele não importa;
//! 2. o nome, em `medals`, nos três idiomas;
//! 3. uma linha em [`BADGES`], com um tipo que nunca foi usado.
//!
//! O resto vem sozinho: aparecer, passar de um programa a outro, e o botão de dar.

use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::svg::{self as vector, Renderer as _};
use iced::advanced::widget::{Tree, Widget};
use iced::mouse::Cursor;
use iced::widget::{column, container, row, svg, text};
use iced::{Center, Color, Element, Length, Rectangle, Renderer, Size, Theme, color};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{Award, Medals, STAFF};

use super::button::button;
use super::icons::Icon;
use super::theme::{self, Kind, Pick};
use super::{fonts, hint};
use crate::app::{MedalMessage, Message};

/// Quantas podem ser dadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// Uma só, de quem tem a chave que as assina.
    Mine,
    /// Numeradas, deste número até este, e o número aparece.
    Numbered(u16, u16),
    /// Quantas quiser, sem número.
    Any,
}

pub struct Badge {
    /// Vai nos bilhetes assinados: nunca muda, nem passa para outra insígnia.
    pub kind: u8,
    art: &'static [u8],
    color: Pick,
    name: fn(&Texts) -> &'static str,
    pub amount: Amount,
}

macro_rules! art {
    ($name:literal) => {
        include_bytes!(concat!("../../../../assets/insignias/", $name, ".svg"))
    };
}

/// Tons mais escuros para o ícone e o nome no tema claro.
fn ink(c: &theme::Colors, dark: Color, light: Color) -> Color {
    if c.is_dark() { dark } else { light }
}

/// Todas, na ordem em que aparecem para quem as dá.
#[rustfmt::skip]
pub const BADGES: &[Badge] = &[
    Badge { kind: 0, art: art!("criador"), color: |c| c.accent, name: |t| t.medals.creator, amount: Amount::Mine },
    Badge { kind: 1, art: art!("primeiros-50"), color: |c| c.warning, name: |t| t.medals.first, amount: Amount::Numbered(1, 50) },
    Badge { kind: 9, art: art!("primeiros-100"), color: |c| ink(c, color!(0x6BCEFF), color!(0x0369A1)), name: |t| t.medals.first_100, amount: Amount::Numbered(51, 100) },
    Badge { kind: 10, art: art!("primeiros-500"), color: |c| ink(c, color!(0xC496FF), color!(0x7E22CE)), name: |t| t.medals.first_500, amount: Amount::Numbered(101, 500) },
    Badge { kind: STAFF, art: art!("staff"), color: |c| ink(c, color!(0x34D399), color!(0x047857)), name: |t| t.medals.staff, amount: Amount::Any },
    Badge { kind: 2, art: art!("beta-tester"), color: |c| ink(c, color!(0xA78BFA), color!(0x6D28D9)), name: |t| t.medals.beta_tester, amount: Amount::Any },
    Badge { kind: 3, art: art!("cacador-de-bugs"), color: |c| ink(c, color!(0xA3E635), color!(0x3F6212)), name: |t| t.medals.bug_hunter, amount: Amount::Any },
    Badge { kind: 4, art: art!("idealizador"), color: |c| ink(c, color!(0xFACC15), color!(0x854D0E)), name: |t| t.medals.ideator, amount: Amount::Any },
    Badge { kind: 5, art: art!("shinobi"), color: |c| ink(c, color!(0x22D3EE), color!(0x0369A1)), name: |t| t.medals.shinobi, amount: Amount::Any },
    Badge { kind: 8, art: art!("kunoichi"), color: |c| ink(c, color!(0xFF69AE), color!(0xBE185D)), name: |t| t.medals.kunoichi, amount: Amount::Any },
    Badge { kind: 6, art: art!("youtuber"), color: |c| ink(c, color!(0xFF565F), color!(0xB91C1C)), name: |t| t.medals.youtuber, amount: Amount::Any },
    Badge { kind: 7, art: art!("streamer"), color: |c| ink(c, color!(0xAC82FF), color!(0x6D28D9)), name: |t| t.medals.streamer, amount: Amount::Any },
];

/// As que se dão sozinhas a quem entra, uma por pessoa. Acabando uma, começa a seguinte, e o número é o de
/// chegada: de 1 a 50, de 51 a 100, e de 101 a 500.
pub const FIRSTS: [u8; 3] = [1, 9, 10];

/// `None` para uma que só existe em versões mais novas.
pub fn badge(kind: u8) -> Option<&'static Badge> {
    BADGES.iter().find(|badge| badge.kind == kind)
}

impl Amount {
    pub const fn most(self) -> usize {
        match self {
            Self::Mine => 1,
            Self::Numbered(from, to) => (to - from) as usize + 1,
            Self::Any => usize::MAX,
        }
    }
}

impl Badge {
    fn icon<'a>(&self) -> svg::Svg<'a, iced::Theme> {
        let art = svg(svg::Handle::from_memory(self.art)).width(14).height(14);
        art.style(theme::icon(self.color))
    }

    /// O nome, e o número quando ele conta.
    pub fn words(&self, t: &Texts, number: u16) -> String {
        let name = (self.name)(t);
        match self.amount {
            Amount::Numbered(..) => (t.medals.numbered)(name, &number.to_string()),
            Amount::Mine | Amount::Any => name.to_owned(),
        }
    }
}

/// No perfil: só os desenhos, juntos. Quem para o mouse em um o vê maior, com o nome.
pub fn tray<'a>(t: &Texts, all: &[Award]) -> Option<Element<'a, Message>> {
    let known = all.iter().filter_map(|award| Some((badge(award.kind)?, award.number)));
    let marks = known.map(|(badge, number)| {
        let name = text(badge.words(t, number)).size(13).font(fonts::SEMIBOLD);
        let near = column![Element::new(Art(badge, NEAR)), name].spacing(6).align_x(Center);
        let near = container(near).padding([2, 4]);
        let mark = container(badge.icon().width(MARK).height(MARK)).padding([5, 4]);
        hint::rich(mark, near, hint::Side::Above)
    });
    let marks: Vec<_> = marks.collect();
    (!marks.is_empty())
        .then(|| container(row(marks).wrap()).padding([0, 4]).style(theme::tray).into())
}

/// O lado de um desenho no perfil, e o dele na prévia.
const MARK: f32 = 18.0;
const NEAR: f32 = 36.0;

/// O desenho com a transparência do texto em volta: some junto com a dica em que está.
struct Art(&'static Badge, f32);

impl Widget<Message, Theme, Renderer> for Art {
    fn size(&self) -> Size<Length> {
        Size::new(self.1.into(), self.1.into())
    }

    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        layout::Node::new(Size::new(self.1, self.1))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: Cursor,
        viewport: &Rectangle,
    ) {
        let color = (self.0.color)(theme::colors(theme));
        let art = vector::Svg::new(svg::Handle::from_memory(self.0.art));
        renderer.draw_svg(art.color(color).opacity(style.text_color.a), layout.bounds(), *viewport);
    }
}

/// As minhas, cada uma acesa se aparece no meu perfil. Um clique muda.
pub fn mine<'a>(t: &Texts, all: &[Award], hidden: &[u8]) -> Option<Element<'a, Message>> {
    let known = all.iter().filter_map(|award| Some((badge(award.kind)?, award.number)));
    let choices = known.map(|(badge, number)| {
        let is_shown = !hidden.contains(&badge.kind);
        let (kind, eye) =
            if is_shown { (Kind::Selected, Icon::Eye) } else { (Kind::Secondary, Icon::EyeOff) };
        let name = text(badge.words(t, number)).size(13).font(fonts::SEMIBOLD);
        let eye = super::icons::icon(eye, 14.0, |c| c.secondary);
        let choice = row![badge.icon(), name.wrapping(text::Wrapping::None), eye].spacing(8);
        let choice = button(container(choice.align_y(Center)).center_y(theme::CONTROL)).kind(kind);
        let show = Message::Medal(MedalMessage::Show(badge.kind, !is_shown));
        choice.padding([0, 12]).on_press(show).into()
    });
    let choices: Vec<_> = choices.collect();
    (!choices.is_empty()).then(|| row(choices).spacing(8).wrap().vertical_spacing(8).into())
}

/// As que se dão a outras pessoas, para escolher uma. Com quantas já foram dadas.
pub fn tiles<'a>(t: &Texts, medals: &Medals, chosen: &Badge) -> Element<'a, Message> {
    let all = BADGES.iter().filter(|badge| badge.amount != Amount::Mine).map(|badge| {
        let count = medals.given(badge.kind);
        let count = match badge.amount {
            Amount::Numbered(..) => format!("{count}/{}", badge.amount.most()),
            _ => count.to_string(),
        };
        let name = text((badge.name)(t)).size(13).font(fonts::SEMIBOLD);
        let count = text(count).size(12).style(theme::tinted(|c| c.secondary));
        let tile = row![badge.icon(), name.wrapping(text::Wrapping::None), count].spacing(8);
        let kind = if badge.kind == chosen.kind { Kind::Selected } else { Kind::Secondary };
        let tile = button(container(tile.align_y(Center)).center_y(theme::CONTROL)).kind(kind);
        let choose = Message::Medal(MedalMessage::Choose(badge.kind));
        tile.padding([0, 14]).on_press(choose).into()
    });
    row(all.collect::<Vec<_>>()).spacing(8).wrap().vertical_spacing(8).into()
}

/// A escolhida na página delas. A primeira, enquanto não se escolheu.
pub fn chosen(kind: u8) -> &'static Badge {
    badge(kind).filter(|badge| badge.amount != Amount::Mine).unwrap_or(&BADGES[1])
}

#[cfg(test)]
mod tests {
    use nekoyobu_i18n::Language;

    use super::*;

    /// Um tipo repetido trocaria a insígnia de quem já tem. E a guia do modelo não pode vir junto.
    #[test]
    fn every_badge_is_ready_to_be_given() {
        for (index, it) in BADGES.iter().enumerate() {
            assert!(BADGES[..index].iter().all(|other| other.kind != it.kind), "{}", it.kind);
            let art = std::str::from_utf8(it.art).unwrap();
            assert!(art.contains(r#"viewBox="0 0 24 24""#) && !art.contains("guia"), "{art}");
            for language in Language::ALL {
                let t = language.texts();
                let name = (it.name)(t);
                assert!(!name.is_empty());
                if it.amount == Amount::Any {
                    assert_eq!(it.words(t, 7), name);
                }
            }
        }
    }
}
