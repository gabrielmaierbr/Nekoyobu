//! Mensagens para quem não está aqui, ou não é amigo ainda, guardadas fechadas em um servidor dos dois.
//!
//! O servidor não as abre. Quando os dois se ligam antes de ele entregar, elas vão direto.

use std::time::{Duration, Instant};

use nekoyobu_audio::Cue;
use nekoyobu_hub::{Ask, Letter, Phase};
use nekoyobu_network::{
    Contact, Content, Mailbox, Proof, PublicKey, close_letter, code, open_letter, read_card,
    shown_id, sign_letter,
};
use nekoyobu_storage::{Bond, SavedLetter};

use super::hubs::Live as Hub;
use super::{App, now};
use crate::chat::{Author, ELSEWHERE, Line};
use crate::friends::{Other, PAST};
use crate::journal::{self, What, Who};

/// Já ligados, é o tempo que o servidor tem para entregar antes de a mensagem ir direto.
const PATIENCE: Duration = Duration::from_secs(20);
/// De quanto em quanto se pergunta de novo por um cartão que não havia.
const AGAIN: Duration = Duration::from_secs(60);

fn is_ready(hub: &Hub) -> bool {
    hub.state.phase == Phase::Open && hub.state.my_letters.is_some()
}

impl App {
    /// Com que se escreve fechado a esta pessoa: a caixa que já se conhece ou, de quem não é amigo, a do
    /// cartão que ela deixou neste servidor. `None`: perguntei agora. Vazio: ela ainda não deixou um.
    fn mailbox(&mut self, key: PublicKey, index: usize) -> Option<Option<Mailbox>> {
        let id = code(key);
        let mut friends = self.settings.friends.iter();
        let known = friends.find(|it| it.code == id).and_then(|it| it.mailbox.parse().ok());
        if let Some(mailbox) = known {
            return Some(Some((key, mailbox)));
        }
        let hub = &mut self.hubs.lives[index];
        if !hub.has_cards() {
            return Some(None);
        }
        match hub.state.cards.get(&key) {
            Some((Some(card), _)) => return Some(read_card(card, key).map(|it| (key, it))),
            // Pode ter deixado depois.
            Some((None, at)) if at.elapsed() < AGAIN => return Some(None),
            _ => {}
        }
        let is_early = hub.asked_cards.get(&key).is_some_and(|at| at.elapsed() < PATIENCE);
        if !is_early {
            hub.asked_cards.insert(key, Instant::now());
            hub.ask(Ask::CardOf(key));
        }
        None
    }

    /// Deixa o meu cartão em cada servidor, uma vez por ligação.
    fn leave_cards(&mut self) {
        let Some(me) = &self.identity else { return };
        for hub in &mut self.hubs.lives {
            if hub.state.phase != Phase::Open {
                hub.carded = false;
            } else if !hub.carded && hub.has_cards() {
                hub.carded = true;
                hub.ask(Ask::MyCard(me.card()));
            }
        }
    }

    /// O servidor em que esta pessoa também está, para levar o que escrevo a ela.
    fn hub_of(&self, key: PublicKey) -> Option<usize> {
        self.hubs.lives.iter().position(|hub| {
            let mut members = hub.state.members.iter();
            is_ready(hub) && members.any(|member| member.key == key && !member.bot)
        })
    }

    /// Se a conversa aberta chega à pessoa mesmo sem estarmos os dois ligados.
    fn follow_open_talk(&mut self) {
        let open = self.circle.open;
        let place = open.and_then(|key| Some((key, self.hub_of(key)?)));
        let mailbox = place.and_then(|(key, index)| self.mailbox(key, index).flatten());
        self.circle.reaches = mailbox.map(|it| it.0);
    }

    /// Recebe, entrega e deixa mensagens. Roda com o resto dos amigos.
    pub(super) fn follow_letters(&mut self) {
        if self.circle.desk.is_none() || self.hubs.lives.iter().all(|hub| !is_ready(hub)) {
            return;
        }
        for index in 0..self.hubs.lives.len() {
            self.take_letters(index);
            self.follow_sent(index);
        }
        self.leave_cards();
        self.follow_open_talk();
        self.leave_letters();
        self.send_late_ones();
    }

    /// As que chegaram para mim.
    fn take_letters(&mut self, index: usize) {
        let hub = &self.hubs.lives[index];
        if !is_ready(hub) {
            return;
        }
        let all = hub.state.letters.iter().filter(|it| !hub.settled.contains(&it.mark));
        let all: Vec<Letter> = all.cloned().collect();
        if all.is_empty() {
            return;
        }
        let mut marks = Vec::new();
        for letter in all {
            // De quem está bloqueado, ou cujo pedido recusei, ela só some.
            let id = code(letter.from);
            let mut friends = self.settings.friends.iter();
            let is_refused = friends.any(|it| it.code == id && it.bond == Bond::Refused);
            let is_blocked = self.blocked.iter().any(|(key, _)| *key == letter.from);
            // Falta saber com que a abrir: fica para a próxima volta.
            let Some(from) = self.mailbox(letter.from, index) else { continue };
            marks.push(letter.mark.clone());
            let is_new = self.circle.took.insert(letter.mark.clone());
            let from = from.filter(|_| is_new && !is_blocked && !is_refused);
            let proof = from
                .zip(self.identity.as_ref())
                .and_then(|(from, me)| open_letter(me, from, &letter.sealed));
            if let Some((proof, from)) = proof.zip(from)
                && self.knows_writer(from)
            {
                self.receive_letter(letter.from, proof);
            }
        }
        if marks.is_empty() {
            return;
        }
        let hub = &mut self.hubs.lives[index];
        hub.settled.extend(marks.iter().cloned());
        hub.ask(Ask::TookLetters(marks));
    }

    /// Quem escreveu está na lista. Alguém de fora entra nela como um pedido, até a pessoa responder a ele.
    fn knows_writer(&mut self, (key, mailbox): Mailbox) -> bool {
        if !self.circle.lives.contains_key(&key) {
            let name = self.known_name(key).unwrap_or_else(|| shown_id(key));
            self.wanted_by(&Contact { key, mailbox, name });
            self.sync_friends();
        }
        self.circle.lives.contains_key(&key)
    }

    fn receive_letter(&mut self, key: PublicKey, proof: Proof) {
        let Content::Text(text) = proof.statement.content.clone() else { return };
        let (name, at) = (self.name_of(key), proof.statement.at);
        let who_wrote = name.clone();
        self.with_other(Other::Friend(key), |app| {
            let who = Who { name: name.clone(), key: Some(key), address: None, mine: false };
            app.talk.journal.start();
            let to = app.myself();
            let proof = Some(Box::new(proof));
            app.note(What::Said { who, to, text: text.clone(), proof });
            app.talk.chat.add(Line {
                author: Author::Peer(PAST),
                name: name.clone(),
                private: true,
                text: text.clone(),
                time: None,
                since: Some((at / 1000).min(now())),
                at: Instant::now(),
                files: Vec::new(),
                number: 0,
                preview: None,
                waits_for: None,
                letter: None,
                seems_late: None,
                calls_all: false,
            });
            if !app.is_chat_open() {
                app.talk.chat.announce(name, &text);
            }
            if !app.is_quiet(key) {
                let photo = app.face_for(None, Some(key));
                app.notify_system(&who_wrote, &text, super::alerts::Lead::Friend(key), photo);
                app.is_calling |= !app.focused;
                app.shine(crate::ui::glow::Place::Friend(key));
                app.play(Cue::MessagePrivate);
            }
        });
    }

    /// O que foi feito das que deixei neste servidor.
    fn follow_sent(&mut self, index: usize) {
        let hub = &mut self.hubs.lives[index];
        let Some((server, there)) = hub.state.key.zip(hub.state.my_letters.clone()) else { return };
        if !is_ready(hub) {
            return;
        }
        for (mark, _) in &there {
            hub.posted.remove(mark);
        }
        let server = server.to_string();
        let mut drops: Vec<String> = Vec::new();
        let mut arrived = Vec::new();
        let mut lost = Vec::new();
        for friend in &mut self.settings.friends {
            friend.letters.retain(|letter| {
                if letter.server != server || hub.posted.contains(&letter.mark) {
                    return true;
                }
                let is_taken = there.iter().find(|(mark, _)| *mark == letter.mark).map(|it| it.1);
                match is_taken {
                    Some(false) if !letter.gone => return true,
                    None if letter.gone => {}
                    // O servidor a perdeu, ou a pessoa saiu dele.
                    None => lost.push((friend.key.clone(), letter.clone())),
                    Some(is_taken) => {
                        drops.push(letter.mark.clone());
                        if is_taken && !letter.gone {
                            arrived.push((friend.key.clone(), letter.clone()));
                        }
                    }
                }
                false
            });
        }
        let has_changed = !(drops.is_empty() && arrived.is_empty() && lost.is_empty());
        // As que ninguém daqui reconhece são de antes de um perfil importado, ou apagadas.
        let known = |mark: &String| {
            let mut all = self.settings.friends.iter().flat_map(|friend| &friend.letters);
            all.any(|letter| letter.mark == *mark)
        };
        let loose = there.iter().filter(|(mark, taken)| *taken && !known(mark));
        drops.extend(loose.map(|(mark, _)| mark.clone()));
        drops.sort_unstable();
        drops.dedup();
        drops.retain(|mark| hub.settled.insert(mark.clone()));
        if !drops.is_empty() {
            hub.ask(Ask::DropLetters(drops));
        }
        for (key, letter) in arrived {
            if let Ok(key) = key.parse() {
                self.letter_arrived(key, &letter);
            }
        }
        for (key, letter) in lost {
            let mut friends = self.settings.friends.iter_mut();
            if let Some(friend) = friends.find(|friend| friend.key == key) {
                friend.waiting.push(letter.text.clone());
            }
            if let Some(line) = key.parse().ok().and_then(|key| self.letter_line(key, &letter)) {
                line.letter = None;
            }
        }
        if has_changed {
            self.persist();
        }
    }

    fn letter_line(&mut self, key: PublicKey, letter: &SavedLetter) -> Option<&mut Line> {
        let live = self.circle.lives.get_mut(&key)?;
        let mut lines = live.talk.chat.lines.iter_mut();
        lines.find(|line| line.letter.as_ref() == Some(&letter.mark))
    }

    /// A pessoa já a tem: agora ela faz parte da conversa.
    fn letter_arrived(&mut self, key: PublicKey, letter: &SavedLetter) {
        if let Some(line) = self.letter_line(key, letter) {
            (line.waits_for, line.letter) = (None, None);
        }
        let Some(me) = self.identity.clone() else { return };
        let name = self.name_of(key);
        self.with_other(Other::Friend(key), |app| {
            let Some(who) = app.myself() else { return };
            let to = Who { name, key: Some(key), address: None, mine: false };
            let proof = sign_letter(&me, key, &app.record_title(), &letter.text, letter.at);
            app.talk.journal.start();
            let (text, proof) = (letter.text.clone(), Some(Box::new(proof)));
            app.note(What::Said { who, to: Some(to), text, proof });
        });
    }

    /// Fecha as que esperam por quem não está aqui, e as deixa em um servidor em comum.
    fn leave_letters(&mut self) {
        let Some(me) = self.identity.clone() else { return };
        let room = self.t().friends.room;
        let waits = |line: &Line| {
            line.waits_for.is_some() && line.letter.is_none() && !line.text.is_empty()
        };
        let absent = self.circle.lives.iter().filter(|(_, live)| {
            live.snapshot.people.is_empty() && live.talk.chat.lines.iter().any(waits)
        });
        let absent: Vec<_> = absent.map(|(key, _)| *key).collect();
        let mut has_left = false;
        for key in absent {
            let Some(index) = self.hub_of(key) else { continue };
            let Some(to) = self.mailbox(key, index).flatten() else { continue };
            let hub = &mut self.hubs.lives[index];
            let Some(server) = hub.state.key else { continue };
            let Some(live) = self.circle.lives.get_mut(&key) else { continue };
            let hex = key.to_string();
            let mut friends = self.settings.friends.iter_mut();
            let Some(friend) = friends.find(|friend| friend.key == hex) else { continue };
            for line in live.talk.chat.lines.iter_mut().filter(|line| waits(line)) {
                let at = line.since.map_or_else(journal::now, |since| since * 1000);
                let proof = sign_letter(&me, key, room, &line.text, at);
                let Some((mark, sealed)) = close_letter(&me, to, &proof) else { continue };
                hub.posted.insert(mark.clone());
                hub.ask(Ask::Letter { to: key, mark: mark.clone(), sealed });
                if let Some(at) = friend.waiting.iter().position(|text| *text == line.text) {
                    friend.waiting.remove(at);
                }
                friend.letters.push(SavedLetter {
                    mark: mark.clone(),
                    server: server.to_string(),
                    at,
                    text: line.text.clone(),
                    gone: false,
                });
                line.letter = Some(mark);
                has_left = true;
            }
        }
        if has_left {
            self.persist();
        }
    }

    /// Já estamos ligados e o servidor não entregou: vai direto.
    fn send_late_ones(&mut self) {
        let mut sent = Vec::new();
        for live in self.circle.lives.values_mut() {
            let is_late = live.met.is_some_and(|met| met.elapsed() > PATIENCE);
            let line = live.link.as_ref().zip(live.peer).filter(|_| is_late);
            let Some(((_, room), peer)) = line else { continue };
            for line in &mut live.talk.chat.lines {
                let mark = line.letter.take_if(|mark| mark != ELSEWHERE);
                let Some(mark) = mark else { continue };
                line.waits_for = None;
                line.number = room.say(Some(peer), line.text.clone());
                line.author = Author::Me(line.number);
                sent.push(mark);
            }
        }
        if sent.is_empty() {
            return;
        }
        let letters = self.settings.friends.iter_mut().flat_map(|friend| &mut friend.letters);
        for letter in letters.filter(|letter| sent.contains(&letter.mark)) {
            letter.gone = true;
        }
        self.persist();
    }
}
