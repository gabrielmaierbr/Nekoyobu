//! Quem está ligado agora, e as regras de cada lugar. Nada disto fica salvo.

use std::collections::HashMap;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_lc_rs::digest::{SHA256, digest};
use tokio::sync::mpsc::{Receiver, Sender, channel};
use tokio_tungstenite::tungstenite::http::StatusCode;

use crate::stamp::Stamper;
use crate::store::Store;

pub const MAX_MESSAGE: usize = 64 * 1024;
pub const MAX_VAULT: usize = 256 * 1024;
const MAX_GUESTS: usize = 16;
/// Pedido de entrada e pouco mais.
const MAX_GUEST_MESSAGES: u32 = 4;
/// Por quanto tempo a sala continua sendo de quem a criou depois que ele some.
const KEEP_OWNER: Duration = Duration::from_secs(10 * 60);
/// Ligações por minuto de cada rede.
const MAX_CALLS: u32 = 60;
const MINUTE: Duration = Duration::from_secs(60);
/// Cópias novas que uma rede deixa por dia. Renovar a que já existe não conta.
const MAX_NEW_VAULTS: u32 = 20;
/// Contas novas de uma rede por dia. Uma casa cria poucas, e quem cria muitas espera.
const MAX_NEW_BIRTHS: u32 = 5;
const DAY: u64 = 24 * 60 * 60 * 1000;
/// O que espera por quem está com a rede lenta.
const QUEUE: usize = 64;

/// Outro anfitrião assumiu a sala.
const REPLACED: u16 = 4001;
pub const TOO_MUCH: u16 = 4002;
pub const EXPIRED: u16 = 4003;
const HOST_GONE: u16 = 4004;
/// O pedido ficou à espera.
const LEFT: u16 = 4005;

pub enum Out {
    Data(Vec<u8>),
    /// Quantos estão online.
    Count(usize),
    Close(u16),
}

pub struct Visitor {
    id: u32,
    /// A sala ou o lugar da cópia.
    place: String,
    pub role: Role,
    /// Com ela aqui, a fila dele fica aberta enquanto ele estiver.
    line: Sender<Out>,
    has_left: AtomicBool,
}

pub enum Role {
    Host,
    /// Com o nome do pedido que traz, se for de amizade.
    Guest {
        letter: Option<Letter>,
    },
    /// Não há anfitrião: só deixa o pedido.
    Writer {
        letter: Letter,
    },
    /// Veio pela cópia de um perfil. Com a prova, para a trocar.
    Vault {
        owner: Option<String>,
        network: Option<String>,
    },
    Counted,
}

pub struct Letter {
    name: String,
    network: Option<u16>,
}

struct Host {
    id: u32,
    epoch: u64,
    out: Sender<Out>,
}

#[derive(Default)]
struct Room {
    owner: String,
    host: Option<Host>,
    guests: HashMap<u32, Sender<Out>>,
    /// Desde quando não há anfitrião.
    empty: Option<Instant>,
}

/// O dia, e quantas de cada rede.
type Made = (u64, HashMap<String, u32>);

pub struct State {
    rooms: Mutex<HashMap<String, Room>>,
    store: Mutex<Store>,
    stamper: Option<Stamper>,
    secret: Vec<u8>,
    calls: Mutex<HashMap<String, (Instant, u32)>>,
    /// Quantas cópias novas cada rede deixou, e em que dia.
    made: Mutex<Made>,
    /// E quantas contas novas.
    births: Mutex<Made>,
    online: AtomicUsize,
    next: AtomicU32,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or_default()
}

/// O disco falhou. Fica no registro do serviço, sem dizer de quem era.
fn broken(error: rusqlite::Error) -> StatusCode {
    eprintln!("banco: {error}");
    StatusCode::SERVICE_UNAVAILABLE
}

/// O número de um pedido à espera sai do começo do nome dele, para a resposta achar o caminho.
fn number_of(letter: &str) -> u32 {
    letter.get(..8).and_then(|it| u32::from_str_radix(it, 16).ok()).unwrap_or_default()
}

fn labelled(number: u32, data: &[u8]) -> Out {
    Out::Data([&number.to_be_bytes()[..], data].concat())
}

impl Room {
    /// Um anfitrião que não dá conta de ler é desligado, e volta.
    fn tell(&mut self, number: u32, data: &[u8]) {
        if self.host.as_ref().is_some_and(|host| host.out.try_send(labelled(number, data)).is_err())
        {
            self.host = None;
            self.empty = Some(Instant::now());
        }
    }

    fn dismiss_all(&mut self) {
        for (_, guest) in self.guests.drain() {
            let _ = guest.try_send(Out::Close(HOST_GONE));
        }
    }
}

type Admitted = Result<(Visitor, Receiver<Out>), StatusCode>;

impl State {
    pub fn new(store: Store, stamper: Option<Stamper>) -> io::Result<Self> {
        let mut new = [0; 32];
        aws_lc_rs::rand::fill(&mut new).map_err(|_| io::Error::other("sem números aleatórios"))?;
        let secret = store.secret(new).map_err(io::Error::other)?;
        Ok(Self {
            rooms: Mutex::default(),
            store: Mutex::new(store),
            stamper,
            secret,
            calls: Mutex::default(),
            made: Mutex::default(),
            births: Mutex::default(),
            online: AtomicUsize::new(0),
            next: AtomicU32::new(1),
        })
    }

    fn enter(&self, place: &str, role: Role) -> (Visitor, Receiver<Out>) {
        let (line, to_send) = channel(QUEUE);
        let (id, place) = (self.next.fetch_add(1, Ordering::Relaxed), place.to_owned());
        (Visitor { id, place, role, line, has_left: AtomicBool::new(false) }, to_send)
    }

    pub fn may_call(&self, network: &str) -> bool {
        let now = Instant::now();
        let mut calls = lock(&self.calls);
        let (since, count) = calls.entry(network.to_owned()).or_insert((now, 0));
        if now.duration_since(*since) > MINUTE {
            (*since, *count) = (now, 0);
        }
        *count = count.saturating_add(1);
        *count <= MAX_CALLS
    }

    pub fn stamp(&self, hash: &str) -> Option<(String, String)> {
        self.stamper.as_ref().map(|stamper| stamper.stamp(hash, now()))
    }

    pub fn online(&self) -> usize {
        self.online.load(Ordering::Relaxed)
    }

    pub fn count_in(&self) -> (Visitor, Receiver<Out>) {
        let total = self.online.fetch_add(1, Ordering::Relaxed) + 1;
        let (visitor, to_send) = self.enter("", Role::Counted);
        let _ = visitor.line.try_send(Out::Count(total));
        (visitor, to_send)
    }

    /// Uma marca da rede de quem pede, no lugar do IP: não volta a ser ele, e cada porta tem outra. Curta, serve a
    /// várias redes.
    fn mark(&self, room: &str, network: &str) -> u16 {
        let whole = [&self.secret[..], room.as_bytes(), b"\0", network.as_bytes()].concat();
        let sum = digest(&SHA256, &whole);
        u16::from_be_bytes([sum.as_ref()[0], sum.as_ref()[1]])
    }

    /// `keeps`: fica com o lugar por muito tempo, mesmo fora daqui. `claim`: a assinatura que o toma de volta de quem
    /// chegou antes.
    pub fn host(
        &self,
        number: &str,
        (owner, claim): (&str, Option<&str>),
        epoch: u64,
        keeps: bool,
    ) -> Admitted {
        let mut rooms = lock(&self.rooms);
        // Com a sala já presa: um pedido que chegue agora espera, e é entregue a este anfitrião.
        let store = lock(&self.store);
        let letters = store.letters(number, now()).map_err(broken)?;
        let pinned = store.pinned(number).map_err(broken)?;
        let room = rooms.get(number);
        // Quem só tem o convite não se passa pelo anfitrião, e um antigo que voltou não derruba o que assumiu.
        let is_older = room.and_then(|it| it.host.as_ref()).is_some_and(|host| host.epoch > epoch);
        let known = [room.map(|room| &room.owner), pinned.as_ref()];
        let is_other = known.into_iter().flatten().any(|known| known != owner);
        let is_his = || claim.is_some_and(|it| nekoyobu_deed::is_owner(number, owner, it));
        // Contra outro aparelho da mesma conta, a assinatura não vale: os dois a têm.
        let is_mine = room.is_some_and(|room| room.owner == owner);
        if (is_mine && is_older) || ((is_other || is_older) && !is_his()) {
            return Err(StatusCode::CONFLICT);
        }
        if keeps {
            store.pin(number, owner, now()).map_err(broken)?;
        }
        drop(store);
        let (visitor, to_send) = self.enter(number, Role::Host);
        let room = rooms.entry(number.to_owned()).or_default();
        room.owner = owner.to_owned();
        room.empty = None;
        if let Some(old) =
            room.host.replace(Host { id: visitor.id, epoch, out: visitor.line.clone() })
        {
            let _ = old.out.try_send(Out::Close(REPLACED));
        }
        // Os que falavam com o anterior precisam bater de novo.
        room.dismiss_all();
        for (name, data) in letters {
            room.tell(number_of(&name), &data);
        }
        Ok((visitor, to_send))
    }

    pub fn visit(&self, number: &str, letter: Option<&str>, network: Option<&str>) -> Admitted {
        let letter = letter.map(|name| Letter {
            name: name.to_owned(),
            network: network.map(|network| self.mark(number, network)),
        });
        let mut rooms = lock(&self.rooms);
        let room = rooms.get_mut(number).filter(|room| room.host.is_some());
        let (room, role) = match (room, letter) {
            (Some(room), letter) => (room, Role::Guest { letter }),
            (None, Some(letter)) => return Ok(self.enter(number, Role::Writer { letter })),
            (None, None) => return Err(StatusCode::NOT_FOUND),
        };
        if room.guests.len() >= MAX_GUESTS {
            return Err(StatusCode::SERVICE_UNAVAILABLE);
        }
        let (visitor, to_send) = self.enter(number, role);
        room.guests.insert(visitor.id, visitor.line.clone());
        Ok((visitor, to_send))
    }

    pub fn open_vault(
        &self,
        place: &str,
        (owner, claim): (Option<&str>, Option<&str>),
        network: Option<String>,
    ) -> Admitted {
        let store = lock(&self.store);
        let role = Role::Vault { owner: owner.map(str::to_owned), network };
        let (visitor, to_send) = self.enter(place, role);
        if let Some(owner) = owner {
            if store.owner(place).map_err(broken)?.is_some_and(|known| known != owner) {
                if !claim.is_some_and(|it| nekoyobu_deed::is_owner(place, owner, it)) {
                    return Err(StatusCode::CONFLICT);
                }
                store.hand(place, owner).map_err(broken)?;
            }
        } else {
            let data = store.vault(place).map_err(broken)?.ok_or(StatusCode::NOT_FOUND)?;
            let _ = visitor.line.try_send(Out::Data(data));
        }
        Ok((visitor, to_send))
    }

    /// Se esta rede ainda pode deixar uma cópia nova hoje.
    fn may_make(&self, network: &str) -> bool {
        Self::takes(&self.made, network, MAX_NEW_VAULTS)
    }

    /// Desde quando esta conta existe, assinado. `None` sem a chave, ou se a rede já pediu muitas hoje.
    pub fn birth(&self, born: &str, network: Option<&str>) -> Option<(String, String)> {
        let stamper = self.stamper.as_ref()?;
        let is_fine = network.is_none_or(|it| Self::takes(&self.births, it, MAX_NEW_BIRTHS));
        is_fine.then(|| stamper.birth(born, now()))
    }

    /// Mais uma desta rede hoje, se ainda cabe.
    fn takes(made: &Mutex<Made>, network: &str, most: u32) -> bool {
        let today = now() / DAY;
        let mut made = lock(made);
        if made.0 != today {
            *made = (today, HashMap::new());
        }
        let count = made.1.entry(network.to_owned()).or_default();
        *count += 1;
        *count <= most
    }

    fn keep(&self, place: &str, owner: &str, network: Option<&str>, data: &[u8]) -> bool {
        let store = lock(&self.store);
        let keep = || {
            // Outra pode ter chegado antes desta, com outra prova.
            let is_mine = match store.owner(place)? {
                Some(known) => known == owner,
                None => data.is_empty() || network.is_none_or(|network| self.may_make(network)),
            };
            if is_mine {
                store.keep(place, owner, data, now())?;
            }
            Ok(is_mine)
        };
        keep().map_err(broken).unwrap_or_default()
    }

    /// Deixa o pedido, e o entrega já se o anfitrião chegou enquanto isso.
    fn write(&self, place: &str, letter: &Letter, data: &[u8]) -> u16 {
        // Nesta ordem, como quem chega: o que ele ainda não leu, está salvo.
        let wrote = lock(&self.store).write((place, &letter.name), data, letter.network, now());
        if !wrote.map_err(broken).unwrap_or_default() {
            return TOO_MUCH;
        }
        if let Some(room) = lock(&self.rooms).get_mut(place).filter(|_| !data.is_empty()) {
            room.tell(number_of(&letter.name), data);
        }
        LEFT
    }

    /// Chegou isto de alguém, a mensagem de número `sent` dele. Devolve com que código desligar, quando acabou.
    pub fn pass(&self, visitor: &Visitor, sent: u32, data: Vec<u8>) -> Option<u16> {
        match &visitor.role {
            Role::Counted => Some(TOO_MUCH),
            Role::Vault { owner, network } => {
                let owner = owner.as_deref();
                let is_kept = owner
                    .is_some_and(|it| self.keep(&visitor.place, it, network.as_deref(), &data));
                Some(if is_kept { LEFT } else { TOO_MUCH })
            }
            Role::Writer { letter } => Some(self.write(&visitor.place, letter, &data)),
            Role::Guest { .. } if sent > MAX_GUEST_MESSAGES => Some(TOO_MUCH),
            Role::Guest { letter } if data.is_empty() => {
                letter.as_ref().map(|letter| self.write(&visitor.place, letter, &data))
            }
            Role::Guest { .. } => {
                if let Some(room) = lock(&self.rooms).get_mut(&visitor.place) {
                    room.tell(visitor.id, &data);
                }
                None
            }
            Role::Host => {
                self.answer(visitor, &data);
                None
            }
        }
    }

    /// O anfitrião responde: o número do convidado na frente. Sem mais nada, é para desligar.
    fn answer(&self, visitor: &Visitor, data: &[u8]) {
        let Some((number, content)) = data.split_first_chunk::<4>() else { return };
        let number = u32::from_be_bytes(*number);
        let mut rooms = lock(&self.rooms);
        let Some(room) = rooms.get_mut(&visitor.place) else { return };
        // Um que já foi substituído não fala mais por ela.
        if room.host.as_ref().is_none_or(|host| host.id != visitor.id) {
            return;
        }
        if let Some(guest) = room.guests.get(&number) {
            let order =
                if content.is_empty() { Out::Close(1000) } else { Out::Data(content.to_vec()) };
            if guest.try_send(order).is_err() {
                room.guests.remove(&number);
            }
        } else if !content.is_empty() {
            drop(rooms);
            // A resposta a um pedido que esperava: já foi lido.
            let read = lock(&self.store).read(&visitor.place, &format!("{number:08x}"));
            let _ = read.map_err(broken);
        }
    }

    /// Foi embora. Dizer duas vezes não muda nada.
    pub fn leave(&self, visitor: &Visitor) {
        if visitor.has_left.swap(true, Ordering::Relaxed) {
            return;
        }
        match visitor.role {
            Role::Counted => _ = self.online.fetch_sub(1, Ordering::Relaxed),
            Role::Writer { .. } | Role::Vault { .. } => {}
            Role::Guest { .. } => {
                let mut rooms = lock(&self.rooms);
                if let Some(room) = rooms.get_mut(&visitor.place)
                    && room.guests.remove(&visitor.id).is_some()
                {
                    room.tell(visitor.id, &[]);
                }
            }
            Role::Host => {
                let mut rooms = lock(&self.rooms);
                if let Some(room) = rooms.get_mut(&visitor.place)
                    && room.host.as_ref().is_some_and(|host| host.id == visitor.id)
                {
                    (room.host, room.empty) = (None, Some(Instant::now()));
                    room.dismiss_all();
                }
            }
        }
    }

    /// Esquece as salas abandonadas e o que venceu.
    pub fn sweep(&self) {
        let now = Instant::now();
        let is_late = |since: Instant, limit| now.duration_since(since) > limit;
        let mut rooms = lock(&self.rooms);
        rooms.retain(|_, room| room.empty.is_none_or(|since| !is_late(since, KEEP_OWNER)));
        rooms.shrink_to_fit();
        drop(rooms);
        let mut calls = lock(&self.calls);
        calls.retain(|_, (since, _)| !is_late(*since, MINUTE));
        calls.shrink_to_fit();
        drop(calls);
        let _ = lock(&self.store).sweep(self::now()).map_err(broken);
    }
}
