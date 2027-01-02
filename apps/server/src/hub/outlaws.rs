//! Quem a equipe do Nekoyobu baniu do programa inteiro não entra em servidor nenhum: quem hospeda não escolhe.
//!
//! O servidor não fala com ninguém de fora. Quem conta são os programas dos membros, e só vale o que tem a assinatura da
//! equipe. O que ele aprende, conta aos outros.

use nekoyobu_hub::{Refusal, Tell};
use nekoyobu_protocol::{Medals, PublicKey, Tidings};

use super::{Answer, Hub, lock, now};
use crate::store::Store;

const KNOWN: &str = "banidos-do-programa";

/// O que já se sabia da última vez. `master`: outra chave mestra, só para as provas.
pub(super) fn known(store: &Store, master: Option<PublicKey>) -> Medals {
    let mut medals = master.map_or_else(Medals::default, Medals::under);
    let all = store.fact(KNOWN).ok().flatten();
    let all: Vec<Tidings> = all.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default();
    for news in all {
        medals.learn(news);
    }
    medals
}

impl Hub {
    /// Banida do programa inteiro. Vale também para quem é da administração, ou dono.
    pub fn is_outlaw(&self, key: PublicKey) -> bool {
        lock(&self.medals).ban_of(key, now() / 1000).is_some()
    }

    pub(super) fn justice_mark(&self) -> String {
        lock(&self.medals).justice_mark()
    }

    /// Conta tudo o que sabe a quem perguntou.
    pub(super) fn tell_justice(&self, reply: &mut dyn FnMut(Tell)) {
        for news in lock(&self.medals).justice() {
            reply(Tell::Justice(Box::new(news)));
        }
    }

    /// Alguém contou. O que não tem a assinatura certa não muda nada.
    pub(super) fn hear_justice(&self, news: Tidings) -> Answer {
        let all = {
            let mut medals = lock(&self.medals);
            if !medals.learn(news) {
                return Ok(());
            }
            medals.forget_old(now() / 1000);
            medals.justice()
        };
        if let Ok(all) = serde_json::to_string(&all) {
            lock(&self.store).set_fact(KNOWN, &all).map_err(super::broken)?;
        }
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        for key in inside.into_iter().filter(|key| self.is_outlaw(*key)) {
            self.tell(&Tell::Refused(Refusal::Banned), |it| it == key);
            self.reseat(key);
            // Quem está fora não pode continuar com as senhas dos canais de voz.
            if let Some(switch) = &self.switch {
                lock(switch).dismiss_all(key);
            }
            self.renew_voices();
            self.show_members();
            self.show_voices(|_| true);
        }
        // Com o resumo novo, os programas que não sabem perguntam.
        self.show_rules(|_| true);
        Ok(())
    }
}
