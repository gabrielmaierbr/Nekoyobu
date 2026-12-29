//! As cores e a letra que a pessoa escolheu para o programa.

use std::path::PathBuf;

use iced::Task;

use super::alerts::Topic;
use super::{App, Message, dialog, in_background};
use crate::ui::fonts;
use crate::ui::scheme::{self, Scheme, Wrong};
use crate::ui::theme::{self, Tone};

/// Os sabores do Catppuccin, na ordem em que aparecem: do claro ao mais escuro.
pub const FLAVORS: [(Tone, &str, &str); 4] = [
    (Tone::Latte, "latte", "Latte"),
    (Tone::Frappe, "frappe", "Frappé"),
    (Tone::Macchiato, "macchiato", "Macchiato"),
    (Tone::Mocha, "mocha", "Mocha"),
];
/// As cores trazidas em um arquivo.
pub const OWN: &str = "own";

#[derive(Debug, Clone)]
pub enum DressMessage {
    Palette(&'static str),
    Font(String),
    /// Trazer as cores de um arquivo.
    Bring,
    Brought(Option<String>),
    /// Levar as de agora para um, para mudar o que quiser.
    Save,
    SaveTo(PathBuf),
    Saved(Option<bool>),
}

/// O que já está valendo.
#[derive(Default)]
pub struct Dressed {
    pub scheme: Option<Scheme>,
    text: String,
    font: String,
}

const fn send(message: DressMessage) -> Message {
    Message::Dress(message)
}

impl App {
    /// As cores no lugar do tema, se há.
    pub(super) fn palette(&self) -> Option<Tone> {
        let name = self.settings.interface.palette.as_str();
        if name == OWN {
            return self.dressed.scheme.as_ref().map(|_| Tone::Own);
        }
        FLAVORS.iter().find(|(_, it, _)| *it == name).map(|(tone, ..)| *tone)
    }

    /// Põe em uso o que está nas preferências, que mudam também ao trocar de perfil.
    pub(super) fn follow_dress(&mut self) {
        let interface = &self.settings.interface;
        if self.dressed.text != interface.scheme {
            self.dressed.text.clone_from(&interface.scheme);
            self.dressed.scheme = scheme::read(&interface.scheme).ok();
            theme::bring(self.dressed.scheme.as_ref().map(|it| &it.colors));
        }
        if self.dressed.font != interface.font {
            self.dressed.font.clone_from(&interface.font);
            fonts::wear(&interface.font);
        }
    }

    pub(super) fn change_look(&mut self, message: DressMessage) -> Task<Message> {
        match message {
            DressMessage::Palette(name) => {
                name.clone_into(&mut self.settings.interface.palette);
                self.persist();
            }
            DressMessage::Font(name) => {
                self.settings.interface.font = name;
                self.persist();
            }
            DressMessage::Bring => {
                let chosen =
                    dialog(self.main, |dialog| dialog.add_filter("JSON", &["json"]).pick_file());
                return chosen.and_then(|file| {
                    let path = file.path().to_owned();
                    in_background(move || {
                        let size = std::fs::metadata(&path).ok()?.len();
                        (size <= scheme::LARGEST).then(|| std::fs::read_to_string(&path).ok())?
                    })
                    .map(|text| send(DressMessage::Brought(text.flatten())))
                });
            }
            DressMessage::Brought(text) => self.wear_scheme(text.unwrap_or_default()),
            DressMessage::Save => {
                let chosen = dialog(self.main, |dialog| {
                    dialog
                        .add_filter("JSON", &["json"])
                        .set_file_name("colorscheme.json")
                        .save_file()
                });
                return chosen.and_then(|file| {
                    Task::done(send(DressMessage::SaveTo(file.path().to_owned())))
                });
            }
            DressMessage::SaveTo(path) => {
                let tone = self.tone();
                let name = match &self.dressed.scheme {
                    Some(scheme) if tone == Tone::Own => scheme.name.clone(),
                    _ => String::new(),
                };
                let base = if tone == Tone::Own { Tone::Dark } else { tone };
                let text = scheme::write(&name, base, theme::colors_of(tone));
                return in_background(move || std::fs::write(path, text).is_ok())
                    .map(|done| send(DressMessage::Saved(done)));
            }
            DressMessage::Saved(done) => {
                let (is_done, p) = (done == Some(true), &self.t().prefs);
                let words = if is_done { p.scheme_saved } else { p.scheme_unsaved };
                self.news = Topic::done(is_done).tell(words);
            }
        }
        Task::none()
    }

    fn wear_scheme(&mut self, text: String) {
        let p = &self.t().prefs;
        match scheme::read(&text) {
            Ok(found) => {
                self.news = if scheme::is_readable(&found.colors) {
                    None
                } else {
                    Topic::Trouble.tell(p.scheme_hard)
                };
                self.settings.interface.scheme = text;
                OWN.clone_into(&mut self.settings.interface.palette);
                self.persist();
            }
            Err(Wrong::NotJson) => self.news = Topic::Trouble.tell(p.scheme_not),
            Err(Wrong::Key(name)) => {
                let name = crate::ui::widgets::shorten(&name, 30);
                self.news = Topic::Trouble.tell((p.scheme_key)(&name));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::app;
    use super::*;
    use nekoyobu_storage::ThemeChoice;

    #[test]
    fn colors_come_from_a_flavor_or_a_file_and_the_theme_brings_ours_back() {
        let mut app = app("Ana");
        let say = |app: &mut App, message| _ = app.handle(message);
        say(&mut app, send(DressMessage::Palette("mocha")));
        assert_eq!(app.tone(), Tone::Mocha);
        // Um arquivo errado não muda nada, e diz onde está o erro.
        let brought = |text: &str| send(DressMessage::Brought(Some(text.into())));
        say(&mut app, brought(r##"{"colors":{"accent":"rosa"}}"##));
        assert!(app.news.take().unwrap().0.contains("accent") && app.tone() == Tone::Mocha);
        say(&mut app, brought(r##"{"name":"Meu","colors":{"accent":"#12ab9f"}}"##));
        assert_eq!((app.tone(), app.news.is_none()), (Tone::Own, true));
        assert_eq!(app.dressed.scheme.as_ref().unwrap().name, "Meu");
        say(&mut app, Message::Theme(ThemeChoice::Oled));
        assert_eq!(app.tone(), Tone::Oled);
        // O arquivo continua ali, para voltar a ele.
        say(&mut app, send(DressMessage::Palette(OWN)));
        assert_eq!(app.tone(), Tone::Own);
        app.settings.interface.scheme.clear();
        app.follow_dress();
        assert!(app.palette().is_none(), "sem as cores, vale o tema");
    }
}
