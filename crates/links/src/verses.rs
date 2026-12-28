//! A letra de uma música, com a hora de cada palavra, no serviço público do Better Lyrics. Sem chave, ele só
//! tem as que alguém já procurou. O outro endereço deles, que o Aeri usa, é proibido a outros programas.
//! Regras: <https://betterlyrics.org/terms> e <https://docs.betterlyrics.org>.

use std::io::Read;

use serde::Deserialize;

use crate::Reader;
use crate::reader::escaped;

const PLACE: &str = "https://api.betterlyrics.org/getLyrics";
const MOST: u64 = 2 * 1024 * 1024;
/// Quanto dura uma linha que não diz quando acaba.
const LINE: u64 = 4000;

/// Uma linha, em milésimos desde o começo da música.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Verse {
    pub at: u64,
    pub ends: u64,
    /// Cada pedaço, e quando começa. Uma linha sem hora por palavra é um pedaço só.
    pub pieces: Vec<(u64, String)>,
}

#[derive(Deserialize)]
struct Found {
    ttml: String,
}

impl Reader {
    /// `lasts`: em segundos. `None` se não há. Demora: chame fora da janela.
    pub fn verses(
        &self,
        (title, artist, album): (&str, &str, &str),
        lasts: u64,
    ) -> Option<Vec<Verse>> {
        let [title, artist, album] = [title, artist, album].map(|it| escaped(it.trim()));
        let place = format!("{PLACE}?s={title}&a={artist}&al={album}&d={lasts}");
        let mut answer = self.agent().get(place).header("User-Agent", "Nekoyobu").call().ok()?;
        if answer.status() != 200 {
            return None;
        }
        let mut data = Vec::new();
        answer.body_mut().as_reader().take(MOST).read_to_end(&mut data).ok()?;
        let found: Found = serde_json::from_slice(&data).ok()?;
        Some(timed(&found.ttml)).filter(|all| !all.is_empty())
    }
}

/// Cada `<p>` é uma linha, e cada `<span>` com hora, uma palavra ou um pedaço dela. O espaço entre as palavras
/// fica fora dos `<span>`. O coro ao fundo não entra.
fn timed(ttml: &str) -> Vec<Verse> {
    let mut all = Vec::new();
    let mut line: Option<Verse> = None;
    // De cada `<span>` aberto, se é do coro.
    let mut open: Vec<bool> = Vec::new();
    let mut rest = ttml;
    while let Some(start) = rest.find('<') {
        let (words, after) = rest.split_at(start);
        if let Some(line) = line.as_mut().filter(|_| !open.contains(&true) && !words.is_empty()) {
            let words = plain(words);
            match line.pieces.last_mut() {
                Some((_, last)) => last.push_str(&words),
                None => line.pieces.push((line.at, words)),
            }
        }
        let Some(end) = after.find('>') else { break };
        let (tag, next) = (&after[1..end], &after[end + 1..]);
        let name = tag.split([' ', '\t', '\n', '/']).next().unwrap_or_default();
        let is_empty = tag.ends_with('/');
        match name {
            "p" if !is_empty => {
                line = attribute(tag, "begin").and_then(moment).map(|at| {
                    let ends = attribute(tag, "end").and_then(moment).unwrap_or(at + LINE);
                    Verse { at, ends: ends.max(at), pieces: Vec::new() }
                });
                open.clear();
            }
            "span" if !is_empty => {
                let is_behind = open.contains(&true) || attribute(tag, "ttm:role") == Some("x-bg");
                open.push(is_behind);
                let at = attribute(tag, "begin").and_then(moment);
                if let (Some(line), Some(at)) = (line.as_mut().filter(|_| !is_behind), at) {
                    line.pieces.push((at, String::new()));
                }
            }
            _ if tag.starts_with("/span") => drop(open.pop()),
            _ if tag.starts_with("/p") => {
                let done = line.take().map(tidy).filter(|it| !it.pieces.is_empty());
                all.extend(done);
            }
            _ => {}
        }
        rest = next;
    }
    all.sort_by_key(|it| it.at);
    all
}

/// Sem pedaços vazios nem espaço nas pontas.
fn tidy(mut line: Verse) -> Verse {
    line.pieces.retain(|it| !it.1.is_empty());
    if let Some((_, first)) = line.pieces.first_mut() {
        *first = first.trim_start().to_owned();
    }
    if let Some((_, last)) = line.pieces.last_mut() {
        *last = last.trim_end().to_owned();
    }
    line.pieces.retain(|it| !it.1.is_empty());
    line
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let (_, after) = tag.split_once(&format!(" {name}=\""))?;
    Some(after.split_once('"')?.0)
}

fn plain(text: &str) -> String {
    let marks = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&#39;", "'")];
    let text = marks.iter().fold(text.replace(['\n', '\r', '\t'], " "), |text, (mark, letter)| {
        text.replace(mark, letter)
    });
    text.replace("&amp;", "&")
}

/// `00:01:30.500`, `1:30.5` ou `90.5`, em milésimos.
fn moment(text: &str) -> Option<u64> {
    let mut whole = 0;
    let mut parts = text.trim_end_matches('s').split(':').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_some() {
            whole = (whole + part.parse::<u64>().ok()?) * 60;
            continue;
        }
        let (seconds, rest) = part.split_once('.').unwrap_or((part, "0"));
        let rest: String = rest.chars().chain("00".chars()).take(3).collect();
        let time = (whole + seconds.parse::<u64>().ok()?).checked_mul(1000)?;
        return time.checked_add(rest.parse().ok()?);
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_word_has_its_moment() {
        let ttml = r#"<tt><head><metadata><x>nada</x></metadata></head><body><div>
            <p begin="00:00:01.5" end="3.25"><span begin="1.5" end="2">pri</span><span begin="2" end="2.5">meira</span> <span begin="2.5" end="3">li&amp;nha</span><span ttm:role="x-bg"><span begin="2.6">(coro)</span></span></p>
            <p begin="1:16.656" end="1:20.000">sem hora por &apos;palavra&apos;</p><p begin="9.0" end="10"></p></div></body></tt>"#;
        let piece = |at, words: &str| (at, words.to_owned());
        assert_eq!(
            timed(ttml),
            [
                Verse {
                    at: 1500,
                    ends: 3250,
                    pieces: vec![piece(1500, "pri"), piece(2000, "meira "), piece(2500, "li&nha")],
                },
                Verse {
                    at: 76_656,
                    ends: 80_000,
                    pieces: vec![piece(76_656, "sem hora por 'palavra'")],
                },
            ]
        );
        assert!(timed("<p begin=\"x\">a</p><p").is_empty() && timed("").is_empty());
    }

    #[test]
    #[ignore = "pergunta ao Better Lyrics"]
    fn the_site_has_lyrics() {
        let song = ("Never Gonna Give You Up", "Rick Astley", "Whenever You Need Somebody");
        let all = Reader::default().verses(song, 213).unwrap();
        assert!(all.len() > 20 && all.is_sorted_by_key(|it| it.at));
        assert!(all.iter().any(|it| it.pieces.len() > 3));
        assert!(Reader::default().verses(("não existe 8271", "ninguém", ""), 100).is_none());
    }
}
