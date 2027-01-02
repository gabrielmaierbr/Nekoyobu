//! Amigos: quem se acha pelo ID, a qualquer hora em que os dois estejam com o programa aberto.
//!
//! Cada pessoa atende em uma porta própria nos pontos de encontro, com um número que sai do ID
//! dela. Ali só passam o pedido de amizade e o convite para se ligar. A conversa vai direto entre
//! os dois computadores, em uma [`Room`] só deles.
//!
//! Quem sabe o ID consegue bater, e até atender no lugar de quem está fora. Por isso o ID não
//! basta para nada: cada um assina quem é, e o que revela o endereço vai lacrado com um segredo
//! que só os dois sabem calcular.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{SHA256, digest};
use nekoyobu_protocol::{
    Approach, Lent, PublicKey, Refusal, Request, Response, Roster, TRUSTS, Ticket, WARY,
};

use nekoyobu_transfer::clean_file_name;

use crate::courier::{Courier, Return};
use crate::entrance::Knock;
use crate::identity::{code, is_mailbox_of};
use crate::meeting::{self, Line, Meeting, Status, Title};
use crate::mirror::{self, Act, Deed, Mirror, Own, Step, Tap, Told};
use crate::node::{Command, Outgoing};
use crate::peer::is_relayed;
use crate::porter::{self, Porter, Taking, Upload, Want};
use crate::room::newest_epoch;
use crate::seal::Seal;
use crate::snapshot::{End, Event, FileId, Path, TransferState};
use crate::{Content, Identity, Linked, Look, Network, RelayPass, Room, Rosters, Standing};

/// Tempo entre as voltas, quando nada acontece.
const TICK: Duration = Duration::from_millis(500);
/// O mesmo, com este celular cochilando.
const NAP_TICK: Duration = Duration::from_secs(10);
/// De quanto em quanto tempo se olha se um celular que cochila continua lá. Só olhar não o acorda.
const PEEK: Duration = Duration::from_secs(30 * 60);
/// Uma mensagem que ninguém leu no computador neste tempo acorda o celular da mesma conta.
const UNREAD: Duration = Duration::from_secs(8);
/// De quanto em quanto tempo um celular que cochila confere se outro dispositivo da conta ainda atende por ele.
const CHECK_FRONT: Duration = Duration::from_secs(12 * 60);
/// O que se conta depois a um dispositivo que cochila.
const MOST_KEPT: usize = 200;
/// O servidor aceita sessenta ligações por minuto de cada endereço. Aqui vão menos, para sobrar
/// para as salas.
const BURST: f32 = 24.0;
const PER_SECOND: f32 = 0.5;
/// Consultas ao mesmo tempo.
const MOST_ASKING: usize = 8;
/// De quanto em quanto tempo procurar quem não respondeu. Quem chega avisa, então isto é só para
/// o caso de um aviso se perder. Cada olhada gasta a cota do ponto de encontro.
const LOOK_AGAIN: Duration = Duration::from_secs(2 * 60 * 60);
/// Um pedido que ainda não chegou à pessoa.
const ASK_AGAIN: Duration = Duration::from_secs(3 * 60);
/// Quanto esperar por um servidor de grupo antes de gastar o ponto de encontro.
const EXPECTS: Duration = Duration::from_secs(4);
/// Quanto se espera pela porta de quem cochila, se ela não estiver aberta.
const BACK_SOON: Duration = Duration::from_secs(3);
/// Depois de quedas seguidas.
const AFTER_FALL: [u64; 5] = [3, 10, 60, 600, 1800];
/// Os dois podem ter aberto o programa juntos: uma ligação mais nova que isto não é trocada por
/// causa de um aviso que já estava a caminho.
const FORMING: Duration = Duration::from_secs(2);
/// Com mais de um dispositivo na conta, uma ligação mais nova que isto pode acabar porque outro meu tomou
/// o lugar dela. Depois, um tchau é mesmo um tchau.
const SETTLES: Duration = Duration::from_secs(30);
/// A outra cópia deste programa, com a mesma chave, tem este tempo até a próxima tentativa.
const REOPEN: Duration = Duration::from_secs(60);

/// O dispositivo que atende sumiu por este tempo, e a internet daqui funciona: ele foi suspenso, ou trocou de
/// rede. Não se espera mais por ele.
const FRONT_QUIET: Duration = Duration::from_secs(10);
/// Quantas vezes seguidas uma porta vazia ainda não conta como um desencontro.
const EMPTIES: u8 = 4;
/// Até o outro dispositivo abrir a porta, ou o servidor conhecer a senha do caminho.
const SOON: Duration = Duration::from_millis(1500);
/// Sem o ponto de encontro principal por este tempo, atendo também nos de reserva. Com ele de volta por um bom tempo,
/// só nele: a reserva tem uma cota por dia, que precisa estar inteira quando fizer falta.
const SPARES: Duration = Duration::from_secs(3);
const RESTS: Duration = Duration::from_secs(10 * 60);

/// Quem alguém é, e onde deixar o que só ele pode ler.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub key: PublicKey,
    pub mailbox: PublicKey,
    pub name: String,
}

pub enum FriendEvent {
    /// Alguém que tem o meu ID quer ser amigo.
    Wants(Contact),
    /// A pessoa a quem pedi aceitou.
    Accepted(Contact),
    /// O pedido para este ID chegou, ou espera por ela, e falta a pessoa responder.
    Delivered(String),
    /// Outro computador com a minha conta atende os amigos, ou deixou de atender.
    Elsewhere(bool),
    /// Um recado fechado, para um servidor em que estamos os dois levar.
    Carry { to: PublicKey, data: Vec<u8> },
    /// O celular deste amigo cochilava, e não está mais lá.
    Vanished(PublicKey),
    /// Outro dispositivo meu diz que este não está mais na lista da conta.
    Unlinked(Box<Roster>),
    /// Ou que pediram uma guardiã nova, ou desistiram.
    Changing(Box<nekoyobu_protocol::Change>),
    /// Outro dispositivo meu entrou em uma chamada, nesta sala, ou não há mais nenhum em uma.
    Speaks(Option<String>),
    /// Outro dispositivo da minha conta acabou de se ligar a este. O que mudou antes pode não ter chegado a ele.
    Met,
    /// A lista da conta mudou agora em outro dispositivo meu: um pedaço dela.
    Note(Vec<u8>),
    /// Os outros dispositivos da conta que estão ligados a este agora.
    Near(Vec<PublicKey>),
    /// Um deles conta algo das conversas com os amigos.
    Talks { from: PublicKey, words: String },
    /// A um celular: um computador da conta está aberto, ou não há mais nenhum.
    Beside(bool),
    /// Este dispositivo não se liga direto ao que atende: o servidor de grupo precisa conhecer este caminho.
    Bridge(Lent),
    /// Este amigo está aqui, mas não há como me ligar a ele: um dos dois ainda não confia no outro, e nenhum servidor
    /// de grupo em comum pode levar a conversa.
    Apart(PublicKey),
    /// Quem atende os amigos está mudando. Por um instante as conversas se refazem, e ninguém saiu.
    Moving,
    /// Uma insígnia que pedi, ou outra notícia delas.
    Medals(nekoyobu_protocol::Tidings),
    /// A cota do dia dos pontos de encontro acabou, ou voltou.
    Full(bool),
    /// Uma conversa com este amigo está se formando. Troca a anterior.
    Linked { key: PublicKey, link: u64, room: Room },
}

/// Quem está na lista.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Book {
    pub friends: Vec<(PublicKey, PublicKey)>,
    /// IDs a quem pedi amizade.
    pub asked: Vec<String>,
    pub blocked: Vec<PublicKey>,
    /// Amigos em quem ainda não confio: não podem saber onde estou.
    pub wary: Vec<PublicKey>,
    /// Dos IDs em `asked`, os de confiança. Os outros, quando aceitarem, entram em `wary`.
    pub vouched: Vec<String>,
}

impl Book {
    /// De pedido a amigo. Falso se não havia pedido a esta pessoa.
    fn befriend(&mut self, (key, mailbox): (PublicKey, PublicKey)) -> bool {
        let code = code(key);
        let Some(at) = self.asked.iter().position(|asked| *asked == code) else { return false };
        self.asked.remove(at);
        self.friends.push((key, mailbox));
        if !self.vouched.contains(&code) {
            self.wary.push(key);
        }
        true
    }
}

/// Um servidor de grupo, longe de casa, que leva conversas entre dois membros.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bypass {
    /// A chave dele. O endereço, cada um pode ter escrito de um jeito.
    pub server: String,
    /// Onde o alcanço, em UDP.
    pub address: String,
}

/// Por onde um amigo e eu nos ligamos.
enum Way {
    Direct,
    Through(Bypass),
    /// Por lugar nenhum, até os dois confiarem.
    Nowhere,
}

enum Ask {
    Book(Book),
    Me(String, Look, Look, Look),
    Presence(Standing),
    Phrase(String),
    Medals(nekoyobu_protocol::Medals),
    Link(Option<Arc<Linked>>, Rosters),
    /// Passo a atender aqui, no lugar do outro computador.
    Claim,
    /// O servidor de grupo que pode ligar os meus dispositivos entre si, se eles não se alcançarem.
    Bridge(Option<String>),
    /// Os servidores em que estou com cada amigo, e que podem levar a nossa conversa.
    Ways(HashMap<PublicKey, Vec<Bypass>>),
    /// Quem atende tem a porta aberta, e não responde.
    Deaf,
    /// Se o ponto de encontro respondeu, com quem atende em silêncio.
    Quiet(u64),
    /// Para testes: o computador foi suspenso.
    Freeze,
    /// Entrei em uma chamada, nesta sala, ou saí.
    Speak(Option<String>),
    /// Mudei a lista da conta.
    Note(Vec<u8>),
    /// A este dispositivo da conta, das conversas com os amigos.
    Talks(PublicKey, String),
    /// Quem está em um servidor comigo, e se há algum em que se espera entrar.
    Reach(HashSet<PublicKey>, bool),
    /// O servidor trouxe um recado desta pessoa.
    Carried(PublicKey, Vec<u8>),
    Doze(bool),
    Slept(PublicKey),
    Rouse(PublicKey),
    Read(PublicKey),
    /// Bateram à cabeceira: outro dispositivo da conta me acorda, ou deixou de atender.
    Bedside,
    /// A conversa acabou. Verdadeiro quando chegou a existir, e quando a pessoa se despediu.
    Ended {
        key: PublicKey,
        link: u64,
        connected: bool,
        farewell: bool,
    },
    /// Alguém na porta, ou a situação dela.
    Door(Command),
    Answered(Target, Outcome),
    /// Algo aconteceu na conversa com este amigo, na ligação deste número.
    Heard(PublicKey, u64, Box<Event>),
    /// O que se fez aqui no espelho deste amigo.
    Do(PublicKey, Deed),
    /// Da ligação com outro dispositivo da minha conta.
    Kin(u64, Box<Event>),
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Target {
    Friend(PublicKey),
    /// Só se sabe o ID.
    Asked(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    /// A pessoa está com o programa aberto. Se confia em mim, quando a versão dela sabe dizer.
    Noted(Option<bool>),
    /// Não está, e o pedido espera por ela.
    Left,
    Absent,
    /// O celular dela cochila, e continua lá.
    Asleep,
    /// A pergunta se perdeu: não se sabe se ela está. Vale tentar logo.
    Lost,
}

/// O que leva à porta de um amigo.
pub struct Door {
    /// O ID dele.
    code: String,
    key: PublicKey,
    approach: Approach,
    pair: Seal,
    /// O que só nós dois sabemos calcular.
    secret: String,
    courier: Arc<Courier>,
}

impl std::fmt::Debug for Door {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Door({})", self.code)
    }
}

impl Door {
    fn to(
        me: &Identity,
        (key, mailbox): (PublicKey, PublicKey),
        courier: &Arc<Courier>,
    ) -> Option<Self> {
        let code = code(key);
        let (approach, courier) = (me.approach(&code), courier.clone());
        let secret = me.pair(key, mailbox)?;
        Some(Self { approach, code, key, pair: Seal::new(&secret)?, secret, courier })
    }

    /// O caminho entre nós por este servidor. Os dois calculam a mesma senha, e ninguém mais.
    fn lent(&self, bypass: &Bypass) -> Lent {
        let whole = digest(&SHA256, format!("{}ponte{}", self.secret, bypass.server).as_bytes());
        let pass = whole.as_ref().first_chunk().copied().unwrap_or_default();
        Lent { server: bypass.address.clone(), pass }
    }

    pub const fn pair(&self) -> &Seal {
        &self.pair
    }

    /// Pelo servidor em que estamos os dois ou, sem resposta, pelos pontos de encontro.
    fn ask(&self, servers: &[String], request: &Request) -> io::Result<Response> {
        if self.courier.reaches(self.key)
            && let Ok(answer) = self.courier.knock(self.key, &self.pair, request)
        {
            return Ok(answer);
        }
        meeting::knock(servers, &self.code, request, || {})
    }

    /// Bate com `request` lacrado: nem quem sabe o ID, nem o servidor, vê o que há nele.
    pub fn knock(&self, servers: &[String], request: &Request) -> io::Result<Response> {
        let mut content = Vec::new();
        request.write(&mut content)?;
        let (sealed, _) = self.pair.close(&content, None).ok_or(io::ErrorKind::InvalidInput)?;
        let approach = Approach { call: hex(&sealed), ..self.approach.clone() };
        self.ask(servers, &Request { approach: Some(approach), ..empty("", "") })
    }
}

pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::new(), |mut text, byte| {
        let _ = write!(text, "{byte:02x}");
        text
    })
}

pub fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len()).step_by(2).map(|at| u8::from_str_radix(&text[at..at + 2], 16).ok()).collect()
}

/// Um pedido vazio: só o `approach` interessa.
pub fn empty(secret: &str, name: &str) -> Request {
    Request {
        secret: secret.to_owned(),
        returning: None,
        name: name.to_owned(),
        addresses: Vec::new(),
        offer: String::new(),
        key: None,
        proof: None,
        approach: None,
        shy: false,
        token: None,
        pin: None,
        trusts: None,
        through: None,
    }
}

fn knock(servers: &[String], code: &str, approach: Approach, name: &str) -> io::Result<Response> {
    let request = Request { approach: Some(approach), ..empty("", name) };
    meeting::knock(servers, code, &request, || {})
}

/// Olha de novo por quem não estava: pergunta a um servidor só, um de cada vez. Quem está com o programa
/// aberto atende em todos, então basta um dizer que não. Os outros só se ele não souber responder.
fn look_again(
    servers: &[String],
    turn: usize,
    ask: impl Fn(&[String]) -> io::Result<Response>,
) -> io::Result<Response> {
    if servers.len() < 2 {
        return ask(servers);
    }
    let mut others = servers.to_vec();
    let one = others.remove(turn % servers.len());
    match ask(&[one]) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => ask(&others),
        answer => answer,
    }
}

/// Confere um ID escrito ou colado, e o devolve como o programa o mostra.
pub fn read_code(text: &str) -> Option<String> {
    let letters: String = text
        .chars()
        .filter(|letter| !letter.is_whitespace() && *letter != '-')
        .collect::<String>()
        .to_ascii_uppercase();
    if let Some(code) = crate::identity::is_creator(&letters) {
        return Some(code.to_owned());
    }
    let is_ours = |letter: char| {
        (letter.is_ascii_uppercase() || ('2'..='9').contains(&letter)) && !"IO".contains(letter)
    };
    (letters.len() == 12 && letters.chars().all(is_ours))
        .then(|| format!("{}-{}-{}", &letters[..4], &letters[4..8], &letters[8..]))
}

/// A lista em funcionamento. Descartar fecha a porta. As conversas são de quem as recebeu.
pub struct Friends {
    asks: Sender<Ask>,
    events: Receiver<FriendEvent>,
    closed: Arc<AtomicBool>,
}

impl Drop for Friends {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
    }
}

impl Friends {
    /// Atende pelo ID desta pessoa. `None` sem uma chave.
    pub fn open(name: &str, network: Network, book: Book) -> Option<Self> {
        let me = network.identity.clone()?;
        let (asks, received) = channel();
        let (sender, events) = channel();
        let (door, at_door) = channel();
        let forward = asks.clone();
        // Termina quando a mesa e as portas dela fecharem.
        thread::spawn(move || {
            for command in at_door {
                if forward.send(Ask::Door(command)).is_err() {
                    return;
                }
            }
        });
        let courier = Arc::new(Courier::new(sender.clone()));
        let desk = Desk {
            courier,
            naps: false,
            bedside: Vec::new(),
            checked: Instant::now(),
            asleep: HashSet::new(),
            roused: HashSet::new(),
            held: Vec::new(),
            beds: HashMap::new(),
            expects: false,
            is_full: false,
            code: code(me.key()),
            me,
            name: name.to_owned(),
            status: vec![Status::Connecting; network.meeting.len()],
            network,
            book: Book::default(),
            whole: Book::default(),
            doors: HashMap::new(),
            due: HashMap::new(),
            falls: HashMap::new(),
            absent: HashMap::new(),
            links: HashMap::new(),
            last_link: 0,
            stale: 0,
            asking: 0,
            allowance: (BURST, Instant::now()),
            swept: None,
            reopen: None,
            epoch: newest_epoch(),
            is_elsewhere: false,
            wanted: Vec::new(),
            meetings: Vec::new(),
            has_spares: false,
            lost: None,
            back: None,
            door,
            asks: asks.clone(),
            events: sender,
            kin: Vec::new(),
            front: None,
            last_kin: 0,
            near: Vec::new(),
            accepted: Vec::new(),
            misses: 0,
            empties: 0,
            ways: HashMap::new(),
            theirs: HashMap::new(),
            starts: HashMap::new(),
            bridge: None,
            has_no_path: false,
            is_bridged: false,
            quiet: None,
            is_beside: false,
            speaker: None,
            porter: Porter::default(),
        };
        let closed = Arc::new(AtomicBool::new(false));
        let is_closed = closed.clone();
        thread::spawn(move || desk.run(book, &received, &is_closed));
        Some(Self { asks, events, closed })
    }

    pub fn poll(&self) -> Option<FriendEvent> {
        self.events.try_recv().ok()
    }

    /// A lista mudou.
    pub fn set_book(&self, book: Book) {
        let _ = self.asks.send(Ask::Book(book));
    }

    /// Nome, foto e a imagem larga do perfil para as próximas conversas.
    pub fn set_me(&self, name: &str, photo: Look, banner: Look, effect: Look) {
        let _ = self.asks.send(Ask::Me(name.to_owned(), photo, banner, effect));
    }

    /// Como apareço nas próximas ligações.
    pub fn set_presence(&self, presence: Standing) {
        let _ = self.asks.send(Ask::Presence(presence));
    }

    /// Os computadores das contas, para as próximas ligações.
    pub fn set_links(&self, linked: Option<Arc<Linked>>, rosters: Rosters) {
        let _ = self.asks.send(Ask::Link(linked, rosters));
    }

    /// Os amigos que estão em um servidor comigo agora. `expects`: ainda há servidor para ligar.
    pub fn set_reach(&self, keys: HashSet<PublicKey>, expects: bool) {
        let _ = self.asks.send(Ask::Reach(keys, expects));
    }

    /// O servidor trouxe um recado desta pessoa.
    pub fn carried(&self, from: PublicKey, data: Vec<u8>) {
        let _ = self.asks.send(Ask::Carried(from, data));
    }

    /// Outro computador atende pela minha conta. Passa a ser este.
    pub fn claim(&self) {
        let _ = self.asks.send(Ask::Claim);
    }

    /// Os servidores de grupo em que estou com cada amigo. Por eles passa a conversa com quem ainda não tem a
    /// confiança dos dois lados.
    pub fn set_ways(&self, ways: HashMap<PublicKey, Vec<Bypass>>) {
        let _ = self.asks.send(Ask::Ways(ways));
    }

    /// O servidor de grupo, longe de casa, em que estou agora: por ele os meus dispositivos se ligam quando não se
    /// alcançam. Ver [`FriendEvent::Bridge`].
    pub fn set_bridge(&self, server: Option<String>) {
        let _ = self.asks.send(Ask::Bridge(server));
    }

    /// Para testes: o computador foi suspenso. As portas continuam abertas, e ninguém atende.
    #[doc(hidden)]
    pub fn freeze(&self) {
        let _ = self.asks.send(Ask::Freeze);
    }

    /// Entrei em uma chamada, nesta sala, ou saí: a voz é de um dispositivo por vez.
    pub fn speak(&self, room: Option<String>) {
        let _ = self.asks.send(Ask::Speak(room));
    }

    /// Conta aos meus outros dispositivos abertos o que mudou na lista da conta.
    pub fn note(&self, page: Vec<u8>) {
        let _ = self.asks.send(Ask::Note(page));
    }

    /// Conta a outro dispositivo da conta, ligado a este, algo das conversas com os amigos.
    pub fn tell_talks(&self, to: PublicKey, words: String) {
        let _ = self.asks.send(Ask::Talks(to, words));
    }

    /// Este celular vai cochilar, ou acordou para a pessoa. As conversas são de quem as recebeu: antes, cada uma
    /// se despede com [`Room::doze`].
    pub fn doze(&self, on: bool) {
        let _ = self.asks.send(Ask::Doze(on));
    }

    /// O celular deste amigo foi cochilar: continua online, e não se bate na porta dele à toa.
    pub fn slept(&self, key: PublicKey) {
        let _ = self.asks.send(Ask::Slept(key));
    }

    /// Tenho algo para este amigo que cochila: acorda o celular dele.
    pub fn rouse(&self, key: PublicKey) {
        let _ = self.asks.send(Ask::Rouse(key));
    }

    /// Li a conversa com este amigo aqui: não é preciso acordar o celular desta conta por causa dela.
    pub fn read(&self, key: PublicKey) {
        let _ = self.asks.send(Ask::Read(key));
    }

    /// As insígnias, para as próximas ligações.
    pub fn set_medals(&self, medals: &nekoyobu_protocol::Medals) {
        let _ = self.asks.send(Ask::Medals(medals.clone()));
    }

    /// A frase do perfil, para as próximas ligações.
    pub fn set_phrase(&self, phrase: &str) {
        let _ = self.asks.send(Ask::Phrase(phrase.to_owned()));
    }

    /// A conversa `link` acabou. `connected` se ela chegou a existir, e `farewell` se a pessoa se
    /// despediu.
    pub fn ended(&self, key: PublicKey, link: u64, connected: bool, farewell: bool) {
        let _ = self.asks.send(Ask::Ended { key, link, connected, farewell });
    }
}

struct Link {
    number: u64,
    commands: Sender<Command>,
    since: Instant,
    tap: Tap,
    /// Quem fala com ele é outro dispositivo meu.
    mirror: Option<Mirror>,
    /// O que já contei dele aos meus outros dispositivos.
    shown: Option<(String, Standing, String)>,
    face: Option<String>,
    /// De que dispositivo veio cada mensagem minha, e o número que ela tem nele.
    origins: HashMap<u32, (PublicKey, u32)>,
}

/// Um dispositivo da minha conta que cochila.
#[derive(Default)]
struct Bed {
    /// O que lhe contar quando acordar.
    kept: Vec<Own>,
    /// Os amigos com algo por ler, e quando vale a pena acordá-lo por isso.
    wakes: HashMap<PublicKey, Instant>,
    knocked: Option<Instant>,
}

impl Bed {
    fn keep(&mut self, own: Own) {
        if let Own::Told(key, told) = &own {
            let now = Instant::now();
            match told {
                Told::Called(..) => _ = self.wakes.entry(*key).or_insert(now),
                Told::Said { .. } | Told::File { .. } => {
                    self.wakes.entry(*key).or_insert(now + UNREAD);
                }
                // Quem responde já leu, e quem atendeu ou desistiu não precisa mais de ninguém.
                Told::Mine { .. } | Told::MyFile { .. } | Told::Answered | Told::CallOff => {
                    self.wakes.remove(key);
                }
                Told::Typing | Told::Ringing | Told::Declined => return,
            }
        }
        if self.kept.len() == MOST_KEPT {
            self.kept.remove(0);
        }
        self.kept.push(own);
    }
}

/// A porta por onde um dispositivo desta conta é acordado pelos outros. Só eles a sabem calcular.
fn bedside(me: &Identity, device: PublicKey) -> Option<String> {
    Some(format!("{}cama{device}", me.own_secret()?))
}

/// A ligação com outro dispositivo da minha conta.
struct Kin {
    room: Room,
    number: u64,
    /// Qual deles. `None` até provar que é.
    device: Option<PublicKey>,
    /// Os últimos `Told` que lhe mandei: ele pode ir cochilar com algum ainda no caminho.
    sent: RefCell<VecDeque<Own>>,
    count: Cell<u32>,
    /// Quantos ouvi dele, e quais chegaram com a conversa já fechada aqui.
    heard: u32,
    missed: Vec<u32>,
}

impl Kin {
    fn note_sent(&self, own: &Own) {
        if matches!(own, Own::Told(..)) {
            self.count.set(self.count.get().wrapping_add(1));
            let mut sent = self.sent.borrow_mut();
            if sent.len() == MOST_KEPT {
                sent.pop_front();
            }
            sent.push_back(own.clone());
        }
    }

    /// O que ele não chegou a ouvir.
    fn unheard(&self, heard: u32, missed: &[u32]) -> Vec<Own> {
        let sent = self.sent.borrow();
        let first = self.count.get().saturating_sub(u32::try_from(sent.len()).unwrap_or(u32::MAX));
        let numbered = (first + 1..).zip(sent.iter());
        let lost = numbered.filter(|(number, _)| *number > heard || missed.contains(number));
        lost.map(|(_, own)| own.clone()).collect()
    }

    /// A despedida de quem vai cochilar.
    fn farewell(&self) -> Own {
        Own::Dozing { heard: self.heard, missed: self.missed.clone() }
    }

    const fn is_ready(&self) -> bool {
        self.device.is_some()
    }
}

/// Quem cuida da porta e de procurar os amigos.
struct Desk {
    me: Arc<Identity>,
    code: String,
    name: String,
    network: Network,
    book: Book,
    /// A que o programa passou, com quem foi banido.
    whole: Book,
    doors: HashMap<PublicKey, Arc<Door>>,
    /// Quando procurar cada um.
    due: HashMap<Target, Instant>,
    /// Quedas seguidas de cada conversa.
    falls: HashMap<PublicKey, usize>,
    /// Quem não estava, e quantas vezes já o procurei desde que cheguei.
    absent: HashMap<PublicKey, usize>,
    links: HashMap<PublicKey, Link>,
    last_link: u64,
    /// A última conversa de antes de eu tomar a conta de volta. O amigo já pode tê-la trocado pela
    /// do outro computador, e o fim dela ainda não ter chegado aqui.
    stale: u64,
    asking: usize,
    /// Consultas que ainda cabem, e quando a conta foi feita.
    allowance: (f32, Instant),
    /// Situação da minha porta em cada servidor.
    status: Vec<Status>,
    /// A última vez que procurei todos.
    swept: Option<Instant>,
    /// Outra cópia minha atende. Quando tentar de novo.
    reopen: Option<Instant>,
    epoch: u64,
    is_elsewhere: bool,
    /// Quem já pediu amizade desde que o programa abriu.
    wanted: Vec<PublicKey>,
    /// As minhas portas: a do ponto de encontro principal e, quando ele cai, as dos de reserva.
    meetings: Vec<Meeting>,
    has_spares: bool,
    /// Desde quando o principal não responde, ou voltou a responder.
    lost: Option<Instant>,
    back: Option<Instant>,
    courier: Arc<Courier>,
    /// Este celular está cochilando.
    naps: bool,
    /// Por onde o dispositivo que atende me acorda, se não sou eu.
    bedside: Vec<Meeting>,
    /// Quando conferir se ele ainda atende, em sinais de vida do celular.
    checked: Instant,
    /// Os amigos em um celular que cochila.
    asleep: HashSet<PublicKey>,
    /// Destes, os que é para acordar.
    roused: HashSet<PublicKey>,
    /// O que outro dispositivo meu mandou a um amigo que cochila, até ele acordar.
    held: Vec<(PublicKey, PublicKey, Act)>,
    /// Os dispositivos desta conta que cochilam, e o que lhes contar depois.
    beds: HashMap<PublicKey, Bed>,
    /// Algum servidor de grupo ainda está ligando: por ele, talvez nem precise do ponto de encontro.
    expects: bool,
    is_full: bool,
    door: Sender<Command>,
    asks: Sender<Ask>,
    events: Sender<FriendEvent>,
    /// Os dispositivos da minha conta que me ouvem: quem atende os amigos sou eu.
    kin: Vec<Kin>,
    /// O que atende por mim, ou que procuro.
    front: Option<Kin>,
    last_kin: u64,
    /// Os que contei que estão ligados a este.
    near: Vec<PublicKey>,
    /// Quem aceitou o meu pedido, até o programa também saber: a lista dele pode vir de antes disso.
    accepted: Vec<(PublicKey, PublicKey)>,
    /// Quantas vezes procurei em vão quem atende.
    misses: usize,
    ways: HashMap<PublicKey, Vec<Bypass>>,
    /// Se cada amigo confia em mim, pelo que disse da última vez. Quem não sabe dizer não está aqui.
    theirs: HashMap<PublicKey, bool>,
    /// A quem vou ligar pelo servidor, que acaba de conhecer o caminho, e quando.
    starts: HashMap<PublicKey, Instant>,
    /// Por onde os meus dispositivos podem se ligar, se não for direto.
    bridge: Option<String>,
    /// Direto não deu, desta vez.
    has_no_path: bool,
    /// Vou pelo servidor.
    is_bridged: bool,
    /// Desde quando quem atende não responde, e se já fui conferir.
    quiet: Option<(Instant, bool)>,
    /// Quantas vezes procurei quem atende e não havia ninguém, desde a última vez que me liguei a um.
    empties: u8,
    /// Um computador da conta está aberto, ligado a este dispositivo.
    is_beside: bool,
    /// O dispositivo da conta que está em uma chamada, e a sala.
    speaker: Option<(PublicKey, String)>,
    porter: Porter,
}

impl Desk {
    fn run(mut self, book: Book, received: &Receiver<Ask>, closed: &AtomicBool) {
        self.set_book(book);
        self.attend();
        while !closed.load(Ordering::Relaxed) {
            match received.recv_timeout(if self.network.nap.is_on() { NAP_TICK } else { TICK }) {
                Ok(Ask::Freeze) => {
                    self.kin.iter().chain(&self.front).for_each(|kin| kin.room.crash());
                    while !closed.load(Ordering::Relaxed) {
                        thread::sleep(TICK);
                    }
                    return;
                }
                Ok(ask) => self.handle(ask),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.review(Instant::now());
        }
    }

    /// Com outros dispositivos na conta, um deles pode já estar atendendo: então me ligo a ele. Sem
    /// nenhum, atendo eu.
    fn attend(&mut self) {
        if !self.has_kin() || !self.seek_front() {
            self.open_doors();
        }
    }

    /// Abre a porta no ponto de encontro principal. Nos outros, só se ele não responde.
    fn open_doors(&mut self) {
        self.meetings.clear();
        self.open_from(0, if self.has_spares { usize::MAX } else { 1 });
    }

    fn open_from(&mut self, first: usize, count: usize) {
        let pass = self.me.door_pass();
        let servers = self.network.meeting.iter().cloned().enumerate();
        for server in servers.skip(first).take(count) {
            let code = self.code.clone();
            let nap = &self.network.nap;
            let (door, title) = (self.door.clone(), Some(Title::of(&self.me)));
            let door = Meeting::held(server, (code, &pass), false, self.epoch, nap, door, title);
            self.meetings.extend(door);
        }
    }

    fn handle(&mut self, ask: Ask) {
        let now = Instant::now();
        match ask {
            Ask::Book(mut book) => {
                let accepted = std::mem::take(&mut self.accepted);
                // Quem não está nem entre os pedidos, desisti dele.
                self.accepted = accepted.into_iter().filter(|it| book.befriend(*it)).collect();
                self.set_book(book);
            }
            Ask::Me(name, photo, banner, effect) => {
                self.name = name;
                (self.network.photo, self.network.motion) = (photo.still, photo.motion);
                self.network.banner = banner;
                self.network.effect = effect;
            }
            Ask::Presence(presence) => {
                let on_phone = self.network.is_phone && !self.is_beside;
                self.network.presence = Standing { on_phone, ..presence };
            }
            Ask::Phrase(phrase) => self.network.phrase = phrase,
            Ask::Medals(medals) => {
                self.network.medals = medals;
                // Alguém pode ter acabado de ser banido, ou perdoado.
                self.set_book(self.whole.clone());
            }
            Ask::Link(linked, rosters) => {
                (self.network.linked, self.network.rosters) = (linked, rosters);
                let network = self.kin_network();
                for kin in self.kin.iter().chain(&self.front) {
                    kin.room.set_links(network.linked.clone(), network.rosters.clone());
                }
                // Quem saiu da lista já ouviu isto. Daqui em diante, não ouve mais nada.
                let linked = self.network.linked.as_ref();
                let all = linked.map(|linked| linked.roster.devices.clone()).unwrap_or_default();
                let stays = |kin: &Kin| kin.device.is_none_or(|device| all.contains(&device));
                self.kin.retain(stays);
                // Era justamente o que atendia: assumo, mesmo que ele ainda esteja lá.
                if self.front.as_ref().is_some_and(|kin| !stays(kin)) {
                    self.take_over();
                }
            }
            Ask::Heard(key, link, event) => self.heard_friend(key, link, &event),
            Ask::Doze(on) => self.doze(on),
            Ask::Slept(key) => {
                self.asleep.insert(key);
                self.due.insert(Target::Friend(key), now + PEEK);
            }
            Ask::Rouse(key) => {
                if !self.links.contains_key(&key) {
                    self.roused.insert(key);
                    self.falls.remove(&key);
                    self.due.insert(Target::Friend(key), now);
                }
            }
            Ask::Read(key) => {
                for bed in self.beds.values_mut() {
                    bed.wakes.remove(&key);
                }
            }
            Ask::Bedside => {
                // Outro dispositivo meu me acorda. Ele atende: é com ele que me ligo.
                if self.naps && self.front.is_none() {
                    self.bedside.clear();
                    self.attend();
                }
            }
            Ask::Do(key, deed) => self.pass_on(key, deed),
            Ask::Kin(number, event) => self.heard_kin(number, *event),
            Ask::Reach(keys, expects) => {
                self.expects = expects;
                for key in self.courier.set_reach(keys) {
                    // Aqui não se gasta nada: já pode procurar.
                    if self.is_friend(key) && !self.links.contains_key(&key) {
                        self.due.insert(Target::Friend(key), now);
                    }
                }
            }
            // Quem atende por mim também o recebeu.
            Ask::Carried(..) if self.front.is_some() => {}
            Ask::Carried(from, data) => {
                let Some(door) = self.doors.get(&from).cloned() else { return };
                if let Some((request, mark)) = self.courier.receive(&door.pair, &data) {
                    let courier = self.courier.clone();
                    let back = Return { courier, to: from, door, mark };
                    self.receive(Knock::new(request, Line::by_courier(back)));
                }
            }
            Ask::Claim => self.take_over(),
            Ask::Bridge(server) => {
                if self.bridge != server {
                    self.bridge = server;
                    self.is_bridged = false;
                    self.cross_bridge(now);
                }
            }
            Ask::Ways(ways) => {
                let new: Vec<_> =
                    ways.keys().filter(|key| !self.ways.contains_key(key)).copied().collect();
                self.ways = ways;
                for key in new {
                    // Antes não havia por onde.
                    if self.theirs.contains_key(&key) && !self.links.contains_key(&key) {
                        self.due.insert(Target::Friend(key), now);
                    }
                }
            }
            Ask::Deaf => {
                let is_open = self.status.contains(&Status::Online);
                if self.front.is_none() && !self.naps && !is_open {
                    self.take_over();
                }
            }
            Ask::Quiet(number) => {
                // Ele pode ter voltado enquanto eu conferia.
                let is_it = self.front.as_ref().is_some_and(|kin| kin.number == number);
                if is_it && self.quiet.is_some() {
                    let _ = self.events.send(FriendEvent::Moving);
                    self.quiet = None;
                    let front = self.front.take();
                    self.leave_front(End::Lost);
                    front.into_iter().for_each(|kin| drop(thread::spawn(move || kin.room.leave())));
                    self.attend();
                }
            }
            Ask::Freeze => {}
            Ask::Speak(room) => {
                let Some(me) = self.my_device() else { return };
                let mine = room.map(|room| (me, room));
                if self.front.is_some() {
                    self.send_kin(self.front.iter(), &Own::Speaks(mine.clone()));
                }
                self.heard_speaker(me, mine);
            }
            // Só quem atende está ligado a todos.
            Ask::Note(page) => {
                self.send_kin(self.front.iter().chain(&self.kin), &Own::Note(hex(&page)));
            }
            Ask::Talks(to, words) => {
                let all = self.front.iter().chain(&self.kin);
                self.send_kin(all.filter(|kin| kin.device == Some(to)), &Own::Talks(words));
            }
            Ask::Ended { key, link, connected, farewell } => {
                if self.links.get(&key).is_none_or(|known| known.number != link) {
                    return;
                }
                // Os meus outros dispositivos também deixam de o ver, se ainda não souberam.
                let gone = self.links.remove(&key);
                let mirror = gone.as_ref().and_then(|link| link.mirror.as_ref());
                if let Some((front, mirror)) = self.front.as_mut().zip(mirror) {
                    front.missed.extend(mirror.unread());
                }
                let was_shown = gone.as_ref().is_some_and(|link| link.shown.is_some());
                let is_asleep = self.asleep.contains(&key);
                // Quem cochila continua online também para eles.
                if was_shown && !is_asleep {
                    self.send_kin(self.kin.iter(), &Own::Gone(key));
                }
                // Com dois dispositivos meus chegando juntos, o amigo pode ter ficado com a ligação do outro, que
                // já a largou para mim. Não foi ele quem fechou o programa.
                let is_young = gone.is_some_and(|link| link.since.elapsed() < SETTLES);
                // O tchau de uma ligação que nem se formou é o de outra, que ela substituiu.
                let is_mixed = farewell && is_young && (self.has_kin() || !connected);
                if (connected || farewell) && !is_mixed {
                    self.falls.remove(&key);
                }
                let wait = match farewell {
                    true if is_asleep => PEEK,
                    true if link <= self.stale => Duration::ZERO,
                    true if is_mixed => self.fall(key),
                    true => LOOK_AGAIN,
                    false => self.fall(key),
                };
                // Cochilando, quem procura é o outro.
                if self.is_friend(key) && !self.naps {
                    self.due.insert(Target::Friend(key), now + wait);
                }
            }
            // A porta de reserva já se fechou, e isto ainda estava a caminho.
            Ask::Door(Command::Meeting(place, _)) if place > 0 && !self.has_spares => {}
            Ask::Door(Command::Meeting(place, status)) => {
                // Quem abriu desde que ele voltou só me procurou nele, e não achou.
                let is_main_back = place == 0 && status == Status::Online && self.lost.is_some();
                if place == 0 {
                    match status {
                        // Ser trocado por outro dispositivo meu também prova que ele responde.
                        Status::Online | Status::Taken => {
                            self.lost = None;
                            self.back.get_or_insert(now);
                        }
                        Status::Down | Status::Full => {
                            self.back = None;
                            self.lost.get_or_insert(now);
                        }
                        Status::Connecting => {}
                    }
                }
                if let Some(known) = self.status.get_mut(place) {
                    *known = status;
                }
                // Outro dispositivo meu acabou de chegar: antes de incomodar alguém, me ligo a ele.
                let is_kin = self.has_kin() && self.misses == 0;
                let is_elsewhere = self.status.contains(&Status::Taken)
                    && !self.status.contains(&Status::Online)
                    && !is_kin;
                if self.is_elsewhere != is_elsewhere && status != Status::Connecting {
                    self.is_elsewhere = is_elsewhere;
                    let _ = self.events.send(FriendEvent::Elsewhere(is_elsewhere));
                }
                let is_full =
                    self.status.contains(&Status::Full) && !self.status.contains(&Status::Online);
                if self.is_full != is_full {
                    self.is_full = is_full;
                    let _ = self.events.send(FriendEvent::Full(is_full));
                }
                let is_fresh = is_main_back || self.swept.is_none_or(|at| now - at > REOPEN);
                match status {
                    // A porta de quem cochila só se refez. Procurar todos abriria uma ligação com cada um, e o
                    // celular não dormiria mais.
                    Status::Online if self.naps => {}
                    // Acabei de chegar, ou a internet voltou: os outros precisam saber.
                    Status::Online if is_fresh => {
                        self.swept = Some(now);
                        self.absent.clear();
                        // Um servidor de grupo que está ligando pode dispensar a pergunta.
                        let wait = if self.expects { EXPECTS } else { Duration::ZERO };
                        self.targets().into_iter().for_each(|target| {
                            let wait = match &target {
                                Target::Friend(key) if !self.courier.reaches(*key) => wait,
                                _ => Duration::ZERO,
                            };
                            self.due.insert(target, now + wait);
                        });
                    }
                    Status::Taken => {
                        if is_kin && self.links.values().any(|link| link.mirror.is_none()) {
                            let _ = self.events.send(FriendEvent::Moving);
                        }
                        let wait = if is_kin { Duration::ZERO } else { self.patience() };
                        self.reopen.get_or_insert(now + wait);
                    }
                    _ => {}
                }
            }
            Ask::Door(Command::Knock(knock)) => self.receive(*knock),
            Ask::Door(_) => {}
            Ask::Answered(target, outcome) => {
                self.asking -= 1;
                let mut is_back_soon = false;
                if let Target::Friend(key) = target {
                    // Tenho algo para quem cochila, e a porta dele pode só estar voltando de uma troca de rede:
                    // insisto um pouco. Um celular que ficou sem bateria também não responde, e não está online.
                    let is_roused = self.asleep.contains(&key) && self.roused.contains(&key);
                    let is_lost = matches!(outcome, Outcome::Absent)
                        || (is_roused && matches!(outcome, Outcome::Lost));
                    if is_lost {
                        let times = self.absent.entry(key).or_default();
                        *times += 1;
                        is_back_soon = is_roused && *times <= 3;
                        if !is_back_soon {
                            self.roused.remove(&key);
                            // Quem acaba de voltar à tela ainda mostra os amigos como estavam.
                            let _ = self.events.send(FriendEvent::Vanished(key));
                            if self.asleep.remove(&key) {
                                self.send_kin(self.kin.iter(), &Own::Gone(key));
                            }
                        }
                    } else if !matches!(outcome, Outcome::Lost | Outcome::Asleep) {
                        self.absent.remove(&key);
                    }
                }
                let wait = match (&target, outcome) {
                    _ if is_back_soon => BACK_SOON,
                    (Target::Friend(key), Outcome::Noted(theirs)) => {
                        self.learn(*key, theirs);
                        self.tell_apart(*key);
                        self.start(*key);
                        // Quem começa é ele. Se a ligação não vier, o aviso se perdeu ou chegou cedo
                        // demais: repete, cada vez com menos pressa.
                        let is_settled = self.links.contains_key(key)
                            || self.starts.contains_key(key)
                            || matches!(self.way(*key), Way::Nowhere);
                        if is_settled { LOOK_AGAIN } else { self.fall(*key) }
                    }
                    (Target::Asked(code), Outcome::Noted(_) | Outcome::Left) => {
                        let _ = self.events.send(FriendEvent::Delivered(code.clone()));
                        LOOK_AGAIN
                    }
                    (Target::Friend(_), Outcome::Asleep) => PEEK,
                    (Target::Friend(key), Outcome::Lost) => self.fall(*key),
                    (Target::Friend(_), Outcome::Absent | Outcome::Left) => LOOK_AGAIN,
                    (Target::Asked(_), Outcome::Absent | Outcome::Lost | Outcome::Asleep) => {
                        ASK_AGAIN
                    }
                };
                // Pode ter saído da lista, ou já ser hora de procurar de novo.
                if let Some(at) = self.due.get_mut(&target).filter(|at| **at > now) {
                    *at = now + wait;
                }
            }
        }
    }

    /// Mais uma vez não deu certo. Devolve quanto esperar.
    fn fall(&mut self, key: PublicKey) -> Duration {
        let falls = self.falls.entry(key).or_default();
        let wait = AFTER_FALL[(*falls).min(AFTER_FALL.len() - 1)];
        *falls += 1;
        Duration::from_secs(wait)
    }

    fn is_friend(&self, key: PublicKey) -> bool {
        self.book.friends.iter().any(|(friend, _)| *friend == key)
    }

    /// De cada dupla, só um começa a ligação. Assim nunca há duas ao mesmo tempo.
    fn i_start(&self, key: PublicKey) -> bool {
        self.me.key() < key
    }

    /// Todos com quem falta me ligar.
    fn targets(&self) -> Vec<Target> {
        let friends = self.book.friends.iter().map(|(key, _)| *key);
        let away = friends.filter(|key| !self.links.contains_key(key)).map(Target::Friend);
        away.chain(self.book.asked.iter().cloned().map(Target::Asked)).collect()
    }

    fn set_book(&mut self, mut book: Book) {
        self.whole = book.clone();
        // Um banido do programa continua na minha lista, e ninguém se liga a ele.
        let now = crate::room::newest_epoch();
        book.friends.retain(|(key, _)| !self.network.is_banned(*key));
        book.asked.retain(|id| self.network.medals.ban_of_id(id, now).is_none());
        // De quem desisti, o pedido não pode chegar depois.
        for given_up in self.book.asked.iter().filter(|asked| !book.asked.contains(asked)) {
            let code = given_up.clone();
            if !book.friends.iter().any(|(key, _)| self::code(*key) == code)
                && let Some(letter) = self.me.letter(&code)
            {
                let servers = self.network.meeting.clone();
                thread::spawn(move || meeting::leave(&servers, &code, &letter, None));
            }
        }
        let before = std::mem::replace(&mut self.book, book).wary;
        let (me, friends) = (&self.me, &self.book.friends);
        self.doors.retain(|key, _| friends.iter().any(|(friend, _)| friend == key));
        for (key, mailbox) in friends {
            if !self.doors.contains_key(key)
                && let Some(door) = Door::to(me, (*key, *mailbox), &self.courier)
            {
                self.doors.insert(*key, Arc::new(door));
            }
        }
        self.links.retain(|key, _| friends.iter().any(|(friend, _)| friend == key));
        self.weigh(&before);
        let targets = self.targets();
        self.due.retain(|target, _| targets.contains(target));
        for target in targets {
            self.due.entry(target).or_insert_with(Instant::now);
        }
    }

    /// Procura quem está na hora.
    fn review(&mut self, now: Instant) {
        if !self.naps && self.reopen.is_some_and(|at| at <= now) {
            self.reopen = None;
            self.attend();
        }
        self.look_at_spares(now);
        self.look_beside();
        self.look_near();
        self.start_through(now);
        self.relieve();
        self.look_at_front(now);
        self.look_at_quiet(now);
        self.show_friends();
        self.wake_beds(now);
        self.hand_over();
        self.carry_files();
        // Quem procura os amigos é quem atende.
        if self.front.is_some() {
            return;
        }
        let (left, since) = self.allowance;
        let earned = now.duration_since(since).as_secs_f32() * PER_SECOND;
        self.allowance = ((left + earned).min(BURST), now);
        // Sem a minha porta aberta, só responde quem está em um servidor comigo.
        let is_open = self.status.contains(&Status::Online);
        let answers = |target: &Target| {
            is_open || matches!(target, Target::Friend(key) if self.courier.reaches(*key))
        };
        let ready = self.due.iter().filter(|(target, at)| **at <= now && answers(target));
        let ready: Vec<_> = ready.map(|(target, _)| target.clone()).collect();
        for target in ready {
            if self.asking >= MOST_ASKING || self.allowance.0 < 1.0 {
                return;
            }
            if matches!(&target, Target::Friend(key) if self.links.contains_key(key)) {
                self.due.insert(target, now + LOOK_AGAIN);
                continue;
            }
            self.allowance.0 -= 1.0;
            self.asking += 1;
            self.due.insert(target.clone(), now + LOOK_AGAIN);
            self.look_for(target);
        }
    }

    /// O principal caiu, ou voltou: as portas de reserva se abrem, ou se fecham.
    fn look_at_spares(&mut self, now: Instant) {
        if self.meetings.is_empty() || self.network.meeting.len() < 2 {
            return;
        }
        let is_past =
            |since: Option<Instant>, wait| since.is_some_and(|at| now.duration_since(at) >= wait);
        if !self.has_spares && is_past(self.lost, SPARES) {
            self.has_spares = true;
            self.open_from(1, usize::MAX);
        } else if self.has_spares && is_past(self.back, RESTS) {
            self.has_spares = false;
            self.meetings.truncate(1);
            self.status[1..].fill(Status::Connecting);
        }
    }

    /// Onde procurar os amigos: eles atendem onde eu atendo.
    fn places(&self) -> Vec<String> {
        let is_well = !self.has_spares && self.lost.is_none();
        let count = if is_well { 1 } else { usize::MAX };
        self.network.meeting.iter().take(count).cloned().collect()
    }

    /// Conta que estou aqui, ou pede amizade, sem travar a mesa.
    fn look_for(&self, target: Target) {
        let (servers, name) = (self.places(), self.name.clone());
        let door = match &target {
            Target::Friend(key) => self.doors.get(key).cloned(),
            Target::Asked(_) => None,
        };
        let absent = match &target {
            Target::Friend(key) => self.absent.get(key).copied(),
            Target::Asked(_) => None,
        };
        let trusts = match &target {
            Target::Friend(key) => Some(self.trusts(*key)),
            Target::Asked(_) => None,
        };
        let (me, asks) = (self.me.clone(), self.asks.clone());
        let peeks = matches!(&target, Target::Friend(key)
            if self.asleep.contains(key) && !self.roused.contains(key));
        if let Some(door) = door.clone().filter(|_| peeks) {
            thread::spawn(move || {
                let outcome = match meeting::is_open(&servers, &door.code) {
                    Some(true) => Outcome::Asleep,
                    Some(false) => Outcome::Absent,
                    None => Outcome::Lost,
                };
                let _ = asks.send(Ask::Answered(target, outcome));
            });
            return;
        }
        thread::spawn(move || {
            let answer = match (&target, door) {
                (Target::Asked(code), _) => knock(&servers, code, me.approach(code), &name),
                (_, Some(door)) => {
                    let request = Request { trusts, ..empty(&door.code, &name) };
                    let ask = |servers: &[String]| door.knock(servers, &request);
                    // Pelo servidor de grupo, só se pergunta uma vez.
                    match absent.filter(|_| !door.courier.reaches(door.key)) {
                        Some(turn) => look_again(&servers, turn, ask),
                        None => ask(&servers),
                    }
                }
                (_, None) => Err(io::ErrorKind::NotFound.into()),
            };
            let outcome = match (answer, &target) {
                (Ok(Response::Noted), _) => Outcome::Noted(None),
                (Ok(Response::Come(word)), Target::Friend(_)) => {
                    Outcome::Noted(Some(word == TRUSTS))
                }
                (Err(error), Target::Friend(_)) if error.kind() == io::ErrorKind::TimedOut => {
                    Outcome::Lost
                }
                (_, Target::Asked(code)) => {
                    let request = Request { approach: Some(me.approach(code)), ..empty("", &name) };
                    let is_left = me.letter(code).is_some_and(|letter| {
                        meeting::leave(&servers, code, &letter, Some(&request))
                    });
                    if is_left { Outcome::Left } else { Outcome::Absent }
                }
                _ => Outcome::Absent,
            };
            let _ = asks.send(Ask::Answered(target, outcome));
        });
    }

    fn is_forming(&self, key: PublicKey) -> bool {
        self.links.get(&key).is_some_and(|link| link.since.elapsed() < FORMING)
    }

    /// Para uma conversa a dois.
    fn pair_network(&self) -> Network {
        Network { pair: true, reduced: 0, blocked: Vec::new(), ..self.network.clone() }
    }

    fn trusts(&self, key: PublicKey) -> bool {
        !self.book.wary.contains(&key)
    }

    /// O que ele disse da última vez. Uma versão que não sabe dizer trata todo amigo como de confiança.
    fn learn(&mut self, key: PublicKey, theirs: Option<bool>) {
        match theirs {
            Some(theirs) => _ = self.theirs.insert(key, theirs),
            None => _ = self.theirs.remove(&key),
        }
    }

    /// Direto só com a confiança dos dois. Sem ela, por um servidor em que estamos os dois.
    fn way(&self, key: PublicKey) -> Way {
        let theirs = self.theirs.get(&key);
        if self.trusts(key) && theirs != Some(&false) {
            return Way::Direct;
        }
        // Quem não conhece este caminho responderia com o endereço dele.
        let all = self.ways.get(&key).filter(|_| theirs.is_some());
        let first = all.and_then(|all| all.iter().min_by(|a, b| a.server.cmp(&b.server)));
        first.cloned().map_or(Way::Nowhere, Way::Through)
    }

    /// A conversa com ele por este servidor. Ninguém fica sabendo onde o outro está e, se os dois confiarem, ela
    /// passa a ir direto no meio do caminho.
    fn through(&self, key: PublicKey, bypass: &Bypass) -> Option<Network> {
        let lent = self.doors.get(&key)?.lent(bypass);
        let (server, pass) = (lent.server, Some(lent.pass));
        let relay =
            RelayPass { server, ticket: Ticket::random().ok()?, lent: pass, is_ample: true };
        Some(Network {
            relay: Some(relay),
            hidden: true,
            close: if self.trusts(key) { vec![key] } else { Vec::new() },
            through: Some(bypass.server.clone()),
            ..self.pair_network()
        })
    }

    /// Mudei de ideia sobre alguém: a conversa aberta muda de caminho.
    fn weigh(&mut self, before: &[PublicKey]) {
        let now = Instant::now();
        let changed = |key: &&PublicKey| before.contains(key) != self.book.wary.contains(key);
        let all: HashSet<_> =
            before.iter().chain(&self.book.wary).filter(changed).copied().collect();
        for key in all {
            let trusts = self.trusts(key);
            let link = self.links.get(&key).filter(|link| link.mirror.is_none());
            let is_relayed = link
                .and_then(|link| link.tap.person())
                .is_some_and(|it| it.path == Some(Path::Relayed));
            match link {
                Some(link) if trusts || is_relayed => {
                    let close = if trusts { vec![key] } else { Vec::new() };
                    let _ = link.commands.send(Command::Closest(close));
                }
                // Ia direto, e não pode mais.
                Some(link) => {
                    let _ = link.commands.send(Command::Leave);
                    self.due.insert(Target::Friend(key), now + SOON);
                }
                None => _ = self.due.insert(Target::Friend(key), now),
            }
        }
    }

    /// O servidor já conhece o caminho: liga para quem esperava por isso.
    fn start_through(&mut self, now: Instant) {
        let ready: Vec<_> =
            self.starts.iter().filter(|(_, at)| **at <= now).map(|(key, _)| *key).collect();
        for key in ready {
            self.starts.remove(&key);
            let Way::Through(bypass) = self.way(key) else { continue };
            let door = self.doors.get(&key).filter(|_| self.front.is_none() && !self.naps);
            let Some(door) = door.cloned() else { continue };
            let Some(network) = self.through(key, &bypass) else { continue };
            let secret = door.code.clone();
            let network = Network { door: Some(door), ..network };
            self.add_link(key, Room::call_friend(secret, &self.name, network));
        }
    }

    /// O amigo está com o programa aberto: liga para ele, se couber a mim.
    fn start(&mut self, key: PublicKey) {
        // Já me ligo a quem atende: uma ligação minha tomaria o lugar da dele. Se não der, procuro de novo.
        if self.front.is_some() {
            return;
        }
        let Some(door) = self.doors.get(&key).filter(|_| self.i_start(key)).cloned() else {
            return;
        };
        if self.is_forming(key) || self.starts.contains_key(&key) {
            return;
        }
        match self.way(key) {
            Way::Direct => {}
            Way::Through(bypass) => {
                let _ = self.events.send(FriendEvent::Bridge(door.lent(&bypass)));
                self.starts.insert(key, Instant::now() + SOON);
                return;
            }
            Way::Nowhere => return,
        }
        let secret = door.code.clone();
        let network = Network { door: Some(door), ..self.pair_network() };
        self.add_link(key, Room::call_friend(secret, &self.name, network));
    }

    fn add_link(&mut self, key: PublicKey, room: Room) {
        self.add_with(key, room, None);
    }

    fn add_with(&mut self, key: PublicKey, room: Room, mirror: Option<Mirror>) {
        self.asleep.remove(&key);
        self.roused.remove(&key);
        self.last_link += 1;
        let (number, tap) = (self.last_link, room.tap());
        if mirror.is_none() {
            let asks = self.asks.clone();
            tap.board.listen(move |event| {
                if mirror::is_told(event) {
                    let _ = asks.send(Ask::Heard(key, number, Box::new(event.clone())));
                }
            });
        }
        let link = Link {
            number,
            commands: room.sender(),
            since: Instant::now(),
            tap,
            mirror,
            shown: None,
            face: None,
            origins: HashMap::new(),
        };
        self.links.insert(key, link);
        let _ = self.events.send(FriendEvent::Linked { key, link: number, room });
    }

    fn my_device(&self) -> Option<PublicKey> {
        self.network.linked.as_ref().map(|linked| linked.device.public())
    }

    /// `device` entrou em uma chamada, e a voz passa a ser dele, ou saiu da que estava.
    fn heard_speaker(&mut self, device: PublicKey, now: Option<(PublicKey, String)>) {
        let is_his = self.speaker.as_ref().is_some_and(|(it, _)| *it == device);
        let now = now.filter(|(it, _)| *it == device);
        if now.is_none() && !is_his {
            return;
        }
        self.set_speaker(now);
        if self.front.is_none() {
            self.send_kin(self.kin.iter(), &Own::Speaks(self.speaker.clone()));
        }
    }

    fn set_speaker(&mut self, now: Option<(PublicKey, String)>) {
        if self.speaker == now {
            return;
        }
        let me = self.my_device();
        self.speaker = now;
        let other = self.speaker.clone().filter(|(device, _)| Some(*device) != me);
        let _ = self.events.send(FriendEvent::Speaks(other.map(|(_, room)| room)));
    }

    fn has_kin(&self) -> bool {
        self.network.linked.as_ref().is_some_and(|linked| linked.roster.devices.len() > 1)
    }

    /// Quanto esperar para procurar de novo quem atende. Cada vez custa ao ponto de encontro.
    fn patience(&self) -> Duration {
        if self.has_kin() { REOPEN * [1, 5, 15][self.misses.clamp(1, 3) - 1] } else { REOPEN }
    }

    /// Para falar com os meus outros dispositivos. A lista que eu conheço decide quem é um deles.
    fn kin_network(&self) -> Network {
        let mut network = Network {
            identity: self.network.identity.clone(),
            linked: self.network.linked.clone(),
            meeting: self.network.meeting.clone(),
            stun: self.network.stun.clone(),
            gateway: self.network.gateway,
            pair: true,
            // Entre os meus, cada um diz o que é.
            presence: Standing { on_phone: self.network.is_phone, ..Standing::default() },
            ..Network::default()
        };
        if let Some(linked) = &self.network.linked {
            network.rosters.insert(self.me.key(), linked.roster.clone());
        }
        network
    }

    /// O caminho entre os meus dispositivos pelo servidor de grupo. Todos calculam a mesma senha, e ninguém mais.
    fn lent(&self) -> Option<Lent> {
        let server = self.bridge.clone()?;
        let whole = digest(&SHA256, format!("{}ponte{server}", self.me.own_secret()?).as_bytes());
        Some(Lent { server, pass: whole.as_ref().first_chunk().copied()? })
    }

    fn bridged(&self, network: Network) -> Network {
        let relay =
            self.lent().zip(Ticket::random().ok()).map(|(Lent { server, pass }, ticket)| {
                RelayPass { server, ticket, lent: Some(pass), is_ample: false }
            });
        Network { relay, ..network }
    }

    /// Direto não deu, e há um servidor de grupo: o próximo pedido vai por ele. Falso se não há o que tentar.
    fn cross_bridge(&mut self, now: Instant) -> bool {
        if !self.has_no_path || self.is_bridged || self.front.is_some() || self.naps {
            return false;
        }
        let Some(lent) = self.lent() else { return false };
        let _ = self.events.send(FriendEvent::Bridge(lent));
        (self.is_bridged, self.misses) = (true, 0);
        self.reopen = Some(now + SOON);
        true
    }

    /// Sou um computador, e quem atende é um celular: atendo eu. A lista daqui não pode depender da bateria nem da
    /// internet dele, que se liga a mim em seguida.
    fn relieve(&mut self) {
        if self.network.is_phone || self.naps {
            return;
        }
        let is_phone = |kin: &&Kin| {
            kin.is_ready()
                && kin.room.snapshot().people.iter().any(|it| it.connected && it.on_phone)
        };
        let Some(front) = self.front.as_ref().filter(is_phone) else { return };
        // O que houver até ele voltar fica guardado.
        if let Some(device) = front.device {
            self.beds.insert(device, Bed::default());
        }
        let speaker = self.speaker.clone();
        self.take_over();
        // Ele continua na chamada em que estava.
        self.set_speaker(speaker);
    }

    /// Quem atende parou de responder. Se a internet daqui funciona, não espero: outro atende.
    fn look_at_quiet(&mut self, now: Instant) {
        let front = self.front.as_ref().filter(|kin| kin.is_ready() && !self.naps);
        let is_here = |kin: &Kin| kin.room.snapshot().people.iter().any(|it| it.connected);
        let Some(front) = front.filter(|kin| !is_here(kin)) else {
            self.quiet = None;
            return;
        };
        let (since, is_asked) = self.quiet.get_or_insert((now, false));
        if *is_asked || now.duration_since(*since) < FRONT_QUIET {
            return;
        }
        *is_asked = true;
        let (servers, code, asks, number) =
            (self.network.meeting.clone(), self.code.clone(), self.asks.clone(), front.number);
        thread::spawn(move || {
            if meeting::is_open(&servers, &code).is_some() {
                let _ = asks.send(Ask::Quiet(number));
            }
        });
    }

    fn new_kin(&mut self, room: Room) -> Kin {
        self.last_kin += 1;
        let (number, asks) = (self.last_kin, self.asks.clone());
        room.tap().board.listen(move |event| {
            let is_mine = matches!(
                event,
                Event::Own(..)
                    | Event::Over(_)
                    | Event::Unlinked(_)
                    | Event::Changing(_)
                    | Event::FileOffered { .. }
                    | Event::FileKept(_)
            );
            if is_mine {
                let _ = asks.send(Ask::Kin(number, Box::new(event.clone())));
            }
        });
        Kin {
            room,
            number,
            device: None,
            sent: RefCell::default(),
            count: Cell::new(0),
            heard: 0,
            missed: Vec::new(),
        }
    }

    /// Liga para o dispositivo que atende pela minha conta. Falso se não dá nem para tentar.
    fn seek_front(&mut self) -> bool {
        let me = (self.me.key(), self.me.approach(&self.code).mailbox);
        let Some(door) = Door::to(&self.me, me, &Arc::new(Courier::new(self.events.clone())))
        else {
            return false;
        };
        self.meetings.clear();
        self.status.fill(Status::Connecting);
        // Se eu atendia, quem me ouvia precisa procurar o novo: daqui não sai mais nada.
        for kin in std::mem::take(&mut self.kin) {
            thread::spawn(move || kin.room.leave());
        }
        let network = Network { door: Some(Arc::new(door)), ..self.kin_network() };
        let network = if self.is_bridged { self.bridged(network) } else { network };
        let room = Room::call_friend(self.code.clone(), &self.name, network);
        self.front = Some(self.new_kin(room));
        true
    }

    /// Passo a atender os amigos aqui, haja quem houver no lugar.
    fn take_over(&mut self) {
        // O relógio do outro computador pode estar adiantado.
        self.epoch = newest_epoch().max(self.epoch + 3600);
        self.reopen = None;
        self.stale = self.last_link;
        if std::mem::take(&mut self.is_elsewhere) {
            let _ = self.events.send(FriendEvent::Elsewhere(false));
        }
        self.status.fill(Status::Connecting);
        self.leave_front(End::Closed);
        self.open_doors();
    }

    /// O que atendia por mim se foi, ou assumo o lugar dele: os espelhos acabam.
    fn leave_front(&mut self, end: End) {
        if let Some(device) = self.front.take().and_then(|kin| kin.device)
            && self.speaker.as_ref().is_some_and(|(it, _)| *it == device)
        {
            self.set_speaker(None);
        }
        self.swept = None;
        self.porter.takings.clear();
        for (_, link) in self.links.extract_if(|_, link| link.mirror.is_some()) {
            if let Some(mirror) = link.mirror {
                mirror.close(end.clone());
            }
        }
    }

    /// Vou cochilar, ou acordei para a pessoa.
    fn doze(&mut self, on: bool) {
        self.naps = on;
        if !on {
            self.bedside.clear();
            if self.front.is_some() {
                return;
            }
            if self.meetings.is_empty() {
                return self.attend();
            }
            // Quem cochila também não é acordado só para eu saber que está lá.
            let now = Instant::now();
            for target in self.targets() {
                self.due.insert(target, now);
            }
            return;
        }
        // Quem procura os amigos, daqui em diante, são eles.
        self.due.clear();
        // Quem me ouve de um computador passa a atender no meu lugar: ele não gasta bateria.
        let is_computer = |kin: &Kin| {
            kin.is_ready()
                && kin.room.snapshot().people.iter().any(|it| it.connected && !it.on_phone)
        };
        if let Some(front) = self.front.take() {
            self.send_kin(std::iter::once(&front), &front.farewell());
            if self.speaker.as_ref().is_some_and(|(it, _)| Some(*it) == front.device) {
                self.set_speaker(None);
            }
            self.leave_front(End::Closed);
            thread::spawn(move || front.room.leave());
        } else if let Some(at) = self.kin.iter().position(is_computer) {
            self.send_kin(std::iter::once(&self.kin[at]), &self.kin[at].farewell());
            self.meetings.clear();
            (self.reopen, self.swept) = (None, None);
            for kin in std::mem::take(&mut self.kin) {
                thread::spawn(move || kin.room.leave());
            }
        } else {
            return;
        }
        self.checked = Instant::now();
        let Some(secret) = self.my_device().and_then(|me| bedside(&self.me, me)) else { return };
        let (door, at_door) = channel();
        let asks = self.asks.clone();
        thread::spawn(move || {
            for command in at_door {
                if let Command::Knock(knock) = command {
                    let _ = knock.note();
                    let _ = asks.send(Ask::Bedside);
                }
            }
        });
        let pass = self.me.door_pass();
        for server in self.network.meeting.iter().cloned().enumerate() {
            let (secret, nap) = (secret.clone(), &self.network.nap);
            let place =
                Meeting::open(server, secret, &pass, true, newest_epoch(), nap, door.clone());
            self.bedside.extend(place);
        }
    }

    /// Cochilando, com outro dispositivo atendendo por mim: se ele fechou, a porta dos amigos passa a ser minha.
    fn look_at_front(&mut self, now: Instant) {
        if self.bedside.is_empty() || now.duration_since(self.checked) < CHECK_FRONT {
            return;
        }
        self.checked = now;
        let (servers, code, asks) =
            (self.network.meeting.clone(), self.code.clone(), self.asks.clone());
        thread::spawn(move || {
            if meeting::is_open(&servers, &code) == Some(false) {
                let _ = asks.send(Ask::Bedside);
            }
        });
    }

    /// Acorda os dispositivos desta conta que têm algo por ler que ninguém leu aqui.
    fn wake_beds(&mut self, now: Instant) {
        if self.beds.is_empty() || self.front.is_some() {
            return;
        }
        for (device, bed) in &mut self.beds {
            let is_due = bed.wakes.values().any(|at| *at <= now);
            if !is_due || bed.knocked.is_some_and(|at| now.duration_since(at) < REOPEN) {
                continue;
            }
            bed.knocked = Some(now);
            let Some(secret) = bedside(&self.me, *device) else { continue };
            let servers = self.network.meeting.clone();
            thread::spawn(move || {
                let _ = meeting::knock(&servers, &secret, &empty(&secret, ""), || {});
            });
        }
    }

    /// O amigo acordou: vai o que esperava por ele.
    fn hand_over(&mut self) {
        if self.held.is_empty() {
            return;
        }
        let is_here = |links: &HashMap<PublicKey, Link>, key: &PublicKey| {
            let person = links.get(key).and_then(|link| link.tap.person());
            person.is_some_and(|it| it.connected && it.identity == Some(*key))
        };
        let (ready, rest) = std::mem::take(&mut self.held)
            .into_iter()
            .partition(|(_, key, _)| is_here(&self.links, key));
        self.held = rest;
        let ready: Vec<_> = ready;
        ready.into_iter().for_each(|(device, key, act)| self.act_for(device, key, act));
    }

    /// Conta a quem está ligado, e guarda para quem cochila.
    fn tell_all(&mut self, own: &Own) {
        self.send_kin(self.kin.iter(), own);
        self.beds.values_mut().for_each(|bed| bed.keep(own.clone()));
    }

    fn send_kin<'a>(&self, all: impl Iterator<Item = &'a Kin>, own: &Own) {
        let Ok(words) = serde_json::to_string(own) else { return };
        all.filter(|kin| kin.is_ready()).for_each(|kin| {
            kin.note_sent(own);
            kin.room.tell_kin(words.clone());
        });
    }

    /// Quem atende não me respondeu. Se a porta dele continua aberta, é de um computador suspenso, que não vai
    /// fechá-la tão cedo.
    fn check_deaf(&self) {
        let (servers, code, asks) =
            (self.network.meeting.clone(), self.code.clone(), self.asks.clone());
        thread::spawn(move || {
            if meeting::is_open(&servers, &code) == Some(true) {
                let _ = asks.send(Ask::Deaf);
            }
        });
    }

    fn heard_kin(&mut self, number: u64, event: Event) {
        let is_front = self.front.as_ref().is_some_and(|kin| kin.number == number);
        match event {
            Event::Over(end) if is_front => {
                let was_ready = self.front.as_ref().is_some_and(Kin::is_ready);
                self.leave_front(End::Lost);
                if was_ready {
                    // Ele pode só ter caído, ou outro já ter assumido.
                    self.attend();
                } else {
                    self.has_no_path |= matches!(end, End::NoDirectPath(_));
                    if self.cross_bridge(Instant::now()) {
                        return;
                    }
                    if matches!(end, End::Unreachable) {
                        self.check_deaf();
                    }
                    // Ninguém atendia, ou a porta mudava de mãos neste instante. Se outro chegar junto comigo,
                    // ainda vale me ligar a ele na hora. Poucas vezes: dois que não se entendem não podem
                    // disputar a porta sem parar.
                    let is_moving = matches!(
                        end,
                        End::Closed | End::Refused(Refusal::WrongInvite | Refusal::Denied)
                    );
                    if is_moving && self.empties < EMPTIES {
                        self.empties += 1;
                    } else {
                        self.misses += 1;
                    }
                    self.open_doors();
                }
            }
            Event::Over(_) => {
                let gone = self.kin.iter().find(|kin| kin.number == number);
                if let Some(device) = gone.and_then(|kin| kin.device) {
                    self.heard_speaker(device, None);
                }
                self.kin.retain(|kin| kin.number != number);
            }
            Event::Own(device, None) if is_front => {
                (self.misses, self.empties) = (0, 0);
                self.front.iter_mut().for_each(|kin| kin.device = Some(device));
                let _ = self.events.send(FriendEvent::Met);
                let me = self.my_device();
                if self.speaker.as_ref().is_some_and(|(it, _)| Some(*it) == me) {
                    self.send_kin(self.front.iter(), &Own::Speaks(self.speaker.clone()));
                }
                if std::mem::take(&mut self.is_elsewhere) {
                    let _ = self.events.send(FriendEvent::Elsewhere(false));
                }
            }
            Event::Own(device, None) => {
                let new = self.kin.iter_mut().filter(|kin| kin.number == number);
                new.for_each(|kin| kin.device = Some(device));
                let _ = self.events.send(FriendEvent::Met);
                // A quem chega, tudo de novo. Os outros recebem o que já sabem, e nada muda.
                for link in self.links.values_mut() {
                    (link.shown, link.face) = (None, None);
                }
                self.show_friends();
                self.send_kin(self.kin.iter(), &Own::Speaks(self.speaker.clone()));
                // O que houve enquanto ele cochilava, na ordem.
                if let Some(bed) = self.beds.remove(&device) {
                    let new = self.kin.iter().filter(|kin| kin.number == number);
                    let new: Vec<_> = new.collect();
                    bed.kept.iter().for_each(|own| self.send_kin(new.iter().copied(), own));
                }
            }
            Event::Own(device, Some(words)) => match serde_json::from_str(&words) {
                // Atendia por mim, e vai dormir: passo a atender aqui.
                Ok(Own::Dozing { .. }) if is_front => {
                    self.beds.insert(device, Bed::default());
                    self.take_over();
                }
                Ok(Own::Dozing { heard, missed }) => {
                    let mut bed = Bed::default();
                    let from = self.kin.iter().find(|kin| kin.number == number);
                    let lost = from.map(|kin| kin.unheard(heard, &missed)).unwrap_or_default();
                    lost.into_iter().for_each(|own| bed.keep(own));
                    self.beds.insert(device, bed);
                    self.kin.retain(|kin| kin.number != number);
                }
                Ok(Own::Do(key, act)) if !is_front => self.act_for(device, key, act),
                Ok(Own::Speaks(now)) if !is_front => self.heard_speaker(device, now),
                Ok(Own::Note(page)) => {
                    let others = self.kin.iter().filter(|kin| kin.number != number);
                    self.send_kin(others.filter(|_| !is_front), &Own::Note(page.clone()));
                    if let Some(page) = unhex(&page) {
                        let _ = self.events.send(FriendEvent::Note(page));
                    }
                }
                Ok(Own::Talks(words)) => {
                    let _ = self.events.send(FriendEvent::Talks { from: device, words });
                }
                Ok(own) if is_front => self.mirror(own),
                // De uma versão mais nova.
                _ => {}
            },
            Event::Unlinked(roster) => _ = self.events.send(FriendEvent::Unlinked(roster)),
            Event::Changing(change) => _ = self.events.send(FriendEvent::Changing(change)),
            _ => {}
        }
    }

    /// Outro dispositivo meu quer isto na conversa com este amigo.
    fn act_for(&mut self, device: PublicKey, key: PublicKey, act: Act) {
        if !self.links.contains_key(&key) && self.asleep.contains(&key) {
            if self.held.len() < MOST_KEPT && matches!(act, Act::Say(..) | Act::Call(..)) {
                self.held.push((device, key, act));
                self.roused.insert(key);
                self.due.insert(Target::Friend(key), Instant::now());
            }
            return;
        }
        let Some(link) = self.links.get_mut(&key).filter(|link| link.mirror.is_none()) else {
            return;
        };
        let mut said = 0;
        match &act {
            Act::Say(theirs, _) => {
                // Os números crescem para o amigo, venha de onde vier: só daqui eles saem.
                said = link.tap.said.fetch_add(1, Ordering::Relaxed) + 1;
                link.origins.insert(said, (device, *theirs));
                self.porter.numbers.insert((device, key, *theirs), said);
            }
            Act::Offer { number, group, name, file } => {
                let (number, group, file) = (*number, *group, *file);
                let name = clean_file_name(name);
                let new = Upload { device, key, number, group, name, file, sent: None, told: None };
                self.porter.uploads.push(new);
            }
            Act::Take { number, mine } => {
                self.porter.wants.push(Want { device, key, number: *number, mine: *mine });
            }
            Act::Stop(number) => {
                let is_it = |it: &Upload| (it.device, it.key, it.number) == (device, key, *number);
                for upload in self.porter.uploads.extract_if(.., |it| is_it(it)) {
                    if let Some((_, number)) = upload.sent {
                        let id = FileId { owner: None, number };
                        let _ = link.commands.send(Command::StopFile(id));
                    }
                }
            }
            _ => {}
        }
        let to = link.tap.person().map(|person| person.id);
        if let Some(command) = act.command(to, said) {
            let _ = link.commands.send(command);
        }
    }

    /// O que se fez aqui no espelho de um amigo vai a quem atende.
    fn pass_on(&mut self, key: PublicKey, deed: Deed) {
        let Some(front) = &self.front else { return };
        let link = self.links.get(&key).and_then(|link| link.mirror.as_ref());
        let Some(mirror) = link else { return };
        let act = match deed {
            Deed::Act(act) => act,
            Deed::Offer(Outgoing { number, name, path, size, group, .. }) => {
                let file = front.room.offer_file(None, path, size, 0).number;
                mirror.sent(number, Step::Offered, 0);
                Act::Offer { number, group, name, file }
            }
            Deed::Take(id, target, replaces) => {
                if self.porter.takings.iter().any(|it| (it.key, it.id) == (key, id)) {
                    return;
                }
                mirror.carry(id, TransferState::Running, None);
                self.porter.takings.push(Taking { key, id, target, replaces, file: None });
                Act::Take { number: id.number, mine: Mirror::is_mine(id) }
            }
            Deed::Stop(id) if id.owner.is_none() => {
                mirror.sent(id.number, Step::Cancelled, 0);
                Act::Stop(id.number)
            }
            Deed::Stop(id) => {
                mirror.carry(id, TransferState::Cancelled, None);
                let is_it = |it: &mut Taking| (it.key, it.id) == (key, id);
                for taking in self.porter.takings.extract_if(.., is_it) {
                    let snapshot = front.room.snapshot();
                    let file = taking.file.and_then(|file| porter::theirs(&snapshot, file));
                    file.into_iter().for_each(|file| front.room.stop_file(file.id));
                }
                return;
            }
        };
        self.send_kin(self.front.iter(), &Own::Do(key, act));
    }

    /// Leva adiante os arquivos que passam entre os meus dispositivos.
    fn carry_files(&mut self) {
        if self.porter.is_idle() {
            return;
        }
        if self.front.is_some() {
            self.carry_here();
        } else {
            self.carry_wants();
            self.carry_uploads();
        }
    }

    /// Outros dispositivos pediram arquivos da conversa com um amigo.
    fn carry_wants(&mut self) {
        for want in std::mem::take(&mut self.porter.wants) {
            let Want { device, key: friend, number, mine } = want;
            let Some(kin) = self.kin.iter().find(|kin| kin.device == Some(device)) else {
                continue;
            };
            let link = self.links.get(&friend).filter(|link| link.mirror.is_none());
            let mut path = self.porter.paths.get(&(friend, number)).filter(|_| mine).cloned();
            if let Some(link) = link.filter(|_| !mine) {
                let snapshot = link.tap.board.snapshot();
                match porter::theirs(&snapshot, number) {
                    Some(file) if file.path.is_some() => path.clone_from(&file.path),
                    Some(file) if !porter::is_over(&file.state) => {
                        if file.state == TransferState::Offered
                            && let Some(place) = self.porter.place(&number.to_string())
                        {
                            let _ = link.commands.send(Command::TakeFile(file.id, place, false));
                        }
                        // Ainda vem.
                        self.porter.wants.push(want);
                        continue;
                    }
                    _ => {}
                }
            }
            let own = match path.and_then(|path| Some((porter::size(&path)?, path))) {
                Some((size, path)) => {
                    let file = kin.room.offer_file(None, path, size, 0).number;
                    Own::Coming { friend, number, mine, file }
                }
                None => Own::Lost { friend, number, mine },
            };
            self.send_kin(std::iter::once(kin), &own);
        }
    }

    /// Outros dispositivos mandam arquivos a um amigo.
    fn carry_uploads(&mut self) {
        for mut upload in std::mem::take(&mut self.porter.uploads) {
            let kin = self.kin.iter().find(|kin| kin.device == Some(upload.device));
            let link = self.links.get_mut(&upload.key).filter(|link| link.mirror.is_none());
            let Some((kin, link)) = kin.zip(link) else { continue };
            let mut now = (Step::Offered, 0);
            if let Some((number, file)) = upload.sent {
                // Outra ligação com o amigo não sabe deste arquivo. Na mesma, a oferta pode ainda estar a
                // caminho da conversa: não aparecer não é ter acabado.
                now = if link.number == number {
                    let snapshot = link.tap.board.snapshot();
                    let file = porter::mine(&snapshot, file);
                    file.map_or((Step::Offered, 0), |it| (Step::of(&it.state), it.done))
                } else {
                    (Step::Cancelled, 0)
                };
            } else if let Some(file) = porter::theirs(&kin.room.snapshot(), upload.file) {
                if porter::is_over(&file.state) {
                    now.0 = Step::Cancelled;
                } else if let Some(path) = &file.path
                    && let Some(size) = porter::size(path)
                {
                    let number = link.tap.said.fetch_add(1, Ordering::Relaxed) + 1;
                    let known = |it| self.porter.numbers.get(&(upload.device, upload.key, it));
                    let group = known(upload.group).copied().unwrap_or_default();
                    link.origins.insert(number, (upload.device, upload.number));
                    let whole = (upload.device, upload.key, upload.number);
                    self.porter.numbers.insert(whole, number);
                    let name = upload.name.clone();
                    let to = link.tap.person().map(|person| person.id);
                    let path = path.clone();
                    let file = Outgoing { number, to, path, name, size, group };
                    let _ = link.commands.send(Command::OfferFile(file));
                    upload.sent = Some((link.number, number));
                } else if file.state == TransferState::Offered
                    && let Some(place) = self.porter.place(&upload.name)
                {
                    kin.room.take_file(file.id, place, false);
                }
            }
            if upload.told != Some(now) {
                upload.told = Some(now);
                let (friend, number, (step, done)) = (upload.key, upload.number, now);
                self.send_kin(std::iter::once(kin), &Own::Sent { friend, number, step, done });
            }
            if matches!(now.0, Step::Offered | Step::Running) {
                self.porter.uploads.push(upload);
            }
        }
    }

    /// O que pedi a quem atende está chegando.
    fn carry_here(&mut self) {
        let Some(front) = &self.front else { return };
        let snapshot = front.room.snapshot();
        for taking in std::mem::take(&mut self.porter.takings) {
            let link = self.links.get(&taking.key).and_then(|link| link.mirror.as_ref());
            let Some(mirror) = link else { continue };
            let file = taking.file.and_then(|file| porter::theirs(&snapshot, file));
            if let Some(file) = file {
                if file.state == TransferState::Offered {
                    front.room.take_file(file.id, taking.target.clone(), taking.replaces);
                } else {
                    mirror.carry(taking.id, file.state.clone(), Some(file));
                }
                if file.state == TransferState::Kept {
                    mirror.kept(taking.id);
                }
                if file.state == TransferState::Kept || porter::is_over(&file.state) {
                    continue;
                }
            }
            self.porter.takings.push(taking);
        }
    }

    /// Conta ao programa quem está ligado a este.
    fn look_near(&mut self) {
        let mut now: Vec<_> =
            self.front.iter().chain(&self.kin).filter_map(|kin| kin.device).collect();
        now.sort_unstable();
        now.dedup();
        if self.near != now {
            self.near.clone_from(&now);
            let _ = self.events.send(FriendEvent::Near(now));
        }
    }

    /// Sou um celular: com um computador meu aberto, é ele que conta para os amigos.
    fn look_beside(&mut self) {
        if !self.network.is_phone {
            return;
        }
        let is_computer = |kin: &Kin| {
            kin.is_ready()
                && kin.room.snapshot().people.iter().any(|it| it.connected && !it.on_phone)
        };
        let is_beside = self.front.iter().chain(&self.kin).any(is_computer);
        if self.is_beside != is_beside {
            self.is_beside = is_beside;
            self.network.presence.on_phone = !is_beside;
            let _ = self.events.send(FriendEvent::Beside(is_beside));
        }
    }

    /// Conta aos meus outros dispositivos quem está online, e o que mudou nele.
    fn show_friends(&mut self) {
        if !self.kin.iter().any(Kin::is_ready) {
            return;
        }
        let mut news = Vec::new();
        for (key, link) in self.links.iter_mut().filter(|(_, link)| link.mirror.is_none()) {
            let Some(person) = link.tap.person().filter(|it| it.identity == Some(*key)) else {
                continue;
            };
            let standing = Standing {
                mood: person.mood,
                playing: person.playing.clone(),
                listening: person.listening.clone(),
                on_phone: person.on_phone,
            };
            let now = (person.name.clone(), standing, person.phrase.clone());
            if link.shown.as_ref() != Some(&now) {
                link.shown = Some(now);
                news.push(Own::Friend(*key, Box::new(mirror::see(&person))));
            }
            let face = mirror::face(&person);
            if link.face.as_ref() != Some(&face) {
                news.push(Own::Face(*key, face.clone()));
                link.face = Some(face);
            }
        }
        news.iter().for_each(|own| self.send_kin(self.kin.iter(), own));
    }

    /// Algo aconteceu com um amigo que atendo.
    fn heard_friend(&mut self, key: PublicKey, number: u64, event: &Event) {
        let Some(link) = self.links.get_mut(&key).filter(|link| link.number == number) else {
            return;
        };
        if matches!(event, Event::Over(_)) {
            if link.shown.take().is_some() {
                self.send_kin(self.kin.iter(), &Own::Gone(key));
            }
            return;
        }
        if let Event::Offered { number, path, .. } = event {
            self.porter.paths.insert((key, *number), path.clone());
        }
        let origins = &mut link.origins;
        let Some(told) = mirror::tell(event, |number| origins.remove(&number)) else { return };
        if let Told::Mine { by: Some(_), proof } = &told
            && let Content::Text(text) = &proof.statement.content
        {
            let number = proof.statement.number;
            link.tap.board.tell(Event::Echoed { number, text: text.clone() });
        }
        if let Told::MyFile { by: Some(_), number, name, size, group } = &told {
            let id = FileId { owner: None, number: *number };
            let path = self.porter.paths.get(&(key, *number)).cloned();
            let (name, size, group) = (name.clone(), *size, *group);
            link.tap.board.tell(Event::EchoedFile { id, name, size, group, path });
        }
        self.tell_all(&Own::Told(key, told));
    }

    /// O dispositivo que atende contou isto.
    fn mirror(&mut self, own: Own) {
        // Um celular: passo a atender no lugar dele, e nada do que ele conta chega a aparecer.
        self.relieve();
        if self.front.is_none() {
            return;
        }
        let me = self.network.linked.as_ref().map(|linked| linked.device.public());
        match own {
            Own::Friend(key, seen) => {
                if !self.is_friend(key) {
                    return;
                }
                if self.links.get(&key).is_none_or(|link| link.mirror.is_none()) {
                    let asks = self.asks.clone();
                    let act = move |act| drop(asks.send(Ask::Do(key, act)));
                    let (mirror, room) = Mirror::open(key, act);
                    self.add_with(key, room, Some(mirror));
                }
                let link = self.links.get(&key);
                if let Some(mirror) = link.and_then(|link| link.mirror.as_ref()) {
                    mirror.show(*seen);
                }
            }
            Own::Face(key, face) => {
                let link = self.links.get(&key);
                if let Some(mirror) = link.and_then(|link| link.mirror.as_ref()) {
                    mirror.dress(&face);
                }
            }
            Own::Gone(key) => {
                if self.links.get(&key).is_some_and(|link| link.mirror.is_some())
                    && let Some(mirror) = self.links.remove(&key).and_then(|link| link.mirror)
                {
                    mirror.close(End::Closed);
                }
            }
            Own::Told(key, told) => {
                let is_friend = self.is_friend(key);
                let link = self.links.get(&key);
                let mirror = link.and_then(|link| link.mirror.as_ref());
                let Some(front) = &mut self.front else { return };
                front.heard = front.heard.wrapping_add(1);
                if let Some(mirror) = mirror {
                    mirror.hear(front.heard, told, me);
                } else if is_friend && !told.is_brief() {
                    front.missed.push(front.heard);
                }
            }
            Own::Coming { friend, number, mine, file } => {
                let id = Mirror::file(number, mine);
                let mut all = self.porter.takings.iter_mut();
                if let Some(taking) = all.find(|it| (it.key, it.id) == (friend, id)) {
                    taking.file = Some(file);
                }
            }
            Own::Lost { friend, number, mine } => {
                let id = Mirror::file(number, mine);
                self.porter.takings.retain(|it| (it.key, it.id) != (friend, id));
                let link = self.links.get(&friend);
                if let Some(mirror) = link.and_then(|link| link.mirror.as_ref()) {
                    mirror.carry(id, TransferState::Cancelled, None);
                }
            }
            Own::Sent { friend, number, step, done } => {
                let link = self.links.get(&friend);
                if let Some(mirror) = link.and_then(|link| link.mirror.as_ref()) {
                    mirror.sent(number, step, done);
                }
            }
            Own::Speaks(now) => self.set_speaker(now),
            Own::Do(..) | Own::Note(_) | Own::Talks(_) | Own::Dozing { .. } => {}
        }
    }

    /// Outro dispositivo da minha conta quer me ouvir. Ele ainda vai provar que é.
    fn receive_kin(&mut self, knock: Knock, approach: &Approach) {
        const MOST: usize = 10;
        let refuse = |knock: Knock| _ = knock.answer(Err(Refusal::Denied));
        let call = Door::to(&self.me, (approach.key, approach.mailbox), &self.courier);
        let request = call.and_then(|door| {
            let (content, _) = door.pair.open(&unhex(&approach.call)?, None)?;
            Request::read(&mut content.as_slice()).ok().flatten()
        });
        let is_call =
            |it: &Request| it.secret == self.code && !it.offer.is_empty() && it.returning.is_none();
        let Some(request) = request.filter(is_call) else { return refuse(knock) };
        if !self.has_kin() || self.front.is_some() || self.kin.len() >= MOST {
            return refuse(knock);
        }
        let network = self.kin_network();
        // Ele já tentou direto.
        let network = if is_relayed(&request.offer) { self.bridged(network) } else { network };
        match Room::receive_friend(self.code.clone(), &self.name, network) {
            Ok(room) => {
                let _ = room.sender().send(Command::Knock(Box::new(knock.with(request))));
                let kin = self.new_kin(room);
                self.kin.push(kin);
            }
            Err(_) => refuse(knock),
        }
    }

    /// Alguém bateu. Só chega aqui quem sabe o meu ID.
    fn receive(&mut self, knock: Knock) {
        let refuse = |knock: Knock| _ = knock.answer(Err(Refusal::Denied));
        if let Some(news) = crate::claim::news(&knock.request) {
            let _ = knock.note();
            let _ = self.events.send(FriendEvent::Medals(news));
            return;
        }
        let approach = knock.request.approach.clone();
        let Some(approach) = approach.filter(|it| is_mailbox_of(it, &self.code)) else {
            return refuse(knock);
        };
        let (key, mailbox) = (approach.key, approach.mailbox);
        let is_blocked = self.book.blocked.contains(&key) || self.network.is_banned(key);
        if key == self.me.key() && !approach.call.is_empty() {
            return self.receive_kin(knock, &approach);
        }
        if key == self.me.key() || (is_blocked && !approach.call.is_empty()) {
            return refuse(knock);
        }
        let is_known = self.is_friend(key);
        let is_expected = self.book.asked.contains(&code(key));
        if approach.call.is_empty() {
            let name = knock.request.name.clone();
            // A mesma resposta para todos: não conta se a pessoa está bloqueada.
            let _ = knock.note();
            if is_blocked {
                return;
            }
            let contact = Contact { key, mailbox, name };
            if is_known {
                self.due.insert(Target::Friend(key), Instant::now());
            } else if is_expected {
                self.accept(contact);
            } else if !self.wanted.contains(&key) {
                self.wanted.push(key);
                let _ = self.events.send(FriendEvent::Wants(contact));
            }
            return;
        }
        if !is_known && !is_expected {
            return refuse(knock);
        }
        let Some(request) = Door::to(&self.me, (key, mailbox), &self.courier).and_then(|door| {
            let (content, _) = door.pair.open(&unhex(&approach.call)?, None)?;
            Request::read(&mut content.as_slice()).ok().flatten()
        }) else {
            return refuse(knock);
        };
        if !is_known {
            self.accept(Contact { key, mailbox, name: request.name.clone() });
        }
        if request.returning.is_some() {
            // Caiu e quer voltar à mesma conversa.
            match self.links.get(&key) {
                Some(link) => _ = link.commands.send(Command::Knock(Box::new(knock.with(request)))),
                None => refuse(knock),
            }
        } else if request.secret != self.code {
            refuse(knock);
        } else if request.offer.is_empty() {
            if request.trusts.is_some() {
                let _ = knock.call_in(if self.trusts(key) { TRUSTS } else { WARY }.to_owned());
            } else {
                let _ = knock.note();
            }
            self.learn(key, request.trusts);
            self.tell_apart(key);
            self.start(key);
        } else if self.i_start(key) {
            refuse(knock);
        } else {
            let network = if let Some(server) = &request.through {
                let all = self.ways.get(&key).into_iter().flatten();
                let bypass = all.clone().find(|it| it.server == *server);
                bypass.and_then(|bypass| self.through(key, bypass))
            } else {
                // Ele conta onde está, e a minha resposta contaria onde estou.
                self.trusts(key).then(|| self.pair_network())
            };
            let Some(network) = network else { return refuse(knock) };
            match Room::receive_friend(self.code.clone(), &self.name, network) {
                Ok(room) => {
                    let _ = room.sender().send(Command::Knock(Box::new(knock.with(request))));
                    self.add_link(key, room);
                }
                Err(_) => refuse(knock),
            }
        }
    }

    /// Está aqui, e não há por onde nos ligarmos.
    fn tell_apart(&self, key: PublicKey) {
        if matches!(self.way(key), Way::Nowhere) && !self.links.contains_key(&key) {
            let _ = self.events.send(FriendEvent::Apart(key));
        }
    }

    /// Quem eu pedi respondeu que sim.
    fn accept(&mut self, contact: Contact) {
        let mut book = self.book.clone();
        if book.befriend((contact.key, contact.mailbox)) {
            self.accepted.push((contact.key, contact.mailbox));
            self.set_book(book);
        }
        let _ = self.events.send(FriendEvent::Accepted(contact));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O de quem criou o programa se escreve de um jeito e vale pelo outro.
    #[test]
    fn the_creators_id_is_read_and_shown() {
        for written in ["NEKO-YOBU-0001", " nekoyobu 0001 ", "CMZG-RG4D-7SJG"] {
            let code = read_code(written).unwrap();
            assert_eq!((&*code, crate::shown_code(&code)), ("CMZG-RG4D-7SJG", "NEKO-YOBU-0001"));
        }
        assert!(read_code("NEKO-YOBU-0002").is_none());
        let other = code(PublicKey([7; 32]));
        assert_eq!(crate::shown_code(&other), other);
        assert_eq!(read_code(&other), Some(other));
    }

    #[test]
    fn whoever_was_away_is_looked_for_in_one_place_at_a_time() {
        let servers = ["a".to_owned(), "b".to_owned()];
        let asked = std::cell::RefCell::new(Vec::new());
        let look = |turn, kind: io::ErrorKind| {
            let ask = |some: &[String]| {
                asked.borrow_mut().push(some.concat());
                Err(kind.into())
            };
            let _ = look_again(&servers, turn, ask);
            std::mem::take(&mut *asked.borrow_mut())
        };
        assert_eq!(look(1, io::ErrorKind::NotFound), ["b"]);
        assert_eq!(look(2, io::ErrorKind::NotFound), ["a"]);
        // Fora do ar, ou com a cota do dia no fim: vale perguntar ao outro.
        assert_eq!(look(1, io::ErrorKind::ConnectionRefused), ["b", "a"]);
        let found = look_again(&servers, 0, |some| {
            assert_eq!(some, ["a"]);
            Ok(Response::Noted)
        });
        assert!(matches!(found, Ok(Response::Noted)));
    }

    #[test]
    fn codes_are_read_however_they_are_written() {
        let me = Identity::from_seed(&[7; 32]).unwrap();
        let code = code(me.key());
        let loose = code.replace('-', "").to_lowercase();
        for text in [code.clone(), loose.clone(), format!("  {} {}\n", &loose[..5], &loose[5..])] {
            assert_eq!(read_code(&text).as_ref(), Some(&code), "{text}");
        }
        for text in ["", "ABCD-EFGH", "ABCD-EFGH-JKL1", "ABCD-EFGH-JKLO", "ABCD-EFGH-JKLÇ"] {
            assert_eq!(read_code(text), None, "{text}");
        }
    }

    #[test]
    fn only_the_two_of_them_read_the_call() {
        let new = || Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let (ana, leo, eve) = (new(), new(), new());
        let (to_leo, to_ana) = (ana.approach(&code(leo.key())), leo.approach(&code(ana.key())));
        assert!(is_mailbox_of(&to_leo, &code(leo.key())));
        // Mandado a outra pessoa, com outra caixa ou por outra chave, não vale.
        assert!(!is_mailbox_of(&to_leo, &code(eve.key())));
        let swapped = Approach { mailbox: to_ana.mailbox, ..to_leo.clone() };
        assert!(!is_mailbox_of(&swapped, &code(leo.key())));
        let stolen = Approach { key: eve.key(), ..to_leo.clone() };
        assert!(!is_mailbox_of(&stolen, &code(leo.key())));

        let pair = ana.pair(leo.key(), to_ana.mailbox).unwrap();
        assert_eq!(leo.pair(ana.key(), to_leo.mailbox).unwrap(), pair);
        assert_ne!(eve.pair(leo.key(), to_ana.mailbox).unwrap(), pair);
        assert_ne!(eve.pair(ana.key(), to_leo.mailbox).unwrap(), pair);
        assert_eq!(unhex(&hex(&[0, 7, 255])), Some(vec![0, 7, 255]));
        assert!(unhex("abc").is_none() && unhex("zz").is_none() && unhex("éé").is_none());
    }
}
