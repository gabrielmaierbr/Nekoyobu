//! Assistir junto: um vídeo que todos na chamada veem no mesmo ponto, com a qualidade do arquivo.
//!
//! Cada programa toca o arquivo que tem. Quem não o tem recebe de quem começou, e já vê enquanto ele
//! chega. Pausar ou pular vale para todos.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use iced::Task;
use nekoyobu_i18n::Language;
use nekoyobu_network::{FileId, PeerId, Together, TransferState};
use nekoyobu_video::{Film, Manner, PLAYS_FILMS};

use super::alerts::Topic;
use super::{App, Message, Stage, dialog};
use crate::film::{KINDS, Showing};
use crate::ui::cinema::CinemaView;

/// Diferença que ninguém nota entre duas pessoas conversando.
const CLOSE: Duration = Duration::from_millis(600);
/// Depois de acertar o ponto, o vídeo leva um pouco para voltar a andar.
const SETTLE: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub enum CinemaMessage {
    /// Escolhe o vídeo que todos vão ver.
    Choose,
    Chosen(Option<PathBuf>),
    /// Vejo também, com o arquivo de quem começou, ou com o meu.
    Join,
    HaveIt,
    Mine(Option<PathBuf>),
    /// Só eu paro de ver. De quem começou, acaba para todos.
    Leave,
    Toggle,
    /// Os outros também pausam e pulam. Só de quem começou.
    Share(bool),
    GoTo(f32),
    Volume(u16),
    /// Só para mim.
    Words(Option<i32>),
    Voice(i32),
}

/// O vídeo que estou vendo com os outros.
#[derive(Default)]
pub struct Cinema {
    /// Quem o começou, e o número do arquivo.
    key: Option<(PeerId, u32)>,
    /// O meu próprio arquivo, se não é o que chega.
    path: Option<PathBuf>,
    pub showing: Option<Showing>,
    settled: Option<Instant>,
    /// O que estou mandando para os outros verem, até a sala saber.
    starting: Option<PathBuf>,
    /// Acabou para todos enquanto eu via: a tela cheia dele acaba junto.
    pub(super) is_over: bool,
}

fn choose(main: Option<iced::window::Id>, name: &'static str) -> Task<PathBuf> {
    let chosen = dialog(main, move |dialog| dialog.add_filter(name, &KINDS).pick_file());
    chosen.and_then(|chosen| Task::done(PathBuf::from(chosen.path())))
}

fn size_of(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().filter(std::fs::Metadata::is_file).map(|it| it.len())
}

impl App {
    /// O que a chamada vê junta agora. Em um servidor, nada: é só das salas e das ligações. Um programa
    /// de antes da 0.36.0 ainda começa um lá, e aqui ele não aparece.
    pub(super) fn together(&self) -> Option<&Together> {
        let Stage::Call(call) = &self.stage else { return None };
        if self.voice_place().is_some() {
            return None;
        }
        call.snapshot.together.as_ref()
    }

    /// Estou vendo, ou o vídeo ainda está abrindo.
    pub(super) fn is_at_cinema(&self) -> bool {
        self.cinema.key.is_some()
    }

    /// Assistir junto usa o tocador do programa, que escreve as legendas. Um vídeo do chat, o do
    /// Windows, mais leve, e o do programa só para o que ele não abre.
    pub(super) const fn film_manner(&self, with_words: bool) -> Manner {
        let languages: &[&str] = match self.language {
            Language::PortugueseBrazil => &["por", "pob", "pt", "pt-br"],
            Language::English => &["eng", "en"],
            Language::Spanish => &["spa", "es", "spl", "es-419"],
        };
        let near: &[&str] = match self.language {
            Language::PortugueseBrazil => &["bras", "braz", "pt-br", "ptbr"],
            Language::English | Language::Spanish => &[],
        };
        Manner { with_words, languages, near }
    }

    pub(super) fn cinema_view(&self) -> Option<CinemaView<'_>> {
        let Stage::Call(call) = &self.stage else { return None };
        let together = self.together()?;
        let by = call.snapshot.people.iter().find(|person| person.id == together.reel.by);
        Some(CinemaView {
            t: self.t(),
            together,
            by: by.map_or("", |person| &person.name),
            is_in: self.is_at_cinema(),
            showing: self.cinema.showing.as_ref(),
            volume: self.talk.chat.volume.0,
            is_full: self.full_screen.is_some(),
        })
    }

    pub(super) fn cinema(&mut self, message: CinemaMessage) -> Task<Message> {
        let films = self.t().share.films;
        match message {
            CinemaMessage::Choose
                if PLAYS_FILMS && self.voice_place().is_none() && self.together().is_none() =>
            {
                return choose(self.main, films)
                    .map(|path| Message::Cinema(CinemaMessage::Chosen(Some(path))));
            }
            CinemaMessage::HaveIt => {
                return choose(self.main, films)
                    .map(|path| Message::Cinema(CinemaMessage::Mine(Some(path))));
            }
            // Enquanto se escolhia, a chamada pode ter mudado.
            CinemaMessage::Chosen(Some(_)) if self.voice_place().is_some() => {}
            CinemaMessage::Chosen(Some(path)) => match size_of(&path) {
                Some(size) => {
                    self.with_room(|room| room.start_reel(path.clone(), size));
                    self.cinema = Cinema { starting: Some(path), ..Cinema::default() };
                }
                None => self.news = Topic::Trouble.tell(self.t().files.no_film),
            },
            CinemaMessage::Mine(Some(path)) => {
                let Some(together) = self.together() else { return Task::none() };
                let key = Some((together.reel.by, together.reel.file));
                if size_of(&path) == Some(together.reel.size) {
                    self.cinema = Cinema { key, path: Some(path), ..Cinema::default() };
                } else {
                    self.news = Topic::Trouble.tell(self.t().share.other_film);
                }
            }
            CinemaMessage::Join => self.join_cinema(),
            CinemaMessage::Leave => {
                let is_mine = self.together().is_some_and(|it| it.is_mine);
                let file = self.together().map(Together::file).filter(|file| file.owner.is_some());
                let is_whole = file.is_some_and(|file| self.film_of(file).is_some_and(|it| it.1));
                self.cinema = Cinema::default();
                self.with_room(|room| {
                    if is_mine {
                        room.end_reel();
                    } else if let Some(file) = file.filter(|_| !is_whole) {
                        room.hold_file(file, true);
                    }
                });
                return self.set_full_screen(false);
            }
            CinemaMessage::Toggle => {
                if let Some(together) = self.together() {
                    let (at, paused) = (together.at(), !together.reel.paused);
                    self.with_room(|room| room.cue_reel(at, paused));
                }
            }
            CinemaMessage::Share(on) => self.with_room(|room| room.share_reel(on)),
            CinemaMessage::GoTo(part) => {
                let length = self.cinema.showing.as_ref().map(|it| it.state().length);
                if let Some((length, together)) = length.zip(self.together()) {
                    let paused = together.reel.paused;
                    let at = length.mul_f32(part.clamp(0.0, 1.0));
                    self.with_room(|room| room.cue_reel(at, paused));
                }
            }
            CinemaMessage::Volume(volume) => {
                self.settings.audio.film_volume = volume;
                self.talk.chat.volume.0 = volume;
                if let Some(showing) = &self.cinema.showing {
                    showing.set_volume(volume);
                }
            }
            CinemaMessage::Words(stream) => {
                if let Some(showing) = &self.cinema.showing {
                    showing.choose_words(stream);
                }
            }
            CinemaMessage::Voice(stream) => {
                if let Some(showing) = &self.cinema.showing {
                    showing.choose_voice(stream);
                }
            }
            CinemaMessage::Choose | CinemaMessage::Chosen(None) | CinemaMessage::Mine(None) => {}
        }
        Task::none()
    }

    /// Pede o arquivo a quem começou, se ele ainda não veio.
    fn join_cinema(&mut self) {
        let Some(together) = self.together() else { return };
        let (file, title) = (together.file(), together.reel.title.clone());
        let key = Some((together.reel.by, together.reel.file));
        let Stage::Call(call) = &self.stage else { return };
        let transfer = call.snapshot.transfers.iter().find(|it| it.id == file);
        let state = transfer.map(|it| it.state.clone());
        self.cinema = Cinema { key, ..Cinema::default() };
        match state {
            Some(TransferState::Paused { by_me: true }) => {
                self.with_room(|room| room.hold_file(file, false));
            }
            Some(TransferState::Offered) => {
                if let Some(place) = self.talk.album.place(file, &title) {
                    self.with_room(|room| room.take_file(file, place, false));
                }
            }
            _ => {}
        }
    }

    /// O que já há deste arquivo, e se está inteiro.
    fn film_of(&self, file: FileId) -> Option<(PathBuf, bool)> {
        let Stage::Call(call) = &self.stage else { return None };
        let transfer = call.snapshot.transfers.iter().find(|it| it.id == file)?;
        let whole = transfer.path.clone().map(|path| (path, true));
        whole.or_else(|| transfer.partial.clone().map(|path| (path, false)))
    }

    /// Abre o vídeo quando dá, e o mantém no ponto dos outros.
    pub(super) fn follow_cinema(&mut self) {
        let Some(together) = self.together().cloned() else {
            if self.cinema.key.is_some() {
                self.cinema = Cinema { is_over: true, ..Cinema::default() };
            }
            return;
        };
        let key = (together.reel.by, together.reel.file);
        // O meu acabou de começar para todos.
        if together.is_mine
            && let Some(path) = self.cinema.starting.take()
        {
            self.cinema = Cinema { key: Some(key), path: Some(path), ..Cinema::default() };
        }
        if self.cinema.key.is_none() {
            return;
        }
        if self.cinema.key != Some(key) {
            self.cinema = Cinema::default();
            return;
        }
        let Some(showing) = &self.cinema.showing else { return self.open_cinema(&together) };
        let state = showing.state();
        // Ainda abrindo, ou sem como tocar.
        if state.size.is_none() || state.trouble.is_some() {
            return;
        }
        if state.paused != together.reel.paused {
            showing.toggle();
        }
        let wanted = together.at().min(state.length);
        let apart = wanted.abs_diff(state.position);
        let is_settled = self.cinema.settled.is_none_or(|at| at.elapsed() > SETTLE);
        let is_over = state.ended && wanted + CLOSE >= state.length;
        if apart > CLOSE && is_settled && !state.waiting && !is_over {
            showing.seek(wanted);
            self.cinema.settled = Some(Instant::now());
        }
    }

    fn open_cinema(&mut self, together: &Together) {
        let file = together.file();
        let mine = self.cinema.path.clone().map(|path| (path, true));
        let Some((path, is_whole)) = mine.or_else(|| self.film_of(file)) else { return };
        let volume = self.talk.chat.volume.0;
        match Film::open(&path, together.reel.size) {
            Ok(film) => {
                self.stop_film();
                let output = self.settings.audio.output.clone();
                self.cinema.showing =
                    Some(Showing::start(file, film, output, volume, self.film_manner(true)));
                self.cinema.settled = None;
            }
            // Acabou de chegar e mudou de nome. O novo vem na próxima vez.
            Err(_) if !is_whole => {}
            Err(_) => {
                self.cinema = Cinema::default();
                self.news = Topic::Trouble.tell(self.t().files.no_film);
            }
        }
    }
}
