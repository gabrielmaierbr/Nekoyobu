//! As insígnias: um sinal ao lado do nome, e escritas por extenso no perfil.
//!
//! Para criar uma:
//! 1. o desenho em `assets/insignias`, em SVG de 24 por 24, só de traço. A cor dele não importa;
//! 2. o nome, em `medals`, nos três idiomas;
//! 3. uma linha em [`BADGES`], com um tipo que nunca foi usado.
//!
//! O resto vem sozinho: aparecer, passar de um programa a outro, e o botão de dar.

use iced::widget::{container, row, svg, text};
use iced::{Center, Color, Element, color};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{Award, Medals, PublicKey, code};

use super::button::button;
use super::theme::{self, Kind, Pick};
use super::{fonts, hint};
use crate::app::{MedalMessage, Message};

/// Quantas podem ser dadas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Amount {
    /// Uma só, de quem tem a chave que as assina.
    Mine,
    /// Numeradas, e o número aparece.
    Numbered(u16),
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
    if c.background == theme::colors_of(theme::Tone::Light).background { light } else { dark }
}

/// Todas, na ordem em que aparecem para quem as dá.
#[rustfmt::skip]
pub const BADGES: &[Badge] = &[
    Badge { kind: 0, art: art!("criador"), color: |c| c.accent, name: |t| t.medals.creator, amount: Amount::Mine },
    Badge { kind: 1, art: art!("primeiros-50"), color: |c| c.warning, name: |t| t.medals.first, amount: Amount::Numbered(50) },
    Badge { kind: 2, art: art!("beta-tester"), color: |c| ink(c, color!(0xA78BFA), color!(0x6D28D9)), name: |t| t.medals.beta_tester, amount: Amount::Any },
    Badge { kind: 3, art: art!("cacador-de-bugs"), color: |c| ink(c, color!(0xA3E635), color!(0x3F6212)), name: |t| t.medals.bug_hunter, amount: Amount::Any },
    Badge { kind: 4, art: art!("idealizador"), color: |c| ink(c, color!(0xFACC15), color!(0x854D0E)), name: |t| t.medals.ideator, amount: Amount::Any },
    Badge { kind: 5, art: art!("shinobi"), color: |c| ink(c, color!(0x22D3EE), color!(0x0369A1)), name: |t| t.medals.shinobi, amount: Amount::Any },
];

/// `None` para uma que só existe em versões mais novas.
pub fn badge(kind: u8) -> Option<&'static Badge> {
    BADGES.iter().find(|badge| badge.kind == kind)
}

impl Badge {
    fn icon<'a>(&self) -> svg::Svg<'a, iced::Theme> {
        let art = svg(svg::Handle::from_memory(self.art)).width(14).height(14);
        art.style(theme::icon(self.color))
    }

    /// O nome, e o número quando ele conta.
    fn words(&self, t: &Texts, number: u16) -> String {
        let name = (self.name)(t);
        match self.amount {
            Amount::Numbered(_) => (t.medals.numbered)(name, &number.to_string()),
            Amount::Mine | Amount::Any => name.to_owned(),
        }
    }
}

/// Ao lado do nome, em uma lista ou em um cartão. Quem para o mouse lê o que é.
pub fn mark<'a>(
    t: &Texts,
    medals: &Medals,
    key: Option<PublicKey>,
) -> Option<Element<'a, Message>> {
    /// Quantas cabem ao lado de um nome. As outras ficam no perfil.
    const BESIDE: usize = 3;
    let all = medals.of(key?).into_iter();
    let all = all.filter_map(|award| Some((badge(award.kind)?, award.number))).take(BESIDE);
    let all = all
        .map(|(badge, number)| hint::hint(badge.icon(), badge.words(t, number), hint::Side::Above));
    let all: Vec<_> = all.collect();
    (!all.is_empty()).then(|| row(all).spacing(4).align_y(Center).into())
}

/// No perfil, com o nome de cada uma.
pub fn chips<'a>(t: &Texts, all: &[Award]) -> Option<Element<'a, Message>> {
    let known = all.iter().filter_map(|award| Some((badge(award.kind)?, award.number)));
    let chips = known.map(|(badge, number)| {
        let words = text(badge.words(t, number)).size(12).font(fonts::SEMIBOLD);
        let words = words.style(theme::tinted(badge.color));
        let chip = row![badge.icon(), words].spacing(6).align_y(Center);
        container(chip).padding([4, 8]).style(theme::badge(badge.color)).into()
    });
    let chips: Vec<_> = chips.collect();
    (!chips.is_empty()).then(|| row(chips).spacing(6).wrap().vertical_spacing(6).into())
}

/// O que quem as assina pode dar a esta pessoa. As que ela já tem ficam marcadas, e saem com outro
/// clique.
pub fn choices<'a>(t: &Texts, key: PublicKey, has: &[Award], is_me: bool) -> Element<'a, Message> {
    let fits = |badge: &&Badge| is_me || badge.amount != Amount::Mine;
    let choices = BADGES.iter().filter(fits).map(|badge| {
        let given = has.iter().find(|award| award.kind == badge.kind);
        let (kind, message) = match given {
            Some(award) => (Kind::Selected, MedalMessage::Take(code(key), *award)),
            None => (Kind::Secondary, MedalMessage::Give(code(key), badge.kind)),
        };
        let name = text((badge.name)(t)).size(12).font(fonts::SEMIBOLD);
        let name = name.wrapping(text::Wrapping::None);
        let choice = row![badge.icon(), name].spacing(6).align_y(Center);
        let choice = button(container(choice).center_y(theme::CONTROL_SMALL)).kind(kind);
        choice.padding([0, 10]).on_press(Message::Medal(message)).into()
    });
    row(choices.collect::<Vec<_>>()).spacing(6).wrap().vertical_spacing(6).into()
}

/// As que se dão a outras pessoas, para escolher uma. Com quantas já foram dadas.
pub fn tiles<'a>(t: &Texts, medals: &Medals, chosen: &Badge) -> Element<'a, Message> {
    let all = BADGES.iter().filter(|badge| badge.amount != Amount::Mine).map(|badge| {
        let count = medals.given(badge.kind);
        let count = match badge.amount {
            Amount::Numbered(most) => format!("{count}/{most}"),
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
