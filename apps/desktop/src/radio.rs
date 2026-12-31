//! O Aeri escondido, com um perfil só dele e sem conta, tocando o que se pede no chat da chamada. Fala com o controle remoto dele, que só atende este computador.

use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_i18n::RadioTexts;
use nekoyobu_links::Song as Hit;
use serde::Deserialize;
use serde_json::{Value, json};
use tungstenite::{Message, WebSocket, client};

const PLACE: SocketAddr = SocketAddr::new(std::net::IpAddr::V4(Ipv4Addr::LOCALHOST), 26540);
/// Quanto se espera ele abrir.
const OPENS: Duration = Duration::from_secs(25);
/// Depois de pôr uma música, quanto se espera ela começar sozinha antes de mandar tocar.
const STARTS: Duration = Duration::from_millis(1500);
const TURN: Duration = Duration::from_millis(100);
/// Quanto uma música leva, no máximo, para entrar na fila dele.
const ENTERS: Duration = Duration::from_secs(6);
const HUSHES: Duration = Duration::from_millis(500);

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Song {
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub cover_url: Option<String>,
}

/// O que ele conta de si.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Now {
    #[serde(flatten)]
    pub song: Song,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub up_next: Vec<Song>,
    /// Em segundos inteiros, como a duração.
    #[serde(default)]
    pub position: u64,
    #[serde(default)]
    pub duration: u64,
    /// Quando o segundo de agora começou.
    #[serde(skip)]
    pub beat: Option<Instant>,
}

/// Por que a rádio não ligou, ou parou.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    Missing,
    /// Falta no Windows o componente da Microsoft sem o qual o Aeri não abre. A GPL não deixa levá-lo
    /// junto com ele.
    NoRuntime,
    /// O Aeri da pessoa já usa o único endereço do controle remoto.
    Busy,
    NoAnswer,
    Closed,
    /// O robô não entrou no servidor.
    Refused,
    /// Entrou, e não pôde tocar.
    NoPlace,
    NoSound,
}

impl Fault {
    pub const fn words(self, t: &RadioTexts) -> &'static str {
        match self {
            Self::Missing => t.missing,
            Self::NoRuntime => t.no_runtime,
            Self::Busy => t.busy,
            Self::NoAnswer => t.no_answer,
            Self::Closed => t.closed,
            Self::Refused => t.refused,
            Self::NoPlace => t.no_place,
            Self::NoSound => t.no_sound,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Opening,
    On(Now),
    Over(Fault),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Order {
    Play(String),
    Next,
    Back,
    Pause,
    Volume(u8),
}

pub struct Radio {
    child: Child,
    #[cfg(windows)]
    _tie: Option<nekoyobu_window::Tie>,
    orders: Sender<Order>,
    state: Arc<Mutex<State>>,
    /// Os pedidos, um de cada vez, na ordem em que chegaram.
    asks: Sender<Ask>,
    found: Receiver<Found>,
    /// Se quem está neste computador o ouve direto dele.
    is_aloud: Arc<AtomicBool>,
}

/// O que alguém pediu.
pub enum Ask {
    /// Põe na fila a música com este código.
    Song(String),
    /// Procura pelo nome, e põe na fila a que mais parece.
    Find(String),
    /// Só procura.
    Look(String),
}

/// No que deu.
pub enum Found {
    /// Entrou, neste lugar da fila. Zero: é a que toca agora.
    Queued(usize, Song),
    Listed(Vec<Hit>),
    Nothing,
    /// O site ou o Aeri não respondeu.
    Silent,
}

impl Now {
    /// Em que milésimo está.
    pub fn at(&self) -> u64 {
        let since = self.beat.filter(|_| self.playing).map_or(0, |it| it.elapsed().as_millis());
        // Se ele demorar a contar o segundo seguinte, não passa muito dele.
        self.position * 1000 + u64::try_from(since.min(1500)).unwrap_or(0)
    }

    /// Chegou ao fim sozinha, e nada veio depois.
    pub const fn has_ended(&self) -> bool {
        !self.playing && self.duration > 0 && self.position + 1 >= self.duration
    }

    /// Quantas vezes esta música está nele, tocando ou na fila.
    fn count(&self, id: &str) -> usize {
        let next = self.up_next.iter().filter(|it| it.id.as_deref() == Some(id)).count();
        next + usize::from(self.song.id.as_deref() == Some(id))
    }
}

/// Um pedido até o fim: o seguinte só começa depois que este entra na fila.
fn serve(ask: Ask, orders: &Sender<Order>, state: &Mutex<State>) -> Found {
    let now = || if let State::On(now) = &*lock(state) { now.clone() } else { Now::default() };
    let search = |words: &str| nekoyobu_links::Reader::default().songs(words);
    let id = match ask {
        Ask::Look(words) => {
            return match search(&words) {
                None => Found::Silent,
                Some(all) if all.is_empty() => Found::Nothing,
                Some(all) => Found::Listed(all),
            };
        }
        Ask::Song(id) => id,
        Ask::Find(words) => match search(&words).map(|all| all.into_iter().next()) {
            None => return Found::Silent,
            Some(None) => return Found::Nothing,
            Some(Some(first)) => first.id,
        },
    };
    let (before, since) = (now().count(&id), Instant::now());
    if orders.send(Order::Play(id.clone())).is_err() {
        return Found::Silent;
    }
    while since.elapsed() < ENTERS {
        let now = now();
        if now.count(&id) > before {
            let at = now.up_next.iter().rposition(|it| it.id.as_ref() == Some(&id));
            let song = at.map_or_else(|| now.song.clone(), |at| now.up_next[at].clone());
            return Found::Queued(at.map_or(0, |at| at + 1), song);
        }
        thread::sleep(TURN);
    }
    Found::Silent
}

impl Radio {
    /// `data`: onde fica o perfil dele. Nunca é o do Aeri que a pessoa usa.
    pub fn open(data: &Path) -> Result<Self, Fault> {
        // O controle remoto tem um endereço só. Se já atende, é o Aeri da pessoa.
        if TcpStream::connect_timeout(&PLACE, Duration::from_millis(300)).is_ok() {
            return Err(Fault::Busy);
        }
        let program = program().ok_or(Fault::Missing)?;
        if !has_runtime() {
            return Err(Fault::NoRuntime);
        }
        let profile = data.join("Aeri");
        prepare(&profile).map_err(|_| Fault::Closed)?;
        let mut open = Command::new(program);
        open.env("YTM_DATA_DIR", &profile).env("YTM_BACKGROUND", "1");
        let child = open.spawn().map_err(|_| Fault::Closed)?;
        let state = Arc::<Mutex<State>>::default();
        let ((asks, asked), (tell, found)) = (channel(), channel());
        let (orders, taken) = channel();
        let is_aloud = Arc::new(AtomicBool::new(false));
        let (seen, aloud, process) = (state.clone(), is_aloud.clone(), child.id());
        thread::spawn(move || {
            let end = follow(&taken, &seen, &|| hush(process, !aloud.load(Ordering::Relaxed)))
                .err()
                .unwrap_or(Fault::Closed);
            *lock(&seen) = State::Over(end);
        });
        let (queue, looks) = (orders.clone(), state.clone());
        thread::spawn(move || {
            for ask in asked {
                if tell.send(serve(ask, &queue, &looks)).is_err() {
                    return;
                }
            }
        });
        Ok(Self {
            #[cfg(windows)]
            _tie: nekoyobu_window::Tie::new(&child),
            child,
            orders,
            state,
            asks,
            found,
            is_aloud,
        })
    }

    pub fn process(&self) -> u32 {
        self.child.id()
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    /// Espera a vez dele. No que deu chega em [`Self::found`], na mesma ordem.
    pub fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }

    pub fn found(&self) -> Option<Found> {
        self.found.try_recv().ok()
    }

    pub fn set_aloud(&self, on: bool) {
        self.is_aloud.store(on, Ordering::Relaxed);
    }

    pub fn order(&self, order: Order) {
        let _ = self.orders.send(order);
    }
}

impl Drop for Radio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn lock<T>(it: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O que veio junto, ou o instalado.
fn program() -> Option<PathBuf> {
    let name = if cfg!(windows) { "ytm-rs.exe" } else { "ytm-rs" };
    let beside = std::env::current_exe().ok()?.parent()?.join("Aeri").join(name);
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    let installed = local.map(|it| it.join("Programs").join("ytm-rs").join(name));
    [Some(beside), installed].into_iter().flatten().find(|it| it.is_file())
}

/// Sem isto, o Windows mostraria um erro por cima de tudo ao abrir o Aeri.
fn has_runtime() -> bool {
    let Some(system) = std::env::var_os("SystemRoot").filter(|_| cfg!(windows)) else {
        return true;
    };
    has_runtime_in(&Path::new(&system).join("System32"))
}

fn has_runtime_in(system: &Path) -> bool {
    ["vcruntime140.dll", "vcruntime140_1.dll"].iter().all(|name| system.join(name).is_file())
}

/// As preferências dele: o controle remoto ligado, e nada tocando além do que se pediu.
fn prepare(profile: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(profile)?;
    let wanted = [
        ("remote_enabled", "1"),
        ("autoplay", "0"),
        ("volume", "0.6"),
        ("log_volume", "1"),
        ("autostart", "off"),
        // Quem escolhe a versão dele é o Nekoyobu, que a prova antes.
        ("auto_update", "0"),
        ("listening_history", "0"),
        ("discord_enabled", "0"),
        // O Windows não o mostra, e o meu perfil também não: só conta o Aeri que a pessoa abriu.
        ("media_controls", "0"),
    ];
    let lines = wanted.map(|(name, value)| format!("    \"{name}\": \"{value}\",\n")).concat();
    std::fs::write(profile.join("app.ron"), format!("{{\n{lines}}}"))
}

type Wire = WebSocket<TcpStream>;

/// Se já o achou tocando.
fn hush(process: u32, on: bool) -> bool {
    #[cfg(windows)]
    return nekoyobu_audio::hush(process, on).unwrap_or(false);
    #[cfg(not(windows))]
    return process == 0 && on;
}

fn connect() -> Result<Wire, Fault> {
    let since = Instant::now();
    loop {
        if let Ok(stream) = TcpStream::connect_timeout(&PLACE, Duration::from_secs(1)) {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let place = format!("ws://{PLACE}");
            let (wire, _) = client(place, stream).map_err(|_| Fault::NoAnswer)?;
            return Ok(wire);
        }
        if since.elapsed() > OPENS {
            return Err(Fault::NoAnswer);
        }
        thread::sleep(Duration::from_millis(250));
    }
}

fn words(order: &Order) -> Value {
    match order {
        Order::Play(id) => json!({"cmd": "enqueue", "value": id}),
        Order::Next => json!({"cmd": "next"}),
        Order::Back => json!({"cmd": "prev"}),
        Order::Pause => json!({"cmd": "toggle"}),
        Order::Volume(percent) => {
            json!({"cmd": "set_volume", "value": f64::from(*percent) / 100.0})
        }
    }
}

/// O que falta fazer para a música pedida começar, se ele estava parado.
fn nudge(now: &Now) -> Option<Order> {
    if now.playing {
        return None;
    }
    // Parado no fim de uma, a pedida é a seguinte. Vazio, é ela mesma.
    match (&now.song.id, now.up_next.is_empty()) {
        (_, false) => Some(Order::Next),
        (Some(_), true) => Some(Order::Pause),
        (None, true) => None,
    }
}

/// Até ele fechar, ou ninguém mais mandar nada.
fn follow(
    orders: &Receiver<Order>,
    state: &Mutex<State>,
    hush: &dyn Fn() -> bool,
) -> Result<(), Fault> {
    let mut wire = connect()?;
    let failed = |_: tungstenite::Error| Fault::Closed;
    let mut now = Now::default();
    let mut asked: Option<Instant> = None;
    // Logo depois de achar o som dele, basta conferir de vez em quando.
    let (mut hushed, mut wait) = (Instant::now(), TURN);
    loop {
        if hushed.elapsed() >= wait {
            wait = if hush() { HUSHES } else { TURN };
            hushed = Instant::now();
        }
        loop {
            match orders.try_recv() {
                Ok(order) => {
                    // Quem já tocava segue para a próxima sozinho.
                    if matches!(order, Order::Play(_)) && !now.playing {
                        asked = Some(Instant::now());
                    }
                    wire.send(Message::text(words(&order).to_string())).map_err(failed)?;
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => return Ok(()),
            }
        }
        match nekoyobu_patience::read(&mut wire, |it| it, TURN) {
            Ok(Some(Message::Text(text))) => {
                if let Ok(mut new) = serde_json::from_str::<Now>(&text) {
                    let is_same = (new.position, new.playing) == (now.position, now.playing)
                        && new.song.id == now.song.id;
                    new.beat = if is_same { now.beat } else { Some(Instant::now()) };
                    *lock(state) = State::On(new.clone());
                    now = new;
                }
            }
            Ok(_) => {}
            Err(error) => return Err(failed(error)),
        }
        if now.playing {
            asked = None;
        } else if asked.is_some_and(|it| it.elapsed() > STARTS) {
            asked = Some(Instant::now());
            if let Some(order) = nudge(&now) {
                wire.send(Message::text(words(&order).to_string())).map_err(failed)?;
            }
        }
    }
}

/// O que alguém pediu à rádio.
#[derive(Debug, Clone, PartialEq)]
pub enum Wish {
    /// Ligar ou desligar. Só de quem é o computador, como o volume.
    Turn,
    /// Interromper a música. A rádio continua ligada.
    Stop,
    Volume(u8),
    /// Ouvir, só quem pediu.
    Join,
    /// Todos da chamada podem ouvir.
    JoinGroup,
    Leave,
    Play(String),
    /// Pelo nome: toca a que mais parece.
    Find(String),
    /// Só mostra as que achou.
    Look(String),
    /// Uma das que se mostrou, a partir de 1.
    Pick(usize),
    /// Um link que não serve, ou nada.
    BadLink,
    Next,
    Pause,
    Queue,
}

pub fn wish(text: &str) -> Option<Wish> {
    let text = text.trim().strip_prefix('!')?;
    let (command, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    Some(match command.to_lowercase().as_str() {
        // O segundo é o da 0.31.0, para quem se acostumou.
        "radio" | "rádio" | "aeri" => Wish::Turn,
        "parar" | "stop" | "detener" => Wish::Stop,
        "volume" => Wish::Volume(rest.trim().trim_end_matches('%').parse().ok()?).capped(),
        "join" => Wish::Join,
        "joingroup" => Wish::JoinGroup,
        "sair" | "leave" | "salir" => Wish::Leave,
        "tocar" | "play" => asked(rest.trim()),
        "buscar" | "search" if !rest.trim().is_empty() => Wish::Look(short(rest)),
        "pular" | "skip" | "saltar" => Wish::Next,
        "pausar" | "pause" => Wish::Pause,
        "fila" | "queue" | "cola" => Wish::Queue,
        _ => return None,
    })
}

impl Wish {
    fn capped(self) -> Self {
        if let Self::Volume(percent) = self { Self::Volume(percent.min(100)) } else { self }
    }
}

fn short(words: &str) -> String {
    words.trim().chars().take(100).collect()
}

/// Um link, o número de uma já mostrada, ou o nome.
fn asked(rest: &str) -> Wish {
    let is_link = rest.contains("://") || rest.starts_with("www.") || rest.contains(".com/");
    match rest.parse() {
        Ok(at @ 1..=9) => Wish::Pick(at),
        _ if rest.is_empty() => Wish::BadLink,
        _ if is_link => song_of(rest).map_or(Wish::BadLink, Wish::Play),
        _ => Wish::Find(short(rest)),
    }
}

/// O código da música em um link do YouTube Music. Qualquer outro endereço não serve.
fn song_of(text: &str) -> Option<String> {
    let link = text.split_whitespace().next()?;
    let rest = link.strip_prefix("https://music.youtube.com/watch?")?;
    let query = rest.split('#').next()?;
    let id = query.split('&').find_map(|it| it.strip_prefix("v="))?;
    let is_good = |it: char| it.is_ascii_alphanumeric() || it == '-' || it == '_';
    (id.len() == 11 && id.chars().all(is_good)).then(|| id.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_youtube_music_links_play() {
        let play = |text: &str| wish(&format!("!tocar {text}"));
        let good = Some(Wish::Play("jNQXAC9IVRw".into()));
        assert_eq!(play("https://music.youtube.com/watch?v=jNQXAC9IVRw&si=abc"), good);
        assert_eq!(play("https://music.youtube.com/watch?list=x&v=jNQXAC9IVRw"), good);
        for bad in [
            "",
            "https://www.youtube.com/watch?v=jNQXAC9IVRw",
            "https://youtu.be/jNQXAC9IVRw",
            "http://music.youtube.com/watch?v=jNQXAC9IVRw",
            "https://music.youtube.com.outro.com/watch?v=jNQXAC9IVRw",
            "https://music.youtube.com/watch?v=curto",
            "https://music.youtube.com/watch?v=jNQXAC9IVR\"",
        ] {
            assert_eq!(play(bad), Some(Wish::BadLink), "{bad}");
        }
        assert_eq!(play(" whistle flo rida "), Some(Wish::Find("whistle flo rida".into())));
        assert_eq!(play("3"), Some(Wish::Pick(3)));
        assert_eq!(play("1406"), Some(Wish::Find("1406".into())), "também é nome de música");
        assert_eq!(wish("!buscar samba"), Some(Wish::Look("samba".into())));
        assert_eq!(wish("!JoinGroup"), Some(Wish::JoinGroup));
        assert_eq!(wish("!volume 250"), Some(Wish::Volume(100)));
        assert_eq!((wish("join"), wish("!outra coisa")), (None, None));
    }

    #[test]
    fn a_stopped_player_is_told_to_start() {
        let song = Song::default();
        let stopped =
            Now { song: Song { id: Some("a".into()), ..Song::default() }, ..Now::default() };
        assert_eq!(nudge(&Now::default()), None, "ainda procurando a música");
        assert_eq!(nudge(&stopped), Some(Order::Pause));
        assert_eq!(nudge(&Now { up_next: vec![song], ..stopped.clone() }), Some(Order::Next));
        assert_eq!(nudge(&Now { playing: true, ..stopped }), None);
    }

    #[test]
    fn a_song_that_ended_is_not_playing() {
        let at = |position, playing| Now { position, duration: 19, playing, ..Now::default() };
        assert!(at(19, false).has_ended() && at(18, false).has_ended());
        assert!(!at(10, false).has_ended() && !at(19, true).has_ended());
        assert!(!Now::default().has_ended());
        for words in ["!parar", "!stop", "!detener"] {
            assert_eq!(wish(words), Some(Wish::Stop));
        }
    }

    #[test]
    fn a_missing_piece_of_windows_is_noticed() {
        let system = std::env::temp_dir().join(format!("nekoyobu-sistema-{}", std::process::id()));
        std::fs::create_dir_all(&system).unwrap();
        std::fs::write(system.join("vcruntime140.dll"), "").unwrap();
        assert!(!has_runtime_in(&system));
        std::fs::write(system.join("vcruntime140_1.dll"), "").unwrap();
        assert!(has_runtime_in(&system));
        std::fs::remove_dir_all(system).unwrap();
    }

    /// O Aeri de verdade: abre escondido, toca, passa para a seguinte e fecha.
    #[test]
    #[ignore = "abre o Aeri e toca baixinho por alguns segundos"]
    fn the_real_one_plays() {
        let folder = std::env::temp_dir().join(format!("turma-radio-{}", std::process::id()));
        let radio = Radio::open(&folder).unwrap();
        radio.order(Order::Volume(2));
        radio.order(Order::Play("jNQXAC9IVRw".into()));
        let wait = |what: &str, is_done: &dyn Fn(&Now) -> bool| {
            let since = Instant::now();
            while !matches!(radio.state(), State::On(now) if is_done(&now)) {
                assert!(since.elapsed() < Duration::from_secs(40), "{what}: {:?}", radio.state());
                thread::sleep(Duration::from_millis(100));
            }
        };
        wait("tocar", &|now| now.playing && now.song.title == "Me at the zoo");
        radio.order(Order::Play("dQw4w9WgXcQ".into()));
        wait("fila", &|now| now.up_next.len() == 1);
        // A primeira tem 19 segundos: a outra entra sozinha.
        wait("a seguinte", &|now| now.playing && now.song.title != "Me at the zoo");
        let process = radio.process();
        drop(radio);
        assert!(TcpStream::connect_timeout(&PLACE, Duration::from_secs(1)).is_err(), "{process}");
        std::fs::remove_dir_all(folder).unwrap();
    }
}
