//! A lista de amigos acompanha a conta entre os computadores dela.
//!
//! Só um deles atende por vez, e o outro pode estar desligado. Então cada mudança fica à espera nos
//! pontos de encontro, em uma sala que só quem tem a chave da conta sabe achar, e lacrada com ela.
//! Vale a mudança mais nova de cada pessoa.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use nekoyobu_network::{PublicKey, clean_name, code, gather_notes, leave_notes, read_code};
use nekoyobu_storage::{Bond, Friend, Gone};

use super::App;
use crate::journal::now;

/// Mudanças seguidas vão juntas.
const SETTLE: Duration = Duration::from_secs(3);
/// Sem internet, ou com a sala ocupada.
const AGAIN: Duration = Duration::from_secs(60);
/// Um recado some de lá em trinta dias. Antes disso, vai de novo.
const FRESH: u64 = 7 * 24 * 60 * 60;
/// Quem saiu da lista é lembrado por mais tempo que os recados que ainda falam dele.
const REMEMBER: u64 = 90 * 24 * 60 * 60;
const MOST_GONE: usize = 100;
/// O que cabe em um recado, já lacrado, com folga.
const PAGE: usize = 3900;
const MOST_PAGES: usize = 6;
const MOST_NAME: usize = 64;

/// O que uma ida ao ponto de encontro trouxe.
enum Back {
    Heard(Option<Vec<Vec<u8>>>),
    Told(bool),
}

#[derive(Default)]
pub struct SameList {
    /// O que cada um era da última vez que olhei. `None` antes da primeira.
    marks: Option<HashMap<String, Bond>>,
    /// Já li o que os outros computadores deixaram.
    is_heard: bool,
    /// Há mudança que eles ainda não têm.
    is_dirty: bool,
    due: Option<Instant>,
    trip: Option<Receiver<Back>>,
}

impl std::fmt::Debug for SameList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SameList").field("is_heard", &self.is_heard).finish_non_exhaustive()
    }
}

impl SameList {
    /// Os outros computadores já têm onde ler tudo daqui.
    #[cfg(test)]
    pub const fn is_told(&self) -> bool {
        self.is_heard && !self.is_dirty && self.trip.is_none()
    }
}

/// O que se sabe de uma pessoa, e desde quando.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Entry {
    code: String,
    at: u64,
    /// `None` é quem saiu da lista.
    is: Option<Is>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Is {
    bond: Bond,
    keys: Option<(PublicKey, Option<PublicKey>)>,
    name: String,
}

const BONDS: [Bond; 4] = [Bond::Friends, Bond::Asked, Bond::Wants, Bond::Refused];
const HAS_KEY: u8 = 0x40;
const HAS_MAILBOX: u8 = 0x80;

impl Entry {
    fn of(friend: &Friend) -> Self {
        let key = friend.key.parse::<PublicKey>().ok();
        let keys = key.map(|key| (key, friend.mailbox.parse().ok()));
        let is = Is { bond: friend.bond, keys, name: short(&friend.name) };
        Self { code: friend.code.clone(), at: friend.changed, is: Some(is) }
    }

    /// O nome muda sozinho a cada encontro: por ele, não vale mandar tudo de novo.
    fn says_the_same(&self, other: &Self) -> bool {
        let what = |it: &Self| it.is.as_ref().map(|is| (is.bond, is.keys));
        self.at == other.at && what(self) == what(other)
    }

    fn write(&self) -> Vec<u8> {
        let kind = self.is.as_ref().map_or(0, |is| {
            let bond = BONDS.iter().position(|bond| *bond == is.bond).unwrap_or(0);
            let keys = match is.keys {
                Some((_, Some(_))) => HAS_KEY | HAS_MAILBOX,
                Some(_) => HAS_KEY,
                None => 0,
            };
            u8::try_from(bond + 1).unwrap_or(1) | keys
        });
        let mut out = vec![kind];
        out.extend(u32::try_from(self.at).unwrap_or(u32::MAX).to_le_bytes());
        match self.is.as_ref().and_then(|is| is.keys) {
            Some((key, mailbox)) => {
                out.extend(key.0);
                out.extend(mailbox.iter().flat_map(|it| it.0));
            }
            // O ID sai da chave. Só vai quando ela não vai.
            None => out.extend(self.code.bytes().filter(|it| *it != b'-')),
        }
        if let Some(is) = &self.is {
            out.push(u8::try_from(is.name.len()).unwrap_or(0));
            out.extend(is.name.bytes());
        }
        out
    }

    fn read(from: &mut &[u8]) -> Option<Self> {
        let [kind] = take(from)?;
        let at = u32::from_le_bytes(take(from)?).into();
        let key = (kind & HAS_KEY != 0).then(|| take(from).map(PublicKey));
        let mailbox = (kind & HAS_MAILBOX != 0).then(|| take(from).map(PublicKey));
        let (key, mailbox) = (lift(key)?, lift(mailbox)?);
        let code = match key {
            Some(key) => code(key),
            None => read_code(std::str::from_utf8(&take::<12>(from)?).ok()?)?,
        };
        let is = match usize::from(kind & !(HAS_KEY | HAS_MAILBOX)) {
            0 => None,
            bond => {
                let bond = *BONDS.get(bond - 1)?;
                let [len] = take(from)?;
                let (name, rest) = from.split_at_checked(len.into())?;
                *from = rest;
                let name = clean_name(std::str::from_utf8(name).ok()?);
                Some(Is { bond, keys: key.map(|key| (key, mailbox)), name })
            }
        };
        Some(Self { code, at, is })
    }
}

fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = from.split_first_chunk::<N>()?;
    *from = rest;
    Some(*head)
}

fn lift<T>(it: Option<Option<T>>) -> Option<Option<T>> {
    it.map_or(Some(None), |it| it.map(Some))
}

fn short(name: &str) -> String {
    let end = (0..=MOST_NAME.min(name.len())).rev().find(|at| name.is_char_boundary(*at));
    name[..end.unwrap_or(0)].to_owned()
}

/// Cada recado: quando foi escrito, e as pessoas que couberam.
fn pages(all: &[Entry], at: u64) -> Vec<Vec<u8>> {
    let head = at.to_le_bytes().to_vec();
    let mut pages = vec![head.clone()];
    for entry in all.iter().map(Entry::write) {
        if pages.last().is_some_and(|page| page.len() + entry.len() > PAGE) {
            pages.push(head.clone());
        }
        if let Some(page) = pages.last_mut() {
            page.extend(entry);
        }
    }
    pages.truncate(MOST_PAGES);
    pages
}

/// Um recado estragado não derruba os outros.
fn read_pages(pages: &[Vec<u8>]) -> (Option<u64>, Vec<Entry>) {
    let (mut oldest, mut all) = (None, Vec::new());
    for page in pages {
        let mut page = page.as_slice();
        let Some(at) = take(&mut page).map(u64::from_le_bytes) else { continue };
        oldest = Some(oldest.map_or(at, |old: u64| old.min(at)));
        while let Some(entry) = Entry::read(&mut page) {
            all.push(entry);
        }
    }
    (oldest, all)
}

impl App {
    /// Anota quando cada um mudou. Chamado antes de salvar.
    pub(super) fn mark_friends(&mut self) {
        let marks = self.settings.friends.iter().map(|it| (it.code.clone(), it.bond)).collect();
        let list = &mut self.computers.list;
        let Some(old) = list.marks.replace(marks) else { return };
        let now = now();
        let mut is_changed = false;
        for friend in &mut self.settings.friends {
            if old.get(&friend.code) != Some(&friend.bond) {
                friend.changed = now;
                is_changed = true;
            }
        }
        let friends = &self.settings.friends;
        let gone = old.keys().filter(|code| friends.iter().all(|it| it.code != **code));
        let gone: Vec<_> = gone.map(|code| Gone { code: code.clone(), at: now }).collect();
        is_changed |= !gone.is_empty();
        if is_changed {
            (list.is_dirty, list.due) = (true, Some(Instant::now() + SETTLE));
            let all = &mut self.settings.gone;
            all.retain(|it| friends.iter().all(|friend| friend.code != it.code));
            all.extend(gone);
            all.retain(|it| it.at + REMEMBER > now);
            all.drain(..all.len().saturating_sub(MOST_GONE));
        }
    }

    fn entries(&self) -> Vec<Entry> {
        let gone = self.settings.gone.iter();
        let gone = gone.map(|it| Entry { code: it.code.clone(), at: it.at, is: None });
        let mut all: Vec<_> = self.settings.friends.iter().map(Entry::of).chain(gone).collect();
        // Se não couber tudo, ficam as mudanças mais novas.
        all.sort_by_key(|it| std::cmp::Reverse(it.at));
        all
    }

    /// Lê o que os outros computadores da conta deixaram, e deixa o que mudou aqui.
    pub(super) fn follow_notes(&mut self) {
        if self.computers.list.marks.is_none() {
            self.mark_friends();
        }
        // Com um computador só, ninguém leria. E quando outro atende, a vez é dele.
        if self.computers.links.is_none() || self.computers.elsewhere || self.computers.is_out() {
            self.computers.list.is_heard = false;
            return;
        }
        let Some(me) = self.identity.clone() else { return };
        let list = &mut self.computers.list;
        if let Some(trip) = &list.trip {
            let Ok(back) = trip.try_recv() else { return };
            list.trip = None;
            match back {
                Back::Heard(Some(pages)) => self.heard_notes(&pages),
                Back::Heard(None) => list.due = Some(Instant::now() + AGAIN),
                Back::Told(true) => {}
                Back::Told(false) => {
                    (list.is_dirty, list.due) = (true, Some(Instant::now() + AGAIN));
                }
            }
            return;
        }
        let is_idle = list.is_heard && !list.is_dirty;
        if is_idle || list.due.is_some_and(|due| due > Instant::now()) {
            return;
        }
        let (sender, trip) = channel();
        list.trip = Some(trip);
        let servers = self.servers.clone();
        // Sem ler antes, uma lista velha daqui não apaga nada, mas gastaria uma ida a mais.
        if list.is_heard {
            list.is_dirty = false;
            let pages = pages(&self.entries(), now());
            std::thread::spawn(move || sender.send(Back::Told(leave_notes(&servers, &me, &pages))));
        } else {
            std::thread::spawn(move || sender.send(Back::Heard(gather_notes(&servers, &me))));
        }
    }

    fn heard_notes(&mut self, notes: &[Vec<u8>]) {
        let (written, theirs) = read_pages(notes);
        let is_new = self.merge_friends(&theirs);
        let mine = self.entries();
        let knows = |it: &Entry| theirs.iter().any(|other| other.says_the_same(it));
        let is_old = written.is_none_or(|at| at + FRESH < now());
        let list = &mut self.computers.list;
        list.is_heard = true;
        if is_old || !mine.iter().all(knows) {
            (list.is_dirty, list.due) = (true, None);
        }
        if is_new {
            self.sync_friends();
            self.persist();
        }
    }

    /// Fica com o mais novo de cada um. Devolve se algo mudou aqui.
    fn merge_friends(&mut self, theirs: &[Entry]) -> bool {
        let mut is_new = false;
        for it in theirs {
            let friends = &mut self.settings.friends;
            let known = friends.iter().position(|friend| friend.code == it.code);
            let gone = self.settings.gone.iter().find(|gone| gone.code == it.code);
            let here = known.map(|at| friends[at].changed).or(gone.map(|gone| gone.at));
            if here.is_some_and(|here| here >= it.at) || self.code.as_ref() == Some(&it.code) {
                continue;
            }
            match &it.is {
                None if known.is_none() => continue,
                None => {
                    friends.retain(|friend| friend.code != it.code);
                    self.settings.gone.push(Gone { code: it.code.clone(), at: it.at });
                    self.circle.delivered.remove(&it.code);
                }
                Some(is) => {
                    let is_blocked =
                        is.keys.is_some_and(|(key, _)| self.blocked.iter().any(|it| it.0 == key));
                    if is_blocked || (known.is_none() && friends.len() >= Friend::MOST) {
                        continue;
                    }
                    let at = known.unwrap_or_else(|| {
                        friends.push(Friend { code: it.code.clone(), ..Friend::default() });
                        friends.len() - 1
                    });
                    let friend = &mut friends[at];
                    (friend.bond, friend.changed) = (is.bond, it.at);
                    if let Some((key, mailbox)) = is.keys {
                        friend.key = key.to_string();
                        friend.mailbox = mailbox.map(|it| it.to_string()).unwrap_or_default();
                    }
                    if friend.name.is_empty() {
                        friend.name.clone_from(&is.name);
                    }
                    self.settings.gone.retain(|gone| gone.code != it.code);
                }
            }
            is_new = true;
        }
        if is_new {
            // Estas mudanças já têm hora: não são minhas.
            let all = self.settings.friends.iter();
            self.computers.list.marks = Some(all.map(|it| (it.code.clone(), it.bond)).collect());
        }
        is_new
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;

    fn friend(seed: u8, bond: Bond, changed: u64) -> Friend {
        let key = PublicKey([seed; 32]);
        Friend {
            code: code(key),
            key: key.to_string(),
            mailbox: PublicKey([seed.wrapping_add(100); 32]).to_string(),
            name: format!("Amigo João {seed}"),
            bond,
            changed,
            ..Friend::default()
        }
    }

    #[test]
    fn what_is_written_is_read_and_garbage_is_not() {
        let mut all: Vec<_> = (0..100).map(|it| friend(it, Bond::Friends, it.into())).collect();
        all[1].bond = Bond::Wants;
        all[2].mailbox = String::new();
        (all[3].key, all[3].mailbox, all[3].bond) = (String::new(), String::new(), Bond::Asked);
        let mut all: Vec<_> = all.iter().map(Entry::of).collect();
        all.push(Entry { code: code(PublicKey([200; 32])), at: 7, is: None });
        let notes = pages(&all, 55);
        assert!(notes.len() > 1 && notes.len() < MOST_PAGES);
        assert!(notes.iter().all(|note| note.len() <= PAGE));
        assert_eq!(read_pages(&notes), (Some(55), all));
        for cut in 0..notes[0].len() {
            read_pages(&[notes[0][..cut].to_vec()]);
        }
        read_pages(&[vec![0xFF; 500], vec![]]);
    }

    #[test]
    fn the_newest_change_of_each_one_wins() {
        let mut here = app("Ana");
        here.settings.friends = vec![
            friend(1, Bond::Friends, 0),
            friend(2, Bond::Asked, 10),
            friend(3, Bond::Friends, 30),
            friend(4, Bond::Friends, 10),
        ];
        here.settings.gone = vec![Gone { code: code(PublicKey([5; 32])), at: 40 }];
        let gone = |seed, at| Entry { code: code(PublicKey([seed; 32])), at, is: None };
        let theirs = [
            Entry::of(&friend(1, Bond::Friends, 0)),
            Entry::of(&friend(2, Bond::Friends, 20)),
            // Saiu lá, e voltou aqui depois.
            gone(3, 20),
            gone(4, 20),
            // Tirei aqui depois de aceitar lá.
            Entry::of(&friend(5, Bond::Friends, 30)),
            Entry::of(&friend(6, Bond::Friends, 0)),
        ];
        assert!(here.merge_friends(&theirs));
        let has: Vec<_> =
            here.settings.friends.iter().map(|it| (&it.name[12..], it.bond)).collect();
        let friends = Bond::Friends;
        assert_eq!(has, [("1", friends), ("2", friends), ("3", friends), ("6", friends)]);
        // De novo, nada muda. E o que mudou por lá não passa por mudança daqui.
        assert!(!here.merge_friends(&theirs));
        here.mark_friends();
        assert!(!here.computers.list.is_dirty);
        here.settings.friends.remove(0);
        here.mark_friends();
        // Quem saiu há muito tempo já foi esquecido.
        let gone: Vec<_> = here.settings.gone.iter().map(|it| it.code.clone()).collect();
        assert!(here.computers.list.is_dirty && gone == [code(PublicKey([1; 32]))]);
    }
}
