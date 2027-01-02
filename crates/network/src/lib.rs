//! Entrada na sala e conexão direta entre todas as pessoas dela.
//!
//! O anfitrião recebe quem chega e apresenta cada um aos demais. A voz vai direto entre os
//! computadores, sem passar por ele. Se ele sair ou cair, outra pessoa assume. Uma única
//! thread cuida de todas as conexões.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

mod band;
mod claim;
mod courier;
mod crew;
mod drawer;
mod entrance;
mod feed;
mod flood;
mod friends;
mod holes;
mod identity;
mod letter;
mod lock;
mod luggage;
mod meeting;
mod mirror;
mod node;
mod offset;
mod pace;
mod peer;
mod photo;
mod porter;
mod proof;
mod relay;
mod room;
mod seal;
mod snapshot;
mod sockets;
mod stamp;
mod trace;
mod traversal;
mod tunnel;
mod vault;
mod wire;

pub use claim::{CLERK, Clerk, ask_medal, send_medal};
pub use crew::{
    CREW_BOARD, CrewKey, Paper, head_of, is_step, post_crew, read_board, send_paper, sign_step,
};
pub use drawer::{
    Drawer, card_of, close_drawer, find_drawer, forget_drawer, leave_drawer, squeeze, stretch,
};
pub use feed::{Each, Feed};
pub use friends::{Book, Bypass, Contact, Door, FriendEvent, Friends, hex, read_code, unhex};
pub use identity::{Identity, code, read_card, shown_code, shown_id};
pub use letter::{Mailbox, close_letter, open_letter, sign_letter};
pub use lock::{pin_fits, seal_pin};
pub use luggage::{new_code, open_own, pack, seal_own, unpack};
pub use meeting::{
    Online, check as check_meeting, gather_notes, is_open, leave_notes, sweep_notes,
};
pub use nekoyobu_clock::Nap;
pub use nekoyobu_domain::{Action, Role};
pub use nekoyobu_protocol::{
    Approach, Award, Ban, BanReason, CHANGE_WAIT, Change, Codec, Crew, FAREWELL_WAIT, Farewell,
    GAME_ICON, Gavel, Ink, Invite, Keeping, Lent, License, Linked, MAX_PHRASE, MAX_TEXT_LETTERS,
    Medals, Mint, Mood, Pair, PeerId, Pens, PublicKey, RadioNote, Reel, Refusal, Roster, STAFF,
    Sketch, Stream, Taste, Ticket, Tidings, clean_name, clean_phrase, clean_text,
};
/// A capa de uma faixa, em bytes, como ela vai aos amigos.
pub const MOST_COVER: usize = nekoyobu_protocol::Tune::MOST_COVER;
pub use nekoyobu_deed::{Birth, STAMP_KEY};
pub use nekoyobu_transfer::{FileTrouble, clean_file_name, is_program, size_of};
pub use stamp::{Stamp, ask_birth, hash, link, stamp};

pub use proof::{Content, Proof, Statement};
pub use relay::{RelayPass, relay_answers};
pub use room::{MediaSender, Room};
pub use snapshot::{
    About, Arrival, End, Event, FileId, Key, Listening, Path, Person, Phase, Player, Playing,
    Reach, Snapshot, Standing, Together, Transfer, TransferState, Why,
};

pub use trace::{note as trace_line, trace_to};
pub use traversal::{Nat, check_nat};
pub use tunnel::{Admission, Gate, Tunnel, Way};
pub use vault::{Found, Vault};

/// JPEG quadrado e pequeno, ou nada.
pub type Photo = Option<Arc<[u8]>>;
/// Uma foto cabe em uma mensagem, sem atrasar o resto.
pub const MOST_PHOTO: usize = 24 * 1024;
/// A versão animada, com todos os quadros. Vai em partes, sem pressa.
pub const MOST_MOTION: usize = 256 * 1024;
/// Uma imagem do perfil, parada e, se for animada, com os quadros. Os mesmos limites da foto.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub still: Photo,
    pub motion: Photo,
}

/// O mesmo para a imagem de um link.
pub const MOST_PREVIEW: usize = 40 * 1024;

/// O que há em um link do chat.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub link: String,
    pub title: String,
    pub picture: Photo,
}

/// Os pontos de encontro do projeto, com o principal na frente. O código deles está em
/// `meeting-point`.
pub const MEETING_POINTS: [&str; 2] =
    ["nekoyobu-servidor.gmaier.com.br", "nekoyobu-reserva.gmaier.com.br"];
/// Servidor público que só conta qual é o nosso endereço.
pub const STUN: &str = "stun.cloudflare.com:3478";
/// Responde o mesmo, de outro endereço. A diferença entre os dois diz como é a rede.
pub const STUN_TOO: &str = "turn.cloudflare.com:3478";

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// Para onde vai o que chega de uma pessoa. `captured_at` está no relógio deste computador.
pub trait Sink: Send {
    /// Devolve quantos pacotes de voz faltaram antes deste.
    fn voice(&mut self, sequence: u64, packet: &[u8], captured_at: u64) -> u32;

    /// Som que acompanha a tela.
    fn sound(&mut self, _sequence: u64, _packet: &[u8], _captured_at: u64) {}

    /// Quadro da tela ou da câmera.
    fn picture(&mut self, _feed: Feed, _picture: Picture) {}
}

/// De que versão da minha tela é um quadro: há a de todos e, às vezes, uma mais leve.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lane {
    pub is_light: bool,
    /// Imagem completa. Só em uma delas alguém passa de uma versão à outra.
    pub is_whole: bool,
}

/// Quadro de uma tela ou câmera, ainda codificado.
#[derive(Debug, Clone)]
pub struct Picture {
    pub codec: Codec,
    pub data: Arc<[u8]>,
    /// Imagem completa, que não depende das anteriores.
    pub is_keyframe: bool,
    /// Nada se perdeu desde a anterior.
    pub contiguous: bool,
    pub captured_at: u64,
}

/// Cria a saída de cada pessoa que chega.
pub type Rosters = std::collections::HashMap<PublicKey, Roster>;
pub type Sinks = Box<dyn Fn(PeerId) -> Box<dyn Sink> + Send>;

/// Como esta pessoa se liga aos outros.
#[derive(Debug, Clone, Default)]
pub struct Network {
    /// Quem eu sou, para os outros me reconhecerem da próxima vez. Sem ela, entro sem provar nada.
    pub identity: Option<Arc<Identity>>,
    /// Quem não entra nas salas que eu abrir.
    pub blocked: Vec<PublicKey>,
    /// Quem já conheço: entra nas salas que eu abrir sem esperar, e pode receber [`Self::wary`].
    pub known: Vec<PublicKey>,
    /// Nas salas que eu abrir, quem não conheço espera a minha resposta.
    pub approval: bool,
    /// Volto a uma sala: só fico se quem a abriu for conhecido. Senão, [`End::Stranger`].
    pub wary: bool,
    /// Sou um celular, e posso estar cochilando: as portas dos amigos esperam sem gastar.
    pub nap: Nap,
    /// A minha foto, já pequena. Veja [`MOST_PHOTO`].
    pub photo: Photo,
    /// A versão animada dela, se houver. Quem a monta e abre é o aplicativo.
    pub motion: Photo,
    /// A imagem larga que fica atrás da foto no perfil.
    pub banner: Look,
    /// O efeito em volta da foto.
    pub effect: Look,
    /// Quanto reduzi o meu áudio total, em porcentagem.
    pub reduced: u8,
    /// `servidor:porta` que contam qual é o nosso endereço público. Com dois se descobre se a
    /// rede troca de porta conforme o destino.
    pub stun: Vec<String>,
    /// Pontos de encontro, que apresentam quem chega: o principal e os de reserva. O anfitrião
    /// atende em todos, e quem entra usa o que responder.
    pub meeting: Vec<String>,
    /// Para testes: um roteador de mentira por onde tudo passa.
    pub gateway: Option<std::net::SocketAddr>,
    /// Conversa só entre dois amigos: ninguém mais entra, e acaba quando um deles sai.
    pub pair: bool,
    /// A porta do amigo para quem liguei, no lugar da sala.
    pub door: Option<Arc<Door>>,
    /// Em um canal de um servidor, só estas pessoas entram, e precisam provar quem são.
    pub only: Option<Vec<PublicKey>>,
    /// O repasse pelo servidor, para quando a ligação direta não se forma.
    pub relay: Option<RelayPass>,
    /// Tudo passa pelo repasse, e ninguém fica sabendo o endereço de ninguém. Sem repasse, a
    /// conexão não se forma.
    pub hidden: bool,
    /// Com quem me ligo direto mesmo escondido, se a pessoa também quiser: amigos e quem conferi.
    pub close: Vec<PublicKey>,
    /// O PIN que digitei para esta sala. Vazio, nenhum.
    pub pin: String,
    /// O servidor por onde passa a sala que eu criar, e a senha dela. Vai no convite.
    pub lent: Option<Lent>,
    /// O servidor de grupo em que estamos os dois, pela chave dele: o amigo para quem ligo precisa saber por onde vou.
    pub through: Option<String>,
    /// Como apareço para os amigos.
    pub presence: Standing,
    /// Isto é um celular. Os amigos só ficam sabendo enquanto nenhum computador da conta estiver aberto.
    pub is_phone: bool,
    /// Este computador, se a conta tiver uma lista dos que podem usá-la.
    pub linked: Option<Arc<Linked>>,
    /// As listas que já conheço, de outras contas. Quem não estiver na dela não é ela.
    pub rosters: Rosters,
    /// A frase do meu perfil. Vazia, não há.
    pub phrase: String,
    /// As insígnias que conheço, minhas e dos outros.
    pub medals: Medals,
    /// As fotos animadas que já tenho de cada pessoa: ela não precisa mandar de novo.
    pub motions: Motions,
}

/// Fotos animadas já conhecidas, pelo resumo de cada uma. Clonar compartilha a mesma lista.
#[derive(Clone, Default)]
pub struct Motions(Arc<Mutex<HashMap<PublicKey, Known>>>);

/// O resumo e o arquivo.
type Known = (String, Arc<[u8]>);

impl std::fmt::Debug for Motions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Motions")
    }
}

impl Motions {
    fn all(&self) -> MutexGuard<'_, HashMap<PublicKey, Known>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn keep(&self, key: PublicKey, hash: String, motion: Arc<[u8]>) {
        self.all().insert(key, (hash, motion));
    }

    pub fn forget(&self, key: PublicKey) {
        self.all().remove(&key);
    }

    pub fn clear(&self) {
        self.all().clear();
    }

    pub(crate) fn of(&self, key: PublicKey) -> Option<Known> {
        self.all().get(&key).cloned()
    }
}

impl Network {
    /// Se a sala passa por um servidor, é só por ele que se fala nela.
    pub(crate) fn through(mut self, lent: Option<&Lent>) -> Self {
        if let (Some(lent), Ok(ticket)) = (lent, Ticket::random()) {
            let (server, pass) = (lent.server.clone(), Some(lent.pass));
            self.relay = Some(RelayPass { server, ticket, lent: pass, is_ample: true });
            (self.hidden, self.lent) = (true, Some(lent.clone()));
        }
        self
    }
}
