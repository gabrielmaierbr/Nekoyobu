//! O código de recuperação: a chave que assina a lista dos computadores fica trancada por ele.
//!
//! Toda conta tem a lista. Sem ela, quem copiasse a conta poderia fazer a primeira, e ficar com tudo.
//! Trancada, nem quem levar a pasta inteira consegue mudar quem pode usar a conta.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use iced::{Task, clipboard};
use nekoyobu_hub::Phase;
use nekoyobu_network::{Pair, PublicKey, pack, unpack};
use nekoyobu_storage::Links;

use super::alerts::Topic;
use super::{App, Message, Stage, TERMS, dialog, in_background};
use crate::ui::recovery::REPEAT;

/// Quanto se espera, já ligado a alguém, por uma lista que outro computador meu possa ter feito.
const WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum RecoveryMessage {
    /// Mostra um código novo.
    Show,
    /// Perdi o meu: outro, que passa a valer depois da espera. Ou desisto dele, ou digo que fui eu.
    Lost,
    Refuse,
    Trust,
    Copy,
    /// Em um arquivo de texto, ou no e-mail da própria pessoa: nada passa por nós.
    ToFile,
    Filed(bool),
    ToMail,
    /// Diz que salvou, e volta a ver.
    Check(bool),
    Repeat(String),
    /// Digitou o mesmo: a chave passa a precisar dele.
    Keep,
    Later,
    /// Pergunta antes de tirar um computador, ou todos os outros. `None` desiste.
    Ask(Option<Out>),
    Typed(String),
    Remove,
}

/// Quem sai da conta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Out {
    One(PublicKey),
    /// Todos, menos este.
    Others,
}

/// O código à mostra, ainda sem valer.
#[derive(Debug, Clone)]
pub struct Recovery {
    pub code: String,
    /// A chave fechada por ele.
    locked: String,
    /// É de uma guardiã nova, que espera para valer: o segredo dela.
    fresh: Option<String>,
    pub copied: Option<Instant>,
    /// O que a pessoa digita para mostrar que o tem. Um clique errado não pode bastar: depois de valer,
    /// ele não volta.
    pub repeated: Option<String>,
    pub is_wrong: bool,
}

impl Recovery {
    #[cfg(test)]
    pub fn sample(code: &str) -> Self {
        let (code, locked) = (code.to_owned(), String::new());
        Self { code, locked, fresh: None, copied: None, repeated: None, is_wrong: false }
    }
}

/// A pergunta aberta.
#[derive(Debug, Clone)]
pub struct Asking {
    pub out: Out,
    pub typed: String,
    pub is_wrong: bool,
}

/// Fecha a chave com um código novo. A chave vai e volta em hexadecimal.
fn lock(keeper: &str) -> Option<(String, String)> {
    let (sealed, code) = pack(keeper.as_bytes()).ok()?;
    Some((STANDARD.encode(sealed), code))
}

/// A chave, com o código certo. A que nunca foi trancada não precisa dele.
pub fn unlock(links: &Links, code: &str) -> Option<String> {
    links.keeper.clone().or_else(|| {
        let sealed = STANDARD.decode(links.locked.as_ref()?).ok()?;
        String::from_utf8(unpack(&sealed, code)?).ok()
    })
}

impl App {
    /// Uma conta sem lista ganha a dela. Quem já tem amigos ou servidores espera um pouco: se outro
    /// computador fez uma antes, é dela que eles falam, e este não inventa outra.
    pub(super) fn follow_list(&mut self) {
        let can = self.computers.links.is_none() && self.gate.is_none() && self.has_begun();
        if can && !self.computers.is_out() {
            let is_alone = self.settings.friends.is_empty() && self.settings.servers.is_empty();
            let is_heard = self.circle.lives.values().any(|live| live.peer.is_some())
                || self.hubs.lives.iter().any(|live| live.state.phase == Phase::Open);
            if is_alone || (is_heard && self.entered.elapsed() > WAIT) {
                let here = self.t().settings.link_here;
                let links = self.seed.and_then(|seed| self.computers.first(seed, here));
                if links.is_some() {
                    self.set_links(links);
                }
            }
        }
        // Só com a tela inicial livre, e uma vez a cada vez que se entra.
        let is_free = matches!(self.stage, Stage::Home) && self.tab.is_none() && !self.has_dialog();
        if !self.code_offered && is_free && self.focused && can_offer(&self.computers.links) {
            self.code_offered = true;
            self.show_code();
        }
        let has_code = self.computers.links.as_ref().is_some_and(|it| it.locked.is_some());
        let is_off = self.vault_state() == super::vault::VaultState::Off;
        if has_code && is_off && is_free && self.focused && !self.settings.interface.vault_told {
            self.settings.interface.vault_told = true;
            self.invites_vault = true;
            self.persist();
        }
    }

    /// Já aceitou os termos e disse o nome, e já passou da apresentação.
    fn has_begun(&self) -> bool {
        let it = &self.settings.interface;
        it.terms >= TERMS && !it.nickname.trim().is_empty() && self.guide.is_none()
    }

    fn show_code(&mut self) {
        let keeper = self.computers.links.as_ref().and_then(|links| links.keeper.clone());
        self.recovery = keeper.and_then(|keeper| {
            let (locked, code) = lock(&keeper)?;
            Some(Recovery {
                code,
                locked,
                fresh: None,
                copied: None,
                repeated: None,
                is_wrong: false,
            })
        });
    }

    pub(super) fn recovery(&mut self, message: RecoveryMessage) -> Task<Message> {
        match message {
            RecoveryMessage::Show => self.show_code(),
            RecoveryMessage::Lost => {
                let keeper = Pair::random().map(|it| PublicKey(it.seed()).to_string());
                self.recovery = keeper.and_then(|keeper| {
                    let (locked, code) = lock(&keeper)?;
                    let fresh = Some(keeper);
                    let (copied, repeated) = (None, None);
                    Some(Recovery { code, locked, fresh, copied, repeated, is_wrong: false })
                });
            }
            RecoveryMessage::Refuse => self.refuse_keeper(),
            RecoveryMessage::Trust => self.trust_keeper(),
            RecoveryMessage::Copy => {
                if let Some(it) = &mut self.recovery {
                    it.copied = Some(Instant::now());
                    return clipboard::write(it.code.clone());
                }
            }
            RecoveryMessage::Keep => {
                let Some(it) = &mut self.recovery else { return Task::none() };
                let sealed = Links { locked: Some(it.locked.clone()), ..Links::default() };
                let has_it = it.repeated.as_ref().is_some_and(|it| unlock(&sealed, it).is_some());
                if !has_it {
                    it.is_wrong = true;
                    return Task::none();
                }
                let Some(it) = self.recovery.take() else { return Task::none() };
                if let Some(keeper) = it.fresh {
                    let is_done = self.ask_keeper(&keeper, it.locked);
                    if is_done && let Some(links) = self.computers.links.clone() {
                        // A cópia do perfil já é feita com o novo: ele a abre desde agora.
                        self.set_links(Some(Self::vault_links(links, &it.code)));
                        self.renew_vault();
                    }
                    let t = self.t();
                    let words = if is_done { t.vault.waits } else { t.settings.carry_failed };
                    self.news = Topic::done(is_done).tell(words);
                    return Task::none();
                }
                let links = self.computers.links.clone();
                let links = links.map(|links| {
                    let links = Links { keeper: None, locked: Some(it.locked), ..links };
                    Self::vault_links(links, &it.code)
                });
                let is_done = links.is_some() && self.set_links(links);
                self.renew_vault();
                let t = &self.t().settings;
                let words = if is_done { t.code_kept } else { t.carry_failed };
                self.news = Topic::done(is_done).tell(words);
            }
            RecoveryMessage::Check(on) => {
                if let Some(it) = &mut self.recovery {
                    (it.repeated, it.is_wrong) = (on.then(String::new), false);
                    if on {
                        return iced::widget::operation::focus(REPEAT);
                    }
                }
            }
            RecoveryMessage::Repeat(typed) => {
                if let Some(it) = &mut self.recovery {
                    (it.repeated, it.is_wrong) = (Some(typed), false);
                }
            }
            RecoveryMessage::ToFile => return self.code_to_file(),
            RecoveryMessage::Filed(is_done) => {
                let t = &self.t().settings;
                let words = if is_done { t.code_filed } else { t.carry_failed };
                self.news = Topic::done(is_done).tell(words);
            }
            RecoveryMessage::ToMail => {
                if let Some(it) = &self.recovery {
                    let title = self.code_title();
                    nekoyobu_window::write_mail(&title, &format!("{title}: {}", it.code));
                }
            }
            RecoveryMessage::Later => self.recovery = None,
            RecoveryMessage::Ask(out) => {
                self.unlinking =
                    out.map(|out| Asking { out, typed: String::new(), is_wrong: false });
            }
            RecoveryMessage::Typed(typed) => {
                if let Some(it) = &mut self.unlinking {
                    (it.typed, it.is_wrong) = (typed, false);
                }
            }
            RecoveryMessage::Remove => self.remove_computers(),
        }
        Task::none()
    }

    fn code_title(&self) -> String {
        format!("{} · {}", brand::NOW.name, self.t().settings.recovery)
    }

    fn code_to_file(&self) -> Task<Message> {
        let Some(it) = &self.recovery else { return Task::none() };
        let content = format!("{}: {}\r\n", self.code_title(), it.code);
        let name = format!("{}.txt", self.t().settings.code_file_name);
        let chosen = dialog(self.main, move |dialog| {
            dialog.set_file_name(&name).add_filter("TXT", &["txt"]).save_file()
        });
        chosen.and_then(move |chosen| {
            let (path, content) = (chosen.path().to_owned(), content.clone());
            in_background(move || std::fs::write(path, content).is_ok())
                .map(|done| Message::Recovery(RecoveryMessage::Filed(done == Some(true))))
        })
    }

    fn remove_computers(&mut self) {
        let Some(asking) = &mut self.unlinking else { return };
        if !self.computers.opens(&asking.typed) {
            asking.is_wrong = true;
            return;
        }
        let (out, code) = (asking.out, std::mem::take(&mut asking.typed));
        self.unlinking = None;
        let here = self.t().settings.link_here;
        let links = self.seed.and_then(|seed| match out {
            Out::One(key) => self.computers.without(seed, key, &code),
            Out::Others => self.computers.alone(seed, here, &code),
        });
        let is_done = links.is_some_and(|links| self.set_links(Some(links)));
        let t = &self.t().settings;
        let words = match (is_done, out) {
            (false, _) => t.carry_failed,
            (true, Out::One(_)) => t.unlink_done,
            (true, Out::Others) => t.others_done,
        };
        self.news = Topic::done(is_done).tell(words);
    }

    /// Acabou de voltar dizendo que não foi ele quem entrou no outro computador.
    pub(super) fn follow_suspicion(&mut self) {
        if !std::mem::take(&mut self.suspects) {
            return;
        }
        if self.computers.shown.is_main && self.computers.links.is_some() {
            self.unlinking =
                Some(Asking { out: Out::Others, typed: String::new(), is_wrong: false });
        } else {
            self.news = Topic::Trouble.tell(self.t().settings.only_main);
        }
    }
}

const fn can_offer(links: &Option<Links>) -> bool {
    matches!(links, Some(Links { keeper: Some(_), .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Um clique errado não perde o código: só vale depois de a pessoa mostrar que o tem.
    #[test]
    fn the_code_only_counts_after_being_repeated() {
        let mut app = super::super::tests::app("Ana");
        let folder = std::env::temp_dir().join(format!("turma-codigo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        app.store = Some(nekoyobu_storage::Store::at(&folder));
        let (identity, seed) = super::super::identity(app.store.as_ref()).unwrap();
        (app.identity, app.seed) = (Some(std::sync::Arc::new(identity)), Some(seed));
        let links = app.computers.first(seed, "aqui");
        assert!(app.set_links(links));
        app.show_code();
        let code = app.recovery.as_ref().unwrap().code.clone();
        let say = |app: &mut App, message| drop(app.recovery(message));
        let is_open = |app: &App| can_offer(&app.computers.links);
        say(&mut app, RecoveryMessage::Keep);
        assert!(app.recovery.as_ref().unwrap().is_wrong && is_open(&app));
        say(&mut app, RecoveryMessage::Check(true));
        say(&mut app, RecoveryMessage::Repeat("AAAA-AAAA-AAAA-AAAA".into()));
        say(&mut app, RecoveryMessage::Keep);
        assert!(app.recovery.as_ref().unwrap().is_wrong && is_open(&app));
        // Volta, vê o mesmo código, e agora copia direito.
        say(&mut app, RecoveryMessage::Check(false));
        assert_eq!(app.recovery.as_ref().unwrap().code, code);
        say(&mut app, RecoveryMessage::Check(true));
        say(&mut app, RecoveryMessage::Repeat(code.to_lowercase()));
        say(&mut app, RecoveryMessage::Keep);
        assert!(app.recovery.is_none() && !is_open(&app) && app.computers.opens(&code));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn only_the_code_opens_the_keeper() {
        let keeper = "ab".repeat(32);
        let (locked, code) = lock(&keeper).unwrap();
        let links = Links { locked: Some(locked), ..Links::default() };
        assert_eq!(unlock(&links, &code), Some(keeper.clone()));
        // Como se copia de um papel.
        assert_eq!(unlock(&links, &code.to_lowercase()), Some(keeper.clone()));
        assert_eq!(unlock(&links, "AAAA-AAAA-AAAA-AAAA"), None);
        let open = Links { keeper: Some(keeper.clone()), ..Links::default() };
        assert_eq!(unlock(&open, ""), Some(keeper));
        assert_eq!(unlock(&Links::default(), &code), None);
    }
}
