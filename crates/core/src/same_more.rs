//! A ordem dos servidores e das salas salvas, o que está silenciado e até quando, o que confirmei poder ver, o nome,
//! a frase, o status e as insígnias acompanham a conta entre os dispositivos dela, pelo mesmo caminho dos amigos:
//! ver [`crate::same_list`].
//!
//! Cada coisa é um nome curto e um texto, com a hora em que mudou. Um nome que esta versão não conhece fica de fora.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use nekoyobu_hub::sha256;
use nekoyobu_network::{Birth, Medals, PublicKey};
use nekoyobu_storage::{Friend, Links, SavedRoom, SavedServer, Settings};

use crate::devices;
use crate::looks;
use crate::same_list::take;
use crate::same_rooms;
use crate::same_servers::{get, put};

/// Nem amigo, nem servidor, nem sala, nem pessoa começa assim: quem não conhece isto para de ler ali.
pub const KIND: u8 = 0x18;
const SERVERS: &str = "s";
const ROOMS: &str = "r";
/// Uma pessoa, pela chave.
const PERSON: char = 'q';
/// Um canal, pelo servidor e o número dele.
const CHANNEL: char = 'c';
const ADULT: char = 'a';
const LOOK: char = 'l';
const MEDAL: char = 'm';
/// Os dispositivos da conta: ver [`crate::devices`].
const DEVICES: &str = "d";
/// O pedido para excluir a conta: ver [`crate::farewell`].
const FAREWELL: &str = "x";
/// Desde quando a conta existe.
const BORN: &str = "b";
/// As mudanças mais novas que vão.
const MOST: usize = 300;
const MOST_VALUE: usize = 3700;
/// Quanto do nome de um servidor ou de uma sala basta para o reconhecer.
const SHORT: usize = 16;

/// Cada coisa, pelo nome, e o que vale nela.
pub type Marks = BTreeMap<String, String>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub at: u64,
    name: String,
    /// Vazio é o que deixou de valer.
    value: String,
}

/// O que veio e só quem chama sabe aplicar.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Came {
    pub is_new: bool,
    pub has_rooms: bool,
    pub has_looks: bool,
    /// A ordem dos servidores mudou: ver [`arranged`].
    pub order: Option<String>,
    /// As insígnias da conta, para conferir e aprender.
    pub medals: Vec<String>,
    /// Os dispositivos dela: ver [`devices::hear`].
    pub devices: Option<String>,
    /// Um pedido para excluir a conta: ver [`crate::farewell::hear`].
    pub farewell: Option<String>,
}

fn short(text: &str) -> &str {
    text.get(..SHORT).unwrap_or(text)
}

fn joined<'a>(all: impl Iterator<Item = &'a str>) -> String {
    let mut all: Vec<_> = all.map(short).collect();
    all.truncate(MOST_VALUE / (SHORT + 1));
    all.join(",")
}

const fn is_order(name: &str) -> bool {
    matches!(name.as_bytes(), b"s" | b"r")
}

/// O que há nas duas está na mesma ordem. Entrar em um ou sair dele não a muda.
fn agrees(one: &str, other: &str) -> bool {
    let within = |all: &str| -> Vec<String> {
        let (all, other) = (all.split(','), if all == one { other } else { one });
        all.filter(|it| other.split(',').any(|its| its == *it)).map(str::to_owned).collect()
    };
    within(one) == within(other)
}

/// O lugar de cada um em `order`. Quem não está nela vai para o fim, na ordem em que estava.
fn place_in(order: &str, id: &str) -> usize {
    order.split(',').position(|it| it == short(id)).unwrap_or(usize::MAX)
}

/// Em que ordem os servidores ficam, cada um pelo lugar que tem agora.
pub fn arranged(servers: &[SavedServer], order: &str) -> Vec<usize> {
    let mut all: Vec<_> = (0..servers.len()).collect();
    all.sort_by_key(|at| place_in(order, &servers[*at].key));
    all
}

/// Como a ordem dos servidores vai ficar, depois que quem chamou os mudar de lugar.
pub fn order_mark(settings: &Settings, order: &str) -> Option<(String, String)> {
    let all =
        arranged(&settings.servers, order).into_iter().map(|at| settings.servers[at].key.as_str());
    let order = joined(all.filter(|key| !key.is_empty()));
    order.contains(',').then(|| (SERVERS.to_owned(), order))
}

/// O que vale aqui agora.
pub fn marks(settings: &Settings, now: u64) -> Marks {
    let mut all = Marks::new();
    let servers = settings.servers.iter().filter(|it| !it.key.is_empty());
    let names: Vec<_> =
        settings.rooms.iter().filter(|it| it.favorite).map(same_rooms::name_of).collect();
    for (name, order) in [
        (SERVERS, joined(servers.clone().map(|it| it.key.as_str()))),
        (ROOMS, joined(names.iter().map(String::as_str))),
    ] {
        // Um só não tem ordem.
        if order.contains(',') {
            all.insert(name.to_owned(), order);
        }
    }
    let lasts = |until: &u64| *until > now;
    let mut add = |name: String, until: u64| {
        if lasts(&until) {
            all.insert(name, until.to_string());
        }
    };
    settings.quiet.iter().for_each(|(key, until)| add(format!("{PERSON}{key}"), *until));
    for friend in settings.friends.iter().filter(|it| !it.key.is_empty()) {
        if let Some(until) = friend.quiet_until {
            add(format!("{PERSON}{}", friend.key), until);
        }
    }
    for saved in servers {
        let id = short(&saved.key);
        saved.quiet.iter().for_each(|(of, until)| add(format!("{CHANNEL}{id}{of}"), *until));
    }
    let servers = settings.servers.iter().filter(|it| !it.key.is_empty());
    let adult =
        servers.flat_map(|it| it.adult.iter().map(|of| format!("{ADULT}{}{of}", short(&it.key))));
    all.extend(adult.map(|name| (name, "1".to_owned())));
    all
}

/// A ordem deste dispositivo é a que vale para os que nunca escolheram nenhuma.
pub fn claim(settings: &mut Settings) {
    for name in [SERVERS, ROOMS] {
        settings.stamps.entry(name.to_owned()).or_insert(1);
    }
}

/// De quem se fala ainda está aqui: sair de um servidor não é deixar de silenciá-lo.
fn is_known(settings: &Settings, name: &str) -> bool {
    let is_there = |id: &str| settings.servers.iter().any(|it| short(&it.key) == id);
    name.strip_prefix([CHANNEL, ADULT]).is_none_or(|rest| rest.get(..SHORT).is_some_and(is_there))
}

/// Anota o que mudou aqui desde `old`. Devolve se algo mudou.
pub fn mark(settings: &mut Settings, old: &Marks, now: u64) -> bool {
    let new = marks(settings, now);
    let mut changed: Vec<_> = new
        .iter()
        .filter(|(name, value)| match old.get(*name) {
            Some(old) if is_order(name) => !agrees(old, value),
            Some(old) => old != *value,
            // A que apareceu com o segundo da lista ainda não é uma escolha.
            None => !is_order(name),
        })
        .map(|(name, _)| name.clone())
        .collect();
    // O prazo que venceu acaba sozinho em todos.
    let has_ended = |name: &str, value: &str| {
        name.starts_with([PERSON, CHANNEL]) && value.parse::<u64>().is_ok_and(|until| until <= now)
    };
    let gone = old.iter().filter(|(name, value)| {
        !new.contains_key(*name)
            && !is_order(name)
            && !has_ended(name, value)
            && is_known(settings, name)
    });
    changed.extend(gone.map(|(name, _)| name.clone()));
    for name in &changed {
        let at = settings.stamps.entry(name.clone()).or_default();
        // No mesmo segundo da mudança que veio de outro, a daqui ainda é a mais nova.
        *at = now.max(*at + 1);
    }
    !changed.is_empty()
}

/// Esquece há quanto tempo mudou o que já não vale nada.
pub fn forget(settings: &mut Settings, now: u64, remember: u64) {
    let here = marks(settings, now);
    settings
        .stamps
        .retain(|name, at| is_order(name) || here.contains_key(name) || *at + remember > now);
}

/// Tudo o que se conta, com o mais novo na frente.
pub fn places(settings: &Settings, now: u64) -> Vec<Place> {
    let here = marks(settings, now);
    let at = |name: &str| settings.stamps.get(name).copied().unwrap_or(0);
    let gone =
        settings.stamps.iter().filter(|(name, _)| !here.contains_key(*name) && !is_order(name));
    let gone = gone.map(|(name, at)| Place { at: *at, name: name.clone(), value: String::new() });
    let looks = looks::words(&settings.interface).into_iter().filter_map(|(part, value)| {
        let stamp = settings.interface.looks.get(part)?;
        // O que a pessoa ainda está escrevendo não tem hora.
        (stamp.is == sha256(value.as_bytes())).then(|| Place {
            at: stamp.at,
            name: format!("{LOOK}{part}"),
            value,
        })
    });
    let mut all: Vec<_> = gone.chain(looks).collect();
    all.extend(here.into_iter().map(|(name, value)| Place { at: at(&name), name, value }));
    all.sort_by_key(|it| Reverse(it.at));
    all.truncate(MOST);
    all
}

/// As insígnias desta conta, com o que prova que valem.
pub fn medals(all: &Medals, me: PublicKey) -> Vec<Place> {
    let texts = all.told_of(me).into_iter().filter_map(|it| serde_json::to_string(&it).ok());
    let texts = texts.filter(|it| it.len() <= MOST_VALUE).enumerate();
    texts.map(|(at, value)| Place { at: 0, name: format!("{MEDAL}{at}"), value }).collect()
}

/// Desde quando a conta existe, com a assinatura. Entre duas, vale a mais velha: por isso a hora dela conta ao contrário.
pub fn born(settings: &Settings) -> Option<Place> {
    let (at, signature) = settings.born.as_ref()?;
    let turned = u64::from(u32::MAX).saturating_sub(at / 1000);
    Some(Place { at: turned, name: BORN.to_owned(), value: format!("{at}:{signature}") })
}

/// Fica com a mais velha. Só vale a desta conta, assinada por um ponto de encontro: `stamps` é a chave deles.
pub fn hear_born(
    settings: &mut Settings,
    (me, stamps): (PublicKey, PublicKey),
    all: &[Place],
) -> bool {
    let mut is_new = false;
    for place in all.iter().filter(|it| it.name == BORN) {
        let Some((at, signature)) = place.value.split_once(':') else { continue };
        let Ok(at) = at.parse::<u64>() else { continue };
        let it = Birth { at, signature: signature.to_owned() };
        if settings.born.as_ref().is_none_or(|old| at < old.0) && it.is_of(me, stamps) {
            settings.born = Some((it.at, it.signature));
            is_new = true;
        }
    }
    is_new
}

/// Os dispositivos dela.
pub fn devices(links: &Links) -> Option<Place> {
    let (at, value) = devices::tell(links)?;
    (value.len() <= MOST_VALUE).then(|| Place { at, name: DEVICES.to_owned(), value })
}

/// O pedido para excluir a conta, ou a desistência dele.
pub fn farewell(links: &Links) -> Option<Place> {
    let (at, value) = crate::farewell::tell(links)?;
    (value.len() <= MOST_VALUE).then(|| Place { at, name: FAREWELL.to_owned(), value })
}

impl Place {
    pub fn says_the_same(&self, other: &Self) -> bool {
        if self.name.starts_with(MEDAL) {
            return other.name.starts_with(MEDAL) && self.value == other.value;
        }
        let is_same = || {
            if self.name == DEVICES {
                // A chave trancada pode ser outra, do mesmo segredo. Basta haver uma.
                const NONE: &str = "\"locked\":null}";
                self.value.ends_with(NONE) == other.value.ends_with(NONE)
            } else if is_order(&self.name) {
                agrees(&self.value, &other.value)
            } else {
                self.value == other.value
            }
        };
        (self.at, &self.name) == (other.at, &other.name) && is_same()
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = vec![KIND];
        out.extend(u32::try_from(self.at).unwrap_or(u32::MAX).to_le_bytes());
        put(&mut out, &self.name);
        out.extend(u16::try_from(self.value.len()).unwrap_or(0).to_le_bytes());
        out.extend(self.value.bytes());
        out
    }

    pub fn read(from: &mut &[u8]) -> Option<Self> {
        if take(from)? != [KIND] {
            return None;
        }
        let (at, name) = (u32::from_le_bytes(take(from)?).into(), get(from)?);
        let len = u16::from_le_bytes(take(from)?);
        let (value, rest) = from.split_at_checked(len.into())?;
        *from = rest;
        Some(Self { at, name, value: std::str::from_utf8(value).ok()?.to_owned() })
    }
}

/// Fica com o mais novo de cada coisa.
pub fn merge(settings: &mut Settings, theirs: &[Place], now: u64) -> Came {
    let mut came = Came::default();
    let mut newest = None;
    let mut here = marks(settings, now);
    for Place { at, name, value } in theirs {
        if name.starts_with(MEDAL) {
            came.medals.push(value.clone());
            continue;
        }
        if name == BORN {
            continue;
        }
        if name == DEVICES {
            came.devices = Some(value.clone());
            continue;
        }
        if name == FAREWELL {
            // Dois dispositivos podem ter deixado um cada: vale o mais novo.
            if newest.is_none_or(|old| *at > old) {
                (newest, came.farewell) = (Some(*at), Some(value.clone()));
            }
            continue;
        }
        if let Some(part) = name.strip_prefix(LOOK) {
            if looks::wear(&mut settings.interface, part, (*at, value)) {
                (came.is_new, came.has_looks) = (true, true);
            }
            continue;
        }
        let stamp = settings.stamps.get(name.as_str()).copied();
        let mine = here.get(name).map_or("", String::as_str);
        // Duas mudanças no mesmo segundo: a mesma ganha em todos.
        let is_newer = *at > stamp.unwrap_or(0)
            || (*at == stamp.unwrap_or(0) && value.as_str() > mine && !value.is_empty());
        if !is_newer || !is_known(settings, name) || !apply(settings, &mut came, name, value, now) {
            continue;
        }
        settings.stamps.insert(name.clone(), *at);
        here.insert(name.clone(), value.clone());
        came.is_new = true;
    }
    came
}

/// Falso se não é algo que esta versão conheça.
fn apply(settings: &mut Settings, came: &mut Came, name: &str, value: &str, now: u64) -> bool {
    if name == SERVERS {
        came.order = Some(value.to_owned());
        return true;
    }
    if name == ROOMS {
        settings.rooms.sort_by_key(|it: &SavedRoom| {
            if it.favorite { (0, place_in(value, &same_rooms::name_of(it))) } else { (1, 0) }
        });
        came.has_rooms = true;
        return true;
    }
    let until = value.parse::<u64>().ok().filter(|until| *until > now);
    let until = until.map(|until| until.min(Friend::FOREVER));
    if let Some(key) = name.strip_prefix(PERSON) {
        if key.parse::<PublicKey>().is_err() {
            return false;
        }
        let friend = settings.friends.iter_mut().find(|it| it.key == key);
        if let Some(friend) = friend {
            friend.quiet_until = until;
            settings.quiet.remove(key);
        } else if let Some(until) = until {
            settings.quiet.insert(key.to_owned(), until);
        } else {
            settings.quiet.remove(key);
        }
        return true;
    }
    let Some((id, of)) = name.get(1..).and_then(|rest| rest.split_at_checked(SHORT)) else {
        return false;
    };
    let saved = settings.servers.iter_mut().find(|it| short(&it.key) == id);
    let Some(saved) = saved.filter(|_| !of.is_empty()) else { return false };
    if name.starts_with(ADULT) {
        saved.adult.retain(|it| it != of);
        if !value.is_empty() {
            saved.adult.push(of.to_owned());
        }
        return true;
    }
    if !name.starts_with(CHANNEL) {
        return false;
    }
    match until {
        Some(until) => _ = saved.quiet.insert(of.to_owned(), until),
        None => _ = saved.quiet.remove(of),
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    fn server(id: u8) -> SavedServer {
        let key = PublicKey([id; 32]).to_string();
        SavedServer { address: format!("casa:{id}"), key, ..SavedServer::default() }
    }

    fn with(all: &[u8]) -> Settings {
        Settings { servers: all.iter().map(|it| server(*it)).collect(), ..Settings::default() }
    }

    /// O que um conta e o outro lê, passando pelo recado.
    fn tell(from: &Settings, to: &mut Settings, now: u64) -> Came {
        let bytes = places(from, now).iter().flat_map(Place::write).collect::<Vec<_>>();
        let mut bytes = bytes.as_slice();
        let read: Vec<_> = std::iter::from_fn(|| Place::read(&mut bytes)).collect();
        assert!(bytes.is_empty() && read == places(from, now));
        let came = merge(to, &read, now);
        if let Some(order) = &came.order {
            let all = arranged(&to.servers, order);
            to.servers = all.into_iter().map(|at| to.servers[at].clone()).collect();
        }
        came
    }

    fn order(settings: &Settings) -> Vec<u8> {
        settings.servers.iter().map(|it| it.key.parse::<PublicKey>().unwrap().0[0]).collect()
    }

    /// Muda algo, e anota.
    fn change(settings: &mut Settings, now: u64, what: impl FnOnce(&mut Settings)) -> bool {
        let old = marks(settings, now);
        what(settings);
        mark(settings, &old, now)
    }

    #[test]
    fn the_order_of_servers_is_the_last_one_chosen() {
        let (mut one, mut other) = (with(&[1, 2, 3]), with(&[3, 1, 2]));
        // O computador manda em quem nunca escolheu.
        claim(&mut one);
        tell(&one, &mut other, NOW);
        assert_eq!(order(&other), [1, 2, 3]);
        assert!(!tell(&other, &mut one, NOW).is_new);
        assert!(change(&mut other, NOW, |it| it.servers.swap(0, 2)));
        tell(&other, &mut one, NOW);
        assert_eq!(order(&one), [3, 2, 1]);
        // Entrar em um, ou sair dele, não é mudar a ordem.
        assert!(!change(&mut one, NOW + 1, |it| it.servers.push(server(4))));
        assert!(!change(&mut one, NOW + 1, |it| drop(it.servers.remove(1))));
        assert_eq!(order(&one), [3, 1, 4]);
        assert!(!tell(&one, &mut other, NOW + 1).is_new);
        assert_eq!(order(&other), [3, 2, 1]);
    }

    #[test]
    fn silences_and_ages_follow_the_account() {
        let friend = PublicKey([9; 32]).to_string();
        let stranger = PublicKey([8; 32]).to_string();
        let (mut one, mut other) = (with(&[1]), with(&[1]));
        for it in [&mut one, &mut other] {
            it.friends.push(Friend { key: friend.clone(), ..Friend::default() });
        }
        assert!(change(&mut one, NOW, |it| {
            it.friends[0].quiet_until = Some(NOW + 60);
            it.quiet.insert(stranger.clone(), Friend::FOREVER);
            it.servers[0].quiet.insert("7".into(), NOW + 60);
            it.servers[0].adult.push("t7".into());
        }));
        assert!(tell(&one, &mut other, NOW).is_new);
        assert_eq!(other.friends[0].quiet_until, Some(NOW + 60));
        assert_eq!(other.quiet.get(&stranger), Some(&Friend::FOREVER));
        assert_eq!(other.servers[0].quiet.get("7"), Some(&(NOW + 60)));
        assert_eq!(other.servers[0].adult, ["t7"]);
        assert!(!tell(&other, &mut one, NOW).is_new, "voltaria sem parar");

        // De volta antes da hora, vale nos dois. Vencido, acaba sozinho e não é notícia.
        assert!(change(&mut other, NOW + 1, |it| it.friends[0].quiet_until = None));
        tell(&other, &mut one, NOW + 1);
        assert_eq!(one.friends[0].quiet_until, None);
        let old = marks(&one, NOW + 1);
        one.servers[0].quiet.clear();
        assert!(!mark(&mut one, &old, NOW + 61));
        // Sair do servidor não desfaz nada.
        assert!(!change(&mut one, NOW + 62, |it| it.servers.clear()));
        tell(&one, &mut other, NOW + 62);
        assert_eq!(other.servers[0].adult, ["t7"]);
    }

    #[test]
    fn saved_rooms_keep_their_order() {
        let room =
            |key: &str, favorite| SavedRoom { key: key.into(), favorite, ..SavedRoom::default() };
        let keys = |it: &Settings| it.rooms.iter().map(|it| it.key.clone()).collect::<Vec<_>>();
        let (mut one, mut other) = (Settings::default(), Settings::default());
        one.rooms = vec![room("a", true), room("b", true), room("c", false)];
        other.rooms = vec![room("b", true), room("a", true), room("c", false)];
        claim(&mut one);
        assert!(tell(&one, &mut other, NOW).has_rooms);
        assert_eq!(keys(&other), ["a", "b", "c"]);
    }

    #[test]
    fn the_name_goes_even_without_a_server() {
        let (mut one, mut other) = (Settings::default(), Settings::default());
        for it in [&mut one, &mut other] {
            it.interface.nickname = "Ana".into();
            looks::note(&mut it.interface, NOW);
        }
        one.interface.nickname = "Ana Lu".into();
        // Ainda escrevendo: não conta.
        assert!(!tell(&one, &mut other, NOW + 5).has_looks);
        looks::note(&mut one.interface, NOW + 5);
        assert!(tell(&one, &mut other, NOW + 5).has_looks);
        assert_eq!(other.interface.nickname, "Ana Lu");
        assert!(!tell(&other, &mut one, NOW + 5).is_new);
        // Quem está mudando o nome agora fica com o que escreve.
        looks::note(&mut one.interface, NOW + 6);
        one.interface.nickname = "Lu".into();
        looks::note(&mut one.interface, NOW + 7);
        other.interface.nickname = "Ana L".into();
        assert!(!tell(&one, &mut other, NOW + 7).has_looks);
        assert_eq!(other.interface.nickname, "Ana L");
    }

    #[test]
    fn the_unknown_is_left_alone() {
        let mut one = with(&[1]);
        let strange = |name: &str| Place { at: NOW, name: name.into(), value: "9".into() };
        let names = ["z", "", "q", "qx", "c", "a1", "cção", "l", "lnada", "a0101010101010101"];
        let before = one.clone();
        assert!(!merge(&mut one, &names.map(strange), NOW).is_new && one == before);
        // Quem não conhece estes para de ler ali.
        let page = strange("z").write();
        assert!(same_rooms::Place::read(&mut page.as_slice()).is_none());
        assert!(crate::same_servers::Place::read(&mut page.as_slice()).is_none());
    }

    /// Um dispositivo vinculado hoje não faz a conta parecer nova.
    #[test]
    fn the_oldest_birth_wins() {
        use nekoyobu_network::Pair;
        let (me, server, other) =
            (Pair::random().unwrap(), Pair::random().unwrap(), Pair::random().unwrap());
        let (key, stamps) = (me.public(), server.public());
        let born = |at: u64, by: &Pair| {
            let words = nekoyobu_deed::birth(at, &nekoyobu_deed::born_of(key));
            Settings { born: Some((at, by.sign(words.as_bytes()))), ..Settings::default() }
        };
        let (mut old, mut new) = (born(1_000_000, &server), born(9_000_000, &server));
        let place = |it: &Settings| vec![super::born(it).unwrap()];
        assert!(place(&old)[0].at > place(&new)[0].at);
        assert!(!hear_born(&mut old, (key, stamps), &place(&new)));
        assert!(hear_born(&mut new, (key, stamps), &place(&old)) && new.born == old.born);
        // Inventada, ou de outra conta, não.
        assert!(!hear_born(&mut old, (key, stamps), &place(&born(5, &other))));
        assert!(!hear_born(&mut old, (other.public(), stamps), &place(&born(5, &server))));
        // E passa pelo recado, sem confundir o resto.
        let bytes = place(&old)[0].write();
        let read = Place::read(&mut bytes.as_slice()).unwrap();
        assert_eq!(read, place(&old)[0]);
        assert!(!merge(&mut Settings::default(), &[read], NOW).is_new);
    }
}
