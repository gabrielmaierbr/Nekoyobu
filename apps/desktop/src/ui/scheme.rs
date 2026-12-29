//! As cores que a pessoa escolhe: as quatro do Catppuccin, e as dela, em um arquivo JSON.
//!
//! O arquivo só precisa ter o que muda. O resto vem do tema em `base`:
//!
//! ```json
//! { "name": "Meu tema", "base": "mocha", "colors": { "accent": "#ff389d", "background": "#11111b" } }
//! ```

use iced::Color;
use serde_json::{Map, Value, json};

use super::theme::{Colors, Tone, colors_of};

/// Um arquivo de cores não chega perto disto.
pub const LARGEST: u64 = 64 * 1024;

/// O nome de cada tema dentro do arquivo, e nas preferências.
pub const NAMES: [(Tone, &str); 8] = [
    (Tone::Dark, "dark"),
    (Tone::Light, "light"),
    (Tone::Oled, "oled"),
    (Tone::Contrast, "contrast"),
    (Tone::Latte, "latte"),
    (Tone::Frappe, "frappe"),
    (Tone::Macchiato, "macchiato"),
    (Tone::Mocha, "mocha"),
];

pub fn tone(name: &str) -> Option<Tone> {
    NAMES.iter().find(|(_, it)| *it == name).map(|(tone, _)| *tone)
}

#[derive(Debug, Clone)]
pub struct Scheme {
    pub name: String,
    pub colors: Colors,
}

/// Por que um arquivo não serve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    NotJson,
    /// O que está escrito em um nome não é uma cor, ou não existe.
    Key(String),
}

fn read_color(text: &str) -> Option<Color> {
    let digits = text.trim().strip_prefix('#')?;
    let is_hex = digits.len() == 6 && digits.bytes().all(|it| it.is_ascii_hexdigit());
    let number = u32::from_str_radix(digits, 16).ok().filter(|_| is_hex)?;
    let [_, red, green, blue] = number.to_be_bytes();
    Some(Color::from_rgb8(red, green, blue))
}

fn write_color(color: Color) -> String {
    let [red, green, blue, _] = color.into_rgba8();
    format!("#{red:02x}{green:02x}{blue:02x}")
}

macro_rules! names {
    ($($name:ident),*) => {
        fn place<'a>(colors: &'a mut Colors, name: &str) -> Option<&'a mut Color> {
            match name {
                $(stringify!($name) => Some(&mut colors.$name),)*
                _ => None,
            }
        }

        fn all(colors: &Colors) -> Map<String, Value> {
            let mut all = Map::new();
            $(all.insert(stringify!($name).into(), write_color(colors.$name).into());)*
            all
        }
    };
}

names!(
    background,
    subtle,
    surface,
    elevated,
    hover,
    pressed,
    inset,
    text,
    secondary,
    muted,
    edge,
    strong_edge,
    rail,
    switch_off,
    switch_on,
    accent,
    accent_hover,
    on_accent,
    success,
    warning,
    danger,
    danger_hover,
    on_danger,
    info,
    hushed,
    fresh,
    notice,
    on_notice,
    focus
);

/// # Errors
/// Quando o arquivo não é JSON, ou diz qual nome está errado.
pub fn read(text: &str) -> Result<Scheme, Wrong> {
    let file: Value =
        serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|_| Wrong::NotJson)?;
    let file = file.as_object().ok_or(Wrong::NotJson)?;
    let base = match file.get("base") {
        None => Tone::Dark,
        Some(base) => base.as_str().and_then(tone).ok_or_else(|| Wrong::Key("base".into()))?,
    };
    let mut colors = colors_of(base).clone();
    let changes = file.get("colors").and_then(Value::as_object);
    for (name, value) in changes.ok_or_else(|| Wrong::Key("colors".into()))? {
        let wrong = || Wrong::Key(name.clone());
        if name == "avatars" {
            let all = value.as_array().filter(|it| it.len() == colors.avatars.len());
            for (pair, value) in colors.avatars.iter_mut().zip(all.ok_or_else(wrong)?) {
                let read = |at: usize| value.get(at)?.as_str().and_then(read_color);
                *pair = read(0).zip(read(1)).ok_or_else(wrong)?;
            }
            continue;
        }
        let color = value.as_str().and_then(read_color).ok_or_else(wrong)?;
        *place(&mut colors, name).ok_or_else(wrong)? = color;
    }
    let name = file.get("name").and_then(Value::as_str).unwrap_or_default();
    Ok(Scheme { name: super::widgets::shorten(name.trim(), 24), colors })
}

/// O tema inteiro, pronto para mudar o que quiser.
pub fn write(name: &str, base: Tone, colors: &Colors) -> String {
    let base = NAMES.iter().find(|(it, _)| *it == base).map_or("dark", |(_, name)| name);
    let mut all = all(colors);
    let avatars = colors.avatars.map(|(fill, ink)| json!([write_color(fill), write_color(ink)]));
    all.insert("avatars".into(), Value::from(avatars.to_vec()));
    let file = json!({ "name": name, "base": base, "colors": all });
    serde_json::to_string_pretty(&file).unwrap_or_default()
}

fn contrast(one: Color, other: Color) -> f32 {
    let (one, other) = (one.relative_luminance(), other.relative_luminance());
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// Os textos se leem sobre os fundos. Um tema ruim de ler ainda vale: a pessoa só fica sabendo.
pub fn is_readable(c: &Colors) -> bool {
    let fills = [c.background, c.surface, c.elevated, c.inset];
    let inks = [c.text, c.secondary];
    fills.iter().all(|fill| inks.iter().all(|ink| contrast(*ink, *fill) >= 3.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_is_read_back() {
        for (tone, _) in NAMES {
            let text = write("Meu", tone, colors_of(tone));
            let scheme = read(&text).unwrap();
            // Uma mistura não cai em um número inteiro: vale o que se escreve de cada uma.
            assert_eq!((scheme.name.as_str(), write("Meu", tone, &scheme.colors)), ("Meu", text));
            assert!(is_readable(&scheme.colors));
        }
    }

    #[test]
    fn only_what_changes_is_needed_and_mistakes_are_named() {
        let scheme = read(r##"{"base":"mocha","colors":{"accent":"#FF389D"}}"##).unwrap();
        assert_eq!(scheme.colors.accent, Color::from_rgb8(0xFF, 0x38, 0x9D));
        assert_eq!(scheme.colors.background, colors_of(Tone::Mocha).background);
        let wrong = |text: &str| read(text).unwrap_err();
        assert_eq!(wrong("oi"), Wrong::NotJson);
        assert_eq!(wrong("[]"), Wrong::NotJson);
        assert_eq!(wrong("{}"), Wrong::Key("colors".into()));
        assert_eq!(wrong(r##"{"base":"x","colors":{}}"##), Wrong::Key("base".into()));
        for text in [
            r##"{"colors":{"accent":"rosa"}}"##,
            r##"{"colors":{"accent":"#fff"}}"##,
            r##"{"colors":{"accent":"#+12345"}}"##,
            r##"{"colors":{"accent":7}}"##,
        ] {
            assert_eq!(wrong(text), Wrong::Key("accent".into()));
        }
        assert_eq!(wrong(r##"{"colors":{"acento":"#ffffff"}}"##), Wrong::Key("acento".into()));
        assert_eq!(wrong(r##"{"colors":{"avatars":[]}}"##), Wrong::Key("avatars".into()));
        let same = read(r##"{"colors":{"text":"#0a0a0d"}}"##).unwrap();
        assert!(!is_readable(&same.colors));
    }
}
