//! O código de recuperação: a chave que assina a lista dos computadores fica trancada por ele.
//!
//! Toda conta tem a lista. Sem ela, quem copiasse a conta poderia fazer a primeira, e ficar com tudo.
//! Trancada, nem quem levar a pasta inteira consegue mudar quem pode usar a conta.

use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use iced::{Task, clipboard};
use nekoyobu_hub::Phase;
use nekoyobu_network::{PublicKey, pack, unpack};
use nekoyobu_storage::Links;

use super::alerts::Topic;
use super::{App, Message, Stage, TERMS};

/// Quanto se espera, já ligado a alguém, por uma lista que outro computador meu possa ter feito.
const WAIT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone)]
pub enum RecoveryMessage {
    /// Mostra um código novo.
    Show,
    Copy,
    /// Está salvo: a chave passa a precisar dele.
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
    pub copied: Option<Instant>,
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
            Some(Recovery { code, locked, copied: None })
        });
    }

    pub(super) fn recovery(&mut self, message: RecoveryMessage) -> Task<Message> {
        match message {
            RecoveryMessage::Show => self.show_code(),
            RecoveryMessage::Copy => {
                if let Some(it) = &mut self.recovery {
                    it.copied = Some(Instant::now());
                    return clipboard::write(it.code.clone());
                }
            }
            RecoveryMessage::Keep => {
                let Some(it) = self.recovery.take() else { return Task::none() };
                let links = self.computers.links.clone();
                let links =
                    links.map(|links| Links { keeper: None, locked: Some(it.locked), ..links });
                let is_done = links.is_some() && self.set_links(links);
                let t = &self.t().settings;
                let words = if is_done { t.code_kept } else { t.carry_failed };
                self.news = Topic::done(is_done).tell(words);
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
