//! As conversas com amigos de outros dias, no registro deste aparelho.

use std::collections::HashSet;
use std::io;

use nekoyobu_i18n::Language;
use nekoyobu_network::PublicKey;
use nekoyobu_storage::Record;

use crate::journal::{Entry, Who};

/// Com quem foi esta conversa particular, se eu, `me`, estava nela.
pub fn partner(entry: &Entry, me: PublicKey) -> Option<PublicKey> {
    // Uma mensagem particular dentro de uma sala fica com a sala.
    if Language::ALL.iter().all(|language| language.texts().friends.room != entry.room) {
        return None;
    }
    let key = |who: Option<&Who>| who.and_then(|who| who.key);
    let (who, to) = entry.what.ends()?;
    match (key(Some(who))?, key(to)?) {
        (from, to) if from == me => Some(to),
        (from, to) if to == me => Some(from),
        _ => None,
    }
}

/// Tudo o que há no registro, do mais velho ao mais novo.
pub fn entries(record: &Record) -> impl Iterator<Item = Entry> {
    record.read().into_iter().filter_map(|line| serde_json::from_str(&line).ok())
}

/// Apaga do registro tudo o que eu, `me`, conversei em particular com `key`, com quem estava lá e
/// os endereços. Demora: chame fora da janela.
///
/// # Errors
/// Quando algum arquivo não pôde ser escrito.
pub fn erase(record: &Record, me: PublicKey, key: PublicKey) -> io::Result<()> {
    erase_until(record, me, key, u64::MAX)
}

/// O mesmo, só até esta hora, em milésimos desde 1970.
///
/// # Errors
/// Quando algum arquivo não pôde ser escrito.
pub fn erase_until(record: &Record, me: PublicKey, key: PublicKey, until: u64) -> io::Result<()> {
    let ours = entries(record).filter(|entry| partner(entry, me) == Some(key));
    let calls: HashSet<_> = ours.map(|entry| entry.call).collect();
    record.erase(|line| {
        serde_json::from_str::<Entry>(line)
            .is_ok_and(|entry| entry.at <= until && calls.contains(&entry.call))
    })
}
