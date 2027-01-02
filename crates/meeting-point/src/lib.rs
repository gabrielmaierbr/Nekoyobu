//! O ponto de encontro dentro deste processo, para os testes. Segue as mesmas regras do de verdade,
//! em `meeting-point/src/index.js`: ao mudar um, mudar o outro.

use std::collections::HashMap;
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use nekoyobu_protocol::PublicKey;
use tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tungstenite::http::StatusCode;
use tungstenite::protocol::CloseFrame;
use tungstenite::{Message, WebSocket, accept_hdr};

const MAX_MESSAGE: usize = 64 * 1024;
const MAX_GUESTS: usize = 16;
const MAX_GUEST_MESSAGES: u32 = 4;
const REPLACED: u16 = 4001;
const TOO_MUCH: u16 = 4002;
const HOST_GONE: u16 = 4004;
const LEFT: u16 = 4005;
const MAX_LETTER: usize = 4 * 1024;
const MAX_LETTERS: usize = 32;
const MAX_NEW_VAULTS: u32 = 20;
const MAX_NEW_BIRTHS: u32 = 5;
const MAX_VAULT: usize = 256 * 1024;
const TURN: Duration = Duration::from_millis(5);

/// A “sala” em que cada programa aberto deixa uma ligação, para serem contados.
const ONLINE: &str = "online";

enum Out {
    Data(Vec<u8>),
    Count(usize),
    Close(u16),
}

struct Host {
    id: u32,
    epoch: u64,
    out: Sender<Out>,
}

#[derive(Default)]
struct Room {
    owner: Option<String>,
    host: Option<Host>,
    guests: HashMap<u32, Sender<Out>>,
    /// Pedidos à espera do anfitrião, do mais antigo ao mais novo. Aqui não vencem.
    letters: Vec<Letter>,
    /// Se isto é o lugar da cópia de um perfil: a prova de dono, e o que há nele. Aqui não vence.
    kept: Option<(String, Vec<u8>)>,
    /// Se isto é a conta de uma rede: quantas cópias novas ela já deixou, e quantas contas novas.
    made: u32,
}

struct Letter {
    name: String,
    data: Vec<u8>,
    /// De que rede veio, se os testes disseram.
    network: Option<String>,
}

/// O número de um pedido à espera sai do começo do nome dele, para a resposta achar o caminho.
fn number_of(letter: &str) -> u32 {
    u32::from_str_radix(&letter[..8], 16).unwrap_or_default()
}

impl Room {
    fn tell(&self, number: u32, data: &[u8]) {
        if let Some(host) = &self.host {
            let _ = host.out.send(Out::Data([&number.to_be_bytes()[..], data].concat()));
        }
    }

    /// Conta quem está aqui, e diz a todos.
    fn count(&self) {
        for guest in self.guests.values() {
            let _ = guest.send(Out::Count(self.guests.len()));
        }
    }

    /// Grava, troca ou, sem conteúdo, apaga o pedido deste remetente.
    fn write(&mut self, letter: &str, data: &[u8], network: Option<&str>) -> bool {
        if data.is_empty() {
            self.letters.retain(|it| it.name != letter);
            return true;
        }
        if data.len() > MAX_LETTER {
            return false;
        }
        if self.letters.iter().any(|it| it.name == letter) {
            self.letters.retain(|it| it.name != letter);
        } else if !self.make_room(network) {
            return false;
        }
        let network = network.map(str::to_owned);
        self.letters.push(Letter { name: letter.to_owned(), data: data.to_vec(), network });
        self.tell(number_of(letter), data);
        true
    }

    /// Se cabe mais um desta rede. Cheio, a que ocupa mais lugares cede o mais antigo a quem ocupa menos.
    fn make_room(&mut self, network: Option<&str>) -> bool {
        if self.letters.len() < MAX_LETTERS {
            return true;
        }
        let count = |network: &str| {
            self.letters.iter().filter(|it| it.network.as_deref() == Some(network)).count()
        };
        let mine = network.map_or(0, count);
        let sizes = self.letters.iter().map(|it| it.network.as_deref().map_or(0, count));
        let sizes: Vec<_> = sizes.collect();
        let most = sizes.iter().copied().max().unwrap_or_default();
        let oldest = sizes.iter().position(|size| *size == most);
        match oldest.filter(|_| network.is_some() && most > mine + 1) {
            Some(oldest) => {
                self.letters.remove(oldest);
                true
            }
            None => false,
        }
    }
}

type Rooms = Arc<Mutex<HashMap<String, Room>>>;

/// Quanto a resposta a um sinal de vida demora.
const FAR: Duration = Duration::from_millis(150);

/// Descartar desliga, com todos os que estão nele.
pub struct Server {
    pub address: String,
    closed: Arc<AtomicBool>,
    /// O que derruba as ligações de agora.
    lines: Arc<Mutex<Arc<AtomicBool>>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        self.cut();
    }
}

impl Default for Server {
    fn default() -> Self {
        Self::start()
    }
}

impl Server {
    /// # Panics
    /// Quando o sistema não libera uma porta.
    pub fn start() -> Self {
        Self::at("127.0.0.1:0")
    }

    /// O mesmo endereço de um que se foi: ele voltou.
    ///
    /// # Panics
    /// Quando o sistema não libera a porta.
    pub fn at(address: &str) -> Self {
        let listener = TcpListener::bind(address).unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let closed = Arc::new(AtomicBool::new(false));
        let (rooms, is_closed) = (Rooms::default(), closed.clone());
        let lines = Arc::new(Mutex::new(Arc::new(AtomicBool::new(false))));
        let current = lines.clone();
        thread::spawn(move || {
            while !is_closed.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let rooms = rooms.clone();
                        let is_cut = current.lock().unwrap_or_else(PoisonError::into_inner).clone();
                        thread::spawn(move || attend(stream, &rooms, &is_cut));
                    }
                    Err(_) => thread::sleep(TURN),
                }
            }
        });
        Self { address, closed, lines }
    }

    /// Com que chave conferir os carimbos daqui.
    ///
    /// # Panics
    /// Nunca: a chave é sempre a mesma.
    pub fn stamps() -> PublicKey {
        PublicKey(stamper().public_key().as_ref().try_into().unwrap())
    }

    /// Derruba quem está ligado agora, como uma rede que caiu. Quem voltar é atendido.
    pub fn cut(&self) {
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *lines).store(true, Ordering::Relaxed);
    }
}

fn lock(rooms: &Rooms) -> MutexGuard<'_, HashMap<String, Room>> {
    rooms.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Quem se ligou: o anfitrião ou um convidado, com o número dele.
struct Visitor {
    room: String,
    id: u32,
    is_host: bool,
    /// O nome do pedido que ele traz.
    letter: Option<String>,
    /// Sem anfitrião: só deixa o pedido.
    is_writer: bool,
    /// Veio pela cópia de um perfil. Com a prova, para a trocar.
    vault: Option<Option<String>>,
    network: Option<String>,
}

/// Aqui todos vêm deste computador: a rede é a que o teste disser.
fn network_of(request: &Request) -> Option<String> {
    Some(request.headers().get("X-Test-Network")?.to_str().ok()?.to_owned())
}

fn refuse(status: StatusCode) -> ErrorResponse {
    let mut answer = ErrorResponse::new(None);
    *answer.status_mut() = status;
    if status == StatusCode::NOT_FOUND {
        answer.headers_mut().insert("X-Bando", 1.into());
    }
    answer
}

/// A chave dos carimbos daqui: a de verdade só existe nos segredos dos servidores.
fn stamper() -> Ed25519KeyPair {
    Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap()
}

/// Assina desde quando uma conta existe. De uma rede, poucas novas por dia.
fn certify(request: &Request, rooms: &Rooms, born: &str) -> ErrorResponse {
    if let Some(network) = network_of(request) {
        let mut rooms = lock(rooms);
        let gate = rooms.entry(format!("contas {network}")).or_default();
        if gate.made >= MAX_NEW_BIRTHS {
            return refuse(StatusCode::TOO_MANY_REQUESTS);
        }
        gate.made += 1;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let now = u64::try_from(now.as_millis()).unwrap_or_default();
    let proof = stamper().sign(nekoyobu_deed::birth(now, born).as_bytes());
    let proof: String = proof.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    let mut answer = refuse(StatusCode::NOT_FOUND);
    answer.headers_mut().insert("X-Bando-Time", now.into());
    answer.headers_mut().insert("X-Bando-Signature", proof.parse().unwrap());
    answer
}

fn admit(request: &Request, rooms: &Rooms, out: Sender<Out>) -> Result<Visitor, StatusCode> {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    if request.uri().path() == "/v1/online" {
        let mut rooms = lock(rooms);
        let place = rooms.entry(ONLINE.to_owned()).or_default();
        place.guests.insert(id, out);
        place.count();
        let room = ONLINE.to_owned();
        return Ok(Visitor {
            room,
            id,
            is_host: false,
            letter: None,
            is_writer: false,
            vault: None,
            network: None,
        });
    }
    if let Some(place) = request.uri().path().strip_prefix("/v1/vault/") {
        return admit_to_vault(request, rooms, place, (id, &out));
    }
    let room = request.uri().path().strip_prefix("/v1/room/").unwrap_or_default();
    if room.len() != 64 {
        return Err(StatusCode::UPGRADE_REQUIRED);
    }
    let header = |name: &str| {
        let mut names = brand::ALL.iter().map(|brand| format!("{}{name}", brand.header));
        names.find_map(|name| request.headers().get(name)?.to_str().ok())
    };
    let mut rooms = lock(rooms);
    let place = rooms.entry(room.to_owned()).or_default();
    let is_host = header("-Owner").is_some();
    let is_name = |it: &&str| it.len() == 64 && it.bytes().all(|it| it.is_ascii_hexdigit());
    let letter = header("-Letter").filter(is_name).map(str::to_owned);
    let is_writer = !is_host && letter.is_some() && place.host.is_none();
    if let Some(owner) = header("-Owner") {
        let epoch = header("-Epoch").and_then(|epoch| epoch.parse().ok());
        let epoch = epoch.filter(|_| owner.len() == 64).ok_or(StatusCode::BAD_REQUEST)?;
        let is_older = place.host.as_ref().is_some_and(|host| host.epoch > epoch);
        // O dono do lugar o toma de volta de quem chegou antes.
        let is_his = || header("-Claim").is_some_and(|it| nekoyobu_deed::is_owner(room, owner, it));
        let is_other = place.owner.as_deref().is_some_and(|known| known != owner);
        // Contra outro aparelho da mesma conta, a assinatura não vale: os dois a têm.
        let is_mine = place.owner.as_deref() == Some(owner);
        if (is_mine && is_older) || ((is_other || is_older) && !is_his()) {
            return Err(StatusCode::CONFLICT);
        }
        place.owner = Some(owner.to_owned());
        if let Some(old) = place.host.replace(Host { id, epoch, out }) {
            let _ = old.out.send(Out::Close(REPLACED));
        }
        for (_, guest) in place.guests.drain() {
            let _ = guest.send(Out::Close(HOST_GONE));
        }
        place.letters.iter().for_each(|it| place.tell(number_of(&it.name), &it.data));
    } else if is_writer {
        // Nada a fazer até o pedido chegar.
    } else if place.host.is_none() {
        return Err(StatusCode::NOT_FOUND);
    } else if place.guests.len() >= MAX_GUESTS {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    } else {
        place.guests.insert(id, out);
    }
    let network = network_of(request);
    Ok(Visitor { room: room.to_owned(), id, is_host, letter, is_writer, vault: None, network })
}

/// Sem prova, recebe a cópia. Com ela, pode trocá-la ou apagá-la.
fn admit_to_vault(
    request: &Request,
    rooms: &Rooms,
    place: &str,
    (id, out): (u32, &Sender<Out>),
) -> Result<Visitor, StatusCode> {
    let owner = request.headers().get("X-Bando-Owner").and_then(|it| it.to_str().ok());
    let room = format!("cofre {place}");
    let mut rooms = lock(rooms);
    let kept = rooms.entry(room.clone()).or_default().kept.as_ref();
    match (owner, kept) {
        (None, None) => return Err(StatusCode::NOT_FOUND),
        (None, Some((_, data))) => _ = out.send(Out::Data(data.clone())),
        (Some(owner), Some((known, _))) if owner != known => {
            let claim = request.headers().get("X-Bando-Claim").and_then(|it| it.to_str().ok());
            if !claim.is_some_and(|it| nekoyobu_deed::is_owner(place, owner, it)) {
                return Err(StatusCode::CONFLICT);
            }
        }
        (Some(_), _) => {}
    }
    let vault = Some(owner.map(str::to_owned));
    let network = network_of(request);
    Ok(Visitor { room, id, is_host: false, letter: None, is_writer: true, vault, network })
}

fn attend(stream: TcpStream, rooms: &Rooms, closed: &AtomicBool) {
    let _ = stream.set_nonblocking(false);
    let (out, to_send) = channel();
    let mut visitor = None;
    #[allow(clippy::result_large_err)] // A biblioteca pede este tipo.
    let check = |request: &Request, answer: Response| {
        if let Some(born) = request.uri().path().strip_prefix("/v1/birth/") {
            return Err(certify(request, rooms, born));
        }
        visitor = Some(admit(request, rooms, out).map_err(refuse)?);
        Ok(answer)
    };
    let socket = accept_hdr(stream, check).ok();
    let Some(visitor) = visitor else { return };
    if let Some(mut socket) = socket {
        serve(&mut socket, &visitor, rooms, &to_send, closed);
    }
    leave(&visitor, rooms);
}

fn serve(
    socket: &mut WebSocket<TcpStream>,
    visitor: &Visitor,
    rooms: &Rooms,
    to_send: &Receiver<Out>,
    closed: &AtomicBool,
) {
    let mut sent = 0;
    while !closed.load(Ordering::Relaxed) {
        for out in to_send.try_iter() {
            let done = match out {
                Out::Data(data) => socket.send(Message::binary(data)),
                Out::Count(count) => socket.send(Message::text(count.to_string())),
                Out::Close(code) => return hang_up(socket, code),
            };
            if done.is_err() {
                return;
            }
        }
        let data = match nekoyobu_patience::read(socket, |it| it, TURN) {
            Ok(Some(Message::Text(text))) if text.as_str() == "ping" => {
                // Como de longe: quem conta com a resposta na hora só funciona neste computador.
                thread::sleep(FAR);
                let _ = socket.send(Message::text("pong"));
                continue;
            }
            Ok(Some(Message::Text(_))) if visitor.room == ONLINE => {
                return hang_up(socket, TOO_MUCH);
            }
            Ok(Some(Message::Binary(data))) => data,
            Ok(Some(Message::Close(_))) => return,
            Ok(_) => continue,
            Err(_) => return,
        };
        sent += 1;
        let most = if visitor.vault.is_some() { MAX_VAULT } else { MAX_MESSAGE };
        let is_too_much = data.len() > most || (!visitor.is_host && sent > MAX_GUEST_MESSAGES);
        if is_too_much {
            return hang_up(socket, TOO_MUCH);
        }
        if let Some(code) = pass(visitor, rooms, &data) {
            return hang_up(socket, code);
        }
    }
}

/// Fechar com algo por ler corta a ligação, e o motivo se perde no caminho. Antes, espera a resposta.
fn hang_up(socket: &mut WebSocket<TcpStream>, code: u16) {
    let _ = socket.close(Some(CloseFrame { code: code.into(), reason: "".into() }));
    let _ = socket.flush();
    let limit = Instant::now() + Duration::from_secs(1);
    while Instant::now() < limit {
        if nekoyobu_patience::read(socket, |it| it, TURN).is_err() {
            return;
        }
    }
}

/// Devolve com que código desligar, quando acabou.
fn pass(visitor: &Visitor, rooms: &Rooms, data: &[u8]) -> Option<u16> {
    if visitor.room == ONLINE {
        return Some(TOO_MUCH);
    }
    let mut rooms = lock(rooms);
    let is_new = visitor.vault.is_some() && rooms.get(&visitor.room)?.kept.is_none();
    if let Some(network) = visitor.network.as_ref().filter(|_| is_new && !data.is_empty()) {
        let gate = rooms.entry(format!("rede {network}")).or_default();
        if gate.made >= MAX_NEW_VAULTS {
            return Some(TOO_MUCH);
        }
        gate.made += 1;
    }
    let room = rooms.get_mut(&visitor.room)?;
    if let Some(owner) = &visitor.vault {
        let Some(owner) = owner else { return Some(TOO_MUCH) };
        room.kept = (!data.is_empty()).then(|| (owner.clone(), data.to_vec()));
        return Some(LEFT);
    }
    if let Some(letter) = visitor.letter.as_ref().filter(|_| visitor.is_writer || data.is_empty()) {
        let is_kept = room.write(letter, data, visitor.network.as_deref());
        return Some(if is_kept { LEFT } else { TOO_MUCH });
    }
    if !visitor.is_host {
        if !data.is_empty() {
            room.tell(visitor.id, data);
        }
        return None;
    }
    // Número do convidado na frente. Sem mais nada, é para desligar.
    let (guest, content) = data.split_first_chunk::<4>()?;
    let number = u32::from_be_bytes(*guest);
    if let Some(guest) = room.guests.get(&number) {
        let _ = guest.send(if content.is_empty() {
            Out::Close(1000)
        } else {
            Out::Data(content.to_vec())
        });
    } else if !content.is_empty() {
        // A resposta a um pedido que esperava: já foi lido.
        room.letters.retain(|it| number_of(&it.name) != number);
    }
    None
}

fn leave(visitor: &Visitor, rooms: &Rooms) {
    let mut rooms = lock(rooms);
    let Some(room) = rooms.get_mut(&visitor.room) else { return };
    if visitor.is_writer {
        return;
    }
    if !visitor.is_host {
        room.guests.remove(&visitor.id);
        if visitor.room == ONLINE {
            return room.count();
        }
        if let Some(host) = &room.host {
            let _ = host.out.send(Out::Data(visitor.id.to_be_bytes().to_vec()));
        }
    } else if room.host.as_ref().is_some_and(|host| host.id == visitor.id) {
        room.host = None;
        for (_, guest) in room.guests.drain() {
            let _ = guest.send(Out::Close(HOST_GONE));
        }
    }
}
