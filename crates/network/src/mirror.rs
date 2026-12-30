//! A mesma conta em vários dispositivos. Um atende os amigos, e é o único a falar com eles. Os outros se
//! ligam a ele, e cada amigo aparece neles como um espelho: uma sala a dois que só existe aqui, com o que
//! acontece na de verdade.
//!
//! Só um dispositivo da lista da conta conta algo a outro. Ver `Node::kin`.

use std::sync::atomic::AtomicU32;
use std::sync::mpsc::channel;
use std::sync::{Arc, PoisonError};
use std::thread;

use nekoyobu_protocol::{PeerId, Presence, PublicKey};
use serde::{Deserialize, Serialize};

use crate::node::{Command, read_presence, write_presence};
use crate::room::Room;
use crate::snapshot::{self, Board, End, Event, Person, Phase, Standing};
use crate::{Content, MOST_PHOTO, Proof, photo};

/// Quem é o amigo, dentro do espelho dele.
const FRIEND: PeerId = PeerId(1);
/// As mensagens escritas em um espelho contam daqui, longe dos números das que saíram de quem atende.
const FIRST: u32 = 1 << 24;

/// O que dois dispositivos da mesma conta dizem um ao outro.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Own {
    /// De quem atende: um amigo está online, e como aparece.
    Friend(PublicKey, Box<Seen>),
    /// A foto dele. Vazia, sem foto.
    Face(PublicKey, String),
    Gone(PublicKey),
    Told(PublicKey, Told),
    /// Que dispositivo está em uma chamada, e em que sala. A quem atende, cada um só fala de si.
    Speaks(Option<(PublicKey, String)>),
    /// A quem atende: faça isto na conversa com este amigo.
    Do(PublicKey, Act),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub name: String,
    pub presence: Presence,
    pub phrase: String,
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
}

impl Act {
    /// `to` é o amigo na sala de verdade, e `number` o da mensagem nela.
    pub fn command(self, to: Option<PeerId>, number: u32) -> Command {
        match self {
            Self::Say(_, text) => Command::Say(number, to, text),
            Self::Typing => Command::Typing(to),
            Self::Call(invite, room) => Command::Call(invite, room),
            Self::Decline => Command::Decline,
            Self::CallOff => Command::CallOff,
            Self::Answered => Command::Answered,
        }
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
    let Person { mood, playing, listening, .. } = person.clone();
    let presence = write_presence(&Standing { mood, playing, listening });
    Seen { name: person.name.clone(), presence, phrase: person.phrase.clone() }
}

pub fn face(person: &Person) -> String {
    photo::write(&person.photo, MOST_PHOTO)
}

/// O espelho de um amigo. A sala fica com a tela, e isto, com quem se liga a quem atende.
pub struct Mirror {
    board: Board,
    key: PublicKey,
}

impl Mirror {
    /// `act` leva o que se faz aqui a quem atende.
    pub fn open(key: PublicKey, act: impl Fn(Act) + Send + 'static) -> (Self, Room) {
        let (commands, received) = channel();
        let (board, view) = snapshot::board();
        board.update(|snapshot| snapshot.phase = Phase::InRoom);
        let writes = board.clone();
        let thread = thread::spawn(move || {
            for command in received {
                act(match command {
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
                });
            }
        });
        let room =
            Room::on(commands, view, board.clone(), Some(thread), Arc::new(AtomicU32::new(FIRST)));
        (Self { board, key }, room)
    }

    pub fn show(&self, seen: Seen) {
        let Standing { mood, playing, listening } = read_presence(seen.presence);
        self.board.update(|snapshot| {
            if snapshot.people.is_empty() {
                snapshot.people.push(Person::beyond(FRIEND, self.key));
            }
            let person = &mut snapshot.people[0];
            (person.name, person.phrase) = (seen.name, seen.phrase);
            (person.mood, person.playing, person.listening) = (mood, playing, listening);
        });
    }

    pub fn dress(&self, face: &str) {
        let photo = photo::read(face, MOST_PHOTO);
        self.board.update(|snapshot| {
            snapshot.people.iter_mut().for_each(|person| person.photo.clone_from(&photo));
        });
    }

    /// `me`: este dispositivo.
    pub fn hear(&self, told: Told, me: Option<PublicKey>) {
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
        let snapshot = self.board.snapshot.lock().unwrap_or_else(PoisonError::into_inner);
        snapshot.people.iter().find(|it| it.connected && it.identity.is_some()).cloned()
    }
}
