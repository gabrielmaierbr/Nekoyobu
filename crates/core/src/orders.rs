//! Cuidar de um servidor pelo que se escreve: `/ban @Ana 7d motivo`. Aqui só se entende o pedido, e com ele o que
//! o servidor já sabe fazer. Quem diz se pode é sempre o servidor.
//!
//! Os nomes valem nos três idiomas, seja qual for o da pessoa.

use nekoyobu_hub::{
    ABOUT, Ask, Brief, Channel, Deed, Member, Mode, Penalty, Power, Role, Sentence, State, version,
};
use nekoyobu_i18n::{Language, OrderTexts, Texts};
use nekoyobu_network::{PublicKey, code};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Ban,
    /// Bane, e apaga o que a pessoa escreveu.
    Wipe,
    Unban,
    Kick,
    Mute,
    Pardon,
    Warn,
    Slow,
    Move,
    Nick,
    Grade,
    Pin,
    /// Um lembrete só para a administração.
    Brief,
    Shout,
    Close,
    Open,
    History,
    Info,
}

/// O que vem depois do nome do comando.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Who,
    Time,
    Why,
    Channel,
    Grade,
    Name,
    Text,
}

struct Order {
    kind: Kind,
    /// Em português, inglês e espanhol, e depois outros jeitos de dizer o mesmo.
    names: &'static [&'static str],
    parts: &'static [Part],
    about: fn(&OrderTexts) -> &'static str,
}

/// Todos, na ordem em que a lista os mostra.
#[rustfmt::skip]
const ORDERS: &[Order] = &[
    Order { kind: Kind::Warn, names: &["avisar", "warn", "avisar"], parts: &[Part::Who, Part::Why], about: |t| t.warn },
    Order { kind: Kind::Mute, names: &["silenciar", "mute", "silenciar"], parts: &[Part::Who, Part::Time, Part::Why], about: |t| t.mute },
    Order { kind: Kind::Pardon, names: &["perdoar", "unmute", "perdonar", "pardon"], parts: &[Part::Who], about: |t| t.pardon },
    Order { kind: Kind::Kick, names: &["expulsar", "kick", "expulsar"], parts: &[Part::Who, Part::Why], about: |t| t.kick },
    Order { kind: Kind::Ban, names: &["ban", "ban", "ban", "banir", "banear"], parts: &[Part::Who, Part::Time, Part::Why], about: |t| t.ban },
    Order { kind: Kind::Wipe, names: &["dban", "dban", "dban"], parts: &[Part::Who, Part::Time, Part::Why], about: |t| t.wipe },
    Order { kind: Kind::Unban, names: &["desbanir", "unban", "desbanear"], parts: &[Part::Who], about: |t| t.unban },
    Order { kind: Kind::History, names: &["historico", "history", "historial", "histórico"], parts: &[Part::Who], about: |t| t.history },
    Order { kind: Kind::Info, names: &["info", "info", "info"], parts: &[Part::Who], about: |t| t.info },
    Order { kind: Kind::Move, names: &["mover", "move", "mover"], parts: &[Part::Who, Part::Channel], about: |t| t.carry },
    Order { kind: Kind::Nick, names: &["apelido", "nick", "apodo"], parts: &[Part::Who, Part::Name], about: |t| t.nick },
    Order { kind: Kind::Grade, names: &["cargo", "role", "rol"], parts: &[Part::Who, Part::Grade], about: |t| t.grade },
    Order { kind: Kind::Slow, names: &["lento", "slow", "lento", "slowmode"], parts: &[Part::Time], about: |t| t.slow },
    Order { kind: Kind::Close, names: &["trancar", "lock", "cerrar"], parts: &[], about: |t| t.close },
    Order { kind: Kind::Open, names: &["destrancar", "unlock", "abrir"], parts: &[], about: |t| t.open },
    Order { kind: Kind::Pin, names: &["fixar", "pin", "fijar"], parts: &[], about: |t| t.pin },
    Order { kind: Kind::Brief, names: &[Brief::NAMES[0], Brief::NAMES[0], Brief::NAMES[0], Brief::NAMES[1]], parts: &[Part::Text], about: |t| t.brief },
    Order { kind: Kind::Shout, names: &["megafone", "megaphone", "megafono", "megáfono", "announce"], parts: &[Part::Text], about: |t| t.shout },
];

const fn place(language: Language) -> usize {
    match language {
        Language::PortugueseBrazil => 0,
        Language::English => 1,
        Language::Spanish => 2,
    }
}

/// Um comando, para a lista que aparece enquanto se escreve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    /// Com a barra.
    pub name: String,
    /// O que vem depois.
    pub parts: String,
    pub about: &'static str,
}

/// Onde e por quem o comando é dado.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub state: &'a State,
    pub me: PublicKey,
    /// O canal de texto em que se escreve.
    pub channel: i64,
    /// A mensagem que se está respondendo.
    pub answers: Option<i64>,
}

/// O que fazer com um comando entendido.
#[derive(Debug, Clone)]
pub enum Act {
    Do(Ask),
    /// Não se desfaz: antes, pergunta.
    Sure(Ask, PublicKey),
    /// Mostra o que há sobre esta pessoa. `true`: só as punições.
    Show(PublicKey, bool),
}

/// Por que não deu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Wrong {
    /// Não há um comando com este nome.
    Unknown,
    /// Falta algo: é assim que se escreve.
    Use(String),
    Nobody,
    /// Mais de uma pessoa com este nome.
    Twins,
    NoChannel,
    NoGrade,
    NothingToPin,
    NotAllowed,
    /// O servidor precisa ser atualizado.
    OldServer,
}

impl Wrong {
    pub fn words(&self, t: &OrderTexts) -> String {
        match self {
            Self::Unknown => t.unknown.to_owned(),
            Self::Use(it) => (t.how)(it),
            Self::Nobody => t.nobody.to_owned(),
            Self::Twins => t.twins.to_owned(),
            Self::NoChannel => t.no_channel.to_owned(),
            Self::NoGrade => t.no_grade.to_owned(),
            Self::NothingToPin => t.no_pin.to_owned(),
            Self::NotAllowed => t.not_allowed.to_owned(),
            Self::OldServer => t.old_server.to_owned(),
        }
    }
}

fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// O quanto de `text` é este nome, sem olhar maiúsculas, se ele acaba ali.
fn named(text: &str, name: &str) -> Option<usize> {
    let mut rest = text.chars();
    let is_it = !name.is_empty()
        && name.chars().all(|want| {
            rest.next().is_some_and(|got| got == want || got.to_lowercase().eq(want.to_lowercase()))
        });
    let rest = rest.as_str();
    let ends = rest.chars().next().is_none_or(|it| !it.is_alphanumeric());
    (is_it && ends).then(|| text.len() - rest.len())
}

impl Order {
    fn text(&self, language: Language) -> (String, String) {
        let t = &language.texts().orders;
        let parts = self.parts.iter().map(|part| match part {
            Part::Who => t.who,
            Part::Time => t.time,
            Part::Why => t.why,
            Part::Channel => t.channel,
            Part::Grade => t.role,
            Part::Name => t.name,
            Part::Text => t.text,
        });
        (format!("/{}", self.names[place(language)]), parts.collect::<Vec<_>>().join(" "))
    }

    fn how(&self, language: Language) -> Wrong {
        let (name, parts) = self.text(language);
        Wrong::Use(format!("{name} {parts}").trim().to_owned())
    }
}

impl Scene<'_> {
    fn can(&self, power: Power) -> bool {
        self.state.can(Some(self.me), power)
    }

    fn is_new(&self) -> bool {
        version(&self.state.running) >= ABOUT
    }

    fn lets(&self, kind: Kind) -> bool {
        let is_admin = self.state.role >= Role::Admin;
        match kind {
            Kind::Wipe => self.can(Power::People) && self.can(Power::Messages),
            Kind::Ban
            | Kind::Unban
            | Kind::Kick
            | Kind::Mute
            | Kind::Pardon
            | Kind::Warn
            | Kind::Move
            | Kind::Nick
            | Kind::History
            | Kind::Info => self.can(Power::People),
            Kind::Slow | Kind::Close | Kind::Open => self.can(Power::Channels),
            Kind::Pin => self.can(Power::Messages),
            Kind::Grade | Kind::Brief => is_admin,
            Kind::Shout => is_admin && self.state.has_megaphone,
        }
    }

    /// A pessoa no começo de `text`, e o que vem depois dela. `banned`: entre as que não podem entrar.
    fn who<'t>(
        &self,
        text: &'t str,
        banned: bool,
        how: &Wrong,
    ) -> Result<(&Member, &'t str), Wrong> {
        let text = text.trim_start();
        let text = text.strip_prefix('@').unwrap_or(text);
        if text.is_empty() {
            return Err(how.clone());
        }
        let all = if banned { &self.state.banned } else { &self.state.members };
        // “Ana Clara” não é “Ana”.
        let found: Vec<_> =
            all.iter().filter_map(|it| Some((named(text, &it.name)?, it))).collect();
        let longest = found.iter().map(|(len, _)| *len).max().ok_or(Wrong::Nobody)?;
        let found: Vec<_> = found.into_iter().filter(|(len, _)| *len == longest).collect();
        let rest = &text[longest..];
        // Com o nome repetido, o começo do ID diz qual é.
        if let Some(after) = rest.strip_prefix('#') {
            let short = |key| code(key).chars().take(4).collect::<String>();
            let one = found.iter().find_map(|(_, it)| Some((named(after, &short(it.key))?, *it)));
            return one.map(|(len, it)| (it, after[len..].trim())).ok_or(Wrong::Nobody);
        }
        match found[..] {
            [(_, one)] => Ok((one, rest.trim())),
            _ => Err(Wrong::Twins),
        }
    }

    fn room(&self) -> Result<&Channel, Wrong> {
        self.state.channel(self.channel).ok_or(Wrong::NoChannel)
    }
}

/// Um prazo em segundos no começo de `text`: `30m`, `2h`, `7d`, `1sem`. E o que vem depois.
fn time(text: &str) -> Option<(u64, &str)> {
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let digits = word.len() - word.trim_start_matches(|it: char| it.is_ascii_digit()).len();
    let (count, unit) = word.split_at(digits);
    let count: u64 = count.parse().ok()?;
    let unit = match unit.to_lowercase().as_str() {
        "s" | "seg" | "sec" => 1,
        "m" | "min" => 60,
        "h" => 3600,
        "d" => 24 * 3600,
        "sem" | "w" => 7 * 24 * 3600,
        _ => return None,
    };
    Some((count.checked_mul(unit)?, rest.trim()))
}

/// O começo de um comando, ainda sem espaço.
fn typing(draft: &str) -> Option<&str> {
    draft.strip_prefix('/').filter(|it| !it.contains(char::is_whitespace))
}

/// Os comandos que esta pessoa pode dar e que começam pelo que ela já escreveu.
pub fn offer(draft: &str, scene: Scene<'_>, language: Language) -> Vec<Offer> {
    let Some(typed) = typing(draft) else { return Vec::new() };
    let typed = typed.to_lowercase();
    let fits = |order: &&Order| order.names.iter().any(|name| name.starts_with(&typed));
    let all = ORDERS.iter().filter(|order| scene.lets(order.kind)).filter(fits);
    let all = all.map(|order| {
        let (name, parts) = order.text(language);
        Offer { name, parts, about: (order.about)(&language.texts().orders) }
    });
    all.collect()
}

/// O que fazer com este texto. `None`: não é um comando, e vai como mensagem. O que só parece ser um não vai: um
/// erro de digitação contaria a todos quem se queria banir.
pub fn read(text: &str, scene: Scene<'_>, language: Language) -> Option<Result<Act, Wrong>> {
    let text = text.trim();
    let (word, rest) = text.split_once(char::is_whitespace).unwrap_or((text, ""));
    let word = word.strip_prefix('/')?;
    let order = ORDERS.iter().find(|order| order.names.iter().any(|name| same(name, word)));
    let Some(order) = order else {
        let is_staff = ORDERS.iter().any(|order| scene.lets(order.kind));
        // Com um traço no meio também: /admin-pn não pode contar a todos o que era só para a administração.
        let is_part = |part: &str| !part.is_empty() && part.chars().all(char::is_alphabetic);
        let is_word = word.split('-').all(is_part);
        return (is_staff && is_word).then_some(Err(Wrong::Unknown));
    };
    if !scene.lets(order.kind) {
        return Some(Err(Wrong::NotAllowed));
    }
    Some(act(order, rest.trim(), scene, language))
}

fn act(order: &Order, rest: &str, scene: Scene<'_>, language: Language) -> Result<Act, Wrong> {
    let (how, state) = (order.how(language), scene.state);
    let who = |banned| scene.who(rest, banned, &how);
    let punish = |penalty: Penalty, erase: bool| {
        let (member, rest) = who(false)?;
        let key = member.key;
        if key == scene.me {
            return Err(Wrong::NotAllowed);
        }
        let (hours, reason) = match time(rest).filter(|_| penalty.has_term()) {
            // O servidor conta em horas: menos que uma vira uma.
            Some((0, _)) => return Err(how.clone()),
            Some((seconds, reason)) => {
                let hours = u32::try_from(seconds.div_ceil(3600)).unwrap_or(u32::MAX);
                (Some(hours.min(Sentence::LONGEST)), reason)
            }
            None => (None, rest),
        };
        // Um servidor de antes das punições só sabe banir.
        if state.order.is_none() {
            let is_plain = penalty == Penalty::Ban && !erase && hours.is_none();
            return if is_plain {
                Ok((key, Ask::Ban { key, on: true }))
            } else {
                Err(Wrong::OldServer)
            };
        }
        Ok((key, Ask::Punish { key, penalty, hours, reason: reason.to_owned(), erase }))
    };
    let done = |ask| Ok(Act::Do(ask));
    match order.kind {
        Kind::Warn => done(punish(Penalty::Warn, false)?.1),
        Kind::Mute => done(punish(Penalty::Mute, false)?.1),
        Kind::Kick => done(punish(Penalty::Kick, false)?.1),
        Kind::Ban => done(punish(Penalty::Ban, false)?.1),
        Kind::Wipe => {
            if !scene.is_new() {
                return Err(Wrong::OldServer);
            }
            let (key, ask) = punish(Penalty::Ban, true)?;
            Ok(Act::Sure(ask, key))
        }
        Kind::Pardon => done(Ask::Pardon(who(false)?.0.key)),
        Kind::Unban => done(Ask::Ban { key: who(true)?.0.key, on: false }),
        Kind::History | Kind::Info => {
            if !scene.is_new() {
                return Err(Wrong::OldServer);
            }
            // Quem foi banido também tem história.
            let (member, _) = match who(false) {
                Err(Wrong::Nobody) => who(true)?,
                other => other?,
            };
            Ok(Act::Show(member.key, order.kind == Kind::History))
        }
        Kind::Move => {
            let (member, place) = who(false)?;
            if place.is_empty() {
                return Err(how);
            }
            let place = place.trim_start_matches('#');
            let voice = state.voices.iter().find(|it| same(&it.name, place));
            let channel = voice.ok_or(Wrong::NoChannel)?.id;
            done(Ask::Carry { key: member.key, channel, keep: true })
        }
        Kind::Nick => {
            let (member, name) = who(false)?;
            let name = Some(name.to_owned()).filter(|name| !name.is_empty());
            done(Ask::Nick { key: member.key, name, color: member.color })
        }
        Kind::Grade => {
            let (member, name) = who(false)?;
            if name.is_empty() {
                return Err(how);
            }
            let name = name.trim_start_matches('@');
            let grade =
                state.grades.iter().find(|it| same(&it.name, name)).ok_or(Wrong::NoGrade)?;
            // Quem já o tem, perde.
            let mut grades = member.grades.clone();
            if grades.contains(&grade.id) {
                grades.retain(|id| *id != grade.id);
            } else {
                grades.push(grade.id);
            }
            done(Ask::Grant { key: member.key, grades })
        }
        Kind::Slow => {
            let now = scene.room()?;
            let seconds = match rest.to_lowercase().as_str() {
                "" => return Err(how),
                "0" | "off" | "não" | "nao" | "no" => 0,
                // Só o número são segundos.
                plain => plain.parse().ok().or_else(|| Some(time(plain)?.0)).ok_or(how)?,
            };
            let slow = u32::try_from(seconds).unwrap_or(u32::MAX).min(Channel::SLOWEST);
            done(Ask::ChangeChannel(Channel { slow: Some(slow), ..bare(now) }))
        }
        Kind::Close | Kind::Open => {
            let now = scene.room()?;
            let (from, to) = match order.kind {
                Kind::Close => (Mode::Open, Mode::Notices),
                _ => (Mode::Notices, Mode::Open),
            };
            // Um canal de atendimento não vira outro por um comando.
            if now.mode.unwrap_or_default() == from {
                done(Ask::ChangeChannel(Channel { mode: Some(to), ..bare(now) }))
            } else if now.mode.unwrap_or_default() == to {
                done(Ask::Ping)
            } else {
                Err(Wrong::NotAllowed)
            }
        }
        Kind::Pin => {
            let last = || Some(state.pages.get(&scene.channel)?.all.last()?.id);
            let id = scene.answers.or_else(last).ok_or(Wrong::NothingToPin)?;
            done(Ask::Pin { id, on: true })
        }
        Kind::Brief => {
            if state.briefs.is_none() {
                return Err(Wrong::OldServer);
            }
            if rest.is_empty() {
                return Err(how);
            }
            done(Ask::Brief { text: rest.to_owned() })
        }
        Kind::Shout => {
            let text = Some(rest.to_owned()).filter(|text| !text.is_empty());
            done(Ask::Shout { text, seconds: None })
        }
    }
}

/// O canal como está, sem mexer em quem o vê nem em como ele funciona.
fn bare(now: &Channel) -> Channel {
    Channel { access: None, slow: None, mode: None, circle: None, locked: None, ..now.clone() }
}

/// Um tempo curto, na maior unidade que o diz inteiro. As letras valem nos três idiomas.
pub fn span(seconds: u64) -> String {
    match seconds {
        0..60 => format!("{seconds} s"),
        _ if seconds.is_multiple_of(3600) => format!("{} h", seconds / 3600),
        60..3600 if seconds.is_multiple_of(60) => format!("{} min", seconds / 60),
        60..3600 => format!("{} min {} s", seconds / 60, seconds % 60),
        _ => format!("{} h {} min", seconds / 3600, seconds % 3600 / 60),
    }
}

/// Um tempo em horas, na maior unidade que o diz inteiro.
pub fn term(t: &Texts, hours: Option<u32>) -> String {
    match hours {
        None => t.justice.endless.to_owned(),
        Some(hours) if hours > 24 && hours.is_multiple_of(24) => {
            (t.hub.days)(&(hours / 24).to_string())
        }
        Some(hours) => span(u64::from(hours) * 3600),
    }
}

/// Uma punição, ou o fim de uma, sem o nome de quem a deu. `None`: é outra coisa.
pub fn sentenced(t: &Texts, deed: &Deed) -> Option<String> {
    let d = &t.deeds;
    let who: String = deed.sentenced()?.name.chars().take(24).collect();
    Some(match deed {
        Deed::Punished { penalty, hours, reason, .. } => {
            let did = match penalty {
                Penalty::Warn => d.warned,
                Penalty::Mute => d.muted,
                Penalty::Kick => d.kicked,
                Penalty::Ban => d.banned,
            };
            let time = penalty.has_term().then(|| term(t, *hours).to_lowercase());
            let reason = Some(reason.clone()).filter(|it| !it.is_empty());
            let all = [Some(did(&who)), time, reason];
            all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
        }
        Deed::Pardoned { .. } => (d.pardoned)(&who),
        Deed::Erased { count, .. } => (t.orders.erased)(&who, &count.to_string()),
        Deed::Banned { .. } => (d.banned)(&who),
        Deed::Unbanned { .. } => (d.unbanned)(&who),
        Deed::Expelled { place, .. } => (d.expelled)(&who, place),
        Deed::Hushed { place, on, .. } => {
            let place = place.as_deref().unwrap_or(d.everywhere);
            (if *on { d.hushed } else { d.unhushed })(&who, place)
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use nekoyobu_hub::Grade;

    use super::*;

    fn member(key: u8, name: &str) -> Member {
        let member =
            format!(r#"{{"key":"{}","name":"{name}","role":"member"}}"#, PublicKey([key; 32]));
        serde_json::from_str(&member).unwrap()
    }

    fn state() -> State {
        let text = r#"{"id":4,"name":"geral","keep_days":30,"slow":0,"mode":"open"}"#;
        let voice = r#"{"id":9,"name":"Sala Azul","secret":"","pass":"","people":[]}"#;
        State {
            running: "0.36.4".into(),
            role: Role::Admin,
            has_megaphone: true,
            briefs: Some(Vec::new()),
            order: Some(Default::default()),
            members: vec![
                member(1, "Eu"),
                member(2, "Ana"),
                member(3, "Ana Clara"),
                member(4, "Léo"),
                member(5, "Rui"),
                member(6, "Rui"),
            ],
            banned: vec![member(7, "Zé")],
            channels: vec![serde_json::from_str(text).unwrap()],
            voices: vec![serde_json::from_str(voice).unwrap()],
            grades: vec![Grade {
                id: 3,
                name: "Guarda Real".into(),
                color: 0,
                powers: Vec::new(),
                apart: None,
            }],
            ..State::default()
        }
    }

    fn scene(state: &State) -> Scene<'_> {
        Scene { state, me: PublicKey([1; 32]), channel: 4, answers: None }
    }

    fn told(text: &str) -> Result<Act, Wrong> {
        read(text, scene(&state()), Language::PortugueseBrazil).expect(text)
    }

    fn punished(text: &str) -> (u8, Penalty, Option<u32>, String, bool) {
        match told(text).unwrap() {
            Act::Do(Ask::Punish { key, penalty, hours, reason, erase })
            | Act::Sure(Ask::Punish { key, penalty, hours, reason, erase }, _) => {
                (key.0[0], penalty, hours, reason, erase)
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn penalties_take_a_person_a_time_and_a_reason() {
        let all =
            |who, penalty, hours, reason: &str| (who, penalty, hours, reason.to_owned(), false);
        assert_eq!(
            punished("/ban @Ana 7d spam demais"),
            all(2, Penalty::Ban, Some(168), "spam demais")
        );
        // O nome mais comprido vence, com ou sem @, e sem olhar maiúsculas.
        assert_eq!(punished("/BAN ana clara"), all(3, Penalty::Ban, None, ""));
        assert_eq!(punished("/mute @léo 30m"), all(4, Penalty::Mute, Some(1), ""));
        assert_eq!(
            punished("/silenciar @Léo 1sem chega"),
            all(4, Penalty::Mute, Some(168), "chega")
        );
        // O que não é um prazo é do motivo. E um aviso não tem prazo.
        assert_eq!(punished("/ban @Ana 10 vezes"), all(2, Penalty::Ban, None, "10 vezes"));
        assert_eq!(
            punished("/avisar @Ana 2h de barulho"),
            all(2, Penalty::Warn, None, "2h de barulho")
        );
        assert_eq!(punished("/expulsar @Ana"), all(2, Penalty::Kick, None, ""));
        // O que apaga pergunta antes.
        assert!(
            matches!(told("/dban @Ana 1d spam"), Ok(Act::Sure(_, PublicKey(it))) if it[0] == 2)
        );
        assert!(punished("/dban @Ana 1d spam").4);
    }

    #[test]
    fn nobody_is_punished_by_mistake() {
        assert_eq!(told("/ban @Bia").unwrap_err(), Wrong::Nobody);
        assert_eq!(told("/ban @Anabela").unwrap_err(), Wrong::Nobody);
        assert_eq!(told("/ban @Rui").unwrap_err(), Wrong::Twins);
        let short: String = code(PublicKey([6; 32])).chars().take(4).collect();
        assert_eq!(punished(&format!("/ban @Rui#{short} 1h")).0, 6);
        assert_eq!(told("/ban @Eu").unwrap_err(), Wrong::NotAllowed);
        assert!(matches!(told("/ban"), Err(Wrong::Use(it)) if it.starts_with("/ban @")));
        // Um nome errado não vira mensagem para quem cuida do servidor.
        assert_eq!(told("/bann @Ana").unwrap_err(), Wrong::Unknown);
        let pt = Language::PortugueseBrazil;
        for text in ["oi", "/", "/home/ana", "a /ban @Ana", "// nota"] {
            assert!(read(text, scene(&state()), pt).is_none(), "{text}");
        }
        // Para os outros, o que não é um comando é só uma mensagem.
        let plain = State { role: Role::Member, ..state() };
        assert!(read("/bann @Ana", scene(&plain), pt).is_none());
        assert_eq!(read("/ban @Ana", scene(&plain), pt).unwrap().unwrap_err(), Wrong::NotAllowed);
    }

    #[test]
    fn the_channel_changes_only_what_was_asked() {
        let changed = |text: &str| match told(text).unwrap() {
            Act::Do(Ask::ChangeChannel(it)) => {
                assert_eq!((it.id, it.keep_days, it.access), (4, Some(30), None));
                (it.slow, it.mode)
            }
            other => panic!("{other:?}"),
        };
        assert_eq!(changed("/lento 10"), (Some(10), None));
        assert_eq!(changed("/slow 5m"), (Some(300), None));
        assert_eq!(changed("/lento 0"), (Some(0), None));
        assert_eq!(changed("/lento 99d"), (Some(Channel::SLOWEST), None));
        assert_eq!(changed("/trancar"), (None, Some(Mode::Notices)));
        assert!(matches!(told("/destrancar"), Ok(Act::Do(Ask::Ping))));
        assert!(matches!(told("/lento"), Err(Wrong::Use(_))));
    }

    #[test]
    fn the_rest_finds_what_it_names() {
        assert!(matches!(
            told("/mover @Ana sala azul"),
            Ok(Act::Do(Ask::Carry { channel: 9, .. }))
        ));
        assert_eq!(told("/mover @Ana verde").unwrap_err(), Wrong::NoChannel);
        assert!(
            matches!(told("/cargo @Ana guarda real"), Ok(Act::Do(Ask::Grant { grades, .. })) if grades == [3])
        );
        assert_eq!(told("/cargo @Ana rei").unwrap_err(), Wrong::NoGrade);
        assert!(
            matches!(told("/apelido @Ana Aninha"), Ok(Act::Do(Ask::Nick { name: Some(it), .. })) if it == "Aninha")
        );
        assert!(matches!(told("/apelido @Ana"), Ok(Act::Do(Ask::Nick { name: None, .. }))));
        assert!(matches!(told("/desbanir Zé"), Ok(Act::Do(Ask::Ban { on: false, .. }))));
        assert!(matches!(told("/historico @Zé"), Ok(Act::Show(_, true))));
        assert!(matches!(told("/info @Ana"), Ok(Act::Show(_, false))));
        assert!(matches!(told("/megafone"), Ok(Act::Do(Ask::Shout { text: None, .. }))));
        assert_eq!(told("/fixar").unwrap_err(), Wrong::NothingToPin);
        // Respondendo a uma mensagem, é ela que se fixa.
        let state = state();
        let answers = Scene { answers: Some(77), ..scene(&state) };
        let pinned = read("/pin", answers, Language::English).unwrap();
        assert!(matches!(pinned, Ok(Act::Do(Ask::Pin { id: 77, on: true }))));
        let old = State { running: "0.36.3".into(), ..state };
        let old = read("/dban @Ana", scene(&old), Language::English).unwrap();
        assert_eq!(old.unwrap_err(), Wrong::OldServer);
    }

    /// O que é só para a administração nunca vira uma mensagem do canal: nem com um erro, nem em um servidor antigo,
    /// nem escrito por quem não pode.
    #[test]
    fn a_staff_note_never_becomes_a_message() {
        let pt = Language::PortugueseBrazil;
        for text in ["/admin-pin olho no Rui", "/ADMIN-PIN olho no Rui", "/fixar-admin olho no Rui"]
        {
            assert!(
                matches!(told(text), Ok(Act::Do(Ask::Brief { text })) if text == "olho no Rui")
            );
        }
        assert!(matches!(told("/admin-pin"), Err(Wrong::Use(_))));
        assert_eq!(told("/admin-pn olho no Rui").unwrap_err(), Wrong::Unknown);
        let old = State { briefs: None, ..state() };
        let old = read("/admin-pin x", scene(&old), pt).unwrap();
        assert_eq!(old.unwrap_err(), Wrong::OldServer);
        let member = State { role: Role::Member, ..state() };
        let member = read("/admin-pin x", scene(&member), pt).unwrap();
        assert_eq!(member.unwrap_err(), Wrong::NotAllowed);
    }

    #[test]
    fn the_list_has_only_what_the_person_can_do() {
        let pt = Language::PortugueseBrazil;
        let names = |draft: &str, state: &State| {
            offer(draft, scene(state), pt).into_iter().map(|it| it.name).collect::<Vec<_>>()
        };
        assert_eq!(names("/", &state()).len(), ORDERS.len());
        assert_eq!(names("/des", &state()), ["/desbanir", "/destrancar"]);
        // No idioma de outra pessoa também, com o nome no meu.
        assert_eq!(names("/unb", &state()), ["/desbanir"]);
        assert!(names("/ban ", &state()).is_empty() && names("oi", &state()).is_empty());
        assert!(names("/", &State { role: Role::Member, ..state() }).is_empty());
        for (at, order) in ORDERS.iter().enumerate() {
            for name in order.names {
                let others = ORDERS.iter().enumerate().filter(|(other, _)| *other != at);
                assert!(others.into_iter().all(|(_, it)| !it.names.contains(name)), "{name}");
            }
        }
    }
}
