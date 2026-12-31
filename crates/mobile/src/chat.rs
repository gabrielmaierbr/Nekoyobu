//! A conversa de uma sala por convite: só existe com a chamada, e fica no registro, como no computador.

use nekoyobu_core::journal::{Journal, What, seconds};
use nekoyobu_core::people::{is_blocked, known};
use nekoyobu_network::{Content, Event, FileId, PeerId, Person, Room, Snapshot, clean_text};
use serde::Serialize;

use crate::Trouble;
use crate::account::Account;
use crate::circle::Line;
use crate::files::{Outgoing, of_friend};
use crate::pictures::Pictures;

/// Quanto da conversa fica à mão.
const MOST: usize = 300;
/// Os arquivos dela se chamam assim.
pub const ROOM: &str = "s:";

/// Para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Talk {
    /// Vazia enquanto não está aberta.
    pub lines: Vec<Line>,
    pub unread: u32,
}

#[derive(Default)]
pub struct Chat {
    lines: Vec<Line>,
    unread: u32,
    is_open: bool,
    journal: Option<Journal>,
    /// A última mensagem de cada um: os arquivos que vêm com o texto são a mesma.
    heard: Vec<(PeerId, u32)>,
    count: u32,
}

/// Onde a conversa acontece.
pub struct Scene<'a> {
    pub room: &'a Room,
    pub snapshot: &'a Snapshot,
    pub account: Option<&'a Account>,
}

impl Scene<'_> {
    fn person(&self, id: PeerId) -> Option<&Person> {
        self.snapshot.people.iter().find(|person| person.id == id)
    }

    /// Só a imagem de quem conheço vem sozinha.
    fn trusts(&self, person: &Person) -> bool {
        let Some(account) = self.account else { return false };
        let all = known(&account.settings.people, &account.settings.friends);
        person.identity.is_some_and(|key| all.contains(&key))
    }
}

impl Chat {
    pub const fn open(&mut self, on: bool) {
        self.is_open = on;
        if on {
            self.unread = 0;
        }
    }

    pub fn shown(&self) -> Talk {
        let lines = if self.is_open { self.lines.clone() } else { Vec::new() };
        Talk { lines, unread: self.unread }
    }

    fn add(&mut self, line: Line) {
        self.lines.push(line);
        let over = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..over);
    }

    /// Fica no registro da conta, como as conversas dos amigos.
    fn note(&mut self, scene: &Scene<'_>, what: impl FnOnce(&Journal) -> Option<What>) {
        let Some(account) = scene.account else { return };
        let journal = self.journal.get_or_insert_with(|| Journal::at(account.record(), Vec::new()));
        journal.start();
        journal.follow(&scene.snapshot.room, &scene.snapshot.people);
        if let Some(what) = what(journal) {
            journal.note(&scene.snapshot.room, what);
        }
    }

    /// De alguém que não bloqueei. O registro fica com tudo.
    fn line_of(
        &mut self,
        scene: &Scene<'_>,
        pictures: &mut Pictures,
        (from, part): (PeerId, u32),
    ) -> Option<Line> {
        let person = scene.person(from)?;
        if scene.account.is_some_and(|it| is_blocked(&it.settings.people, person)) {
            return None;
        }
        self.heard.retain(|(id, _)| scene.person(*id).is_some());
        let is_new = !self.heard.contains(&(from, part));
        self.heard.retain(|(id, _)| *id != from);
        self.heard.push((from, part));
        self.unread += u32::from(!self.is_open && is_new);
        let face = person.photo.as_ref().and_then(|photo| pictures.keep(photo));
        Some(Line {
            name: person.name.clone(),
            face,
            by: person.identity.map(|key| key.to_string()),
            ..Line::new(false, String::new(), seconds())
        })
    }

    pub fn follow(&mut self, scene: &Scene<'_>, events: Vec<Event>, pictures: &mut Pictures) {
        for line in self.lines.iter_mut().filter(|line| line.is_going()) {
            line.follow(&scene.snapshot.transfers);
        }
        let me = || scene.account.map(Account::who);
        for event in events {
            match event {
                Event::Said { from, number, text, private, proof } => {
                    let words = text.clone();
                    self.note(scene, |journal| {
                        let to = if private { me() } else { None };
                        let who = journal.who(from)?.clone();
                        Some(What::Said { who, to, text: words, proof })
                    });
                    if let Some(line) = self.line_of(scene, pictures, (from, number)) {
                        self.add(Line { text, is_private: private, ..line });
                    }
                }
                Event::Spoke { to: None, proof } => {
                    if let Content::Text(text) = proof.statement.content.clone() {
                        self.note(scene, |_| {
                            Some(What::Said { who: me()?, to: None, text, proof: Some(proof) })
                        });
                    }
                }
                Event::FileOffered { id, name, size, private, group } => {
                    let Some(from) = id.owner else { continue };
                    let (number, named) = (id.number, name.clone());
                    self.note(scene, |journal| {
                        let to = if private { me() } else { None };
                        let who = journal.who(from)?.clone();
                        Some(What::File { who, to, number, name: named, size })
                    });
                    let part = if group == 0 { number } else { group };
                    let Some(line) = self.line_of(scene, pictures, (from, part)) else { continue };
                    let is_trusted = scene.person(from).is_some_and(|it| scene.trusts(it));
                    let place =
                        is_trusted.then(|| pictures.files.for_friend(&name, size, false)).flatten();
                    if let Some(place) = place {
                        scene.room.take_file(id, place, false);
                    }
                    let file = of_friend(self.next_key(), (&name, size), None);
                    let line = Line { file: Some(file), is_private: private, ..line };
                    self.add(line.going(id));
                }
                Event::FileProven { proof, .. } => self.note(scene, |_| Some(What::Proven(proof))),
                _ => {}
            }
        }
    }

    fn next_key(&mut self) -> String {
        self.count += 1;
        format!("{ROOM}{}", self.count)
    }

    /// Escreve a todos. Os arquivos vão direto a quem estiver aqui.
    pub fn say(
        &mut self,
        scene: &Scene<'_>,
        text: &str,
        files: Vec<Outgoing>,
    ) -> Result<(), Trouble> {
        let text = clean_text(text);
        let is_alone = !scene.snapshot.people.iter().any(|person| person.connected);
        if is_alone && !files.is_empty() {
            return Err(Trouble::NotSent);
        }
        let mut group = 0;
        if !text.is_empty() {
            group = scene.room.say(None, text.clone());
            self.add(Line::new(true, text, seconds()));
        }
        for file in files {
            let size = file.size().ok_or(Trouble::NotSent)?;
            let id = scene.room.offer_file(None, file.path.clone(), size, group);
            if group == 0 {
                group = id.number;
            }
            let name = file.name();
            let (number, named) = (id.number, name.clone());
            self.note(scene, |_| {
                let who = scene.account?.who();
                Some(What::File { who, to: None, number, name: named, size })
            });
            // Vai a cada um por si: o andamento de um não diz o dos outros.
            let shown = of_friend(self.next_key(), (&name, size), Some(&file.path));
            self.add(Line { file: Some(shown), ..Line::new(true, String::new(), seconds()) });
        }
        Ok(())
    }

    /// Aceita este arquivo.
    pub fn take(&self, room: &Room, pictures: &mut Pictures, key: &str) {
        let wanted = self.lines.iter().find_map(|line| line.wanted(key));
        if let Some((id, file)) = wanted
            && let Some(place) = pictures.files.for_friend(&file.name, file.size, true)
        {
            room.take_file(id, place, false);
        }
    }

    /// A chamada acabou.
    pub fn leave(&mut self, name: &str) {
        if let Some(mut journal) = self.journal.take() {
            journal.leave(name);
        }
        *self = Self::default();
    }
}

impl Line {
    fn going(self, id: FileId) -> Self {
        Self { going: Some(id), ..self }
    }
}
