//! Quem bloqueei, silenciei ou conferi, e o volume de cada pessoa, acompanham a conta entre os dispositivos dela,
//! pelo mesmo caminho dos amigos: ver [`crate::same_list`].

use nekoyobu_network::{PublicKey, clean_name};
use nekoyobu_storage::{KnownPerson, Settings};

use crate::same_list::take;
use crate::same_servers::{get, put};

/// Nem amigo, nem servidor, nem sala começa assim: quem não conhece isto para de ler ali.
pub const KIND: u8 = 0x10;
const BLOCKED: u8 = 1;
const SILENCED: u8 = 2;
const CHECKED: u8 = 4;
/// As mudanças mais novas que vão. Além disto, os recados não caberiam.
const MOST: usize = 300;

/// O que escolhi sobre uma pessoa, e desde quando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub at: u64,
    key: PublicKey,
    choice: Choice,
    name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    flags: u8,
    volume: u16,
}

/// Quem ninguém mexeu.
const USUAL: Choice = Choice { flags: 0, volume: 100 };

impl Choice {
    fn of(person: &KnownPerson) -> Self {
        let flag = |on: bool, flag: u8| if on { flag } else { 0 };
        let flags = flag(person.blocked, BLOCKED)
            | flag(person.silenced, SILENCED)
            | flag(person.checked, CHECKED);
        Self { flags, volume: person.volume }
    }
}

/// O que valia para cada um da última vez que olhei.
pub type Marks = Vec<(String, Choice)>;

pub fn marks(settings: &Settings) -> Marks {
    settings.people.iter().map(|it| (it.key.clone(), Choice::of(it))).collect()
}

impl Place {
    pub fn says_the_same(&self, other: &Self) -> bool {
        (self.at, self.key) == (other.at, other.key)
    }

    pub fn write(&self) -> Vec<u8> {
        let mut out = vec![KIND, self.choice.flags];
        out.extend(u32::try_from(self.at).unwrap_or(u32::MAX).to_le_bytes());
        out.extend(self.key.0);
        out.extend(self.choice.volume.to_le_bytes());
        put(&mut out, &self.name);
        out
    }

    pub fn read(from: &mut &[u8]) -> Option<Self> {
        let [kind, flags] = take(from)?;
        if kind != KIND || flags & !(BLOCKED | SILENCED | CHECKED) != 0 {
            return None;
        }
        let at = u32::from_le_bytes(take(from)?).into();
        let key = PublicKey(take(from)?);
        let volume = u16::from_le_bytes(take(from)?);
        let name = clean_name(&get(from)?);
        Some(Self { at, key, choice: Choice { flags, volume }, name })
    }
}

/// Todos sobre quem escolhi algo, com a mudança mais nova na frente.
pub fn places(settings: &Settings) -> Vec<Place> {
    let is_chosen = |it: &&KnownPerson| it.changed > 0 || Choice::of(it) != USUAL;
    let place = |it: &KnownPerson| {
        let (choice, name) = (Choice::of(it), it.name.clone());
        Some(Place { at: it.changed, key: it.key.parse().ok()?, choice, name })
    };
    let mut all: Vec<_> = settings.people.iter().filter(is_chosen).filter_map(place).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.at));
    all.truncate(MOST);
    all
}

/// Anota o que mudou aqui desde `old`. Devolve se algo mudou.
pub fn mark(settings: &mut Settings, old: &Marks, now: u64) -> bool {
    let mut is_changed = false;
    for person in &mut settings.people {
        let known = old.iter().find(|(key, _)| *key == person.key);
        if known.map_or(USUAL, |it| it.1) != Choice::of(person) {
            // No mesmo segundo da mudança que veio de outro, a daqui ainda é a mais nova.
            person.changed = now.max(person.changed + 1);
            is_changed = true;
        }
    }
    is_changed
}

/// Fica com o mais novo de cada um. Devolve se algo mudou.
pub fn merge(settings: &mut Settings, theirs: &[Place]) -> bool {
    let mut is_new = false;
    for Place { at, key, choice, name } in theirs {
        let hex = key.to_string();
        let known = settings.people.iter().position(|it| it.key == hex);
        let is_known = known.is_some_and(|index| settings.people[index].changed >= *at);
        if is_known || (known.is_none() && *choice == USUAL) {
            continue;
        }
        let index = known.unwrap_or_else(|| {
            let usual = KnownPerson::default();
            settings.people.push(KnownPerson { key: hex, name: name.clone(), last: *at, ..usual });
            settings.people.len() - 1
        });
        let person = &mut settings.people[index];
        let has = |flag: u8| choice.flags & flag != 0;
        (person.blocked, person.silenced, person.checked) =
            (has(BLOCKED), has(SILENCED), has(CHECKED));
        (person.volume, person.changed) = (choice.volume, *at);
        is_new = true;
    }
    is_new
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(seed: u8) -> KnownPerson {
        KnownPerson {
            key: PublicKey([seed; 32]).to_string(),
            name: format!("Pessoa João {seed}"),
            last: 9,
            ..KnownPerson::default()
        }
    }

    fn bytes(settings: &Settings) -> Vec<u8> {
        places(settings).iter().flat_map(Place::write).collect()
    }

    fn read(mut from: &[u8]) -> Vec<Place> {
        std::iter::from_fn(|| Place::read(&mut from)).collect()
    }

    fn tell(from: &mut Settings, old: &Marks, to: &mut Settings, now: u64) -> bool {
        mark(from, old, now) && merge(to, &read(&bytes(from)))
    }

    /// Bloquear em um, desbloquear no outro, tudo no mesmo segundo: vale o último, e nada fica indo e vindo.
    #[test]
    fn choices_about_people_follow_the_account() {
        let (mut desk, mut phone) = (Settings::default(), Settings::default());
        desk.people = vec![person(1), person(2)];
        // De antes de se contar isto.
        desk.people[1].blocked = true;
        assert!(merge(&mut phone, &places(&desk)));
        assert!(phone.people.len() == 1 && phone.people[0].blocked);
        assert!(!merge(&mut phone, &places(&desk)) && !merge(&mut desk, &places(&phone)));

        for turn in 0..4 {
            let on = turn % 2 == 0;
            let (one, other) = if on { (&mut desk, &mut phone) } else { (&mut phone, &mut desk) };
            let old = marks(one);
            let key = person(1).key;
            let known = one.people.iter_mut().find(|it| it.key == key).unwrap();
            (known.blocked, known.volume) = (on, 150 + turn);
            assert!(tell(one, &old, other, 1000), "{turn}");
            let known = other.people.iter().find(|it| it.key == key).unwrap();
            assert_eq!((known.blocked, known.volume), (on, 150 + turn));
            let here = marks(other);
            assert!(!mark(other, &here, 1000), "a que veio de lá não é uma mudança daqui");
        }
    }

    #[test]
    fn garbage_is_not_read() {
        let mut settings = Settings { people: vec![person(1), person(2)], ..Settings::default() };
        settings.people[0].silenced = true;
        (settings.people[1].checked, settings.people[1].changed) = (true, 7);
        let whole = bytes(&settings);
        assert_eq!(read(&whole), places(&settings));
        assert!(crate::same_servers::Place::read(&mut whole.as_slice()).is_none());
        assert!(crate::same_rooms::Place::read(&mut whole.as_slice()).is_none());
        for cut in 0..whole.len() {
            read(&whole[..cut]);
        }
        read(&[KIND; 200]);
    }
}
