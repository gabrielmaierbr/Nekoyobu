//! Muda as licenças e as insígnias que já vêm com o programa, em `src/medals.json`.
//!
//! `cargo run -p nekoyobu-protocol --example insignias -- licenca <mestra> <chave pública> <tipos>`
//! diz quais insígnias uma chave pode dar: `todos`, `nenhum` ou números separados por vírgula. Precisa
//! da chave-mestra, que fica fora do computador: ligue o pendrive só para isto.
//!
//! `… --example insignias -- dar <chave> <ID da pessoa> <tipo> <quantas existem>` dá uma
//! insígnia. Com `0`, é de um tipo que só tem uma.

use std::error::Error;
use std::time::{SystemTime, UNIX_EPOCH};

use nekoyobu_protocol::{License, Medals, Mint, PublicKey, Tidings};

const PLACE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/src/medals.json");

fn main() -> Result<(), Box<dyn Error>> {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    let read = |file: &str| -> Result<Mint, Box<dyn Error>> {
        Mint::read(&std::fs::read(file)?).ok_or_else(|| "esta não é uma chave".into())
    };
    let public = |key: &str| key.parse::<PublicKey>().map_err(|()| "chave pública inválida");
    let mut medals = Medals::default();
    let has_changed = match words[..] {
        ["licenca", master, key, kinds] => {
            let kinds = match kinds {
                "todos" => None,
                "nenhum" => Some(Vec::new()),
                some => Some(some.split(',').map(str::parse).collect::<Result<Vec<u8>, _>>()?),
            };
            medals.learn(License::new(&read(master)?, public(key)?, kinds, now).into())
        }
        ["dar", mint, id, kind, "0"] => {
            medals.assign(&read(mint)?, id, kind.parse()?, now)
        }
        ["dar", mint, id, kind, most] => {
            // “50”, ou “51-100”.
            let (from, to) = most.split_once('-').unwrap_or(("1", most));
            let kind = (kind.parse()?, from.parse()?..=to.parse()?);
            medals.give(&read(mint)?, id, kind, now).is_some()
        }
        _ => return Err("uso: insignias licenca <mestra> <chave> <tipos> | dar <chave> <pessoa> <tipo> <quantas>".into()),
    };
    if !has_changed {
        return Err("nada mudou: a chave não pode, ou a pessoa já tem".into());
    }
    let all: Vec<Tidings> = medals.tidings();
    std::fs::write(PLACE, serde_json::to_string_pretty(&Tidings::joined(all))? + "\n")?;
    Ok(())
}
