//! A mesma conta em vários dispositivos. Um atende os amigos, e é o único a falar com eles. Os outros se
//! ligam a ele, e cada amigo aparece neles como um espelho: uma sala a dois que só existe aqui, com o que
//! acontece na de verdade.
//!
//! Só um dispositivo da lista da conta conta algo a outro. Ver `Node::kin`.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicU32;
use std::sync::mpsc::channel;
use std::thread;

use nekoyobu_protocol::{PeerId, Presence, PublicKey};
use nekoyobu_transfer::clean_file_name;
use serde::{Deserialize, Serialize};

use crate::node::{Command, Outgoing, read_presence, write_presence};
use crate::room::Room;
use crate::snapshot::{
    self, Board, End, Event, FileId, Path, Person, Phase, Standing, Transfer, TransferState,
};
use crate::{Content, MOST_PHOTO, Proof, photo};

/// Quem é o amigo, dentro do espelho dele.
const FRIEND: PeerId = PeerId(1);
/// Eu mesmo, em outro dispositivo.
const MYSELF: PeerId = PeerId(2);
/// As mensagens escritas em um espelho contam daqui, longe dos números das que saíram de quem atende.
const FIRST: u32 = 1 << 24;
const MOST_HEARD: usize = 200;

/// O que dois dispositivos da mesma conta dizem um ao outro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Own {
    /// De quem atende: um amigo está online, e como aparece.
    Friend(PublicKey, Box<Seen>),
    /// A foto dele. Vazia, sem foto.
    Face(PublicKey, String),
    Gone(PublicKey),
    Told(PublicKey, Told),
    /// O arquivo `file` da ligação entre nós é este da conversa com o amigo.
    Coming {
        friend: PublicKey,
        number: u32,
        mine: bool,
        file: u32,
    },
    /// Não dá mais para tê-lo.
    Lost {
        friend: PublicKey,
        number: u32,
        mine: bool,
    },
    /// Como vai, até o amigo, o arquivo que este dispositivo mandou.
    Sent {
        friend: PublicKey,
        number: u32,
        step: Step,
        done: u64,
    },
    /// Que dispositivo está em uma chamada, e em que sala. A quem atende, cada um só fala de si.
    Speaks(Option<(PublicKey, String)>),
    /// Um pedaço da lista da conta, em hexadecimal: algo mudou nela agora.
    Note(String),
    /// A quem atende: vou cochilar. O que houver, guarde para mim, e me acorde se for preciso. `heard`: quantos `Told`
    /// desta ligação chegaram até aqui, e `missed`, os que chegaram com a conversa já fechada. Desde a 0.36.3.
    Dozing {
        heard: u32,
        missed: Vec<u32>,
    },
    /// Das conversas com os amigos, o que falta a este dispositivo. Ver `same_talks`, no núcleo. Desde a 0.37.2.
    Talks(String),
    /// A quem atende: faça isto na conversa com este amigo.
    Do(PublicKey, Act),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub name: String,
    pub presence: Presence,
    pub phrase: String,
    /// A conversa com ele passa por um servidor: um dos dois ainda não confia no outro. Desde a 0.37.1.
    #[serde(default)]
    pub relayed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Step {
    Offered,
    Running,
    Kept,
    Refused,
    Cancelled,
}

impl Told {
    /// Só vale na hora: não se guarda para depois.
    pub const fn is_brief(&self) -> bool {
        matches!(self, Self::Typing | Self::Ringing | Self::Declined)
    }
}

impl Step {
    pub const fn of(state: &TransferState) -> Self {
        match state {
            TransferState::Offered => Self::Offered,
            TransferState::Running | TransferState::Paused { .. } => Self::Running,
            TransferState::Kept => Self::Kept,
            TransferState::Refused => Self::Refused,
            TransferState::Cancelled | TransferState::Failed(_) => Self::Cancelled,
        }
    }

    const fn state(self) -> TransferState {
        match self {
            Self::Offered => TransferState::Offered,
            Self::Running => TransferState::Running,
            Self::Kept => TransferState::Kept,
            Self::Refused => TransferState::Refused,
            Self::Cancelled => TransferState::Cancelled,
        }
    }
}

/// O que se fez em um espelho.
#[derive(Debug)]
pub enum Deed {
    Act(Act),
    Offer(Outgoing),
    Take(FileId, PathBuf, bool),
    Stop(FileId),
}

/// O que aconteceu na conversa com um amigo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Told {
    Said {
        number: u32,
        text: String,
        proof: Option<Box<Proof>>,
    },
    /// Uma mensagem minha saiu. `by`: o dispositivo que a pediu, e o número que ela tem nele.
    Mine {
        by: Option<(PublicKey, u32)>,
        proof: Box<Proof>,
    },
    /// O amigo ofereceu um arquivo.
    File {
        number: u32,
        name: String,
        size: u64,
        group: u32,
    },
    /// E este fui eu. `by`, como em [`Self::Mine`].
    MyFile {
        by: Option<(PublicKey, u32)>,
        number: u32,
        name: String,
        size: u64,
        group: u32,
    },
    Typing,
    /// O convite, como texto, e o nome da sala.
    Called(String, String),
    Ringing,
    Declined,
    CallOff,
    Answered,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Act {
    Say(u32, String),
    Typing,
    Call(String, String),
    Decline,
    CallOff,
    Answered,
    /// Manda ao amigo o arquivo `file` da ligação entre nós, com este número aqui.
    Offer {
        number: u32,
        group: u32,
        name: String,
        file: u32,
    },
    /// Quero este arquivo da conversa, dele ou meu.
    Take {
        number: u32,
        mine: bool,
    },
    /// Desisti de mandar.
    Stop(u32),
}

impl Act {
    /// `to` é o amigo na sala de verdade, e `number` o da mensagem nela.
    /// `None` para o que é de arquivos: ver [`crate::porter`].
    pub fn command(self, to: Option<PeerId>, number: u32) -> Option<Command> {
        Some(match self {
            Self::Say(_, text) => Command::Say(number, to, text),
            Self::Typing => Command::Typing(to),
            Self::Call(invite, room) => Command::Call(invite, room),
            Self::Decline => Command::Decline,
            Self::CallOff => Command::CallOff,
            Self::Answered => Command::Answered,
            Self::Offer { .. } | Self::Take { .. } | Self::Stop(_) => return None,
        })
    }
}

/// O que contar aos outros dispositivos sobre isto. `origin` diz de qual veio uma mensagem minha.
pub fn tell(event: &Event, origin: impl FnOnce(u32) -> Option<(PublicKey, u32)>) -> Option<Told> {
    Some(match event {
        Event::Said { number, text, proof, .. } => {
            Told::Said { number: *number, text: text.clone(), proof: proof.clone() }
        }
        Event::Spoke { proof, .. } => {
            Told::Mine { by: origin(proof.statement.number), proof: proof.clone() }
        }
        Event::FileOffered { id, name, size, group, .. } => {
            Told::File { number: id.number, name: name.clone(), size: *size, group: *group }
        }
        Event::Offered { number, name, size, group, .. } => {
            let (by, number, group) = (origin(*number), *number, *group);
            Told::MyFile { by, number, name: name.clone(), size: *size, group }
        }
        Event::Typing(_) => Told::Typing,
        Event::Called { invite, room } => Told::Called(invite.to_string(), room.clone()),
        Event::Ringing => Told::Ringing,
        Event::Declined => Told::Declined,
        Event::CallOff => Told::CallOff,
        Event::Answered => Told::Answered,
        _ => return None,
    })
}

/// Se isto interessa aos outros dispositivos.
pub const fn is_told(event: &Event) -> bool {
    matches!(
        event,
        Event::Said { .. }
            | Event::Spoke { .. }
            | Event::FileOffered { .. }
            | Event::FileKept(_)
            | Event::Offered { .. }
            | Event::Typing(_)
            | Event::Called { .. }
            | Event::Ringing
            | Event::Declined
            | Event::CallOff
            | Event::Answered
            | Event::Over(_)
    )
}

pub fn see(person: &Person) -> Seen {
    let Person { mood, playing, listening, on_phone, .. } = person.clone();
    let presence = write_presence(&Standing { mood, playing, listening, on_phone });
    let relayed = person.path == Some(Path::Relayed);
    Seen { name: person.name.clone(), presence, phrase: person.phrase.clone(), relayed }
}

pub fn face(person: &Person) -> String {
    photo::write(&person.photo, MOST_PHOTO)
}

/// O espelho de um amigo. A sala fica com a tela, e isto, com quem se liga a quem atende.
pub struct Mirror {
    board: Board,
    key: PublicKey,
    /// Os últimos `Told`, pelo número de cada um, e quanto já havia sido contado à tela antes dele.
    heard: RefCell<VecDeque<(u32, u32)>>,
}

impl Mirror {
    /// `act` leva o que se faz aqui a quem atende.
    pub fn open(key: PublicKey, act: impl Fn(Deed) + Send + 'static) -> (Self, Room) {
        let (commands, received) = channel();
        let (board, view) = snapshot::board();
        board.update(|snapshot| snapshot.phase = Phase::InRoom);
        let writes = board.clone();
        let thread = thread::spawn(move || {
            for command in received {
                let done = match command {
                    Command::OfferFile(file) => {
                        act(Deed::Offer(file));
                        continue;
                    }
                    Command::TakeFile(id, target, replaces) => {
                        act(Deed::Take(id, target, replaces));
                        continue;
                    }
                    Command::StopFile(id) => {
                        act(Deed::Stop(id));
                        continue;
                    }
                    Command::Say(number, _, text) => {
                        writes.update(|it| it.undelivered.push((number, FRIEND)));
                        Act::Say(number, text)
                    }
                    Command::Typing(_) => Act::Typing,
                    Command::Call(invite, room) => Act::Call(invite, room),
                    Command::Decline => Act::Decline,
                    Command::CallOff => Act::CallOff,
                    Command::Answered => Act::Answered,
                    Command::Leave | Command::Close | Command::Crash => return,
                    _ => continue,
                };
                act(Deed::Act(done));
            }
        });
        let room =
            Room::on(commands, view, board.clone(), Some(thread), Arc::new(AtomicU32::new(FIRST)));
        (Self { board, key, heard: RefCell::default() }, room)
    }

    pub fn show(&self, seen: Seen) {
        let Standing { mood, playing, listening, on_phone } = read_presence(seen.presence);
        self.board.update(|snapshot| {
            if snapshot.people.is_empty() {
                snapshot.people.push(Person::beyond(FRIEND, self.key));
            }
            let person = &mut snapshot.people[0];
            (person.name, person.phrase) = (seen.name, seen.phrase);
            (person.mood, person.playing, person.listening) = (mood, playing, listening);
            person.on_phone = on_phone;
            person.path = seen.relayed.then_some(Path::Relayed);
        });
    }

    /// O arquivo da conversa que tem este número em quem atende.
    pub const fn file(number: u32, mine: bool) -> FileId {
        FileId { owner: Some(if mine { MYSELF } else { FRIEND }), number }
    }

    pub fn is_mine(id: FileId) -> bool {
        id.owner == Some(MYSELF)
    }

    /// Como vai um arquivo, para a tela.
    pub fn carry(&self, id: FileId, state: TransferState, like: Option<&Transfer>) {
        let like = like.cloned();
        let new = Transfer {
            id,
            peer: FRIEND,
            done: like.as_ref().map_or(0, |it| it.done),
            state,
            partial: like.as_ref().and_then(|it| it.partial.clone()),
            path: like.and_then(|it| it.path),
        };
        self.board.update(|snapshot| match snapshot.transfers.iter_mut().find(|it| it.id == id) {
            Some(old) => *old = new,
            None => snapshot.transfers.push(new),
        });
    }

    /// O amigo recebe o que mandei daqui.
    pub fn sent(&self, number: u32, step: Step, done: u64) {
        let id = FileId { owner: None, number };
        let (peer, state) = (FRIEND, step.state());
        let like = Transfer { id, peer, done, state: state.clone(), partial: None, path: None };
        self.carry(id, state, Some(&like));
    }

    pub fn kept(&self, id: FileId) {
        self.board.tell(Event::FileKept(id));
    }

    pub fn dress(&self, face: &str) {
        let photo = photo::read(face, MOST_PHOTO);
        self.board.update(|snapshot| {
            snapshot.people.iter_mut().for_each(|person| person.photo.clone_from(&photo));
        });
    }

    /// Os `Told` que a tela não chegou a ler antes de fechar a conversa.
    pub fn unread(&self) -> Vec<u32> {
        let read = self.board.counts().1;
        self.heard.borrow().iter().filter(|(_, before)| *before >= read).map(|it| it.0).collect()
    }

    /// `me`: este dispositivo. `number`: o do `Told` na ligação com quem atende.
    pub fn hear(&self, number: u32, told: Told, me: Option<PublicKey>) {
        let mut heard = self.heard.borrow_mut();
        if heard.len() == MOST_HEARD {
            heard.pop_front();
        }
        heard.push_back((number, self.board.counts().0));
        drop(heard);
        self.board.tell(match told {
            Told::Said { number, text, proof } => {
                Event::Said { from: FRIEND, number, text, private: true, proof }
            }
            Told::Mine { by, proof } => {
                let mine = by.filter(|(device, _)| Some(*device) == me).map(|(_, number)| number);
                if let Some(number) = mine {
                    self.board
                        .update(|it| it.undelivered.retain(|(waiting, _)| *waiting != number));
                } else if let Content::Text(text) = &proof.statement.content {
                    let number = proof.statement.number;
                    self.board.tell(Event::Echoed { number, text: text.clone() });
                }
                Event::Spoke { to: Some(FRIEND), proof }
            }
            Told::File { number, name, size, group } => {
                let id = Self::file(number, false);
                self.carry(id, TransferState::Offered, None);
                Event::FileOffered { id, name: clean_file_name(&name), size, private: true, group }
            }
            Told::MyFile { by, number, name, size, group } => {
                if by.is_some_and(|(device, _)| Some(device) == me) {
                    return;
                }
                let id = Self::file(number, true);
                self.carry(id, TransferState::Offered, None);
                Event::EchoedFile { id, name: clean_file_name(&name), size, group, path: None }
            }
            Told::Typing => Event::Typing(FRIEND),
            Told::Called(invite, room) => match invite.parse() {
                Ok(invite) => Event::Called { invite, room },
                Err(_) => return,
            },
            Told::Ringing => Event::Ringing,
            Told::Declined => Event::Declined,
            Told::CallOff => Event::CallOff,
            Told::Answered => Event::Answered,
        });
    }

    pub fn close(self, end: End) {
        self.board.finish(end);
    }
}

/// Uma vista de uma sala que é de outro: o que há nela agora, e o número da próxima mensagem.
#[derive(Clone)]
pub struct Tap {
    pub board: Board,
    pub said: Arc<AtomicU32>,
}

impl Tap {
    pub fn person(&self) -> Option<Person> {
        let people = self.board.snapshot().people;
        people.into_iter().find(|it| it.connected && it.identity.is_some())
    }
}
