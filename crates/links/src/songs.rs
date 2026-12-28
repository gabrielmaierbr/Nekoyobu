//! Procura músicas pelo nome no YouTube Music, sem conta.

use std::io::Read;

use serde_json::{Value, json};

use crate::Reader;

const PLACE: &str = "https://music.youtube.com/youtubei/v1/search?prettyPrint=false";
/// Só músicas, sem vídeos, álbuns ou artistas.
const SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
const MOST: u64 = 4 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Song {
    pub id: String,
    pub title: String,
    /// Artista, álbum e duração, como o site os mostra.
    pub about: String,
    /// Quantas vezes já tocou.
    pub plays: u64,
}

impl Reader {
    /// A original vem antes. `None` se o site não respondeu.
    ///
    /// Com o artista na frente do nome, às vezes ele só devolve cópias: pergunta também em outras ordens.
    pub fn songs(&self, words: &str) -> Option<Vec<Song>> {
        let answers: Vec<_> = std::thread::scope(|scope| {
            let ways = ways(words).into_iter();
            let asks: Vec<_> = ways.map(|it| scope.spawn(move || self.ask(&it))).collect();
            asks.into_iter().filter_map(|it| it.join().ok()?).collect()
        });
        let mut all: Vec<Song> = Vec::new();
        let is_heard = !answers.is_empty();
        for song in answers.into_iter().flatten() {
            if all.iter().all(|it| it.id != song.id) {
                all.push(song);
            }
        }
        is_heard.then(|| sorted(all, words))
    }

    fn ask(&self, words: &str) -> Option<Vec<Song>> {
        let client = json!({"clientName": "WEB_REMIX", "clientVersion": "1.20261201.01.00",
            "hl": "pt", "gl": "BR"});
        let body = json!({"context": {"client": client}, "query": words, "params": SONGS});
        let ask = self.agent().post(PLACE).header("Content-Type", "application/json");
        let mut answer = ask.header("Origin", "https://music.youtube.com").send(body.to_string());
        let answer = answer.as_mut().ok()?;
        let mut data = Vec::new();
        answer.body_mut().as_reader().take(MOST).read_to_end(&mut data).ok()?;
        let mut all = Vec::new();
        collect(&serde_json::from_slice(&data).ok()?, &mut all);
        Some(all)
    }
}

/// O pedido como veio, e com a última palavra, ou as duas últimas, na frente.
fn ways(words: &str) -> Vec<String> {
    let all: Vec<_> = words.split_whitespace().collect();
    let turned = |count: usize| {
        let (start, end) = all.split_at(all.len() - count);
        [end, start].concat().join(" ")
    };
    let more = (1..all.len().min(3)).map(turned);
    std::iter::once(words.trim().to_owned()).chain(more).collect()
}

fn collect(value: &Value, all: &mut Vec<Song>) {
    match value {
        Value::Object(map) => match map.get("musicResponsiveListItemRenderer") {
            Some(item) => all.extend(song(item)),
            None => map.values().for_each(|it| collect(it, all)),
        },
        Value::Array(list) => list.iter().for_each(|it| collect(it, all)),
        _ => {}
    }
}

fn song(item: &Value) -> Option<Song> {
    let column = |at: usize| {
        let runs = &item["flexColumns"][at]["musicResponsiveListItemFlexColumnRenderer"]["text"];
        let runs = runs["runs"].as_array()?;
        Some(runs.iter().filter_map(|it| it["text"].as_str()).collect::<String>())
    };
    let id = item["playlistItemData"]["videoId"].as_str()?.to_owned();
    let plays = column(2).map_or(0, |it| count(&it));
    Some(Song { id, title: column(0)?, about: column(1).unwrap_or_default(), plays })
}

/// “Tocou 2,7 mil vezes”, em número.
fn count(text: &str) -> u64 {
    let mut words = text.split_whitespace().skip_while(|it| !it.starts_with(char::is_numeric));
    let number =
        words.next().and_then(|it| it.replace('.', "").replace(',', ".").parse::<f64>().ok());
    let times = match words.next() {
        Some("mil") => 1e3,
        Some("mi") => 1e6,
        Some("bi") => 1e9,
        _ => 1.0,
    };
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "é uma contagem")]
    let count = (number.unwrap_or(0.0) * times) as u64;
    count
}

/// Sem acentos nem maiúsculas.
fn plain(text: &str) -> String {
    let plain = |letter: char| match letter {
        'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ç' => 'c',
        'ñ' => 'n',
        other => other,
    };
    text.to_lowercase().chars().map(plain).collect()
}

/// O que diz que não é a gravação original.
const COPIES: [&str; 24] = [
    "karaoke",
    "cover",
    "covers",
    "tribute",
    "tributo",
    "originally",
    "made famous",
    "in the style",
    "instrumental",
    "playback",
    "lullaby",
    "nightcore",
    "slowed",
    "sped up",
    "speed up",
    "reverb",
    "8 bit",
    "made popular",
    "backing",
    "ringtone",
    "as made",
    "8bit",
    "mashup",
    "remix",
];

/// Só letras e números, com um espaço entre as palavras.
fn words_of(text: &str) -> String {
    let text = plain(text).replace(['\'', '’'], "");
    let text: String = text.chars().map(|it| if it.is_alphanumeric() { it } else { ' ' }).collect();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Um nome sem o que vai entre parênteses, como “(Remasterizado)”.
fn bare(title: &str) -> &str {
    title.split(['(', '[']).next().filter(|it| !it.trim().is_empty()).unwrap_or(title)
}

/// A original na frente: com todas as palavras pedidas, sem ser uma cópia, com o nome igual ao pedido e, das
/// que sobram, a mais tocada. Quem escreve “karaoke” ou “remix” quer mesmo uma dessas.
fn sorted(mut all: Vec<Song>, words: &str) -> Vec<Song> {
    let asked = words_of(words);
    let words: Vec<_> = asked.split(' ').collect();
    let has = |text: &str, it: &str| format!(" {text} ").contains(&format!(" {it} "));
    all.sort_by_key(|song| {
        let whole = words_of(&format!("{} {}", song.title, song.about));
        let missing = words.iter().filter(|it| !has(&whole, it)).count();
        let is_copy = COPIES.iter().any(|it| has(&whole, it) && !has(&asked, it));
        let is_other = !words_of(bare(&song.title)).split(' ').all(|it| words.contains(&it));
        (missing, is_copy, is_other, std::cmp::Reverse(song.plays))
    });
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_original_comes_first() {
        let first = |asked: &str, all: &[(&str, &str, &str)]| {
            let song = |(title, about, plays): &(&str, &str, &str)| Song {
                id: "x".into(),
                title: (*title).into(),
                about: (*about).into(),
                plays: count(plays),
            };
            let found = sorted(all.iter().map(song).collect(), asked);
            format!("{} | {}", found[0].title, found[0].about)
        };
        let whistle = [
            ("Whistle (Flo Rida)", "Future Hitmakers • Whistle", "Tocou 61 mil vezes"),
            ("Whistle Baby", "Jhoodtwin", "Tocou 3 bi vezes"),
            ("Whistle (Karaoke Version)", "Flo Rida Tribute", "Tocou 2 mi vezes"),
            ("Whistle", "Flo Rida • Wild Ones (Deluxe)", "Tocou 1 bi vezes"),
        ];
        assert_eq!(first("whistle FLO rida", &whistle), "Whistle | Flo Rida • Wild Ones (Deluxe)");
        assert!(first("whistle karaoke", &whistle).contains("Karaoke"), "se pedir, vem");
        let lost = [
            ("Tempo Perdido", "Patrick Leão", "Tocou 24 mil vezes"),
            ("Tempo Perdido", "Legião Urbana • Dois (Remasterizado)", "Tocou 203 mi vezes"),
        ];
        assert!(first("tempo perdido", &lost).contains("Legião"));
        assert_eq!(
            ways("flo rida whistle"),
            ["flo rida whistle", "whistle flo rida", "rida whistle flo"]
        );
        assert_eq!(ways("construção"), ["construção"]);
        assert_eq!(count("Tocou 2,7 mil vezes"), 2_700);
        assert_eq!((count("Tocou 890 vezes"), count("")), (890, 0));
    }

    #[test]
    #[ignore = "usa a internet"]
    fn the_site_answers() {
        for (asked, wanted) in [
            ("flo rida whistle", "Flo Rida • Wild Ones"),
            ("guns n roses sweet child", "Guns N' Roses"),
            ("adele hello", "Adele"),
            ("legiao urbana pais e filhos", "Legião Urbana"),
            ("tempo perdido", "Legião Urbana"),
            ("sweet child o mine", "Guns N' Roses"),
            ("someone like you", "Adele"),
            ("evidencias", "Chitãozinho"),
            ("bohemian rhapsody", "Queen"),
            ("smells like teen spirit", "Nirvana"),
        ] {
            let all = Reader::default().songs(asked).unwrap();
            println!("{asked}: {} | {} | {}", all[0].title, all[0].about, all[0].plays);
            assert!(plain(&all[0].about).contains(&plain(wanted)), "{asked}");
        }
    }
}
