//! O que há por ler, para o Android avisar com o app fechado. É sempre a lista inteira: o que sai dela já
//! foi lido, aqui ou em outro dispositivo.

use std::collections::BTreeMap;

use nekoyobu_core::journal::seconds;
use nekoyobu_storage::SavedServer;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
    /// Uma conversa com um amigo.
    Friend,
    /// Alguém quer ser meu amigo.
    Wants,
    /// Um canal de um servidor.
    Hub,
    /// Um canal em que me marcaram ou me responderam.
    Mention,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Alert {
    /// A conversa: uma nova mensagem nela troca o aviso, em vez de fazer outro.
    pub place: String,
    pub about: About,
    pub title: String,
    pub text: String,
    pub face: Option<String>,
    pub count: u32,
    /// Muda a cada mensagem nova.
    pub stamp: u64,
    /// O amigo.
    pub code: String,
    /// O servidor, pelo lugar na lista, e o canal.
    pub hub: Option<usize>,
    pub channel: Option<i64>,
}

/// O silêncio que alguém escolheu ainda vale.
pub fn lasts(until: Option<&u64>) -> bool {
    until.is_some_and(|until| *until > seconds())
}

pub fn is_hushed(saved: &SavedServer, channel: &str) -> bool {
    lasts(saved.quiet.get(SavedServer::WHOLE)) || lasts(saved.quiet.get(channel))
}

/// Quem silenciei, amigo ou não.
pub fn is_quiet(quiet: &BTreeMap<String, u64>, key: &str) -> bool {
    lasts(quiet.get(key))
}
