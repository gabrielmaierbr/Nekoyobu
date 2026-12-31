//! O que toca onde estou, venha de onde vier: do servidor, da rádio de alguém em uma sala, ou só para mim.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use nekoyobu_hub::{Music, Piece, Said, Stream};
use nekoyobu_network::{PeerId, PublicKey, RadioNote};

use super::{App, Stage};
use crate::people::is_blocked;

/// Um comando que alguém escreveu, e em que canal. Em uma sala há um lugar só.
pub struct Line {
    pub id: i64,
    pub channel: i64,
    pub author: PublicKey,
    pub text: String,
}

impl From<&Said> for Line {
    fn from(said: &Said) -> Self {
        let (channel, text) = (said.post.channel, said.post.text.clone());
        Self { id: said.id, channel, author: said.author, text }
    }
}

/// O que toca sem passar por um servidor.
pub struct Air {
    pub music: Music,
    pub since: Instant,
    pub stream: Stream,
}

impl Air {
    pub fn new(music: Music) -> Self {
        Self { music, since: Instant::now(), stream: Arc::new(Mutex::default()) }
    }

    /// Em que milésimo está.
    fn at(&self) -> u64 {
        u64::try_from(self.since.elapsed().as_millis()).unwrap_or(0)
    }
}

/// De quem é o que toca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// De um servidor, neste lugar da lista, neste canal.
    Hub(usize, i64),
    /// Deste computador.
    Mine,
    /// Desta pessoa da sala.
    Peer(PeerId),
}

pub struct Heard<'a> {
    pub music: &'a Music,
    /// Em que milésimo está.
    pub at: u64,
    pub stream: Option<&'a Stream>,
    pub source: Source,
}

/// Quem não mostrou uma chave ainda conta, pelo número que tem na sala.
pub fn voter(id: PeerId, key: Option<PublicKey>) -> PublicKey {
    key.unwrap_or_else(|| {
        let mut bytes = [0; 32];
        bytes[..4].copy_from_slice(&id.0.to_be_bytes());
        PublicKey(bytes)
    })
}

/// O que a rádio toca onde estou, no cartão ao lado dos servidores.
#[derive(Clone, Copy)]
pub struct Card<'a> {
    /// “Nome · Artista”.
    pub title: &'a str,
    /// A foto do robô que a toca. Em uma sala, não há um.
    pub face: Option<&'a iced::widget::image::Handle>,
    /// Eu a silenciei, só para mim.
    pub is_muted: bool,
    /// Dá para pedir a próxima, ou votar nela.
    pub skips: bool,
}

impl App {
    /// Só enquanto algo toca: no fim, ou interrompida, o cartão sai, também para quem a ligou.
    pub(super) fn radio_card(&self) -> Option<Card<'_>> {
        let Heard { music, source, .. } = self.playing_here().filter(|it| !it.music.is_paused())?;
        let face = match source {
            Source::Hub(..) => self.portraits.of_member(music.by),
            Source::Mine | Source::Peer(_) => None,
        };
        let is_muted = self.settings.sounds.music_off;
        Some(Card { title: &music.title, face, is_muted, skips: music.skips })
    }

    pub(super) fn playing_here(&self) -> Option<Heard<'_>> {
        if let Some((index, voice)) = self.voice_place() {
            let state = &self.hubs.lives[index].state;
            if let Some((music, at)) = state.music(voice) {
                let stream = state.streams.get(&voice).filter(|_| music.live);
                return Some(Heard { music, at, stream, source: Source::Hub(index, voice) });
            }
        }
        let (air, source) = match (self.radio_air(), &self.room_radio) {
            (Some(mine), _) => (mine, Source::Mine),
            (None, Some((from, air))) => (air, Source::Peer(*from)),
            _ => return None,
        };
        Some(Heard { music: &air.music, at: air.at(), stream: Some(&air.stream), source })
    }

    /// Alguém escreveu na sala. Os comandos da rádio valem para quem a ligou, e ela lê todos na ordem.
    pub(super) fn overhear(&mut self, author: PublicKey, text: &str) {
        if self.talking.is_some() || self.voice.is_some() || !text.starts_with('!') {
            return;
        }
        let id = i64::try_from(self.radio_lines.len()).unwrap_or(0);
        self.radio_lines.push(Line { id, channel: 0, author, text: text.to_owned() });
    }

    /// Sobre a rádio de alguém desta sala.
    pub(super) fn heed_radio(&mut self, from: PeerId, note: RadioNote) {
        let Stage::Call(call) = &self.stage else { return };
        let person = call.snapshot.people.iter().find(|it| it.id == from);
        let Some(person) = person.filter(|it| !is_blocked(&self.settings.people, it)) else {
            return;
        };
        if self.voice.is_some() {
            return;
        }
        let who = voter(from, person.identity);
        // Uma por sala: a primeira.
        let is_theirs = self.room_radio.as_ref().is_none_or(|(it, _)| *it == from);
        match note {
            RadioNote::Skip => self.radio_skip(who),
            _ if !is_theirs || self.radio_air().is_some() => {}
            RadioNote::Bill(text) => {
                let Ok(music) = serde_json::from_str::<Music>(&text) else { return };
                let sleeve = music.sleeve.map(|it| Box::new(it.fitting()));
                let music = Music { by: who, live: true, sleeve, ..music }.tidy();
                let old = self.room_radio.take();
                let mut air = Air::new(music);
                if let Some((_, old)) = old {
                    air.stream = old.stream;
                }
                self.room_radio = Some((from, air));
            }
            RadioNote::Sound(text) => {
                if let (Some((_, air)), Some(piece)) = (&self.room_radio, Piece::read(&text)) {
                    piece.pour(&air.stream);
                }
            }
            RadioNote::Over => self.room_radio = None,
        }
    }

    /// Quem a ligou saiu, ou a chamada acabou.
    pub(super) fn follow_room_radio(&mut self) {
        let Some((from, _)) = &self.room_radio else { return };
        let is_here = matches!(&self.stage, Stage::Call(call) if self.voice.is_none()
            && call.snapshot.people.iter().any(|it| it.id == *from));
        if !is_here {
            self.room_radio = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, call, until};
    use super::super::{ChatMessage, Goal, Message, MoreMessage};
    use super::*;
    use crate::app::HubMessage;

    fn together() -> (App, App) {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.prepare(Goal::Create);
        ana.enter();
        until([&mut ana, &mut leo], "convite", |ana, _| call(ana).snapshot.invite.is_some());
        let invite = call(&ana).snapshot.invite.clone().unwrap();
        leo.prepare(Goal::Join(invite));
        leo.enter();
        until([&mut ana, &mut leo], "os dois", |ana, leo| {
            [ana, leo].iter().all(|it| {
                call(it).snapshot.people.iter().any(|it| it.connected && it.identity.is_some())
            })
        });
        (ana, leo)
    }

    fn more(app: &mut App, message: MoreMessage) {
        let _ = app.handle(Message::Hub(HubMessage::More(message)));
    }

    /// A rádio de alguém em uma sala aparece para os outros, com o som, e some quando ela para ou sai.
    #[test]
    fn a_radio_in_a_room_goes_straight_to_the_others() {
        let (mut ana, mut leo) = together();
        let music = Music {
            voice: 0,
            by: PublicKey([9; 32]),
            title: "  Samba \n da Ana".into(),
            sha256: String::new(),
            size: 0,
            lasts: 0,
            at: 0,
            live: false,
            next: vec!["Choro".into()],
            skips: true,
            sleeve: Some(Box::default()),
        };
        let bill = |music: &Music| RadioNote::Bill(serde_json::to_string(music).unwrap());
        let send = |app: &App, note| app.with_room(|room| room.radio(None, note));
        send(&ana, bill(&music));
        until([&mut ana, &mut leo], "a barra", |_, leo| leo.my_music().is_some());
        {
            let tuned = leo.my_music().unwrap();
            assert_eq!((tuned.music.title.as_str(), tuned.by), ("Samba da Ana", "Ana"));
            assert!(!tuned.can_stop && tuned.music.live);
            // De quem a mandou, e não de quem ela diz.
            assert_eq!(tuned.music.by, ana.identity.as_ref().unwrap().key());
        }
        send(&ana, RadioNote::Sound(Piece(vec![vec![1; 30]; 4]).write()));
        let waiting =
            |app: &App| app.room_radio.as_ref().map_or(0, |it| it.1.stream.lock().unwrap().len());
        let mut most = 0;
        until([&mut ana, &mut leo], "o som", |_, leo| {
            most = most.max(waiting(leo));
            most > 0 || leo.is_music_playing()
        });
        // Outra pessoa não toma o lugar dela.
        send(&leo, bill(&Music { title: "Outra".into(), ..music.clone() }));
        until([&mut ana, &mut leo], "a de Leo", |ana, _| ana.my_music().is_some());
        assert!(leo.my_music().is_some_and(|it| it.music.title == "Samba da Ana"));
        send(&leo, RadioNote::Over);
        until([&mut ana, &mut leo], "parar a de Leo", |ana, _| ana.my_music().is_none());
        // Pausada, a barra some, e volta quando toca.
        let paused = nekoyobu_hub::Sleeve { paused: true, ..Default::default() };
        send(&ana, bill(&Music { sleeve: Some(Box::new(paused)), ..music.clone() }));
        until([&mut ana, &mut leo], "pausar", |_, leo| leo.my_music().is_none());
        assert!(leo.room_radio.is_some());
        send(&ana, bill(&music));
        until([&mut ana, &mut leo], "voltar", |_, leo| leo.my_music().is_some());
        let _ = ana.update(Message::Leave);
        until([&mut ana, &mut leo], "sair", |_, leo| leo.room_radio.is_none());
    }

    /// Com o Aeri de verdade: em uma sala, sem robô nem servidor.
    #[cfg(feature = "aeri")]
    #[test]
    #[ignore = "abre o Aeri e toca baixinho por alguns segundos"]
    fn the_radio_plays_in_a_room() {
        let (mut ana, mut leo) = together();
        let write = |app: &mut App, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.handle(Message::Chat(message));
            }
        };
        let said = |app: &App, words: &str| {
            app.talk.chat.lines.iter().any(|line| line.text.contains(words))
        };
        write(&mut ana, "!radio");
        write(&mut ana, "!volume 4");
        until([&mut ana, &mut leo], "ligar", |_, leo| said(leo, "Rádio ligada"));
        write(&mut leo, "!parar");
        until([&mut ana, &mut leo], "ainda não", |_, leo| said(leo, "ainda não toca para todos"));
        // Só para quem ligou: a barra aparece para ela, com o som.
        write(&mut ana, "!join");
        write(&mut ana, "!tocar never gonna give you up rick astley");
        until([&mut ana, &mut leo], "só para mim", |ana, _| {
            ana.my_music().is_some_and(|it| it.can_stop && it.music.title.starts_with("Never"))
        });
        assert!(leo.my_music().is_none());
        write(&mut ana, "!joingroup");
        until([&mut ana, &mut leo], "para todos", |ana, leo| {
            let has_all =
                |it: &App| it.my_music().is_some_and(|it| it.art.is_some() && it.bands.is_some());
            has_all(ana) && has_all(leo) && leo.my_music().unwrap().by == "Ana"
        });
        let start = Instant::now();
        until([&mut ana, &mut leo], "o som nos dois", |ana, leo| {
            let loud = |it: &App| {
                it.my_music()
                    .and_then(|it| Some(it.bands?.now()))
                    .is_some_and(|it| it.iter().any(|it| *it > 0.2))
            };
            start.elapsed().as_secs() >= 2 && loud(ana) && loud(leo)
        });
        write(&mut leo, "!tocar tempo perdido legião urbana");
        until([&mut ana, &mut leo], "a fila", |_, leo| {
            said(leo, "Na fila, em 1º") && leo.my_music().is_some_and(|it| it.music.next.len() == 1)
        });
        // O botão de Leo é um voto. O de Ana fecha a conta.
        more(&mut leo, MoreMessage::SkipMusic);
        until([&mut ana, &mut leo], "um voto", |_, leo| said(leo, "1 de 2 votos"));
        more(&mut ana, MoreMessage::SkipMusic);
        until([&mut ana, &mut leo], "a seguinte", |_, leo| {
            leo.my_music().is_some_and(|it| it.music.title.starts_with("Tempo Perdido"))
        });
        // O cartão some para todos enquanto nada toca, e volta com a música.
        assert!([&ana, &leo].iter().all(|it| it.radio_card().is_some_and(|it| it.skips)));
        write(&mut ana, "!pausar");
        until([&mut ana, &mut leo], "pausar", |ana, leo| {
            ana.my_music().is_none() && leo.my_music().is_none()
        });
        assert!(leo.radio_card().is_none() && ana.radio_card().is_none());
        let start = Instant::now();
        until([&mut ana, &mut leo], "um instante", |_, _| start.elapsed().as_secs() >= 1);
        write(&mut ana, "!pausar");
        until([&mut ana, &mut leo], "voltar", |_, leo| leo.my_music().is_some());
        more(&mut leo, MoreMessage::MuteMusic);
        assert!(leo.radio_card().is_some_and(|it| it.is_muted));
        assert!(ana.radio_card().is_some_and(|it| !it.is_muted), "só para ele");
        more(&mut leo, MoreMessage::MuteMusic);
        // Leo pediu a que toca, e é a última: parar é com ele, e a rádio continua ligada.
        write(&mut leo, "!pular");
        until([&mut ana, &mut leo], "interromper", |ana, leo| {
            said(leo, "Música interrompida.")
                && ana.my_music().is_none()
                && leo.my_music().is_none()
        });
        assert!(ana.station.is_some());
        // Pausar não a traz de volta. Outra, pedida, toca na hora, e parar a de outra pessoa é por votos.
        write(&mut ana, "!pausar");
        until([&mut ana, &mut leo], "nada a retomar", |_, leo| said(leo, "Nada está tocando."));
        write(&mut ana, "!tocar construção chico buarque");
        until([&mut ana, &mut leo], "a de Ana", |_, leo| {
            leo.my_music().is_some_and(|it| it.music.title.starts_with("Construção"))
        });
        write(&mut leo, "!parar");
        until([&mut ana, &mut leo], "a votação", |_, leo| said(leo, "Parar esta música? 1 de 2"));
        assert!(leo.my_music().is_some());
        write(&mut ana, "!parar");
        until([&mut ana, &mut leo], "a dona", |_, leo| leo.my_music().is_none());
        assert!(ana.station.is_some());
        more(&mut ana, MoreMessage::StopMusic);
        until([&mut ana, &mut leo], "desligar", |ana, leo| {
            ana.station.is_none() && leo.room_radio.is_none() && said(leo, "Rádio desligada")
        });
    }
}
