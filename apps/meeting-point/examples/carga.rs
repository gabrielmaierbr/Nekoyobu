//! Muita gente ao mesmo tempo no ponto de encontro: quanto demora entrar, e quanto demora achar alguém.
//!
//! ```text
//! cargo run --release -p nekoyobu-encontro --example carga -- 127.0.0.1:8787 3000
//! ```

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio::sync::{Barrier, Semaphore};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{Error, Message};

/// Salas em que cada pessoa atende: a porta dos amigos e duas salas ou servidores.
const DOORS: u32 = 3;
const LASTS: Duration = Duration::from_secs(30);
/// Cada uma procura alguém a cada tanto. O programa de verdade procura bem menos.
const LOOKS: Duration = Duration::from_secs(10);

type Socket = WebSocketStream<TcpStream>;

async fn open(
    server: &str,
    path: &str,
    headers: &[(&'static str, String)],
) -> Result<Socket, Error> {
    let mut request = format!("ws://{server}/v1/{path}").into_client_request()?;
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    let stream = TcpStream::connect(server).await?;
    let config = WebSocketConfig::default().read_buffer_size(1024).write_buffer_size(0);
    Ok(tokio_tungstenite::client_async_with_config(request, stream, Some(config)).await?.0)
}

fn room(person: u32, door: u32) -> String {
    format!("room/{:064x}", u64::from(person) << 8 | u64::from(door))
}

/// Atende: devolve a quem bate o que ele mandou.
async fn attend(
    server: String,
    person: u32,
    door: u32,
    ready: Arc<Barrier>,
    slots: Arc<Semaphore>,
) {
    let slot = slots.acquire().await.unwrap();
    let owner = [("X-Neko-Owner", format!("{person:064x}")), ("X-Neko-Epoch", "1".to_owned())];
    let mut socket = open(&server, &room(person, door), &owner).await.expect("atender");
    drop(slot);
    ready.wait().await;
    let mut ping = tokio::time::interval(Duration::from_secs(25));
    loop {
        tokio::select! {
            _ = ping.tick() => socket.send(Message::text("ping")).await.expect("sinal"),
            message = socket.next() => match message {
                Some(Ok(Message::Binary(data))) if data.len() > 4 => {
                    socket.send(Message::Binary(data)).await.expect("responder");
                }
                Some(Ok(_)) => {}
                other => panic!("o anfitrião caiu: {other:?}"),
            },
        }
    }
}

async fn be_counted(
    server: String,
    ready: Arc<Barrier>,
    slots: Arc<Semaphore>,
    seen: Arc<AtomicU32>,
) {
    let slot = slots.acquire().await.unwrap();
    let mut socket = open(&server, "online", &[]).await.expect("ser contado");
    drop(slot);
    ready.wait().await;
    loop {
        socket.send(Message::text("ping")).await.expect("sinal");
        match socket.next().await {
            Some(Ok(Message::Text(count))) => {
                seen.fetch_max(count.as_str().parse().unwrap(), Ordering::Relaxed);
            }
            other => panic!("quem conta caiu: {other:?}"),
        }
        tokio::time::sleep(Duration::from_secs(25)).await;
    }
}

/// Bate na porta de alguém, e espera a resposta.
async fn knock(server: &str, person: u32, door: u32) -> Result<Duration, String> {
    let start = Instant::now();
    let mut socket = open(server, &room(person, door), &[]).await.map_err(|it| it.to_string())?;
    let words = vec![7; 2000];
    socket.send(Message::binary(words.clone())).await.map_err(|it| it.to_string())?;
    match tokio::time::timeout(Duration::from_secs(10), socket.next()).await {
        Ok(Some(Ok(Message::Binary(data)))) if data == words => Ok(start.elapsed()),
        other => Err(format!("{other:?}")),
    }
}

#[tokio::main]
async fn main() {
    let mut args = std::env::args().skip(1);
    let server = args.next().expect("o endereço do servidor");
    let people: u32 = args.next().and_then(|it| it.parse().ok()).unwrap_or(3000);
    let ready = Arc::new(Barrier::new((people * (DOORS + 1) + 1) as usize));
    // Todos abrem o programa juntos, e ainda assim a fila do sistema tem um tamanho.
    let slots = Arc::new(Semaphore::new(200));
    let seen = Arc::new(AtomicU32::new(0));
    let start = Instant::now();
    for person in 0..people {
        for door in 0..DOORS {
            tokio::spawn(attend(server.clone(), person, door, ready.clone(), slots.clone()));
        }
        tokio::spawn(be_counted(server.clone(), ready.clone(), slots.clone(), seen.clone()));
    }
    tokio::time::timeout(Duration::from_secs(60), ready.wait()).await.expect("nem todos entraram");
    println!("{} ligações abertas em {:?}", people * (DOORS + 1), start.elapsed());

    let start = Instant::now();
    let all: Vec<_> = (0..people)
        .map(|person| {
            let server = server.clone();
            tokio::spawn(async move {
                let mut results = Vec::new();
                let first = LOOKS * (person % 100) / 100;
                tokio::time::sleep(first).await;
                let mut other = person;
                while start.elapsed() < LASTS {
                    other = (other.wrapping_mul(1_664_525).wrapping_add(1_013_904_223)) % people;
                    results.push(knock(&server, other, person % DOORS).await);
                    tokio::time::sleep(LOOKS).await;
                }
                results
            })
        })
        .collect();
    let (mut times, mut failures) = (Vec::new(), Vec::new());
    for one in all {
        for result in one.await.expect("quem batia caiu") {
            match result {
                Ok(time) => times.push(time),
                Err(error) => failures.push(error),
            }
        }
    }
    times.sort_unstable();
    let at = |part: usize| times[(times.len() - 1) * part / 100];
    println!("{} pedidos atendidos, {} falharam", times.len(), failures.len());
    println!("metade em {:?}, 99% em {:?}, o pior em {:?}", at(50), at(99), at(100));
    println!("online, segundo o servidor: {}", seen.load(Ordering::Relaxed));
    failures.iter().take(3).for_each(|failure| println!("  {failure}"));
    assert!(failures.is_empty() && at(99) < Duration::from_secs(1));
}
