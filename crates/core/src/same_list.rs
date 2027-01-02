//! A lista de amigos acompanha a conta entre os dispositivos dela. Os servidores, as salas, o que
//! escolhi sobre cada pessoa e o resto vão junto: ver [`crate::same_servers`], [`crate::same_rooms`],
//! [`crate::same_people`] e [`crate::same_more`].
//!
//! Só um deles atende por vez, e o outro pode estar desligado. Então cada mudança fica à espera nos
//! pontos de encontro, em uma sala que só quem tem a chave da conta sabe achar, e lacrada com ela.
//! Vale a mudança mais nova de cada pessoa.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use nekoyobu_network::{
    Identity, Medals, PublicKey, STAMP_KEY, clean_name, code, gather_notes, leave_notes, read_code,
};
use nekoyobu_storage::{Bond, Friend, Gone, Links, Settings};

use crate::journal::seconds as now;
use crate::same_servers::{self, Place};
use crate::{looks, same_more, same_people, same_rooms};

/// Mudanças seguidas vão juntas.
const SETTLE: Duration = Duration::from_secs(3);
/// Sem internet, ou com a sala ocupada por outro dispositivo, que logo a deixa.
const AGAIN: [u64; 3] = [4, 15, 60];
/// Um recado some de lá em trinta dias. Antes disso, vai de novo.
const FRESH: u64 = 7 * 24 * 60 * 60;
/// Quem saiu da lista é lembrado por mais tempo que os recados que ainda falam dele.
const REMEMBER: u64 = 90 * 24 * 60 * 60;
const MOST_GONE: usize = 100;
/// O que cabe em um recado, já lacrado, com folga.
const PAGE: usize = 3900;
const MOST_PAGES: usize = 6;
const MOST_NAME: usize = 64;

/// As versões até a 0.33.0 anotavam em milésimos, e o que não cabia no recado virava o maior número.
fn whole(at: u64) -> u64 {
    if at > 100_000_000_000 { at / 1000 } else { at }
}

/// O que uma ida ao ponto de encontro trouxe.
enum Back {
    Heard(Option<Vec<Vec<u8>>>),
    Told(bool),
}

#[derive(Default)]
pub struct SameList {
    /// O que cada um era da última vez que olhei. `None` antes da primeira.
    marks: Option<HashMap<String, (Bond, u64)>>,
    servers: same_servers::Marks,
    rooms: same_rooms::Marks,
    people: same_people::Marks,
    more: same_more::Marks,
    /// De quando é cada parte do perfil.
    looks: Vec<(String, u64)>,
    /// Já li o que os outros computadores deixaram.
    is_heard: bool,
    /// Há mudança que eles ainda não têm.
    is_dirty: bool,
    /// Os que estão abertos agora ainda não sabem.
    is_untold: bool,
    due: Option<Instant>,
    /// Quantas idas seguidas não deram certo.
    misses: usize,
    trip: Option<Receiver<Back>>,
}

impl std::fmt::Debug for SameList {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SameList").field("is_heard", &self.is_heard).finish_non_exhaustive()
    }
}

impl SameList {
    /// Os outros computadores já têm onde ler tudo daqui.
    #[must_use]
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
        // De uma versão que não dizia quando: só é mais novo que o que nunca mudou.
        let at = match u32::from_le_bytes(take(from)?) {
            u32::MAX => 1,
            at => at.into(),
        };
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

pub(crate) fn take<const N: usize>(from: &mut &[u8]) -> Option<[u8; N]> {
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

/// Os recados com tudo o que há na lista: primeiro os amigos, e os servidores e as salas em outros. Uma versão que não os
/// conhece lê os dela inteiros.
fn all_pages(settings: &Settings, account: &Account<'_>) -> Vec<Vec<u8>> {
    let friends = pages(entries(settings).iter().map(Entry::write), now());
    let more = |all: Vec<Vec<u8>>| {
        if all.is_empty() { Vec::new() } else { pages(all.into_iter(), now()) }
    };
    let servers = more(same_servers::places(settings).iter().map(Place::write).collect());
    let rooms = same_rooms::places(settings);
    let rooms = more(rooms.iter().map(same_rooms::Place::write).collect());
    let people = same_people::places(settings);
    let people = more(people.iter().map(same_people::Place::write).collect());
    let rest = more_places(settings, account);
    let rest = more(rest.iter().map(same_more::Place::write).collect());
    [friends, servers, rooms, people, rest].concat()
}

/// Só o pedido para excluir a conta, para quando o resto sai dos pontos de encontro.
pub fn farewell_page(links: &Links) -> Option<Vec<u8>> {
    pages(same_more::farewell(links).iter().map(same_more::Place::write), now()).pop()
}

fn hear_born(settings: &mut Settings, account: &Account<'_>, theirs: &Heard) -> bool {
    let stamps = STAMP_KEY.parse().ok();
    let me = account.me.key();
    stamps.is_some_and(|stamps| same_more::hear_born(settings, (me, stamps), &theirs.more))
}

fn more_places(settings: &Settings, account: &Account<'_>) -> Vec<same_more::Place> {
    let mut all = same_more::medals(account.medals, account.me.key());
    all.extend(account.links.and_then(same_more::devices));
    all.extend(account.links.and_then(same_more::farewell));
    all.extend(same_more::born(settings));
    all.extend(same_more::places(settings, now()));
    all
}

/// Cada recado: quando foi escrito, e o que coube.
fn pages(all: impl Iterator<Item = Vec<u8>>, at: u64) -> Vec<Vec<u8>> {
    let head = at.to_le_bytes().to_vec();
    let mut pages = vec![head.clone()];
    for entry in all {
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

/// O que os recados diziam.
#[derive(Default)]
struct Heard {
    /// Quando o mais velho deles foi escrito.
    oldest: Option<u64>,
    friends: Vec<Entry>,
    servers: Vec<Place>,
    rooms: Vec<same_rooms::Place>,
    people: Vec<same_people::Place>,
    more: Vec<same_more::Place>,
}

/// Um recado estragado não derruba os outros.
fn read_pages(pages: &[Vec<u8>]) -> Heard {
    let mut heard = Heard::default();
    for page in pages {
        let mut page = page.as_slice();
        let Some(at) = take(&mut page).map(|it| whole(u64::from_le_bytes(it))) else { continue };
        heard.oldest = Some(heard.oldest.map_or(at, |old: u64| old.min(at)));
        if page.first().is_some_and(|kind| kind & same_servers::KIND != 0) {
            heard.servers.extend(std::iter::from_fn(|| Place::read(&mut page)));
            continue;
        }
        if page.first() == Some(&same_rooms::KIND) {
            heard.rooms.extend(std::iter::from_fn(|| same_rooms::Place::read(&mut page)));
            continue;
        }
        if page.first() == Some(&same_people::KIND) {
            heard.people.extend(std::iter::from_fn(|| same_people::Place::read(&mut page)));
            continue;
        }
        if page.first() == Some(&same_more::KIND) {
            heard.more.extend(std::iter::from_fn(|| same_more::Place::read(&mut page)));
            continue;
        }
        while let Some(entry) = Entry::read(&mut page) {
            heard.friends.push(entry);
        }
    }
    heard
}

/// O que é preciso saber da conta para seguir a lista.
pub struct Account<'a> {
    pub me: &'a Arc<Identity>,
    pub blocked: &'a [(PublicKey, String)],
    pub servers: &'a [String],
    pub medals: &'a Medals,
    /// Os dispositivos dela, como este os conhece.
    pub links: Option<&'a Links>,
    /// Há outros dispositivos, e a conta vale neste.
    pub is_answering: bool,
}

/// O que veio de outro dispositivo.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    /// A lista mudou, e precisa ser salva.
    pub is_new: bool,
    /// As salas mudaram de lugar.
    pub has_rooms: bool,
    /// Quem está bloqueado, ou o volume de alguém, mudou.
    pub has_people: bool,
    /// O nome, a frase ou o status mudou.
    pub has_looks: bool,
    /// Em que ordem os servidores ficam: ver [`same_more::arranged`]. Vem antes de sair algum.
    pub order: Option<String>,
    /// As insígnias da conta, para conferir e aprender.
    pub medals: Vec<String>,
    /// Os dispositivos dela: ver [`crate::devices::hear`].
    pub devices: Option<String>,
    /// Um pedido para excluir a conta: ver [`crate::farewell::hear`].
    pub farewell: Option<String>,
    /// Os IDs de quem saiu dela.
    pub gone: Vec<String>,
    /// Os servidores que devem sair dela: ver [`same_servers::leaves`].
    pub leaves: Vec<String>,
    /// A lista, em pedaços, para contar já aos dispositivos abertos.
    pub pages: Vec<Vec<u8>>,
}

/// De quando é cada parte escrita do perfil.
fn looks_of(settings: &Settings) -> Vec<(String, u64)> {
    let all = &settings.interface.looks;
    let at = |part: &str| all.get(part).map_or(0, |it| it.at);
    let parts = [looks::NAME, looks::PHRASE, looks::MOOD, looks::GAME, looks::MUSIC];
    parts.map(|part| (part.to_owned(), at(part))).to_vec()
}

fn entries(settings: &Settings) -> Vec<Entry> {
    let gone = settings.gone.iter();
    let gone = gone.map(|it| Entry { code: it.code.clone(), at: it.at, is: None });
    let mut all: Vec<_> = settings.friends.iter().map(Entry::of).chain(gone).collect();
    // Se não couber tudo, ficam as mudanças mais novas.
    all.sort_by_key(|it| std::cmp::Reverse(it.at));
    all
}

fn marks(settings: &Settings) -> HashMap<String, (Bond, u64)> {
    settings.friends.iter().map(|it| (it.code.clone(), (it.bond, it.changed))).collect()
}

impl SameList {
    /// Anota quando cada um mudou. Chamado antes de salvar.
    pub fn mark(&mut self, settings: &mut Settings) {
        settings.friends.iter_mut().for_each(|friend| friend.changed = whole(friend.changed));
        settings.gone.iter_mut().for_each(|gone| gone.at = whole(gone.at));
        for gone in [&mut settings.left, &mut settings.left_rooms] {
            gone.retain(|it| it.at + REMEMBER > now());
            gone.drain(..gone.len().saturating_sub(MOST_GONE));
        }
        let servers = std::mem::replace(&mut self.servers, same_servers::marks(settings));
        let rooms = std::mem::replace(&mut self.rooms, same_rooms::marks(settings));
        let people = std::mem::replace(&mut self.people, same_people::marks(settings));
        let more = std::mem::replace(&mut self.more, same_more::marks(settings, now()));
        let looks = std::mem::replace(&mut self.looks, looks_of(settings));
        let Some(old) = self.marks.replace(marks(settings)) else { return };
        let now = now();
        let mut is_changed = same_servers::mark(settings, &servers, now);
        is_changed |= same_rooms::mark(settings, &rooms, now);
        is_changed |= same_people::mark(settings, &people, now);
        is_changed |= same_more::mark(settings, &more, now);
        is_changed |= looks != self.looks;
        same_more::forget(settings, now, REMEMBER);
        // Já com a hora de cada mudança.
        self.rooms = same_rooms::marks(settings);
        for friend in &mut settings.friends {
            if old.get(&friend.code).map(|it| it.0) != Some(friend.bond) {
                // No mesmo segundo da mudança que veio de outro, a daqui ainda é a mais nova.
                friend.changed = now.max(friend.changed + 1);
                is_changed = true;
            }
        }
        let friends = &settings.friends;
        let gone = old.iter().filter(|(code, _)| friends.iter().all(|it| it.code != **code));
        // Sair logo depois de outra mudança, no mesmo segundo, ainda é o que vale.
        let gone = gone.map(|(code, (_, at))| Gone { code: code.clone(), at: now.max(*at) + 1 });
        let gone: Vec<_> = gone.collect();
        is_changed |= !gone.is_empty();
        if is_changed {
            (self.is_dirty, self.due) = (true, Some(Instant::now() + SETTLE));
            self.is_untold = true;
            let all = &mut settings.gone;
            all.retain(|it| friends.iter().all(|friend| friend.code != it.code));
            all.extend(gone);
            all.retain(|it| it.at + REMEMBER > now);
            all.drain(..all.len().saturating_sub(MOST_GONE));
            // Já com a hora de cada mudança.
            self.marks = Some(marks(settings));
        }
    }

    /// Lê o que os outros dispositivos da conta deixaram, e deixa o que mudou aqui.
    pub fn follow(&mut self, settings: &mut Settings, account: &Account<'_>) -> News {
        if self.marks.is_none() {
            self.mark(settings);
        }
        // Com um dispositivo só, ninguém leria.
        if !account.is_answering {
            self.is_heard = false;
            return News::default();
        }
        if std::mem::take(&mut self.is_untold) {
            let pages = all_pages(settings, account);
            return News { pages, ..News::default() };
        }
        if let Some(trip) = &self.trip {
            let Ok(back) = trip.try_recv() else { return News::default() };
            self.trip = None;
            match back {
                Back::Heard(Some(pages)) => return self.heard(settings, account, &pages),
                Back::Heard(None) => self.miss(),
                Back::Told(true) => self.misses = 0,
                Back::Told(false) => {
                    self.is_dirty = true;
                    self.miss();
                }
            }
            return News::default();
        }
        let is_idle = self.is_heard && !self.is_dirty;
        if is_idle || self.due.is_some_and(|due| due > Instant::now()) {
            return News::default();
        }
        let (sender, trip) = channel();
        self.trip = Some(trip);
        let (servers, me) = (account.servers.to_vec(), account.me.clone());
        // Sem ler antes, uma lista velha daqui não apaga nada, mas gastaria uma ida a mais.
        if self.is_heard {
            self.is_dirty = false;
            let pages = all_pages(settings, account);
            std::thread::spawn(move || sender.send(Back::Told(leave_notes(&servers, &me, &pages))));
        } else {
            std::thread::spawn(move || sender.send(Back::Heard(gather_notes(&servers, &me))));
        }
        News::default()
    }

    /// Ganhei uma insígnia, mudei as que aparecem ou os dispositivos da conta: eles não ficam entre as preferências.
    pub fn touch(&mut self) {
        (self.is_dirty, self.is_untold) = (true, true);
        self.due = Some(Instant::now() + SETTLE);
    }

    fn miss(&mut self) {
        let wait = AGAIN[self.misses.min(AGAIN.len() - 1)];
        self.misses += 1;
        // Dois dispositivos que se atrapalharam não voltam juntos: cada um espera um tanto a mais.
        let more = std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(0, |at| at.subsec_micros());
        let more = Duration::from_millis(u64::from(more % 4000));
        self.due = Some(Instant::now() + Duration::from_secs(wait) + more);
    }

    /// Outro dispositivo da conta acabou de se ligar a este: conta a ele tudo o que há aqui. O que mudou com a ligação
    /// caindo se perdeu, e ele só voltaria a ler os pontos de encontro ao abrir de novo.
    pub const fn meet(&mut self) {
        self.is_untold = true;
    }

    /// Outro dispositivo aberto contou o que mudou nele. Quem o deixa nos pontos de encontro é ele.
    pub fn hear(&mut self, settings: &mut Settings, account: &Account<'_>, page: Vec<u8>) -> News {
        if self.marks.is_none() {
            self.mark(settings);
        }
        let (me, theirs) = (code(account.me.key()), read_pages(&[page]));
        let is_older = hear_born(settings, account, &theirs);
        let news = self.merge_all(settings, (&me, account.blocked), &theirs);
        News { is_new: news.is_new | is_older, ..news }
    }

    fn heard(&mut self, settings: &mut Settings, account: &Account<'_>, notes: &[Vec<u8>]) -> News {
        let theirs = read_pages(notes);
        let me = code(account.me.key());
        let is_older = hear_born(settings, account, &theirs);
        let mut news = self.merge_all(settings, (&me, account.blocked), &theirs);
        news.is_new |= is_older;
        let Heard { oldest: written, friends: theirs, servers, rooms, people, more } = theirs;
        let (mine, my_servers) = (entries(settings), same_servers::places(settings));
        let knows_place = |it: &Place| servers.iter().any(|other| other.says_the_same(it));
        let knows = |it: &Entry| theirs.iter().any(|other| other.says_the_same(it));
        let my_rooms = same_rooms::places(settings);
        let knows_room = |it: &same_rooms::Place| rooms.iter().any(|other| other.says_the_same(it));
        let my_people = same_people::places(settings);
        let knows_choice =
            |it: &same_people::Place| people.iter().any(|other| other.says_the_same(it));
        let my_more = more_places(settings, account);
        let knows_more = |it: &same_more::Place| more.iter().any(|other| other.says_the_same(it));
        let is_old = written.is_none_or(|at| at + FRESH < now());
        (self.is_heard, self.misses) = (true, 0);
        let is_all_known = mine.iter().all(knows)
            && my_servers.iter().all(knows_place)
            && my_rooms.iter().all(knows_room)
            && my_people.iter().all(knows_choice)
            && my_more.iter().all(knows_more);
        if is_old || !is_all_known {
            (self.is_dirty, self.due) = (true, None);
        }
        news
    }

    fn merge_all(
        &mut self,
        settings: &mut Settings,
        who: (&str, &[(PublicKey, String)]),
        theirs: &Heard,
    ) -> News {
        let mut news = self.merge(settings, who, &theirs.friends);
        news.has_people = same_people::merge(settings, &theirs.people);
        if news.has_people {
            self.people = same_people::marks(settings);
        }
        news.has_rooms = same_rooms::merge(settings, theirs.rooms.clone());
        if news.has_rooms {
            self.rooms = same_rooms::marks(settings);
        }
        let (is_new, leaves) = same_servers::merge(settings, &theirs.servers);
        if is_new {
            // Já sem os que vão sair: tirá-los não é uma mudança daqui.
            self.servers = same_servers::marks(settings);
            let stays = |(address, key): &(String, String)| {
                !leaves.iter().any(|gone| gone == key || gone == address)
            };
            self.servers.retain(stays);
        }
        // Já com os servidores e os amigos que chegaram junto.
        let came = same_more::merge(settings, &theirs.more, now());
        news.is_new |= is_new || news.has_rooms || news.has_people || came.is_new;
        news.has_rooms |= came.has_rooms;
        (news.has_looks, news.order) = (came.has_looks, came.order);
        (news.medals, news.devices) = (came.medals, came.devices);
        news.farewell = came.farewell;
        news.leaves = leaves;
        if news.is_new {
            // Nada disto é uma mudança daqui.
            self.rooms = same_rooms::marks(settings);
            (self.more, self.looks) = (same_more::marks(settings, now()), looks_of(settings));
            if let Some(order) = &news.order {
                self.more.extend(same_more::order_mark(settings, order));
            }
        }
        news
    }

    /// Fica com o mais novo de cada um. `me` é o meu ID.
    fn merge(
        &mut self,
        settings: &mut Settings,
        (me, blocked): (&str, &[(PublicKey, String)]),
        theirs: &[Entry],
    ) -> News {
        let mut news = News::default();
        for it in theirs {
            let friends = &mut settings.friends;
            let known = friends.iter().position(|friend| friend.code == it.code);
            let gone = settings.gone.iter().find(|gone| gone.code == it.code);
            let here = known.map(|at| friends[at].changed).or(gone.map(|gone| gone.at));
            if here.is_some_and(|here| here >= it.at) || me == it.code {
                continue;
            }
            match &it.is {
                None if known.is_none() => continue,
                None => {
                    friends.retain(|friend| friend.code != it.code);
                    settings.gone.push(Gone { code: it.code.clone(), at: it.at });
                    news.gone.push(it.code.clone());
                }
                Some(is) => {
                    let is_blocked =
                        is.keys.is_some_and(|(key, _)| blocked.iter().any(|it| it.0 == key));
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
                    settings.gone.retain(|gone| gone.code != it.code);
                }
            }
            news.is_new = true;
        }
        if news.is_new {
            // Estas mudanças já têm hora: não são minhas.
            self.marks = Some(marks(settings));
        }
        news
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_of(settings: &Settings) -> Vec<Vec<u8>> {
        let (me, medals) = (Arc::new(Identity::from_seed(&[1; 32]).unwrap()), Medals::default());
        let account = Account {
            me: &me,
            blocked: &[],
            servers: &[],
            medals: &medals,
            links: None,
            is_answering: true,
        };
        all_pages(settings, &account)
    }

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
        let notes = pages(all.iter().map(Entry::write), 55);
        assert!(notes.len() > 1 && notes.len() < MOST_PAGES);
        assert!(notes.iter().all(|note| note.len() <= PAGE));
        let heard = read_pages(&notes);
        assert!(heard.oldest == Some(55) && heard.friends == all && heard.servers.is_empty());
        for cut in 0..notes[0].len() {
            read_pages(&[notes[0][..cut].to_vec()]);
        }
        read_pages(&[vec![0xFF; 500], vec![]]);
    }

    /// Sai em um dispositivo e volta no outro, várias vezes: cada mudança chega, e com a hora certa.
    #[test]
    fn every_change_reaches_the_other_device() {
        let (mut first, mut second) = (SameList::default(), SameList::default());
        let (mut here, mut there) = (Settings::default(), Settings::default());
        // O que uma versão de antes deixou, em milésimos.
        let old = 1_790_000_000_123;
        here.friends = vec![friend(1, Bond::Wants, old), friend(2, Bond::Friends, old)];
        there.friends = here.friends.clone();
        first.mark(&mut here);
        second.mark(&mut there);
        assert!(here.friends.iter().all(|it| it.changed == 1_790_000_000));
        here.friends.iter_mut().for_each(|it| it.changed = 5);
        there.friends.iter_mut().for_each(|it| it.changed = 5);
        here.friends[0].bond = Bond::Friends;
        here.friends.pop();
        first.mark(&mut here);
        let Heard { oldest: at, friends: theirs, .. } = read_pages(&all_of(&here));
        assert!(at.is_some_and(|at| at + FRESH > now()));
        assert!(theirs.iter().all(|it| it.at.abs_diff(now()) < 60), "{theirs:?}");
        let news = second.merge(&mut there, ("", &[]), &theirs);
        assert_eq!(news.gone, [code(PublicKey([2; 32]))]);
        assert_eq!(there.friends.len(), 1);
        assert_eq!(there.friends[0].bond, Bond::Friends);
        // De uma versão que mandava o maior número: não passa por cima do que se sabe.
        let mut vague = Entry::of(&friend(1, Bond::Refused, u64::MAX)).write();
        vague[1..5].copy_from_slice(&u32::MAX.to_le_bytes());
        let vague = Entry::read(&mut vague.as_slice()).unwrap();
        assert_eq!(second.merge(&mut there, ("", &[]), &[vague]), News::default());
    }

    /// Aceitar e tirar no mesmo segundo: o outro dispositivo fica com o último.
    #[test]
    fn leaving_right_after_a_change_still_counts() {
        let (mut first, mut second) = (SameList::default(), SameList::default());
        let (mut here, mut there) = (Settings::default(), Settings::default());
        first.mark(&mut here);
        second.mark(&mut there);
        here.friends = vec![friend(1, Bond::Wants, 0)];
        first.mark(&mut here);
        for bond in [Bond::Friends, Bond::Asked, Bond::Friends] {
            here.friends[0].bond = bond;
            first.mark(&mut here);
        }
        second.merge(&mut there, ("", &[]), &read_pages(&all_of(&here)).friends);
        assert_eq!(there.friends.len(), 1);
        here.friends.clear();
        first.mark(&mut here);
        second.merge(&mut there, ("", &[]), &read_pages(&all_of(&here)).friends);
        assert!(there.friends.is_empty());
    }

    #[test]
    fn the_newest_change_of_each_one_wins() {
        let (mut list, mut here) = (SameList::default(), Settings::default());
        list.mark(&mut here);
        here.friends = vec![
            friend(1, Bond::Friends, 0),
            friend(2, Bond::Asked, 10),
            friend(3, Bond::Friends, 30),
            friend(4, Bond::Friends, 10),
        ];
        here.gone = vec![Gone { code: code(PublicKey([5; 32])), at: 40 }];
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
        let news = list.merge(&mut here, ("", &[]), &theirs);
        assert_eq!(
            news,
            News { is_new: true, gone: vec![code(PublicKey([4; 32]))], ..News::default() }
        );
        let has: Vec<_> = here.friends.iter().map(|it| (&it.name[12..], it.bond)).collect();
        let friends = Bond::Friends;
        assert_eq!(has, [("1", friends), ("2", friends), ("3", friends), ("6", friends)]);
        // De novo, nada muda. E o que mudou por lá não passa por mudança daqui.
        assert_eq!(list.merge(&mut here, ("", &[]), &theirs), News::default());
        list.mark(&mut here);
        assert!(!list.is_dirty);
        here.friends.remove(0);
        list.mark(&mut here);
        // Quem saiu há muito tempo já foi esquecido.
        let gone: Vec<_> = here.gone.iter().map(|it| it.code.clone()).collect();
        assert!(list.is_dirty && gone == [code(PublicKey([1; 32]))]);
    }
}
