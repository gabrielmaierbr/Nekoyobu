//! As partes do perfil. Cada uma tem a sua data, e entre dispositivos vale a mais nova.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_hub::{Face, Likeness, sha256};
use nekoyobu_network::{Mood, clean_name, clean_phrase, open_own, seal_own};
use nekoyobu_storage::{Interface, Stamp};

use crate::journal::seconds as now;

pub const NAME: &str = "nome";
pub const PHRASE: &str = "frase";
pub const MOOD: &str = "status";
pub const GAME: &str = "jogo";
pub const MUSIC: &str = "musica";
pub const PHOTO: &str = "foto";
pub const BANNER: &str = "banner";
pub const EFFECT: &str = "efeito";

/// Cada parte, de quando é e o valor dela em JSON.
pub type Known = BTreeMap<String, (u64, String)>;

/// O que um servidor tem do meu perfil. Só a minha conta o abre.
pub fn read(seed: &[u8; 32], likeness: &Likeness) -> Option<Known> {
    let open = open_own(seed, &STANDARD.decode(&likeness.sealed).ok()?)?;
    serde_json::from_slice(&open).ok()
}

/// O mesmo, no caminho de volta.
pub fn seal(seed: &[u8; 32], known: &Known, at: u64) -> Option<Likeness> {
    let sealed = seal_own(seed, &serde_json::to_vec(known).ok()?)?;
    Some(Likeness { at, sealed: STANDARD.encode(sealed) })
}

/// Como uma imagem do perfil é contada.
pub fn photo_value(face: Option<&Face>) -> String {
    serde_json::to_string(&face).unwrap_or_default()
}

/// As partes que são só texto, como valem agora.
pub fn words(it: &Interface) -> [(&'static str, String); 5] {
    let json = |value: serde_json::Value| value.to_string();
    [
        (NAME, json(clean_name(&it.nickname).into())),
        (PHRASE, json(clean_phrase(&it.phrase).into())),
        (MOOD, json(serde_json::json!([Mood::from_code(&it.mood).code(), it.mood_until]))),
        (GAME, json(it.show_game.into())),
        (MUSIC, json(it.show_music.into())),
    ]
}

/// Dá a hora de agora ao que mudou. Verdadeiro se algo mudou. O que nunca teve hora é mais velho que
/// qualquer escolha.
pub fn note(it: &mut Interface, now: u64) -> bool {
    let mut is_new = false;
    for (part, value) in words(it) {
        let (is, old) = (sha256(value.as_bytes()), it.looks.get(part));
        if old.is_some_and(|old| old.is == is) {
            continue;
        }
        let at = old.map_or(0, |old| now.max(old.at + 1));
        it.looks.insert(part.to_owned(), Stamp { at, is });
        is_new = true;
    }
    is_new
}

/// O que está aqui vale desde a hora que já tinha: ao abrir, ninguém mudou nada ainda.
pub fn settle(it: &mut Interface) {
    for (part, value) in words(it) {
        it.looks.entry(part.to_owned()).or_default().is = sha256(value.as_bytes());
    }
}

/// Passa a aparecer assim nesta parte, se for mais novo que o daqui e ninguém a estiver mudando agora.
pub fn wear(it: &mut Interface, part: &str, (at, value): (u64, &str)) -> bool {
    let words_of = |it: &Interface| words(it).into_iter().find(|(name, _)| *name == part);
    let Some((name, mine)) = words_of(it) else { return false };
    let is_older = |old: &Stamp| old.at >= at || old.is != sha256(mine.as_bytes());
    if it.looks.get(part).is_some_and(is_older) {
        return false;
    }
    wear_words(it, name, value);
    // Um prazo já vencido ou um nome que não serve não ficam como vieram.
    let is = words_of(it).map(|(_, value)| sha256(value.as_bytes())).unwrap_or_default();
    it.looks.insert(part.to_owned(), Stamp { at, is });
    true
}

/// Passa a aparecer como em `known`, no que for mais novo, sem trocar as imagens. Devolve se algo mudou.
pub fn catch_up(it: &mut Interface, known: &Known) -> bool {
    let mut is_new = false;
    for part in [NAME, PHRASE, MOOD, GAME, MUSIC] {
        is_new |= known.get(part).is_some_and(|(at, value)| wear(it, part, (*at, value)));
    }
    is_new
}

/// Nome, frase, status e o que mostro. As imagens são de quem chama.
pub fn wear_words(it: &mut Interface, part: &str, value: &str) {
    match part {
        NAME => {
            let name = serde_json::from_str::<String>(value).unwrap_or_default();
            let name = clean_name(&name);
            if !name.is_empty() {
                it.nickname = name;
            }
        }
        PHRASE => {
            if let Ok(phrase) = serde_json::from_str::<String>(value) {
                it.phrase = clean_phrase(&phrase);
            }
        }
        MOOD => {
            if let Ok((mood, until)) = serde_json::from_str::<(String, Option<u64>)>(value) {
                let is_over = until.is_some_and(|until| until <= now());
                let mood = if is_over { Mood::Online } else { Mood::from_code(&mood) };
                mood.code().clone_into(&mut it.mood);
                it.mood_until = until.filter(|_| !is_over);
            }
        }
        GAME => it.show_game = serde_json::from_str(value).unwrap_or(it.show_game),
        MUSIC => it.show_music = serde_json::from_str(value).unwrap_or(it.show_music),
        _ => {}
    }
}
