//! As partes do perfil. Cada uma tem a sua data, e entre dispositivos vale a mais nova.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_hub::{Likeness, sha256};
use nekoyobu_network::{Mood, clean_name, clean_phrase, open_own};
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

/// Passa a aparecer como em `known`, no que for mais novo, sem trocar as imagens. Devolve se algo mudou.
pub fn catch_up(it: &mut Interface, known: &Known) -> bool {
    let mut is_new = false;
    for part in [NAME, PHRASE, MOOD, GAME, MUSIC] {
        let Some((at, value)) = known.get(part) else { continue };
        if it.looks.get(part).is_some_and(|stamp| stamp.at >= *at) {
            continue;
        }
        wear_words(it, part, value);
        it.looks.insert(part.to_owned(), Stamp { at: *at, is: sha256(value.as_bytes()) });
        is_new = true;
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
