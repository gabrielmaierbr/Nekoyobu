//! As salas da conta, recentes e salvas, acompanham a conta entre os dispositivos dela, pelo mesmo caminho dos
//! amigos: ver [`crate::same_list`].

use nekoyobu_hub::sha256;
use nekoyobu_network::{PublicKey, clean_name};
use nekoyobu_storage::{Gone, SavedRoom, Settings};

use crate::rooms::invite_of;
use crate::same_list::take;
use crate::same_servers::{get, put};

/// Nem amigo nem servidor começa assim: quem não conhece isto para de ler ali.
pub const KIND: u8 = 0x08;
const GONE: u8 = 1;
const FAVORITE: u8 = 2;
const ONLY_OWNER: u8 = 4;
const HAS_OWNER: u8 = 8;
const HAS_PIN: u8 = 16;
const ALL: u8 = GONE | FAVORITE | ONLY_OWNER | HAS_OWNER | HAS_PIN;
/// Uma chave maior que isto não vai: cortada, não abriria nada.
const MOST_KEY: usize = 255;
/// Os apelidos que vão com ela.
const MOST_NAMES: usize = 5;
/// Entrar e sair da mesma sala em seguida não vale contar a todos.
const SOON: u64 = 60 * 60;

/// Diz qual é a sala, sem dizer o convite.
type Id = [u8; 16];

/// O que se sabe de uma sala, e desde quando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub at: u64,
    id: Id,
    /// `None` é uma que saiu da lista.
    room: Option<SavedRoom>,
}

/// Como cada uma era da última vez que olhei.
pub type Marks = Vec<SavedRoom>;

pub fn marks(settings: &Settings) -> Marks {
    settings.rooms.iter().filter(|it| !it.passing).cloned().collect()
}

/// Como a tela chama esta sala, e como se lembra de uma que saiu.
pub fn name_of(room: &SavedRoom) -> String {
    sha256(invite_of(&room.key).unwrap_or(&room.key).as_bytes())[..32].to_owned()
}

fn id_of(name: &str) -> Option<Id> {
    let digit = |at: usize| u8::from_str_radix(name.get(2 * at..2 * at + 2)?, 16).ok();
    let mut id = Id::default();
    for (at, byte) in id.iter_mut().enumerate() {
        *byte = digit(at)?;
    }
    Some(id)
}

/// Uma de antes de se contar isto vale desde a última visita.
fn since(room: &SavedRoom) -> u64 {
    if room.changed == 0 { room.last } else { room.changed }
}

fn says_the_same(one: &SavedRoom, other: &SavedRoom) -> bool {
    let what = |it: &SavedRoom| (it.favorite, it.only_owner);
    one.key == other.key
        && one.name == other.name
        && one.pin == other.pin
        && what(one) == what(other)
}

impl Place {
    fn of(room: &SavedRoom) -> Option<Self> {
        let is_whole =
            room.key.len() <= MOST_KEY && room.pin.as_ref().is_none_or(|it| it.len() <= MOST_KEY);
        let id = id_of(&name_of(room)).filter(|_| is_whole && !room.passing)?;
        Some(Self { at: since(room), id, room: Some(room.clone()) })
    }

    pub fn says_the_same(&self, other: &Self) -> bool {
        (self.at, self.id, self.room.is_some()) == (other.at, other.id, other.room.is_some())
    }

    pub fn write(&self) -> Vec<u8> {
        let at = |at: u64| u32::try_from(at).unwrap_or(u32::MAX).to_le_bytes();
        let Some(room) = &self.room else {
            let mut out = vec![KIND, GONE];
            out.extend(at(self.at));
            out.extend(self.id);
            return out;
        };
        let owner = room.owner.as_ref().and_then(|it| it.parse::<PublicKey>().ok());
        let flag = |on: bool, flag: u8| if on { flag } else { 0 };
        let mut out = vec![
            KIND,
            flag(room.favorite, FAVORITE)
                | flag(room.only_owner, ONLY_OWNER)
                | flag(owner.is_some(), HAS_OWNER)
                | flag(room.pin.is_some(), HAS_PIN),
        ];
        out.extend(at(self.at));
        out.extend(at(room.last));
        put(&mut out, &room.key);
        put(&mut out, &room.name);
        out.extend(owner.iter().flat_map(|it| it.0));
        if let Some(pin) = &room.pin {
            put(&mut out, pin);
        }
        let people = &room.people[..room.people.len().min(MOST_NAMES)];
        out.push(u8::try_from(people.len()).unwrap_or(0));
        people.iter().for_each(|name| put(&mut out, name));
        out
    }

    pub fn read(from: &mut &[u8]) -> Option<Self> {
        let [kind, flags] = take(from)?;
        if kind != KIND || flags & !ALL != 0 {
            return None;
        }
        let has = |flag: u8| flags & flag != 0;
        let at = u32::from_le_bytes(take(from)?).into();
        if has(GONE) {
            return Some(Self { at, id: take(from)?, room: None });
        }
        let last = u32::from_le_bytes(take(from)?).into();
        let (key, name) = (get(from)?, clean_name(&get(from)?));
        let owner = if has(HAS_OWNER) { Some(PublicKey(take(from)?).to_string()) } else { None };
        let pin = if has(HAS_PIN) { Some(get(from)?) } else { None };
        let [count] = take(from)?;
        let people = (0..count).map(|_| Some(clean_name(&get(from)?)));
        let people = people.collect::<Option<Vec<_>>>()?;
        let room = SavedRoom {
            name,
            people: people.into_iter().take(MOST_NAMES).collect(),
            last,
            key,
            favorite: has(FAVORITE),
            owner,
            only_owner: has(ONLY_OWNER),
            pin,
            changed: at,
            ..SavedRoom::default()
        };
        Some(Self { at, id: id_of(&name_of(&room))?, room: Some(room) })
    }
}

/// Todas as da lista, e as que saíram dela, com a mais nova na frente.
pub fn places(settings: &Settings) -> Vec<Place> {
    let gone = settings.left_rooms.iter();
    let gone = gone.filter_map(|it| Some(Place { at: it.at, id: id_of(&it.code)?, room: None }));
    let mut all: Vec<_> = settings.rooms.iter().filter_map(Place::of).chain(gone).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.at));
    all
}

/// Não há lugar para mais uma recente.
fn is_full(settings: &Settings) -> bool {
    settings.rooms.iter().filter(|it| !it.favorite).count() >= SavedRoom::MOST
}

/// Anota o que mudou aqui desde `old`. Devolve se algo mudou.
pub fn mark(settings: &mut Settings, old: &Marks, now: u64) -> bool {
    let mut is_changed = false;
    let old: Vec<_> = old.iter().map(|it| (name_of(it), it)).collect();
    for room in settings.rooms.iter_mut().filter(|it| !it.passing) {
        let name = name_of(room);
        let known = old.iter().find(|(it, _)| *it == name);
        if known.is_none_or(|(_, it)| !says_the_same(it, room) || room.last > it.last + SOON) {
            // No mesmo segundo da mudança que veio de outro, a daqui ainda é a mais nova.
            let left = settings.left_rooms.iter().filter(|it| it.code == name).map(|it| it.at);
            room.changed = now.max(since(room) + 1).max(left.max().unwrap_or(0) + 1);
            is_changed = true;
        }
    }
    let here: Vec<_> = settings.rooms.iter().map(name_of).collect();
    let is_full = is_full(settings);
    for (name, room) in old {
        // A que deu lugar a outra mais nova sai sozinha também nos outros.
        if !here.contains(&name) && (room.favorite || !is_full) {
            settings.left_rooms.push(Gone { code: name, at: now.max(since(room)) + 1 });
            is_changed = true;
        }
    }
    settings.left_rooms.retain(|gone| !here.contains(&gone.code));
    is_changed
}

/// Fica com o mais novo de cada uma. Devolve se algo mudou.
pub fn merge(settings: &mut Settings, theirs: Vec<Place>) -> bool {
    let mut is_new = false;
    for Place { at, id, room } in theirs {
        let is_it = |name: &str| id_of(name) == Some(id);
        let known = settings.rooms.iter().position(|it| is_it(&name_of(it)));
        let left = settings.left_rooms.iter().filter(|it| is_it(&it.code)).map(|it| it.at).max();
        if known.map(|at| since(&settings.rooms[at])).or(left).is_some_and(|here| here >= at) {
            continue;
        }
        match (room, known) {
            (None, None) => continue,
            (None, Some(index)) => {
                let code = name_of(&settings.rooms.remove(index));
                settings.left_rooms.push(Gone { code, at });
            }
            (Some(room), Some(index)) => {
                let mine = &mut settings.rooms[index];
                let mut people = room.people;
                people.extend(
                    mine.people.drain(..).filter(|it| !people.contains(it)).collect::<Vec<_>>(),
                );
                people.truncate(SavedRoom::MOST_PEOPLE);
                let (keys, last) = (std::mem::take(&mut mine.keys), room.last.max(mine.last));
                *mine = SavedRoom { people, keys, last, ..room };
            }
            (Some(room), None) => {
                // Mais velha que todas as daqui, sairia logo em seguida.
                let is_older = |it: &SavedRoom| it.favorite || it.last >= room.last;
                if !room.favorite && is_full(settings) && settings.rooms.iter().all(is_older) {
                    continue;
                }
                settings.left_rooms.retain(|it| !is_it(&it.code));
                settings.rooms.push(room);
            }
        }
        is_new = true;
    }
    if is_new {
        let recent = |it: &SavedRoom| (!it.favorite).then_some(std::cmp::Reverse(it.last));
        settings.rooms.sort_by_key(recent);
        settings.sort_rooms();
    }
    is_new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room(name: &str, last: u64) -> SavedRoom {
        SavedRoom {
            name: name.into(),
            people: vec!["Bia".into(), "Leo".into()],
            last,
            key: format!("NEKO-{name} senha"),
            owner: Some(PublicKey([4; 32]).to_string()),
            pin: Some("sal conta".into()),
            ..SavedRoom::default()
        }
    }

    fn names(settings: &Settings) -> Vec<&str> {
        settings.rooms.iter().map(|it| it.name.as_str()).collect()
    }

    fn bytes(settings: &Settings) -> Vec<u8> {
        places(settings).iter().flat_map(Place::write).collect()
    }

    fn read(mut from: &[u8]) -> Vec<Place> {
        std::iter::from_fn(|| Place::read(&mut from)).collect()
    }

    /// Uma mudança em um chega ao outro.
    fn tell(from: &mut Settings, old: &Marks, to: &mut Settings, now: u64) -> bool {
        mark(from, old, now) && merge(to, read(&bytes(from)))
    }

    #[test]
    fn what_is_written_is_read() {
        let mut settings = Settings { rooms: vec![room("Toca 🐱", 5)], ..Settings::default() };
        settings.rooms[0].favorite = true;
        settings.rooms.push(SavedRoom {
            only_owner: true,
            owner: None,
            pin: None,
            ..room("Outra", 9)
        });
        // De passagem, ou com uma chave que não cabe, não vai.
        settings.rooms.push(SavedRoom { passing: true, ..room("Passagem", 9) });
        settings.rooms.push(SavedRoom { key: "x".repeat(300), ..room("Longa", 9) });
        settings.left_rooms = vec![Gone { code: name_of(&room("Velha", 1)), at: 7 }];
        let (all, whole) = (places(&settings), bytes(&settings));
        assert_eq!(all.iter().map(|it| it.at).collect::<Vec<_>>(), [9, 7, 5]);
        let back = read(&whole);
        assert!(
            back.len() == 3 && back.iter().zip(&all).all(|(one, other)| one.says_the_same(other))
        );
        let came = back[2].room.as_ref().unwrap();
        assert_eq!(*came, SavedRoom { changed: 5, ..settings.rooms[0].clone() });
        // Quem não conhece as salas para de ler ali.
        assert!(crate::same_servers::Place::read(&mut whole.as_slice()).is_none());
        for cut in 0..whole.len() {
            read(&whole[..cut]);
        }
    }

    /// Entrar em uma, salvar, dar outro nome, e tirar da lista: tudo aparece no outro aparelho.
    #[test]
    fn rooms_follow_the_account() {
        let (mut desk, mut phone) = (Settings::default(), Settings::default());
        desk.rooms = vec![room("Toca", 100)];
        phone.rooms = vec![room("Jogos", 200)];
        // Na primeira vez, cada um ganha as que só o outro tem, pela última visita.
        assert!(merge(&mut desk, places(&phone)) && merge(&mut phone, places(&desk)));
        assert_eq!((names(&desk), names(&phone)), (vec!["Jogos", "Toca"], vec!["Jogos", "Toca"]));
        assert!(!merge(&mut desk, places(&phone)));

        let old = marks(&desk);
        desk.rooms[1].favorite = true;
        desk.sort_rooms();
        assert!(tell(&mut desk, &old, &mut phone, 10_000));
        assert!(names(&phone) == ["Toca", "Jogos"] && phone.rooms[0].favorite);
        // Voltar logo à mesma sala não conta nada. Outro dia, conta.
        let old = marks(&phone);
        phone.rooms[1].last += 60;
        assert!(!mark(&mut phone, &old, 10_010));
        let old = marks(&phone);
        phone.rooms[1].last = 90_000;
        assert!(tell(&mut phone, &old, &mut desk, 90_000) && desk.rooms[1].last == 90_000);

        // Salvar e tirar da lista, tudo no mesmo segundo: vale o último.
        for (step, name) in ["Rápida", "Outra"].into_iter().enumerate() {
            let (mut one, mut other) = (desk.clone(), phone.clone());
            for change in 0..4 + step {
                let old = marks(&one);
                match change {
                    0 => one.rooms.insert(0, room(name, 95_000)),
                    1..3 => one.rooms[0].name.push('!'),
                    3 => _ = one.rooms.remove(0),
                    _ => one.rooms.insert(0, room(name, 95_000)),
                }
                assert!(tell(&mut one, &old, &mut other, 95_000), "{name} {change}");
            }
            assert_eq!(other.rooms.len(), 2 + step);
        }

        // Sai no celular. Uma lista velha não a traz de volta, e entrar nela de novo, sim.
        let (old, stale) = (marks(&phone), places(&desk));
        phone.rooms.remove(0);
        assert!(tell(&mut phone, &old, &mut desk, 90_010));
        assert_eq!(names(&desk), ["Jogos"]);
        assert!(!merge(&mut phone, stale) && phone.rooms.len() == 1);
        let here = marks(&desk);
        assert!(!mark(&mut desk, &here, 90_020), "a que veio de lá não é uma mudança daqui");
        desk.rooms.insert(0, room("Toca", 90_030));
        assert!(tell(&mut desk, &here, &mut phone, 90_030));
        assert!(names(&phone) == ["Toca", "Jogos"] && phone.left_rooms.is_empty());
    }

    #[test]
    fn the_oldest_gives_way_without_leaving_the_others() {
        let count = SavedRoom::MOST as u64;
        let rooms = (0..count).rev().map(|at| room(&format!("{at}"), 100 + at)).collect();
        let mut desk = Settings { rooms, ..Settings::default() };
        let old = marks(&desk);
        desk.rooms.insert(0, room("Nova", 9000));
        desk.sort_rooms();
        assert!(mark(&mut desk, &old, 9000) && desk.left_rooms.is_empty());
        // A mais velha, que outro ainda tem, não volta nem conta como novidade.
        let other = Settings { rooms: vec![room("0", 100)], ..Settings::default() };
        assert!(!merge(&mut desk, places(&other)) && desk.rooms.len() == SavedRoom::MOST);
    }
}
