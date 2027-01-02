//! O banco de dados: gente, canais, mensagens e a lista dos arquivos.

use std::collections::HashMap;
use std::path::Path;

use nekoyobu_hub::{
    Access, Attached, Brief, Category, Channel, Deed, Edit, Face, Grade, Invitation, Letter,
    Likeness, LinkPreview, Member, Mode, Named, Penalty, Poll, Post, Reaction, Record, Reply,
    Report, Rest, Result, Role, Said, Scene, Sentence, Shout, Sieve, Sign, Smalls, Sort, Sound,
    Tally, VoiceChannel, line_up,
};
use nekoyobu_protocol::{Approach, PublicKey, Roster};
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::rights::Door;

const DAY: u64 = 24 * 3600 * 1000;
/// Salas de fora que passam por aqui, e por quantos dias sem ninguém as abrir.
const MOST_LENT: u32 = 20;
const LENT_DAYS: u64 = 90;
/// Quantas mensagens por página.
pub const PAGE: usize = 50;

/// Uma cópia inteira do banco, mesmo com o servidor escrevendo nele.
pub fn copy(from: &Path, to: &Path) -> nekoyobu_hub::Result<()> {
    if !from.exists() || to.exists() {
        return Err("não há o que copiar, ou já há um servidor ali".into());
    }
    let to = to.to_str().ok_or("a pasta tem letras que o banco não aceita")?;
    Connection::open(from)?.execute("VACUUM INTO ?1", [to])?;
    Ok(())
}

const TABLES: &str = "
PRAGMA journal_mode = WAL;
PRAGMA synchronous = FULL;
PRAGMA foreign_keys = ON;
CREATE TABLE IF NOT EXISTS facts (name TEXT PRIMARY KEY, value TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS members (
    key TEXT PRIMARY KEY, name TEXT NOT NULL, role INTEGER NOT NULL, state INTEGER NOT NULL,
    since INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS channels (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, keep_days INTEGER) STRICT;
CREATE TABLE IF NOT EXISTS messages (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    channel INTEGER NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    author TEXT NOT NULL, name TEXT NOT NULL, at INTEGER NOT NULL, arrived INTEGER NOT NULL,
    text TEXT NOT NULL, signature TEXT NOT NULL, UNIQUE (author, signature)) STRICT;
CREATE INDEX IF NOT EXISTS by_channel ON messages (channel, id);
CREATE TABLE IF NOT EXISTS files (
    sha256 TEXT PRIMARY KEY, size INTEGER NOT NULL, arrived INTEGER NOT NULL) STRICT;
-- Quem trouxe cada arquivo, para a conta do espaço de cada um.
CREATE TABLE IF NOT EXISTS brought (
    sha256 TEXT PRIMARY KEY REFERENCES files (sha256) ON DELETE CASCADE, key TEXT NOT NULL) STRICT;
CREATE INDEX IF NOT EXISTS by_bringer ON brought (key);
CREATE TABLE IF NOT EXISTS attached (
    message INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    position INTEGER NOT NULL, sha256 TEXT NOT NULL REFERENCES files (sha256),
    name TEXT NOT NULL, PRIMARY KEY (message, position)) STRICT;
CREATE INDEX IF NOT EXISTS by_file ON attached (sha256);
CREATE TABLE IF NOT EXISTS smalls (
    message INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    position INTEGER NOT NULL, sha256 TEXT NOT NULL REFERENCES files (sha256),
    signature TEXT NOT NULL, PRIMARY KEY (message, position)) STRICT;
CREATE INDEX IF NOT EXISTS by_small ON smalls (sha256);
CREATE TABLE IF NOT EXISTS previews (
    message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    link TEXT NOT NULL, title TEXT NOT NULL, picture TEXT REFERENCES files (sha256),
    signature TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS edits (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    message INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    at INTEGER NOT NULL, text TEXT NOT NULL, signature TEXT NOT NULL,
    UNIQUE (message, signature)) STRICT;
CREATE TABLE IF NOT EXISTS grades (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, color INTEGER NOT NULL,
    powers TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS granted (
    key TEXT NOT NULL REFERENCES members (key) ON DELETE CASCADE,
    grade INTEGER NOT NULL REFERENCES grades (id) ON DELETE CASCADE,
    PRIMARY KEY (key, grade)) STRICT;
CREATE TABLE IF NOT EXISTS access (
    kind INTEGER NOT NULL, channel INTEGER NOT NULL, rule TEXT NOT NULL,
    PRIMARY KEY (kind, channel)) STRICT;
CREATE TABLE IF NOT EXISTS voices (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, secret TEXT NOT NULL,
    pass TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS hosted (
    voice INTEGER PRIMARY KEY, key TEXT NOT NULL, last INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS briefs (
    id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, key TEXT NOT NULL,
    name TEXT NOT NULL, text TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS talks (
    voice INTEGER PRIMARY KEY, channel INTEGER NOT NULL REFERENCES channels (id)) STRICT;
CREATE TABLE IF NOT EXISTS hushed (
    key TEXT NOT NULL, voice INTEGER NOT NULL, PRIMARY KEY (key, voice)) STRICT;
CREATE TABLE IF NOT EXISTS faces (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE,
    still TEXT NOT NULL REFERENCES files (sha256), motion TEXT REFERENCES files (sha256)) STRICT;
CREATE TABLE IF NOT EXISTS banners (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE,
    still TEXT NOT NULL REFERENCES files (sha256), motion TEXT REFERENCES files (sha256)) STRICT;
CREATE TABLE IF NOT EXISTS effects (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE,
    still TEXT NOT NULL REFERENCES files (sha256), motion TEXT REFERENCES files (sha256)) STRICT;
CREATE TABLE IF NOT EXISTS bots (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS locks (
    kind INTEGER NOT NULL, channel INTEGER NOT NULL, salt BLOB NOT NULL, hash BLOB NOT NULL,
    PRIMARY KEY (kind, channel)) STRICT;
CREATE TABLE IF NOT EXISTS opened (
    kind INTEGER NOT NULL, channel INTEGER NOT NULL,
    key TEXT NOT NULL REFERENCES members (key) ON DELETE CASCADE,
    PRIMARY KEY (kind, channel, key)) STRICT;
CREATE TABLE IF NOT EXISTS circles (
    kind INTEGER NOT NULL, channel INTEGER NOT NULL, people TEXT NOT NULL,
    PRIMARY KEY (kind, channel)) STRICT;
CREATE TABLE IF NOT EXISTS proposals (
    id INTEGER PRIMARY KEY AUTOINCREMENT, kind INTEGER NOT NULL, channel INTEGER NOT NULL,
    by TEXT NOT NULL, people TEXT NOT NULL, agreed TEXT NOT NULL, UNIQUE (kind, channel)) STRICT;
CREATE TABLE IF NOT EXISTS likenesses (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE,
    at INTEGER NOT NULL, sealed TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS reads (
    key TEXT NOT NULL REFERENCES members (key) ON DELETE CASCADE,
    channel INTEGER NOT NULL REFERENCES channels (id) ON DELETE CASCADE,
    last INTEGER NOT NULL, PRIMARY KEY (key, channel)) STRICT;
CREATE TABLE IF NOT EXISTS heard (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE,
    last INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS signs (
    kind INTEGER NOT NULL, target INTEGER NOT NULL,
    still TEXT NOT NULL REFERENCES files (sha256), motion TEXT REFERENCES files (sha256),
    PRIMARY KEY (kind, target)) STRICT;
CREATE TABLE IF NOT EXISTS modes (
    channel INTEGER PRIMARY KEY REFERENCES channels (id) ON DELETE CASCADE, mode TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS reactions (
    message INTEGER NOT NULL REFERENCES messages (id) ON DELETE CASCADE,
    emoji TEXT NOT NULL, key TEXT NOT NULL, PRIMARY KEY (message, emoji, key)) STRICT;
CREATE TABLE IF NOT EXISTS slow (
    channel INTEGER PRIMARY KEY REFERENCES channels (id) ON DELETE CASCADE,
    seconds INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS log (
    id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, key TEXT NOT NULL,
    name TEXT NOT NULL, deed TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS lent (
    id INTEGER PRIMARY KEY AUTOINCREMENT, pass TEXT NOT NULL UNIQUE, last INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS guards (
    key TEXT PRIMARY KEY, secret TEXT NOT NULL, last INTEGER NOT NULL, spare TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS devices (
    key TEXT NOT NULL, device TEXT NOT NULL, since INTEGER NOT NULL,
    PRIMARY KEY (key, device)) STRICT;
CREATE TABLE IF NOT EXISTS replies (
    message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    target INTEGER NOT NULL, of TEXT NOT NULL, signature TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS polls (
    message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    poll TEXT NOT NULL, closed INTEGER NOT NULL DEFAULT 0) STRICT;
CREATE TABLE IF NOT EXISTS votes (
    message INTEGER NOT NULL REFERENCES polls (message) ON DELETE CASCADE,
    key TEXT NOT NULL, options TEXT NOT NULL, PRIMARY KEY (message, key)) STRICT;
CREATE TABLE IF NOT EXISTS pins (
    message INTEGER PRIMARY KEY REFERENCES messages (id) ON DELETE CASCADE,
    at INTEGER NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS sounds (
    id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL,
    sha256 TEXT NOT NULL REFERENCES files (sha256)) STRICT;
CREATE TABLE IF NOT EXISTS reports (
    id INTEGER PRIMARY KEY AUTOINCREMENT, at INTEGER NOT NULL, by TEXT NOT NULL,
    about TEXT NOT NULL, report TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS cases (
    id INTEGER PRIMARY KEY, channel INTEGER NOT NULL, until INTEGER NOT NULL,
    is_whole INTEGER NOT NULL DEFAULT 0, scene TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS made (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS nicks (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE, name TEXT, color INTEGER) STRICT;
CREATE TABLE IF NOT EXISTS invites (
    code TEXT PRIMARY KEY, by TEXT NOT NULL, name TEXT NOT NULL, until INTEGER, left INTEGER,
    grade INTEGER REFERENCES grades (id) ON DELETE CASCADE) STRICT;
CREATE TABLE IF NOT EXISTS letters (
    id INTEGER PRIMARY KEY, mark TEXT NOT NULL UNIQUE, at INTEGER NOT NULL,
    author TEXT NOT NULL REFERENCES members (key) ON DELETE CASCADE,
    whose TEXT NOT NULL REFERENCES members (key) ON DELETE CASCADE, sealed TEXT) STRICT;
CREATE TABLE IF NOT EXISTS sentences (
    key TEXT NOT NULL, kind TEXT NOT NULL, until INTEGER, reason TEXT NOT NULL, by TEXT NOT NULL,
    seen INTEGER NOT NULL, PRIMARY KEY (key, kind)) STRICT;
CREATE TABLE IF NOT EXISTS agreed (
    key TEXT PRIMARY KEY REFERENCES members (key) ON DELETE CASCADE, hash TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS cards (key TEXT PRIMARY KEY, card TEXT NOT NULL) STRICT;
CREATE TABLE IF NOT EXISTS rosters (key TEXT PRIMARY KEY, roster TEXT NOT NULL) STRICT;
CREATE VIRTUAL TABLE IF NOT EXISTS words USING fts5 (
    text, content = '', contentless_delete = 1, tokenize = 'unicode61 remove_diacritics 2');
CREATE TRIGGER IF NOT EXISTS learn AFTER INSERT ON messages BEGIN
    INSERT INTO words (rowid, text) VALUES (new.id, new.text); END;
CREATE TRIGGER IF NOT EXISTS unlearn AFTER DELETE ON messages BEGIN
    DELETE FROM words WHERE rowid = old.id; END;
CREATE TRIGGER IF NOT EXISTS relearn AFTER INSERT ON edits BEGIN
    DELETE FROM words WHERE rowid = new.message;
    INSERT INTO words (rowid, text) VALUES (new.message, new.text); END;
";

const IMAGE: &str = "imagem";
/// A ordem dos canais, em uma lista de números. Os que não estão nela vêm depois, por idade.
const ORDERS: [&str; 2] = ["ordem-texto", "ordem-voz"];
const MOVING_IMAGE: &str = "imagem-animada";
const CATEGORIES: &str = "categorias";
/// As chaves dos bots apagados.
const RETIRED: &str = "bots-apagados";
/// A ordem de todos os canais. As de cada tipo continuam gravadas, para um servidor mais antigo.
const ROOMS: &str = "ordem";
const APART: &str = "cargos-separados";
const REST: &str = "ausentes";
const SHOUT: &str = "megafone";

/// Quem lê: esta pessoa, com as mensagens que só ela vê, ou alguém que vê todas.
#[derive(Debug, Clone, Copy)]
pub struct Eyes {
    pub key: PublicKey,
    pub all: bool,
}

impl Eyes {
    pub fn see(self, whose: Option<PublicKey>) -> bool {
        self.all || whose.is_none_or(|whose| whose == self.key)
    }
}

/// Uma mensagem que saiu: o número, o canal e quem mais a via, se não eram todos.
pub type Gone = (i64, i64, Option<PublicKey>);

fn place_in(order: &[i64], id: i64) -> usize {
    order.iter().position(|it| *it == id).unwrap_or(order.len())
}

/// Quem está em silêncio, e até quando.
const MUTED: &str = "SELECT key, coalesce(until, 9223372036854775807) FROM sentences \
    WHERE kind = 'mute' AND (until IS NULL OR until > unixepoch() * 1000)";

const fn kind_of(penalty: Penalty) -> &'static str {
    match penalty {
        Penalty::Warn => "warn",
        Penalty::Mute => "mute",
        Penalty::Kick => "kick",
        Penalty::Ban => "ban",
    }
}

/// `None` para um que não dá mais para ler.
fn read_record(row: &rusqlite::Row<'_>) -> Answer<Option<Record>> {
    let (at, key): (i64, String) = (row.get(1)?, row.get(2)?);
    let by = key.parse().ok().zip(Some(row.get(3)?));
    let deed = serde_json::from_str(&row.get::<_, String>(4)?).unwrap_or(Deed::Unknown);
    let by = by.map(|(key, name)| Named { key, name });
    let id = row.get(0)?;
    Ok(by.map(|by| Record { id, at: at.unsigned_abs(), by, deed }))
}

fn read_sentence(row: &rusqlite::Row<'_>) -> Answer<Option<(Sentence, bool)>> {
    let kind: String = row.get(0)?;
    let penalty = Penalty::ALL.into_iter().find(|it| kind_of(*it) == kind);
    let until = row.get::<_, Option<i64>>(1)?.map(i64::unsigned_abs);
    let (reason, by, seen) = (row.get(2)?, row.get(3)?, row.get(4)?);
    Ok(penalty.map(|penalty| (Sentence { penalty, until, reason, by }, seen)))
}

/// De que lista é um canal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Text = 0,
    Voice = 1,
}

/// Em que pé está uma pessoa com o servidor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    Waiting,
    In(Role),
    Banned,
}

const fn role_number(role: Role) -> i64 {
    match role {
        Role::Member => 0,
        Role::Admin => 1,
        Role::Owner => 2,
    }
}

const fn role_of(number: i64) -> Role {
    match number {
        1 => Role::Admin,
        2 => Role::Owner,
        _ => Role::Member,
    }
}

/// O SQLite só tem inteiros com sinal.
fn signed(number: u64) -> i64 {
    i64::try_from(number).unwrap_or(i64::MAX)
}

/// O sal e o resumo de um PIN.
pub type Lock = (Vec<u8>, Vec<u8>);

/// Um pedido para separar um canal, à espera da administração.
#[derive(Debug, Clone)]
pub struct CircleWish {
    pub id: i64,
    pub room: (Kind, i64),
    pub by: PublicKey,
    pub people: Vec<PublicKey>,
    pub agreed: Vec<PublicKey>,
}

fn read_keys(text: &str) -> Vec<PublicKey> {
    text.split(' ').filter_map(|key| key.parse().ok()).collect()
}

fn write_keys(keys: &[PublicKey]) -> String {
    keys.iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
}

pub struct Store(Connection);

type Answer<T> = rusqlite::Result<T>;

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        let store = Self(Connection::open(path)?);
        store.0.execute_batch(TABLES)?;
        // Um banco de antes da 0.18.0 ainda não sabe de mensagens que só alguns veem.
        let query = "SELECT 1 FROM pragma_table_info('messages') WHERE name = 'whose'";
        if !store.0.prepare(query)?.exists([])? {
            store.0.execute_batch("ALTER TABLE messages ADD COLUMN whose TEXT")?;
        }
        store.remember_bringers()?;
        Ok(store)
    }

    pub fn fact(&self, name: &str) -> Answer<Option<String>> {
        let query = "SELECT value FROM facts WHERE name = ?";
        self.0.query_row(query, [name], |row| row.get(0)).optional()
    }

    pub fn set_fact(&self, name: &str, value: &str) -> Answer<()> {
        let query =
            "INSERT INTO facts VALUES (?, ?) ON CONFLICT DO UPDATE SET value = excluded.value";
        self.0.execute(query, [name, value]).map(drop)
    }

    /// A imagem do servidor.
    pub fn image(&self) -> Answer<Option<Face>> {
        let motion = self.fact(MOVING_IMAGE)?;
        Ok(self.fact(IMAGE)?.map(|still| Face { still, motion }))
    }

    pub fn set_image(&self, image: Option<&Face>) -> Answer<()> {
        self.0.execute("DELETE FROM facts WHERE name IN (?, ?)", [IMAGE, MOVING_IMAGE])?;
        if let Some(Face { still, motion }) = image {
            self.set_fact(IMAGE, still)?;
            motion.as_ref().map_or(Ok(()), |motion| self.set_fact(MOVING_IMAGE, motion))?;
        }
        Ok(())
    }

    pub fn standing(&self, key: PublicKey) -> Answer<Option<Standing>> {
        let query = "SELECT state, role FROM members WHERE key = ?";
        self.0
            .query_row(query, [key.to_string()], |row| {
                let role = role_of(row.get(1)?);
                Ok(match row.get::<_, i64>(0)? {
                    0 => Standing::Waiting,
                    1 => Standing::In(role),
                    _ => Standing::Banned,
                })
            })
            .optional()
    }

    /// Guarda ou muda. O nome vazio deixa o que estava.
    pub fn place(&self, key: PublicKey, name: &str, standing: Standing, now: u64) -> Answer<()> {
        let (state, role) = match standing {
            Standing::Waiting => (0, 0),
            Standing::In(role) => (1, role_number(role)),
            Standing::Banned => (2, 0),
        };
        let query = "INSERT INTO members VALUES (?1, ?2, ?3, ?4, ?5) ON CONFLICT DO UPDATE SET \
            name = CASE ?2 WHEN '' THEN name ELSE ?2 END, role = ?3, state = ?4";
        self.0.execute(query, params![key.to_string(), name, role, state, signed(now)]).map(drop)
    }

    /// Passa a posse. Os dois mudam juntos: nunca há dois donos, nem nenhum.
    pub fn give(&mut self, from: PublicKey, to: PublicKey) -> Answer<()> {
        let work = self.0.transaction()?;
        for (key, role) in [(from, Role::Admin), (to, Role::Owner)] {
            let query = "UPDATE members SET role = ? WHERE key = ? AND state = 1";
            work.execute(query, params![role_number(role), key.to_string()])?;
        }
        work.commit()
    }

    /// Se há um nome gravado para esta pessoa.
    pub fn has_name(&self, key: PublicKey) -> Answer<bool> {
        let query = "SELECT name <> '' FROM members WHERE key = ?";
        let has = self.0.query_row(query, [key.to_string()], |row| row.get(0)).optional()?;
        Ok(has.unwrap_or(false))
    }

    pub fn forget_member(&self, key: PublicKey) -> Answer<()> {
        self.drop_guard(key)?;
        self.0.execute("DELETE FROM cards WHERE key = ?", [key.to_string()])?;
        self.0.execute("DELETE FROM members WHERE key = ?", [key.to_string()]).map(drop)
    }

    /// Há quanto tempo, em milésimos desde 1970, esta pessoa apareceu aqui.
    pub fn since(&self, key: PublicKey) -> Answer<Option<u64>> {
        let query = "SELECT since FROM members WHERE key = ?";
        let since = self.0.query_row(query, [key.to_string()], |row| row.get::<_, i64>(0));
        Ok(since.optional()?.map(i64::unsigned_abs))
    }

    /// Uma de cada tipo por pessoa: a nova troca a anterior.
    pub fn set_sentence(&self, key: PublicKey, it: &Sentence, is_seen: bool) -> Answer<()> {
        let query = "INSERT INTO sentences VALUES (?1, ?2, ?3, ?4, ?5, ?6) ON CONFLICT DO UPDATE \
            SET until = ?3, reason = ?4, by = ?5, seen = ?6";
        let values = params![
            key.to_string(),
            kind_of(it.penalty),
            it.until.map(signed),
            it.reason,
            it.by,
            is_seen
        ];
        self.0.execute(query, values).map(drop)
    }

    /// E se a pessoa já a leu.
    pub fn sentence(&self, key: PublicKey, penalty: Penalty) -> Answer<Option<(Sentence, bool)>> {
        let query =
            "SELECT kind, until, reason, by, seen FROM sentences WHERE key = ? AND kind = ?";
        let values = params![key.to_string(), kind_of(penalty)];
        Ok(self.0.query_row(query, values, read_sentence).optional()?.flatten())
    }

    pub fn unseen(&self, key: PublicKey) -> Answer<Vec<Sentence>> {
        let query =
            "SELECT kind, until, reason, by, seen FROM sentences WHERE key = ? AND seen = 0";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([key.to_string()], read_sentence)?;
        let all: Answer<Vec<_>> = rows.collect();
        Ok(all?.into_iter().flatten().map(|(it, _)| it).collect())
    }

    pub fn set_seen(&self, key: PublicKey) -> Answer<()> {
        let query = "UPDATE sentences SET seen = 1 WHERE key = ?";
        self.0.execute(query, [key.to_string()])?;
        // Um aviso, ou uma expulsão, acaba quando é lido.
        let query = "DELETE FROM sentences WHERE key = ? AND kind IN ('warn', 'kick')";
        self.0.execute(query, [key.to_string()]).map(drop)
    }

    pub fn drop_sentence(&self, key: PublicKey, penalty: Penalty) -> Answer<bool> {
        let query = "DELETE FROM sentences WHERE key = ? AND kind = ?";
        Ok(self.0.execute(query, params![key.to_string(), kind_of(penalty)])? > 0)
    }

    pub fn is_muted(&self, key: PublicKey, now: u64) -> Answer<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM sentences WHERE key = ? AND kind = 'mute' \
            AND (until IS NULL OR until > ?))";
        self.0.query_row(query, params![key.to_string(), signed(now)], |row| row.get(0))
    }

    /// Quantos silêncios chegaram ao fim.
    pub fn end_mutes(&self, now: u64) -> Answer<usize> {
        let query = "DELETE FROM sentences WHERE kind = 'mute' AND until <= ?";
        self.0.execute(query, [signed(now)])
    }

    pub fn set_agreed(&self, key: PublicKey, hash: &str) -> Answer<()> {
        let query = "INSERT INTO agreed VALUES (?1, ?2) ON CONFLICT DO UPDATE SET hash = ?2";
        self.0.execute(query, params![key.to_string(), hash]).map(drop)
    }

    /// Quem aceitou estas regras.
    pub fn agreed(&self, hash: &str) -> Answer<Vec<PublicKey>> {
        let mut query = self.0.prepare_cached("SELECT key FROM agreed WHERE hash = ?")?;
        let rows = query.query_map([hash], |row| row.get::<_, String>(0))?;
        let all: Answer<Vec<_>> = rows.collect();
        Ok(all?.into_iter().filter_map(|key| key.parse().ok()).collect())
    }

    pub fn has_owner(&self) -> Answer<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM members WHERE role = 2 AND state = 1)";
        self.0.query_row(query, [], |row| row.get(0))
    }

    /// Quem está dentro, ou quem espera.
    pub fn members(&self, waiting: bool) -> Answer<Vec<Member>> {
        self.people(i64::from(!waiting))
    }

    pub fn banned(&self) -> Answer<Vec<Member>> {
        self.people(2)
    }

    fn people(&self, state: i64) -> Answer<Vec<Member>> {
        let mut granted: HashMap<String, Vec<i64>> = HashMap::new();
        let mut query = self.0.prepare_cached("SELECT key, grade FROM granted ORDER BY grade")?;
        for row in query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (key, grade) = row?;
            granted.entry(key).or_default().push(grade);
        }
        let mut hushed: HashMap<String, Vec<i64>> = HashMap::new();
        let mut query = self.0.prepare_cached("SELECT key, voice FROM hushed ORDER BY voice")?;
        for row in query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))? {
            let (key, voice) = row?;
            hushed.entry(key).or_default().push(voice);
        }
        let mut muted: HashMap<String, u64> = HashMap::new();
        let mut query = self.0.prepare_cached(MUTED)?;
        for row in query.query_map([], |row| Ok((row.get(0)?, row.get::<_, i64>(1)?)))? {
            let (key, until) = row?;
            muted.insert(key, until.unsigned_abs());
        }
        let query = "SELECT key, members.name, role, faces.still, faces.motion, banners.still, \
            banners.motion, key IN (SELECT key FROM bots), key IN (SELECT key FROM made), \
            nicks.name, nicks.color, effects.still, effects.motion FROM members \
            LEFT JOIN faces USING (key) LEFT JOIN banners USING (key) LEFT JOIN nicks USING (key) \
            LEFT JOIN effects USING (key) \
            WHERE state = ? ORDER BY since, key";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([state], |row| {
            let key: String = row.get(0)?;
            let grades = granted.get(&key).cloned().unwrap_or_default();
            let mut hushed = hushed.get(&key).cloned().unwrap_or_default();
            let muted = muted.get(&key).copied();
            // Em silêncio, ninguém a ouve em canal nenhum. Os programas antigos também entendem assim.
            if muted.is_some() && !hushed.contains(&Member::EVERYWHERE) {
                hushed.push(Member::EVERYWHERE);
            }
            let key: Option<PublicKey> = key.parse().ok();
            let (name, role): (String, _) = (row.get(1)?, role_of(row.get(2)?));
            let (made, nick): (bool, Option<String>) = (row.get(8)?, row.get(9)?);
            let (name, real) = match nick {
                Some(nick) => (nick, Some(name)),
                None => (name, None),
            };
            let color = row.get(10)?;
            let picture = |at: usize| -> Answer<Option<Face>> {
                let (still, motion): (Option<String>, _) = (row.get(at)?, row.get(at + 1)?);
                Ok(still.map(|still| Face { still, motion }))
            };
            let (face, banner, bot): (_, _, bool) = (picture(3)?, picture(5)?, row.get(7)?);
            let effect = picture(11)?;
            Ok(key.map(|key| Member {
                key,
                name,
                role,
                online: false,
                mood: Default::default(),
                phrase: String::new(),
                face,
                banner,
                effect,
                grades,
                hushed,
                guarded: false,
                bot: bot || made,
                made,
                real,
                color,
                whispers: false,
                on_phone: false,
                muted,
            }))
        })?;
        rows.filter_map(Transposed::transpose_answer).collect()
    }

    pub fn grades(&self) -> Answer<Vec<Grade>> {
        let query = "SELECT id, name, color, powers FROM grades ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let powers = serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default();
            let (id, name, color) = (row.get(0)?, row.get(1)?, row.get(2)?);
            Ok(Grade { id, name, color, powers, apart: None })
        })?;
        let mut all: Vec<Grade> = rows.collect::<Answer<_>>()?;
        let apart = self.apart()?;
        all.iter_mut().for_each(|it| it.apart = Some(apart.contains(&it.id)));
        Ok(all)
    }

    /// Os cargos que aparecem à parte na lista de membros.
    fn apart(&self) -> Answer<Vec<i64>> {
        let all = self.fact(APART)?;
        Ok(all.and_then(|all| serde_json::from_str(&all).ok()).unwrap_or_default())
    }

    pub fn add_grade(&self, name: &str, color: u8) -> Answer<()> {
        let query = "INSERT INTO grades (name, color, powers) VALUES (?, ?, '[]')";
        self.0.execute(query, params![name, color]).map(drop)
    }

    pub fn change_grade(&self, grade: &Grade) -> Answer<bool> {
        if let Some(on) = grade.apart {
            let mut all = self.apart()?;
            all.retain(|it| *it != grade.id);
            all.extend(on.then_some(grade.id));
            self.set_fact(APART, &serde_json::to_string(&all).unwrap_or_default())?;
        }
        let powers = serde_json::to_string(&grade.powers).unwrap_or_default();
        let query = "UPDATE grades SET name = ?, color = ?, powers = ? WHERE id = ?";
        Ok(self.0.execute(query, params![grade.name, grade.color, powers, grade.id])? > 0)
    }

    /// Um canal que era só deste cargo não se abre a todos: fica para a administração.
    pub fn drop_grade(&self, id: i64) -> Answer<bool> {
        Ok(self.0.execute("DELETE FROM grades WHERE id = ?", [id])? > 0)
    }

    pub fn grant(&mut self, key: PublicKey, grades: &[i64]) -> Answer<()> {
        let key = key.to_string();
        let work = self.0.transaction()?;
        work.execute("DELETE FROM granted WHERE key = ?", [&key])?;
        for grade in grades {
            work.execute("INSERT OR IGNORE INTO granted VALUES (?, ?)", params![key, grade])?;
        }
        work.commit()
    }

    /// Quem lê a conversa de um canal de voz é quem pode entrar nele.
    fn room(&self, kind: Kind, channel: i64) -> Answer<(Kind, i64)> {
        if kind == Kind::Voice {
            return Ok((kind, channel));
        }
        let mut query = self.0.prepare_cached("SELECT voice FROM talks WHERE channel = ?")?;
        let voice = query.query_row([channel], |row| row.get(0)).optional()?;
        Ok(voice.map_or((kind, channel), |voice| (Kind::Voice, voice)))
    }

    /// Tudo o que decide quem passa por este canal.
    pub fn door(&self, kind: Kind, channel: i64) -> Answer<Door> {
        let (kind, channel) = self.room(kind, channel)?;
        let access = self.access(kind, channel)?;
        let query = "SELECT people FROM circles WHERE kind = ? AND channel = ?";
        let mut query = self.0.prepare_cached(query)?;
        let people = query.query_row([kind as i64, channel], |row| row.get::<_, String>(0));
        let circle = people.optional()?.map(|people| read_keys(&people));
        let opened = if self.lock(kind, channel)?.is_some() {
            let query = "SELECT key FROM opened WHERE kind = ? AND channel = ?";
            let mut query = self.0.prepare_cached(query)?;
            let all = query.query_map([kind as i64, channel], |row| row.get::<_, String>(0))?;
            let all = all.collect::<Answer<Vec<_>>>()?;
            Some(all.iter().filter_map(|key| key.parse().ok()).collect())
        } else {
            None
        };
        Ok(Door { access, circle, opened, grown: self.grown(kind, channel)? })
    }

    /// Os cargos que veem este canal, se ele é +18 e pede um.
    fn grown(&self, kind: Kind, channel: i64) -> Answer<Option<Vec<i64>>> {
        let some = self.adult_for()?;
        if some.is_empty() {
            return Ok(None);
        }
        let of = match kind {
            Kind::Text => Sign::Text(channel),
            Kind::Voice => Sign::Voice(channel),
        };
        let all = self.adult()?;
        Ok((all.contains(&of) || all.contains(&Sign::Server)).then_some(some))
    }

    /// O que está marcado como +18.
    pub fn adult(&self) -> Answer<Vec<Sign>> {
        let all = self.fact(Self::ADULT)?;
        Ok(all.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default())
    }

    /// Quem o vê. Um cargo apagado continua aqui: sem ele, o que era de poucos se abriria a todos.
    pub fn adult_for(&self) -> Answer<Vec<i64>> {
        let some = self.fact(Self::ADULT_FOR)?;
        Ok(some.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default())
    }

    pub const ADULT: &str = "adultos";
    pub const ADULT_FOR: &str = "adultos-cargos";

    /// O sal e o resumo do PIN.
    pub fn lock(&self, kind: Kind, channel: i64) -> Answer<Option<Lock>> {
        let query = "SELECT salt, hash FROM locks WHERE kind = ? AND channel = ?";
        let mut query = self.0.prepare_cached(query)?;
        query.query_row([kind as i64, channel], |row| Ok((row.get(0)?, row.get(1)?))).optional()
    }

    /// Só `inside` continua com a porta aberta.
    pub fn set_lock(
        &self,
        (kind, channel): (Kind, i64),
        lock: Option<&Lock>,
        inside: &[PublicKey],
    ) -> Answer<()> {
        for table in ["locks", "opened"] {
            let query = format!("DELETE FROM {table} WHERE kind = ? AND channel = ?");
            self.0.execute(&query, [kind as i64, channel])?;
        }
        if let Some((salt, hash)) = lock {
            let query = "INSERT INTO locks VALUES (?, ?, ?, ?)";
            self.0.execute(query, params![kind as i64, channel, salt, hash])?;
            for key in inside {
                self.unlock((kind, channel), *key)?;
            }
        }
        Ok(())
    }

    pub fn unlock(&self, (kind, channel): (Kind, i64), key: PublicKey) -> Answer<()> {
        let query = "INSERT INTO opened VALUES (?, ?, ?) ON CONFLICT DO NOTHING";
        self.0.execute(query, params![kind as i64, channel, key.to_string()]).map(drop)
    }

    /// `None`: o canal volta a ser de quem o acesso dele diz.
    pub fn set_circle(
        &self,
        (kind, channel): (Kind, i64),
        people: Option<&[PublicKey]>,
    ) -> Answer<()> {
        let Some(people) = people else {
            let query = "DELETE FROM circles WHERE kind = ? AND channel = ?";
            return self.0.execute(query, [kind as i64, channel]).map(drop);
        };
        let query = "INSERT INTO circles VALUES (?, ?, ?) \
            ON CONFLICT DO UPDATE SET people = excluded.people";
        self.0.execute(query, params![kind as i64, channel, write_keys(people)]).map(drop)
    }

    pub fn wishes(&self) -> Answer<Vec<CircleWish>> {
        let query = "SELECT id, kind, channel, by, people, agreed FROM proposals ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let kind = if row.get::<_, i64>(1)? == 0 { Kind::Text } else { Kind::Voice };
            let keys = |at| Ok::<_, rusqlite::Error>(read_keys(&row.get::<_, String>(at)?));
            Ok(CircleWish {
                id: row.get(0)?,
                room: (kind, row.get(2)?),
                by: row.get::<_, String>(3)?.parse().unwrap_or(PublicKey([0; 32])),
                people: keys(4)?,
                agreed: keys(5)?,
            })
        })?;
        rows.collect()
    }

    /// Um pedido novo toma o lugar do que havia para o mesmo canal.
    pub fn wish(
        &self,
        (kind, channel): (Kind, i64),
        by: PublicKey,
        people: &[PublicKey],
    ) -> Answer<()> {
        self.drop_wish((kind, channel))?;
        let query = "INSERT INTO proposals (kind, channel, by, people, agreed) \
            VALUES (?, ?, ?, ?, ?)";
        let (people, agreed) = (write_keys(people), write_keys(&[by]));
        self.0
            .execute(query, params![kind as i64, channel, by.to_string(), people, agreed])
            .map(drop)
    }

    pub fn agree(&self, id: i64, agreed: &[PublicKey]) -> Answer<()> {
        let query = "UPDATE proposals SET agreed = ? WHERE id = ?";
        self.0.execute(query, params![write_keys(agreed), id]).map(drop)
    }

    /// Devolve se havia um.
    pub fn drop_wish(&self, (kind, channel): (Kind, i64)) -> Answer<bool> {
        let query = "DELETE FROM proposals WHERE kind = ? AND channel = ?";
        Ok(self.0.execute(query, [kind as i64, channel])? > 0)
    }

    /// Quem deixa o servidor deixa também os canais só de alguns: se voltar, não entra sozinho.
    pub fn leave_doors(&self, key: PublicKey) -> Answer<()> {
        self.0.execute("DELETE FROM opened WHERE key = ?", [key.to_string()])?;
        let mut query = self.0.prepare("SELECT kind, channel, people FROM circles")?;
        let rows = query.query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get::<_, String>(2)?))
        })?;
        for (kind, channel, people) in rows.collect::<Answer<Vec<_>>>()? {
            let mut people = read_keys(&people);
            let before = people.len();
            people.retain(|it| *it != key);
            if people.len() != before {
                let query = "UPDATE circles SET people = ? WHERE kind = ? AND channel = ?";
                self.0.execute(query, params![write_keys(&people), kind, channel])?;
            }
        }
        Ok(())
    }

    /// Um canal foi apagado: o número dele pode voltar em outro.
    fn drop_doors(&self, kind: Kind, channel: i64) -> Answer<()> {
        self.set_lock((kind, channel), None, &[])?;
        self.set_circle((kind, channel), None)?;
        self.drop_wish((kind, channel)).map(drop)
    }

    /// Uma regra que não dá para ler fecha o canal, em vez de abrir.
    pub fn access(&self, kind: Kind, channel: i64) -> Answer<Access> {
        let (kind, channel) = self.room(kind, channel)?;
        let query = "SELECT rule FROM access WHERE kind = ? AND channel = ?";
        let mut query = self.0.prepare_cached(query)?;
        let rule = query.query_row([kind as i64, channel], |row| row.get::<_, String>(0));
        Ok(rule.optional()?.map_or(Access::Everyone, |rule| {
            serde_json::from_str(&rule).unwrap_or_else(|_| Access::Only(Vec::new()))
        }))
    }

    pub fn set_access(&self, kind: Kind, channel: i64, access: &Access) -> Answer<()> {
        let rule = serde_json::to_string(access).unwrap_or_default();
        let query =
            "INSERT INTO access VALUES (?1, ?2, ?3) ON CONFLICT DO UPDATE SET rule = excluded.rule";
        self.0.execute(query, params![kind as i64, channel, rule]).map(drop)
    }

    /// Em que canais este arquivo aparece, em uma mensagem ou na prévia de um link.
    pub fn cited_in(&self, sha256: &str, eyes: Eyes) -> Answer<Vec<i64>> {
        let query = "SELECT DISTINCT channel FROM messages \
            WHERE (whose IS NULL OR ?2 OR whose = ?3) AND id IN \
            (SELECT message FROM attached WHERE sha256 = ?1 \
            UNION SELECT message FROM smalls WHERE sha256 = ?1 \
            UNION SELECT message FROM previews WHERE picture = ?1)";
        let mut query = self.0.prepare_cached(query)?;
        let values = params![sha256, eyes.all, eyes.key.to_string()];
        let rows = query.query_map(values, |row| row.get(0))?;
        rows.collect()
    }

    /// De uma pessoa ou do servidor: qualquer membro vê.
    pub fn is_face(&self, sha256: &str) -> Answer<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM faces WHERE still = ?1 OR motion = ?1 \
            UNION SELECT 1 FROM banners WHERE still = ?1 OR motion = ?1 \
            UNION SELECT 1 FROM effects WHERE still = ?1 OR motion = ?1 \
            UNION SELECT 1 FROM signs WHERE still = ?1 OR motion = ?1 \
            UNION SELECT 1 FROM sounds WHERE sha256 = ?1 \
            UNION SELECT 1 FROM facts WHERE name IN ('imagem', 'imagem-animada') AND value = ?1)";
        self.0.query_row(query, [sha256], |row| row.get(0))
    }

    pub fn set_face(&self, key: PublicKey, face: Option<&Face>) -> Answer<()> {
        self.set_picture("faces", key, face)
    }

    pub fn set_banner(&self, key: PublicKey, banner: Option<&Face>) -> Answer<()> {
        self.set_picture("banners", key, banner)
    }

    pub fn set_effect(&self, key: PublicKey, effect: Option<&Face>) -> Answer<()> {
        self.set_picture("effects", key, effect)
    }

    /// Como esta conta aparece, fechado: só os computadores dela abrem.
    pub fn likeness(&self, key: PublicKey) -> Answer<Option<Likeness>> {
        let query = "SELECT at, sealed FROM likenesses WHERE key = ?";
        let read = |row: &Row| {
            let at = row.get::<_, i64>(0)?.unsigned_abs();
            Ok(Likeness { at, sealed: row.get(1)? })
        };
        self.0.query_row(query, [key.to_string()], read).optional()
    }

    /// Até onde esta pessoa leu cada canal, e o último aviso do megafone que dispensou.
    pub fn reads(&self, key: PublicKey) -> Answer<Vec<(i64, i64)>> {
        let mut query = self.0.prepare_cached(
            "SELECT channel, last FROM reads WHERE key = ?1 \
            UNION ALL SELECT 0, last FROM heard WHERE key = ?1",
        )?;
        query.query_map([key.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Só anda para a frente. Devolve se andou.
    pub fn set_read(&self, key: PublicKey, channel: i64, last: i64) -> Answer<bool> {
        let query = "INSERT INTO reads VALUES (?1, ?2, ?3) \
            ON CONFLICT DO UPDATE SET last = ?3 WHERE last < ?3";
        Ok(self.0.execute(query, params![key.to_string(), channel, last])? > 0)
    }

    /// Dispensou este aviso do megafone. Também só anda para a frente.
    pub fn set_heard(&self, key: PublicKey, last: i64) -> Answer<bool> {
        let query = "INSERT INTO heard VALUES (?1, ?2) \
            ON CONFLICT DO UPDATE SET last = ?2 WHERE last < ?2";
        Ok(self.0.execute(query, params![key.to_string(), last])? > 0)
    }

    /// Devolve se era mais nova que a de antes.
    pub fn set_likeness(&self, key: PublicKey, new: &Likeness) -> Answer<bool> {
        let query = "INSERT INTO likenesses VALUES (?1, ?2, ?3) \
            ON CONFLICT DO UPDATE SET at = ?2, sealed = ?3 WHERE at < ?2";
        let changed =
            self.0.execute(query, params![key.to_string(), signed(new.at), new.sealed])?;
        Ok(changed > 0)
    }

    pub fn drop_likeness(&self, key: PublicKey) -> Answer<()> {
        self.0.execute("DELETE FROM likenesses WHERE key = ?", [key.to_string()]).map(drop)
    }

    /// `table` é sempre um dos nomes acima.
    fn set_picture(
        &self,
        table: &'static str,
        key: PublicKey,
        picture: Option<&Face>,
    ) -> Answer<()> {
        let key = key.to_string();
        let Some(Face { still, motion }) = picture else {
            let query = format!("DELETE FROM {table} WHERE key = ?");
            return self.0.execute(&query, [key]).map(drop);
        };
        let query = format!(
            "INSERT INTO {table} VALUES (?1, ?2, ?3) \
            ON CONFLICT DO UPDATE SET still = ?2, motion = ?3"
        );
        self.0.execute(&query, params![key, still, motion]).map(drop)
    }

    /// As imagens largas do servidor e dos canais.
    pub fn signs(&self) -> Answer<Vec<(Sign, Face)>> {
        let query = "SELECT kind, target, still, motion FROM signs ORDER BY kind, target";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let of = match row.get::<_, i64>(0)? {
                0 => Sign::Server,
                1 => Sign::Text(row.get(1)?),
                _ => Sign::Voice(row.get(1)?),
            };
            Ok((of, Face { still: row.get(2)?, motion: row.get(3)? }))
        })?;
        rows.collect()
    }

    pub fn set_sign(&self, of: Sign, picture: Option<&Face>) -> Answer<()> {
        let (kind, target) = match of {
            Sign::Server => (0, 0),
            Sign::Text(id) => (1, id),
            Sign::Voice(id) => (2, id),
        };
        let Some(Face { still, motion }) = picture else {
            let query = "DELETE FROM signs WHERE kind = ? AND target = ?";
            return self.0.execute(query, [kind, target]).map(drop);
        };
        let query = "INSERT INTO signs VALUES (?1, ?2, ?3, ?4) \
            ON CONFLICT DO UPDATE SET still = ?3, motion = ?4";
        self.0.execute(query, params![kind, target, still, motion]).map(drop)
    }

    /// Os grupos de canais, só com os canais que ainda existem.
    pub fn categories(&self) -> Answer<Vec<Category>> {
        let all = self.fact(CATEGORIES)?;
        let mut all: Vec<Category> =
            all.and_then(|all| serde_json::from_str(&all).ok()).unwrap_or_default();
        if all.iter().all(|it| it.rooms.is_empty()) {
            return Ok(all);
        }
        let text: Vec<_> = self.channels()?.into_iter().map(|it| Sign::Text(it.id)).collect();
        let voice: Vec<_> = self.voices()?.into_iter().map(|it| Sign::Voice(it.id)).collect();
        for category in &mut all {
            category.rooms.retain(|room| text.contains(room) || voice.contains(room));
        }
        Ok(all)
    }

    pub fn set_categories(&self, all: &[Category]) -> Answer<()> {
        self.set_fact(CATEGORIES, &serde_json::to_string(all).unwrap_or_default())
    }

    /// Sem ninguém dentro: quem está em cada um não se grava.
    pub fn voices(&self) -> Answer<Vec<VoiceChannel>> {
        let query = "SELECT id, name, secret, pass FROM voices ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let (id, name, secret, pass) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
            let (people, allowed) = (Vec::new(), Vec::new());
            Ok(VoiceChannel {
                id,
                name,
                secret,
                pass,
                people,
                allowed,
                access: None,
                circle: None,
                locked: None,
                doing: Vec::new(),
                talk: None,
                host: None,
            })
        })?;
        let mut all: Vec<_> = rows.collect::<Answer<_>>()?;
        let hosted = self.hosted()?;
        for voice in &mut all {
            voice.host = hosted.iter().find(|it| it.0 == voice.id).map(|it| it.1);
            voice.access = Some(self.access(Kind::Voice, voice.id)?);
            voice.talk = self.talk_of(voice.id)?;
        }
        let order = self.order(Kind::Voice)?;
        all.sort_by_key(|voice| place_in(&order, voice.id));
        Ok(all)
    }

    fn order(&self, kind: Kind) -> Answer<Vec<i64>> {
        let order = self.fact(ORDERS[kind as usize])?;
        Ok(order.and_then(|order| serde_json::from_str(&order).ok()).unwrap_or_default())
    }

    /// Todos os canais, na ordem em que aparecem.
    pub fn rooms(&self) -> Answer<Vec<Sign>> {
        let order = self.fact(ROOMS)?;
        let order: Vec<Sign> =
            order.and_then(|order| serde_json::from_str(&order).ok()).unwrap_or_default();
        let texts = self.channels()?.into_iter().map(|it| it.id);
        Ok(line_up(&order, texts, self.voices()?.into_iter().map(|it| it.id)))
    }

    /// Põe um canal antes de `before`, ou no fim. `false` se um dos dois já não existe.
    pub fn move_room(&self, room: Sign, before: Option<Sign>) -> Answer<bool> {
        let mut all = self.rooms()?;
        if !nekoyobu_hub::move_room(&mut all, room, before) {
            return Ok(false);
        }
        let save = |name, order: String| self.set_fact(name, &order);
        save(ROOMS, serde_json::to_string(&all).unwrap_or_default())?;
        let text = |room: &Sign| if let Sign::Text(id) = room { Some(*id) } else { None };
        let voice = |room: &Sign| if let Sign::Voice(id) = room { Some(*id) } else { None };
        let texts: Vec<_> = all.iter().filter_map(text).collect();
        let voices: Vec<_> = all.iter().filter_map(voice).collect();
        for (kind, order) in [(Kind::Text, texts), (Kind::Voice, voices)] {
            save(ORDERS[kind as usize], serde_json::to_string(&order).unwrap_or_default())?;
        }
        Ok(true)
    }

    /// O mesmo, pedido por um programa que não mistura os tipos: o fim é depois do último do mesmo.
    pub fn move_channel(&self, kind: Kind, id: i64, before: Option<i64>) -> Answer<bool> {
        let of = |id| match kind {
            Kind::Text => Sign::Text(id),
            Kind::Voice => Sign::Voice(id),
        };
        let before = match before {
            Some(before) => Some(of(before)),
            None => {
                let all = self.rooms()?;
                let is_same = |it: &Sign| matches!(it, Sign::Text(_)) == (kind == Kind::Text);
                let last = all.iter().rposition(|it| is_same(it) && *it != of(id));
                last.map_or(Some(of(id)), |last| {
                    all[last + 1..].iter().copied().find(|it| *it != of(id))
                })
            }
        };
        self.move_room(of(id), before)
    }

    pub fn add_voice(&self, name: &str, secret: &str, pass: &str) -> Answer<()> {
        let query = "INSERT INTO voices (name, secret, pass) VALUES (?, ?, ?)";
        self.0.execute(query, [name, secret, pass])?;
        self.open_talks()
    }

    /// A sala de um membro. Devolve o número dela.
    pub fn open_room(
        &self,
        who: PublicKey,
        (name, secret, pass): (&str, &str, &str),
        now: u64,
    ) -> Answer<i64> {
        self.add_voice(name, secret, pass)?;
        let id = self.0.query_row("SELECT max(id) FROM voices", [], |row| row.get(0))?;
        let query = "INSERT INTO hosted VALUES (?, ?, ?)";
        self.0.execute(query, params![id, who.to_string(), signed(now)])?;
        Ok(id)
    }

    /// As salas dos membros: qual é, de quem, e quando houve algo nela por último.
    pub fn hosted(&self) -> Answer<Vec<(i64, PublicKey, u64)>> {
        let query = "SELECT hosted.voice, key, max(last, coalesce((SELECT max(arrived) FROM messages \
            JOIN talks ON talks.channel = messages.channel WHERE talks.voice = hosted.voice), 0)) \
            FROM hosted";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let key: String = row.get(1)?;
            Ok((row.get(0)?, key, row.get::<_, i64>(2)?.unsigned_abs()))
        })?;
        let all: Vec<(i64, String, u64)> = rows.collect::<Answer<_>>()?;
        Ok(all.into_iter().filter_map(|(id, key, at)| Some((id, key.parse().ok()?, at))).collect())
    }

    /// Há alguém nela agora.
    pub fn stir_room(&self, id: i64, now: u64) -> Answer<()> {
        self.0
            .execute("UPDATE hosted SET last = ? WHERE voice = ?", params![signed(now), id])
            .map(drop)
    }

    /// Os lembretes da administração, do mais novo ao mais antigo.
    pub fn briefs(&self) -> Answer<Vec<Brief>> {
        let query = "SELECT id, at, key, name, text FROM briefs ORDER BY id DESC";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let (key, at): (String, i64) = (row.get(2)?, row.get(1)?);
            let (id, name, text) = (row.get(0)?, row.get(3)?, row.get(4)?);
            let by = key.parse().ok().map(|key| Named { key, name });
            Ok(by.map(|by| Brief { id, at: at.unsigned_abs(), by, text }))
        })?;
        Ok(rows.collect::<Answer<Vec<_>>>()?.into_iter().flatten().collect())
    }

    pub fn add_brief(&self, by: &Named, text: &str, now: u64) -> Answer<()> {
        let query = "INSERT INTO briefs (at, key, name, text) VALUES (?, ?, ?, ?)";
        self.0.execute(query, params![signed(now), by.key.to_string(), by.name, text]).map(drop)
    }

    pub fn drop_brief(&self, id: i64) -> Answer<bool> {
        Ok(self.0.execute("DELETE FROM briefs WHERE id = ?", [id])? > 0)
    }

    /// Dá uma conversa escrita a cada canal de voz que ainda não tem.
    pub fn open_talks(&self) -> Answer<()> {
        let query = "SELECT id, name FROM voices WHERE id NOT IN (SELECT voice FROM talks)";
        let mut query = self.0.prepare(query)?;
        let without = query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        for (voice, name) in without.collect::<Answer<Vec<(i64, String)>>>()? {
            let work = self.0.unchecked_transaction()?;
            work.execute("INSERT INTO channels (name) VALUES (?)", [name])?;
            work.execute("INSERT INTO talks VALUES (?, last_insert_rowid())", [voice])?;
            work.commit()?;
        }
        Ok(())
    }

    fn talk_of(&self, voice: i64) -> Answer<Option<Channel>> {
        let query = "SELECT channels.id, name, keep_days, \
            (SELECT coalesce(max(id), 0) FROM messages WHERE channel = channels.id) \
            FROM channels JOIN talks ON talks.channel = channels.id WHERE voice = ?";
        let mut query = self.0.prepare_cached(query)?;
        let talk = query.query_row([voice], |row| {
            let (id, name, keep_days, last) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
            Ok(Channel {
                id,
                name,
                keep_days,
                last,
                access: None,
                slow: None,
                mode: None,
                circle: None,
                locked: None,
            })
        });
        talk.optional()
    }

    /// Se este canal é a conversa de um canal de voz.
    pub fn is_talk(&self, channel: i64) -> Answer<bool> {
        let query = "SELECT 1 FROM talks WHERE channel = ?";
        self.0.prepare_cached(query)?.exists([channel])
    }

    /// Cala alguém em um canal de voz, ou em todos, ou desfaz. Sair do servidor e voltar não desfaz.
    pub fn hush(&self, key: PublicKey, voice: Option<i64>, on: bool) -> Answer<()> {
        let query = if on {
            "INSERT INTO hushed VALUES (?, ?) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM hushed WHERE key = ? AND voice = ?"
        };
        self.0
            .execute(query, params![key.to_string(), voice.unwrap_or(Member::EVERYWHERE)])
            .map(drop)
    }

    pub fn set_voice_secret(&self, id: i64, secret: &str) -> Answer<()> {
        self.0.execute("UPDATE voices SET secret = ? WHERE id = ?", params![secret, id]).map(drop)
    }

    pub fn rename_voice(&self, id: i64, name: &str) -> Answer<bool> {
        let query = "UPDATE channels SET name = ? \
            WHERE id IN (SELECT channel FROM talks WHERE voice = ?)";
        self.0.execute(query, params![name, id])?;
        Ok(self.0.execute("UPDATE voices SET name = ? WHERE id = ?", params![name, id])? > 0)
    }

    pub fn drop_voice(&self, id: i64) -> Answer<bool> {
        if let Some(talk) = self.talk_of(id)? {
            self.0.execute("DELETE FROM talks WHERE voice = ?", [id])?;
            self.drop_channel(talk.id)?;
        }
        self.0.execute("DELETE FROM hushed WHERE voice = ?", [id])?;
        self.0.execute("DELETE FROM hosted WHERE voice = ?", [id])?;
        self.set_sign(Sign::Voice(id), None)?;
        self.drop_doors(Kind::Voice, id)?;
        Ok(self.0.execute("DELETE FROM voices WHERE id = ?", [id])? > 0)
    }

    pub fn channels(&self) -> Answer<Vec<Channel>> {
        let query = "SELECT id, name, keep_days, \
            (SELECT coalesce(max(id), 0) FROM messages WHERE channel = channels.id) \
            FROM channels WHERE id NOT IN (SELECT channel FROM talks) ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let (id, name, keep_days, last) = (row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
            Ok(Channel {
                id,
                name,
                keep_days,
                last,
                access: None,
                slow: None,
                mode: None,
                circle: None,
                locked: None,
            })
        })?;
        let mut all: Vec<_> = rows.collect::<Answer<_>>()?;
        for channel in &mut all {
            channel.slow = Some(self.slow(channel.id)?);
            channel.mode = Some(self.mode(channel.id)?);
            channel.access = Some(self.access(Kind::Text, channel.id)?);
        }
        let order = self.order(Kind::Text)?;
        all.sort_by_key(|channel| place_in(&order, channel.id));
        Ok(all)
    }

    pub fn add_channel(&self, name: &str) -> Answer<()> {
        self.0.execute("INSERT INTO channels (name) VALUES (?)", [name]).map(drop)
    }

    pub fn change_channel(&self, channel: &Channel) -> Answer<bool> {
        let query = "UPDATE channels SET name = ?, keep_days = ? WHERE id = ?";
        let changed =
            self.0.execute(query, params![channel.name, channel.keep_days, channel.id])?;
        Ok(changed > 0)
    }

    /// Quantos segundos cada um espera entre duas mensagens.
    pub fn slow(&self, channel: i64) -> Answer<u32> {
        let mut query = self.0.prepare_cached("SELECT seconds FROM slow WHERE channel = ?")?;
        let seconds = query.query_row([channel], |row| row.get(0)).optional()?;
        Ok(seconds.unwrap_or(0))
    }

    pub fn mode(&self, channel: i64) -> Answer<Mode> {
        let mut query = self.0.prepare_cached("SELECT mode FROM modes WHERE channel = ?")?;
        let mode = query.query_row([channel], |row| row.get::<_, String>(0)).optional()?;
        Ok(match mode.as_deref() {
            None => Mode::Open,
            // Um que não se conhece fecha o canal a quem não cuida dele, em vez de abrir.
            Some(mode) => serde_json::from_str(mode).unwrap_or(Mode::Other),
        })
    }

    pub fn set_mode(&self, channel: i64, mode: Mode) -> Answer<()> {
        if mode == Mode::Open {
            return self.0.execute("DELETE FROM modes WHERE channel = ?", [channel]).map(drop);
        }
        let mode = serde_json::to_string(&mode).unwrap_or_default();
        let query =
            "INSERT INTO modes VALUES (?, ?) ON CONFLICT DO UPDATE SET mode = excluded.mode";
        self.0.execute(query, params![channel, mode]).map(drop)
    }

    /// A mensagem mais nova de um canal, para quem só vê as suas e as de todos.
    pub fn last_for(&self, channel: i64, eyes: Eyes) -> Answer<i64> {
        let query = "SELECT coalesce(max(id), 0) FROM messages \
            WHERE channel = ?1 AND (whose IS NULL OR ?2 OR whose = ?3)";
        let mut query = self.0.prepare_cached(query)?;
        query.query_row(params![channel, eyes.all, eyes.key.to_string()], |row| row.get(0))
    }

    /// Falso se já estava assim. `None` se há emojis demais.
    pub fn react(&self, id: i64, who: PublicKey, emoji: &str, on: bool) -> Answer<Option<bool>> {
        let who = who.to_string();
        if !on {
            let query = "DELETE FROM reactions WHERE message = ? AND emoji = ? AND key = ?";
            return Ok(Some(self.0.execute(query, params![id, emoji, who])? > 0));
        }
        let query = "SELECT count(DISTINCT emoji) FROM reactions WHERE message = ? AND emoji <> ?";
        let others: usize = self.0.query_row(query, params![id, emoji], |row| row.get(0))?;
        if others >= Reaction::MOST {
            return Ok(None);
        }
        let query = "INSERT INTO reactions VALUES (?, ?, ?) ON CONFLICT DO NOTHING";
        Ok(Some(self.0.execute(query, params![id, emoji, who])? > 0))
    }

    pub fn reactions(&self, id: i64) -> Answer<Vec<Reaction>> {
        let query = "SELECT emoji, key FROM reactions WHERE message = ? ORDER BY rowid";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?.parse::<PublicKey>()))
        })?;
        let mut all: Vec<Reaction> = Vec::new();
        for row in rows {
            let (emoji, Ok(key)) = row? else { continue };
            match all.iter_mut().find(|it| it.emoji == emoji) {
                Some(known) => known.who.push(key),
                None => all.push(Reaction { emoji, who: vec![key] }),
            }
        }
        Ok(all)
    }

    pub fn set_slow(&self, channel: i64, seconds: u32) -> Answer<()> {
        let query = if seconds == 0 {
            "DELETE FROM slow WHERE channel = ?1 AND ?2 = 0"
        } else {
            "INSERT INTO slow VALUES (?1, ?2) ON CONFLICT DO UPDATE SET seconds = excluded.seconds"
        };
        self.0.execute(query, params![channel, seconds]).map(drop)
    }

    /// Lembra a senha de uma sala que passa por aqui. As mais velhas dão lugar.
    pub fn lend(&self, pass: &str, now: u64) -> Answer<()> {
        let query = "INSERT INTO lent (pass, last) VALUES (?, ?)
            ON CONFLICT (pass) DO UPDATE SET last = excluded.last";
        self.0.execute(query, params![pass, signed(now)])?;
        let query = "DELETE FROM lent WHERE last < ? OR id NOT IN
            (SELECT id FROM lent ORDER BY last DESC, id DESC LIMIT ?)";
        let oldest = signed(now.saturating_sub(LENT_DAYS * DAY));
        self.0.execute(query, params![oldest, MOST_LENT]).map(drop)
    }

    pub fn lent(&self) -> Answer<Vec<(String, i64)>> {
        let mut query = self.0.prepare_cached("SELECT pass, id FROM lent")?;
        query.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    pub fn note(&self, by: &Named, deed: &Deed, now: u64) -> Answer<()> {
        let deed = serde_json::to_string(deed).unwrap_or_default();
        let query = "INSERT INTO log (at, key, name, deed) VALUES (?, ?, ?, ?)";
        self.0.execute(query, params![signed(now), by.key.to_string(), by.name, deed]).map(drop)
    }

    /// Do mais novo ao mais antigo, e se há outros antes.
    pub fn log(&self, before: Option<i64>) -> Answer<(Vec<Record>, bool)> {
        let query = "SELECT id, at, key, name, deed FROM log WHERE id < ? ORDER BY id DESC LIMIT ?";
        let mut query = self.0.prepare_cached(query)?;
        let values = params![before.unwrap_or(i64::MAX), PAGE + 1];
        let rows = query.query_map(values, read_record)?;
        let mut all = rows.collect::<Answer<Vec<_>>>()?;
        let more = all.len() > PAGE;
        all.truncate(PAGE);
        Ok((all.into_iter().flatten().collect(), more))
    }

    /// As punições que esta pessoa já teve aqui, e quando acabaram, das mais novas às mais antigas.
    pub fn sentences_of(&self, who: PublicKey) -> Answer<Vec<Record>> {
        let query = "SELECT id, at, key, name, deed FROM log \
            WHERE json_extract(deed, '$.who.key') = ? ORDER BY id DESC";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([who.to_string()], read_record)?;
        let all = rows.filter_map(|row| row.transpose());
        all.filter(|it| it.as_ref().map_or(true, |it| it.deed.sentenced().is_some()))
            .take(PAGE)
            .collect()
    }

    /// O segredo, até quando os códigos já foram usados, e os resumos das senhas de reserva.
    pub fn guard(&self, key: PublicKey) -> Answer<Option<(String, u64, Vec<String>)>> {
        let mut query =
            self.0.prepare_cached("SELECT secret, last, spare FROM guards WHERE key = ?")?;
        let found = query.query_row([key.to_string()], |row| {
            let spare = serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default();
            Ok((row.get(0)?, row.get::<_, i64>(1)?.unsigned_abs(), spare))
        });
        found.optional()
    }

    pub fn set_guard(
        &self,
        key: PublicKey,
        (secret, last, spare): (&str, u64, &[String]),
    ) -> Answer<()> {
        let spare = serde_json::to_string(spare).unwrap_or_default();
        let query = "INSERT INTO guards VALUES (?, ?, ?, ?) ON CONFLICT DO UPDATE SET \
            secret = excluded.secret, last = excluded.last, spare = excluded.spare";
        self.0.execute(query, params![key.to_string(), secret, signed(last), spare]).map(drop)
    }

    /// Junto com os computadores conhecidos.
    pub fn drop_guard(&self, key: PublicKey) -> Answer<()> {
        for query in ["DELETE FROM guards WHERE key = ?", "DELETE FROM devices WHERE key = ?"] {
            self.0.execute(query, [key.to_string()])?;
        }
        Ok(())
    }

    pub fn mark_bot(&self, key: PublicKey, on: bool) -> Answer<()> {
        let query = if on {
            "INSERT INTO bots VALUES (?) ON CONFLICT DO NOTHING"
        } else {
            "DELETE FROM bots WHERE key = ?"
        };
        self.0.execute(query, [key.to_string()]).map(drop)
    }

    /// Um bot criado aqui.
    pub fn make_bot(&self, key: PublicKey) -> Answer<()> {
        let query = "INSERT INTO made VALUES (?) ON CONFLICT DO NOTHING";
        self.0.execute(query, [key.to_string()]).map(drop)
    }

    /// Um bot apagado: a chave dele não vale mais, nem para entrar como uma pessoa. O programa dele
    /// continua tentando, em algum computador.
    pub fn retire_bot(&self, key: PublicKey) -> Answer<()> {
        /// Dos mais antigos, ninguém mais tenta.
        const MOST: usize = 200;
        let mut all = self.retired()?;
        all.retain(|it| *it != key.to_string());
        all.push(key.to_string());
        let extra = all.len().saturating_sub(MOST);
        all.drain(..extra);
        self.set_fact(RETIRED, &serde_json::to_string(&all).unwrap_or_default())
    }

    fn retired(&self) -> Answer<Vec<String>> {
        let all = self.fact(RETIRED)?;
        Ok(all.and_then(|all| serde_json::from_str(&all).ok()).unwrap_or_default())
    }

    pub fn is_retired(&self, key: PublicKey) -> Answer<bool> {
        Ok(self.retired()?.contains(&key.to_string()))
    }

    pub fn is_made(&self, key: PublicKey) -> Answer<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM made WHERE key = ?)";
        self.0.query_row(query, [key.to_string()], |row| row.get(0))
    }

    /// O apelido e a cor de alguém. Sem os dois, não sobra nada.
    pub fn set_nick(&self, key: PublicKey, name: Option<&str>, color: Option<u8>) -> Answer<()> {
        let key = key.to_string();
        if name.is_none() && color.is_none() {
            return self.0.execute("DELETE FROM nicks WHERE key = ?", [key]).map(drop);
        }
        let query = "INSERT INTO nicks VALUES (?1, ?2, ?3) \
            ON CONFLICT DO UPDATE SET name = ?2, color = ?3";
        self.0.execute(query, params![key, name, color]).map(drop)
    }

    /// Os convites que ainda valem.
    pub fn invites(&self, now: u64) -> Answer<Vec<Invitation>> {
        self.0.execute("DELETE FROM invites WHERE until < ? OR left < 1", [signed(now)])?;
        let query = "SELECT code, by, name, until, left, grade FROM invites ORDER BY rowid";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let key = row.get::<_, String>(1)?.parse().unwrap_or(PublicKey([0; 32]));
            Ok(Invitation {
                code: row.get(0)?,
                by: Named { key, name: row.get(2)? },
                until: row.get::<_, Option<i64>>(3)?.map(i64::unsigned_abs),
                left: row.get(4)?,
                grade: row.get(5)?,
            })
        })?;
        rows.collect()
    }

    pub fn add_invite(&self, it: &Invitation) -> Answer<()> {
        let until = it.until.map(signed);
        let values = params![it.code, it.by.key.to_string(), it.by.name, until, it.left, it.grade];
        self.0.execute("INSERT INTO invites VALUES (?, ?, ?, ?, ?, ?)", values).map(drop)
    }

    pub fn use_invite(&self, code: &str) -> Answer<()> {
        self.0.execute("UPDATE invites SET left = left - 1 WHERE code = ?", [code]).map(drop)
    }

    pub fn drop_invite(&self, code: &str) -> Answer<bool> {
        Ok(self.0.execute("DELETE FROM invites WHERE code = ?", [code])? > 0)
    }

    /// Para onde vai quem fica parado. Um canal que já não existe não conta.
    pub fn rest(&self) -> Answer<Option<Rest>> {
        let rest = self.fact(REST)?.and_then(|text| serde_json::from_str::<Rest>(&text).ok());
        let Some(rest) = rest else { return Ok(None) };
        let query = "SELECT EXISTS (SELECT 1 FROM voices WHERE id = ?)";
        let is_there: bool = self.0.query_row(query, [rest.voice], |row| row.get(0))?;
        Ok(is_there.then_some(rest))
    }

    pub fn set_rest(&self, rest: Option<Rest>) -> Answer<()> {
        let text = rest.and_then(|rest| serde_json::to_string(&rest).ok());
        self.set_fact(REST, &text.unwrap_or_default())
    }

    /// O que está no megafone.
    pub fn shout(&self) -> Answer<Option<Shout>> {
        Ok(self.fact(SHOUT)?.and_then(|text| serde_json::from_str(&text).ok()))
    }

    pub fn set_shout(&self, shout: Option<&Shout>) -> Answer<()> {
        let text = shout.and_then(|shout| serde_json::to_string(shout).ok());
        self.set_fact(SHOUT, &text.unwrap_or_default())
    }

    /// Quem usa a segunda verificação.
    pub fn guarded(&self) -> Answer<Vec<PublicKey>> {
        let mut query = self.0.prepare_cached("SELECT key FROM guards")?;
        let rows = query.query_map([], |row| row.get::<_, String>(0))?;
        let all: Vec<_> = rows.collect::<Answer<_>>()?;
        Ok(all.iter().filter_map(|key| key.parse().ok()).collect())
    }

    /// Guarda uma mensagem fechada. Falso se a pessoa já deixou demais.
    pub fn add_letter(&self, letter: &Letter, to: PublicKey, now: u64) -> Answer<bool> {
        let author = letter.from.to_string();
        let query = "SELECT count(*) FROM letters WHERE author = ?";
        let count: u32 = self.0.query_row(query, [&author], |row| row.get(0))?;
        if count >= Letter::MOST_EACH {
            return Ok(false);
        }
        let query = "INSERT OR IGNORE INTO letters (mark, at, author, whose, sealed) \
            VALUES (?, ?, ?, ?, ?)";
        let row = params![letter.mark, signed(now), author, to.to_string(), letter.sealed];
        self.0.execute(query, row)?;
        Ok(true)
    }

    /// As primeiras que esperam por esta pessoa.
    pub fn letters(&self, key: PublicKey, most: u32) -> Answer<Vec<Letter>> {
        let query = "SELECT author, mark, sealed FROM letters \
            WHERE whose = ? AND sealed IS NOT NULL ORDER BY id LIMIT ?";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map(params![key.to_string(), most], |row| {
            Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?))
        })?;
        let all: Vec<_> = rows.collect::<Answer<_>>()?;
        let all = all.into_iter().filter_map(|(from, mark, sealed)| {
            Some(Letter { from: from.parse().ok()?, mark, sealed })
        });
        Ok(all.collect())
    }

    /// As que esta pessoa deixou, e se já chegaram.
    pub fn letters_by(&self, key: PublicKey) -> Answer<Vec<(String, bool)>> {
        let query = "SELECT mark, sealed IS NULL FROM letters WHERE author = ? ORDER BY id";
        let mut query = self.0.prepare_cached(query)?;
        query.query_map([key.to_string()], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// Chegou: o conteúdo some, e fica só o aviso para quem a escreveu. Devolve quem foi.
    pub fn take_letter(&self, key: PublicKey, mark: &str) -> Answer<Option<PublicKey>> {
        let query =
            "UPDATE letters SET sealed = NULL WHERE whose = ? AND mark = ? RETURNING author";
        let author = self.0.query_row(query, [&key.to_string(), mark], |row| row.get(0));
        Ok(author.optional()?.and_then(|author: String| author.parse().ok()))
    }

    /// Quem a deixou desistiu, ou já soube que ela chegou. Devolve para quem era, se ela esperava.
    pub fn drop_letter(&self, key: PublicKey, mark: &str) -> Answer<Option<PublicKey>> {
        let query = "DELETE FROM letters WHERE author = ? AND mark = ? RETURNING whose";
        let whose = self.0.query_row(query, [&key.to_string(), mark], |row| row.get(0));
        Ok(whose.optional()?.and_then(|whose: String| whose.parse().ok()))
    }

    /// Os computadores que podem usar esta conta, se ela tiver uma lista.
    pub fn roster(&self, key: PublicKey) -> Answer<Option<Roster>> {
        let query = "SELECT roster FROM rosters WHERE key = ?";
        let text = self.0.query_row(query, [key.to_string()], |row| row.get::<_, String>(0));
        Ok(text.optional()?.and_then(|text| serde_json::from_str(&text).ok()))
    }

    /// Com que se escreve fechado a esta pessoa, assinado por ela.
    pub fn set_card(&self, card: &Approach) -> Answer<()> {
        let text = serde_json::to_string(card).unwrap_or_default();
        let query = "INSERT OR REPLACE INTO cards VALUES (?, ?)";
        self.0.execute(query, params![card.key.to_string(), text]).map(drop)
    }

    pub fn card(&self, key: PublicKey) -> Answer<Option<Approach>> {
        let query = "SELECT card FROM cards WHERE key = ?";
        let card = self.0.query_row(query, [key.to_string()], |row| row.get::<_, String>(0));
        Ok(card.optional()?.and_then(|card| serde_json::from_str(&card).ok()))
    }

    pub fn set_roster(&self, key: PublicKey, roster: &Roster) -> Answer<()> {
        let text = serde_json::to_string(roster).unwrap_or_default();
        let query = "INSERT OR REPLACE INTO rosters VALUES (?, ?)";
        self.0.execute(query, params![key.to_string(), text]).map(drop)
    }

    /// `device` já é um resumo: quem lê o banco não consegue se passar por ele.
    pub fn knows_device(&self, key: PublicKey, device: &str) -> Answer<bool> {
        let query = "SELECT EXISTS (SELECT 1 FROM devices WHERE key = ? AND device = ?)";
        self.0.query_row(query, [&key.to_string(), device], |row| row.get(0))
    }

    /// Fica com os mais novos.
    pub fn add_device(&self, key: PublicKey, device: &str, now: u64) -> Answer<()> {
        let key = key.to_string();
        let query = "INSERT OR REPLACE INTO devices VALUES (?, ?, ?)";
        self.0.execute(query, params![key, device, signed(now)])?;
        let query = "DELETE FROM devices WHERE key = ?1 AND device NOT IN \
            (SELECT device FROM devices WHERE key = ?1 ORDER BY since DESC LIMIT 10)";
        self.0.execute(query, [key]).map(drop)
    }

    pub fn drop_channel(&self, id: i64) -> Answer<()> {
        self.set_sign(Sign::Text(id), None)?;
        self.drop_doors(Kind::Text, id)?;
        // Um por um, para a busca também esquecer.
        self.0.execute("DELETE FROM messages WHERE channel = ?", [id])?;
        self.0.execute("DELETE FROM channels WHERE id = ?", [id]).map(drop)
    }

    /// Guarda a mensagem, e devolve a que já havia se ela chegar de novo.
    pub fn say(
        &mut self,
        (author, name): (PublicKey, &str),
        post: &Post,
        whose: Option<PublicKey>,
        now: u64,
    ) -> Answer<(Said, bool)> {
        let key = author.to_string();
        let work = self.0.transaction()?;
        let query = "SELECT id FROM messages WHERE author = ? AND signature = ?";
        let old = work.query_row(query, [&key, &post.signature], |row| row.get(0)).optional()?;
        let id = match old {
            Some(id) => id,
            None => {
                let query = "INSERT INTO messages \
                    (channel, author, name, at, arrived, text, signature, whose) \
                    VALUES (?, ?, ?, ?, ?, ?, ?, ?)";
                let (at, now) = (signed(post.at), signed(now));
                let Post { channel, text, signature, .. } = post;
                let whose = whose.map(|it| it.to_string());
                work.execute(query, params![channel, key, name, at, now, text, signature, whose])?;
                let id = work.last_insert_rowid();
                for (position, file) in post.files.iter().enumerate() {
                    let query = "INSERT INTO attached VALUES (?, ?, ?, ?)";
                    work.execute(query, params![id, position, file.sha256, file.name])?;
                }
                for (position, sha256) in post.small.iter().flat_map(|it| it.all.iter().enumerate())
                {
                    if !sha256.is_empty() {
                        let signature = post.small.as_ref().map(|it| it.signature.as_str());
                        let query = "INSERT INTO smalls VALUES (?, ?, ?, ?)";
                        work.execute(query, params![id, position, sha256, signature])?;
                    }
                }
                if let Some(Reply { to, of, signature }) = &post.reply {
                    let query = "INSERT INTO replies VALUES (?, ?, ?, ?)";
                    work.execute(query, params![id, to, of, signature])?;
                }
                if let Some(poll) = &post.poll {
                    let poll = serde_json::to_string(poll).unwrap_or_default();
                    let query = "INSERT INTO polls (message, poll) VALUES (?, ?)";
                    work.execute(query, params![id, poll])?;
                }
                id
            }
        };
        work.commit()?;
        let said = self.said(id)?.ok_or(rusqlite::Error::QueryReturnedNoRows)?;
        Ok((said, old.is_none()))
    }

    /// A mensagem, com a que ela responde.
    fn read(&self, row: &Row<'_>) -> Answer<Option<Said>> {
        let Some(mut said) = self.read_alone(row)? else { return Ok(None) };
        if let Some(reply) = &said.post.reply {
            let query = "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
                WHERE id = ?";
            let mut query = self.0.prepare_cached(query)?;
            let quoted = query.query_row([reply.to], |row| self.read_alone(row)).optional()?;
            said.quoted = quoted.flatten().map(Box::new);
        }
        Ok(Some(said))
    }

    fn reply_of(&self, id: i64) -> Answer<Option<Reply>> {
        let query = "SELECT target, of, signature FROM replies WHERE message = ?";
        let mut query = self.0.prepare_cached(query)?;
        let reply = query.query_row([id], |row| {
            Ok(Reply { to: row.get(0)?, of: row.get(1)?, signature: row.get(2)? })
        });
        reply.optional()
    }

    /// A enquete desta mensagem, e como ela está.
    pub fn poll(&self, id: i64) -> Answer<Option<(Poll, Tally)>> {
        let mut query =
            self.0.prepare_cached("SELECT poll, closed FROM polls WHERE message = ?")?;
        let poll = query.query_row([id], |row| {
            Ok((serde_json::from_str(&row.get::<_, String>(0)?).ok(), row.get::<_, i64>(1)? != 0))
        });
        let Some((Some(poll), closed)) = poll.optional()? else { return Ok(None) };
        let query = "SELECT key, options FROM votes WHERE message = ? ORDER BY rowid";
        let mut query = self.0.prepare_cached(query)?;
        let votes = query.query_map([id], |row| {
            let options = serde_json::from_str(&row.get::<_, String>(1)?).unwrap_or_default();
            Ok(row.get::<_, String>(0)?.parse().ok().map(|key| (key, options)))
        })?;
        let votes = votes.filter_map(Transposed::transpose_answer).collect::<Answer<_>>()?;
        Ok(Some((poll, Tally { votes, closed })))
    }

    pub fn vote(&self, id: i64, who: PublicKey, options: &[u8]) -> Answer<()> {
        let who = who.to_string();
        if options.is_empty() {
            let query = "DELETE FROM votes WHERE message = ? AND key = ?";
            return self.0.execute(query, params![id, who]).map(drop);
        }
        let options = serde_json::to_string(options).unwrap_or_default();
        let query = "INSERT INTO votes VALUES (?, ?, ?) \
            ON CONFLICT DO UPDATE SET options = excluded.options";
        self.0.execute(query, params![id, who, options]).map(drop)
    }

    pub fn close_poll(&self, id: i64) -> Answer<()> {
        self.0.execute("UPDATE polls SET closed = 1 WHERE message = ?", [id]).map(drop)
    }

    fn is_pinned(&self, id: i64) -> Answer<bool> {
        self.0.prepare_cached("SELECT 1 FROM pins WHERE message = ?")?.exists([id])
    }

    /// Falso se já estava assim.
    pub fn pin(&self, id: i64, on: bool, now: u64) -> Answer<bool> {
        let changed = if on {
            let query = "INSERT INTO pins VALUES (?, ?) ON CONFLICT DO NOTHING";
            self.0.execute(query, params![id, signed(now)])?
        } else {
            self.0.execute("DELETE FROM pins WHERE message = ?", [id])?
        };
        Ok(changed > 0)
    }

    /// As fixadas de um canal, a última fixada primeiro.
    pub fn pins(&self, channel: i64, eyes: Eyes) -> Answer<Vec<Said>> {
        let query = "SELECT id, channel, author, name, messages.at, text, signature, whose \
            FROM messages JOIN pins ON message = id WHERE channel = ?1 \
            AND (whose IS NULL OR ?2 OR whose = ?3) \
            ORDER BY pins.at DESC, id DESC";
        let mut query = self.0.prepare_cached(query)?;
        let values = params![channel, eyes.all, eyes.key.to_string()];
        let rows = query.query_map(values, |row| self.read(row))?;
        rows.filter_map(Transposed::transpose_answer).collect()
    }

    pub fn sounds(&self) -> Answer<Vec<Sound>> {
        let query = "SELECT id, name, sha256 FROM sounds ORDER BY name COLLATE NOCASE, id";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            Ok(Sound { id: row.get(0)?, name: row.get(1)?, sha256: row.get(2)? })
        })?;
        rows.collect()
    }

    pub fn add_sound(&self, name: &str, sha256: &str) -> Answer<()> {
        let query = "INSERT INTO sounds (name, sha256) VALUES (?, ?)";
        self.0.execute(query, [name, sha256]).map(drop)
    }

    pub fn drop_sound(&self, id: i64) -> Answer<()> {
        self.0.execute("DELETE FROM sounds WHERE id = ?", [id]).map(drop)
    }

    /// Devolve o número dela.
    pub fn add_report(&self, report: &Report) -> Answer<i64> {
        let text = serde_json::to_string(report).unwrap_or_default();
        let (by, about) = (report.by.key.to_string(), report.about.key.to_string());
        let query = "INSERT INTO reports (at, by, about, report) VALUES (?, ?, ?, ?)";
        self.0.execute(query, params![signed(report.at), by, about, text])?;
        Ok(self.0.last_insert_rowid())
    }

    /// O contexto de uma denúncia. Continua depois de encerrada, para quem denunciou o levar à equipe do Nekoyobu.
    pub fn set_case(&self, id: i64, channel: i64, scene: &Scene) -> Answer<()> {
        let query = "INSERT INTO cases (id, channel, until, is_whole, scene) VALUES (?, ?, ?, ?, ?) \
            ON CONFLICT (id) DO UPDATE SET is_whole = excluded.is_whole, scene = excluded.scene";
        let text = serde_json::to_string(scene).unwrap_or_default();
        let values = params![id, channel, signed(scene.until), scene.is_whole, text];
        self.0.execute(query, values).map(drop)
    }

    pub fn case(&self, id: i64) -> Answer<Option<Scene>> {
        let query = "SELECT scene FROM cases WHERE id = ?";
        let scene = self.0.query_row(query, [id], |row| row.get::<_, String>(0)).optional()?;
        Ok(scene.and_then(|it| serde_json::from_str(&it).ok()))
    }

    /// Os que esperavam o que viria depois, e já dá para completar.
    pub fn ripe_cases(&self, now: u64) -> Answer<Vec<(i64, i64)>> {
        let query = "SELECT id, channel FROM cases WHERE is_whole = 0 AND until <= ? LIMIT 50";
        let mut query = self.0.prepare_cached(query)?;
        query.query_map([signed(now)], |row| Ok((row.get(0)?, row.get(1)?)))?.collect()
    }

    /// O que foi dito neste canal entre estas horas, para estes olhos.
    pub fn between(&self, channel: i64, (from, to): (u64, u64), eyes: Eyes) -> Answer<Vec<Said>> {
        let query = "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
            WHERE channel = ?1 AND at BETWEEN ?2 AND ?3 AND (whose IS NULL OR ?4 OR whose = ?5) \
            ORDER BY id LIMIT 2000";
        let mut query = self.0.prepare_cached(query)?;
        let values = params![channel, signed(from), signed(to), eyes.all, eyes.key.to_string()];
        let rows = query.query_map(values, |row| self.read_alone(row))?;
        rows.filter_map(Transposed::transpose_answer).collect()
    }

    /// Em aberto, da mais nova à mais antiga.
    pub fn reports(&self) -> Answer<Vec<Report>> {
        let query = "SELECT id, report FROM reports ORDER BY id DESC LIMIT 200";
        let mut query = self.0.prepare_cached(query)?;
        let rows = query.query_map([], |row| {
            let report = serde_json::from_str::<Report>(&row.get::<_, String>(1)?).ok();
            let id = row.get(0)?;
            Ok(report.map(|report| Report { id, ..report }))
        })?;
        rows.filter_map(Transposed::transpose_answer).collect()
    }

    pub fn drop_report(&self, id: i64) -> Answer<()> {
        self.0.execute("DELETE FROM reports WHERE id = ?", [id]).map(drop)
    }

    /// As versões pequenas das imagens de uma mensagem.
    fn small_of(&self, id: i64, files: usize) -> Answer<Option<Smalls>> {
        let query = "SELECT position, sha256, signature FROM smalls WHERE message = ?";
        let mut query = self.0.prepare_cached(query)?;
        let mut smalls: Option<Smalls> = None;
        let mut rows = query.query([id])?;
        while let Some(row) = rows.next()? {
            let new = || Smalls { all: vec![String::new(); files], signature: String::new() };
            let smalls = smalls.get_or_insert_with(new);
            if let Some(small) = smalls.all.get_mut(row.get::<_, usize>(0)?) {
                *small = row.get(1)?;
            }
            smalls.signature = row.get(2)?;
        }
        Ok(smalls)
    }

    fn read_alone(&self, row: &Row<'_>) -> Answer<Option<Said>> {
        let id = row.get(0)?;
        let (poll, tally) = self.poll(id)?.unzip();
        let (reply, pinned) = (self.reply_of(id)?, self.is_pinned(id)?);
        let query = "SELECT sha256, name, size FROM attached JOIN files USING (sha256) \
            WHERE message = ? ORDER BY position";
        let mut query = self.0.prepare_cached(query)?;
        let files = query.query_map([id], |row| {
            let size = row.get::<_, i64>(2)?.unsigned_abs();
            Ok(Attached { sha256: row.get(0)?, name: row.get(1)?, size })
        })?;
        let files = files.collect::<Answer<Vec<_>>>()?;
        let small = self.small_of(id, files.len())?;
        let author: Option<PublicKey> = row.get::<_, String>(2)?.parse().ok();
        let post = Post {
            channel: row.get(1)?,
            at: row.get::<_, i64>(4)?.unsigned_abs(),
            text: row.get(5)?,
            files,
            signature: row.get(6)?,
            reply,
            poll,
            to: None,
            small,
        };
        let whose = row.get::<_, Option<String>>(7)?;
        // Uma chave estragada não abre a mensagem a todos.
        let whose = whose.map(|it| it.parse().unwrap_or(PublicKey([0; 32])));
        let reactions = self.reactions(id)?;
        let name = row.get(3)?;
        let query = "SELECT link, title, picture, signature FROM previews WHERE message = ?";
        let mut query = self.0.prepare_cached(query)?;
        let preview = query.query_row([id], |row| {
            let (link, title) = (row.get(0)?, row.get(1)?);
            Ok(LinkPreview { link, title, picture: row.get(2)?, signature: row.get(3)? })
        });
        let preview = preview.optional()?;
        let edit = self.edits(id, 1)?.pop();
        let quoted = None;
        Ok(author.map(|author| Said {
            id,
            author,
            name,
            post,
            preview,
            edit,
            quoted,
            pinned,
            tally,
            whose,
            reactions,
        }))
    }

    /// Os últimos textos que a mensagem teve depois do primeiro, do mais antigo ao de agora.
    pub fn edits(&self, message: i64, most: usize) -> Answer<Vec<Edit>> {
        let query =
            "SELECT at, text, signature FROM edits WHERE message = ? ORDER BY id DESC LIMIT ?";
        let mut query = self.0.prepare_cached(query)?;
        let all = query.query_map(params![message, most], |row| {
            let at = row.get::<_, i64>(0)?.unsigned_abs();
            Ok(Edit { at, text: row.get(1)?, signature: row.get(2)? })
        })?;
        let mut all: Vec<_> = all.collect::<Answer<_>>()?;
        all.reverse();
        Ok(all)
    }

    /// Dá outro texto à mensagem. Os anteriores ficam. A prévia de um link que saiu dela some.
    pub fn edit(&self, message: i64, edit: &Edit) -> Answer<()> {
        let Edit { at, text, signature } = edit;
        let work = self.0.unchecked_transaction()?;
        let query = "INSERT INTO edits (message, at, text, signature) VALUES (?, ?, ?, ?)";
        work.execute(query, params![message, signed(*at), text, signature])?;
        let query = "DELETE FROM previews WHERE message = ?1 AND instr(?2, link) = 0";
        work.execute(query, params![message, text])?;
        work.commit()
    }

    /// A mensagem com este número.
    pub fn said(&self, id: i64) -> Answer<Option<Said>> {
        let query = "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
            WHERE id = ?";
        let mut query = self.0.prepare_cached(query)?;
        Ok(query.query_row([id], |row| self.read(row)).optional()?.flatten())
    }

    /// Uma página, da mais antiga à mais nova, e se há outras antes.
    pub fn page(&self, channel: i64, before: Option<i64>, eyes: Eyes) -> Answer<(Vec<Said>, bool)> {
        let query = "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
            WHERE channel = ?1 AND id < ?2 AND (whose IS NULL OR ?4 OR whose = ?5) \
            ORDER BY id DESC LIMIT ?3";
        let mut query = self.0.prepare_cached(query)?;
        let (before, key) = (before.unwrap_or(i64::MAX), eyes.key.to_string());
        let values = params![channel, before, PAGE + 1, eyes.all, key];
        let rows = query.query_map(values, |row| self.read(row))?;
        let mut all: Vec<_> = rows.collect::<Answer<Vec<_>>>()?;
        let more = all.len() > PAGE;
        all.truncate(PAGE);
        all.reverse();
        Ok((all.into_iter().flatten().collect(), more))
    }

    /// Quantas há depois de uma e antes de outra, sem as desta pessoa. Para em `most`.
    pub fn count(
        &self,
        channel: i64,
        (after, before): (i64, i64),
        eyes: Eyes,
        most: u32,
    ) -> Answer<u32> {
        let query = "SELECT count(*) FROM (SELECT 1 FROM messages \
            WHERE channel = ?1 AND id > ?2 AND id < ?3 AND author != ?5 \
            AND (whose IS NULL OR ?4 OR whose = ?5) LIMIT ?6)";
        let values = params![channel, after, before, eyes.all, eyes.key.to_string(), most];
        self.0.prepare_cached(query)?.query_row(values, |row| row.get(0))
    }

    /// As mais novas com todas estas palavras, ou com o começo delas.
    pub fn search(&self, text: &str, channels: &[i64], eyes: Eyes) -> Answer<Vec<Said>> {
        // Entre aspas, nada do que a pessoa digitar vira comando da busca.
        let words = text.split(|letter: char| !letter.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty()).take(8);
        let words: Vec<_> = words.map(|word| format!("\"{word}\"*")).collect();
        if words.is_empty() {
            return Ok(Vec::new());
        }
        let query = "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
            WHERE id IN (SELECT rowid FROM words WHERE words MATCH ?1) \
            AND channel IN (SELECT value FROM json_each(?2)) \
            AND (whose IS NULL OR ?4 OR whose = ?5) ORDER BY id DESC LIMIT ?3";
        let mut query = self.0.prepare_cached(query)?;
        let channels = serde_json::to_string(channels).unwrap_or_default();
        let values = params![words.join(" "), channels, PAGE, eyes.all, eyes.key.to_string()];
        let rows = query.query_map(values, |row| self.read(row))?;
        rows.filter_map(Transposed::transpose_answer).collect()
    }

    /// Como [`Self::search`], com mais o que escolher. Sem palavras, todas servem.
    pub fn sift(
        &self,
        text: &str,
        sieve: &Sieve,
        channels: &[i64],
        eyes: Eyes,
    ) -> Answer<(Vec<Said>, bool)> {
        const PICTURE: &str = "(lower(name) LIKE '%.png' OR lower(name) LIKE '%.jpg' \
            OR lower(name) LIKE '%.jpeg' OR lower(name) LIKE '%.webp' OR lower(name) LIKE '%.gif')";
        let words = text.split(|letter: char| !letter.is_alphanumeric());
        let words = words.filter(|word| !word.is_empty()).take(8);
        let words: Vec<_> = words.map(|word| format!("\"{word}\"*")).collect();
        let mut query =
            "SELECT id, channel, author, name, at, text, signature, whose FROM messages \
            WHERE channel IN (SELECT value FROM json_each(?2)) \
            AND (?1 = '' OR id IN (SELECT rowid FROM words WHERE words MATCH ?1)) \
            AND (whose IS NULL OR ?4 OR whose = ?5) AND (?6 IS NULL OR author = ?6) \
            AND arrived >= ?7 AND id < ?8"
                .to_owned();
        query += &match sieve.sort {
            None => String::new(),
            Some(Sort::Link) => {
                " AND coalesce((SELECT text FROM edits WHERE message = messages.id \
                ORDER BY id DESC LIMIT 1), text) LIKE '%http%://%'"
                    .to_owned()
            }
            Some(sort) => {
                let not = if sort == Sort::Picture { "" } else { "NOT " };
                format!(
                    " AND EXISTS (SELECT 1 FROM attached \
                    WHERE message = messages.id AND {not}{PICTURE})"
                )
            }
        };
        query += " ORDER BY id DESC LIMIT ?3";
        let mut query = self.0.prepare_cached(&query)?;
        let channels = serde_json::to_string(channels).unwrap_or_default();
        let values = params![
            // Uma busca vazia é um erro para o índice, mesmo sem ser usada.
            if words.is_empty() { String::new() } else { words.join(" ") },
            channels,
            PAGE + 1,
            eyes.all,
            eyes.key.to_string(),
            sieve.author.map(|author| author.to_string()),
            signed(sieve.since.unwrap_or(0)),
            sieve.before.unwrap_or(i64::MAX),
        ];
        let rows = query.query_map(values, |row| self.read(row))?;
        let mut all: Vec<Said> =
            rows.filter_map(Transposed::transpose_answer).collect::<Answer<_>>()?;
        let more = all.len() > PAGE;
        all.truncate(PAGE);
        Ok((all, more))
    }

    /// A mensagem com esta assinatura, o canal dela e o texto de agora.
    pub fn signed_by(&self, author: PublicKey, of: &str) -> Answer<Option<(i64, i64, String)>> {
        let query = "SELECT id, channel, coalesce((SELECT text FROM edits WHERE message = messages.id \
            ORDER BY id DESC LIMIT 1), text) FROM messages WHERE author = ? AND signature = ?";
        let found = self.0.query_row(query, [&author.to_string(), of], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        });
        found.optional()
    }

    /// Uma só por mensagem. Falso se ela já tinha.
    pub fn set_preview(&self, message: i64, preview: &LinkPreview) -> Answer<bool> {
        let LinkPreview { link, title, picture, signature } = preview;
        let query = "INSERT INTO previews VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING";
        Ok(self.0.execute(query, params![message, link, title, picture, signature])? > 0)
    }

    /// De quem é, em que canal, e quem mais a vê, se não são todos.
    pub fn whose(&self, id: i64) -> Answer<Option<(PublicKey, i64, Option<PublicKey>)>> {
        let query = "SELECT author, channel, whose FROM messages WHERE id = ?";
        let found = self.0.query_row(query, [id], |row| {
            let author: Option<PublicKey> = row.get::<_, String>(0)?.parse().ok();
            Ok((author, row.get(1)?, row.get::<_, Option<String>>(2)?))
        });
        let found = found.optional()?.and_then(|(author, channel, whose)| {
            let whose = whose.map(|it| it.parse().unwrap_or(PublicKey([0; 32])));
            Some((author?, channel, whose))
        });
        Ok(found)
    }

    pub fn delete(&self, id: i64) -> Answer<()> {
        self.0.execute("DELETE FROM messages WHERE id = ?", [id]).map(drop)
    }

    /// Tudo o que esta pessoa escreveu: as mensagens e os canais delas.
    pub fn erase(&self, author: PublicKey) -> Answer<Vec<Gone>> {
        self.0.execute("DELETE FROM votes WHERE key = ?", [author.to_string()])?;
        self.0.execute("DELETE FROM reactions WHERE key = ?", [author.to_string()])?;
        let mut query =
            self.0.prepare("DELETE FROM messages WHERE author = ? RETURNING id, channel, whose")?;
        query.query_map([author.to_string()], gone)?.collect()
    }

    pub fn has_file(&self, sha256: &str) -> Answer<Option<u64>> {
        let query = "SELECT size FROM files WHERE sha256 = ?";
        let size = self.0.query_row(query, [sha256], |row| row.get::<_, i64>(0)).optional()?;
        Ok(size.map(i64::unsigned_abs))
    }

    pub fn add_file(&self, sha256: &str, size: u64, now: u64) -> Answer<()> {
        let query = "INSERT INTO files VALUES (?, ?, ?) ON CONFLICT DO UPDATE SET arrived = excluded.arrived";
        self.0.execute(query, params![sha256, signed(size), signed(now)]).map(drop)
    }

    /// Fica na conta de quem o trouxe primeiro.
    pub fn bring(&self, sha256: &str, key: PublicKey) -> Answer<()> {
        let query = "INSERT INTO brought VALUES (?, ?) ON CONFLICT DO NOTHING";
        self.0.execute(query, params![sha256, key.to_string()]).map(drop)
    }

    /// Quanto do espaço é desta pessoa.
    pub fn brought_by(&self, key: PublicKey) -> Answer<u64> {
        let query =
            "SELECT coalesce(sum(size), 0) FROM files JOIN brought USING (sha256) WHERE key = ?";
        let sum = self.0.query_row(query, [key.to_string()], |row| row.get::<_, i64>(0));
        sum.map(i64::unsigned_abs)
    }

    /// Os que já estavam aqui antes desta conta existir, pela mensagem mais antiga que os cita.
    fn remember_bringers(&self) -> Answer<()> {
        let query = "INSERT OR IGNORE INTO brought (sha256, key)
            SELECT attached.sha256, messages.author FROM attached
            JOIN messages ON messages.id = attached.message
            WHERE NOT EXISTS (SELECT 1 FROM brought WHERE brought.sha256 = attached.sha256)
            ORDER BY messages.id";
        self.0.execute(query, []).map(drop)
    }

    pub fn used(&self) -> Answer<u64> {
        let query = "SELECT coalesce(sum(size), 0) FROM files";
        self.0.query_row(query, [], |row| row.get::<_, i64>(0)).map(i64::unsigned_abs)
    }

    /// O que passou do prazo do canal.
    pub fn expire(&self, now: u64) -> Answer<Vec<Gone>> {
        let old = signed(now.saturating_sub(Record::DAYS * DAY));
        self.0.execute(
            "DELETE FROM log WHERE at < ? OR id <= (SELECT max(id) FROM log) - 50000",
            [old],
        )?;
        let old = signed(now.saturating_sub(Report::DAYS * DAY));
        self.0.execute("DELETE FROM reports WHERE at < ?", [old])?;
        let old = signed(now.saturating_sub(30 * DAY));
        let query = "DELETE FROM cases WHERE until < ? AND id NOT IN (SELECT id FROM reports)";
        self.0.execute(query, [old])?;
        let old = signed(now.saturating_sub(Letter::DAYS * DAY));
        self.0.execute("DELETE FROM letters WHERE at < ?", [old])?;
        let query = "DELETE FROM messages WHERE id IN (SELECT messages.id FROM messages \
            JOIN channels ON channels.id = channel \
            WHERE arrived < ?1 - keep_days * ?2) RETURNING id, channel, whose";
        let mut query = self.0.prepare(query)?;
        query.query_map([signed(now), signed(DAY)], gone)?.collect()
    }

    /// Esquece os arquivos que nenhuma mensagem cita, e diz quais eram. Um que acabou de chegar
    /// ainda pode ser citado.
    pub fn drop_loose_files(&self, now: u64, patience: u64) -> Answer<Vec<String>> {
        let query = "DELETE FROM files WHERE arrived <= ? \
            AND sha256 NOT IN (SELECT sha256 FROM attached UNION SELECT sha256 FROM smalls \
            UNION SELECT still FROM faces \
            UNION SELECT motion FROM faces WHERE motion IS NOT NULL \
            UNION SELECT still FROM banners \
            UNION SELECT motion FROM banners WHERE motion IS NOT NULL \
            UNION SELECT still FROM effects \
            UNION SELECT motion FROM effects WHERE motion IS NOT NULL \
            UNION SELECT still FROM signs \
            UNION SELECT motion FROM signs WHERE motion IS NOT NULL \
            UNION SELECT picture FROM previews WHERE picture IS NOT NULL \
            UNION SELECT sha256 FROM sounds \
            UNION SELECT value FROM facts WHERE name IN ('imagem', 'imagem-animada')) \
            RETURNING sha256";
        let mut query = self.0.prepare(query)?;
        let rows = query.query_map([signed(now.saturating_sub(patience))], |row| row.get(0))?;
        rows.collect()
    }
}

fn gone(row: &Row<'_>) -> Answer<Gone> {
    let whose = row.get::<_, Option<String>>(2)?;
    let whose = whose.map(|it| it.parse().unwrap_or(PublicKey([0; 32])));
    Ok((row.get(0)?, row.get(1)?, whose))
}

/// Uma linha estragada não esconde as outras.
trait Transposed<T> {
    fn transpose_answer(self) -> Option<Answer<T>>;
}

impl<T> Transposed<T> for Answer<Option<T>> {
    fn transpose_answer(self) -> Option<Answer<T>> {
        self.transpose()
    }
}
