//! Ponto de encontro: um servidor que apresenta quem quer entrar a quem criou a sala.
//!
//! Serve para quando ninguém consegue bater direto à porta do anfitrião. Os dois lados ligam
//! para fora, que toda rede permite. Voz e tela nunca passam por ele.

use nekoyobu_clock::{Nap, stir};
use std::collections::HashMap;
use std::io::{self, ErrorKind};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_protocol::{PublicKey, Refusal, Request, Response};
use rustls::ClientConfig;
#[cfg(not(target_os = "android"))]
use rustls_platform_verifier::BuilderVerifierExt;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::{
    ClientHandshake, Request as HttpRequest, Response as HttpResponse,
};
use tungstenite::http::HeaderMap;
use tungstenite::protocol::frame::coding::CloseCode;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Connector, Message, WebSocket, client_tls_with_config};

use crate::Identity;
use crate::courier::Return;
use crate::entrance::{DECISION, Knock};
use crate::node::Command;
use crate::room::newest_epoch;
use crate::seal::{Mark, Seal, random_owner};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

const TIMEOUT: Duration = Duration::from_secs(5);
/// Intervalo entre olhar o que chegou e o que há para mandar.
const TURN: Duration = Duration::from_millis(50);
/// O mesmo com o celular cochilando. Quem bate é lido na hora; só o que sai daqui espera.
const NAP_TURN: Duration = Duration::from_secs(3);
/// Logo depois de alguém bater, a resposta sai na hora.
const NAP_BUSY: Duration = Duration::from_secs(10);
/// Quanto a resposta a um sinal de vida pode demorar, então.
const NAP_ANSWER: Duration = Duration::from_secs(6);
const PING_EVERY: Duration = Duration::from_secs(25);
/// Sem resposta aos sinais, a conexão morreu sem avisar.
const SILENCE_LIMIT: Duration = Duration::from_secs(60);
/// Espera entre as tentativas de religar, da primeira à última.
const RETRY: [u64; 4] = [1, 3, 10, 30];
/// E quando a cota do dia acabou.
const FULL: Duration = Duration::from_secs(10 * 60);
/// Sem mais nenhum recado por este tempo, já vieram todos.
const QUIET: Duration = Duration::from_millis(1500);
/// Outro anfitrião assumiu esta sala.
const REPLACED: u16 = 4001;
/// Não há mais anfitrião.
const HOST_GONE: u16 = 4004;
/// O recado ficou à espera de quem está fora.
const LEFT: u16 = 4005;

/// Situação da conexão com o servidor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Connecting,
    Online,
    Down,
    /// Outra pessoa atende por esta sala.
    Taken,
    /// A cota do dia acabou. Volta à meia-noite de Londres.
    Full,
}

/// Só um servidor de testes, neste mesmo computador, dispensa a conexão cifrada.
fn is_here(server: &str) -> bool {
    server.starts_with("localhost:") || server.starts_with("127.0.0.1:")
}

fn failed(error: impl std::fmt::Display) -> io::Error {
    io::Error::other(error.to_string())
}

fn dial(server: &str) -> io::Result<TcpStream> {
    let target = if server.contains(':') { server.to_owned() } else { format!("{server}:443") };
    let mut failure = ErrorKind::AddrNotAvailable.into();
    for address in target.to_socket_addrs()? {
        match TcpStream::connect_timeout(&address, TIMEOUT) {
            Ok(stream) => return Ok(stream),
            Err(error) => failure = error,
        }
    }
    Err(failure)
}

/// Os certificados são conferidos pelo próprio sistema, como em um navegador. No Android, por uma lista
/// que vem junto.
fn connector() -> io::Result<Connector> {
    let provider = Arc::new(rustls::crypto::aws_lc_rs::default_provider());
    let config =
        ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions();
    #[cfg(not(target_os = "android"))]
    let config = config.and_then(BuilderVerifierExt::with_platform_verifier);
    #[cfg(target_os = "android")]
    let config = config.map(|config| {
        let known = webpki_roots::TLS_SERVER_ROOTS.iter().cloned();
        config.with_root_certificates(known.collect::<rustls::RootCertStore>())
    });
    let config = config.map_err(failed)?.with_no_client_auth();
    Ok(Connector::Rustls(Arc::new(config)))
}

type Handshake = Result<(Socket, HttpResponse), tungstenite::HandshakeError<Client>>;
type Client = ClientHandshake<MaybeTlsStream<TcpStream>>;

fn address(server: &str, path: &str) -> String {
    let scheme = if is_here(server) { "ws" } else { "wss" };
    format!("{scheme}://{server}/v1/{path}")
}

fn call(server: &str, request: HttpRequest) -> io::Result<Handshake> {
    let stream = dial(server)?;
    stream.set_nodelay(true)?;
    stream.set_read_timeout(Some(TIMEOUT))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    let connector = if is_here(server) { Connector::Plain } else { connector()? };
    Ok(client_tls_with_config(request, stream, None, Some(connector)))
}

/// Assina com a chave de alguém, em hexadecimal.
type Sign = Arc<dyn Fn(&[u8]) -> String + Send + Sync>;

/// Quem pode provar que um lugar é seu: a chave de que ele sai, e como assinar com ela.
#[derive(Clone)]
pub struct Title {
    key: PublicKey,
    sign: Sign,
}

impl Title {
    pub fn new(key: PublicKey, sign: impl Fn(&[u8]) -> String + Send + Sync + 'static) -> Self {
        Self { key, sign: Arc::new(sign) }
    }

    pub fn of(me: &Arc<Identity>) -> Self {
        let signer = me.clone();
        Self::new(me.key(), move |words| crate::friends::hex(&signer.sign(words)))
    }

    fn claim(&self, place: &str, owner: &str) -> String {
        let signature = (self.sign)(&nekoyobu_deed::statement(place, owner));
        nekoyobu_deed::claim(self.key, &signature)
    }
}

/// Como se apresentar em uma sala.
#[derive(Clone, Copy)]
enum As<'a> {
    Guest,
    /// Prova de dono e geração.
    Host(&'a str, u64),
    /// Com um recado que pode ficar à espera. O mesmo nome troca o anterior.
    Writer(&'a str),
    /// Dono da cópia de um perfil.
    Keeper(&'a str),
    /// Dono de um lugar que continua dele com ele fora. Com a assinatura, toma-o de volta de quem chegou antes.
    Holder(&'a str, u64, Option<&'a str>),
    /// O mesmo, de um mural.
    Writes(&'a str, &'a str),
}

/// O que o servidor disse neste cabeçalho, com qualquer dos nomes.
fn header<'a>(all: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut names = brand::ALL.iter().map(|brand| format!("{}{name}", brand.header));
    names.find_map(|name| all.get(name)?.to_str().ok())
}

/// Vai sempre com o primeiro nome: é o que todos os servidores entendem.
fn connect(server: &str, room: &str, who: As<'_>) -> io::Result<Socket> {
    connect_to(server, &format!("room/{room}"), who)
}

/// Entra como dono. Ocupado por outro, mostra a assinatura: só então o servidor fica sabendo de quem é o lugar.
fn host(
    server: &str,
    room: &str,
    (owner, epoch): (&str, u64),
    title: Option<&Title>,
) -> io::Result<Socket> {
    let Some(title) = title else { return connect(server, room, As::Host(owner, epoch)) };
    match connect(server, room, As::Holder(owner, epoch, None)) {
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            connect(server, room, As::Holder(owner, epoch, Some(&title.claim(room, owner))))
        }
        answer => answer,
    }
}

fn connect_to(server: &str, path: &str, who: As<'_>) -> io::Result<Socket> {
    let address = address(server, path);
    let mut request = address.into_client_request().map_err(failed)?;
    let headers = request.headers_mut();
    match who {
        As::Guest => {}
        As::Host(owner, epoch) => {
            headers.insert("X-Bando-Owner", owner.parse().map_err(failed)?);
            headers.insert("X-Bando-Epoch", epoch.into());
        }
        As::Writer(name) => {
            headers.insert("X-Bando-Letter", name.parse().map_err(failed)?);
        }
        As::Keeper(owner) => {
            headers.insert("X-Bando-Owner", owner.parse().map_err(failed)?);
        }
        As::Holder(owner, epoch, claim) => {
            headers.insert("X-Bando-Owner", owner.parse().map_err(failed)?);
            headers.insert("X-Bando-Epoch", epoch.into());
            headers.insert("X-Bando-Keep", 1.into());
            if let Some(claim) = claim {
                headers.insert("X-Bando-Claim", claim.parse().map_err(failed)?);
            }
        }
        As::Writes(owner, claim) => {
            headers.insert("X-Bando-Owner", owner.parse().map_err(failed)?);
            headers.insert("X-Bando-Claim", claim.parse().map_err(failed)?);
        }
    }
    match call(server, request)? {
        Ok((socket, _)) => Ok(socket),
        Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(answer))) => {
            Err(refusal(answer.status().as_u16(), answer.headers()).into())
        }
        Err(error) => Err(failed(error)),
    }
}

/// O que esta recusa quer dizer.
fn refusal(status: u16, headers: &tungstenite::http::HeaderMap) -> ErrorKind {
    // Sem se identificar, quem respondeu foi a Cloudflare, e não o nosso programa nela.
    let is_ours = header(headers, "").is_some();
    // Muitos pedidos desta rede em poucos segundos: ela diz quanto esperar, e é pouco. A cota do dia é outra coisa.
    let is_brief = || {
        let after = headers.get("Retry-After").and_then(|it| it.to_str().ok()?.parse::<u64>().ok());
        after.is_some_and(|seconds| seconds <= 60)
    };
    match status {
        // Outros sites também respondem 404. O nosso se identifica.
        404 if is_ours => ErrorKind::NotFound,
        409 => ErrorKind::AlreadyExists,
        429 if !is_ours && !is_brief() => ErrorKind::QuotaExceeded,
        503 if header(headers, "-Full").is_some() => ErrorKind::QuotaExceeded,
        _ => ErrorKind::ConnectionRefused,
    }
}

fn tcp(way: &MaybeTlsStream<TcpStream>) -> &TcpStream {
    match way {
        MaybeTlsStream::Rustls(stream) => &stream.sock,
        MaybeTlsStream::Plain(stream) => stream,
        // As outras variantes não são compiladas neste programa.
        _ => unreachable!("conexão de um tipo que nunca é aberto"),
    }
}

/// `Ok(None)` quando ainda não chegou nada.
fn read(socket: &mut Socket) -> tungstenite::Result<Option<Message>> {
    nekoyobu_patience::read(socket, tcp, TURN)
}

/// Caminho de volta até quem bateu pelo ponto de encontro.
pub struct Line {
    way: Way,
    gone: Arc<AtomicBool>,
}

enum Way {
    Meeting {
        guest: u32,
        mark: Mark,
        outgoing: Sender<Outgoing>,
    },
    /// Por um servidor de grupo.
    Courier(Return),
}

struct Outgoing {
    guest: u32,
    mark: Mark,
    content: Vec<u8>,
}

impl Line {
    pub fn by_courier(back: Return) -> Self {
        Self { way: Way::Courier(back), gone: Arc::default() }
    }

    pub fn write(&self, response: &Response) -> io::Result<()> {
        let (guest, mark, sender) = match &self.way {
            Way::Meeting { guest, mark, outgoing } => (*guest, *mark, outgoing),
            Way::Courier(back) => return back.write(response),
        };
        let mut content = Vec::new();
        response.write(&mut content)?;
        let outgoing = Outgoing { guest, mark, content };
        sender.send(outgoing).map_err(|_| ErrorKind::BrokenPipe.into())
    }

    pub fn is_gone(&self) -> bool {
        self.gone.load(Ordering::Relaxed)
    }
}

/// Sala aberta no ponto de encontro, para uma senha. Descartar a fecha.
pub struct Meeting {
    pub secret: String,
    closed: Arc<AtomicBool>,
}

impl Drop for Meeting {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}

impl Meeting {
    /// Recebe com `secret`. Quem conhece `pass`, a senha de quem já entrou, pode assumir a sala
    /// em uma geração igual ou mais nova. `shared` é a porta de quem volta com ela. `place` é o
    /// lugar do servidor na lista.
    pub fn open(
        server: (usize, String),
        secret: String,
        pass: &str,
        shared: bool,
        epoch: u64,
        nap: &Nap,
        commands: Sender<Command>,
    ) -> Option<Self> {
        Self::held(server, (secret, pass), shared, epoch, nap, commands, None)
    }

    /// Como [`Self::open`]. Com `title`, a porta sai da minha chave, e é minha mesmo comigo fora.
    pub fn held(
        (place, server): (usize, String),
        (secret, pass): (String, &str),
        shared: bool,
        epoch: u64,
        nap: &Nap,
        commands: Sender<Command>,
        title: Option<Title>,
    ) -> Option<Self> {
        let seal = Seal::new(&secret)?;
        // Só com o convite ninguém se passa pelo anfitrião. As duas provas são diferentes, para o
        // servidor não ligar uma porta à outra.
        let proof = if shared { pass.to_owned() } else { format!("{pass}{secret}") };
        let owner = Seal::new(&proof)?.owner()?;
        let closed = Arc::new(AtomicBool::new(false));
        let attendant = Attendant {
            place,
            server,
            room: seal.room()?,
            owner,
            epoch,
            seal,
            commands,
            shared,
            nap: nap.clone(),
            title,
        };
        let is_closed = closed.clone();
        thread::spawn(move || attendant.run(&is_closed));
        Some(Self { secret, closed })
    }
}

struct Attendant {
    place: usize,
    server: String,
    room: String,
    owner: String,
    epoch: u64,
    seal: Seal,
    commands: Sender<Command>,
    shared: bool,
    nap: Nap,
    title: Option<Title>,
}

impl Attendant {
    fn run(&self, closed: &AtomicBool) {
        let mut failures = 0;
        let mut claimed: Option<Instant> = None;
        while !closed.load(Ordering::Relaxed) {
            let mut trouble = Status::Down;
            let me = (self.owner.as_str(), self.epoch);
            // Recusada mesmo com a assinatura, quem está lá é outro aparelho meu: mostrá-la de novo só gastaria a cota.
            let title =
                self.title.as_ref().filter(|_| claimed.is_none_or(|at| at.elapsed() > FULL));
            match host(&self.server, &self.room, me, title) {
                Ok(mut socket) => {
                    failures = 0;
                    self.report(Status::Online);
                    let replaced = self.attend(&mut socket, closed);
                    if self.nap.is_on() && !closed.load(Ordering::Relaxed) {
                        // Religar precisa do processador acordado.
                        stir();
                    }
                    let _ = socket.close(None);
                    let _ = socket.flush();
                    // Quem fechou esta porta já abriu outra no lugar.
                    if replaced && !closed.load(Ordering::Relaxed) {
                        return self.report(Status::Taken);
                    }
                }
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    trouble = Status::Taken;
                    if title.is_some() {
                        claimed = Some(Instant::now());
                    }
                }
                Err(error) if error.kind() == ErrorKind::QuotaExceeded => trouble = Status::Full,
                Err(_) => {}
            }
            if closed.load(Ordering::Relaxed) {
                return;
            }
            self.report(trouble);
            let wait = Duration::from_secs(RETRY[failures.min(RETRY.len() - 1)]);
            // Insistir só gastaria a cota de amanhã.
            let wait = if trouble == Status::Full { FULL } else { wait };
            failures += 1;
            let until = Instant::now() + wait;
            // Um sinal de vida pedido aqui é também a hora de tentar de novo, menos sem cota.
            let beats = self.nap.beats();
            let is_early = || trouble != Status::Full && self.nap.beats() != beats;
            while Instant::now() < until && !closed.load(Ordering::Relaxed) && !is_early() {
                thread::sleep(TURN);
            }
        }
    }

    /// Só a porta do convite interessa à tela.
    fn report(&self, status: Status) {
        if !self.shared {
            let _ = self.commands.send(Command::Meeting(self.place, status));
        }
    }

    /// Atende até a conexão cair. Devolve se outro anfitrião assumiu.
    fn attend(&self, socket: &mut Socket, closed: &AtomicBool) -> bool {
        let (outgoing, to_send) = channel::<Outgoing>();
        let mut guests: HashMap<u32, Arc<AtomicBool>> = HashMap::new();
        // O mesmo instante: ainda não há sinal sem resposta.
        let now = Instant::now();
        let (mut heard, mut pinged) = (now, now);
        let (mut beats, mut knocked) = (self.nap.beats(), None);
        let mut has_napped = false;
        while !closed.load(Ordering::Relaxed) {
            let naps = self.nap.is_on();
            if std::mem::replace(&mut has_napped, naps) && !naps {
                // O silêncio de antes era o combinado, e não uma ligação morta: o limite conta daqui.
                heard = Instant::now();
            }
            if self.deliver(socket, &to_send).is_err() {
                break;
            }
            // Cochilando, a porta não expira, e quem diz quando dar sinal é o despertador do celular.
            let is_due = beats != self.nap.beats() || (!naps && pinged.elapsed() > PING_EVERY);
            if is_due {
                (pinged, beats) = (Instant::now(), self.nap.beats());
                if socket.send(Message::text("ping")).is_err() {
                    break;
                }
            }
            let is_waiting = heard < pinged;
            let is_busy = knocked.is_some_and(|at: Instant| at.elapsed() < NAP_BUSY);
            let turn = if naps && !is_waiting && !is_busy { NAP_TURN } else { TURN };
            // O tempo só passa aqui com o processador acordado: sem resposta ao sinal, a ligação morreu.
            let is_dead = if naps {
                is_waiting && pinged.elapsed() > NAP_ANSWER
            } else {
                heard.elapsed() >= SILENCE_LIMIT
            };
            match nekoyobu_patience::read(socket, tcp, turn) {
                Ok(Some(Message::Binary(data))) => {
                    heard = Instant::now();
                    knocked = Some(heard);
                    if naps {
                        stir();
                    }
                    self.receive(&data, &mut guests, &outgoing);
                }
                Ok(Some(Message::Close(frame))) => {
                    return frame.is_some_and(|frame| frame.code == CloseCode::from(REPLACED));
                }
                Ok(Some(_)) => heard = Instant::now(),
                Ok(None) if !is_dead => {}
                Ok(None) | Err(_) => break,
            }
        }
        for gone in guests.values() {
            gone.store(true, Ordering::Relaxed);
        }
        false
    }

    fn deliver(
        &self,
        socket: &mut Socket,
        to_send: &Receiver<Outgoing>,
    ) -> tungstenite::Result<()> {
        for Outgoing { guest, mark, content } in to_send.try_iter() {
            if let Some((sealed, _)) = self.seal.close(&content, Some(mark)) {
                let labelled = [&guest.to_be_bytes()[..], &sealed].concat();
                socket.send(Message::binary(labelled))?;
            }
        }
        Ok(())
    }

    fn receive(
        &self,
        data: &[u8],
        guests: &mut HashMap<u32, Arc<AtomicBool>>,
        outgoing: &Sender<Outgoing>,
    ) {
        let Some((guest, sealed)) = data.split_first_chunk::<4>() else { return };
        let guest = u32::from_be_bytes(*guest);
        if sealed.is_empty() {
            if let Some(gone) = guests.remove(&guest) {
                gone.store(true, Ordering::Relaxed);
            }
            return;
        }
        // O que não foi lacrado com a senha some sem resposta.
        let Some((content, mark)) = self.seal.open(sealed, None) else { return };
        let gone = Arc::new(AtomicBool::new(false));
        let way = Way::Meeting { guest, mark, outgoing: outgoing.clone() };
        let line = Line { way, gone: gone.clone() };
        match Request::read(&mut content.as_slice()) {
            Ok(Some(request)) => {
                guests.insert(guest, gone);
                let _ = self.commands.send(Command::Knock(Box::new(Knock::new(request, line))));
            }
            Ok(None) => {
                let _ = line.write(&Response::Refused(Refusal::Version));
            }
            Err(_) => {}
        }
    }
}

/// Liga para todos de uma vez e fica com o primeiro em que a sala está aberta. Só um recebe o
/// pedido: dois fariam a pessoa entrar em dobro.
fn reach(servers: &[String], room: &str) -> io::Result<(String, Socket)> {
    let (sender, answers) = channel();
    for server in servers {
        let (server, room, sender) = (server.clone(), room.to_owned(), sender.clone());
        thread::spawn(move || {
            let _ = sender.send(connect(&server, &room, As::Guest).map(|socket| (server, socket)));
        });
    }
    drop(sender);
    let mut failure = io::Error::from(ErrorKind::ConnectionRefused);
    for answer in answers {
        match answer {
            Ok(found) => return Ok(found),
            // Um servidor que diz que não há sala vale mais que um que não respondeu.
            Err(error) if failure.kind() != ErrorKind::NotFound => failure = error,
            Err(_) => {}
        }
    }
    Err(failure)
}

/// Apresenta o pedido pelos pontos de encontro. Nunca devolve [`Response::Wait`]: `waiting` avisa que o anfitrião está decidindo.
///
/// Um que acha que a sala está aberta pode estar atrasado. Sem resposta ali, vale perguntar aos
/// outros antes de desistir.
pub fn knock(
    servers: &[String],
    secret: &str,
    request: &Request,
    waiting: impl Fn(),
) -> io::Result<Response> {
    let mut servers = servers.to_vec();
    let mut failure = None;
    loop {
        let mut used = None;
        let error = match knock_once(&servers, secret, request, &waiting, &mut used) {
            Err(error) if error.kind() != ErrorKind::ConnectionAborted => error,
            answer => return answer,
        };
        // A primeira resposta de quem achou a sala é a que explica melhor.
        let error = failure.take().unwrap_or(error);
        let Some(used) = used else { return Err(error) };
        servers.retain(|server| *server != used);
        if servers.is_empty() {
            return Err(error);
        }
        failure = Some(error);
    }
}

fn knock_once(
    servers: &[String],
    secret: &str,
    request: &Request,
    waiting: &impl Fn(),
    used: &mut Option<String>,
) -> io::Result<Response> {
    let seal = Seal::new(secret).ok_or(ErrorKind::InvalidInput)?;
    let room = seal.room().ok_or(ErrorKind::InvalidInput)?;
    let mut content = Vec::new();
    request.write(&mut content)?;
    let (sealed, mark) = seal.close(&content, None).ok_or(ErrorKind::InvalidInput)?;
    let (server, mut socket) = reach(servers, &room).map_err(|error| match error.kind() {
        // Só quem está na sala pode demorar. O servidor sem resposta é outra coisa.
        ErrorKind::TimedOut => ErrorKind::ConnectionRefused.into(),
        _ => error,
    })?;
    *used = Some(server);
    let mut is_waiting = false;
    socket.send(Message::binary(sealed)).map_err(failed)?;
    let mut limit = Instant::now() + 2 * TIMEOUT;
    while Instant::now() < limit {
        let sealed = match read(&mut socket).map_err(failed)? {
            Some(Message::Binary(sealed)) => sealed,
            // O anfitrião fechou a sala bem agora.
            Some(Message::Close(Some(frame))) if u16::from(frame.code) == HOST_GONE => {
                return Err(ErrorKind::NotFound.into());
            }
            Some(Message::Close(_)) => return Err(ErrorKind::ConnectionReset.into()),
            _ => continue,
        };
        let (content, _) = seal.open(&sealed, Some(mark)).ok_or(ErrorKind::InvalidData)?;
        let answer = match Response::read(&mut content.as_slice())? {
            Response::Wait => {
                waiting();
                is_waiting = true;
                limit = Instant::now() + DECISION + TIMEOUT;
                continue;
            }
            answer => answer,
        };
        let _ = socket.close(None);
        let _ = socket.flush();
        return Ok(answer);
    }
    // Quem pediu para esperar existe, só não decidiu.
    Err(if is_waiting { ErrorKind::ConnectionAborted } else { ErrorKind::TimedOut }.into())
}

/// Deixa o pedido à espera de quem está fora, em todos os servidores: o primeiro em que a pessoa
/// aparecer o entrega. `name` é de quem manda, e um recado novo troca o anterior. Sem `request`,
/// apaga o que estava lá. Devolve se algum servidor aceitou.
pub fn leave(servers: &[String], secret: &str, name: &str, request: Option<&Request>) -> bool {
    let sealed = || {
        let seal = Seal::new(secret)?;
        let mut content = Vec::new();
        let sealed = match request {
            Some(request) => {
                request.write(&mut content).ok()?;
                seal.close(&content, None)?.0
            }
            None => content,
        };
        Some((seal.room()?, sealed))
    };
    let Some((room, sealed)) = sealed() else { return false };
    let left = |server: &String| leave_at(server, &room, name, &sealed).unwrap_or(false);
    // Um que não conhece recados, ou está fora do ar, só não conta.
    servers.iter().filter(|server| left(server)).count() > 0
}

/// Deixa a cópia de um perfil neste lugar ou, vazia, a apaga. Falso se o servidor não a quis.
pub fn keep_at(server: &str, place: &str, owner: &str, sealed: &[u8]) -> io::Result<bool> {
    put(connect_to(server, &format!("vault/{place}"), As::Keeper(owner))?, sealed)
}

fn put(mut socket: Socket, sealed: &[u8]) -> io::Result<bool> {
    socket.send(Message::binary(sealed.to_vec())).map_err(failed)?;
    let limit = Instant::now() + 3 * TIMEOUT;
    while Instant::now() < limit {
        if let Some(Message::Close(frame)) = read(&mut socket).map_err(failed)? {
            return Ok(frame.is_some_and(|frame| u16::from(frame.code) == LEFT));
        }
    }
    Err(ErrorKind::TimedOut.into())
}

/// Escreve no mural desta chave, e o toma de volta se outro chegou antes.
pub fn write_at(server: &str, title: &Title, owner: &str, sealed: &[u8]) -> io::Result<bool> {
    let place = nekoyobu_deed::board_of(title.key);
    let claim = title.claim(&place, owner);
    put(connect_to(server, &format!("vault/{place}"), As::Writes(owner, &claim))?, sealed)
}

/// A que está neste lugar.
pub fn kept_at(server: &str, place: &str) -> io::Result<Vec<u8>> {
    let mut socket = connect_to(server, &format!("vault/{place}"), As::Guest)?;
    let limit = Instant::now() + 3 * TIMEOUT;
    while Instant::now() < limit {
        if let Some(Message::Binary(data)) = read(&mut socket).map_err(failed)? {
            let _ = socket.close(None);
            let _ = socket.flush();
            return Ok(data.to_vec());
        }
    }
    Err(ErrorKind::TimedOut.into())
}

fn leave_at(server: &str, room: &str, name: &str, sealed: &[u8]) -> io::Result<bool> {
    let mut socket = connect(server, room, As::Writer(name))?;
    socket.send(Message::binary(sealed.to_vec())).map_err(failed)?;
    let limit = Instant::now() + 2 * TIMEOUT;
    while Instant::now() < limit {
        match read(&mut socket).map_err(failed)? {
            // A pessoa acabou de abrir o programa, e respondeu ela mesma.
            Some(Message::Binary(_)) => {
                let _ = socket.close(None);
                let _ = socket.flush();
                return Ok(true);
            }
            Some(Message::Close(frame)) => {
                return Ok(frame.is_some_and(|frame| u16::from(frame.code) == LEFT));
            }
            _ => {}
        }
    }
    Ok(false)
}

/// Deixa estes recados para mim mesmo, em todos os servidores. Cada um troca o do mesmo lugar.
/// Devolve se algum servidor ficou com todos.
pub fn leave_notes(servers: &[String], me: &Identity, notes: &[Vec<u8>]) -> bool {
    let place = || {
        let secret = me.own_secret()?;
        let seal = Seal::new(&secret)?;
        let sealed = notes.iter().enumerate().map(|(at, note)| {
            let name = Seal::new(&format!("{secret}{at}"))?.owner()?;
            Some((name, seal.close(note, None)?.0))
        });
        Some((seal.room()?, sealed.collect::<Option<Vec<_>>>()?))
    };
    let Some((room, sealed)) = place() else { return false };
    let left = |server: &String| {
        let mut all = sealed.iter();
        all.all(|(name, note)| leave_at(server, &room, name, note).unwrap_or(false))
    };
    servers.iter().filter(|server| left(server)).count() > 0
}

/// Apaga os recados que deixei para mim mesmo. `last`: um que ainda fica, no lugar do primeiro.
pub fn sweep_notes(servers: &[String], me: &Identity, last: Option<&[u8]>) {
    /// Mais do que qualquer versão já deixou.
    const MOST: usize = 12;
    let Some(secret) = me.own_secret() else { return };
    let Some(seal) = Seal::new(&secret) else { return };
    let Some(room) = seal.room() else { return };
    for at in 0..MOST {
        let name = Seal::new(&format!("{secret}{at}")).and_then(|it| it.owner());
        let note = last.filter(|_| at == 0).and_then(|it| Some(seal.close(it, None)?.0));
        let Some(name) = name else { return };
        for server in servers {
            let _ = leave_at(server, &room, &name, note.as_deref().unwrap_or_default());
        }
    }
}

/// Lê os recados que os meus computadores deixaram, sem os tirar de lá. `None` se nenhum servidor
/// respondeu.
pub fn gather_notes(servers: &[String], me: &Identity) -> Option<Vec<Vec<u8>>> {
    let secret = me.own_secret()?;
    let seal = Seal::new(&secret)?;
    let (room, owner) = (seal.room()?, Seal::new(&format!("{secret}dono"))?.owner()?);
    let gather = |server: &String| -> io::Result<Vec<Vec<u8>>> {
        let mut socket = connect(server, &room, As::Host(&owner, newest_epoch()))?;
        let (limit, mut heard) = (Instant::now() + TIMEOUT, Instant::now());
        let mut notes = Vec::new();
        // Eles vêm logo depois de entrar, e nada diz qual é o último.
        while Instant::now() < limit && heard.elapsed() < QUIET {
            let message = match read(&mut socket) {
                Ok(message) => message,
                // Outro dispositivo meu entrou para ler também. Os recados já tinham vindo.
                Err(_) if !notes.is_empty() => break,
                Err(error) => return Err(failed(error)),
            };
            if let Some(Message::Binary(data)) = message {
                heard = Instant::now();
                notes.extend(data.get(4..).and_then(|sealed| Some(seal.open(sealed, None)?.0)));
            }
        }
        let _ = socket.close(None);
        let _ = socket.flush();
        Ok(notes)
    };
    let found: Vec<_> = servers.iter().filter_map(|server| gather(server).ok()).collect();
    (!found.is_empty()).then(|| found.concat())
}

/// Recolhe os pedidos deixados nesta porta, e os tira de lá. `pass` prova de quem ela é, e `title`, que ela sai de
/// uma chave minha.
pub fn collect(
    servers: &[String],
    secret: &str,
    pass: &str,
    title: Option<&Title>,
) -> Vec<Request> {
    let Some(seal) = Seal::new(secret) else { return Vec::new() };
    let Some(room) = seal.room() else { return Vec::new() };
    let collect = |server: &String| -> io::Result<Vec<Request>> {
        let mut socket = host(server, &room, (pass, newest_epoch()), title)?;
        let (limit, mut heard) = (Instant::now() + 2 * TIMEOUT, Instant::now());
        let mut all = Vec::new();
        while Instant::now() < limit && heard.elapsed() < QUIET {
            let Some(Message::Binary(data)) = read(&mut socket).map_err(failed)? else { continue };
            heard = Instant::now();
            let Some((number, sealed)) = data.split_first_chunk::<4>() else { continue };
            // Lido ou não, o que está ali já cumpriu o papel dele.
            let read = Message::binary([&number[..], b"lido"].concat());
            socket.send(read).map_err(failed)?;
            let content = seal.open(sealed, None);
            all.extend(content.and_then(|it| Request::read(&mut it.0.as_slice()).ok().flatten()));
        }
        let _ = socket.close(None);
        let _ = socket.flush();
        Ok(all)
    };
    servers.iter().filter_map(|server| collect(server).ok()).flatten().collect()
}

/// Se há alguém na sala desta senha. Só olha: ninguém lá fica sabendo. `None` sem resposta.
pub fn is_open(servers: &[String], secret: &str) -> Option<bool> {
    let room = Seal::new(secret)?.room()?;
    // O anfitrião atende em todos: basta o primeiro que responder.
    servers.iter().find_map(|server| match connect(server, &room, As::Guest) {
        Ok(mut socket) => {
            let _ = socket.close(None);
            let _ = socket.flush();
            Some(true)
        }
        Err(error) if error.kind() == ErrorKind::NotFound => Some(false),
        Err(_) => None,
    })
}

/// Quantos programas estão abertos agora. Só uma ligação, sem dizer de quem é. Descartar a encerra.
#[derive(Debug)]
pub struct Online {
    count: Arc<AtomicU32>,
    closed: Arc<AtomicBool>,
}

impl Drop for Online {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}

impl Online {
    /// Sem pressa de voltar: é só um número.
    const RETRY: [u64; 4] = [5, 30, 120, 300];

    pub fn open(server: String) -> Self {
        let (count, closed) = (Arc::<AtomicU32>::default(), Arc::<AtomicBool>::default());
        let (shown, is_closed) = (count.clone(), closed.clone());
        thread::spawn(move || {
            let mut failures = 0;
            while !is_closed.load(Ordering::Relaxed) {
                let start = Instant::now();
                let _ = Self::follow(&server, &shown, &is_closed);
                // Um servidor que aceita e logo desliga não é chamado sem parar.
                if start.elapsed() > SILENCE_LIMIT {
                    failures = 0;
                }
                shown.store(0, Ordering::Relaxed);
                let wait = Self::RETRY[failures.min(Self::RETRY.len() - 1)];
                failures += 1;
                let until = Instant::now() + Duration::from_secs(wait);
                while Instant::now() < until && !is_closed.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(250));
                }
            }
        });
        Self { count, closed }
    }

    /// Comigo. `None` enquanto não se sabe.
    pub fn count(&self) -> Option<u32> {
        Some(self.count.load(Ordering::Relaxed)).filter(|count| *count > 0)
    }

    fn follow(server: &str, count: &AtomicU32, closed: &AtomicBool) -> io::Result<()> {
        let request = address(server, "online").into_client_request().map_err(failed)?;
        let (mut socket, _) = call(server, request)?.map_err(failed)?;
        let (mut heard, mut pinged) = (Instant::now(), Instant::now());
        while !closed.load(Ordering::Relaxed) && heard.elapsed() < SILENCE_LIMIT {
            if pinged.elapsed() > PING_EVERY {
                pinged = Instant::now();
                if socket.send(Message::text("ping")).is_err() {
                    return Ok(());
                }
            }
            match nekoyobu_patience::read(&mut socket, tcp, Duration::from_millis(500)) {
                Ok(Some(Message::Text(text))) => {
                    heard = Instant::now();
                    if let Ok(total) = text.as_str().parse() {
                        count.store(total, Ordering::Relaxed);
                    }
                }
                Ok(Some(Message::Close(_))) | Err(_) => return Ok(()),
                Ok(_) => {}
            }
        }
        let _ = socket.close(None);
        let _ = socket.flush();
        Ok(())
    }
}

/// A hora e a assinatura deste resumo, nos cabeçalhos de uma recusa. `None` se o servidor não carimba.
pub fn stamp(server: &str, hash: &str) -> Option<(u64, String)> {
    signed(server, &format!("stamp/{hash}"))
}

fn signed(server: &str, path: &str) -> Option<(u64, String)> {
    let request = address(server, path).into_client_request().ok()?;
    let Err(tungstenite::HandshakeError::Failure(tungstenite::Error::Http(answer))) =
        call(server, request).ok()?
    else {
        return None;
    };
    let header = |name| header(answer.headers(), name);
    Some((header("-Time")?.parse().ok()?, header("-Signature")?.to_owned()))
}

/// Pede a certidão de uma conta: desde quando ela existe. `None` sem resposta, ou se esta rede já pediu muitas hoje.
pub fn birth(server: &str, born: &str) -> Option<(u64, String)> {
    signed(server, &format!("birth/{born}"))
}

/// Confere se o servidor existe e é um ponto de encontro. Demora até alguns segundos.
pub fn check(server: &str) -> bool {
    let server = server.to_owned();
    let (sender, answer) = channel();
    thread::spawn(move || {
        // Uma sala que ninguém criou: o servidor certo responde que ela não existe.
        let empty = Seal::new(&random_owner().unwrap_or_default()).and_then(|seal| seal.room());
        let answer = empty.map(|room| connect(&server, &room, As::Guest));
        let is_right = answer
            .is_some_and(|answer| answer.is_err_and(|error| error.kind() == ErrorKind::NotFound));
        let _ = sender.send(is_right);
    });
    answer.recv_timeout(3 * TIMEOUT).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um bloqueio de segundos não é a cota do dia: com ela, a porta espera dez minutos.
    #[test]
    fn a_short_block_is_not_the_end_of_the_day() {
        let of = |status: u16, all: &[(&'static str, &str)]| {
            let mut headers = tungstenite::http::HeaderMap::new();
            for (name, value) in all {
                headers.insert(*name, value.parse().unwrap());
            }
            refusal(status, &headers)
        };
        assert_eq!(of(429, &[("retry-after", "9")]), ErrorKind::ConnectionRefused);
        assert_eq!(of(429, &[("retry-after", "40000")]), ErrorKind::QuotaExceeded);
        assert_eq!(of(429, &[]), ErrorKind::QuotaExceeded);
        assert_eq!(of(429, &[("x-neko", "1")]), ErrorKind::ConnectionRefused);
        assert_eq!(of(404, &[("x-neko", "1")]), ErrorKind::NotFound);
        assert_eq!(of(404, &[]), ErrorKind::ConnectionRefused);
    }

    #[test]
    #[ignore = "liga para um site da internet"]
    fn encrypted_connection_reaches_the_internet() {
        // Não é um ponto de encontro, mas responder já prova a conexão cifrada.
        let error = connect("developers.cloudflare.com", &"a".repeat(64), As::Guest).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::ConnectionRefused, "{error}");
        let wrong = connect("wrong.host.badssl.com", &"a".repeat(64), As::Guest).unwrap_err();
        assert_eq!(wrong.kind(), ErrorKind::Other, "certificado errado aceito");
    }
}
