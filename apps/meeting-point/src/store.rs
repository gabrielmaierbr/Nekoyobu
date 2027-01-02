//! O que precisa continuar aqui se o servidor reiniciar: os pedidos de amizade à espera e as cópias de perfis.
//! Tudo chega cifrado, e nada diz de quem é.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, Result, params};

const MAX_LETTER: usize = 4 * 1024;
const MAX_LETTERS: usize = 32;
const DAY: u64 = 24 * 60 * 60 * 1000;
const KEEP_LETTER: u64 = 30 * DAY;
const KEEP_VAULT: u64 = 365 * DAY;
/// Por quanto tempo um lugar continua do dono, contado da última vez que ele veio.
const KEEP_PIN: u64 = 400 * DAY;

const TABLES: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS facts (name TEXT PRIMARY KEY, value BLOB NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS letters (
    id INTEGER PRIMARY KEY, room TEXT NOT NULL, name TEXT NOT NULL, at INTEGER NOT NULL,
    network INTEGER, data BLOB NOT NULL, UNIQUE (room, name)) STRICT;
CREATE INDEX IF NOT EXISTS letters_at ON letters (at);
CREATE TABLE IF NOT EXISTS vaults (
    place TEXT PRIMARY KEY, owner TEXT NOT NULL, at INTEGER NOT NULL, data BLOB NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS vaults_at ON vaults (at);
CREATE TABLE IF NOT EXISTS pins (
    room TEXT PRIMARY KEY, owner TEXT NOT NULL, at INTEGER NOT NULL) STRICT;
";

pub struct Store(Connection);

/// Um pedido à espera: quem o deixou e o que há nele.
pub type Letter = (String, Vec<u8>);

impl Store {
    /// Sem pasta, tudo fica só na memória.
    pub fn open(folder: Option<&Path>) -> Result<Self> {
        let file = folder.map(|folder| folder.join("encontro.db"));
        let base = file.map_or_else(Connection::open_in_memory, Connection::open)?;
        base.execute_batch(TABLES)?;
        Ok(Self(base))
    }

    /// Um segredo que nasce na primeira vez e não muda.
    pub fn secret(&self, new: [u8; 32]) -> Result<Vec<u8>> {
        self.0.execute("INSERT OR IGNORE INTO facts VALUES ('segredo', ?)", [&new[..]])?;
        self.0.query_row("SELECT value FROM facts WHERE name = 'segredo'", [], |row| row.get(0))
    }

    /// Os pedidos desta porta, do mais antigo ao mais novo.
    pub fn letters(&self, room: &str, now: u64) -> Result<Vec<Letter>> {
        let query = "SELECT name, data FROM letters WHERE room = ? AND at > ? ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let oldest = now.saturating_sub(KEEP_LETTER);
        query.query_map(params![room, oldest], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Guarda, troca ou, sem conteúdo, apaga o pedido deste remetente. Falso se não coube.
    pub fn write(
        &self,
        (room, name): (&str, &str),
        data: &[u8],
        network: Option<u16>,
        now: u64,
    ) -> Result<bool> {
        if data.len() > MAX_LETTER {
            return Ok(false);
        }
        let old = self
            .0
            .prepare_cached("DELETE FROM letters WHERE room = ? AND name = ?")?
            .execute([room, name])?;
        if data.is_empty() {
            return Ok(true);
        }
        if old == 0 && !self.make_room(room, network)? {
            return Ok(false);
        }
        let query = "INSERT INTO letters (room, name, at, network, data) VALUES (?, ?, ?, ?, ?)";
        self.0.prepare_cached(query)?.execute(params![room, name, now, network, data])?;
        Ok(true)
    }

    /// Cheio, a rede que ocupa mais lugares cede o mais antigo a quem ocupa menos.
    fn make_room(&self, room: &str, network: Option<u16>) -> Result<bool> {
        let query = "SELECT id, network FROM letters WHERE room = ? ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let all: Vec<(i64, Option<u16>)> = query
            .query_map([room], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_>>()?;
        if all.len() < MAX_LETTERS {
            return Ok(true);
        }
        let count = |of: Option<u16>| {
            if of.is_none() { 0 } else { all.iter().filter(|(_, it)| *it == of).count() }
        };
        let most = all.iter().map(|(_, it)| count(*it)).max().unwrap_or_default();
        if network.is_none() || most <= count(network) + 1 {
            return Ok(false);
        }
        if let Some((oldest, _)) = all.iter().find(|(_, it)| count(*it) == most) {
            self.0.execute("DELETE FROM letters WHERE id = ?", [oldest])?;
        }
        Ok(true)
    }

    /// O anfitrião leu os pedidos cujo nome começa assim.
    pub fn read(&self, room: &str, prefix: &str) -> Result<()> {
        let query = "DELETE FROM letters WHERE room = ? AND substr(name, 1, 8) = ?";
        self.0.prepare_cached(query)?.execute([room, prefix]).map(drop)
    }

    /// De quem é esta porta, mesmo com a pessoa fora.
    pub fn pinned(&self, room: &str) -> Result<Option<String>> {
        let mut query = self.0.prepare_cached("SELECT owner FROM pins WHERE room = ?")?;
        query.query_row([room], |row| row.get(0)).optional()
    }

    pub fn pin(&self, room: &str, owner: &str, now: u64) -> Result<()> {
        // Uma vez por dia basta: cada abertura gravaria à toa.
        let query = "INSERT INTO pins VALUES (?1, ?2, ?3)
            ON CONFLICT DO UPDATE SET owner = ?2, at = ?3 WHERE owner <> ?2 OR at < ?3 - ?4";
        self.0.prepare_cached(query)?.execute(params![room, owner, now, DAY]).map(drop)
    }

    /// O dono de verdade chegou: o lugar passa a ele.
    pub fn hand(&self, place: &str, owner: &str) -> Result<()> {
        self.0.execute("UPDATE vaults SET owner = ? WHERE place = ?", [owner, place]).map(drop)
    }

    /// De quem é a cópia deste lugar.
    pub fn owner(&self, place: &str) -> Result<Option<String>> {
        let mut query = self.0.prepare_cached("SELECT owner FROM vaults WHERE place = ?")?;
        query.query_row([place], |row| row.get(0)).optional()
    }

    pub fn vault(&self, place: &str) -> Result<Option<Vec<u8>>> {
        let mut query = self.0.prepare_cached("SELECT data FROM vaults WHERE place = ?")?;
        query.query_row([place], |row| row.get(0)).optional()
    }

    pub fn keep(&self, place: &str, owner: &str, data: &[u8], now: u64) -> Result<()> {
        if data.is_empty() {
            return self.0.execute("DELETE FROM vaults WHERE place = ?", [place]).map(drop);
        }
        let query = "INSERT INTO vaults VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT DO UPDATE SET at = ?3, data = ?4";
        self.0.prepare_cached(query)?.execute(params![place, owner, now, data]).map(drop)
    }

    /// Esquece o que venceu.
    pub fn sweep(&self, now: u64) -> Result<()> {
        let oldest = |keep| now.saturating_sub(keep);
        self.0.execute("DELETE FROM letters WHERE at <= ?", [oldest(KEEP_LETTER)])?;
        self.0.execute("DELETE FROM pins WHERE at <= ?", [oldest(KEEP_PIN)])?;
        self.0.execute("DELETE FROM vaults WHERE at <= ?", [oldest(KEEP_VAULT)]).map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_waits_survives_a_restart_and_expires() {
        let folder = std::env::temp_dir().join(format!("neko-encontro-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let store = Store::open(Some(&folder)).unwrap();
        let secret = store.secret([1; 32]).unwrap();
        assert!(store.write(("sala", "aaaaaaaa1"), b"oi", Some(7), 10).unwrap());
        store.keep("lugar", "dono", b"perfil", 10).unwrap();
        store.pin("porta", "dono", 10).unwrap();
        drop(store);
        let store = Store::open(Some(&folder)).unwrap();
        assert_eq!(store.secret([2; 32]).unwrap(), secret);
        assert_eq!(store.letters("sala", 20).unwrap(), [("aaaaaaaa1".to_owned(), b"oi".to_vec())]);
        store.sweep(KEEP_LETTER + 11).unwrap();
        assert!(store.letters("sala", 20).unwrap().is_empty());
        assert_eq!(store.vault("lugar").unwrap().unwrap(), b"perfil");
        // A porta continua de quem é, com a pessoa fora e o servidor reiniciado.
        assert_eq!(store.pinned("porta").unwrap().as_deref(), Some("dono"));
        store.pin("porta", "outro", 20).unwrap();
        assert_eq!(store.pinned("porta").unwrap().as_deref(), Some("outro"));
        store.sweep(KEEP_VAULT + 11).unwrap();
        assert!(store.pinned("porta").unwrap().is_some());
        store.sweep(KEEP_PIN + 21).unwrap();
        assert!(store.pinned("porta").unwrap().is_none());
        assert_eq!(store.vault("lugar").unwrap(), None);
        drop(store);
        let _ = std::fs::remove_dir_all(folder);
    }
}
