//! O recado entre dois amigos que estão no mesmo servidor de grupo: em vez de se acharem pelo ponto de
//! encontro, o servidor leva o pedido de um ao outro.
//!
//! Vai fechado com o segredo que só os dois calculam. O servidor vê quem fala com quem, e nada do que
//! há dentro: nem o endereço de ninguém.

use std::collections::{HashMap, HashSet};
use std::io::{self, ErrorKind};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use nekoyobu_protocol::{PublicKey, Request, Response};

use crate::friends::FriendEvent;
use crate::seal::{Mark, Seal};

/// Os programas olham o que chegou até duas vezes por segundo, e o caminho tem ida e volta.
const PATIENCE: Duration = Duration::from_secs(6);
const ASKS: u8 = 0;
const ANSWERS: u8 = 1;

pub struct Courier {
    events: Sender<FriendEvent>,
    /// Quem está em um servidor comigo agora, com um programa que entende isto.
    reach: Mutex<HashSet<PublicKey>>,
    /// Quem espera a resposta de cada pedido.
    waiting: Mutex<HashMap<Mark, Sender<Vec<u8>>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Courier {
    pub fn new(events: Sender<FriendEvent>) -> Self {
        Self { events, reach: Mutex::default(), waiting: Mutex::default() }
    }

    pub fn reaches(&self, key: PublicKey) -> bool {
        lock(&self.reach).contains(&key)
    }

    /// Devolve quem passou a ser alcançado.
    pub fn set_reach(&self, keys: HashSet<PublicKey>) -> Vec<PublicKey> {
        let mut reach = lock(&self.reach);
        let new = keys.difference(&reach).copied().collect();
        *reach = keys;
        new
    }

    fn carry(&self, to: PublicKey, kind: u8, parts: &[&[u8]]) -> io::Result<()> {
        let mut data = vec![kind];
        parts.iter().for_each(|part| data.extend(*part));
        let event = FriendEvent::Carry { to, data };
        self.events.send(event).map_err(|_| ErrorKind::BrokenPipe.into())
    }

    /// Bate à porta desta pessoa, e espera a resposta.
    pub fn knock(&self, to: PublicKey, pair: &Seal, request: &Request) -> io::Result<Response> {
        let mut content = Vec::new();
        request.write(&mut content)?;
        let (sealed, mark) = pair.close(&content, None).ok_or(ErrorKind::InvalidInput)?;
        let (sender, answer) = channel();
        lock(&self.waiting).insert(mark, sender);
        let sent = self.carry(to, ASKS, &[&sealed]);
        let answer = sent.and_then(|()| {
            answer.recv_timeout(PATIENCE).map_err(|_| io::Error::from(ErrorKind::TimedOut))
        });
        lock(&self.waiting).remove(&mark);
        let (content, _) = pair.open(&answer?, Some(mark)).ok_or(ErrorKind::InvalidData)?;
        Response::read(&mut content.as_slice())
    }

    /// Chegou algo desta pessoa. Um pedido volta aberto, com o que a resposta precisa repetir.
    pub fn receive(&self, pair: &Seal, data: &[u8]) -> Option<(Request, Mark)> {
        let (kind, rest) = data.split_first()?;
        match *kind {
            ASKS => {
                let (content, mark) = pair.open(rest, None)?;
                Some((Request::read(&mut content.as_slice()).ok()??, mark))
            }
            ANSWERS => {
                let (mark, sealed) = rest.split_first_chunk()?;
                let waiting = lock(&self.waiting).remove(mark)?;
                let _ = waiting.send(sealed.to_vec());
                None
            }
            _ => None,
        }
    }

    pub fn answer(
        &self,
        to: PublicKey,
        pair: &Seal,
        mark: Mark,
        response: &Response,
    ) -> io::Result<()> {
        let mut content = Vec::new();
        response.write(&mut content)?;
        let (sealed, _) = pair.close(&content, Some(mark)).ok_or(ErrorKind::InvalidInput)?;
        self.carry(to, ANSWERS, &[&mark, &sealed])
    }
}

/// O caminho de volta de um pedido que veio assim.
pub struct Return {
    pub courier: Arc<Courier>,
    pub to: PublicKey,
    pub door: Arc<crate::friends::Door>,
    pub mark: Mark,
}

impl Return {
    pub fn write(&self, response: &Response) -> io::Result<()> {
        self.courier.answer(self.to, self.door.pair(), self.mark, response)
    }
}
