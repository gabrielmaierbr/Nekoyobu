//! O robô da rádio, dentro do próprio programa. Entra no servidor com uma chave só dele, e o som do Aeri aparece na barra de música de quem está no canal.

use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_audio::ScreenSound;
use nekoyobu_hub::{Address, Ask, BotKey, Client, Event, Music, Phase, Piece, Post, Sleeve};
use nekoyobu_network::PublicKey;

use crate::radio::Fault;

const TURN: Duration = Duration::from_millis(20);
/// Quanto se espera ele entrar, e o servidor aceitar o som.
const ENTERS: Duration = Duration::from_secs(12);
const ACCEPTS: Duration = Duration::from_secs(5);

/// O que aparece na barra.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bill {
    pub title: String,
    pub next: Vec<String>,
    /// A capa e a letra. Parada, também o ponto.
    pub sleeve: Sleeve,
    /// Quando ela teria começado, para estar no ponto em que está.
    pub began: Option<Instant>,
}

impl Bill {
    fn sleeve(&self) -> Box<Sleeve> {
        let at = self.began.map(|it| u64::try_from(it.elapsed().as_millis()).unwrap_or(0));
        Box::new(Sleeve { at: at.unwrap_or(self.sleeve.at), ..self.sleeve.clone() })
    }
}

enum Order {
    Play(Bill),
    Say(i64, String),
}

#[derive(Debug, PartialEq)]
pub enum News {
    /// Alguém clicou em pular: é um voto.
    Skip(PublicKey),
    /// Alguém parou a música, ou não deu.
    Over(Option<Fault>),
}

pub struct Booth {
    orders: Sender<Order>,
    news: Receiver<News>,
}

impl Booth {
    /// `voice`: o canal em que toca. `process`: de quem é o som.
    pub fn open(address: Address, key: BotKey, voice: i64, process: u32) -> Self {
        let ((orders, taken), (tell, news)) = (channel(), channel());
        thread::spawn(move || {
            if let Err(why) = serve(address, &key, (voice, process), &taken, &tell) {
                let _ = tell.send(News::Over(why));
            }
        });
        Self { orders, news }
    }

    /// Começa a tocar, ou muda o que a barra mostra.
    pub fn play(&self, bill: Bill) {
        let _ = self.orders.send(Order::Play(bill));
    }

    pub fn say(&self, channel: i64, text: String) {
        let _ = self.orders.send(Order::Say(channel, text));
    }

    pub fn news(&self) -> Option<News> {
        self.news.try_recv().ok()
    }
}

fn now() -> u64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0, |it| u64::try_from(it.as_millis()).unwrap_or(0))
}

/// Até ninguém mais mandar nada. O erro é por que parou antes disso.
fn serve(
    address: Address,
    key: &BotKey,
    (voice, process): (i64, u32),
    orders: &Receiver<Order>,
    tell: &Sender<News>,
) -> Result<(), Option<Fault>> {
    let me = || key.key().ok_or(Some(Fault::Refused));
    let (mine, public) = (me()?, me()?.public());
    let client = Client::open(address, me()?, String::new(), Some(key.server), None);
    let music = |bill: &Bill| Music {
        voice,
        by: public,
        title: bill.title.clone(),
        sha256: String::new(),
        size: 0,
        lasts: 0,
        at: 0,
        live: true,
        next: bill.next.clone(),
        skips: true,
        sleeve: Some(bill.sleeve()),
    };
    let start = Instant::now();
    let mut bill: Option<Bill> = None;
    let mut sound: Option<(ScreenSound, Receiver<Vec<u8>>)> = None;
    // Quando contei ao servidor que toca, e se já o vi na lista.
    let (mut told, mut is_seen): (Option<Instant>, bool) = (None, false);
    let (mut packets, mut said, mut ticket) = (Vec::new(), Vec::new(), 0);
    loop {
        loop {
            match orders.try_recv() {
                Ok(Order::Play(new)) => {
                    if bill.as_ref() != Some(&new) {
                        if told.is_some() {
                            client.ask(Ask::Play(music(&new)));
                        }
                        bill = Some(new);
                    }
                }
                Ok(Order::Say(channel, text)) => said.push((channel, text)),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if told.is_some() {
                        client.ask(Ask::Stop { voice });
                        // O pedido ainda precisa sair.
                        thread::sleep(Duration::from_millis(400));
                    }
                    return Ok(());
                }
            }
        }
        while let Some(event) = client.poll() {
            match event {
                Event::Skipped(at, by) if at == voice => drop(tell.send(News::Skip(by))),
                Event::Trouble(_) if told.is_some() && !is_seen => {
                    return Err(Some(Fault::NoPlace));
                }
                _ => {}
            }
        }
        let (phase, is_shown) = client.with(|it| {
            let is_it = |it: &Music| it.live && it.voice == voice && it.by == public;
            (it.phase, it.musics.iter().any(|(it, _)| is_it(it)))
        });
        if phase.is_over() {
            return Err(Some(Fault::Refused));
        }
        let is_open = phase == Phase::Open;
        if !is_open {
            if start.elapsed() > ENTERS && told.is_none() && bill.is_some() {
                return Err(Some(Fault::Refused));
            }
            // Ao voltar, conta de novo.
            (told, is_seen) = (None, false);
            packets.clear();
            thread::sleep(TURN);
            continue;
        }
        for (channel, text) in said.drain(..) {
            ticket += 1;
            let post = Post::write(&mine, key.server, (channel, now()), text, Vec::new());
            client.ask(Ask::Say { ticket, post });
        }
        if let Some(bill) = &bill {
            if told.is_none() {
                told = Some(Instant::now());
                client.ask(Ask::Play(music(bill)));
            }
            if sound.is_none() {
                let (send, heard) = channel();
                let send = move |_, packet: &[u8]| drop(send.send(packet.to_vec()));
                let opened = ScreenSound::programs(&[process], send);
                sound = Some((opened.map_err(|_| Some(Fault::NoSound))?, heard));
            }
            is_seen |= is_shown;
            if is_seen && !is_shown {
                return Err(None);
            }
            if !is_seen && told.is_some_and(|it| it.elapsed() > ACCEPTS) {
                return Err(Some(Fault::NoPlace));
            }
        }
        if let Some((sound, heard)) = &sound {
            if sound.has_failed() {
                return Err(Some(Fault::NoSound));
            }
            packets.extend(heard.try_iter());
            while packets.len() >= Piece::PACKETS {
                let rest = packets.split_off(Piece::PACKETS);
                let piece = Piece(std::mem::replace(&mut packets, rest));
                if is_seen {
                    client.ask(Ask::Sound { voice, piece: piece.write() });
                }
            }
        }
        thread::sleep(TURN);
    }
}

/// A chave do robô de cada servidor, em um arquivo só deste computador.
pub mod keys {
    use std::path::Path;

    use super::{BotKey, PublicKey};

    const NAME: &str = "robos.txt";

    pub fn find(folder: &Path, server: PublicKey) -> Option<BotKey> {
        // Também a que alguém entregou, ao lado do programa.
        let beside = std::env::current_exe().ok()?.parent()?.join("Aeri").join("chave.txt");
        [folder.join(NAME), beside].iter().find_map(|path| {
            let text = std::fs::read_to_string(path).ok()?;
            text.lines()
                .rev()
                .filter_map(|it| it.trim().parse().ok())
                .find(|it: &BotKey| it.server == server)
        })
    }

    pub fn save(folder: &Path, key: &BotKey) -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        let path = folder.join(NAME);
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        std::fs::write(path, format!("{old}{key}\n"))
    }
}
