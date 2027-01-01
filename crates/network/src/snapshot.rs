//! Retrato da sala para a tela, e o que aconteceu para os sons.

use std::fmt;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::str::FromStr;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use base64::Engine as _;
use nekoyobu_domain::Role;
use nekoyobu_protocol::{
    Change, Codec, Ink, Invite, Keeping, Mood, PeerId, PublicKey, RadioNote, Reel, Refusal, Roster,
    Sketch, Stream, Taste, Tune, clean_name, clean_text,
};

use crate::feed::{Each, Feed};
use crate::{Look, Photo, Preview, Proof, photo};
use nekoyobu_transfer::FileTrouble;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Entering,
    /// O anfitrião está decidindo se deixa entrar.
    Waiting,
    InRoom,
    /// A conexão com o anfitrião caiu. A sala tenta voltar sozinha.
    Reconnecting,
    Over,
}

/// Por onde a voz desta pessoa passa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Path {
    Local,
    Internet,
    /// Pelo servidor do grupo.
    Relayed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Person {
    pub id: PeerId,
    pub name: String,
    pub is_host: bool,
    /// A conexão direta com esta pessoa está pronta.
    pub connected: bool,
    /// Já esteve ligada e caiu.
    pub returning: bool,
    pub mic_muted: bool,
    pub deafened: bool,
    /// Quanto ela reduziu o próprio áudio, em porcentagem. Zero, nada.
    pub reduced: u8,
    /// Ida e volta até ela.
    pub round_trip: Duration,
    pub path: Option<Path>,
    pub voice_received: u32,
    pub voice_lost: u32,
    /// A tela e a câmera que ela envia.
    pub stream: Each<Option<Stream>>,
    /// Estou recebendo dela.
    pub watched: Each<bool>,
    /// Ela está recebendo de mim.
    pub watches_me: Each<bool>,
    /// O máximo que ela quer receber da minha tela.
    pub taste: Taste,
    /// Recebe agora a versão mais leve dela.
    pub is_on_light: bool,
    /// O programa dela sabe mandar uma tela mais leve a quem pedir.
    pub has_tastes: bool,
    /// Quem assiste à tela dela, se o programa dela já conta. `None` sou eu.
    pub watchers: Vec<Option<PeerId>>,
    /// Ela me deixa desenhar na tela dela.
    pub lets_draw: bool,
    /// Formatos que o computador dela mostra.
    pub plays: Vec<Codec>,
    /// A chave que ela provou ter. `None` até provar, ou em versões que não têm.
    pub identity: Option<PublicKey>,
    /// Já devia ter provado. É de uma versão antiga, ou há alguém no meio da conversa.
    pub unproven: bool,
    /// De onde ela fala. `None` antes de ligar.
    pub address: Option<SocketAddr>,
    /// O arquivo como veio. Quem mostra confere.
    pub photo: Photo,
    /// A versão animada, se houver e já tiver chegado.
    pub motion: Photo,
    /// A imagem larga do perfil dela.
    pub banner: Look,
    /// O efeito em volta da foto dela.
    pub effect: Look,
    /// Como ela quer aparecer. Só entre amigos.
    pub mood: Mood,
    /// Só pelo celular, sem nenhum computador aberto. Também só entre amigos.
    pub on_phone: bool,
    pub playing: Option<Playing>,
    pub listening: Option<Listening>,
    /// A frase do perfil dela. Vazia, não há.
    pub phrase: String,
}

impl Person {
    /// Um amigo que outro dispositivo meu atende.
    #[must_use]
    pub fn beyond(id: PeerId, key: PublicKey) -> Self {
        Self {
            id,
            name: String::new(),
            is_host: false,
            connected: true,
            returning: false,
            mic_muted: false,
            deafened: false,
            reduced: 0,
            round_trip: Duration::ZERO,
            path: None,
            voice_received: 0,
            voice_lost: 0,
            stream: Each::default(),
            watched: Each::default(),
            watches_me: Each::default(),
            taste: Taste::default(),
            is_on_light: false,
            has_tastes: false,
            watchers: Vec::new(),
            lets_draw: false,
            plays: Vec::new(),
            identity: Some(key),
            unproven: false,
            address: None,
            photo: None,
            motion: None,
            banner: Look::default(),
            effect: Look::default(),
            mood: Mood::default(),
            on_phone: false,
            playing: None,
            listening: None,
            phrase: String::new(),
        }
    }
}

/// Como apareço para os amigos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Standing {
    pub mood: Mood,
    pub playing: Option<Playing>,
    pub listening: Option<Listening>,
    /// Só pelo celular.
    pub on_phone: bool,
}

/// O programa em que alguém ouve música.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Player {
    #[default]
    Spotify,
    YouTube,
}

/// O que alguém ouve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listening {
    pub player: Player,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Quando a faixa estaria no começo, pelo ponto em que está.
    pub began: Instant,
    /// Zero quando não se sabe.
    pub length: Duration,
    /// A capa, pequena, em JPEG.
    pub cover: Photo,
}

impl Listening {
    /// Em que ponto está agora.
    pub fn at(&self) -> Duration {
        let at = self.began.elapsed();
        if self.length.is_zero() { at } else { at.min(self.length) }
    }

    pub fn is_same(&self, other: &Self) -> bool {
        self.player == other.player
            && (&self.title, &self.artist, &self.album)
                == (&other.title, &other.artist, &other.album)
    }

    pub(crate) fn write(&self) -> Tune {
        let millis = |time: Duration| u32::try_from(time.as_millis()).unwrap_or(u32::MAX);
        let cover = photo::write(&self.cover, Tune::MOST_COVER);
        Tune {
            title: self.title.clone(),
            artist: self.artist.clone(),
            album: self.album.clone(),
            at: millis(self.at()),
            length: millis(self.length),
            cover: Some(cover).filter(|cover| !cover.is_empty()),
        }
    }

    /// O que chegou de outra pessoa, com o tamanho e as letras de uma faixa de verdade.
    pub(crate) fn read(player: Player, tune: Tune) -> Option<Self> {
        let clean = |text: &str| {
            let words = clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ");
            words.chars().take(Tune::LONGEST).collect::<String>().trim_end().to_owned()
        };
        let title = clean(&tune.title);
        if title.is_empty() || tune.length > Tune::LASTS || tune.at > Tune::LASTS {
            return None;
        }
        let now = Instant::now();
        Some(Self {
            player,
            title,
            artist: clean(&tune.artist),
            album: clean(&tune.album),
            began: now.checked_sub(Duration::from_millis(tune.at.into())).unwrap_or(now),
            length: Duration::from_millis(tune.length.into()),
            cover: photo::read(&tune.cover.unwrap_or_default(), Tune::MOST_COVER),
        })
    }
}

/// O jogo aberto de alguém.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Playing {
    pub name: String,
    pub since: Instant,
    /// Quadrado, com [`GAME_ICON`](crate::GAME_ICON) pontos de lado, em RGBA.
    pub icon: Photo,
}

/// Os bytes de um ícone inteiro.
const ICON: usize = (nekoyobu_protocol::GAME_ICON * nekoyobu_protocol::GAME_ICON * 4) as usize;

impl Playing {
    pub(crate) fn write_icon(&self) -> Option<String> {
        let icon = self.icon.as_ref().filter(|icon| icon.len() == ICON)?;
        Some(base64::engine::general_purpose::STANDARD.encode(icon))
    }

    /// Só vale o tamanho exato: o resto não é um ícone.
    pub(crate) fn read_icon(text: &str) -> Photo {
        // O texto é um terço maior.
        let text = Some(text).filter(|text| text.len() <= ICON * 4 / 3 + 4)?;
        let icon = base64::engine::general_purpose::STANDARD.decode(text).ok()?;
        (icon.len() == ICON).then(|| icon.into())
    }
}

impl Person {
    /// Voz perdida no caminho, em porcentagem.
    pub fn loss(&self) -> f64 {
        let total = f64::from(self.voice_received) + f64::from(self.voice_lost);
        if total > 0.0 { 100.0 * f64::from(self.voice_lost) / total } else { 0.0 }
    }
}

/// Um arquivo na sala. Sem `owner`, é meu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FileId {
    pub owner: Option<PeerId>,
    pub number: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransferState {
    /// Falta responder.
    Offered,
    Running,
    Paused {
        by_me: bool,
    },
    /// Conferido e guardado.
    Kept,
    Refused,
    /// Alguém desistiu no meio, ou saiu.
    Cancelled,
    Failed(FileTrouble),
}

/// Andamento de um arquivo com uma pessoa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub id: FileId,
    pub peer: PeerId,
    /// Bytes já gravados por quem recebe.
    pub done: u64,
    pub state: TransferState,
    /// Onde está crescendo, enquanto eu recebo.
    pub partial: Option<PathBuf>,
    /// Onde ficou, quando fui eu que recebi.
    pub path: Option<PathBuf>,
}

/// Quem está na porta, à espera do anfitrião.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arrival {
    pub id: PeerId,
    pub name: String,
    /// A chave que provou ter. As versões até a 0.14.0 só provam depois de entrar.
    pub key: Option<PublicKey>,
}

/// Se alguém consegue entrar com o convite agora.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Reach {
    #[default]
    Checking,
    /// Algum ponto de encontro atende.
    Meeting,
    /// Nenhum respondeu ainda.
    MeetingDown,
    /// Respondiam e pararam. O convite volta a valer quando um deles voltar.
    MeetingLost,
    /// A cota do dia acabou.
    MeetingFull,
}

/// O que a sala tem de seu, seja quem for o anfitrião.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct About {
    pub name: String,
    /// Quem a criou. Pode pedir para ser o anfitrião quando quiser.
    pub owner: Option<PublicKey>,
    pub keeping: Keeping,
    /// Com o que se confere o PIN dela. Vem de [`crate::seal_pin`].
    pub pin: Option<String>,
}

impl From<&str> for About {
    fn from(name: &str) -> Self {
        Self { name: clean_name(name), ..Self::default() }
    }
}

/// O que é preciso para voltar a uma sala, ou abri-la de novo com o mesmo convite.
///
/// Só quem já esteve nela tem a senha. Ela prova ao ponto de encontro que o convite pode voltar
/// a valer, o que ninguém consegue só com ele.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    /// Sempre por um ponto de encontro: um endereço muda, e a sala não seria achada.
    pub invite: Invite,
    pub pass: String,
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.invite.in_old_words(), self.pass)
    }
}

impl FromStr for Key {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        let (invite, pass) = text.rsplit_once(' ').ok_or(())?;
        let invite: Invite = invite.parse()?;
        let is_whole = invite.server.is_some() && !pass.is_empty();
        is_whole.then(|| Self { invite, pass: pass.to_owned() }).ok_or(())
    }
}

/// As outras pessoas ficam em `people`, na ordem de chegada.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub room: String,
    /// Quem criou a sala, se ela tiver dono conhecido.
    pub owner: Option<PublicKey>,
    pub keeping: Keeping,
    /// Com o que se confere o PIN da sala, se houver um.
    pub pin: Option<String>,
    pub is_host: bool,
    pub invite: Option<Invite>,
    /// Para voltar outro dia. Só em salas com ponto de encontro.
    pub key: Option<Key>,
    pub reach: Reach,
    /// Quem chega sem ser conhecido precisa ser aceito.
    pub approval: bool,
    pub arrivals: Vec<Arrival>,
    pub people: Vec<Person>,
    /// Quanto cada imagem pode usar, em bits por segundo, para todos que assistem acompanharem.
    pub video_limit: Each<Option<u32>>,
    /// E a versão mais leve da minha tela.
    pub light_limit: Option<u32>,
    /// Mensagens minhas que ainda não chegaram, e a quem.
    pub undelivered: Vec<(u32, PeerId)>,
    /// Um por arquivo e pessoa.
    pub transfers: Vec<Transfer>,
    /// O vídeo que a sala vê junta.
    pub together: Option<Together>,
}

/// O vídeo que todos veem ao mesmo tempo, cada um com o próprio arquivo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Together {
    pub reel: Reel,
    pub since: Instant,
    /// Fui eu que comecei.
    pub is_mine: bool,
}

impl Together {
    /// O arquivo que essa pessoa ofereceu.
    pub fn file(&self) -> FileId {
        let owner = (!self.is_mine).then_some(self.reel.by);
        FileId { owner, number: self.reel.file }
    }

    /// Em que ponto ele deveria estar agora.
    pub fn at(&self) -> Duration {
        let passed = if self.reel.paused { Duration::ZERO } else { self.since.elapsed() };
        Duration::from_millis(self.reel.at) + passed
    }
}

impl Snapshot {
    pub const fn role(&self) -> Role {
        if self.is_host { Role::Host } else { Role::Guest }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Eu entrei.
    Entered,
    Joined(PeerId),
    Left(PeerId),
    /// Esta pessoa começou a compartilhar a tela, ou ligou a câmera.
    ShareStarted(Feed, PeerId),
    ShareEnded(Feed, PeerId),
    /// Alguém conhecia insígnias que eu não conhecia: estas são todas agora.
    Medals(Box<nekoyobu_protocol::Medals>),
    /// Ela já transmitia quando a conexão caiu, e eu continuo assistindo.
    StillWatching(Feed, PeerId),
    /// Alguém desenhou em uma tela. Sem `on`, na minha.
    Sketched {
        by: PeerId,
        on: Option<PeerId>,
        sketch: Sketch,
    },
    /// Quanto os desenhos ficam na tela desta pessoa, ou que ela os apagou.
    Ink(PeerId, Ink),
    /// Alguém precisa de uma imagem completa minha.
    KeyframeWanted(Feed),
    /// E da versão mais leve da minha tela.
    LightKeyframeWanted,
    /// Mensagem escrita. `private` foi só para mim.
    Said {
        from: PeerId,
        number: u32,
        text: String,
        private: bool,
        /// Só quando a assinatura confere.
        proof: Option<Box<Proof>>,
    },
    /// Uma mensagem minha saiu, assinada. Com `to`, só para essa pessoa.
    Spoke {
        to: Option<PeerId>,
        proof: Box<Proof>,
    },
    /// Uma mensagem minha, escrita em outro dispositivo.
    Echoed {
        number: u32,
        text: String,
    },
    /// Ofereci este arquivo, daqui.
    Offered {
        number: u32,
        name: String,
        size: u64,
        group: u32,
        path: PathBuf,
    },
    /// Um arquivo que mandei por outro dispositivo. `path`, se ele já está aqui.
    EchoedFile {
        id: FileId,
        name: String,
        size: u64,
        group: u32,
        path: Option<PathBuf>,
    },
    /// Outro dispositivo da minha conta. Sem nada escrito, acabou de provar que é.
    Own(PublicKey, Option<String>),
    /// O resumo de um arquivo ficou conhecido, com a assinatura de quem o mandou.
    FileProven {
        id: FileId,
        proof: Box<Proof>,
    },
    /// O que há no link de uma mensagem que já chegou.
    Previewed {
        from: PeerId,
        number: u32,
        preview: Preview,
    },
    /// Alguém ofereceu um arquivo. O nome já é seguro para gravar.
    FileOffered {
        id: FileId,
        name: String,
        size: u64,
        private: bool,
        /// Número da mensagem de que faz parte. Zero, veio sozinho.
        group: u32,
    },
    /// Um amigo me chamou para uma sala.
    Called {
        invite: Invite,
        room: String,
    },
    /// O amigo que chamei recebeu o convite.
    Ringing,
    /// E não quer vir agora.
    Declined,
    /// O amigo que me chamou desistiu.
    CallOff,
    /// O amigo desta conversa está em um celular que vai cochilar: a ligação acaba, e ele continua online.
    Dozing,
    /// Respondi a chamada dele, aqui ou em outro dispositivo.
    Answered,
    /// Fiquei sabendo quais computadores podem usar esta conta.
    Listed(PublicKey, Box<Roster>),
    /// A minha conta tem esta lista, e este computador não está nela.
    Unlinked(Box<Roster>),
    /// Pediram uma guardiã nova para a minha conta, ou desistiram.
    Changing(Box<Change>),
    /// Um arquivo que aceitei está guardado.
    FileKept(FileId),
    /// Sobre a rádio desta sala.
    Radio(PeerId, RadioNote),
    /// Esta pessoa está escrevendo para mim, ou para todos.
    Typing(PeerId),
    /// `by` salvou os últimos segundos da tela de `of`.
    Clipped {
        by: PeerId,
        of: PeerId,
    },
    /// Alguém pediu para entrar.
    Arrived,
    /// Outra pessoa passou a ser a anfitriã. Pode ser eu.
    HostChanged(PeerId),
    Over(End),
}

/// O que impediu a conexão direta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// As redes parecem comuns: um firewall, um antivírus ou uma VPN pode estar no caminho.
    Unknown,
    /// Esta rede não deixa passar chamadas.
    MineBlocked,
    TheirsBlocked,
    /// As duas trocam de porta para cada destino.
    BothStrict,
    /// As duas pessoas saem para a internet pelo mesmo endereço.
    SameAddress,
    /// O servidor esconde os endereços, e o repasse dele não respondeu.
    NoRelay,
}

/// Por que a chamada acabou ou nem começou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum End {
    /// Por vontade própria.
    Mine,
    /// O anfitrião encerrou a sala.
    Closed,
    /// O anfitrião me tirou.
    Removed,
    /// A conexão com a sala caiu e não voltou.
    Lost,
    Refused(Refusal),
    /// Ninguém respondeu nos endereços do convite.
    Unreachable,
    /// O anfitrião respondeu, mas a conexão direta não se formou.
    NoDirectPath(Why),
    /// A sala está fechada, e só quem a criou pode abri-la.
    Asleep,
    /// Quem a abriu, desta vez, não é ninguém que eu conheça. A chave, se provou ter uma.
    Stranger {
        name: String,
        key: Option<PublicKey>,
    },
    Failed(String),
}

/// Lado da rede: atualiza o retrato e avisa.
#[derive(Clone)]
pub(crate) struct Board {
    snapshot: Arc<Mutex<Snapshot>>,
    events: Sender<Event>,
    /// Quem mais quer saber do que acontece, e como acabou, se já acabou.
    ears: Arc<Mutex<(Vec<Ear>, Option<End>)>>,
    /// Quantos já contei, e quantos a tela já leu.
    told: Arc<AtomicU32>,
    read: Arc<AtomicU32>,
}

type Ear = Box<dyn Fn(&Event) + Send>;

/// Lado da tela.
pub(crate) struct View {
    snapshot: Arc<Mutex<Snapshot>>,
    events: Receiver<Event>,
    read: Arc<AtomicU32>,
}

pub(crate) fn board() -> (Board, View) {
    let snapshot = Arc::new(Mutex::new(Snapshot::default()));
    let (sender, events) = channel();
    let read = Arc::new(AtomicU32::new(0));
    (
        Board {
            snapshot: snapshot.clone(),
            events: sender,
            ears: Arc::default(),
            told: Arc::default(),
            read: read.clone(),
        },
        View { snapshot, events, read },
    )
}

impl Board {
    pub fn update(&self, change: impl FnOnce(&mut Snapshot)) {
        change(&mut self.snapshot.lock().unwrap_or_else(PoisonError::into_inner));
    }

    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `ear` ouve tudo daqui em diante, na thread de quem conta. O que acabou antes disso, ele ouve já: senão,
    /// esperaria para sempre.
    pub fn listen(&self, ear: impl Fn(&Event) + Send + 'static) {
        let mut ears = self.ears.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(end) = &ears.1 {
            ear(&Event::Over(end.clone()));
        }
        ears.0.push(Box::new(ear));
    }

    pub fn tell(&self, event: Event) {
        let mut ears = self.ears.lock().unwrap_or_else(PoisonError::into_inner);
        if let Event::Over(end) = &event {
            ears.1 = Some(end.clone());
        }
        ears.0.iter().for_each(|ear| ear(&event));
        drop(ears);
        self.told.fetch_add(1, Ordering::Relaxed);
        let _ = self.events.send(event);
    }

    /// Quantos já contei, e quantos a tela já leu.
    pub fn counts(&self) -> (u32, u32) {
        (self.told.load(Ordering::Relaxed), self.read.load(Ordering::Relaxed))
    }

    pub fn finish(&self, end: End) {
        self.update(|snapshot| snapshot.phase = Phase::Over);
        self.tell(Event::Over(end));
    }
}

impl View {
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn poll(&self) -> Option<Event> {
        let event = self.events.try_recv().ok()?;
        self.read.fetch_add(1, Ordering::Relaxed);
        Some(event)
    }
}

#[cfg(test)]
mod ears_tests {
    use super::*;

    /// A ligação pode falhar antes de alguém começar a escutar.
    #[test]
    fn whoever_listens_late_still_hears_the_end() {
        let (board, _view) = board();
        board.finish(End::Unreachable);
        let heard = Arc::new(Mutex::new(Vec::new()));
        let ear = heard.clone();
        board.listen(move |event| ear.lock().unwrap().push(format!("{event:?}")));
        assert_eq!(*heard.lock().unwrap(), ["Over(Unreachable)"]);
    }
}
