//! Os dispositivos que podem usar uma conta: o que está salvo, e o que se mostra aos outros.

use std::sync::Arc;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use nekoyobu_network::{Change, Linked, Pair, PublicKey, Roster, Vault, clean_name, pack, unpack};
use nekoyobu_storage::{Computer, Links};
use serde::{Deserialize, Serialize};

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
    let (vault, farewell) = (links.vault.clone(), links.farewell.clone());
    let mine = Links { keeper: keeper_too, locked, vault, farewell, ..only(name)? };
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

/// Quanto um dispositivo vinculado espera até poder vincular e tirar outros. Um roubado, ou vinculado por
/// engano, é notado antes disso.
pub const TRUST: u64 = 14 * 24 * 60 * 60;

/// Desde quando este dispositivo pode mudar a lista, em segundos desde 1970: o que a começou, desde sempre; os
/// outros, depois de [`TRUST`]. `None` se a chave que a assina não está aqui.
pub fn manages_from(links: &Links) -> Option<u64> {
    if links.keeper.is_some() {
        return Some(0);
    }
    links.locked.as_ref()?;
    let here = pair(&links.device)?.public().to_string();
    let at = links.computers.iter().position(|it| it.key == here)?;
    Some(if at == 0 { 0 } else { links.computers[at].since.saturating_add(TRUST) })
}

pub fn manages(links: &Links, now: u64) -> bool {
    manages_from(links).is_some_and(|from| from <= now)
}

/// A lista, como os dispositivos da conta a contam um ao outro. Vai fechada, só para eles.
#[derive(Serialize, Deserialize)]
struct Told {
    roster: Roster,
    /// Na ordem dela.
    names: Vec<(String, u64)>,
    /// A chave que a assina, trancada pelo código de recuperação.
    locked: Option<String>,
}

/// A versão dela, e o texto que a leva.
pub fn tell(links: &Links) -> Option<(u64, String)> {
    let roster: Roster = serde_json::from_str(&links.roster).ok()?;
    let version = roster.version.into();
    let names = links.computers.iter().map(|it| (it.name.clone(), it.since)).collect();
    let told = Told { roster, names, locked: links.locked.clone() };
    Some((version, serde_json::to_string(&told).ok()?))
}

/// O que outro dispositivo contou da lista.
#[derive(Debug, PartialEq, Eq)]
pub enum Heard {
    /// Ela mudou, ou agora tenho a chave dela.
    New(Box<Links>),
    /// Este dispositivo saiu dela.
    Out(Box<Roster>),
}

/// `None` se não há novidade, ou se não foi a conta que a assinou.
pub fn hear(links: &Links, account: PublicKey, words: &str) -> Option<Heard> {
    let Told { roster, names, locked } = serde_json::from_str(words).ok()?;
    let old: Roster = serde_json::from_str(&links.roster).ok()?;
    if !roster.is_from(account) || names.len() != roster.devices.len() {
        return None;
    }
    let mut new = links.clone();
    let has_changed = roster.replaces(&old) || (roster != old && roster.follows(&old, now()));
    if has_changed {
        if !roster.devices.contains(&pair(&links.device)?.public()) {
            return Some(Heard::Out(Box::new(roster)));
        }
        let one = |(key, (name, since)): (&PublicKey, (String, u64))| Computer {
            key: key.to_string(),
            name: clean_name(&name),
            since,
        };
        new.computers = roster.devices.iter().zip(names).map(one).collect();
        new.roster = serde_json::to_string(&roster).ok()?;
        if roster.keeper != old.keeper {
            // A que havia aqui não assina mais nada.
            (new.keeper, new.locked) = (None, None);
        }
    }
    let is_same_keeper = has_changed || roster.keeper == old.keeper;
    // Uma que já está aqui não é trocada: quem saiu da lista ainda poderia mandar uma falsa.
    if new.keeper.is_none() && new.locked.is_none() && is_same_keeper {
        new.locked = locked;
    }
    (new != *links).then(|| Heard::New(Box::new(new)))
}

#[cfg(test)]
mod tests {
    use super::*;

    const ACCOUNT: [u8; 32] = [3; 32];

    fn me() -> PublicKey {
        Pair::from_seed(ACCOUNT).unwrap().public()
    }

    /// O primeiro, com o código já salvo.
    fn start() -> (Links, String) {
        let links = first(ACCOUNT, "Computador").unwrap();
        let (locked, code) = lock(links.keeper.as_ref().unwrap()).unwrap();
        (protect(links, locked, &code), code)
    }

    fn told(from: &Links, to: &Links) -> Option<Heard> {
        hear(to, me(), &tell(from).unwrap().1)
    }

    fn renewed(from: &Links, to: &Links) -> Links {
        match told(from, to) {
            Some(Heard::New(links)) => *links,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_device_may_manage_after_two_weeks() {
        let (desk, code) = start();
        let (desk, phone) = with(&desk, ACCOUNT, "Celular", &code).unwrap();
        let now = now();
        assert!(manages(&desk, now) && !manages(&phone, now + TRUST - 60));
        assert!(manages(&phone, now + TRUST + 60));
        // Sem código de recuperação, a chave só está no primeiro.
        let bare = first(ACCOUNT, "Computador").unwrap();
        let (_, other) = with(&bare, ACCOUNT, "Celular", "").unwrap();
        assert!(manages(&bare, 0) && manages_from(&other).is_none());
    }

    #[test]
    fn what_one_changes_is_known_by_the_others() {
        let (desk, code) = start();
        let (desk, phone) = with(&desk, ACCOUNT, "Celular", &code).unwrap();
        assert!(told(&desk, &phone).is_none());
        // Pelo celular, entra um terceiro. O computador fica sabendo, e continua dali.
        let (phone, tablet) = with(&phone, ACCOUNT, "Tablet", &code).unwrap();
        let desk = renewed(&phone, &desk);
        assert_eq!(desk.computers, phone.computers);
        assert!(told(&desk, &phone).is_none() && told(&phone, &desk).is_none());
        let gone = pair(&tablet.device).unwrap().public();
        let desk = without(&desk, ACCOUNT, gone, &code).unwrap();
        assert!(matches!(told(&desk, &tablet), Some(Heard::Out(_))));
        assert_eq!(renewed(&desk, &phone).computers.len(), 2);
        // O que saiu não traz de volta a lista antiga.
        assert!(told(&tablet, &desk).is_none());
        // Nem uma de outra conta.
        let other = first([4; 32], "Outro").unwrap();
        assert!(told(&other, &desk).is_none());
    }

    #[test]
    fn the_key_comes_when_the_code_is_made() {
        let bare = first(ACCOUNT, "Computador").unwrap();
        let (desk, phone) = with(&bare, ACCOUNT, "Celular", "").unwrap();
        let (locked, code) = lock(desk.keeper.as_ref().unwrap()).unwrap();
        let desk = protect(desk, locked, &code);
        let phone = renewed(&desk, &phone);
        assert!(unlock(&phone, &code).is_some() && unlock(&phone, "AAAA").is_none());
        // A que já está aqui não é trocada por outra.
        let fake = Links { locked: Some("falsa".into()), ..desk };
        assert!(told(&fake, &phone).is_none());
    }
}
