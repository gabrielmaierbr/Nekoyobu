//! Quem está ligado agora, e o que cada um pode pedir.

use std::collections::{HashMap, HashSet, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::num::NonZeroU32;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, TrySendError};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use aws_lc_rs::constant_time::verify_slices_are_equal;
use aws_lc_rs::pbkdf2;
use nekoyobu_deed::{Birth, STAMP_KEY};
use nekoyobu_hub::{
    Apart, Ask, Bell, Brief, Category, Ceiling, Channel, Circles, Deed, Doing, Edit, Face, Glimpse,
    Grade, Guard, Hello, IDLE, Invitation, Letter, Likeness, Limits, LinkPreview, MOST_COUNTED,
    Mode, Music, Named, Penalty, Piece, Poll, Post, Power, Proposal, Reaction, Refusal, Report,
    Result, Role, Rules, Said, Setup, Shout, Sign, Smalls, Sound, Space, Switch, Tell, Trouble,
    VoiceChannel, clean_title, is_pin, sha256,
};
use nekoyobu_protocol::{
    Badge, Change, LentPass, Medals, Mood, PublicKey, Roster, clean_name, clean_phrase, clean_text,
    group_letters, judge, random_secret,
};

mod cases;
mod justice;
mod outlaws;
mod previews;
mod radio;

use crate::Flag;
use crate::arrivals::Arrivals;
use crate::files::{Files, is_hash};
use crate::rights::{Door, Rights};
use crate::store::{CircleWish, Gone, Kind, Standing, Store};

/// Um arquivo mandado e ainda não citado espera por este tempo.
const PATIENCE: u64 = 3600 * 1000;
/// Quantos podem esperar ao mesmo tempo. Sem limite, um estranho encheria o banco.
const MOST_WAITING: usize = 100;
/// Diferença aceita entre o relógio de quem escreve e o do servidor.
const CLOCKS: u64 = 24 * 3600 * 1000;

const NAME: &str = "nome";
const CODE: &str = "codigo";
/// "1" quando os poderes só valem com a segunda verificação.
const STRICT: &str = "exigir-verificacao";
const RADIO: &str = "radio";
/// O que está marcado como +18, e o que o dono escolheu para os arquivos, em bytes.
const ADULT: &str = Store::ADULT;
const ARRIVALS: &str = "novos-por-rede";
const AGE: &str = "idade-minima";
const SHARE: &str = "parte-de-cada-um";
/// As partes que se escolhem, em porcento. Sem escolher, metade.
const SHARES: [u32; 5] = [0, 5, 10, 25, 50];
const SCREENS: &str = "telas";
/// Se os membros abrem salas de voz. Só se alguém ligou.
const ROOMS: &str = "salas-dos-membros";
/// Quantas delas ao mesmo tempo, além dos canais do servidor.
const MOST_ROOMS: usize = 100;
const MOST_ARRIVALS: u32 = 1000;
const MOST_FILE: &str = "arquivo";
const MOST_TOTAL: &str = "espaco";
/// O menor limite: 1 MB. Com menos, nem uma foto caberia.
const LEAST_SPACE: u64 = 1 << 20;
/// "1" quando é preciso aceitar quem chega. Sem isto, vale o que está em `servidor.toml`.
const APPROVAL: &str = "aprovacao";

/// Códigos errados, e por quanto tempo depois disso nenhum vale.
const MOST_TRIES: u32 = 5;
/// Uma tentativa leva perto de um décimo de segundo.
const PIN_ROUNDS: NonZeroU32 = NonZeroU32::new(200_000).unwrap();
const LOCKED: Duration = Duration::from_secs(15 * 60);
const SPARE: usize = 8;
/// Os caminhos entre os dispositivos de cada membro contam daqui, longe das salas emprestadas.
const BRIDGES: i64 = 1 << 40;
/// Quantos caminhos cada membro tem. Os mais velhos dão lugar.
const MOST_BRIDGES: usize = 100;

/// Por canal.
const MOST_PINS: usize = 50;
/// Entre dois sons do grupo, da mesma pessoa.
const BETWEEN_SOUNDS: Duration = Duration::from_millis(1500);
/// Seis horas, em milésimos.
const LONGEST_MUSIC: u64 = 6 * 3600 * 1000;
/// Entre duas imagens paradas da mesma transmissão. O programa manda bem menos que isto.
const GLIMPSES: Duration = Duration::from_secs(20);
/// Os canais de voz do começo já foram criados. Apagados todos, não voltam.
const VOICES: &str = "voz";

/// Um canal de texto ou de voz.
type Room = (Kind, i64);
/// Alguém tentando o PIN de um canal.
type Knock = (PublicKey, Room);

/// Alguém ligado, em um programa.
pub struct Seat {
    pub key: PublicKey,
    pub out: SyncSender<Tell>,
    pub bell: Bell,
    /// Entende os canais de voz.
    pub knows_voice: bool,
    /// Entende ser levado a outro canal de voz.
    pub moves: bool,
    /// O que mais entende. Ver [`nekoyobu_hub::Hello::level`].
    pub level: u32,
    /// Ver [`nekoyobu_hub::Hello::session`]. Vazia em um programa antigo.
    pub session: String,
    /// Como quer aparecer.
    pub mood: Mood,
    pub phrase: String,
    pub is_phone: bool,
    /// O resumo do que reconhece o computador.
    pub device: String,
    /// O que mostrou para provar que pode usar a conta.
    pub badge: Option<Badge>,
    /// O canal de voz em que está.
    pub voice: Option<i64>,
    /// A voz passou a outro dispositivo da conta, e este ainda não disse que saiu.
    pub gave_way: bool,
    pub doing: Doing,
}

/// De onde vem um pacote do repasse: a porta daqui em que chegou, e o endereço.
pub type Origin = (usize, SocketAddr);

/// Os caminhos emprestados aos membros. Dois amigos pedem o mesmo, e ele é um só.
#[derive(Default)]
struct Bridges {
    /// De cada membro, do mais antigo ao mais novo.
    asked: HashMap<PublicKey, Vec<LentPass>>,
    /// O número de cada um, que não muda enquanto alguém o tiver.
    ids: HashMap<LentPass, i64>,
    last: i64,
}

impl Bridges {
    /// Falso se nada mudou.
    fn add(&mut self, key: PublicKey, pass: LentPass) -> bool {
        let mine = self.asked.entry(key).or_default();
        mine.retain(|it| *it != pass);
        mine.push(pass);
        let over = mine.len().saturating_sub(MOST_BRIDGES);
        mine.drain(..over);
        let is_new = !self.ids.contains_key(&pass);
        if is_new {
            self.last += 1;
            self.ids.insert(pass, BRIDGES + self.last);
        }
        self.tidy() || is_new
    }

    fn drop_all(&mut self, key: PublicKey) -> bool {
        self.asked.remove(&key).is_some() && self.tidy()
    }

    /// Esquece os que ninguém mais tem. Falso se não havia nenhum.
    fn tidy(&mut self) -> bool {
        let before = self.ids.len();
        let all: HashSet<_> = self.asked.values().flatten().copied().collect();
        self.ids.retain(|pass, _| all.contains(pass));
        self.ids.len() != before
    }

    fn all(&self) -> Vec<(LentPass, i64)> {
        self.ids.iter().map(|(pass, id)| (*pass, *id)).collect()
    }
}

pub struct Hub {
    pub store: Mutex<Store>,
    pub files: Files,
    pub key: PublicKey,
    /// O que quem hospeda escreveu em `servidor.toml`.
    setup: Setup,
    /// O que ainda está chegando, para dois arquivos não passarem juntos do limite.
    pub arriving: Mutex<u64>,
    /// As ligações por onde passam arquivos agora.
    pub guests: Mutex<HashMap<u64, Bell>>,
    pub is_closed: Flag,
    approval: bool,
    /// `None` quando quem hospeda não quer.
    pub switch: Option<Mutex<Switch<Origin>>>,
    /// Os caminhos que cada membro pediu: entre os dispositivos dele, e com os amigos.
    bridges: Mutex<Bridges>,
    arrivals: Mutex<Arrivals>,
    /// Links cujas páginas faltam abrir.
    links: Mutex<VecDeque<previews::Waiting>>,
    /// Só para saber quem foi banido do programa.
    medals: Mutex<Medals>,
    /// Só atende neste computador, e as pessoas chegam por um túnel. Os programas até a 0.15.4 não
    /// sabem mandar a voz por ele.
    is_inside: bool,
    /// Está na casa de alguém. Ver [`Setup::home`].
    is_home: bool,
    /// Última mensagem de cada um em cada canal, para o modo lento.
    spoke: Mutex<HashMap<(i64, PublicKey), Instant>>,
    /// Último som do grupo que cada um tocou.
    sounded: Mutex<HashMap<PublicKey, Instant>>,
    /// Códigos errados da segunda verificação.
    tries: Mutex<HashMap<PublicKey, (u32, Instant)>>,
    /// E PINs errados, em cada canal.
    knocks: Mutex<HashMap<Knock, (u32, Instant)>>,
    /// O que toca em cada canal de voz, e desde quando.
    musics: Mutex<HashMap<i64, (Music, Instant)>>,
    /// Quem toca pelo robô da rádio, em cada canal de voz: o lugar dela aqui.
    booths: Mutex<HashMap<i64, u64>>,
    /// Quando o aviso do megafone sai do ar. Zero, nunca.
    hushes: AtomicU64,
    /// O que cada um transmite, em uma imagem parada, e desde quando.
    glimpses: Mutex<HashMap<PublicKey, (Glimpse, Instant)>>,
    seats: Mutex<HashMap<u64, Seat>>,
    /// De cada conta, as vezes em que entrou e já deram lugar a outra.
    past: Mutex<HashMap<PublicKey, Vec<String>>>,
    /// Quem conta uma mudança lê e manda de uma vez só. Sem isto, duas ao mesmo tempo poderiam sair
    /// fora de ordem, e a lista velha ficaria na tela de todos.
    turn: Mutex<()>,
}

/// Um código como a pessoa o digitar: sem traços nem espaços, em maiúsculas.
fn plain(code: &str) -> String {
    let letters = code.chars().filter(char::is_ascii_alphanumeric);
    letters.collect::<String>().to_ascii_uppercase()
}

/// A senha de uma sala emprestada, escrita em hexadecimal.
fn read_pass(text: &str) -> Option<LentPass> {
    let (pairs, []) = text.as_bytes().as_chunks::<2>() else { return None };
    let byte = |pair: &[u8; 2]| u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok();
    pairs.iter().map(byte).collect::<Option<Vec<_>>>()?.try_into().ok()
}

fn lent(store: &Store) -> Vec<(LentPass, i64)> {
    let all = store.lent().unwrap_or_default();
    all.into_iter().filter_map(|(pass, id)| Some((read_pass(&pass)?, id))).collect()
}

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Milésimos desde 1970.
pub fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    u64::try_from(now.as_millis()).unwrap_or_default()
}

/// A resposta a um pedido: o motivo da recusa, ou nada.
type Answer = std::result::Result<(), Trouble>;

fn broken(error: rusqlite::Error) -> Trouble {
    use rusqlite::ErrorCode::ConstraintViolation;
    if error.sqlite_error_code() == Some(ConstraintViolation) {
        // Um canal ou arquivo que sumiu enquanto a pessoa escrevia.
        return Trouble::Gone;
    }
    eprintln!("banco de dados: {error}");
    Trouble::Broken
}

impl Hub {
    pub fn open(folder: &Path, setup: &Setup, is_inside: bool) -> Result<Self> {
        let store = Store::open(&folder.join(crate::DATABASE))?;
        if store.fact(NAME)?.is_none() {
            store.set_fact(NAME, &setup.name)?;
        }
        if store.channels()?.is_empty() {
            store.add_channel("geral")?;
        }
        if store.fact(VOICES)?.is_none() {
            store.add_voice("voz", &random_secret()?, &random_secret()?)?;
            store.set_fact(VOICES, "1")?;
        }
        store.open_talks()?;
        // Só na primeira vez: depois, a posse pode ter passado a outra pessoa.
        if let Some(owner) = setup.owner.filter(|_| !store.has_owner().unwrap_or(true)) {
            store.place(owner, "", Standing::In(Role::Owner), now())?;
        }
        if setup.owner.is_some() || store.has_owner()? {
            store.set_fact(CODE, "")?;
        } else if store.fact(CODE)?.is_none_or(|code| code.is_empty()) {
            store.set_fact(CODE, &group_letters(&nekoyobu_hub::Key::random_seed()?, 4))?;
        }
        let mut switch = setup.relay.then(Switch::default);
        if let Some(switch) = &mut switch {
            switch.set_only_way(true);
            switch.lend(lent(&store));
        }
        let medals = outlaws::known(&store, setup.master);
        let hub = Self {
            store: Mutex::new(store),
            files: Files::open(folder)?,
            key: setup.key().ok_or("sem chave")?.public(),
            setup: setup.clone(),
            arriving: Mutex::new(0),
            guests: Mutex::default(),
            is_closed: Flag::new(false),
            // O que venceu com o servidor desligado sai logo.
            hushes: AtomicU64::new(1),
            approval: setup.approval,
            switch: switch.map(Mutex::new),
            bridges: Mutex::default(),
            arrivals: Mutex::default(),
            links: Mutex::default(),
            medals: Mutex::new(medals),
            is_inside,
            is_home: setup.home.unwrap_or(is_inside),
            spoke: Mutex::default(),
            sounded: Mutex::default(),
            tries: Mutex::default(),
            knocks: Mutex::default(),
            musics: Mutex::default(),
            booths: Mutex::default(),
            glimpses: Mutex::default(),
            seats: Mutex::default(),
            past: Mutex::default(),
            turn: Mutex::default(),
        };
        hub.keep_ceiling();
        Ok(hub)
    }

    /// O código que faz de alguém o dono, enquanto não há um.
    pub fn code(&self) -> Option<String> {
        lock(&self.store).fact(CODE).ok().flatten().filter(|code| !code.is_empty())
    }

    pub fn name(&self) -> String {
        lock(&self.store).fact(NAME).ok().flatten().unwrap_or_default()
    }

    /// Alguém chegou. Diz em que pé está, já contando com o código.
    pub fn greet(
        &self,
        key: PublicKey,
        name: &str,
        code: Option<&str>,
        from: IpAddr,
    ) -> std::result::Result<Standing, Trouble> {
        self.greet_born(key, name, code, from, None)
    }

    /// `born`: desde quando a conta existe, se ela mostrou.
    pub fn greet_born(
        &self,
        key: PublicKey,
        name: &str,
        code: Option<&str>,
        from: IpAddr,
        born: Option<&Birth>,
    ) -> std::result::Result<Standing, Trouble> {
        let mut store = lock(&self.store);
        // O nome de um bot é o que a administração lhe deu.
        let is_bot = store.is_made(key).map_err(broken)?;
        let name = if is_bot { String::new() } else { clean_name(name) };
        let is_free = self.release(&store, key)?;
        let known = store.standing(key).map_err(broken)?.filter(|_| !is_free);
        // Um bot apagado que volta a bater na porta. Até a 0.30.0 ele entrava como uma pessoa sem nome: o
        // que ficou assim sai agora.
        let is_retired = store.is_retired(key).map_err(broken)?;
        let is_ghost = name.is_empty() && !store.has_name(key).map_err(broken)?;
        if !is_bot && known != Some(Standing::Banned) && (is_retired || is_ghost) {
            if known.is_some() {
                store.forget_member(key).map_err(broken)?;
                drop(store);
                self.show_members();
            }
            return Err(Trouble::NotAllowed);
        }
        let right = store.fact(CODE).map_err(broken)?.filter(|code| !code.is_empty());
        let has_code = right.is_some_and(|right| code.is_some_and(|it| plain(it) == plain(&right)));
        let is_open = !self.approval(&store) && store.has_owner().map_err(broken)?;
        let is_out = known.is_none_or(|known| known == Standing::Waiting);
        let invites = if is_out && code.is_some() {
            store.invites(now()).map_err(broken)?
        } else {
            Vec::new()
        };
        let invite = |it: &Invitation| code.is_some_and(|code| plain(code) == plain(&it.code));
        let invite = invites.into_iter().find(invite).filter(|_| !has_code);
        // Da mesma rede, só os primeiros do dia entram direto: os outros esperam alguém os aceitar. Quem traz um convite
        // já tem quem responda por ele.
        let fits = || {
            let most = self.most_arrivals(&store);
            most == 0 || lock(&self.arrivals).take(key, from, most, Instant::now())
        };
        // Uma conta nova espera alguém a aceitar: quem foi banido e volta com outra não entra sozinho.
        let is_grown = || {
            let days = self.least_age(&store);
            days == 0 || born.is_some_and(|it| self.age_of(key, it) >= days)
        };
        let standing = if has_code {
            Standing::In(Role::Owner)
        } else if invite.is_some() || (is_open && is_out && is_grown() && fits()) {
            Standing::In(Role::Member)
        } else if let Some(known) = known {
            known
        } else if store.members(true).map_err(broken)?.len() >= MOST_WAITING {
            return Err(Trouble::Full);
        } else {
            Standing::Waiting
        };
        store.place(key, &name, standing, now()).map_err(broken)?;
        if has_code {
            store.set_fact(CODE, "").map_err(broken)?;
        }
        if let Some(invite) = &invite {
            store.use_invite(&invite.code).map_err(broken)?;
            if let Some(grade) = invite.grade {
                store.grant(key, &[grade]).map_err(broken)?;
            }
        }
        let was_in = matches!(known, Some(Standing::In(_)));
        drop(store);
        if let Some(invite) = invite {
            self.note(key, &Deed::CameBy { who: invite.by });
            self.show_invites();
        } else if matches!(standing, Standing::In(_)) && !was_in {
            self.note(key, &Deed::Joined);
        }
        Ok(standing)
    }

    /// Se alguém precisa aceitar quem chega. Na dúvida, sim.
    fn approval(&self, store: &Store) -> bool {
        match store.fact(APPROVAL) {
            Ok(Some(chosen)) => chosen != "0",
            Ok(None) => self.approval,
            Err(_) => true,
        }
    }

    fn is_strict(&self) -> bool {
        // Na dúvida, exige.
        lock(&self.store).fact(STRICT).map_or(true, |it| it.is_some_and(|it| it == "1"))
    }

    /// O canal em que a rádio atende. Zero: qualquer um, também se o escolhido foi apagado.
    fn radio_room(&self) -> i64 {
        let store = lock(&self.store);
        let chosen = store.fact(RADIO).ok().flatten().and_then(|it| it.parse().ok());
        let exists = |id: &i64| store.channels().is_ok_and(|all| all.iter().any(|it| it.id == *id));
        chosen.filter(exists).unwrap_or(0)
    }

    pub const fn most_people(&self) -> usize {
        self.setup.most_people
    }

    /// Um que o programa hospeda, no computador do próprio dono: ninguém mais põe limites nele.
    fn is_mine(&self) -> bool {
        self.is_inside && self.setup.home != Some(false)
    }

    /// Até onde o dono pode ir com o espaço. No computador de alguém, até onde o disco der: o que já se
    /// usou, e o que está livre.
    fn most_space(&self, used: u64, free: Option<u64>) -> Limits {
        let setup = self.setup.limits();
        if !self.is_mine() {
            return setup;
        }
        let total = free.map_or(u64::MAX, |free| used.saturating_add(free)).max(setup.total);
        Limits { file: total, total, used }
    }

    /// O espaço dos arquivos, como está agora.
    pub fn limits(&self) -> Limits {
        let store = lock(&self.store);
        let setup = self.setup.limits();
        let chosen = |name| store.fact(name).ok().flatten().and_then(|it| it.parse::<u64>().ok());
        let (mut file, mut total) =
            (chosen(MOST_FILE).unwrap_or(setup.file), chosen(MOST_TOTAL).unwrap_or(setup.total));
        if !self.is_mine() {
            // Quem hospeda pode ter diminuído depois.
            (file, total) = (file.min(setup.file), total.min(setup.total));
        }
        Limits { file, total, used: store.used().unwrap_or(0) }
    }

    fn set_limits(&self, key: PublicKey, limits: Limits) -> Answer {
        let used = lock(&self.store).used().map_err(broken)?;
        let most = self.most_space(used, self.files.free());
        let total = limits.total.clamp(LEAST_SPACE, most.total.max(LEAST_SPACE));
        let file = limits.file.clamp(LEAST_SPACE, most.file.max(LEAST_SPACE)).min(total);
        let store = lock(&self.store);
        store.set_fact(MOST_FILE, &file.to_string()).map_err(broken)?;
        store.set_fact(MOST_TOTAL, &total.to_string()).map_err(broken)?;
        drop(store);
        self.note(key, &Deed::Limited { file, total });
        self.show_rules(|_| true);
        Ok(())
    }

    /// O que está marcado como +18, com quem pode ver cada um. O que foi apagado não conta.
    fn adult(&self) -> Vec<(Sign, Option<Door>)> {
        let store = lock(&self.store);
        let all = store.adult().unwrap_or_default();
        let texts = store.channels().unwrap_or_default();
        let voices = store.voices().unwrap_or_default();
        let door = |of: Sign| match of {
            Sign::Server => Some((of, None)),
            Sign::Text(id) => {
                texts.iter().find(|it| it.id == id)?;
                Some((of, Some(store.door(Kind::Text, id).ok()?)))
            }
            Sign::Voice(id) => {
                voices.iter().find(|it| it.id == id)?;
                Some((of, Some(store.door(Kind::Voice, id).ok()?)))
            }
        };
        all.into_iter().filter_map(door).collect()
    }

    fn mark_adult(&self, key: PublicKey, of: Sign, on: bool) -> Answer {
        let mut all: Vec<_> = self.adult().into_iter().map(|it| it.0).collect();
        if all.contains(&of) == on {
            return Ok(());
        }
        all.retain(|it| *it != of);
        all.extend(on.then_some(of));
        let all = serde_json::to_string(&all).map_err(|_| Trouble::Broken)?;
        // Com um cargo exigido, alguém pode ter acabado de perder o canal.
        self.regroup(|store| store.set_fact(ADULT, &all).map_err(broken))?;
        let place = match of {
            Sign::Server => None,
            Sign::Text(id) => Some(self.place(id)),
            Sign::Voice(id) => Some(self.voice_name(id)),
        };
        self.note(key, &Deed::Adult { place, on });
        self.show_rules(|_| true);
        Ok(())
    }

    /// Quantas pessoas novas de uma mesma rede entram direto por dia. Zero, sem limite. Só se sabe de que rede alguém
    /// vem pela internet: de dentro de casa, todos chegam do mesmo lugar.
    fn most_arrivals(&self, store: &Store) -> u32 {
        let most = store.fact(ARRIVALS).ok().flatten().filter(|_| !self.is_home);
        most.and_then(|it| it.parse().ok()).unwrap_or(0)
    }

    /// Com quantos dias uma conta entra direto. Zero, com qualquer idade.
    fn least_age(&self, store: &Store) -> u32 {
        store.fact(AGE).ok().flatten().and_then(|it| it.parse().ok()).unwrap_or(0)
    }

    /// Há quantos dias esta conta existe. Zero, se a certidão não é dela, ou não é dos pontos de encontro.
    fn age_of(&self, key: PublicKey, born: &Birth) -> u32 {
        let stamps = self.setup.stamps.or_else(|| STAMP_KEY.parse().ok());
        let is_right = stamps.is_some_and(|stamps| born.is_of(key, stamps));
        let days = now().saturating_sub(born.at) / (24 * 60 * 60 * 1000);
        if is_right { u32::try_from(days).unwrap_or(u32::MAX) } else { 0 }
    }

    /// Quanto do espaço cabe a cada um, em porcento. Zero, sem limite.
    fn share(&self) -> u32 {
        let share = lock(&self.store).fact(SHARE).ok().flatten();
        share.and_then(|it| it.parse().ok()).filter(|it| SHARES.contains(it)).unwrap_or(SHARES[4])
    }

    /// Se ainda cabe isto na parte desta pessoa. O dono do servidor não tem limite.
    pub fn has_room(&self, key: PublicKey, size: u64) -> bool {
        let share = self.share();
        if share == 0 || self.role(key) == Some(Role::Owner) {
            return true;
        }
        let used = lock(&self.store).brought_by(key).unwrap_or(0);
        used.saturating_add(size) <= self.limits().total / 100 * u64::from(share)
    }

    fn screens(&self) -> Ceiling {
        let chosen = lock(&self.store).fact(SCREENS).ok().flatten();
        chosen.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default()
    }

    pub fn is_guarded(&self, key: PublicKey) -> bool {
        lock(&self.store).guard(key).map_or(true, |guard| guard.is_some())
    }

    /// Se esta pessoa já usou este computador, ou não pede que se confira.
    pub fn trusts(&self, key: PublicKey, device: &str) -> bool {
        !self.is_guarded(key)
            || (!device.is_empty()
                && lock(&self.store).knows_device(key, &sha256(device.as_bytes())).unwrap_or(false))
    }

    /// Se este computador pode usar a conta. Quando não pode, devolve a lista em que ele não está.
    pub fn recognizes(&self, key: PublicKey, badge: Option<&Badge>) -> Option<Roster> {
        let known = lock(&self.store).roster(key).ok().flatten();
        let verdict = judge(key, known.as_ref(), badge, &self.key.0, now() / 1000);
        verdict.roster.filter(|_| !verdict.is_welcome)
    }

    /// Pediram uma guardiã nova para esta conta, ou desistiram: conta aos computadores dela.
    fn tell_change(&self, key: PublicKey, change: Option<Change>) {
        if let Some(change) = change {
            self.tell_seats(&Tell::Changing(change), |seat| seat.key == key && seat.level > 10);
        }
    }

    /// Guarda a lista que alguém de dentro mostrou, e desliga quem ela deixou de fora.
    pub fn learn(&self, key: PublicKey, badge: Option<&Badge>) {
        let notice;
        let known = {
            let store = lock(&self.store);
            let known = store.roster(key).ok().flatten();
            let verdict = judge(key, known.as_ref(), badge, &self.key.0, now() / 1000);
            notice = verdict.notice.or_else(|| {
                // Um pedido novo: os outros computadores dela, ligados agora, ficam sabendo.
                let at = |it: Option<&Roster>| Some(it?.pending.as_ref()?.change.clone());
                let new = at(verdict.roster.as_ref());
                new.filter(|_| at(known.as_ref()) != at(verdict.roster.as_ref()))
            });
            let Some(roster) = verdict.roster.filter(|roster| known.as_ref() != Some(roster))
            else {
                drop(store);
                return self.tell_change(key, notice);
            };
            if store.set_roster(key, &roster).is_err() {
                return;
            }
            known
        };
        self.tell_change(key, notice);
        // Decide antes de mexer nos lugares, para nunca segurar os dois ao mesmo tempo.
        let mine: Vec<_> = {
            let seats = lock(&self.seats);
            let mine = seats.iter().filter(|(_, seat)| seat.key == key);
            mine.map(|(id, seat)| (*id, seat.badge.clone())).collect()
        };
        let mut rooms = Vec::new();
        for (id, badge) in mine {
            let Some(roster) = self.recognizes(key, badge.as_ref()) else { continue };
            let Some(seat) = lock(&self.seats).remove(&id) else { continue };
            let is_new = seat.level > 1;
            let out = if is_new { Tell::Unlinked(roster) } else { Tell::Refused(Refusal::No) };
            let _ = seat.out.try_send(out);
            seat.bell.ring();
            rooms.extend(seat.voice);
        }
        if let Some(switch) = &self.switch {
            rooms.iter().for_each(|room| lock(switch).dismiss_from(key, *room));
        }
        // Quem saiu da lista conhecia as senhas dos canais de voz.
        if known.is_some() {
            self.renew_voices();
        }
        self.show_members();
        self.show_voices(|_| true);
    }

    fn renew_voices(&self) {
        let store = lock(&self.store);
        for voice in store.voices().unwrap_or_default() {
            if let Ok(secret) = random_secret() {
                let _ = store.set_voice_secret(voice.id, &secret);
            }
        }
    }

    /// Confere um código, ou gasta uma senha de reserva.
    fn check(&self, key: PublicKey, code: &str) -> Answer {
        {
            let mut tries = lock(&self.tries);
            tries.retain(|_, (_, since)| since.elapsed() < LOCKED);
            let (count, since) = tries.entry(key).or_insert((0, Instant::now()));
            if *count >= MOST_TRIES {
                return Err(Trouble::TooFast);
            }
            (*count, *since) = (*count + 1, Instant::now());
        }
        let store = lock(&self.store);
        let (secret, last, mut spare) =
            store.guard(key).map_err(broken)?.ok_or(Trouble::NotAllowed)?;
        let guard: Guard = secret.parse().map_err(|()| Trouble::Broken)?;
        let step = if let Some(step) = guard.check(code, now() / 1000, last) {
            step
        } else {
            let hash = sha256(plain(code).as_bytes());
            let at = spare.iter().position(|known| *known == hash).ok_or(Trouble::WrongCode)?;
            spare.remove(at);
            last
        };
        store.set_guard(key, (&secret, step, &spare)).map_err(broken)?;
        drop(store);
        lock(&self.tries).remove(&key);
        Ok(())
    }

    /// Este computador passa a ser conhecido, se o código estiver certo.
    pub fn open_guard(&self, key: PublicKey, code: &str, device: &str) -> Answer {
        if device.is_empty() {
            return Err(Trouble::NotAllowed);
        }
        self.check(key, code)?;
        let device = sha256(device.as_bytes());
        lock(&self.store).add_device(key, &device, now()).map_err(broken)?;
        self.note(key, &Deed::NewDevice);
        Ok(())
    }

    /// Liga a segunda verificação. Devolve as senhas de reserva, que não ficam aqui.
    fn guard(
        &self,
        key: PublicKey,
        (secret, code): (&str, &str),
        device: &str,
    ) -> std::result::Result<Vec<String>, Trouble> {
        if self.is_guarded(key) || device.is_empty() {
            return Err(Trouble::NotAllowed);
        }
        let guard: Guard = secret.parse().map_err(|()| Trouble::NotAllowed)?;
        let step = guard.check(code, now() / 1000, 0).ok_or(Trouble::WrongCode)?;
        let word = |_| nekoyobu_hub::Key::random_seed().map(|seed| group_letters(&seed, 2));
        let words: Result<Vec<_>> = (0..SPARE).map(word).collect();
        let words = words.map_err(|_| Trouble::Broken)?;
        let spare: Vec<_> = words.iter().map(|word| sha256(plain(word).as_bytes())).collect();
        let store = lock(&self.store);
        store.set_guard(key, (&guard.to_string(), step, &spare)).map_err(broken)?;
        store.add_device(key, device, now()).map_err(broken)?;
        Ok(words)
    }

    fn named(&self, key: PublicKey) -> Named {
        let store = lock(&self.store);
        let all = [false, true].into_iter().flat_map(|it| store.members(it).unwrap_or_default());
        let mut all = all.chain(store.banned().unwrap_or_default());
        let name = all.find(|it| it.key == key).map(|it| it.name).unwrap_or_default();
        Named { key, name }
    }

    /// Fica no registro da administração.
    fn note(&self, by: PublicKey, deed: &Deed) {
        let by = self.named(by);
        self.note_as(&by, deed);
    }

    fn note_as(&self, by: &Named, deed: &Deed) {
        if let Err(error) = lock(&self.store).note(by, deed, now()) {
            eprintln!("registro: {error}");
        }
    }

    pub fn standing(&self, key: PublicKey) -> Option<Standing> {
        lock(&self.store).standing(key).ok().flatten()
    }

    pub fn role(&self, key: PublicKey) -> Option<Role> {
        match lock(&self.store).standing(key) {
            Ok(Some(Standing::In(role))) => Some(role),
            _ => None,
        }
    }

    /// O perfil desta conta, para os outros computadores dela.
    pub fn likeness(&self, key: PublicKey) -> Option<Likeness> {
        lock(&self.store).likeness(key).ok().flatten()
    }

    /// Dispositivos vinculados convivem. Fora isso, a conta fica ativa em um por vez: o último em que ela
    /// entrou. Falso se este já deu lugar a outro, que continua ligado. Um que só perdeu a internet não
    /// toma o lugar de ninguém.
    pub fn takes_over(&self, key: PublicKey, hello: &Hello) -> bool {
        const MOST: usize = 16;
        /// O nível em que um programa sabe conviver com outro da mesma conta.
        const TOGETHER: u32 = 12;
        let session = &*hello.session;
        let device = hello.badge.as_ref().map(|badge| badge.device);
        if session.is_empty() || session.len() > 64 {
            return true;
        }
        let (mut seats, mut past) = (lock(&self.seats), lock(&self.past));
        let past = past.entry(key).or_default();
        let lives_with = |seat: &Seat| {
            let theirs = seat.badge.as_ref().map(|badge| badge.device);
            hello.level.min(seat.level) >= TOGETHER
                && device.is_some()
                && theirs.is_some()
                && theirs != device
        };
        let is_other = |seat: &Seat| {
            let is_mine = seat.key == key && !seat.session.is_empty() && seat.session != session;
            is_mine && !lives_with(seat)
        };
        let is_past = past.iter().any(|it| it == session);
        if is_past && seats.values().any(is_other) {
            return false;
        }
        past.retain(|it| it != session);
        seats.retain(|_, seat| {
            if !is_other(seat) {
                return true;
            }
            past.push(seat.session.clone());
            let _ = seat.out.try_send(Tell::Elsewhere);
            seat.bell.ring();
            false
        });
        let over = past.len().saturating_sub(MOST);
        past.drain(..over);
        true
    }

    pub fn sit(&self, id: u64, seat: Seat) {
        let key = seat.key;
        lock(&self.seats).insert(id, seat);
        self.show_reads(key);
        self.show_grades(|other| other == key);
        self.show_image(|other| other == key);
        self.show_signs(|other| other == key);
        self.show_approval(|other| other == key);
        self.show_rules(|other| other == key);
        self.show_sounds(|other| other == key);
        self.show_newest(key);
        if self.rights_of(key).is_some_and(|it| it.can(Power::Messages)) {
            let all = self.reports_for(key);
            self.tell(&Tell::Reports(all), |other| other == key);
        }
        if self.role(key).is_some_and(|role| role >= Role::Admin) {
            self.show_circles();
        }
        self.show_members();
        // A todos: quem está em um canal de voz só deixa entrar quem ele sabe que pode.
        self.show_voices(|_| true);
    }

    pub fn stand(&self, id: u64) {
        let seat = lock(&self.seats).remove(&id);
        self.end_radio(|_, it| it == id);
        if let Some(seat) = seat {
            let is_gone = lock(&self.seats).values().all(|it| it.key != seat.key);
            // Sem o bot, ninguém mais poderia parar a música dele.
            if is_gone && self.quiet_down(|music| music.by == seat.key) {
                self.show_musics(|_| true);
            }
            self.show_members();
            // A conversa dele pode continuar sem o servidor, e o repasse também, por um tempo.
            if seat.voice.is_some() {
                self.show_voices(|_| true);
            }
        }
    }

    /// Manda a quem `wants`. Quem não acompanha é desligado, e volta sozinho.
    fn tell(&self, tell: &Tell, wants: impl Fn(PublicKey) -> bool) {
        self.tell_seats(tell, |seat| wants(seat.key));
    }

    fn tell_seats(&self, tell: &Tell, wants: impl Fn(&Seat) -> bool) {
        lock(&self.seats).retain(|_, seat| {
            let is_new = matches!(
                tell,
                Tell::Voices { .. }
                    | Tell::Previewed { .. }
                    | Tell::Edited { .. }
                    | Tell::Grades(_)
                    | Tell::Image(_)
                    | Tell::Signs(_)
                    | Tell::Banned(_)
                    | Tell::Approval(_)
            );
            let is_newer = matches!(
                tell,
                Tell::Rules(_) | Tell::Log { .. } | Tell::Spare(_) | Tell::Guarded { .. }
            );
            let is_newest = matches!(
                tell,
                Tell::Pinned { .. }
                    | Tell::Pins { .. }
                    | Tell::Tallied { .. }
                    | Tell::Sounds(_)
                    | Tell::Categories(_)
                    | Tell::Reacted { .. }
                    | Tell::Played { .. }
                    | Tell::Reports(_)
            );
            let is_latest = matches!(
                tell,
                Tell::Invites(_) | Tell::Typing { .. } | Tell::Rest(_) | Tell::Musics(_)
            );
            let is_glimpse = matches!(
                tell,
                Tell::Glimpses(_) | Tell::Glimpsed(_) | Tell::Punished(_) | Tell::Order(_)
            );
            let is_letter = matches!(tell, Tell::Letters(_) | Tell::MyLetters(_));
            let is_known = (seat.level > 13 || !matches!(tell, Tell::Shout(_)))
                && (seat.level > 9 || !matches!(tell, Tell::Rooms(_)))
                && (seat.level > 15 || !matches!(tell, Tell::Briefs(_)))
                && (seat.level > 7 || !is_letter)
                && (seat.level > 8 || !is_glimpse)
                && (seat.knows_voice || !is_new)
                && (seat.level > 4 || !is_latest)
                && (seat.level > 0 || !is_newer)
                && (seat.level > 2 || !is_newest);
            if !is_known || !wants(seat) {
                return true;
            }
            let is_full = matches!(seat.out.try_send(tell.clone()), Err(TrySendError::Full(_)));
            seat.bell.ring();
            !is_full
        });
    }

    fn tell_all(&self, tell: &Tell) {
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(tell, |key| inside.contains(&key));
    }

    fn inside(&self) -> Vec<(PublicKey, Role)> {
        self.rights().into_iter().map(|it| (it.key, it.role)).collect()
    }

    /// De todos os membros.
    fn rights(&self) -> Vec<Rights> {
        let store = lock(&self.store);
        let grades = store.grades().unwrap_or_default();
        let members = store.members(false).unwrap_or_default();
        members.iter().map(|member| Rights::of(member, &grades)).collect()
    }

    fn rights_of(&self, key: PublicKey) -> Option<Rights> {
        self.rights().into_iter().find(|it| it.key == key)
    }

    /// A quem vê este canal.
    /// `whose`: só esta pessoa e quem cuida das mensagens.
    fn tell_channel(&self, tell: &Tell, channel: i64, whose: Option<PublicKey>) {
        // Na dúvida, ninguém recebe.
        let Ok(door) = lock(&self.store).door(Kind::Text, channel) else { return };
        let sees = |it: &Rights| it.enters(&door) && it.eyes().see(whose);
        let all: Vec<_> = self.rights().iter().filter(|it| sees(it)).map(|it| it.key).collect();
        // Um programa que não conhece a conversa dos canais de voz só tocaria um aviso sem motivo.
        let is_talk = lock(&self.store).is_talk(channel).unwrap_or(false);
        self.tell_seats(tell, |seat| all.contains(&seat.key) && (seat.moves || !is_talk));
    }

    pub fn show_members(&self) {
        let _turn = lock(&self.turn);
        let (mut members, waiting, banned) = {
            let store = lock(&self.store);
            let read = |waiting| store.members(waiting).unwrap_or_default();
            (read(false), read(true), store.banned().unwrap_or_default())
        };
        if let Some(switch) = &self.switch {
            let hushed = members.iter().filter(|it| !it.hushed.is_empty());
            lock(switch).set_hushed(hushed.map(|it| (it.key, it.hushed.clone())).collect());
        }
        let mut online: Vec<_> = lock(&self.seats)
            .values()
            .filter(|seat| seat.mood.is_visible())
            .map(|seat| (seat.key, (seat.mood, seat.phrase.clone())))
            .collect();
        // O robô da rádio não se liga ao servidor: está aqui enquanto alguém toca por ele.
        let radio = self.radio_bot().filter(|_| self.radio_is_on());
        online.extend(radio.map(|bot| (bot, Default::default())));
        let hears: Vec<_> =
            lock(&self.seats).values().filter(|seat| seat.level > 7).map(|seat| seat.key).collect();
        // Com a conta em dois computadores, o que ficou parado não faz a pessoa parecer ausente.
        online.sort_by_key(|(_, (mood, _))| *mood == Mood::Away);
        // Só pelo celular: nenhum computador dela está aqui.
        let desks: Vec<_> = lock(&self.seats)
            .values()
            .filter(|seat| seat.mood.is_visible() && !seat.is_phone)
            .map(|seat| seat.key)
            .collect();
        for member in &mut members {
            let seen = online.iter().find(|(key, _)| *key == member.key).map(|(_, it)| it.clone());
            member.online = seen.is_some();
            (member.mood, member.phrase) = seen.unwrap_or_default();
            member.whispers = member.online && hears.contains(&member.key);
            member.on_phone =
                member.online && !desks.contains(&member.key) && radio != Some(member.key);
        }
        // Só quem pode aceitar fica sabendo de quem espera, e de quem está bloqueado.
        let (greeters, others): (Vec<_>, Vec<_>) =
            self.rights().into_iter().partition(|it| it.can(Power::People));
        let is_in = |all: &[Rights], key| all.iter().any(|it| it.key == key);
        let mut watched = members.clone();
        let guarded = lock(&self.store).guarded().unwrap_or_default();
        watched.iter_mut().for_each(|it| it.guarded = guarded.contains(&it.key));
        let full = Tell::Members { members: watched, waiting };
        self.tell(&full, |key| is_in(&greeters, key));
        self.tell(&Tell::Banned(banned), |key| is_in(&greeters, key));
        let usual = Tell::Members { members, waiting: Vec::new() };
        self.tell(&usual, |key| is_in(&others, key));
        self.tell(&Tell::Banned(Vec::new()), |key| is_in(&others, key));
    }

    fn show_grades(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let grades = lock(&self.store).grades().unwrap_or_default();
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Grades(grades), |key| wants(key) && inside.contains(&key));
    }

    fn show_image(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let image = lock(&self.store).image().unwrap_or_default();
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Image(image), |key| wants(key) && inside.contains(&key));
    }

    /// O que há em volta dos canais, e muda com quem os vê: as imagens e as categorias.
    fn show_signs(&self, wants: impl Fn(PublicKey) -> bool) {
        self.show_pictures(&wants);
        self.show_categories(&wants);
        self.show_rooms(&wants);
    }

    /// A ordem dos canais, sem dizer que há outros.
    fn show_rooms(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let all = lock(&self.store).rooms().unwrap_or_default();
        let known: Vec<_> =
            all.into_iter().filter_map(|room| Some((room, self.door_of(&room)?))).collect();
        for rights in self.rights().into_iter().filter(|it| wants(it.key)) {
            let seen = known.iter().filter(|(_, door)| rights.sees(door));
            let seen = seen.map(|(room, _)| *room).collect();
            self.tell(&Tell::Rooms(seen), |key| key == rights.key);
        }
    }

    fn door_of(&self, room: &Sign) -> Option<Door> {
        let (kind, id) = match room {
            Sign::Server => return None,
            Sign::Text(id) => (Kind::Text, *id),
            Sign::Voice(id) => (Kind::Voice, *id),
        };
        lock(&self.store).door(kind, id).ok()
    }

    /// Uma categoria em que a pessoa não vê nada não aparece para ela, a não ser que cuide delas.
    fn show_categories(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let all = lock(&self.store).categories().unwrap_or_default();
        let rooms = all.iter().flat_map(|it| it.rooms.iter().copied());
        let known: Vec<_> = rooms.filter_map(|room| Some((room, self.door_of(&room)?))).collect();
        for rights in self.rights().into_iter().filter(|it| wants(it.key)) {
            let sees =
                |room: &Sign| known.iter().any(|(it, access)| it == room && rights.sees(access));
            let mut seen = all.clone();
            seen.iter_mut().for_each(|it| it.rooms.retain(sees));
            if !rights.can(Power::Channels) {
                seen.retain(|it| !it.rooms.is_empty());
            }
            self.tell(&Tell::Categories(seen), |key| key == rights.key);
        }
    }

    /// Muda as categorias, e conta a todos.
    fn sort_out(&self, change: impl FnOnce(&mut Vec<Category>) -> Answer) -> Answer {
        let store = lock(&self.store);
        let mut all = store.categories().map_err(broken)?;
        change(&mut all)?;
        store.set_categories(&all).map_err(broken)?;
        drop(store);
        self.show_categories(|_| true);
        Ok(())
    }

    /// A de um canal, só a quem o vê.
    fn show_pictures(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let signs = lock(&self.store).signs().unwrap_or_default();
        let access = |of: &Sign| {
            let (kind, id) = match of {
                Sign::Server => return Some(Door::default()),
                Sign::Text(id) => (Kind::Text, *id),
                Sign::Voice(id) => (Kind::Voice, *id),
            };
            // Na dúvida, ninguém recebe.
            lock(&self.store).door(kind, id).ok()
        };
        let signs: Vec<_> =
            signs.into_iter().filter_map(|(of, face)| Some((access(&of)?, (of, face)))).collect();
        for rights in self.rights().into_iter().filter(|it| wants(it.key)) {
            let seen = signs.iter().filter(|(door, _)| rights.sees(door));
            let seen = seen.map(|(_, sign)| sign.clone()).collect();
            self.tell(&Tell::Signs(seen), |key| key == rights.key);
        }
    }

    fn show_approval(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let approval = self.approval(&lock(&self.store));
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Approval(approval), |key| wants(key) && inside.contains(&key));
    }

    fn show_rules(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let (relay, strict) = (self.switch.is_some(), self.is_strict());
        let guarded = lock(&self.store).guarded().unwrap_or_default();
        let radio = Some(self.radio_room());
        let adult = self.adult();
        let (limits, free) = (self.limits(), self.files.free());
        let rights = self.rights();
        let (radio_rules, radio_bot) = (self.radio_rules(), self.radio_bot());
        let adult_for = lock(&self.store).adult_for().unwrap_or_default();
        let arrivals = self.most_arrivals(&lock(&self.store));
        let (screens, justice) = (self.screens(), self.justice_mark());
        let age = self.least_age(&lock(&self.store));
        let (share, previews) = (self.share(), self.makes_previews());
        for (key, _) in self.inside().into_iter().filter(|(key, _)| wants(*key)) {
            for knows in [true, false] {
                // Com o repasse, ninguém vê o IP de ninguém. Não é uma escolha: quem pudesse desligar
                // isto veria o dos outros. Na casa de alguém, cada um se liga direto, e o repasse é a
                // reserva. Um programa de antes da 0.21.0 não prometeu isso a quem o usa: continua
                // escondido.
                let hidden = relay && !(self.is_home && knows);
                let mine = rights.iter().find(|it| it.key == key);
                let sees = |door: &Option<Door>| {
                    let is_seen = |it: &Rights| door.as_ref().is_none_or(|door| it.sees(door));
                    mine.is_some_and(is_seen)
                };
                let is_owner = mine.is_some_and(|it| it.role == Role::Owner);
                let rules = Rules {
                    relay,
                    hidden,
                    strict,
                    guarded: guarded.contains(&key),
                    radio,
                    adult: Some(
                        adult.iter().filter(|(_, door)| sees(door)).map(|(of, _)| *of).collect(),
                    ),
                    space: Some(Space {
                        limits,
                        most: is_owner.then(|| self.most_space(limits.used, free)),
                        free: free.filter(|_| is_owner),
                    }),
                    bridges: relay && !self.is_home,
                    paths: relay && !self.is_home,
                    radio_rules: Some(radio_rules.clone()),
                    radio_bot,
                    rooms: Some(self.lets_rooms()),
                    adult_for: Some(adult_for.clone()),
                    justice: Some(justice.clone()),
                    age: Some(age),
                    share: Some(share),
                    previews,
                    arrivals: (relay && !self.is_home).then_some(arrivals),
                    screens: (relay && !self.is_home).then_some(screens),
                    offered: if relay && !self.is_home {
                        Ceiling::ALL.to_vec()
                    } else {
                        Vec::new()
                    },
                };
                self.tell_seats(&Tell::Rules(rules), |seat| {
                    seat.key == key && (seat.level > 5) == knows
                });
            }
        }
    }

    /// Conta a quem acabou de ser aceito tudo o que há aqui.
    fn receive(&self, key: PublicKey) -> Answer {
        for knows in [true, false] {
            let welcome = self.welcome(key, knows)?;
            self.tell_seats(&welcome, |seat| seat.key == key && (seat.level > 3) == knows);
        }
        self.show_reads(key);
        self.show_grades(|other| other == key);
        self.show_image(|other| other == key);
        self.show_signs(|other| other == key);
        self.show_approval(|other| other == key);
        self.show_rules(|other| other == key);
        self.show_newest(key);
        // A todos: quem está em um canal de voz só deixa entrar quem ele sabe que pode.
        self.show_voices(|_| true);
        Ok(())
    }

    /// Os canais de texto que esta pessoa vê. `knows`: o programa dela entende o PIN. Os outros nem
    /// ficam sabendo de um canal em que não têm como entrar.
    fn channels_of(
        &self,
        rights: &Rights,
        knows: bool,
    ) -> std::result::Result<Vec<Channel>, Trouble> {
        let store = lock(&self.store);
        let mut channels = Vec::new();
        for mut channel in store.channels().map_err(broken)? {
            let door = store.door(Kind::Text, channel.id).map_err(broken)?;
            let passes = rights.passes(&door);
            if !rights.sees(&door) || !(passes || knows) {
                continue;
            }
            channel.locked = door.opened.is_some().then_some(!passes);
            channel.circle = door.circle;
            // Que alguém escreveu a quem cuida do canal também não é da conta dos outros.
            channel.last = if passes {
                store.last_for(channel.id, rights.eyes()).map_err(broken)?
            } else {
                0
            };
            channels.push(channel);
        }
        Ok(channels)
    }

    pub fn welcome(&self, key: PublicKey, knows: bool) -> std::result::Result<Tell, Trouble> {
        let server = self.name();
        let rights = self.rights_of(key).ok_or(Trouble::NotAllowed)?;
        let channels = self.channels_of(&rights, knows)?;
        let (role, limits) = (rights.role, self.limits());
        let version = env!("CARGO_PKG_VERSION").to_owned();
        Ok(Tell::Welcome { server, role, limits, channels, version })
    }

    /// O que esta pessoa já leu, aos dispositivos dela.
    fn show_reads(&self, key: PublicKey) {
        if self.rights_of(key).is_some() {
            let tell = Tell::Reads(lock(&self.store).reads(key).unwrap_or_default());
            self.tell_seats(&tell, |seat| seat.key == key && seat.level > 12);
        }
    }

    fn show_channels(&self) -> Answer {
        let turn = lock(&self.turn);
        for rights in self.rights() {
            for knows in [true, false] {
                let tell = Tell::Channels(self.channels_of(&rights, knows)?);
                self.tell_seats(&tell, |seat| seat.key == rights.key && (seat.level > 3) == knows);
            }
        }
        self.show_circles();
        drop(turn);
        // Quem passou a ver um canal também fica sabendo se ele é +18.
        self.show_rules(|_| true);
        Ok(())
    }

    /// Os canais de voz que cada um vê e quem está neles, a quem está dentro e `wants`.
    fn show_voices(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let mut all = lock(&self.store).voices().unwrap_or_default();
        for seat in lock(&self.seats).values() {
            let voice = all.iter_mut().find(|voice| Some(voice.id) == seat.voice);
            if let Some(voice) = voice.filter(|voice| !voice.people.contains(&seat.key)) {
                voice.people.push(seat.key);
                if seat.doing != Doing::default() {
                    voice.doing.push((seat.key, seat.doing));
                }
            }
        }
        let rights = self.rights();
        let mut doors = HashMap::new();
        for voice in &mut all {
            // A ordem não muda a cada aviso.
            voice.people.sort_unstable_by_key(|key| key.0);
            voice.doing.sort_unstable_by_key(|(key, _)| key.0);
            // Na dúvida, ninguém entra.
            let Ok(door) = lock(&self.store).door(Kind::Voice, voice.id) else { continue };
            voice.allowed = rights.iter().filter(|it| it.enters(&door)).map(|it| it.key).collect();
            voice.circle.clone_from(&door.circle);
            voice.locked = door.opened.is_some().then_some(false);
            doors.insert(voice.id, door);
        }
        let relay = self.switch.is_some() && !self.is_inside;
        for it in rights.iter().filter(|it| wants(it.key)) {
            for knows in [true, false] {
                let seen = |voice: &VoiceChannel| {
                    let door = doors.get(&voice.id).filter(|door| it.sees(door))?;
                    if it.passes(door) {
                        return Some(voice.clone());
                    }
                    // Sem o PIN, só o nome e quem está lá: a senha da conversa não sai daqui.
                    let (secret, pass) = Default::default();
                    let (locked, talk) = (Some(true), None);
                    let allowed = Vec::new();
                    let voice =
                        VoiceChannel { secret, pass, locked, talk, allowed, ..voice.clone() };
                    knows.then_some(voice)
                };
                let all = all.iter().filter_map(seen).collect();
                self.tell_seats(&Tell::Voices { all, relay }, |seat| {
                    seat.key == it.key && (seat.level > 3) == knows
                });
            }
        }
    }

    /// Quem pode entrar em cada canal de voz.
    fn allowed(&self) -> Vec<(i64, Vec<PublicKey>)> {
        let voices = lock(&self.store).voices().unwrap_or_default();
        let rights = self.rights();
        let allowed = |voice: &VoiceChannel| {
            let door = lock(&self.store).door(Kind::Voice, voice.id).ok();
            let all = rights.iter().filter(|it| door.as_ref().is_some_and(|door| it.enters(door)));
            all.map(|it| it.key).collect()
        };
        voices.iter().map(|voice| (voice.id, allowed(voice))).collect()
    }

    /// Muda quem pode o quê, e conta a todos. Quem perdeu um canal de voz sai dele, e a senha que
    /// conhecia deixa de valer.
    fn regroup(&self, change: impl FnOnce(&mut Store) -> Answer) -> Answer {
        let before = self.allowed();
        change(&mut lock(&self.store))?;
        let after = self.allowed();
        for (id, old) in before {
            let now = after.iter().find(|(known, _)| *known == id).map(|(_, now)| now);
            let lost: Vec<_> =
                old.into_iter().filter(|key| now.is_none_or(|now| !now.contains(key))).collect();
            if lost.is_empty() {
                continue;
            }
            if let Ok(secret) = random_secret() {
                lock(&self.store).set_voice_secret(id, &secret).map_err(broken)?;
            }
            for key in lost {
                if let Some(switch) = &self.switch {
                    lock(switch).dismiss_from(key, id);
                }
                let mut seats = lock(&self.seats);
                let theirs = seats.values_mut().filter(|seat| seat.key == key);
                theirs.filter(|seat| seat.voice == Some(id)).for_each(|seat| seat.voice = None);
            }
        }
        self.show_grades(|_| true);
        self.show_members();
        self.show_voices(|_| true);
        self.show_signs(|_| true);
        self.show_channels()
    }

    /// Se esta pessoa pode baixar isto: uma foto de perfil, ou algo que está em um canal que ela vê.
    pub fn can_read(&self, key: PublicKey, sha256: &str) -> bool {
        let Some(rights) = self.rights_of(key) else { return false };
        let playing =
            lock(&self.musics).values().find(|it| it.0.sha256 == sha256).map(|it| it.0.voice);
        let store = lock(&self.store);
        let hears = |voice| store.door(Kind::Voice, voice).is_ok_and(|door| rights.enters(&door));
        if playing.is_some_and(hears) {
            return true;
        }
        store.is_face(sha256).unwrap_or(false)
            || store.cited_in(sha256, rights.eyes()).unwrap_or_default().into_iter().any(
                |channel| store.door(Kind::Text, channel).is_ok_and(|door| rights.enters(&door)),
            )
    }

    /// O teto das telas só vale onde todas passam por aqui.
    pub fn keep_ceiling(&self) {
        if let Some(switch) = self.switch.as_ref().filter(|_| !self.is_home) {
            lock(switch).set_ceiling(self.screens().rate());
        }
    }

    /// As salas emprestadas, e os caminhos entre dispositivos.
    fn lend_all(&self, switch: &Mutex<Switch<Origin>>) {
        let rooms = lent(&lock(&self.store));
        let bridges = lock(&self.bridges).all();
        lock(switch).lend(rooms.into_iter().chain(bridges));
    }

    /// Alguém deixou de ser membro: o que ele sabia dos canais de voz não serve mais.
    fn shut_out(&self, key: PublicKey) {
        // O que um bot tocava para com ele.
        if self.quiet_down(|music| music.by == key) {
            self.show_musics(|_| true);
        }
        if let Some(switch) = &self.switch {
            lock(switch).dismiss_all(key);
            let had = lock(&self.bridges).drop_all(key);
            if had {
                self.lend_all(switch);
            }
        }
        let store = lock(&self.store);
        let _ = store.set_face(key, None);
        let _ = store.set_banner(key, None);
        let _ = store.set_effect(key, None);
        let _ = store.drop_likeness(key);
        let _ = store.leave_doors(key);
        drop(store);
        self.settle_wishes();
        self.renew_voices();
        self.show_voices(|other| other != key);
        // Os canais só de alguns mostram de quem são.
        let _ = self.show_channels();
    }

    fn voice(
        &self,
        (id, key): (u64, PublicKey),
        channel: Option<i64>,
        ticket: &str,
        doing: Doing,
    ) -> Answer {
        let allowed = self.allowed();
        let may = |id| allowed.iter().any(|(known, who)| *known == id && who.contains(&key));
        if channel.is_some_and(|id| !may(id)) {
            return Err(Trouble::Gone);
        }
        // Quem já fala no canal continua, se as regras mudarem no meio.
        let now = lock(&self.seats).get(&id).and_then(|seat| seat.voice);
        if channel.is_some() && channel != now {
            self.has_agreed(&self.rights_of(key).ok_or(Trouble::NotAllowed)?)?;
        }
        if let (Some(switch), Ok(ticket)) = (&self.switch, ticket.parse()) {
            match channel {
                Some(room) => lock(switch).admit(ticket, key, room, Instant::now()),
                None => lock(switch).dismiss(ticket, Instant::now()),
            }
        }
        if let Some(seat) = lock(&self.seats).get_mut(&id) {
            // O que ele contou antes de saber não traz a voz de volta.
            if seat.gave_way && channel.is_some() {
                return Ok(());
            }
            seat.gave_way = false;
        }
        let mut others = Vec::new();
        for (at, seat) in lock(&self.seats).iter_mut() {
            if *at == id {
                (seat.voice, seat.doing) = (channel, doing);
            } else if channel.is_some()
                && seat.key == key
                && seat.voice.is_some()
                && seat.level > 11
            {
                // A voz de alguém sai de um dispositivo só: o último em que entrou.
                (seat.voice, seat.doing, seat.gave_way) = (None, Doing::default(), true);
                let _ = seat.out.try_send(Tell::SpeaksElsewhere);
                seat.bell.ring();
                others.push(*at);
            }
        }
        self.end_radio(|voice, it| others.contains(&it) || (it == id && channel != Some(voice)));
        self.forget_glimpses();
        self.show_voices(|_| true);
        Ok(())
    }

    /// Só vale enquanto a pessoa transmite no canal em que a mostrou.
    fn forget_glimpses(&self) {
        let shows: Vec<_> = {
            let seats = lock(&self.seats);
            let shows = seats.values().filter(|seat| seat.doing.screen);
            shows.filter_map(|seat| Some((seat.key, seat.voice?))).collect()
        };
        lock(&self.glimpses).retain(|key, (it, _)| shows.contains(&(*key, it.voice)));
    }

    /// Cedo demais, ou depois de a transmissão acabar, ela só é ignorada: outra vem mais tarde.
    fn glimpse(&self, (id, who): (u64, PublicKey), picture: String) -> Answer {
        let is_gone = picture.is_empty();
        if !is_gone && !Glimpse::is_right(&picture) {
            return Err(Trouble::TooBig);
        }
        let voice = {
            let seats = lock(&self.seats);
            seats.get(&id).filter(|seat| seat.doing.screen).and_then(|seat| seat.voice)
        };
        let Some(voice) = voice else { return Ok(()) };
        let mut all = lock(&self.glimpses);
        let is_early =
            all.get(&who).is_some_and(|(it, at)| it.voice == voice && at.elapsed() < GLIMPSES);
        if is_early && !is_gone {
            return Ok(());
        }
        let new = Glimpse { who, voice, picture };
        if is_gone {
            all.remove(&who);
        } else {
            all.insert(who, (new.clone(), Instant::now()));
        }
        drop(all);
        // Só a quem pode entrar e ver a transmissão inteira.
        let allowed = self.allowed();
        let may = allowed.iter().find(|(id, _)| *id == voice).map(|(_, who)| who);
        self.tell(&Tell::Glimpsed(new), |key| may.is_some_and(|may| may.contains(&key)));
        Ok(())
    }

    /// As que há agora, a quem acaba de chegar.
    fn show_glimpses(&self, to: PublicKey) {
        self.forget_glimpses();
        let allowed = self.allowed();
        let may = |voice| allowed.iter().any(|(id, who)| *id == voice && who.contains(&to));
        let all = lock(&self.glimpses);
        let all = all.values().filter(|(it, _)| may(it.voice)).map(|(it, _)| it.clone()).collect();
        self.tell(&Tell::Glimpses(all), |key| key == to);
    }

    fn face(&self, key: PublicKey, face: Option<&Face>) -> Answer {
        let store = lock(&self.store);
        check_face(&store, face)?;
        store.set_face(key, face).map_err(broken)?;
        drop(store);
        self.show_members();
        self.drop_loose();
        Ok(())
    }

    fn banner(&self, key: PublicKey, banner: Option<&Face>) -> Answer {
        let store = lock(&self.store);
        check_face(&store, banner)?;
        store.set_banner(key, banner).map_err(broken)?;
        drop(store);
        self.show_members();
        self.drop_loose();
        Ok(())
    }

    fn effect(&self, key: PublicKey, effect: Option<&Face>) -> Answer {
        let store = lock(&self.store);
        check_face(&store, effect)?;
        store.set_effect(key, effect).map_err(broken)?;
        drop(store);
        self.show_members();
        self.drop_loose();
        Ok(())
    }

    fn image(&self, image: Option<&Face>) -> Answer {
        let store = lock(&self.store);
        check_face(&store, image)?;
        store.set_image(image).map_err(broken)?;
        drop(store);
        self.show_image(|_| true);
        self.drop_loose();
        Ok(())
    }

    /// Um canal de texto da lista, ou um de voz. A conversa de um de voz não conta.
    fn has_channel(&self, kind: Kind, id: i64) -> Answer {
        let store = lock(&self.store);
        let is_there = match kind {
            Kind::Text => store.channels().map_err(broken)?.iter().any(|it| it.id == id),
            Kind::Voice => store.voices().map_err(broken)?.iter().any(|it| it.id == id),
        };
        if is_there { Ok(()) } else { Err(Trouble::Gone) }
    }

    fn preview(&self, key: PublicKey, of: &str, preview: LinkPreview) -> Answer {
        // Aqui quem as faz é o servidor: a que alguém manda pronta pode dizer qualquer coisa.
        if self.makes_previews() == Some(true) {
            return Ok(());
        }
        let store = lock(&self.store);
        // Apagada enquanto a página abria.
        let Some((id, channel, text)) = store.signed_by(key, of).map_err(broken)? else {
            return Ok(());
        };
        let is_right = text.contains(&preview.link)
            && !preview.link.is_empty()
            && preview.title.chars().count() <= LinkPreview::MOST_TITLE
            && preview.is_from(key, self.key, of);
        if !is_right {
            return Err(Trouble::NotAllowed);
        }
        if let Some(picture) = &preview.picture {
            match store.has_file(picture).map_err(broken)? {
                Some(size) if size <= LinkPreview::MOST_PICTURE => {}
                Some(_) => return Err(Trouble::TooBig),
                None => return Err(Trouble::Gone),
            }
        }
        let is_first = store.set_preview(id, &preview).map_err(broken)?;
        drop(store);
        if is_first {
            let whose = lock(&self.store).whose(id).map_err(broken)?.and_then(|it| it.2);
            self.tell_channel(&Tell::Previewed { id, channel, preview }, channel, whose);
        }
        Ok(())
    }

    /// Desliga todos os programas desta pessoa, para ela chegar de novo em outra situação.
    fn reseat(&self, key: PublicKey) {
        lock(&self.seats).retain(|_, seat| {
            seat.bell.ring();
            seat.key != key
        });
    }

    /// Depois de apagar mensagens, some com os arquivos que só elas citavam.
    fn drop_loose(&self) {
        let playing: Vec<_> = lock(&self.musics)
            .values()
            .filter(|(it, _)| !it.live)
            .map(|(it, _)| (it.sha256.clone(), it.size))
            .collect();
        let store = lock(&self.store);
        for (sha256, size) in playing {
            let _ = store.add_file(&sha256, size, now());
        }
        let loose = store.drop_loose_files(now(), PATIENCE).unwrap_or_default();
        drop(store);
        loose.iter().for_each(|sha256| self.files.delete(sha256));
    }

    fn tell_deleted(&self, all: Vec<Gone>) {
        for (id, channel, whose) in all {
            self.tell_channel(&Tell::Deleted { id, channel }, channel, whose);
        }
        self.drop_loose();
    }

    pub fn sweep(&self) {
        let expired = lock(&self.store).expire(now()).unwrap_or_default();
        self.tell_deleted(expired);
        self.files.sweep();
    }

    /// Os prazos que acabaram. Chamar algumas vezes por minuto.
    pub fn tick(&self) {
        self.end_terms();
        let _ = self.ripen();
        self.close_idle();
    }

    /// Tira do ar o aviso do megafone que venceu. Barato: chamar a cada segundo.
    pub fn hush(&self) {
        let until = self.hushes.load(Ordering::Relaxed);
        if until == 0 || until > now() {
            return;
        }
        let is_over = {
            let store = lock(&self.store);
            let until = store.shout().ok().flatten().and_then(|it| it.until);
            let is_over = until.is_some_and(|it| it <= now());
            if is_over && store.set_shout(None).is_err() {
                return;
            }
            self.hushes.store(until.filter(|_| !is_over).unwrap_or(0), Ordering::Relaxed);
            is_over
        };
        if is_over {
            self.show_shout(|_| true);
        }
    }

    /// Leva alguém a outro canal de voz. Quem muda é o programa dela: aqui só se pede.
    fn carry(&self, mine: &Rights, other: PublicKey, channel: i64, keep: bool) -> Answer {
        if !mine.can(Power::People) {
            return Err(Trouble::NotAllowed);
        }
        let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
        if other != mine.key && theirs.role > mine.role {
            return Err(Trouble::NotAllowed);
        }
        let voices = lock(&self.store).voices().map_err(broken)?;
        // Os dois precisam poder entrar nele.
        let door = lock(&self.store).door(Kind::Voice, channel).map_err(broken)?;
        let is_open = mine.enters(&door) && theirs.enters(&door);
        if !is_open || voices.iter().all(|voice| voice.id != channel) {
            return Err(Trouble::Gone);
        }
        let by = {
            let store = lock(&self.store);
            let members = store.members(false).map_err(broken)?;
            members.into_iter().find(|it| it.key == mine.key).map(|it| it.name).unwrap_or_default()
        };
        let mut seats = lock(&self.seats);
        let inside = |seat: &&mut Seat| seat.key == other && seat.voice.is_some();
        let mut found: Vec<_> = seats.values_mut().filter(inside).collect();
        if found.is_empty() {
            return Err(Trouble::Gone);
        }
        found.retain(|seat| seat.moves);
        if found.is_empty() {
            return Err(Trouble::Old);
        }
        for seat in found.into_iter().filter(|seat| seat.voice != Some(channel)) {
            let _ = seat.out.try_send(Tell::Carried { channel, by: by.clone(), keep });
            seat.bell.ring();
        }
        Ok(())
    }

    /// Tira alguém do canal de voz em que está. Devolve o canal.
    /// `is_guest`: está em uma sala que eu abri.
    fn expel(
        &self,
        mine: &Rights,
        other: PublicKey,
        is_guest: bool,
    ) -> std::result::Result<i64, Trouble> {
        let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
        let is_below = mine.is_above(&theirs) || (is_guest && !theirs.can(Power::People));
        if other == mine.key || !is_below {
            return Err(Trouble::NotAllowed);
        }
        let by = self.named(mine.key).name;
        let mut seats = lock(&self.seats);
        let mut inside: Vec<_> =
            seats.values_mut().filter(|it| it.key == other && it.voice.is_some()).collect();
        let channel = inside.first().and_then(|seat| seat.voice).ok_or(Trouble::Gone)?;
        // Um programa antigo não entende, e continuaria na conversa.
        inside.retain(|seat| seat.level > 0);
        if inside.is_empty() {
            return Err(Trouble::Old);
        }
        for seat in inside {
            (seat.voice, seat.doing) = (None, Doing::default());
            let _ = seat.out.try_send(Tell::Expelled { by: by.clone() });
            seat.bell.ring();
        }
        Ok(channel)
    }

    /// Só entre canais que a pessoa vê.
    fn arrange(
        &self,
        kind: Kind,
        id: i64,
        before: Option<i64>,
        sees: impl Fn(Kind, i64) -> Answer,
    ) -> Answer {
        sees(kind, id)?;
        before.map_or(Ok(()), |before| sees(kind, before))?;
        let is_done = lock(&self.store).move_channel(kind, id, before).map_err(broken)?;
        if is_done { Ok(()) } else { Err(Trouble::Gone) }
    }

    /// Atende quem está dentro. `reply` vai só para quem pediu.
    pub fn answer(
        &self,
        (id, key): (u64, PublicKey),
        ask: Ask,
        reply: &mut dyn FnMut(Tell),
    ) -> Answer {
        let seat = id;
        // Quem espera ser aceito também precisa mostrar que continua aqui.
        if matches!(ask, Ask::Ping) {
            reply(Tell::Pong);
            return Ok(());
        }
        let rights = self.rights_of(key).ok_or(Trouble::NotAllowed)?;
        let role = rights.role;
        // O servidor pode pedir a segunda verificação de quem manda em algo.
        let proven = || {
            // Um bot não tem celular: quem o criou já provou quem é.
            let is_weak = self.is_strict() && !self.is_guarded(key) && !self.is_made(key);
            if is_weak { Err(Trouble::NeedsGuard) } else { Ok(()) }
        };
        let needs = |least: Role| if role >= least { proven() } else { Err(Trouble::NotAllowed) };
        let can = |power| if rights.can(power) { proven() } else { Err(Trouble::NotAllowed) };
        // Um canal que a pessoa não vê é, para ela, um que não existe.
        let sees = |kind, channel| {
            let door = lock(&self.store).door(kind, channel).map_err(broken)?;
            if rights.enters(&door) { Ok(()) } else { Err(Trouble::Gone) }
        };
        // Quem ficou de fora de um canal só de alguns ainda pode apagá-lo, sem ler nada.
        let drops = |kind, channel| {
            let door = lock(&self.store).door(kind, channel).map_err(broken)?;
            let is_apart = role >= Role::Admin && door.circle.is_some();
            if is_apart || rights.enters(&door) { Ok(()) } else { Err(Trouble::Gone) }
        };
        // O autor e o canal de uma mensagem que esta pessoa vê. As outras não existem para ela.
        let known = |id: i64| {
            let found = lock(&self.store).whose(id).map_err(broken)?.ok_or(Trouble::Gone)?;
            sees(Kind::Text, found.1)?;
            if rights.eyes().see(found.2) { Ok(found) } else { Err(Trouble::Gone) }
        };
        // Os canais em que esta pessoa pode procurar.
        let searched = || -> std::result::Result<Vec<i64>, Trouble> {
            let voices = lock(&self.store).voices().map_err(broken)?;
            let talks = voices.into_iter().filter(|voice| sees(Kind::Voice, voice.id).is_ok());
            let talks = talks.filter_map(|voice| Some(voice.talk?.id));
            let channels = self.channels_of(&rights, false)?.into_iter().map(|it| it.id);
            Ok(channels.chain(talks).collect())
        };
        match ask {
            Ask::Say { ticket, post } => {
                sees(Kind::Text, post.channel)?;
                // De um programa que não conhece isto: o que era só para a administração não vai a ninguém.
                if role >= Role::Admin && Brief::is_order(&post.text) {
                    return Err(Trouble::NotAllowed);
                }
                self.may_speak(&rights)?;
                self.may_share(&rights, &post.text, !post.files.is_empty())?;
                self.say(&rights, ticket, post, reply)?;
            }
            Ask::History { channel, before } => {
                sees(Kind::Text, channel)?;
                let page = lock(&self.store).page(channel, before, rights.eyes());
                let (all, more) = page.map_err(broken)?;
                reply(Tell::Page { channel, all, more });
            }
            Ask::Count { channel, after, before } => {
                sees(Kind::Text, channel)?;
                let range = (after, before);
                let count = lock(&self.store).count(channel, range, rights.eyes(), MOST_COUNTED);
                let count = count.map_err(broken)?;
                reply(Tell::Counted { channel, after, before, count });
            }
            Ask::Search { text } => {
                // Antes de prender os dados: saber dos canais também os prende.
                let channels = searched()?;
                let all = lock(&self.store).search(&text, &channels, rights.eyes());
                let all = all.map_err(broken)?;
                reply(Tell::Found { text, all, more: false, before: None });
            }
            Ask::Sift { text, sieve } => {
                let mut channels = searched()?;
                channels.retain(|id| sieve.channel.is_none_or(|only| only == *id));
                let all = lock(&self.store).sift(&text, &sieve, &channels, rights.eyes());
                let (all, more) = all.map_err(broken)?;
                reply(Tell::Found { text, all, more, before: sieve.before });
            }
            Ask::Delete { id } => {
                let (author, channel, whose) = known(id)?;
                if author != key {
                    can(Power::Messages)?;
                }
                lock(&self.store).delete(id).map_err(broken)?;
                self.tell_deleted(vec![(id, channel, whose)]);
                if author != key {
                    let (who, place) = (self.named(author), self.place(channel));
                    self.note(key, &Deed::Deleted { who, place });
                }
            }
            Ask::Edit { id, edit } => {
                known(id)?;
                self.may_speak(&rights)?;
                self.may_share(&rights, &edit.text, false)?;
                let said = lock(&self.store).said(id).map_err(broken)?.ok_or(Trouble::Gone)?;
                self.edit(key, &said, edit)?;
            }
            Ask::Edits { id } => {
                known(id)?;
                let all = lock(&self.store).edits(id, Edit::MOST).map_err(broken)?;
                reply(Tell::Edits { id, all });
            }
            Ask::Admit { key, yes } => {
                can(Power::People)?;
                let who = self.named(key);
                let store = lock(&self.store);
                if store.standing(key).map_err(broken)? != Some(Standing::Waiting) {
                    return Err(Trouble::Gone);
                }
                if yes {
                    store.place(key, "", Standing::In(Role::Member), now()).map_err(broken)?;
                } else {
                    store.forget_member(key).map_err(broken)?;
                }
                drop(store);
                if yes {
                    self.receive(key)?;
                } else {
                    let no = Tell::Refused(nekoyobu_hub::Refusal::No);
                    self.tell(&no, |other| other == key);
                    self.reseat(key);
                }
                let deed = if yes { Deed::Admitted { who } } else { Deed::TurnedAway { who } };
                self.note(rights.key, &deed);
                self.show_members();
            }
            Ask::Hush { key: other, voice, on } => {
                can(Power::People)?;
                let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
                if other == key || !rights.is_above(&theirs) {
                    return Err(Trouble::NotAllowed);
                }
                if let Some(voice) = voice {
                    sees(Kind::Voice, voice)?;
                    let voices = lock(&self.store).voices().map_err(broken)?;
                    if voices.iter().all(|it| it.id != voice) {
                        return Err(Trouble::Gone);
                    }
                }
                lock(&self.store).hush(other, voice, on).map_err(broken)?;
                let place = voice.map(|voice| self.voice_name(voice));
                self.note(key, &Deed::Hushed { who: self.named(other), place, on });
                self.show_members();
            }
            Ask::Carry { key: other, channel, keep } => {
                can(Power::People)?;
                self.carry(&rights, other, channel, keep)?;
                let (who, place) = (self.named(other), self.voice_name(channel));
                self.note(key, &Deed::Carried { who, place });
            }
            Ask::Mood(mood) => {
                if let Some(seat) = lock(&self.seats).get_mut(&seat) {
                    seat.mood = mood;
                }
                self.show_members();
            }
            Ask::Badge(badge) => {
                if self.recognizes(key, Some(&badge)).is_none() {
                    if let Some(seat) = lock(&self.seats).get_mut(&seat) {
                        seat.badge = Some(badge.clone());
                    }
                    self.learn(key, Some(&badge));
                }
            }
            Ask::Pin { id, on } => {
                let (_, channel, whose) = known(id)?;
                can(Power::Messages)?;
                let turn = lock(&self.turn);
                let store = lock(&self.store);
                if on && store.pins(channel, rights.eyes()).map_err(broken)?.len() >= MOST_PINS {
                    return Err(Trouble::Full);
                }
                let has_changed = store.pin(id, on, now()).map_err(broken)?;
                drop(store);
                if has_changed {
                    self.tell_channel(&Tell::Pinned { id, channel, on }, channel, whose);
                    drop(turn);
                    self.note(key, &Deed::Pinned { place: self.place(channel), on });
                }
            }
            Ask::Pins { channel } => {
                sees(Kind::Text, channel)?;
                let all = lock(&self.store).pins(channel, rights.eyes()).map_err(broken)?;
                reply(Tell::Pins { channel, all });
            }
            Ask::Vote { id, options } => {
                let (_, channel, whose) = known(id)?;
                let store = lock(&self.store);
                let (poll, tally) = store.poll(id).map_err(broken)?.ok_or(Trouble::Gone)?;
                let mut options = options;
                options.sort_unstable();
                options.dedup();
                let is_right = options.iter().all(|it| usize::from(*it) < poll.options.len())
                    && (poll.many || options.len() < 2);
                if tally.closed || !is_right {
                    return Err(Trouble::NotAllowed);
                }
                store.vote(id, key, &options).map_err(broken)?;
                drop(store);
                self.show_tally(id, channel, whose)?;
            }
            Ask::ClosePoll { id } => {
                let (author, channel, whose) = known(id)?;
                if author != key {
                    can(Power::Messages)?;
                }
                lock(&self.store).close_poll(id).map_err(broken)?;
                self.show_tally(id, channel, whose)?;
            }
            Ask::React { id, emoji, on } => {
                self.may_speak(&rights)?;
                let (_, channel, whose) = known(id)?;
                if !Reaction::is_emoji(&emoji) {
                    return Err(Trouble::NotAllowed);
                }
                let _turn = lock(&self.turn);
                let store = lock(&self.store);
                let changed = store.react(id, key, &emoji, on).map_err(broken)?;
                let changed = changed.ok_or(Trouble::Full)?;
                let all = store.reactions(id).map_err(broken)?;
                drop(store);
                if changed {
                    self.tell_channel(&Tell::Reacted { id, channel, all }, channel, whose);
                }
            }
            Ask::NewCategory { name } => {
                can(Power::Channels)?;
                let name = title(&name)?;
                self.sort_out(|all| {
                    if all.len() >= Category::MOST {
                        return Err(Trouble::Full);
                    }
                    let id = all.iter().map(|it| it.id).max().unwrap_or(0) + 1;
                    all.push(Category { id, name: name.clone(), rooms: Vec::new() });
                    Ok(())
                })?;
                self.note(key, &Deed::CategoryNew { name });
            }
            Ask::RenameCategory { id, name } => {
                can(Power::Channels)?;
                let name = title(&name)?;
                self.sort_out(|all| {
                    let it = all.iter_mut().find(|it| it.id == id).ok_or(Trouble::Gone)?;
                    it.name = name;
                    Ok(())
                })?;
                self.note(key, &Deed::Sorted);
            }
            Ask::DropCategory { id } => {
                can(Power::Channels)?;
                let mut gone = String::new();
                self.sort_out(|all| {
                    let at = all.iter().position(|it| it.id == id).ok_or(Trouble::Gone)?;
                    gone = all.remove(at).name;
                    Ok(())
                })?;
                self.note(key, &Deed::CategoryGone { name: gone });
            }
            Ask::MoveCategory { id, before } => {
                can(Power::Channels)?;
                self.sort_out(|all| {
                    let at = all.iter().position(|it| it.id == id).ok_or(Trouble::Gone)?;
                    if before == Some(id) {
                        return Ok(());
                    }
                    let moved = all.remove(at);
                    let to = all.iter().position(|it| Some(it.id) == before);
                    all.insert(to.unwrap_or(all.len()), moved);
                    Ok(())
                })?;
                self.note(key, &Deed::Sorted);
            }
            Ask::Place { room, category } => {
                can(Power::Channels)?;
                match room {
                    Sign::Server => return Err(Trouble::NotAllowed),
                    Sign::Text(id) => sees(Kind::Text, id)?,
                    Sign::Voice(id) => sees(Kind::Voice, id)?,
                }
                self.sort_out(|all| {
                    if category.is_some_and(|id| all.iter().all(|it| it.id != id)) {
                        return Err(Trouble::Gone);
                    }
                    for it in all {
                        it.rooms.retain(|other| *other != room);
                        if Some(it.id) == category {
                            it.rooms.push(room);
                        }
                    }
                    Ok(())
                })?;
                self.note(key, &Deed::Sorted);
            }
            Ask::AddSound { name, sha256 } => {
                needs(Role::Owner)?;
                let name = title(&name)?;
                let store = lock(&self.store);
                if store.sounds().map_err(broken)?.len() >= Sound::MOST {
                    return Err(Trouble::Full);
                }
                let size = Some(&sha256).filter(|it| is_hash(it));
                let size = size.map(|it| store.has_file(it)).transpose().map_err(broken)?;
                match size.flatten() {
                    None => return Err(Trouble::Gone),
                    Some(size) if size > Sound::BIGGEST => return Err(Trouble::TooBig),
                    Some(_) => store.add_sound(&name, &sha256).map_err(broken)?,
                }
                drop(store);
                self.note(key, &Deed::SoundNew { name });
                self.show_sounds(|_| true);
            }
            Ask::DropSound { id } => {
                needs(Role::Owner)?;
                let store = lock(&self.store);
                let all = store.sounds().map_err(broken)?;
                let name = all.into_iter().find(|it| it.id == id).ok_or(Trouble::Gone)?.name;
                store.drop_sound(id).map_err(broken)?;
                drop(store);
                self.note(key, &Deed::SoundGone { name });
                self.show_sounds(|_| true);
                self.drop_loose();
            }
            Ask::PlaySound { id } => self.play_sound(key, seat, id)?,
            Ask::Report { id, reason } => self.accuse(key, &[id], &reason).map(drop)?,
            Ask::Accuse { marked, reason } => {
                let id = self.accuse(key, &marked, &reason)?;
                reply(self.case(key, id)?);
            }
            Ask::Case { id } => reply(self.case(key, id)?),
            Ask::Reports => {
                can(Power::Messages)?;
                reply(Tell::Reports(self.reports_for(key)));
            }
            Ask::CloseReport { id } => {
                can(Power::Messages)?;
                // Ninguém encerra uma denúncia sobre si.
                let all = self.reports_for(key);
                let report = all.into_iter().find(|it| it.id == id).ok_or(Trouble::Gone)?;
                lock(&self.store).drop_report(id).map_err(broken)?;
                self.note(key, &Deed::ReportClosed { who: report.about });
                self.show_reports();
            }
            Ask::Lock { of, pin } => {
                let room = room_of(of)?;
                let is_mine = room.0 == Kind::Voice && self.host_of(room.1) == Some(key);
                if !is_mine {
                    can(Power::Channels)?;
                }
                sees(room.0, room.1)?;
                self.has_channel(room.0, room.1)?;
                self.lock_room(room, pin.as_deref(), is_mine.then_some(key))?;
                let (place, on) = (self.room_name(room), pin.is_some());
                self.note(key, &Deed::Locked { place, on });
            }
            Ask::Unlock { of, pin } => self.open_room(&rights, room_of(of)?, &pin)?,
            Ask::Circle { of, people } => {
                needs(Role::Admin)?;
                let room = room_of(of)?;
                self.has_channel(room.0, room.1)?;
                self.circle(&rights, room, people)?;
            }
            Ask::Bot { key: other, on } => {
                can(Power::People)?;
                let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
                // Desde a 0.20.0, um bot é criado como um. A marca de antes só sai.
                if on || !rights.is_above(&theirs) {
                    return Err(Trouble::NotAllowed);
                }
                lock(&self.store).mark_bot(other, on).map_err(broken)?;
                self.note(key, &Deed::Bot { who: self.named(other), on });
                self.show_members();
            }
            Ask::Agree { id, yes } => {
                needs(Role::Admin)?;
                self.agree(key, id, yes)?;
            }
            Ask::Keep(new) => {
                if new.sealed.len() > Likeness::MOST {
                    return Err(Trouble::TooBig);
                }
                if lock(&self.store).set_likeness(key, &new).map_err(broken)? {
                    let tell = Tell::Kept(Some(new));
                    self.tell_seats(&tell, |seat| seat.key == key && seat.level > 3);
                }
            }
            Ask::Read(all) => {
                const MOST: usize = 500;
                if all.len() > MOST {
                    return Err(Trouble::TooBig);
                }
                let mut changed = Vec::new();
                for (channel, last) in all {
                    if channel == Shout::READ {
                        let store = lock(&self.store);
                        let now = store.shout().map_err(broken)?.map_or(0, |it| it.id);
                        let last = last.min(now);
                        if last > 0 && store.set_heard(key, last).map_err(broken)? {
                            changed.push((channel, last));
                        }
                        continue;
                    }
                    // De um canal que deixei de ver, não há o que guardar.
                    if sees(Kind::Text, channel).is_err() {
                        continue;
                    }
                    let store = lock(&self.store);
                    // Dizer que li o que ainda não existe esconderia as próximas.
                    let last = last.min(store.last_for(channel, rights.eyes()).map_err(broken)?);
                    // Zero: vazio, ou um canal que não existe.
                    if last > 0 && store.set_read(key, channel, last).map_err(broken)? {
                        changed.push((channel, last));
                    }
                }
                // Só aos meus: ninguém fica sabendo o que o outro leu.
                if !changed.is_empty() {
                    let tell = Tell::Reads(changed);
                    self.tell_seats(&tell, |seat| seat.key == key && seat.level > 12);
                }
            }
            Ask::Letter { to, mark, sealed } => self.letter(key, to, mark, sealed)?,
            Ask::Whisper { to, data } => {
                if data.is_empty() || data.len() > Letter::MOST {
                    return Err(Trouble::TooBig);
                }
                // Quem não está mais aqui não responde, e o outro programa segue por outro caminho.
                let tell = Tell::Whispered { from: key, data };
                self.tell_seats(&tell, |seat| seat.key == to && seat.level > 7);
            }
            Ask::TookLetters(marks) => self.took_letters(key, &marks)?,
            Ask::DropLetters(marks) => self.drop_letters(key, &marks)?,
            Ask::MyCard(card) => {
                // Quem o usa confere a assinatura. Aqui, só o tamanho, e que é da conta certa.
                let is_small = card.signature.len() == 128 && card.call.is_empty();
                if card.key != key || !is_small {
                    return Err(Trouble::NotAllowed);
                }
                lock(&self.store).set_card(&card).map_err(broken)?;
            }
            Ask::CardOf(who) => {
                self.rights_of(who).ok_or(Trouble::Gone)?;
                let card = lock(&self.store).card(who).map_err(broken)?;
                reply(Tell::CardOf { who, card });
            }
            Ask::Name(name) => {
                let name = clean_name(&name);
                if !name.is_empty() && !self.is_made(key) {
                    let inside = Standing::In(rights.role);
                    lock(&self.store).place(key, &name, inside, now()).map_err(broken)?;
                    self.show_members();
                }
            }
            Ask::Invite { hours, uses, grade } => {
                can(Power::People)?;
                self.invite(&rights, hours, uses, grade)?;
            }
            Ask::DropInvite { code } => {
                can(Power::People)?;
                if !lock(&self.store).drop_invite(&code).map_err(broken)? {
                    return Err(Trouble::Gone);
                }
                self.note(key, &Deed::InviteGone);
                self.show_invites();
            }
            Ask::Typing { channel } => {
                sees(Kind::Text, channel)?;
                self.may_speak(&rights)?;
                self.typing(&rights, seat, channel)?;
            }
            Ask::Nick { key: other, name, color } => {
                if other != key {
                    can(Power::People)?;
                    let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
                    if !rights.is_above(&theirs) {
                        return Err(Trouble::NotAllowed);
                    }
                }
                let name = name.map(|name| clean_name(&name)).filter(|name| !name.is_empty());
                let color = color.filter(|color| *color < Grade::COLORS);
                let who = self.named(other);
                lock(&self.store).set_nick(other, name.as_deref(), color).map_err(broken)?;
                if other != key {
                    self.note(key, &Deed::Nicknamed { who, to: name });
                }
                self.show_members();
            }
            Ask::Rest(rest) => {
                can(Power::Channels)?;
                if let Some(rest) = rest {
                    sees(Kind::Voice, rest.voice)?;
                    self.has_channel(Kind::Voice, rest.voice)?;
                    if !(1..=24 * 60).contains(&rest.minutes) {
                        return Err(Trouble::NotAllowed);
                    }
                }
                lock(&self.store).set_rest(rest).map_err(broken)?;
                let place = rest.map(|rest| self.voice_name(rest.voice));
                self.note(key, &Deed::Rested { place });
                self.show_rest(|_| true);
            }
            Ask::Shout { text, seconds } => {
                needs(Role::Admin)?;
                let text = text.map(|text| {
                    clean_text(&text)
                        .chars()
                        .take(Shout::MOST)
                        .collect::<String>()
                        .trim()
                        .to_owned()
                });
                let text = text.filter(|text| !text.is_empty());
                let by = self.named(key);
                let is_on;
                {
                    let store = lock(&self.store);
                    let old = store.shout().map_err(broken)?;
                    if text.is_none() && old.is_none() {
                        return Ok(());
                    }
                    // Quem dispensou o anterior ainda vê este, mesmo com o relógio atrasado.
                    let id = i64::try_from(now()).unwrap_or(i64::MAX);
                    let id = old.map_or(id, |old| id.max(old.id + 1));
                    let most = Shout::TIMES[Shout::TIMES.len() - 1];
                    let seconds = seconds.filter(|it| (1..=most).contains(it));
                    let until = seconds.map(|it| now() + u64::from(it) * 1000);
                    let shout = text.map(|text| Shout { id, by, text, until });
                    store.set_shout(shout.as_ref()).map_err(broken)?;
                    let until = shout.as_ref().and_then(|it| it.until);
                    self.hushes.store(until.unwrap_or(0), Ordering::Relaxed);
                    is_on = shout.is_some();
                }
                self.note(key, &Deed::Shouted { on: is_on });
                self.show_shout(|_| true);
            }
            Ask::NewBot { key: bot, name, grades } => {
                needs(Role::Admin)?;
                let name = title(&name)?;
                let store = lock(&self.store);
                let bots = store.members(false).map_err(broken)?;
                if bots.iter().filter(|it| it.made).count() >= self.setup.most_bots {
                    return Err(Trouble::Full);
                }
                if store.standing(bot).map_err(broken)?.is_some() {
                    return Err(Trouble::NotAllowed);
                }
                store.place(bot, &name, Standing::In(Role::Member), now()).map_err(broken)?;
                store.make_bot(bot).map_err(broken)?;
                drop(store);
                self.regroup(|store| {
                    let known = store.grades().map_err(broken)?.into_iter().map(|it| it.id);
                    let grades: Vec<_> = known.filter(|id| grades.contains(id)).collect();
                    store.grant(bot, &grades).map_err(broken)
                })?;
                self.note(key, &Deed::BotNew { who: Named { key: bot, name } });
            }
            Ask::DropBot { key: bot } => {
                needs(Role::Admin)?;
                if !self.is_made(bot) {
                    return Err(Trouble::Gone);
                }
                if self.radio_bot() == Some(bot) {
                    self.end_radio(|_, _| true);
                }
                self.drop_bot(key, bot)?;
            }
            Ask::Play(music) => {
                sees(Kind::Voice, music.voice)?;
                self.play(key, music)?;
            }
            Ask::Sound { voice, piece } => {
                sees(Kind::Voice, voice)?;
                self.sound(key, voice, piece)?;
            }
            Ask::Stop { voice } => {
                sees(Kind::Voice, voice)?;
                let by = lock(&self.musics).get(&voice).map(|(music, _)| music.by);
                if by.ok_or(Trouble::Gone)? != key {
                    can(Power::People)?;
                }
                self.quiet_down(|music| music.voice == voice);
                self.show_musics(|_| true);
            }
            Ask::Queue { voice, next, skips } => self.queue(key, voice, &next, skips)?,
            Ask::Skip { voice } => self.skip((seat, key), voice)?,
            Ask::Phrase(phrase) => {
                if let Some(seat) = lock(&self.seats).get_mut(&seat) {
                    seat.phrase = clean_phrase(&phrase);
                }
                self.greet_keeper(key, &phrase);
                self.show_members();
            }
            Ask::Expel(other) => {
                // Quem abriu uma sala cuida de quem está nela, menos da administração.
                let rooms = lock(&self.store).hosted().map_err(broken)?;
                let mine = rooms.iter().find(|(_, host, _)| *host == key).map(|it| it.0);
                let is_guest = mine.is_some_and(|mine| {
                    let seats = lock(&self.seats);
                    let mut theirs = seats.values().filter(|it| it.key == other);
                    theirs.any(|seat| seat.voice == Some(mine))
                });
                if !is_guest {
                    can(Power::People)?;
                }
                let channel = self.expel(&rights, other, is_guest)?;
                let (who, place) = (self.named(other), self.voice_name(channel));
                self.note(key, &Deed::Expelled { who, place });
                self.show_voices(|_| true);
            }
            Ask::Approval(on) => {
                needs(Role::Admin)?;
                self.set_approval(key, on)?;
            }
            Ask::SetRole { key: other, role } => {
                needs(Role::Owner)?;
                if other == key || self.role(other).is_none() || self.is_made(other) {
                    return Err(Trouble::NotAllowed);
                }
                self.regroup(|store| {
                    if role == Role::Owner {
                        // Há sempre um só. Quem passa a posse continua na administração.
                        store.give(key, other).map_err(broken)
                    } else {
                        store.place(other, "", Standing::In(role), now()).map_err(broken)
                    }
                })?;
                self.tell(&Tell::YourRole(role), |it| it == other);
                if role == Role::Owner {
                    self.tell(&Tell::YourRole(Role::Admin), |it| it == key);
                }
                self.note(key, &Deed::Role { who: self.named(other), role });
                self.show_briefs(|it| it == other || it == key);
                self.settle_wishes();
            }
            Ask::Punish { .. } | Ask::Pardon(_) | Ask::Order { .. } | Ask::ApprovalFor(_) => {
                proven()?;
                self.judge(&rights, ask)?;
            }
            Ask::Accept => self.judge(&rights, ask)?,
            Ask::About(who) => {
                can(Power::People)?;
                let store = lock(&self.store);
                let since = match store.standing(who).map_err(broken)? {
                    Some(Standing::In(_)) => store.since(who).map_err(broken)?,
                    _ => None,
                };
                let records = store.sentences_of(who).map_err(broken)?;
                drop(store);
                reply(Tell::About { who, since, records });
            }
            Ask::Ban { key: other, on } => {
                can(Power::People)?;
                let theirs = self.rights_of(other);
                if other == key || theirs.is_some_and(|theirs| !rights.is_above(&theirs)) {
                    return Err(Trouble::NotAllowed);
                }
                let who = self.named(other);
                if on {
                    let mut store = lock(&self.store);
                    store.grant(other, &[]).map_err(broken)?;
                    store.place(other, "", Standing::Banned, now()).map_err(broken)?;
                    drop(store);
                    let out = Tell::Refused(nekoyobu_hub::Refusal::Banned);
                    self.tell(&out, |key| key == other);
                    self.reseat(other);
                    self.shut_out(other);
                } else {
                    // Pode pedir para entrar de novo.
                    let store = lock(&self.store);
                    if store.standing(other).map_err(broken)? != Some(Standing::Banned) {
                        return Err(Trouble::Gone);
                    }
                    store.drop_sentence(other, Penalty::Ban).map_err(broken)?;
                    store.forget_member(other).map_err(broken)?;
                }
                let deed = if on { Deed::Banned { who } } else { Deed::Unbanned { who } };
                self.note(key, &deed);
                self.show_members();
            }
            Ask::NewChannel { name } => {
                can(Power::Channels)?;
                let name = title(&name)?;
                let store = lock(&self.store);
                if store.channels().map_err(broken)?.len() >= self.setup.most_channels {
                    return Err(Trouble::Full);
                }
                store.add_channel(&name).map_err(broken)?;
                drop(store);
                self.note(key, &Deed::ChannelNew { place: format!("# {name}") });
                self.show_channels()?;
            }
            Ask::ChangeChannel(channel) => {
                can(Power::Channels)?;
                sees(Kind::Text, channel.id)?;
                // O nome e quem vê a conversa de um canal de voz são os dele.
                if lock(&self.store).is_talk(channel.id).map_err(broken)? {
                    return Err(Trouble::NotAllowed);
                }
                let keep_days = channel.keep_days.map(|days| days.clamp(1, 3650));
                let channel = Channel { name: title(&channel.name)?, keep_days, ..channel };
                let store = lock(&self.store);
                let old =
                    store.channels().map_err(broken)?.into_iter().find(|it| it.id == channel.id);
                if !store.change_channel(&channel).map_err(broken)? {
                    return Err(Trouble::Gone);
                }
                if let Some(seconds) = channel.slow {
                    let seconds = seconds.min(Channel::SLOWEST);
                    store.set_slow(channel.id, seconds).map_err(broken)?;
                }
                if let Some(access) = &channel.access {
                    store.set_access(Kind::Text, channel.id, access).map_err(broken)?;
                }
                if let Some(mode) = channel.mode.filter(|mode| *mode != Mode::Other) {
                    store.set_mode(channel.id, mode).map_err(broken)?;
                }
                drop(store);
                for deed in old.iter().flat_map(|old| changes(old, &channel)) {
                    self.note(key, &deed);
                }
                // Quem deixou de ver o canal também não vê a imagem dele, nem em que categoria está.
                self.show_signs(|_| true);
                self.show_channels()?;
                self.sweep();
            }
            Ask::DropChannel { id } => {
                can(Power::Channels)?;
                drops(Kind::Text, id)?;
                let store = lock(&self.store);
                if store.is_talk(id).map_err(broken)? {
                    return Err(Trouble::NotAllowed);
                }
                // Sem nenhum, não haveria onde conversar.
                if store.channels().map_err(broken)?.len() < 2 {
                    return Err(Trouble::NotAllowed);
                }
                let gone = store.channels().map_err(broken)?.into_iter().find(|it| it.id == id);
                store.drop_channel(id).map_err(broken)?;
                drop(store);
                let place = gone.map(|it| format!("# {}", it.name)).unwrap_or_default();
                self.note(key, &Deed::ChannelGone { place });
                self.show_signs(|_| true);
                self.show_channels()?;
                self.drop_loose();
            }
            Ask::MoveChannel { id, before } => {
                can(Power::Channels)?;
                self.arrange(Kind::Text, id, before, sees)?;
                self.note(key, &Deed::Sorted);
                self.show_channels()?;
                self.show_rooms(|_| true);
            }
            Ask::MoveVoice { id, before } => {
                can(Power::Channels)?;
                self.arrange(Kind::Voice, id, before, sees)?;
                self.note(key, &Deed::Sorted);
                self.show_voices(|_| true);
                self.show_rooms(|_| true);
            }
            Ask::MoveRoom { room, before } => {
                can(Power::Channels)?;
                for room in std::iter::once(room).chain(before) {
                    match room {
                        Sign::Server => return Err(Trouble::NotAllowed),
                        Sign::Text(id) => sees(Kind::Text, id)?,
                        Sign::Voice(id) => sees(Kind::Voice, id)?,
                    }
                }
                if !lock(&self.store).move_room(room, before).map_err(broken)? {
                    return Err(Trouble::Gone);
                }
                self.note(key, &Deed::Sorted);
                self.show_channels()?;
                self.show_voices(|_| true);
                self.show_rooms(|_| true);
            }
            Ask::RenameServer { name } => {
                needs(Role::Owner)?;
                let server = title(&name)?;
                lock(&self.store).set_fact(NAME, &server).map_err(broken)?;
                self.note(key, &Deed::ServerRenamed { to: server.clone() });
                self.tell_all(&Tell::Renamed { server });
            }
            Ask::Leave { erase } => {
                // O dono sair deixaria o servidor sem ninguém para cuidar dele.
                if role == Role::Owner {
                    return Err(Trouble::NotAllowed);
                }
                let me = self.named(key);
                let store = lock(&self.store);
                let gone = if erase { store.erase(key).map_err(broken)? } else { Vec::new() };
                store.forget_member(key).map_err(broken)?;
                drop(store);
                self.tell_deleted(gone);
                self.note_as(&me, &Deed::Left);
                self.reseat(key);
                self.shut_out(key);
                self.show_members();
            }
            Ask::NewVoice { name } => {
                can(Power::Channels)?;
                let name = title(&name)?;
                let store = lock(&self.store);
                // As salas dos membros têm o limite delas.
                let own = |it: &VoiceChannel| it.host.is_none();
                let count = store.voices().map_err(broken)?.iter().filter(|it| own(it)).count();
                if count >= self.setup.most_voices {
                    return Err(Trouble::Full);
                }
                let secret = || random_secret().map_err(|_| Trouble::Broken);
                store.add_voice(&name, &secret()?, &secret()?).map_err(broken)?;
                drop(store);
                self.note(key, &Deed::ChannelNew { place: name });
                self.show_voices(|_| true);
            }
            Ask::NewRoom { name, pin } => {
                if !self.lets_rooms() {
                    return Err(Trouble::NotAllowed);
                }
                self.may_speak(&rights)?;
                let name = title(&name)?;
                if pin.as_deref().is_some_and(|pin| !is_pin(pin)) {
                    return Err(Trouble::NotAllowed);
                }
                let secret = || random_secret().map_err(|_| Trouble::Broken);
                let (secret, pass) = (secret()?, secret()?);
                let id = {
                    let store = lock(&self.store);
                    let rooms = store.hosted().map_err(broken)?;
                    if rooms.iter().any(|(_, host, _)| *host == key) {
                        return Err(Trouble::HasRoom);
                    }
                    if rooms.len() >= MOST_ROOMS {
                        return Err(Trouble::Full);
                    }
                    store.open_room(key, (&name, &secret, &pass), now()).map_err(broken)?
                };
                self.note(key, &Deed::ChannelNew { place: name });
                if let Some(pin) = pin {
                    let locked = self.lock_room((Kind::Voice, id), Some(&pin), Some(key));
                    if locked.is_err() {
                        // Aberta a todos não era o que a pessoa queria.
                        let _ = self.close_voice(id);
                    }
                    locked?;
                }
                self.show_voices(|_| true);
            }
            Ask::Rooms(on) => {
                needs(Role::Admin)?;
                lock(&self.store).set_fact(ROOMS, if on { "1" } else { "0" }).map_err(broken)?;
                self.note(key, &Deed::MemberRooms { on });
                self.show_rules(|_| true);
            }
            Ask::AdultFor(mut grades) => {
                needs(Role::Admin)?;
                let all = lock(&self.store).grades().map_err(broken)?;
                grades.retain(|id| all.iter().any(|it| it.id == *id));
                grades.sort_unstable();
                grades.dedup();
                let on = !grades.is_empty();
                let grades = serde_json::to_string(&grades).map_err(|_| Trouble::Broken)?;
                self.regroup(|store| store.set_fact(Store::ADULT_FOR, &grades).map_err(broken))?;
                self.note(key, &Deed::AdultFor { on });
                self.show_rules(|_| true);
            }
            Ask::Justice(news) => self.hear_justice(*news)?,
            Ask::Judged => self.tell_justice(reply),
            Ask::Arrivals(most) => {
                needs(Role::Admin)?;
                let most = most.min(MOST_ARRIVALS);
                lock(&self.store).set_fact(ARRIVALS, &most.to_string()).map_err(broken)?;
                self.note(key, &Deed::Arrivals { most });
                self.show_rules(|_| true);
            }
            Ask::Age(days) => {
                needs(Role::Admin)?;
                let days = days.min(365);
                lock(&self.store).set_fact(AGE, &days.to_string()).map_err(broken)?;
                self.note(key, &Deed::Age { days });
                self.show_rules(|_| true);
            }
            Ask::Share(percent) => {
                needs(Role::Admin)?;
                if !SHARES.contains(&percent) {
                    return Err(Trouble::NotAllowed);
                }
                lock(&self.store).set_fact(SHARE, &percent.to_string()).map_err(broken)?;
                self.note(key, &Deed::Share { percent });
                self.show_rules(|_| true);
            }
            Ask::Previews(on) => {
                needs(Role::Admin)?;
                self.makes_previews().ok_or(Trouble::NotAllowed)?;
                self.set_previews(on)?;
                self.note(key, &Deed::Previews { on });
                self.show_rules(|_| true);
            }
            Ask::Screens(chosen) => {
                needs(Role::Admin)?;
                if !Ceiling::ALL.contains(&chosen) {
                    return Err(Trouble::NotAllowed);
                }
                let words = serde_json::to_string(&chosen).map_err(|_| Trouble::Broken)?;
                lock(&self.store).set_fact(SCREENS, &words).map_err(broken)?;
                self.keep_ceiling();
                self.note(key, &Deed::Screens(chosen));
                self.show_rules(|_| true);
            }
            Ask::Brief { text } => {
                needs(Role::Admin)?;
                let text = clean_text(&text);
                if text.is_empty() {
                    return Err(Trouble::NotAllowed);
                }
                let by = self.named(key);
                {
                    let store = lock(&self.store);
                    if store.briefs().map_err(broken)?.len() >= Brief::MOST {
                        return Err(Trouble::Full);
                    }
                    store.add_brief(&by, &text, now()).map_err(broken)?;
                }
                self.show_briefs(|_| true);
            }
            Ask::DropBrief { id } => {
                needs(Role::Admin)?;
                if !lock(&self.store).drop_brief(id).map_err(broken)? {
                    return Err(Trouble::Gone);
                }
                self.show_briefs(|_| true);
            }
            Ask::ChangeVoice { id, name, access } => {
                // Quem abriu a sala muda o nome dela, e não quem a vê.
                let access = if self.host_of(id) == Some(key) && !rights.can(Power::Channels) {
                    lock(&self.store).access(Kind::Voice, id).map_err(broken)?
                } else {
                    can(Power::Channels)?;
                    access
                };
                sees(Kind::Voice, id)?;
                let name = title(&name)?;
                let from = self.voice_name(id);
                let old = lock(&self.store).access(Kind::Voice, id).map_err(broken)?;
                self.regroup(|store| {
                    if !store.rename_voice(id, &name).map_err(broken)? {
                        return Err(Trouble::Gone);
                    }
                    store.set_access(Kind::Voice, id, &access).map_err(broken)
                })?;
                if from != name {
                    self.note(key, &Deed::ChannelRenamed { from, to: name.clone() });
                }
                if old != access {
                    self.note(key, &Deed::ChannelAccess { place: name });
                }
            }
            Ask::NewGrade { name } => {
                needs(Role::Admin)?;
                let name = title(&name)?;
                let store = lock(&self.store);
                let known = store.grades().map_err(broken)?.len();
                if known >= self.setup.most_grades {
                    return Err(Trouble::Full);
                }
                let color = u8::try_from(known).unwrap_or(0) % Grade::COLORS;
                store.add_grade(&name, color).map_err(broken)?;
                drop(store);
                self.note(key, &Deed::GradeNew { grade: name });
                self.show_grades(|_| true);
            }
            Ask::ChangeGrade(grade) => {
                needs(Role::Admin)?;
                let mut powers = Vec::new();
                powers.extend(Power::ALL.iter().filter(|power| grade.powers.contains(power)));
                let (name, color) = (title(&grade.name)?, grade.color % Grade::COLORS);
                let grade = Grade { name, color, powers, ..grade };
                self.regroup(|store| {
                    let is_known = store.change_grade(&grade).map_err(broken)?;
                    if is_known { Ok(()) } else { Err(Trouble::Gone) }
                })?;
                self.note(key, &Deed::GradeChanged { grade: grade.name });
            }
            Ask::DropGrade { id } => {
                needs(Role::Admin)?;
                let all = lock(&self.store).grades().map_err(broken)?;
                let grade = all.into_iter().find(|it| it.id == id).map(|it| it.name);
                self.regroup(|store| {
                    let is_known = store.drop_grade(id).map_err(broken)?;
                    if is_known { Ok(()) } else { Err(Trouble::Gone) }
                })?;
                self.note(key, &Deed::GradeGone { grade: grade.unwrap_or_default() });
            }
            Ask::Grant { key: other, grades } => {
                needs(Role::Admin)?;
                self.rights_of(other).ok_or(Trouble::Gone)?;
                self.regroup(|store| {
                    let known = store.grades().map_err(broken)?;
                    let known = known.into_iter().map(|grade| grade.id);
                    let grades: Vec<_> = known.filter(|id| grades.contains(id)).collect();
                    store.grant(other, &grades).map_err(broken)
                })?;
                let all = lock(&self.store).grades().map_err(broken)?;
                let names = all.into_iter().filter(|it| grades.contains(&it.id));
                let grades = names.map(|it| it.name).collect();
                self.note(key, &Deed::Granted { who: self.named(other), grades });
            }
            Ask::DropVoice { id } => {
                if self.host_of(id) != Some(key) {
                    can(Power::Channels)?;
                }
                drops(Kind::Voice, id)?;
                let place = self.voice_name(id);
                self.close_voice(id)?;
                self.note(key, &Deed::ChannelGone { place });
            }
            Ask::Voice { channel, ticket, doing } => {
                self.voice((seat, key), channel, &ticket, doing)?;
            }
            Ask::Glimpse(picture) => self.glimpse((seat, key), picture)?,
            Ask::Face(face) => self.face(key, face.as_ref())?,
            Ask::Banner(banner) => self.banner(key, banner.as_ref())?,
            Ask::Effect(effect) => self.effect(key, effect.as_ref())?,
            Ask::Image(image) => {
                needs(Role::Admin)?;
                self.image(image.as_ref())?;
                self.note(key, &Deed::Pictured { place: None });
            }
            Ask::Sign { of, picture } => {
                match of {
                    Sign::Server => needs(Role::Admin)?,
                    Sign::Text(id) | Sign::Voice(id) => {
                        can(Power::Channels)?;
                        let is_text = matches!(of, Sign::Text(_));
                        let kind = if is_text { Kind::Text } else { Kind::Voice };
                        sees(kind, id)?;
                        self.has_channel(kind, id)?;
                    }
                }
                let store = lock(&self.store);
                check_face(&store, picture.as_ref())?;
                store.set_sign(of, picture.as_ref()).map_err(broken)?;
                drop(store);
                let place = match of {
                    Sign::Server => None,
                    Sign::Text(id) => Some(self.place(id)),
                    Sign::Voice(id) => Some(self.voice_name(id)),
                };
                self.note(key, &Deed::Pictured { place });
                self.show_signs(|_| true);
                self.drop_loose();
            }
            Ask::Lend(pass) => {
                needs(Role::Owner)?;
                let switch = self.switch.as_ref().ok_or(Trouble::NotAllowed)?;
                read_pass(&pass).ok_or(Trouble::NotAllowed)?;
                let store = lock(&self.store);
                store.lend(&pass, now()).map_err(broken)?;
                drop(store);
                self.lend_all(switch);
            }
            Ask::Bridge(pass) => {
                needs(Role::Member)?;
                let switch = self.switch.as_ref().ok_or(Trouble::NotAllowed)?;
                let pass = read_pass(&pass).ok_or(Trouble::NotAllowed)?;
                if lock(&self.bridges).add(key, pass) {
                    self.lend_all(switch);
                }
            }
            Ask::Strict(on) => {
                needs(Role::Owner)?;
                // Quem exige dos outros começa por si, ou ficaria trancado do lado de fora.
                if on && !self.is_guarded(key) {
                    return Err(Trouble::NeedsGuard);
                }
                lock(&self.store).set_fact(STRICT, if on { "1" } else { "0" }).map_err(broken)?;
                self.note(key, &Deed::Strict { on });
                self.show_rules(|_| true);
            }
            Ask::RadioRoom(room) => {
                needs(Role::Admin)?;
                let all = lock(&self.store).channels().map_err(broken)?;
                let found = room.map(|id| all.iter().find(|it| it.id == id).ok_or(Trouble::Gone));
                let place = found.transpose()?.map(|it| format!("# {}", it.name));
                let chosen = room.unwrap_or(0).to_string();
                lock(&self.store).set_fact(RADIO, &chosen).map_err(broken)?;
                self.note(key, &Deed::RadioRoom { place });
                self.show_rules(|_| true);
            }
            Ask::Radio { voice, act } => {
                sees(Kind::Voice, voice)?;
                self.radio((seat, &rights), voice, act, reply)?;
            }
            Ask::RadioRules(rules) => {
                needs(Role::Admin)?;
                self.set_radio_rules(key, &rules)?;
            }
            Ask::RadioKey(seed) => {
                needs(Role::Admin)?;
                self.use_radio_key(key, &seed)?;
            }
            Ask::RadioRetire(seed) => self.retire_radio(key, &seed)?,
            Ask::Adult { of, on } => {
                match of {
                    Sign::Server => needs(Role::Admin)?,
                    Sign::Text(id) | Sign::Voice(id) => {
                        can(Power::Channels)?;
                        let is_text = matches!(of, Sign::Text(_));
                        let kind = if is_text { Kind::Text } else { Kind::Voice };
                        sees(kind, id)?;
                        self.has_channel(kind, id)?;
                    }
                }
                self.mark_adult(key, of, on)?;
            }
            Ask::Space(limits) => {
                needs(Role::Owner)?;
                match limits {
                    Some(limits) => self.set_limits(key, limits)?,
                    None => self.show_rules(|it| it == key),
                }
            }
            Ask::Guard { secret, code } => {
                let device = lock(&self.seats).get(&seat).map(|seat| seat.device.clone());
                let words = self.guard(key, (&secret, &code), &device.unwrap_or_default())?;
                reply(Tell::Spare(words));
                self.note(key, &Deed::Guarded { on: true });
                self.show_rules(|it| it == key);
                self.show_members();
            }
            Ask::Unguard { key: other, code } => {
                if !self.is_guarded(other) {
                    return Err(Trouble::Gone);
                }
                if other == key {
                    self.check(key, &code)?;
                } else {
                    needs(Role::Admin)?;
                    let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
                    if !rights.is_above(&theirs) {
                        return Err(Trouble::NotAllowed);
                    }
                }
                lock(&self.store).drop_guard(other).map_err(broken)?;
                let deed = if other == key {
                    Deed::Guarded { on: false }
                } else {
                    Deed::Unguarded { who: self.named(other) }
                };
                self.note(key, &deed);
                self.show_rules(|it| it == other);
                self.show_members();
            }
            Ask::Log { before } => {
                needs(Role::Admin)?;
                let (all, more) = lock(&self.store).log(before).map_err(broken)?;
                reply(Tell::Log { all, more });
            }
            // Só se pede a quem ainda não entrou.
            Ask::Code(_) => {}
            Ask::Preview { of, preview } => self.preview(key, &of, preview)?,
            // Já respondido, e o que é de uma ligação de arquivos.
            Ask::Ping | Ask::Nap { .. } | Ask::Next(_) => {}
        }
        Ok(())
    }

    fn is_made(&self, key: PublicKey) -> bool {
        lock(&self.store).is_made(key).unwrap_or(false)
    }

    fn drop_bot(&self, by: PublicKey, bot: PublicKey) -> Answer {
        let who = self.named(bot);
        let store = lock(&self.store);
        store.forget_member(bot).map_err(broken)?;
        store.retire_bot(bot).map_err(broken)?;
        drop(store);
        self.note(by, &Deed::BotGone { who });
        self.tell(&Tell::Refused(Refusal::No), |it| it == bot);
        self.reseat(bot);
        self.shut_out(bot);
        self.show_members();
        Ok(())
    }

    /// Um convite deixa entrar sem ninguém aceitar. Quem só cuida das pessoas não dá por ele um cargo
    /// que ele mesmo não poderia dar.
    fn invite(
        &self,
        mine: &Rights,
        hours: Option<u32>,
        uses: Option<u32>,
        grade: Option<i64>,
    ) -> Answer {
        let store = lock(&self.store);
        if store.invites(now()).map_err(broken)?.len() >= Invitation::MOST {
            return Err(Trouble::Full);
        }
        if let Some(grade) = grade {
            if mine.role < Role::Admin {
                return Err(Trouble::NotAllowed);
            }
            if store.grades().map_err(broken)?.iter().all(|it| it.id != grade) {
                return Err(Trouble::Gone);
            }
        }
        drop(store);
        let seed = nekoyobu_hub::Key::random_seed().map_err(|_| Trouble::Broken)?;
        let hours = hours.map(|hours| u64::from(hours.clamp(1, Invitation::LONGEST)));
        let invite = Invitation {
            code: group_letters(&seed, 4),
            by: self.named(mine.key),
            until: hours.map(|hours| now() + hours * 3600 * 1000),
            left: uses.map(|uses| uses.clamp(1, Invitation::MOST_USES)),
            grade,
        };
        lock(&self.store).add_invite(&invite).map_err(broken)?;
        self.note(mine.key, &Deed::Invited);
        self.show_invites();
        Ok(())
    }

    /// Só a quem pode criar um: quem tem o código entra.
    fn show_invites(&self) {
        let _turn = lock(&self.turn);
        let all = lock(&self.store).invites(now()).unwrap_or_default();
        let greeters: Vec<_> =
            self.rights().into_iter().filter(|it| it.can(Power::People)).map(|it| it.key).collect();
        self.tell(&Tell::Invites(all), |key| greeters.contains(&key));
    }

    /// O que só os programas de nível 5 conhecem, a quem acabou de entrar.
    fn show_newest(&self, key: PublicKey) {
        self.show_rest(|other| other == key);
        self.show_shout(|other| other == key);
        self.show_briefs(|other| other == key);
        self.show_order(|other| other == key);
        self.show_sentences(key);
        self.show_musics(|other| other == key);
        self.show_glimpses(key);
        self.show_letters(key);
        self.show_my_letters(key);
        if self.rights_of(key).is_some_and(|it| it.can(Power::People)) {
            self.show_invites();
        }
    }

    /// As mensagens fechadas à espera desta pessoa, algumas por vez.
    fn show_letters(&self, key: PublicKey) {
        const EACH: u32 = 20;
        if self.rights_of(key).is_some() {
            let all = lock(&self.store).letters(key, EACH).unwrap_or_default();
            self.tell(&Tell::Letters(all), |other| other == key);
        }
    }

    /// E o que foi feito das que ela deixou.
    fn show_my_letters(&self, key: PublicKey) {
        if self.rights_of(key).is_some() {
            let all = lock(&self.store).letters_by(key).unwrap_or_default();
            self.tell(&Tell::MyLetters(all), |other| other == key);
        }
    }

    fn letter(&self, from: PublicKey, to: PublicKey, mark: String, sealed: String) -> Answer {
        if !is_hash(&mark) || sealed.is_empty() || sealed.len() > Letter::MOST {
            return Err(Trouble::TooBig);
        }
        if from == to || self.rights_of(to).is_none() {
            return Err(Trouble::Gone);
        }
        let letter = Letter { from, mark, sealed };
        if !lock(&self.store).add_letter(&letter, to, now()).map_err(broken)? {
            return Err(Trouble::Full);
        }
        self.show_letters(to);
        self.show_my_letters(from);
        Ok(())
    }

    /// A pessoa já tem estas.
    fn took_letters(&self, key: PublicKey, marks: &[String]) -> Answer {
        let mut authors = Vec::new();
        for mark in marks.iter().take(Letter::MOST_EACH as usize) {
            authors.extend(lock(&self.store).take_letter(key, mark).map_err(broken)?);
        }
        authors.sort_unstable();
        authors.dedup();
        authors.into_iter().for_each(|author| self.show_my_letters(author));
        self.show_letters(key);
        Ok(())
    }

    fn drop_letters(&self, key: PublicKey, marks: &[String]) -> Answer {
        let mut whose = Vec::new();
        for mark in marks.iter().take(Letter::MOST_EACH as usize) {
            whose.extend(lock(&self.store).drop_letter(key, mark).map_err(broken)?);
        }
        whose.sort_unstable();
        whose.dedup();
        whose.into_iter().for_each(|other| self.show_letters(other));
        self.show_my_letters(key);
        Ok(())
    }

    fn show_rest(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let rest = lock(&self.store).rest().unwrap_or_default();
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Rest(rest), |key| wants(key) && inside.contains(&key));
    }

    fn show_shout(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let shout = lock(&self.store).shout().unwrap_or_default();
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Shout(shout), |key| wants(key) && inside.contains(&key));
    }

    /// Os lembretes, só à administração.
    fn show_briefs(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let all = lock(&self.store).briefs().unwrap_or_default();
        let staff = self.inside().into_iter().filter(|(_, role)| *role >= Role::Admin);
        let staff: Vec<_> = staff.map(|(key, _)| key).collect();
        self.tell(&Tell::Briefs(all), |key| wants(key) && staff.contains(&key));
    }

    fn lets_rooms(&self) -> bool {
        lock(&self.store).fact(ROOMS).ok().flatten().is_some_and(|it| it == "1")
    }

    /// De quem é esta sala, se foi um membro que a abriu.
    fn host_of(&self, voice: i64) -> Option<PublicKey> {
        let all = lock(&self.store).hosted().unwrap_or_default();
        all.into_iter().find(|(id, ..)| *id == voice).map(|(_, host, _)| host)
    }

    /// Um canal de voz acaba, com a conversa dele.
    fn close_voice(&self, id: i64) -> Answer {
        if !lock(&self.store).drop_voice(id).map_err(broken)? {
            return Err(Trouble::Gone);
        }
        self.quiet_down(|music| music.voice == id);
        self.show_rest(|_| true);
        self.show_voices(|_| true);
        self.show_signs(|_| true);
        self.drop_loose();
        Ok(())
    }

    /// Fecha as salas dos membros em que não há nada faz tempo.
    fn close_idle(&self) {
        /// Com gente nela, basta anotar de vez em quando.
        const NOTES: u64 = 5 * 60 * 1000;
        let rooms = lock(&self.store).hosted().unwrap_or_default();
        let now = now();
        for (id, _, last) in rooms {
            let has_people = lock(&self.seats).values().any(|seat| seat.voice == Some(id));
            if has_people && now.saturating_sub(last) > NOTES {
                let _ = lock(&self.store).stir_room(id, now);
            } else if !has_people && now.saturating_sub(last) >= IDLE {
                let _ = self.close_voice(id);
            }
        }
    }

    /// Conta que alguém está escrevendo, só a quem vai poder ler. Quem está invisível não aparece.
    fn typing(&self, rights: &Rights, seat: u64, channel: i64) -> Answer {
        let is_seen = lock(&self.seats).get(&seat).is_some_and(|seat| seat.mood.is_visible());
        let mode = lock(&self.store).mode(channel).map_err(broken)?;
        let whose = match mode {
            Mode::Open => None,
            Mode::Tickets if !rights.eyes().all => Some(rights.key),
            Mode::Notices if rights.eyes().all => None,
            // Para quem seria a resposta, ainda não se sabe.
            Mode::Tickets | Mode::Notices | Mode::Other => return Ok(()),
        };
        if is_seen {
            let tell = Tell::Typing { channel, who: rights.key };
            self.tell_channel(&tell, channel, whose);
        }
        Ok(())
    }

    /// Só um bot criado aqui põe música, e só onde ele entra.
    fn play(&self, key: PublicKey, music: Music) -> Answer {
        if !self.is_made(key) {
            return Err(Trouble::NotAllowed);
        }
        let store = lock(&self.store);
        let members = store.members(false).map_err(broken)?;
        if members.iter().any(|it| it.key == key && it.is_hushed(music.voice)) {
            return Err(Trouble::NotAllowed);
        }
        let music = if music.live {
            // Sem arquivo e sem duração.
            let sleeve = music.sleeve.map(|it| Box::new(it.fitting()));
            Music { sha256: String::new(), size: 0, lasts: 0, at: 0, sleeve, ..music }
        } else {
            Music { sleeve: None, ..music }
        };
        if !music.live
            && (!is_hash(&music.sha256)
                || store.has_file(&music.sha256).map_err(broken)? != Some(music.size))
        {
            return Err(Trouble::Gone);
        }
        if music.size > Music::BIGGEST || music.lasts > LONGEST_MUSIC {
            return Err(Trouble::TooBig);
        }
        drop(store);
        let (voice, at) = (music.voice, music.at.min(music.lasts));
        let music = Music { by: key, at, ..music }.tidy();
        lock(&self.musics).insert(voice, (music, Instant::now()));
        self.show_musics(|_| true);
        Ok(())
    }

    /// A fila do que este bot toca. Sem nada tocando, não há o que mostrar.
    fn queue(&self, key: PublicKey, voice: i64, next: &[String], skips: bool) -> Answer {
        {
            let mut all = lock(&self.musics);
            let music = all.get_mut(&voice).filter(|(it, _)| it.by == key);
            let (music, _) = music.ok_or(Trouble::Gone)?;
            (music.next, music.skips) = (next.to_vec(), skips);
            *music = music.clone().tidy();
        }
        self.show_musics(|_| true);
        Ok(())
    }

    /// Pede ao bot a próxima. Só quem está ouvindo.
    fn skip(&self, (id, key): (u64, PublicKey), voice: i64) -> Answer {
        let music = lock(&self.musics).get(&voice).map(|(it, _)| (it.by, it.skips));
        let (by, skips) = music.ok_or(Trouble::Gone)?;
        let is_here = lock(&self.seats).get(&id).is_some_and(|seat| seat.voice == Some(voice));
        let booth = lock(&self.booths).get(&voice).copied();
        if booth.is_some() {
            let rules = self.radio_rules();
            let mine = self.rights_of(key).ok_or(Trouble::NotAllowed)?;
            if !mine.fits(&rules.ask) && !rules.control.is_some_and(|it| mine.fits(&it)) {
                return Err(Trouble::NotAllowed);
            }
        }
        if !skips || !is_here {
            return Err(Trouble::NotAllowed);
        }
        let skipped = Tell::Skipped { voice, by: key };
        let Some(booth) = booth else {
            self.tell_seats(&skipped, |seat| seat.key == by && seat.level > 7);
            return Ok(());
        };
        // Pelo robô do servidor, quem toca é o programa de alguém.
        if let Some(seat) = lock(&self.seats).get(&booth) {
            let _ = seat.out.try_send(skipped);
            seat.bell.ring();
        }
        Ok(())
    }

    /// Leva um pedaço de som ao vivo a quem está no canal. Só do bot que o anunciou.
    fn sound(&self, key: PublicKey, voice: i64, piece: String) -> Answer {
        let by = lock(&self.musics).get(&voice).filter(|(it, _)| it.live).map(|(it, _)| it.by);
        if by.ok_or(Trouble::Gone)? != key {
            return Err(Trouble::NotAllowed);
        }
        if piece.len() > Piece::BIGGEST {
            return Err(Trouble::TooBig);
        }
        let members = lock(&self.store).members(false).map_err(broken)?;
        if members.iter().any(|it| it.key == key && it.is_hushed(voice)) {
            return Err(Trouble::NotAllowed);
        }
        let tell = Tell::Heard { voice, piece };
        for seat in lock(&self.seats).values() {
            // Quem não acompanha perde o pedaço, e não a ligação. Quem desligou o áudio nem recebe.
            if seat.level > 6
                && seat.voice == Some(voice)
                && !seat.doing.deaf
                && seat.out.try_send(tell.clone()).is_ok()
            {
                seat.bell.ring();
            }
        }
        Ok(())
    }

    /// Tira as músicas que `ends`, e as que já acabaram. Devolve se tirou alguma das primeiras.
    fn quiet_down(&self, ends: impl Fn(&Music) -> bool) -> bool {
        let mut all = lock(&self.musics);
        let before = all.len();
        all.retain(|_, (music, _)| !ends(music));
        let changed = all.len() != before;
        all.retain(|_, (music, since)| {
            music.live || u128::from(music.lasts - music.at) > since.elapsed().as_millis()
        });
        changed
    }

    /// O que toca em cada canal de voz, a quem entra nele.
    fn show_musics(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        self.quiet_down(|_| false);
        let all: Vec<_> = lock(&self.musics)
            .values()
            .map(|(music, since)| {
                let at = music.at + u64::try_from(since.elapsed().as_millis()).unwrap_or(0);
                Music { at, ..music.clone() }
            })
            .collect();
        let doors: Vec<_> = {
            let store = lock(&self.store);
            let voices = store.voices().unwrap_or_default();
            let known = |id| voices.iter().any(|voice| voice.id == id);
            let door =
                |it: &Music| store.door(Kind::Voice, it.voice).ok().filter(|_| known(it.voice));
            all.iter().map(door).collect()
        };
        for rights in self.rights().into_iter().filter(|it| wants(it.key)) {
            let hears = |door: &Option<Door>| door.as_ref().is_some_and(|it| rights.enters(it));
            let mine = all.iter().zip(&doors).filter(|(_, door)| hears(door));
            let mine = mine.map(|(music, _)| music.clone()).collect();
            self.tell(&Tell::Musics(mine), |key| key == rights.key);
        }
    }

    /// O nome de um canal de texto, ou do canal de voz a que a conversa pertence.
    fn place(&self, channel: i64) -> String {
        let store = lock(&self.store);
        let text = store.channels().unwrap_or_default().into_iter().find(|it| it.id == channel);
        let is_it = |voice: &VoiceChannel| voice.talk.as_ref().is_some_and(|it| it.id == channel);
        let voice = || store.voices().unwrap_or_default().into_iter().find(is_it);
        text.map(|it| format!("# {}", it.name))
            .or_else(|| voice().map(|it| it.name))
            .unwrap_or_default()
    }

    fn voice_name(&self, id: i64) -> String {
        let voices = lock(&self.store).voices().unwrap_or_default();
        voices.into_iter().find(|it| it.id == id).map(|it| it.name).unwrap_or_default()
    }

    /// Quanto falta para esta pessoa poder escrever de novo neste canal.
    fn wait_left(&self, rights: &Rights, channel: i64) -> std::result::Result<u32, Trouble> {
        let seconds = lock(&self.store).slow(channel).map_err(broken)?;
        // Quem cuida das mensagens não espera.
        if seconds == 0 || rights.can(Power::Messages) {
            return Ok(0);
        }
        let mut spoke = lock(&self.spoke);
        spoke.retain(|_, at| at.elapsed() < Duration::from_secs(Channel::SLOWEST.into()));
        let last = spoke.get(&(channel, rights.key)).map(Instant::elapsed);
        let left = last.and_then(|it| Duration::from_secs(seconds.into()).checked_sub(it));
        Ok(left.map_or(0, |left| u32::try_from(left.as_millis().div_ceil(1000)).unwrap_or(1)))
    }

    fn say(&self, rights: &Rights, ticket: u64, post: Post, reply: &mut dyn FnMut(Tell)) -> Answer {
        let (key, now) = (rights.key, now());
        let left = self.wait_left(rights, post.channel)?;
        if left > 0 {
            return Err(Trouble::Slow(left));
        }
        let is_clean = clean_text(&post.text) == post.text;
        let is_empty = post.text.is_empty() && post.files.is_empty();
        let has_files = post.files.len() <= Post::MOST_FILES
            && post.files.iter().all(|file| is_hash(&file.sha256) && file.name.len() < 512);
        let is_now = post.at.abs_diff(now) < CLOCKS;
        if !is_clean || is_empty || !has_files || !is_now || !post.is_from(key, self.key) {
            return Err(Trouble::NotAllowed);
        }
        let mut store = lock(&self.store);
        for file in &post.files {
            // O tamanho também foi assinado: precisa ser o de verdade.
            if store.has_file(&file.sha256).map_err(broken)? != Some(file.size) {
                return Err(Trouble::Gone);
            }
        }
        for small in post.small.iter().flat_map(|it| &it.all).filter(|it| !it.is_empty()) {
            let size = store.has_file(small).ok().flatten();
            if !is_hash(small) || size.is_none_or(|size| size > Smalls::MOST) {
                return Err(Trouble::Gone);
            }
        }
        let answered = self.is_fine(&store, rights, &post)?;
        let members = store.members(false).map_err(broken)?;
        // A resposta a uma mensagem que só alguns veem fica entre eles, onde quer que esteja.
        let whose = match store.mode(post.channel).map_err(broken)? {
            _ if answered.is_some() => answered,
            Mode::Open => None,
            Mode::Tickets if rights.eyes().all => {
                post.to.filter(|to| members.iter().any(|it| it.key == *to))
            }
            Mode::Tickets => Some(key),
            Mode::Notices | Mode::Other if rights.eyes().all => None,
            Mode::Notices | Mode::Other => return Err(Trouble::NotAllowed),
        };
        let name = members.into_iter().find(|it| it.key == key).map(|it| it.name);
        let name = name.unwrap_or_default();
        let (said, is_new) = store.say((key, &name), &post, whose, now).map_err(broken)?;
        drop(store);
        let said = Box::new(said);
        reply(Tell::Said { said: said.clone(), ticket: Some(ticket) });
        if is_new {
            lock(&self.spoke).insert((said.post.channel, key), Instant::now());
            // Quem escreveu recebe de novo, sem o bilhete: vale para os outros programas dele.
            let channel = said.post.channel;
            self.want_preview(said.id, key, &said.post.signature, said.text());
            self.tell_channel(&Tell::Said { said, ticket: None }, channel, whose);
        }
        Ok(())
    }

    /// O que acompanha a mensagem é de quem a escreveu, e aponta para algo do mesmo canal.
    /// Devolve quem vê a mensagem respondida, se não são todos.
    fn is_fine(
        &self,
        store: &Store,
        author: &Rights,
        post: &Post,
    ) -> std::result::Result<Option<PublicKey>, Trouble> {
        let mut whose = None;
        if !post.is_whole(author.key, self.key) {
            return Err(Trouble::NotAllowed);
        }
        if let Some(reply) = &post.reply {
            let target = store.said(reply.to).map_err(broken)?.ok_or(Trouble::Gone)?;
            let is_it = target.post.signature == reply.of && target.post.channel == post.channel;
            if !author.eyes().see(target.whose) {
                return Err(Trouble::Gone);
            }
            if !is_it {
                return Err(Trouble::NotAllowed);
            }
            whose = target.whose;
        }
        let is_clean = |poll: &Poll| poll.is_clean() && poll.text() == post.text;
        if post.poll.as_ref().is_none_or(is_clean) { Ok(whose) } else { Err(Trouble::NotAllowed) }
    }

    /// Um de cada vez: com dois votos juntos, a conta mais velha não pode chegar por último.
    fn show_tally(&self, id: i64, channel: i64, whose: Option<PublicKey>) -> Answer {
        let _turn = lock(&self.turn);
        let poll = lock(&self.store).poll(id).map_err(broken)?;
        let (_, tally) = poll.ok_or(Trouble::Gone)?;
        self.tell_channel(&Tell::Tallied { id, channel, tally }, channel, whose);
        Ok(())
    }

    fn show_sounds(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let all = lock(&self.store).sounds().unwrap_or_default();
        let inside: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        self.tell(&Tell::Sounds(all), |key| wants(key) && inside.contains(&key));
    }

    /// Para todos os que estão no mesmo canal de voz, e quem tocou também.
    fn play_sound(&self, key: PublicKey, seat: u64, id: i64) -> Answer {
        let voice = lock(&self.seats).get(&seat).and_then(|seat| seat.voice);
        let voice = voice.ok_or(Trouble::NotAllowed)?;
        let all = lock(&self.store).sounds().map_err(broken)?;
        if all.iter().all(|sound| sound.id != id) {
            return Err(Trouble::Gone);
        }
        // Quem a administração calou aqui também não faz barulho.
        let members = lock(&self.store).members(false).map_err(broken)?;
        if members.iter().any(|member| member.key == key && member.is_hushed(voice)) {
            return Err(Trouble::NotAllowed);
        }
        let mut sounded = lock(&self.sounded);
        let now = Instant::now();
        sounded.retain(|_, at| now.duration_since(*at) < BETWEEN_SOUNDS);
        if sounded.contains_key(&key) {
            return Err(Trouble::TooFast);
        }
        sounded.insert(key, now);
        drop(sounded);
        self.tell_seats(&Tell::Played { id, by: key }, |seat| seat.voice == Some(voice));
        Ok(())
    }

    /// As que esta pessoa pode ver: nunca as que são sobre ela.
    fn reports_for(&self, key: PublicKey) -> Vec<Report> {
        let mut all = lock(&self.store).reports().unwrap_or_default();
        all.retain(|report| report.about.key != key);
        all
    }

    fn show_reports(&self) {
        let _turn = lock(&self.turn);
        for rights in self.rights().into_iter().filter(|it| it.can(Power::Messages)) {
            let all = self.reports_for(rights.key);
            self.tell(&Tell::Reports(all), |key| key == rights.key);
        }
    }

    fn room_name(&self, (kind, id): Room) -> String {
        if kind == Kind::Text { self.place(id) } else { self.voice_name(id) }
    }

    /// `host`: quem abriu a sala não precisa digitar o PIN dela.
    fn lock_room(&self, room: Room, pin: Option<&str>, host: Option<PublicKey>) -> Answer {
        let sealed = match pin {
            Some(pin) if is_pin(pin) => {
                let mut salt = [0; 16];
                aws_lc_rs::rand::fill(&mut salt).map_err(|_| Trouble::Broken)?;
                Some((salt.to_vec(), seal_pin(pin, &salt).to_vec()))
            }
            Some(_) => return Err(Trouble::NotAllowed),
            None => None,
        };
        // Quem já está na voz continua: não faz sentido expulsar a própria conversa.
        let inside: Vec<_> = lock(&self.seats)
            .values()
            .filter(|seat| room.0 == Kind::Voice && seat.voice == Some(room.1))
            .map(|seat| seat.key)
            .chain(host)
            .collect();
        self.regroup(|store| store.set_lock(room, sealed.as_ref(), &inside).map_err(broken))
    }

    /// Vale até o PIN mudar, em qualquer computador da pessoa.
    fn open_room(&self, rights: &Rights, room: Room, pin: &str) -> Answer {
        let store = lock(&self.store);
        let door = store.door(room.0, room.1).map_err(broken)?;
        let known = store.lock(room.0, room.1).map_err(broken)?;
        drop(store);
        let (salt, hash) = known.filter(|_| rights.sees(&door)).ok_or(Trouble::Gone)?;
        let who = (rights.key, room);
        {
            let mut tries = lock(&self.knocks);
            tries.retain(|_, (_, since)| since.elapsed() < LOCKED);
            let (count, since) = tries.entry(who).or_insert((0, Instant::now()));
            if *count >= MOST_TRIES {
                return Err(Trouble::TooFast);
            }
            (*count, *since) = (*count + 1, Instant::now());
        }
        if !is_pin(pin) || verify_slices_are_equal(&seal_pin(pin, &salt), &hash).is_err() {
            return Err(Trouble::WrongPin);
        }
        lock(&self.knocks).remove(&who);
        lock(&self.store).unlock(room, rights.key).map_err(broken)?;
        // A todos: quem está na voz só deixa entrar quem ele sabe que pode.
        self.show_voices(|_| true);
        self.show_channels()
    }

    /// Só estas pessoas, ou todos de novo.
    fn circle(&self, rights: &Rights, room: Room, people: Vec<PublicKey>) -> Answer {
        let key = rights.key;
        let door = lock(&self.store).door(room.0, room.1).map_err(broken)?;
        if people.is_empty() {
            // Desistir de um pedido, meu ou de outro, é o mesmo que recusá-lo.
            if lock(&self.store).drop_wish(room).map_err(broken)? {
                self.note(key, &Deed::CircleAnswered { place: self.room_name(room), yes: false });
                self.show_circles();
                return Ok(());
            }
            if door.circle.is_none() || !rights.enters(&door) {
                return Err(Trouble::Gone);
            }
            self.regroup(|store| store.set_circle(room, None).map_err(broken))?;
            self.note(key, &Deed::Circled { place: self.room_name(room), on: false });
            return Ok(());
        }
        if !rights.enters(&door) {
            return Err(Trouble::Gone);
        }
        let mut all: Vec<_> = self.inside().into_iter().map(|(key, _)| key).collect();
        all.retain(|key| people.contains(key));
        if all.is_empty() || door.circle.as_ref() == Some(&all) {
            return Err(Trouble::Gone);
        }
        lock(&self.store).wish(room, key, &all).map_err(broken)?;
        let names = all.iter().map(|key| self.named(*key).name).collect();
        self.note(key, &Deed::CircleAsked { place: self.room_name(room), people: names });
        self.settle_wishes();
        self.show_circles();
        Ok(())
    }

    fn agree(&self, key: PublicKey, id: i64, yes: bool) -> Answer {
        let all = lock(&self.store).wishes().map_err(broken)?;
        let mut wish = all.into_iter().find(|it| it.id == id).ok_or(Trouble::Gone)?;
        let place = self.room_name(wish.room);
        if yes {
            if !wish.agreed.contains(&key) {
                wish.agreed.push(key);
            }
            lock(&self.store).agree(id, &wish.agreed).map_err(broken)?;
        } else {
            lock(&self.store).drop_wish(wish.room).map_err(broken)?;
        }
        self.note(key, &Deed::CircleAnswered { place, yes });
        self.settle_wishes();
        self.show_circles();
        Ok(())
    }

    /// De quem falta o aval. Para separar um canal, de toda a administração. Se ele já é só de
    /// alguns, só de quem dela perderia o acesso.
    fn waiting_for(&self, wish: &CircleWish) -> Vec<PublicKey> {
        let door = lock(&self.store).door(wish.room.0, wish.room.1).unwrap_or_default();
        let staff = self.inside().into_iter().filter(|(_, role)| *role >= Role::Admin);
        let staff = staff.map(|(key, _)| key).filter(|key| match &door.circle {
            None => true,
            Some(circle) => circle.contains(key) && !wish.people.contains(key),
        });
        staff.filter(|key| !wish.agreed.contains(key)).collect()
    }

    /// Cumpre os pedidos com que todos concordaram.
    fn settle_wishes(&self) {
        let all = lock(&self.store).wishes().unwrap_or_default();
        for wish in all {
            // Quem pediu precisa continuar podendo pedir.
            if self.role(wish.by).is_none_or(|role| role < Role::Admin) {
                let _ = lock(&self.store).drop_wish(wish.room);
                continue;
            }
            if !self.waiting_for(&wish).is_empty() {
                continue;
            }
            let done = self.regroup(|store| {
                store.drop_wish(wish.room).map_err(broken)?;
                store.set_circle(wish.room, Some(&wish.people)).map_err(broken)
            });
            if done.is_ok() {
                self.note(wish.by, &Deed::Circled { place: self.room_name(wish.room), on: true });
            }
        }
    }

    /// À administração: os pedidos, e os canais de que ela ficou de fora.
    fn show_circles(&self) {
        let named = |all: &[PublicKey]| all.iter().map(|key| self.named(*key)).collect();
        let sign = |(kind, id)| if kind == Kind::Text { Sign::Text(id) } else { Sign::Voice(id) };
        let wishes = lock(&self.store).wishes().unwrap_or_default();
        let proposals: Vec<_> = wishes
            .iter()
            .map(|wish| Proposal {
                id: wish.id,
                of: sign(wish.room),
                place: self.room_name(wish.room),
                by: self.named(wish.by),
                people: named(&wish.people),
                waiting: named(&self.waiting_for(wish)),
            })
            .collect();
        let rooms = {
            let store = lock(&self.store);
            let texts = store.channels().unwrap_or_default().into_iter().map(|it| it.id);
            let voices = store.voices().unwrap_or_default().into_iter().map(|it| it.id);
            let all = texts.map(|id| (Kind::Text, id)).chain(voices.map(|id| (Kind::Voice, id)));
            let circle = |room: Room| Some((room, store.door(room.0, room.1).ok()?.circle?));
            all.filter_map(circle).collect::<Vec<_>>()
        };
        for (key, _) in self.inside().into_iter().filter(|(_, role)| *role >= Role::Admin) {
            let apart = rooms.iter().filter(|(_, people)| !people.contains(&key));
            let apart = apart.map(|(room, people)| Apart {
                of: sign(*room),
                place: self.room_name(*room),
                people: named(people),
            });
            let all = Circles { proposals: proposals.clone(), apart: apart.collect() };
            self.tell_seats(&Tell::Circles(all), |seat| seat.key == key && seat.level > 3);
        }
    }

    /// Só quem escreveu muda o que escreveu, e nem quem hospeda consegue mudar por outro.
    fn edit(&self, key: PublicKey, said: &Said, edit: Edit) -> Answer {
        let is_empty = edit.text.is_empty() && said.post.files.is_empty();
        // O texto de uma enquete é a própria enquete: os votos já dados valiam para ela.
        let is_right = said.author == key
            && said.post.poll.is_none()
            && clean_text(&edit.text) == edit.text
            && !is_empty
            && edit.at.abs_diff(now()) < CLOCKS
            && edit.is_from(key, self.key, &said.post.signature);
        if !is_right {
            return Err(Trouble::NotAllowed);
        }
        if edit.text == said.text() {
            return Ok(());
        }
        let store = lock(&self.store);
        if store.edits(said.id, Edit::MOST).map_err(broken)?.len() >= Edit::MOST {
            return Err(Trouble::TooFast);
        }
        store.edit(said.id, &edit).map_err(broken)?;
        drop(store);
        let (id, channel) = (said.id, said.post.channel);
        self.want_preview(id, key, &said.post.signature, &edit.text);
        self.tell_channel(&Tell::Edited { id, channel, edit }, channel, said.whose);
        self.drop_loose();
        Ok(())
    }

    /// Desliga todos, e quem chegar.
    pub fn close(&self) {
        self.is_closed.store(true, Ordering::Relaxed);
        lock(&self.seats).values().for_each(|seat| seat.bell.ring());
        lock(&self.guests).values().for_each(Bell::ring);
    }

    pub fn closing(&self) -> bool {
        self.is_closed.load(Ordering::Relaxed)
    }
}

/// Os arquivos de uma foto já estão aqui, e são pequenos.
fn check_face(store: &Store, face: Option<&Face>) -> Answer {
    let Some(Face { still, motion }) = face else { return Ok(()) };
    let parts = [(Some(still), Face::MOST_STILL), (motion.as_ref(), Face::MOST_MOTION)];
    for (hash, most) in parts.into_iter().filter_map(|(hash, most)| Some((hash?, most))) {
        match store.has_file(hash).map_err(broken)? {
            Some(size) if size <= most => {}
            Some(_) => return Err(Trouble::TooBig),
            None => return Err(Trouble::Gone),
        }
    }
    Ok(())
}

fn room_of(of: Sign) -> std::result::Result<Room, Trouble> {
    match of {
        Sign::Server => Err(Trouble::NotAllowed),
        Sign::Text(id) => Ok((Kind::Text, id)),
        Sign::Voice(id) => Ok((Kind::Voice, id)),
    }
}

/// Lento de propósito, para quem um dia tiver o banco na mão.
fn seal_pin(pin: &str, salt: &[u8]) -> [u8; 32] {
    let mut hash = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, PIN_ROUNDS, salt, pin.as_bytes(), &mut hash);
    hash
}

fn title(name: &str) -> std::result::Result<String, Trouble> {
    Some(clean_title(name)).filter(|name| !name.is_empty()).ok_or(Trouble::NotAllowed)
}

/// O que mudou em um canal de texto, para o registro.
fn changes(old: &Channel, new: &Channel) -> Vec<Deed> {
    let place = format!("# {}", new.name);
    let mut all = Vec::new();
    if old.name != new.name {
        let from = format!("# {}", old.name);
        all.push(Deed::ChannelRenamed { from, to: place.clone() });
    }
    if new.access.is_some() && old.access != new.access {
        all.push(Deed::ChannelAccess { place: place.clone() });
    }
    if old.keep_days != new.keep_days {
        all.push(Deed::ChannelKept { place: place.clone(), days: new.keep_days });
    }
    if let Some(seconds) = new.slow.filter(|_| old.slow != new.slow) {
        all.push(Deed::Slowed { place, seconds });
    }
    all
}
