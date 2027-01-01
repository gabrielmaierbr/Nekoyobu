//! As conversas com os amigos acompanham a conta entre os dispositivos dela.
//!
//! Com dois abertos ao mesmo tempo, cada um manda ao outro o que falta, direto, até os seis meses do registro. Para
//! um que está desligado agora, o que ele ainda não tem fica em uma gaveta fechada nos pontos de encontro
//! ([`nekoyobu_network::Drawer`]): ele a lê ao abrir, mesmo com todos os outros desligados.
//!
//! Tudo o que demora fica em uma linha à parte, que só anda quando o programa a chama: um celular que cochila não é
//! acordado por ela.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD_NO_PAD as BASE64;
use nekoyobu_network::{
    Drawer, Identity, Linked, PublicKey, card_of, close_drawer, find_drawer, leave_drawer, squeeze,
    stretch,
};
use nekoyobu_storage::{Bond, Friend, Record, Store};
use serde::{Deserialize, Serialize};

use crate::journal::{Came, Entry, What, now, said};
use crate::past::{erase_until, partner};

/// Ao se ligar a outro dispositivo, quem atende conta primeiro o que houve na hora.
const GREETS: Duration = Duration::from_secs(3);
/// O que se escreve chega aos abertos na hora, por outro caminho. Isto só confere, e junta muitas em uma vez.
const GATHERS: Duration = Duration::from_secs(60);
/// Quanto espera antes de deixar algo na gaveta, e de quanto em quanto a troca.
const SETTLES: Duration = Duration::from_secs(20);
const APART: Duration = Duration::from_secs(3 * 60);
/// Com um deles fora, quando olhar a gaveta dele de novo.
const LOOKS: Duration = Duration::from_secs(2 * 60 * 60);
/// Ele fechou agora: o que deixou ainda pode estar a caminho.
const LEAVES: Duration = Duration::from_secs(60);
const AGAIN: [u64; 4] = [4, 15, 60, 600];
/// Uma resposta que não vem não prende as próximas.
const WAITS: Duration = Duration::from_secs(60);
const TICK: Duration = Duration::from_millis(250);
/// Uma linha escrita agora pode ainda não estar no registro.
const FRESH: u64 = 1500;
/// Letras de cada pedaço, antes de comprimir. Fechado, precisa caber em uma mensagem entre os dois.
const PAGE: usize = 48 * 1024;
/// O que a gaveta leva, antes de comprimir. Se não couber, ficam as mais novas.
const MOST: usize = 600 * 1024;
/// Linhas que chegam na mesma hora. Uma página nunca separa as de uma hora só.
const TOGETHER: usize = 50;
const MOST_WAITS: usize = 200;
const DAY: u64 = 24 * 60 * 60 * 1000;
/// Um arquivo não tem assinatura: o mesmo nome e tamanho, neste tempo, é o mesmo.
const SAME: u64 = DAY;

/// Uma mensagem que ainda espera pela pessoa, no dispositivo em que foi escrita.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Waiting {
    pub to: PublicKey,
    pub text: String,
}

/// O que um dispositivo sabe, para os outros decidirem o que lhe mandar.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Hello {
    /// Até onde já tem as de cada um.
    after: Vec<(PublicKey, u64)>,
    waits: Vec<Waiting>,
    /// As conversas apagadas, e até quando.
    gone: Vec<(PublicKey, u64)>,
    card: PublicKey,
}

#[derive(Serialize, Deserialize)]
enum Word {
    Hello(Hello),
    /// Tudo o que há aqui até `upto`, e que faltava aí.
    Page {
        entries: Vec<Entry>,
        upto: u64,
    },
}

/// O que há em uma gaveta.
#[derive(Serialize, Deserialize)]
struct Stored {
    hello: Hello,
    /// As linhas que chegaram depois de `from`, e até `upto`.
    entries: Vec<Entry>,
    from: u64,
    upto: u64,
}

/// O que se lembra de uma vez para a outra.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    /// Até onde já tenho as de cada um, e até onde cada um tem as daqui.
    after: Vec<(PublicKey, u64)>,
    acks: Vec<(PublicKey, u64)>,
    cards: Vec<(PublicKey, PublicKey)>,
    waits: Vec<(PublicKey, Vec<Waiting>)>,
    gone: Vec<(PublicKey, u64)>,
    /// A última gaveta de cada um que li.
    read: Vec<(PublicKey, u64)>,
    /// O que a daqui dizia.
    left: u64,
}

fn get(all: &[(PublicKey, u64)], key: PublicKey) -> u64 {
    all.iter().find(|(it, _)| *it == key).map_or(0, |it| it.1)
}

/// Verdadeiro se mudou.
fn set<T: PartialEq>(all: &mut Vec<(PublicKey, T)>, key: PublicKey, new: T) -> bool {
    match all.iter_mut().find(|(it, _)| *it == key) {
        Some((_, old)) if *old == new => false,
        Some((_, old)) => {
            *old = new;
            true
        }
        None => {
            all.push((key, new));
            true
        }
    }
}

/// O que é preciso saber da conta.
pub struct State<'a> {
    pub me: &'a Arc<Identity>,
    pub linked: &'a Arc<Linked>,
    pub record: &'a Record,
    pub store: &'a Store,
    pub servers: &'a [String],
    pub friends: &'a [Friend],
    /// Ninguém está olhando: não vale gastar rede para ler.
    pub is_away: bool,
}

/// O que mudou.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum News {
    /// Para outro dispositivo: ver [`nekoyobu_network::Friends::tell_talks`].
    Tell(PublicKey, String),
    /// Mensagens de outro dispositivo. Já estão no registro daqui.
    Came(Vec<Entry>),
    /// Tudo o que espera por alguém nos outros dispositivos.
    Waits(Vec<Waiting>),
    /// A conversa com esta pessoa, até esta hora, foi apagada em outro. Já saiu do registro.
    Erased(PublicKey, u64),
}

enum Ask {
    Tools(Box<Tools>),
    Waits(Vec<Waiting>),
    Near(Vec<PublicKey>),
    Heard(PublicKey, String),
    Erase(PublicKey, u64),
    Tick { is_away: bool },
    Look,
    Hurry,
    Close(Instant),
    Stop,
    Found(PublicKey, Option<Option<Drawer>>),
    Left(bool, u64),
}

struct Tools {
    me: Arc<Identity>,
    linked: Arc<Linked>,
    record: Record,
    store: Store,
    servers: Vec<String>,
}

/// Conversas que ainda estão sendo deixadas para os outros.
static CLOSING: AtomicUsize = AtomicUsize::new(0);

/// Espera por elas, para o programa não sair no meio.
pub fn settle(limit: Duration) {
    let until = Instant::now() + limit;
    while CLOSING.load(Ordering::SeqCst) > 0 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// O fim, para quem espera por ele.
struct Closing;

impl Drop for Closing {
    fn drop(&mut self) {
        CLOSING.fetch_sub(1, Ordering::SeqCst);
    }
}

struct Line {
    asks: Sender<Ask>,
    news: Receiver<News>,
    linked: Arc<Linked>,
    servers: Vec<String>,
    waits: Option<Vec<Waiting>>,
    ticked: Option<Instant>,
}

#[derive(Default)]
pub struct SameTalks {
    line: Option<Line>,
    /// Podem ter se ligado antes de haver a quem contar.
    near: Vec<PublicKey>,
}

impl Drop for SameTalks {
    fn drop(&mut self) {
        self.close();
    }
}

impl SameTalks {
    fn ask(&self, ask: Ask) {
        if let Some(line) = &self.line {
            let _ = line.asks.send(ask);
        }
    }

    /// Acompanha os outros dispositivos. Chamado sempre.
    pub fn follow(&mut self, state: &State<'_>) -> Vec<News> {
        if state.linked.roster.devices.len() < 2 {
            self.close();
            return Vec::new();
        }
        let is_same = |line: &Line| {
            let ours = (&line.linked.roster.devices, line.linked.device.public());
            ours == (&state.linked.roster.devices, state.linked.device.public())
                && line.servers == state.servers
        };
        if !self.line.as_ref().is_some_and(is_same) {
            let tools = Box::new(Tools {
                me: state.me.clone(),
                linked: state.linked.clone(),
                record: state.record.clone(),
                store: state.store.clone(),
                servers: state.servers.to_vec(),
            });
            if let Some(line) = &mut self.line {
                line.linked = state.linked.clone();
                line.servers = state.servers.to_vec();
                let _ = line.asks.send(Ask::Tools(tools));
            } else {
                self.line = Some(Line::open(tools));
                self.ask(Ask::Near(self.near.clone()));
            }
        }
        let Some(line) = &mut self.line else { return Vec::new() };
        let waits = waits(state.friends);
        if line.waits.as_ref() != Some(&waits) {
            line.waits = Some(waits.clone());
            let _ = line.asks.send(Ask::Waits(waits));
        }
        if line.ticked.is_none_or(|at| at.elapsed() >= TICK) {
            line.ticked = Some(Instant::now());
            let _ = line.asks.send(Ask::Tick { is_away: state.is_away });
        }
        line.news.try_iter().collect()
    }

    /// Os que estão ligados a este agora.
    pub fn near(&mut self, all: Vec<PublicKey>) {
        self.near.clone_from(&all);
        self.ask(Ask::Near(all));
    }

    pub fn heard(&self, from: PublicKey, words: String) {
        self.ask(Ask::Heard(from, words));
    }

    /// Apaguei aqui a conversa com esta pessoa: ela sai dos outros também, e não volta deles.
    pub fn erase(&self, key: PublicKey) {
        self.ask(Ask::Erase(key, now()));
    }

    /// A pessoa voltou a olhar: lê o que os outros deixaram.
    pub fn look(&self) {
        self.ask(Ask::Look);
    }

    /// O app pode ser fechado a qualquer momento: deixa já o que falta.
    pub fn hurry(&self) {
        self.ask(Ask::Hurry);
    }

    /// A conta vai sair daqui, com a pasta dela. Volta quando ninguém mais escreve lá, sem deixar nada aos outros.
    pub fn stop(&mut self) {
        const LIMIT: Duration = Duration::from_secs(5);
        let Some(line) = self.line.take() else { return };
        let _ = line.asks.send(Ask::Stop);
        let start = Instant::now();
        // Acaba junto com a linha.
        while start.elapsed() < LIMIT && line.news.recv_timeout(LIMIT).is_ok() {}
    }

    /// Acabou. Ver [`settle`].
    pub fn close(&mut self) {
        if let Some(line) = self.line.take() {
            CLOSING.fetch_add(1, Ordering::SeqCst);
            if line.asks.send(Ask::Close(Instant::now())).is_err() {
                drop(Closing);
            }
        }
    }
}

/// O que espera por alguém aqui.
fn waits(friends: &[Friend]) -> Vec<Waiting> {
    let all = friends.iter().filter(|it| it.bond != Bond::Refused).filter_map(|friend| {
        let to: PublicKey = friend.key.parse().ok()?;
        let letters = friend.letters.iter().filter(|it| !it.gone).map(|it| &it.text);
        let texts = letters.chain(&friend.waiting).cloned();
        Some(texts.map(move |text| Waiting { to, text }))
    });
    all.flatten().take(MOST_WAITS).collect()
}

impl Line {
    fn open(tools: Box<Tools>) -> Self {
        let (asks, received) = channel();
        let (sender, news) = channel();
        let (linked, servers) = (tools.linked.clone(), tools.servers.clone());
        let back = asks.clone();
        std::thread::spawn(move || Desk::new(*tools, back, sender).run(&received));
        Self { asks, news, linked, servers, waits: None, ticked: None }
    }
}

/// O que já está no registro, para nada entrar duas vezes.
#[derive(Default)]
struct Known {
    signed: HashSet<u64>,
    /// Sem assinatura: as horas de cada uma.
    loose: HashMap<u64, Vec<u64>>,
    /// Até onde li.
    upto: u64,
    used: Option<Instant>,
}

fn sum(it: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    it.hash(&mut hasher);
    hasher.finish()
}

/// O que distingue esta mensagem, e se é a assinatura dela.
fn mark(entry: &Entry) -> Option<(u64, bool)> {
    let key = |who: &crate::journal::Who| who.key.map(|key| key.0);
    Some(match &entry.what {
        What::Said { proof: Some(proof), .. } => (sum(&proof.signature), true),
        What::Said { who, to, text, .. } => {
            (sum((key(who), to.as_ref().and_then(key), text)), false)
        }
        What::File { who, to, name, size, .. } => {
            (sum((key(who), to.as_ref().and_then(key), name, size)), false)
        }
        _ => return None,
    })
}

impl Known {
    fn learn(&mut self, entry: &Entry) {
        match mark(entry) {
            Some((mark, true)) => _ = self.signed.insert(mark),
            Some((mark, false)) => self.loose.entry(mark).or_default().push(entry.at),
            None => {}
        }
    }

    fn has(&self, entry: &Entry) -> bool {
        match mark(entry) {
            Some((mark, true)) => self.signed.contains(&mark),
            Some((mark, false)) => {
                let all = self.loose.get(&mark);
                all.is_some_and(|all| all.iter().any(|at| at.abs_diff(entry.at) < SAME))
            }
            None => true,
        }
    }
}

fn parse(lines: Vec<String>) -> impl Iterator<Item = Entry> {
    lines.into_iter().filter_map(|line| serde_json::from_str(&line).ok())
}

fn size(entry: &Entry) -> usize {
    serde_json::to_string(entry).map_or(0, |it| it.len())
}

/// O começo da fila que cabe em `most`, sem separar as que chegaram na mesma hora.
fn page(queue: &mut VecDeque<Entry>, most: usize) -> Vec<Entry> {
    let (mut all, mut total) = (Vec::<Entry>::new(), 0);
    while let Some(next) = queue.front() {
        let is_near = all.last().is_some_and(|last| last.arrival() == next.arrival());
        total += size(next);
        if total > most && !is_near && !all.is_empty() {
            break;
        }
        all.extend(queue.pop_front());
    }
    all
}

struct Desk {
    tools: Tools,
    saved: Saved,
    asks: Sender<Ask>,
    news: Sender<News>,
    near: Vec<PublicKey>,
    waits: Vec<Waiting>,
    /// A linha mais nova de uma conversa daqui, e quantas havia quando olhei.
    newest: u64,
    said: usize,
    known: Option<Known>,
    /// A quem estou mandando: o resto da fila, e desde quando espero a resposta.
    serving: HashMap<PublicKey, (VecDeque<Entry>, u64)>,
    awaits: HashMap<PublicKey, Instant>,
    greets: Option<Instant>,
    pushes: Option<Instant>,
    looks: Option<Instant>,
    /// Gavetas que ainda estou lendo, e as que não consegui.
    reading: HashSet<PublicKey>,
    misses: usize,
    leaves: Option<Instant>,
    last: Option<Instant>,
    is_leaving: bool,
    losses: usize,
    is_over: bool,
}

impl Desk {
    fn new(tools: Tools, asks: Sender<Ask>, news: Sender<News>) -> Self {
        let saved = serde_json::from_str(&tools.store.talks()).unwrap_or_default();
        let mut desk = Self {
            tools,
            saved,
            asks,
            news,
            near: Vec::new(),
            waits: Vec::new(),
            newest: 0,
            said: said(),
            known: None,
            serving: HashMap::new(),
            awaits: HashMap::new(),
            greets: None,
            pushes: None,
            looks: Some(Instant::now()),
            reading: HashSet::new(),
            misses: 0,
            leaves: Some(Instant::now() + SETTLES),
            last: None,
            is_leaving: false,
            losses: 0,
            is_over: false,
        };
        desk.changed_list();
        desk.newest = desk.read(0).iter().map(Entry::arrival).max().unwrap_or(0);
        desk.show_waits();
        desk
    }

    fn run(mut self, received: &Receiver<Ask>) {
        while let Ok(ask) = received.recv() {
            match ask {
                Ask::Close(at) => {
                    let _closing = Closing;
                    self.finish(at);
                    return;
                }
                Ask::Stop => return,
                ask => self.handle(ask),
            }
        }
    }

    fn here(&self) -> PublicKey {
        self.tools.linked.device.public()
    }

    fn others(&self) -> Vec<PublicKey> {
        let here = self.here();
        let all = self.tools.linked.roster.devices.iter().copied();
        all.filter(|it| *it != here).collect()
    }

    fn save(&self) {
        // Não deu: no pior caso, algo vem de novo, e é reconhecido.
        if let Ok(text) = serde_json::to_string(&self.saved) {
            let _ = self.tools.store.save_talks(&text);
        }
    }

    /// Esquece os que saíram da conta.
    fn changed_list(&mut self) {
        let all = self.others();
        let old = self.saved.clone();
        let saved = &mut self.saved;
        for list in [&mut saved.after, &mut saved.acks, &mut saved.read] {
            list.retain(|(it, _)| all.contains(it));
        }
        saved.cards.retain(|(it, _)| all.contains(it));
        saved.waits.retain(|(it, _)| all.contains(it));
        let old_enough = now().saturating_sub(Record::DAYS * DAY);
        saved.gone.retain(|(_, at)| *at > old_enough);
        self.near.retain(|it| all.contains(it));
        if self.saved != old {
            self.save();
        }
    }

    /// As linhas de conversas que chegaram depois de `after`, na ordem em que chegaram.
    fn read(&self, after: u64) -> Vec<Entry> {
        let me = self.tools.me.key();
        let limit = if self.is_over { u64::MAX } else { now().saturating_sub(FRESH) };
        let lines = self.tools.record.read_since(after / 1000);
        let is_new = |it: &Entry| {
            // O que foi apagado pode ainda estar saindo do registro.
            let stays = |key| get(&self.saved.gone, key) < it.at;
            (after + 1..=limit).contains(&it.arrival()) && partner(it, me).is_some_and(stays)
        };
        let mut all: Vec<_> = parse(lines).filter(is_new).collect();
        all.sort_by_key(Entry::arrival);
        all
    }

    fn show_waits(&self) {
        let all = self.saved.waits.iter().flat_map(|(_, all)| all).cloned().collect();
        let _ = self.news.send(News::Waits(all));
    }

    fn handle(&mut self, ask: Ask) {
        let at = Instant::now();
        match ask {
            Ask::Tools(tools) => {
                self.tools = *tools;
                self.changed_list();
                self.show_waits();
                self.serving.clear();
                self.leaves = Some(at);
                self.looks = Some(at);
            }
            Ask::Waits(waits) => {
                self.waits = waits;
                self.greets.get_or_insert(at + GREETS);
                self.plan(at + SETTLES);
            }
            Ask::Near(near) => {
                if near.iter().any(|it| !self.near.contains(it)) {
                    self.greets = Some(at + GREETS);
                }
                if self.near.iter().any(|it| !near.contains(it)) {
                    let soon = at + LEAVES;
                    self.looks = Some(self.looks.map_or(soon, |it| it.min(soon)));
                    self.plan(at + SETTLES);
                }
                self.near = near;
                let near = &self.near;
                self.serving.retain(|it, _| near.contains(it));
                self.awaits.retain(|it, _| near.contains(it));
            }
            Ask::Heard(from, words) => self.heard(from, &words),
            Ask::Erase(key, until) => {
                set(&mut self.saved.gone, key, until);
                self.save();
                (self.known, self.greets) = (None, Some(at));
                self.serving.clear();
                self.plan(at + GREETS);
            }
            Ask::Tick { is_away } => self.tick(at, is_away),
            Ask::Look => self.looks = Some(at),
            Ask::Hurry => self.leave(true),
            Ask::Found(from, found) => self.found(from, found),
            Ask::Left(done, left) => self.has_left(done, left),
            Ask::Close(_) | Ask::Stop => {}
        }
    }

    /// Marca a próxima ida ao ponto de encontro, sem passar por cima da que já está marcada.
    fn plan(&mut self, at: Instant) {
        let at = self.last.map_or(at, |last| at.max(last + APART));
        self.leaves = Some(self.leaves.map_or(at, |it| it.min(at)));
    }

    fn tick(&mut self, at: Instant, is_away: bool) {
        let is_due = |it: &mut Option<Instant>| it.take_if(|it| *it <= at).is_some();
        if std::mem::replace(&mut self.said, said()) != said() {
            self.pushes.get_or_insert(at + GATHERS);
            self.plan(at + SETTLES);
        }
        if is_due(&mut self.greets) {
            self.greet_all();
        }
        if is_due(&mut self.pushes) {
            self.near.clone().into_iter().for_each(|to| self.serve(to));
        }
        if !self.is_leaving && is_due(&mut self.leaves) {
            self.leave(false);
        }
        if !is_away && self.reading.is_empty() && is_due(&mut self.looks) {
            self.look();
        }
        let is_idle = |it: &Known| it.used.is_some_and(|used| used.elapsed() > WAITS);
        self.known.take_if(|it| is_idle(it));
    }

    fn hello(&self) -> Option<Hello> {
        let (mut waits, mut total) = (Vec::new(), 0);
        for it in &self.waits {
            total += it.text.len();
            if total < PAGE / 2 {
                waits.push(it.clone());
            }
        }
        let (after, gone) = (self.saved.after.clone(), self.saved.gone.clone());
        Some(Hello { after, waits, gone, card: card_of(&self.tools.linked.device)? })
    }

    fn tell(&self, to: PublicKey, word: &Word) {
        let words = serde_json::to_vec(word).ok().and_then(|it| squeeze(&it));
        if let Some(words) = words {
            let _ = self.news.send(News::Tell(to, BASE64.encode(words)));
        }
    }

    fn greet_all(&self) {
        if let Some(hello) = self.hello().map(Word::Hello) {
            self.near.iter().for_each(|to| self.tell(*to, &hello));
        }
    }

    /// Manda a este o próximo pedaço do que lhe falta. O seguinte vai quando ele responder.
    fn serve(&mut self, to: PublicKey) {
        let is_waiting = self.awaits.get(&to).is_some_and(|at| at.elapsed() < WAITS);
        if !self.near.contains(&to) || is_waiting {
            return;
        }
        // Sem nenhuma resposta ainda, ele pode ser de uma versão que não conhece nada disto.
        if !self.saved.acks.iter().any(|(it, _)| *it == to) {
            return;
        }
        let ack = get(&self.saved.acks, to);
        let queue =
            self.serving.remove(&to).filter(|(queue, upto)| *upto == ack && !queue.is_empty());
        let mut queue = queue.map_or_else(|| self.read(ack).into(), |it| it.0);
        let entries = page(&mut queue, PAGE);
        let Some(upto) = entries.last().map(Entry::arrival) else { return };
        self.newest = self.newest.max(upto);
        // O que veio dele não volta.
        let entries = entries.into_iter().filter(|it| it.came.is_none_or(|came| came.from != to));
        let entries = entries.map(plain).collect();
        self.tell(to, &Word::Page { entries, upto });
        self.serving.insert(to, (queue, upto));
        self.awaits.insert(to, Instant::now());
    }

    fn heard(&mut self, from: PublicKey, words: &str) {
        if !self.others().contains(&from) {
            return;
        }
        let word = BASE64.decode(words).ok().and_then(|it| stretch(&it));
        match word.and_then(|it| serde_json::from_slice(&it).ok()) {
            Some(Word::Hello(hello)) => {
                self.greeted(from, hello);
                self.awaits.remove(&from);
                self.serve(from);
            }
            Some(Word::Page { entries, upto }) => {
                self.import(from, entries);
                if upto > get(&self.saved.after, from) {
                    set(&mut self.saved.after, from, upto);
                    self.save();
                }
                // É a resposta: ele manda o próximo.
                if let Some(hello) = self.hello() {
                    self.tell(from, &Word::Hello(hello));
                }
            }
            None => {}
        }
    }

    fn greeted(&mut self, from: PublicKey, hello: Hello) {
        let here = self.here();
        let mut is_new = set(&mut self.saved.acks, from, get(&hello.after, here));
        is_new |= set(&mut self.saved.cards, from, hello.card);
        let mut waits = hello.waits;
        waits.truncate(MOST_WAITS);
        let was_empty = !self.saved.waits.iter().any(|(it, _)| *it == from) && waits.is_empty();
        if !was_empty && set(&mut self.saved.waits, from, waits) {
            is_new = true;
            self.show_waits();
        }
        let latest = now() + DAY;
        for (key, until) in hello.gone.into_iter().filter(|(_, at)| *at < latest) {
            if get(&self.saved.gone, key) >= until {
                continue;
            }
            is_new = true;
            set(&mut self.saved.gone, key, until);
            (self.known, self.greets) = (None, Some(Instant::now()));
            self.serving.clear();
            let _ = erase_until(&self.tools.record, self.tools.me.key(), key, until);
            let _ = self.news.send(News::Erased(key, until));
        }
        if is_new {
            self.save();
            self.plan(Instant::now() + SETTLES);
        }
    }

    /// Anota o que ainda não está aqui.
    fn import(&mut self, from: PublicKey, mut entries: Vec<Entry>) {
        if entries.is_empty() {
            return;
        }
        let mut known = self.known.take().unwrap_or_default();
        // Também o que foi anotado desde a última vez.
        let start = now();
        parse(self.tools.record.read_since(known.upto / 1000)).for_each(|it| known.learn(&it));
        (known.upto, known.used) = (start, Some(Instant::now()));
        let me = self.tools.me.key();
        entries.sort_by_key(|entry| entry.at);
        let range = now().saturating_sub(Record::DAYS * DAY)..now() + DAY;
        let mut new = Vec::new();
        for entry in entries {
            let Some(key) = partner(&entry, me).filter(|_| range.contains(&entry.at)) else {
                continue;
            };
            if get(&self.saved.gone, key) >= entry.at || known.has(&entry) {
                continue;
            }
            known.learn(&entry);
            let at = now() + (new.len() / TOGETHER) as u64;
            let mut entry = Entry { came: Some(Came { at, from }), ..plain(entry) };
            if let What::Said { who, to, .. } | What::File { who, to, .. } = &mut entry.what {
                who.mine = who.key == Some(me);
                to.iter_mut().for_each(|to| to.mine = to.key == Some(me));
            }
            let Ok(line) = serde_json::to_string(&entry) else { continue };
            if self.tools.record.write(entry.at / 1000, &line).is_ok() {
                self.newest = self.newest.max(at);
                new.push(entry);
            }
        }
        self.known = Some(known);
        if !new.is_empty() {
            let _ = self.news.send(News::Came(new));
            // Um terceiro dispositivo ainda pode não as ter.
            if self.others().len() > 1 {
                self.pushes.get_or_insert(Instant::now() + GREETS);
                self.plan(Instant::now() + SETTLES);
            }
        }
    }

    /// Lê as gavetas de quem não está ligado a este.
    fn look(&mut self) {
        let away = self.others().into_iter().filter(|it| !self.near.contains(it));
        for from in away.collect::<Vec<_>>() {
            self.reading.insert(from);
            let (me, linked) = (self.tools.me.clone(), self.tools.linked.clone());
            let (servers, asks) = (self.tools.servers.clone(), self.asks.clone());
            std::thread::spawn(move || {
                let found = find_drawer(&servers, &me, &linked.device, from);
                let _ = asks.send(Ask::Found(from, found));
            });
        }
        self.looks = Some(Instant::now() + LOOKS);
    }

    fn found(&mut self, from: PublicKey, found: Option<Option<Drawer>>) {
        self.reading.remove(&from);
        let Some(found) = found else {
            let wait = Duration::from_secs(AGAIN[self.misses.min(AGAIN.len() - 1)]);
            self.misses += 1;
            self.looks = Some(Instant::now() + wait);
            return;
        };
        self.misses = 0;
        let is_new = |it: &Drawer| it.at > get(&self.saved.read, from);
        let Some(drawer) = found.filter(is_new).filter(|_| self.others().contains(&from)) else {
            return;
        };
        let stored = drawer.content.and_then(|it| serde_json::from_slice::<Stored>(&it).ok());
        let Some(Stored { hello, entries, from: start, upto }) = stored else {
            // Ainda não me conhecia. Com o meu cartão na gaveta daqui, a próxima abre, e esta não conta como lida.
            if set(&mut self.saved.cards, from, drawer.card) {
                self.save();
                self.plan(Instant::now() + GREETS);
            }
            return;
        };
        self.greeted(from, Hello { card: drawer.card, ..hello });
        self.import(from, entries);
        set(&mut self.saved.read, from, drawer.at);
        // Com um buraco no meio, o resto ainda vem quando os dois se ligarem.
        let after = get(&self.saved.after, from);
        if start <= after && upto > after {
            set(&mut self.saved.after, from, upto);
            // Ele a esvazia quando souber que já li.
            self.plan(Instant::now() + SETTLES);
        }
        self.save();
    }

    /// O que a gaveta precisa dizer, e a quem falta algo. `is_last`: este vai fechar, e não conta mais com a ligação.
    fn due(&self, is_last: bool) -> (u64, Vec<PublicKey>) {
        let lacks = |(it, _): &&(PublicKey, PublicKey)| {
            (is_last || !self.near.contains(it)) && get(&self.saved.acks, *it) < self.newest
        };
        let lacking: Vec<_> = self.saved.cards.iter().filter(lacks).map(|it| it.0).collect();
        let newest = if lacking.is_empty() { 0 } else { self.newest };
        let mut cards = self.saved.cards.clone();
        cards.sort_unstable();
        // Zero é o de quem nunca deixou uma.
        (sum((newest, &self.waits, &self.saved.gone, cards)).max(1), lacking)
    }

    /// Fecha a gaveta, se ela mudou.
    fn pack(&mut self, is_last: bool) -> Option<(Vec<u8>, u64)> {
        let fresh = self.read(self.newest).iter().map(Entry::arrival).max();
        self.newest = self.newest.max(fresh.unwrap_or(0));
        let (left, lacking) = self.due(is_last);
        if left == self.saved.left {
            return None;
        }
        let hello = self.hello()?;
        let first = lacking.iter().map(|it| get(&self.saved.acks, *it)).min();
        let (mut from, mut entries) = (first.unwrap_or(0), Vec::new());
        if first.is_some() {
            entries = self.read(from);
            if let [only] = lacking[..] {
                entries.retain(|it| it.came.is_none_or(|came| came.from != only));
            }
        }
        let upto = if first.is_some() { self.newest } else { 0 };
        let mut entries: VecDeque<_> = entries.into_iter().map(plain_kept).collect();
        let mut total: usize = entries.iter().map(size).sum();
        let mut most = MOST;
        loop {
            while total > most {
                let Some(old) = entries.pop_front() else { break };
                total -= size(&old);
                from = old.arrival();
            }
            // As que chegaram junto com a última que saiu também não estão inteiras.
            while entries.front().is_some_and(|it| it.arrival() == from) {
                total -= entries.pop_front().as_ref().map_or(0, size);
            }
            let packed = entries.iter().cloned().map(plain).collect();
            let stored = Stored { hello: hello.clone(), entries: packed, from, upto };
            let content = serde_json::to_vec(&stored).ok()?;
            let Tools { me, linked, .. } = &self.tools;
            let sealed = close_drawer(me, &linked.device, &self.saved.cards, &content, now());
            if let Some(sealed) = sealed {
                return Some((sealed, left));
            }
            if entries.is_empty() {
                return None;
            }
            most = total / 2;
        }
    }

    fn leave(&mut self, is_last: bool) {
        if self.is_leaving {
            self.plan(Instant::now() + SETTLES);
            return;
        }
        let Some((sealed, left)) = self.pack(is_last) else { return };
        (self.is_leaving, self.last) = (true, Some(Instant::now()));
        let (me, linked) = (self.tools.me.clone(), self.tools.linked.clone());
        let (servers, asks) = (self.tools.servers.clone(), self.asks.clone());
        std::thread::spawn(move || {
            let done = leave_drawer(&servers, &me, &linked.device, &sealed);
            let _ = asks.send(Ask::Left(done, left));
        });
    }

    fn has_left(&mut self, done: bool, left: u64) {
        self.is_leaving = false;
        if done {
            self.losses = 0;
            self.saved.left = left;
            self.save();
            return;
        }
        let wait = Duration::from_secs(AGAIN[self.losses.min(AGAIN.len() - 1)]);
        self.losses += 1;
        self.leaves = Some(Instant::now() + wait);
    }

    /// O programa vai sair.
    fn finish(&mut self, asked: Instant) {
        /// Depois disto ninguém mais espera, e outro perfil já pode estar aberto.
        const LATE: Duration = Duration::from_millis(2500);
        // Ninguém mais escreve: o que foi dito neste instante também vai.
        self.is_over = true;
        let Some((sealed, left)) = self.pack(true) else { return };
        let Tools { me, linked, servers, .. } = &self.tools;
        if leave_drawer(servers, me, &linked.device, &sealed) && asked.elapsed() < LATE {
            self.saved.left = left;
            self.save();
        }
    }
}

/// Como vai a outro dispositivo: sem o endereço de ninguém.
fn plain(entry: Entry) -> Entry {
    Entry { came: None, ..plain_kept(entry) }
}

fn plain_kept(mut entry: Entry) -> Entry {
    if let What::Said { who, to, .. } | What::File { who, to, .. } = &mut entry.what {
        who.address = None;
        to.iter_mut().for_each(|to| to.address = None);
    }
    entry
}

#[cfg(test)]
mod tests {
    use nekoyobu_i18n::Language;
    use nekoyobu_meeting_point::Server;
    use nekoyobu_network::sign_letter;
    use nekoyobu_storage::Links;

    use super::*;
    use crate::devices;
    use crate::journal::{Journal, Who};

    const SEED: [u8; 32] = [41; 32];

    struct Device {
        talks: SameTalks,
        linked: Arc<Linked>,
        folder: std::path::PathBuf,
        friends: Vec<Friend>,
        servers: Vec<String>,
        came: usize,
        waits: Vec<Waiting>,
        erased: Vec<PublicKey>,
    }

    fn me() -> Arc<Identity> {
        Arc::new(Identity::from_seed(&SEED).unwrap())
    }

    fn leo() -> Identity {
        Identity::from_seed(&[42; 32]).unwrap()
    }

    fn room() -> &'static str {
        Language::PortugueseBrazil.texts().friends.room
    }

    fn who(key: PublicKey, mine: bool) -> Who {
        Who { name: "x".into(), key: Some(key), address: Some("200.1.2.3:4000".into()), mine }
    }

    impl Device {
        fn new(name: &str, links: &Links, servers: &[String]) -> Self {
            let folder =
                std::env::temp_dir().join(format!("neko-talks-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).unwrap();
            Store::at(&folder).save(&nekoyobu_storage::Settings::default()).unwrap();
            Self {
                talks: SameTalks::default(),
                linked: devices::linked(links, me().key()).unwrap(),
                folder,
                friends: Vec::new(),
                servers: servers.to_vec(),
                came: 0,
                waits: Vec::new(),
                erased: Vec::new(),
            }
        }

        fn key(&self) -> PublicKey {
            self.linked.device.public()
        }

        fn record(&self) -> Record {
            Record::at(&self.folder)
        }

        /// Uma mensagem que só este ouviu.
        fn hears(&self, text: &str, is_mine: bool) {
            let (me, leo) = (me(), leo());
            let mut journal = Journal::at(self.record(), Vec::new());
            journal.start();
            let (from, to) = if is_mine { (&*me, leo.key()) } else { (&leo, me.key()) };
            let proof = Some(Box::new(sign_letter(from, to, room(), text, now())));
            let (who, to) = (who(from.key(), is_mine), Some(who(to, !is_mine)));
            journal.note(room(), What::Said { who, to, text: text.into(), proof });
        }

        fn texts(&self) -> Vec<String> {
            let mut all: Vec<_> = crate::past::entries(&self.record()).collect();
            all.sort_by_key(|it| it.at);
            let text = |it: Entry| match it.what {
                What::Said { text, .. } => Some(text),
                What::File { name, .. } => Some(name),
                _ => None,
            };
            all.into_iter().filter_map(text).collect()
        }

        /// Um passo. Devolve o que vai a outros dispositivos.
        fn step(&mut self) -> Vec<(PublicKey, String)> {
            let (record, store) = (self.record(), Store::at(&self.folder));
            let news = self.talks.follow(&State {
                me: &me(),
                linked: &self.linked,
                record: &record,
                store: &store,
                servers: &self.servers,
                friends: &self.friends,
                is_away: false,
            });
            let mut told = Vec::new();
            for news in news {
                match news {
                    News::Tell(to, words) => told.push((to, words)),
                    News::Came(all) => self.came += all.len(),
                    News::Waits(all) => self.waits = all,
                    News::Erased(key, _) => self.erased.push(key),
                }
            }
            told
        }

        /// Aberto sozinho até acontecer, e depois fechado.
        fn alone(&mut self, what: &str, done: impl Fn(&Self) -> bool) {
            let start = Instant::now();
            loop {
                assert!(self.step().is_empty(), "não há a quem contar");
                if done(self) {
                    break;
                }
                assert!(start.elapsed() < Duration::from_secs(30), "não aconteceu: {what}");
                std::thread::sleep(Duration::from_millis(20));
            }
            self.close();
        }

        fn close(&mut self) {
            self.talks.close();
            settle(Duration::from_secs(20));
        }
    }

    fn account() -> (Links, Links) {
        let first = devices::first(SEED, "mesa").unwrap();
        devices::with(&first, SEED, "bolso", "").unwrap()
    }

    fn for_leo(waiting: &[&str]) -> Vec<Friend> {
        let key = leo().key().to_string();
        let waiting = waiting.iter().map(ToString::to_string).collect();
        vec![Friend { key, waiting, bond: Bond::Friends, ..Friend::default() }]
    }

    /// Os dois dispositivos nunca ficam abertos ao mesmo tempo.
    #[test]
    fn talks_reach_a_device_that_was_off() {
        let server = Server::start();
        let servers = [server.address.clone()];
        let (mine, theirs) = account();
        let mut desk = Device::new("mesa", &mine, &servers);
        let mut phone = Device::new("bolso", &theirs, &servers);
        let started = Instant::now();
        let waits_a_bit = |_: &Device| started.elapsed() > Duration::from_secs(1);
        phone.alone("deixar o cartão", waits_a_bit);
        for at in 0..120 {
            desk.hears(&format!("mensagem {at}"), at % 3 == 0);
        }
        desk.friends = for_leo(&["ainda espera"]);
        let started = Instant::now();
        desk.alone("ler o cartão", |_| started.elapsed() > Duration::from_secs(1));
        phone.alone("receber", |it| it.came == 120);
        assert_eq!(phone.texts(), desk.texts());
        assert_eq!(phone.waits, [Waiting { to: leo().key(), text: "ainda espera".into() }]);
        // Sem o endereço de ninguém, e ainda sei quais são minhas.
        for entry in crate::past::entries(&phone.record()) {
            let What::Said { who, to, proof, .. } = entry.what else { panic!() };
            assert!(who.address.is_none() && to.unwrap().address.is_none());
            assert_eq!(who.mine, who.key == Some(me().key()));
            assert!(proof.unwrap().is_valid());
        }
        // De volta: só o que o celular ouviu, e o que já não espera some.
        phone.hears("do celular", true);
        desk.friends = for_leo(&[]);
        phone.step();
        phone.close();
        desk.alone("a do celular", |it| it.came == 1);
        phone.came = 0;
        phone.alone("não esperar mais", |it| it.waits.is_empty());
        assert_eq!((phone.came, phone.texts().len()), (0, 121));
        // Apagar em um apaga no outro, e não volta. O que vier depois fica.
        desk.step();
        desk.talks.erase(leo().key());
        crate::past::erase(&desk.record(), me().key(), leo().key()).unwrap();
        desk.close();
        phone.alone("apagar", |it| !it.erased.is_empty());
        assert!(phone.texts().is_empty());
        phone.hears("de novo", false);
        phone.step();
        phone.close();
        desk.alone("a nova", |it| it.came == 2);
        assert_eq!(desk.texts(), ["de novo"]);
        desk.close();
        phone.close();
        for it in [&desk, &phone] {
            std::fs::remove_dir_all(&it.folder).unwrap();
        }
    }

    fn together(
        desk: &mut Device,
        phone: &mut Device,
        done: impl Fn(&Device, &Device) -> bool,
    ) -> usize {
        let (d, p) = (desk.key(), phone.key());
        desk.step();
        phone.step();
        desk.talks.near(vec![p]);
        phone.talks.near(vec![d]);
        let (start, mut words) = (Instant::now(), 0);
        while !done(desk, phone) {
            assert!(start.elapsed() < Duration::from_secs(60), "{} {}", desk.came, phone.came);
            for (to, text) in desk.step() {
                assert!(to == p && text.len() < 60 * 1024);
                words += text.len();
                phone.talks.heard(d, text);
            }
            for (to, text) in phone.step() {
                assert!(to == d && text.len() < 60 * 1024);
                words += text.len();
                desk.talks.heard(p, text);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        words
    }

    /// Ligados, e sem ponto de encontro: vai tudo direto, em pedaços, e nada entra duas vezes.
    #[test]
    fn talks_of_months_go_straight_between_open_devices() {
        let (mine, theirs) = account();
        let mut desk = Device::new("mesa-2", &mine, &[]);
        let mut phone = Device::new("bolso-2", &theirs, &[]);
        let (me_key, leo) = (me().key(), leo());
        let (record, other) = (desk.record(), phone.record());
        for at in 0..900_u64 {
            let text = format!("{at} {}", "letras ".repeat(at as usize % 40));
            let when = now() - 100 * DAY + at * 3_600_000 / 2;
            let proof = Some(Box::new(sign_letter(&leo, me_key, room(), &text, when)));
            let (who, to) = (who(leo.key(), false), Some(who(me_key, true)));
            let what = What::Said { who, to, text, proof };
            let entry = Entry { at: when, call: when, room: room().into(), what, came: None };
            let line = serde_json::to_string(&entry).unwrap();
            record.write(when / 1000, &line).unwrap();
            // Estas os dois ouviram na hora, e o relógio deles não é igual.
            if at % 2 == 0 {
                let line = serde_json::to_string(&Entry { at: when + 700, ..entry }).unwrap();
                other.write(when / 1000, &line).unwrap();
            }
        }
        // Um arquivo não tem assinatura.
        for (record, when) in [(&record, now() - 90_000), (&other, now() - 60_000)] {
            let (who, to) = (who(leo.key(), false), Some(who(me_key, true)));
            let what = What::File { who, to, number: 1, name: "a.zip".into(), size: 9 };
            let entry = Entry { at: when, call: when, room: room().into(), what, came: None };
            record.write(when / 1000, &serde_json::to_string(&entry).unwrap()).unwrap();
        }
        let words = together(&mut desk, &mut phone, |_, phone| phone.came == 450);
        assert!(words > 60 * 1024, "{words}");
        let start = Instant::now();
        together(&mut desk, &mut phone, |_, _| start.elapsed() > Duration::from_secs(5));
        assert_eq!((desk.came, phone.came), (0, 450));
        assert_eq!(phone.texts(), desk.texts());
        // Da próxima vez, os dois já sabem até onde foram.
        desk.close();
        phone.close();
        let start = Instant::now();
        let words =
            together(&mut desk, &mut phone, |_, _| start.elapsed() > Duration::from_secs(5));
        assert!(words < 4 * 1024 && phone.came == 450, "{words}");
        desk.close();
        phone.close();
        for it in [&desk, &phone] {
            std::fs::remove_dir_all(&it.folder).unwrap();
        }
    }
}
