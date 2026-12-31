//! Os dispositivos que podem usar uma conta: o que está salvo, e o que se mostra aos outros.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_network::{Change, Linked, Pair, PublicKey, Roster, Vault, pack, unpack};
use nekoyobu_storage::{Computer, Links};

use crate::journal::seconds as now;

/// Um segredo salvo em hexadecimal.
pub fn pair(hex: &str) -> Option<Pair> {
    Pair::from_seed(hex.parse::<PublicKey>().ok()?.0)
}

pub fn hex(seed: [u8; 32]) -> String {
    PublicKey(seed).to_string()
}

/// O último pedido de um código novo que se conhece. Ele vai em todo crachá deste dispositivo, até haver
/// outro.
pub fn change_of(links: &Links) -> Option<Change> {
    serde_json::from_str(links.change.as_ref()?).ok()
}

/// O crachá deste dispositivo. `None` se a lista for de outra conta.
pub fn linked(links: &Links, account: PublicKey) -> Option<Arc<Linked>> {
    let roster: Roster = serde_json::from_str(&links.roster).ok()?;
    let device = pair(&links.device).filter(|_| roster.is_from(account))?;
    Some(Arc::new(Linked { device, roster, change: change_of(links) }))
}

fn version(links: &Links) -> u32 {
    serde_json::from_str::<Roster>(&links.roster).map_or(0, |roster| roster.version)
}

/// Este dispositivo com uma chave nova, e mais ninguém. Falta a lista assinada.
fn only(name: &str) -> Option<Links> {
    let device = Pair::random()?;
    let key = device.public().to_string();
    let one = Computer { key, name: name.to_owned(), since: now() };
    Some(Links { device: hex(device.seed()), computers: vec![one], ..Links::default() })
}

fn signed(links: Links, version: u32, keeper: &str, account: &Pair) -> Option<Links> {
    let keeper = pair(keeper)?;
    let keys = links.computers.iter().filter_map(|it| it.key.parse().ok()).collect();
    let roster = Roster::new(account, &keeper, version, keys);
    let roster = roster.is_from(account.public()).then_some(roster)?;
    // Quem a muda tem o código de sempre: não precisa mais de um novo.
    let roster = serde_json::to_string(&roster).ok()?;
    Some(Links { roster, change: None, change_seen: 0, change_ok: 0, next: None, ..links })
}

/// A primeira lista de uma conta, só com este dispositivo.
pub fn first(account: [u8; 32], name: &str) -> Option<Links> {
    let keeper = hex(Pair::random()?.seed());
    signed(only(name)?, 1, &keeper, &Pair::from_seed(account)?)
        .map(|links| Links { keeper: Some(keeper), ..links })
}

/// A lista com mais um dispositivo: a que fica aqui, e a que vai para ele. `None` com o código errado.
pub fn with(links: &Links, account: [u8; 32], name: &str, code: &str) -> Option<(Links, Links)> {
    let keeper = unlock(links, code)?;
    let device = Pair::random()?;
    let mut mine = links.clone();
    let key = device.public().to_string();
    mine.computers.push(Computer { key, name: name.to_owned(), since: now() });
    let mine = signed(mine, version(links) + 1, &keeper, &Pair::from_seed(account)?)?;
    // Trancada, a chave vai junto: com o código, qualquer um deles tira os outros.
    let theirs = Links { device: hex(device.seed()), keeper: None, ..mine.clone() };
    Some((mine, theirs))
}

/// A lista sem este. O que a muda não sai dela.
pub fn without(links: &Links, account: [u8; 32], key: PublicKey, code: &str) -> Option<Links> {
    let here = pair(&links.device)?.public();
    if key == here {
        return None;
    }
    let mut mine = links.clone();
    let keeper = unlock(&mine, code)?;
    let gone = key.to_string();
    mine.computers.retain(|it| it.key != gone);
    signed(mine, version(links) + 1, &keeper, &Pair::from_seed(account)?)
}

/// Só este, e com uma chave nova: quem copiou a dele também fica de fora.
pub fn alone(links: &Links, account: [u8; 32], name: &str, code: &str) -> Option<Links> {
    let keeper = unlock(links, code)?;
    let (keeper_too, locked) = (links.keeper.clone(), links.locked.clone());
    let mine = Links { keeper: keeper_too, locked, vault: links.vault.clone(), ..only(name)? };
    signed(mine, version(links) + 1, &keeper, &Pair::from_seed(account)?)
}

/// Fecha a chave que assina a lista com um código de recuperação novo. Devolve ela fechada, e o código.
pub fn lock(keeper: &str) -> Option<(String, String)> {
    let (sealed, code) = pack(keeper.as_bytes()).ok()?;
    Some((STANDARD.encode(sealed), code))
}

/// A chave, com o código certo. A que nunca foi trancada não precisa dele.
pub fn unlock(links: &Links, code: &str) -> Option<String> {
    links.keeper.clone().or_else(|| {
        let sealed = STANDARD.decode(links.locked.as_ref()?).ok()?;
        String::from_utf8(unpack(&sealed, code)?).ok()
    })
}

/// A pessoa já salvou o código: a chave passa a precisar dele.
pub fn protect(links: Links, locked: String, code: &str) -> Links {
    vaulted(Links { keeper: None, locked: Some(locked), ..links }, code)
}

/// Deste código em diante, a cópia do perfil na internet é feita sozinha.
pub fn vaulted(links: Links, code: &str) -> Links {
    Links { vault: Vault::of(code).map(|it| it.saved()), ..links }
}
