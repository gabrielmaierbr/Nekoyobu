//! Os sons que a pessoa pôs no lugar dos do programa. Ficam só neste computador.

use std::sync::Arc;

use iced::Task;
use nekoyobu_audio::Cue;
use nekoyobu_audio::jingle::{self, Trouble};
use nekoyobu_storage::Store;

use super::alerts::Topic;
use super::{App, Message, dialog, in_background};

/// Pronto para tocar.
pub type Samples = Arc<[f32]>;

#[derive(Debug, Clone)]
pub enum OwnSound {
    /// Escolhe um arquivo para este aviso.
    Choose(Cue),
    /// Aberto, com o nome dele, ou não deu.
    Made(Cue, String, Result<(Vec<u8>, Samples), Trouble>),
    /// Volta ao de sempre.
    Restore(Cue),
    RestoreAll,
    /// Os que já estavam trocados, ao abrir o programa.
    Ready(Vec<(Cue, Samples)>),
}

fn send(message: OwnSound) -> Message {
    Message::OwnSound(message)
}

impl App {
    /// Abre os que estão trocados neste perfil. Os do perfil de antes saem.
    pub(super) fn load_sounds(&mut self) -> Task<Message> {
        if let Some(cues) = &mut self.cues {
            cues.restore();
        }
        let own = &self.settings.sounds.own;
        let all: Vec<_> = Cue::ALL.iter().filter(|cue| own.contains_key(cue.name())).collect();
        let Some(store) = &self.store else { return Task::none() };
        let read = |cue: &Cue| Some((*cue, store.sound(cue.name())?));
        let files: Vec<_> = all.into_iter().filter_map(read).collect();
        if files.is_empty() {
            return Task::none();
        }
        in_background(move || {
            let open = |(cue, file): (Cue, Vec<u8>)| Some((cue, jingle::unpack(&file)?));
            files.into_iter().filter_map(open).collect()
        })
        .map(|all: Option<Vec<_>>| send(OwnSound::Ready(all.unwrap_or_default())))
    }

    pub(super) fn own_sound(&mut self, message: OwnSound) -> Task<Message> {
        match message {
            OwnSound::Choose(cue) => {
                let chosen = dialog(self.main, |dialog| {
                    let kinds = ["mp3", "wav", "ogg", "flac"];
                    dialog.add_filter("MP3, WAV, OGG, FLAC", &kinds).pick_file()
                });
                return chosen.then(move |file| {
                    let Some(file) = file else { return Task::none() };
                    let (path, name) = (file.path().to_owned(), file.file_name());
                    in_background(move || {
                        let packed = jingle::pack(&path)?;
                        let samples = jingle::unpack(&packed).ok_or(Trouble::Unknown)?;
                        Ok((packed, samples))
                    })
                    .map(move |made| {
                        let made = made.unwrap_or(Err(Trouble::Unknown));
                        send(OwnSound::Made(cue, name.clone(), made))
                    })
                });
            }
            OwnSound::Made(cue, name, Ok((file, samples))) => {
                let save = |store: &Store| store.save_sound(cue.name(), Some(&file)).is_ok();
                if !self.store.as_ref().is_some_and(save) {
                    self.not_saved = true;
                    return Task::none();
                }
                self.settings.sounds.own.insert(cue.name().to_owned(), name);
                if let Some(cues) = &mut self.cues {
                    cues.replace(cue, Some(&samples));
                    // Para a pessoa saber como ficou.
                    cues.play(cue);
                }
                self.persist();
            }
            OwnSound::Made(_, _, Err(trouble)) => {
                let t = &self.t().hub;
                self.news = Topic::Trouble.tell(match trouble {
                    Trouble::Unknown => t.sound_unknown,
                    Trouble::Empty => t.sound_empty,
                });
            }
            OwnSound::Restore(cue) => {
                self.restore_sound(cue);
                self.persist();
            }
            OwnSound::RestoreAll => {
                Cue::ALL.iter().for_each(|cue| self.restore_sound(*cue));
                self.persist();
            }
            OwnSound::Ready(all) => {
                for (cue, samples) in all {
                    // Pode ter voltado ao de sempre enquanto abria.
                    let is_own = self.settings.sounds.own.contains_key(cue.name());
                    if let Some(cues) = self.cues.as_mut().filter(|_| is_own) {
                        cues.replace(cue, Some(&samples));
                    }
                }
            }
        }
        Task::none()
    }

    fn restore_sound(&mut self, cue: Cue) {
        if self.settings.sounds.own.remove(cue.name()).is_none() {
            return;
        }
        if let Some(store) = &self.store {
            let _ = store.save_sound(cue.name(), None);
        }
        if let Some(cues) = &mut self.cues {
            cues.replace(cue, None);
        }
    }
}
