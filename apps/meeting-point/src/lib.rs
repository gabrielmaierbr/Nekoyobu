//! O ponto de encontro em um computador próprio. Faz o mesmo que o da Cloudflare, em
//! `meeting-point/src/index.js`, e os programas não percebem a diferença: ao mudar um, mudar o outro, e o dos
//! testes, em `crates/meeting-point`.
//!
//! Apresenta quem quer entrar a quem criou a sala, e sai do caminho. As mensagens chegam lacradas com a senha do
//! convite, que nunca passa por aqui.
//!
//! Fica atrás do Caddy, que cuida do HTTPS e conta de onde cada ligação vem. Ver `docker/LEIA-ME.txt`.

mod stamp;
mod state;
mod store;

use std::io;
use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::Receiver;
use tokio::time::{sleep_until, timeout};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::server::{ErrorResponse, Request, Response};
use tokio_tungstenite::tungstenite::http::{HeaderMap, StatusCode};
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error, Message};

pub use stamp::Stamper;
use state::{EXPIRED, MAX_MESSAGE, MAX_VAULT, Out, Role, State, TOO_MUCH, Visitor};
use store::Store;

/// Até dizer a que veio, e até aceitar o que mandamos.
const GREETING: Duration = Duration::from_secs(10);
/// O anfitrião tem dois minutos para decidir sobre quem chega.
const GUEST_LIMIT: Duration = Duration::from_secs(3 * 60);
/// Quem só deixa ou lê algo.
const ERRAND: Duration = Duration::from_secs(60);
/// O programa dá sinal a cada 25 segundos a quem o conta.
const SILENCE: Duration = Duration::from_secs(90);
const SWEEP: Duration = Duration::from_secs(60);
/// O começo de um pedido, com os cabeçalhos.
const MAX_HEAD: usize = 8 * 1024;
const HELLO: &str = "Ponto de encontro do Nekoyobu\n";

pub struct Setup {
    pub address: SocketAddr,
    /// Onde guardar. Sem uma, só na memória.
    pub folder: Option<PathBuf>,
    /// Sem ela, não carimba.
    pub stamper: Option<Stamper>,
    /// Ligações ao mesmo tempo. Acima disto, recusa.
    pub most: usize,
}

pub struct Server {
    listener: TcpListener,
    state: Arc<State>,
    most: usize,
}

impl Server {
    /// # Errors
    /// Quando a porta está ocupada, ou a pasta não pode ser escrita.
    pub async fn open(setup: Setup) -> io::Result<Self> {
        let store = Store::open(setup.folder.as_deref()).map_err(io::Error::other)?;
        let state = Arc::new(State::new(store, setup.stamper)?);
        Ok(Self { listener: TcpListener::bind(setup.address).await?, state, most: setup.most })
    }

    /// # Errors
    /// Quando o sistema não sabe dizer.
    pub fn address(&self) -> io::Result<SocketAddr> {
        self.listener.local_addr()
    }

    /// Atende para sempre.
    pub async fn run(self) {
        let state = self.state.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(SWEEP).await;
                state.sweep();
            }
        });
        let places = Arc::new(tokio::sync::Semaphore::new(self.most));
        loop {
            let (stream, from) = match self.listener.accept().await {
                Ok(new) => new,
                // Sem mais arquivos para abrir: espera alguém sair, em vez de girar à toa.
                Err(_) => {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                    continue;
                }
            };
            let Ok(place) = places.clone().try_acquire_owned() else { continue };
            let state = self.state.clone();
            tokio::spawn(async move {
                attend(stream, from.ip(), &state).await;
                drop(place);
            });
        }
    }
}

/// Uma rede que caiu sem avisar é percebida em uns dois minutos, sem gastar quase nada.
fn watch(stream: &TcpStream) {
    let keep = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(60))
        .with_interval(Duration::from_secs(20));
    let _ = socket2::SockRef::from(stream).set_tcp_keepalive(&keep);
    let _ = stream.set_nodelay(true);
}

/// O começo do pedido, sem o tirar da fila. `None` se não veio inteiro.
async fn head(stream: &TcpStream) -> Option<String> {
    let mut buffer = vec![0; MAX_HEAD];
    let mut known = 0;
    loop {
        let len = stream.peek(&mut buffer).await.ok()?;
        if buffer[..len].windows(4).any(|it| it == b"\r\n\r\n") {
            return Some(String::from_utf8_lossy(&buffer[..len]).to_ascii_lowercase());
        }
        if len == 0 || len == MAX_HEAD {
            return None;
        }
        // Espiar devolve na hora o que já se viu.
        if len == known {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        known = len;
    }
}

/// De onde a pessoa vem. Só quem está neste computador ou na rede dele, como o Caddy, conta por outro.
fn visitor(headers: &HeaderMap, from: IpAddr) -> (IpAddr, bool) {
    let from = from.to_canonical();
    let is_near = match from {
        IpAddr::V4(ip) => ip.is_loopback() || ip.is_private(),
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    };
    let told = headers.get("X-Forwarded-For").and_then(|it| it.to_str().ok());
    let told = told.and_then(|all| all.rsplit(',').next()?.trim().parse::<IpAddr>().ok());
    match told.filter(|_| is_near) {
        Some(ip) => (ip.to_canonical(), false),
        None => (from, from.is_loopback() && !headers.contains_key("X-Forwarded-For")),
    }
}

/// Em IPv6 uma casa tem uma faixa inteira de endereços, e trocaria de um para outro à vontade.
fn network_of(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(ip) => ip.to_string(),
        IpAddr::V6(ip) => {
            let [a, b, c, d, ..] = ip.segments();
            format!("{a:x}:{b:x}:{c:x}:{d:x}")
        }
    }
}

/// O que o programa mandou neste cabeçalho, com um nome ou com o outro.
fn said<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let mut names = brand::ALL.iter().map(|brand| format!("{}-{name}", brand.header));
    names.find_map(|name| headers.get(name)?.to_str().ok())
}

fn is_number(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|it| matches!(it, b'0'..=b'9' | b'a'..=b'f'))
}

fn refuse(status: StatusCode, extra: &[(&str, String)]) -> ErrorResponse {
    let mut answer = ErrorResponse::new(None);
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    for brand in brand::ALL {
        let mut put = |name: String, value: &str| {
            if let (Ok(name), Ok(value)) =
                (name.parse::<tokio_tungstenite::tungstenite::http::HeaderName>(), value.parse())
            {
                headers.insert(name, value);
            }
        };
        put(brand.header.to_owned(), "1");
        extra.iter().for_each(|(name, value)| put(format!("{}-{name}", brand.header), value));
    }
    headers.insert(
        "Cache-Control",
        tokio_tungstenite::tungstenite::http::HeaderValue::from_static("no-store"),
    );
    answer
}

fn admit(
    request: &Request,
    from: IpAddr,
    state: &State,
) -> Result<(Visitor, Receiver<Out>), ErrorResponse> {
    let headers = request.headers();
    let (ip, is_test) = visitor(headers, from);
    let network = if is_test {
        // Só nos testes a rede vem de quem pede.
        headers.get("X-Test-Network").and_then(|it| it.to_str().ok()).map(str::to_owned)
    } else {
        Some(network_of(ip))
    };
    let fail = |status| refuse(status, &[]);
    if !is_test && !network.as_deref().is_none_or(|network| state.may_call(network)) {
        return Err(fail(StatusCode::TOO_MANY_REQUESTS));
    }
    let path = request.uri().path().strip_prefix("/v1/").unwrap_or_default();
    if path == "online" {
        return Ok(state.count_in());
    }
    let (kind, number) = path.split_once('/').unwrap_or_default();
    if !is_number(number) {
        return Err(fail(StatusCode::NOT_FOUND));
    }
    let owner = said(headers, "Owner");
    if owner.is_some_and(|owner| !is_number(owner)) {
        return Err(fail(StatusCode::BAD_REQUEST));
    }
    let admitted = match kind {
        "stamp" => {
            let stamp = state.stamp(number);
            let extra = stamp.map(|(time, proof)| [("Time", time), ("Signature", proof)]);
            return Err(refuse(StatusCode::NOT_FOUND, extra.as_ref().map_or(&[], |it| &it[..])));
        }
        "birth" => {
            let Some((time, proof)) = state.birth(number, network.as_deref()) else {
                return Err(fail(StatusCode::TOO_MANY_REQUESTS));
            };
            return Err(refuse(StatusCode::NOT_FOUND, &[("Time", time), ("Signature", proof)]));
        }
        "vault" => state.open_vault(number, (owner, said(headers, "Claim")), network),
        "room" => match owner {
            Some(owner) => {
                let epoch = said(headers, "Epoch").and_then(|epoch| epoch.parse().ok());
                let epoch = epoch.ok_or_else(|| fail(StatusCode::BAD_REQUEST))?;
                let claim = said(headers, "Claim");
                state.host(number, (owner, claim), epoch, said(headers, "Keep").is_some())
            }
            None => {
                let letter = said(headers, "Letter").filter(|letter| is_number(letter));
                state.visit(number, letter, network.as_deref())
            }
        },
        _ => Err(StatusCode::NOT_FOUND),
    };
    admitted.map_err(fail)
}

async fn attend(mut stream: TcpStream, from: IpAddr, state: &State) {
    watch(&stream);
    let Ok(Some(head)) = timeout(GREETING, head(&stream)).await else { return };
    if !head.contains("upgrade: websocket") {
        // Alguém com um navegador, ou a verificação de saúde.
        let answer = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\
             Connection: close\r\n\r\n{HELLO}",
            HELLO.len()
        );
        // Fechar com algo por ler cortaria a resposta.
        let mut asked = vec![0; MAX_HEAD];
        let _ = stream.try_read(&mut asked);
        let _ = timeout(GREETING, stream.write_all(answer.as_bytes())).await;
        let _ = stream.shutdown().await;
        return;
    }
    let mut admitted = None;
    #[allow(clippy::result_large_err)] // A biblioteca pede este tipo.
    let check = |request: &Request, answer: Response| {
        admitted = Some(admit(request, from, state)?);
        Ok(answer)
    };
    // Milhares de ligações paradas: cada uma ocupa pouco.
    let config = WebSocketConfig::default()
        .read_buffer_size(2 * 1024)
        .write_buffer_size(0)
        .max_write_buffer_size(4 * MAX_VAULT)
        .max_message_size(Some(MAX_VAULT + 1024))
        .max_frame_size(Some(MAX_VAULT + 1024));
    let socket = tokio_tungstenite::accept_hdr_async_with_config(stream, check, Some(config));
    let socket = timeout(GREETING, socket).await;
    let Some((visitor, out)) = admitted else { return };
    if let Ok(Ok(socket)) = socket {
        serve(socket, &visitor, out, state).await;
    }
    state.leave(&visitor);
}

type Socket = WebSocketStream<TcpStream>;

/// Manda sem prender a vez: quem não lê o que recebe é desligado.
async fn send(socket: &mut Socket, message: Message) -> bool {
    matches!(timeout(GREETING, socket.send(message)).await, Ok(Ok(())))
}

async fn hang_up(socket: &mut Socket, code: u16) {
    let frame = CloseFrame { code: code.into(), reason: "".into() };
    if !send(socket, Message::Close(Some(frame))).await {
        return;
    }
    // Fechar com algo por ler corta a ligação, e o motivo se perde no caminho. Antes, espera a resposta.
    let rest = async { while let Some(Ok(_)) = socket.next().await {} };
    let _ = timeout(Duration::from_secs(2), rest).await;
}

async fn serve(mut socket: Socket, visitor: &Visitor, mut out: Receiver<Out>, state: &State) {
    let born = Instant::now();
    let mut heard = born;
    let mut sent = 0;
    loop {
        let limit = match visitor.role {
            Role::Host => None,
            Role::Guest { .. } => Some(born + GUEST_LIMIT),
            Role::Writer { .. } | Role::Vault { .. } => Some(born + ERRAND),
            Role::Counted => Some(heard + SILENCE),
        };
        let wait = async {
            match limit {
                Some(limit) => sleep_until(limit.into()).await,
                None => std::future::pending().await,
            }
        };
        let message = tokio::select! {
            order = out.recv() => {
                let is_fine = match order {
                    Some(Out::Data(data)) => send(&mut socket, Message::binary(data)).await,
                    Some(Out::Count(total)) => {
                        send(&mut socket, Message::text(total.to_string())).await
                    }
                    Some(Out::Close(code)) => return hang_up(&mut socket, code).await,
                    None => false,
                };
                if is_fine { continue } else { return }
            }
            () = wait => return hang_up(&mut socket, EXPIRED).await,
            message = socket.next() => message,
        };
        heard = Instant::now();
        let data = match message {
            Some(Ok(Message::Binary(data))) => data,
            Some(Ok(Message::Text(text))) => {
                if text.as_str() == "ping" {
                    let answer = match visitor.role {
                        Role::Counted => state.online().to_string(),
                        _ => "pong".to_owned(),
                    };
                    if !send(&mut socket, Message::text(answer)).await {
                        return;
                    }
                } else if matches!(visitor.role, Role::Counted) {
                    return hang_up(&mut socket, TOO_MUCH).await;
                }
                continue;
            }
            Some(Ok(Message::Close(_))) | Some(Err(Error::ConnectionClosed)) | None => return,
            Some(Ok(_)) => continue,
            Some(Err(Error::Capacity(_))) => return hang_up(&mut socket, TOO_MUCH).await,
            Some(Err(_)) => return,
        };
        sent += 1;
        let most = if matches!(visitor.role, Role::Vault { .. }) { MAX_VAULT } else { MAX_MESSAGE };
        let code = if data.len() > most {
            Some(TOO_MUCH)
        } else {
            state.pass(visitor, sent, data.to_vec())
        };
        if let Some(code) = code {
            // Sai já da conta, sem esperar que ele se despeça.
            state.leave(visitor);
            return hang_up(&mut socket, code).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_neighbour_speaks_for_others() {
        let mut headers = HeaderMap::new();
        let ip = |text: &str| text.parse::<IpAddr>().unwrap();
        assert_eq!(visitor(&headers, ip("127.0.0.1")), (ip("127.0.0.1"), true));
        assert_eq!(visitor(&headers, ip("198.51.100.7")), (ip("198.51.100.7"), false));
        headers.insert("X-Forwarded-For", "192.0.2.1, 203.0.113.5".parse().unwrap());
        assert_eq!(visitor(&headers, ip("172.18.0.1")), (ip("203.0.113.5"), false));
        assert_eq!(visitor(&headers, ip("::ffff:127.0.0.1")), (ip("203.0.113.5"), false));
        // Quem chega de fora não escolhe de onde vem.
        assert_eq!(visitor(&headers, ip("198.51.100.7")), (ip("198.51.100.7"), false));
        headers.insert("X-Forwarded-For", "nada".parse().unwrap());
        assert!(!visitor(&headers, ip("127.0.0.1")).1);
    }

    #[test]
    fn a_house_is_one_network() {
        let of = |text: &str| network_of(text.parse().unwrap());
        assert_eq!(of("2001:db8:1:2::9"), of("2001:db8:1:2:3:4:5:6"));
        assert_ne!(of("2001:db8:1:2::9"), of("2001:db8:1:3::9"));
        assert_eq!(of("203.0.113.5"), "203.0.113.5");
    }
}
