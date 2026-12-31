//! A rádio da chamada, pedida no chat. Quem a liga é o computador que toca. Em um servidor, o som vai pelo
//! robô dele e aparece na barra de música de todos. Em uma sala, vai direto de quem a ligou a cada um.

use std::collections::{HashSet, VecDeque};
use std::io::Cursor;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use image::ImageReader;
use nekoyobu_hub::{
    Access, BotKey, Key, Mode, Music, Piece, RadioAct, RadioRules, Role, Sleeve, Trouble, Verse,
};
use nekoyobu_network::{PeerId, PublicKey, RadioNote};
use nekoyobu_video::{Device, Quality};

use super::air::{Air, Heard, Line, Source, voter};
use super::{App, Stage};
use crate::booth::{Bill, Booth, News, Tap, keys};
use crate::pictures;
use crate::radio::{Ask, Found, Now, Order, Radio, State, Wish, wish};
use crate::sharing::{Choice, Sound};

/// Uma imagem pequena e lenta: o que importa é o som.
const QUALITY: Quality = Quality { height: Some(480), fps: 10 };
const BITRATE: u32 = 600_000;
/// Mais que isto na fila, espera.
const MOST: usize = 30;
const LOOKS: Duration = Duration::from_millis(500);
/// Quanto se espera o servidor aceitar o robô novo, ou emprestar o dele.
const ACCEPTS: Duration = Duration::from_secs(8);
/// O nome do robô que este programa cria em um servidor de antes da 0.32.0.
const NAME: &str = "Utaneko";
/// Lado da capa, em pontos: basta para uma tela com escala.
const COVER: u32 = 112;
/// O ponto da música pode variar isto antes de se contar de novo onde ela está.
const DRIFT: Duration = Duration::from_millis(700);

/// Calada por este tempo, pausada ou sem mais nada na fila, ela se desliga.
const IDLE: Duration = Duration::from_secs(30 * 60);
/// A frase de um robô que cuida da rádio sozinho, como o de `bots/radio-vps`. Com o nome de um canal de voz
/// depois, só a dele. A segunda é a da 0.31.0.
const KEEPERS: [&str; 2] = ["!radio", "!aeri"];
/// Uma mensagem entre computadores não passa de 64 KB: maior que isto, a letra fica.
const MOST_BILL: usize = 56 * 1024;

/// O que se achou da música que toca, pelo código dela.
type Dressed = (String, Sleeve);

/// Os comandos já lidos desde que entrei neste canal de voz deste servidor.
pub struct Read {
    place: (PublicKey, i64),
    since: i64,
    done: HashSet<i64>,
}

/// Onde ela toca.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Spot {
    /// O servidor, o canal de voz e a conversa dele.
    Voice { server: PublicKey, voice: i64, talk: i64 },
    /// Uma sala, que começou neste instante.
    Room(Instant),
}

/// Para quem vai o som.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Way {
    /// Só para mim.
    Mine,
    /// Pelo robô do servidor, neste canal.
    Lent(i64),
    /// Direto a cada um da sala.
    Room,
}

/// O robô que o servidor guarda, e empresta.
enum Lent {
    /// Em um servidor de antes da 0.32.0, ou em uma sala.
    Never,
    /// Falta pedir: o servidor caiu, ou ainda não respondeu.
    Lost,
    Asked(Instant),
    Mine,
}

/// A rádio, no cartão ao lado dos servidores.
#[derive(Clone, Copy)]
pub struct Card<'a> {
    /// “Nome · Artista”.
    pub title: &'a str,
    /// A foto do robô que a toca. Em uma sala, não há um.
    pub face: Option<&'a iced::widget::image::Handle>,
    pub is_paused: bool,
    /// Fui eu que a liguei: posso voltar e pausar.
    pub is_mine: bool,
    /// Dá para pedir a próxima.
    pub skips: bool,
}

pub struct Station {
    radio: Radio,
    folder: PathBuf,
    spot: Spot,
    lent: Lent,
    /// O que dizer por ele, quando ele vier.
    unsaid: Vec<(i64, String)>,
    /// O que toca aqui, para a barra: só para mim, ou para a sala.
    air: Option<Air>,
    tap: Option<(Way, Tap)>,
    /// O que já se contou aos outros, e quem estava na sala.
    bill: Option<Bill>,
    heard_by: Vec<PeerId>,
    /// O servidor já mostrou a música. Se ela some, alguém parou a rádio.
    is_seen: bool,
    /// Toca só para mim.
    is_solo: bool,
    /// Quem pediu para ouvir pela transmissão. `None`: todos, se não há robô.
    listeners: Option<Vec<PublicKey>>,
    /// A janela dele está no ar.
    is_shared: bool,
    looked: Instant,
    /// O robô criado por este programa, e a chave de um que o servidor ainda não aceitou.
    booth: Option<Booth>,
    fresh: Option<(BotKey, Instant)>,
    /// A barra já toca para todos.
    is_public: bool,
    /// A última música de que se contou no chat, pelo código.
    told: String,
    /// A capa e a letra da música deste código, e de onde chegam.
    sleeve: Dressed,
    dressing: Option<Receiver<Dressed>>,
    /// Quando a de agora teria começado.
    began: Option<Instant>,
    /// Desde quando nada toca.
    quiet: Option<Instant>,
    /// Em que canal se fez cada pedido que ainda não teve resposta, e quem fez, na ordem.
    asked: VecDeque<(i64, PublicKey)>,
    /// De quem é cada música, pelo código, na ordem em que entraram.
    owners: VecDeque<(String, PublicKey)>,
    /// Interrompida: não volta. O que vier depois dela toca quando alguém pedir.
    halted: Option<Halted>,
    /// As que a última busca mostrou.
    shown: Vec<String>,
    /// A música que se vota, quem quer pular, e quem quer parar.
    votes: (String, [Vec<PublicKey>; 2]),
}

/// A música que se interrompeu.
struct Halted {
    song: String,
    /// O tocador já contou que está parado.
    is_quiet: bool,
}

/// O que se decide por votos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ballot {
    Skip = 0,
    Stop = 1,
}

/// Quantos votos pulam a música: mais da metade da chamada.
const fn majority(people: usize) -> usize {
    people / 2 + 1
}

impl Station {
    pub const fn is_shared(&self) -> bool {
        self.is_shared
    }

    /// `at`: o canal em que se pediu, onde vai a resposta. `who`: de quem a música vai ser.
    fn ask(&mut self, ask: Ask, at: i64, who: PublicKey) {
        self.radio.ask(ask);
        self.asked.push_back((at, who));
    }

    /// O que toca. Uma interrompida não conta: ela não volta.
    fn now(&self) -> Option<Now> {
        let State::On(now) = self.radio.state() else { return None };
        Some(now).filter(|now| now.song.id.is_some() && !now.has_ended() && self.halted.is_none())
    }

    /// Quem pediu a música de agora.
    fn is_owner(&self, who: PublicKey, now: &Now) -> bool {
        let song = now.song.id.as_deref().unwrap_or_default();
        self.owners.iter().find(|(id, _)| id == song).is_some_and(|(_, owner)| *owner == who)
    }

    /// Cala, e esquece onde estava. O tocador só sabe pausar: o resto é não o deixar continuar.
    fn halt(&mut self, now: &Now) {
        if now.playing {
            self.radio.order(Order::Pause);
        }
        let song = now.song.id.clone().unwrap_or_default();
        self.halted = Some(Halted { song, is_quiet: !now.playing });
        // Pedida de novo, conta outra vez que toca.
        self.told.clear();
        self.votes.1 = Default::default();
    }

    /// Volta a valer o que ele toca, quando for outra coisa.
    fn follow_halt(&mut self, now: &Now) {
        let song = now.song.id.as_deref().unwrap_or_default();
        if let Some(halted) = &mut self.halted {
            halted.is_quiet |= !now.playing;
            if halted.song != song || (halted.is_quiet && now.playing) {
                self.halted = None;
            }
        }
    }
}

impl App {
    /// A conversa do canal de voz em que estou: o servidor, o canal e a conversa.
    fn call_talk(&self) -> Option<(usize, PublicKey, i64, i64)> {
        let (index, voice) = self.voice_place()?;
        let state = &self.hubs.lives.get(index)?.state;
        let talk = state.voices.iter().find(|it| it.id == voice)?.talk.as_ref()?.id;
        Some((index, state.key?, voice, talk))
    }

    fn spot(&self) -> Option<Spot> {
        let Stage::Call(call) = &self.stage else { return None };
        if self.voice.is_none() {
            return Some(Spot::Room(call.since));
        }
        let (_, server, voice, talk) = self.call_talk()?;
        Some(Spot::Voice { server, voice, talk })
    }

    /// Quem pode o quê. Em uma sala, e em um servidor que não deixa escolher, o de sempre.
    fn radio_rules(&self) -> RadioRules {
        let index = self.call_talk().map(|it| it.0);
        let rules = index.and_then(|index| self.hubs.lives[index].state.rules.as_ref());
        rules.and_then(|it| it.radio_rules.clone()).unwrap_or_default()
    }

    fn radio_lets(&self, access: &Access, who: PublicKey) -> bool {
        if *access == Access::Everyone {
            return true;
        }
        let Some((index, ..)) = self.call_talk() else { return false };
        let mut members = self.hubs.lives[index].state.members.iter();
        members.find(|it| it.key == who).is_some_and(|it| access.lets(it.role, &it.grades))
    }

    /// O único canal de texto em que ela atende, se quem administra escolheu um.
    fn radio_room(&self) -> Option<i64> {
        let (index, ..) = self.call_talk()?;
        self.hubs.lives[index].state.rules.as_ref()?.radio_room()
    }

    /// Onde se conta o que é de todos da chamada: no canal da rádio ou, sem ele, na conversa dela.
    fn radio_place(&self) -> Option<i64> {
        match self.spot()? {
            Spot::Voice { talk, .. } => Some(self.radio_room().unwrap_or(talk)),
            Spot::Room(_) => Some(0),
        }
    }

    fn radio_says(&mut self, text: String) {
        if let Some(place) = self.radio_place() {
            self.radio_answers(place, text);
        }
    }

    /// Onde a pessoa escreveu. Pelo robô, se ele já está no servidor. Em um canal em que nem todos
    /// escrevem ele não entra: no da rádio, responde quem a ligou, e nos outros, a conversa da chamada.
    fn radio_answers(&mut self, at: i64, text: String) {
        let Some((index, server, voice, talk)) = self.call_talk() else {
            return self.say_in_room(text);
        };
        let channels = &self.hubs.lives[index].state.channels;
        let is_open = channels.iter().find(|it| it.id == at).is_some_and(|it| {
            matches!(it.access, None | Some(Access::Everyone))
                && matches!(it.mode, None | Some(Mode::Open))
                && it.circle.is_none()
                && it.locked.is_none()
                && it.slow.unwrap_or(0) == 0
        });
        let is_radio = self.radio_room() == Some(at);
        let at = if is_open || is_radio { at } else { talk };
        if let Some(station) = self.station.as_mut().filter(|_| is_open || !is_radio) {
            match (&station.lent, &station.booth) {
                (Lent::Mine, _) => {
                    let act = RadioAct::Say { channel: at, text };
                    self.hubs.lives[index].ask(nekoyobu_hub::Ask::Radio { voice, act });
                    return;
                }
                (Lent::Asked(_) | Lent::Lost, _) => {
                    station.unsaid.push((at, text));
                    return;
                }
                (Lent::Never, Some(booth)) => return booth.say(at, text),
                (Lent::Never, None) => {}
            }
        }
        self.post_in_hub(server, at, text, Vec::new(), None);
    }

    /// Os comandos escritos desde a última olhada, meus ou dos outros, na ordem em que chegaram ao
    /// servidor: é a ordem dos pedidos. Vale qualquer canal de texto dele, para quem está na minha chamada.
    fn read_talk(&mut self) {
        let inbox = std::mem::take(&mut self.radio_inbox);
        let lines = std::mem::take(&mut self.radio_lines);
        let Some((index, server, voice, talk)) = self.call_talk() else {
            self.radio_read = None;
            for line in &lines {
                self.radio_hears(line);
            }
            return;
        };
        let state = &self.hubs.lives[index].state;
        let place = (server, voice);
        // O que já estava escrito ao entrar não conta.
        let old = self.radio_read.take().filter(|it| it.place == place);
        let is_new = old.is_none();
        let mut read = old.unwrap_or_else(|| {
            let talks = state.voices.iter().filter_map(|it| it.talk.as_ref());
            let last = state.channels.iter().chain(talks).map(|it| it.last).max();
            Read { place, since: last.unwrap_or(0), done: HashSet::new() }
        });
        let shown = state.pages.values().flat_map(|it| &it.all);
        let shown = shown.filter(|it| it.id > read.since && it.post.text.starts_with('!'));
        let others = inbox.into_iter().filter(|it| it.0 == server).map(|it| it.1);
        let mut new: Vec<Line> = shown.map(Line::from).chain(others).collect();
        new.retain(|it| it.id > read.since && read.done.insert(it.id));
        new.sort_by_key(|it| it.id);
        let people = state.voices.iter().find(|it| it.id == voice).map(|it| &it.people);
        new.retain(|it| it.channel == talk || people.is_some_and(|all| all.contains(&it.author)));
        self.radio_read = Some(read);
        if is_new {
            self.retire_old_booths(index);
        }
        let room = self.radio_room();
        for line in new {
            if room.is_none_or(|room| room == line.channel) {
                self.radio_hears(&line);
            } else if wish(&line.text) == Some(Wish::Turn) && self.is_me(line.author) {
                self.radio_points(room, line.channel);
            }
        }
    }

    /// Os robôs que este computador criou na 0.31.0 dão lugar ao do servidor.
    fn retire_old_booths(&self, index: usize) {
        let live = &self.hubs.lives[index];
        let is_new = live.state.rules.as_ref().is_some_and(|it| it.radio_rules.is_some());
        let folder = self.store.as_ref().and_then(nekoyobu_storage::Store::folder);
        let (Some(server), Some(folder), true) = (live.state.key, folder, is_new) else { return };
        for seed in keys::take(&folder.join("Aeri"), server) {
            live.ask(nekoyobu_hub::Ask::RadioRetire(seed));
        }
    }

    fn is_me(&self, who: PublicKey) -> bool {
        self.identity.as_ref().is_some_and(|it| it.key() == who)
    }

    /// Diz a quem tentou ligá-la em outro lugar onde é.
    fn radio_points(&mut self, room: Option<i64>, at: i64) {
        let Some((index, ..)) = self.call_talk() else { return };
        let channel = room.and_then(|id| self.hubs.lives[index].state.channel(id));
        if let Some(name) = channel.map(|it| it.name.clone()) {
            self.radio_answers(at, (self.t().radio.elsewhere)(&name));
        }
    }

    fn radio_hears(&mut self, line: &Line) {
        let (who, at) = (line.author, line.channel);
        let Some(wish) = wish(&line.text) else { return };
        if self.blocked.iter().any(|(key, _)| *key == who) {
            return;
        }
        let is_mine = self.is_me(who);
        if wish == Wish::Turn && self.station.is_some() && self.controls_radio(who) {
            // Primeiro a resposta: depois, o robô já não é meu.
            self.radio_answers(at, self.t().radio.off.to_owned());
            self.close_radio();
        } else if wish == Wish::Turn && is_mine {
            self.open_radio(at);
        } else {
            self.radio_does(wish, who, is_mine, at);
        }
    }

    /// Quem ligou a rádio manda nela, e também quem a administração escolheu.
    fn controls_radio(&self, who: PublicKey) -> bool {
        let control = self.radio_rules().control;
        self.is_me(who) || control.is_some_and(|it| self.radio_lets(&it, who))
    }

    fn open_radio(&mut self, at: i64) {
        let Some(spot) = self.spot() else { return };
        let t = &self.t().radio;
        let is_taken = match self.call_talk() {
            None => self.room_radio.is_some(),
            Some((index, _, voice, _)) => {
                let state = &self.hubs.lives[index].state;
                // Um robô ligado em outro computador, como uma VPS, cuida dela: é ele quem responde.
                let name = state.voices.iter().find(|it| it.id == voice).map(|it| it.name.as_str());
                let keeps = |phrase: &str| {
                    let mut all = KEEPERS.iter().filter_map(|it| phrase.trim().strip_prefix(it));
                    all.any(|place| place.trim().is_empty() || Some(place.trim()) == name)
                };
                if state.members.iter().any(|it| it.made && it.online && keeps(&it.phrase)) {
                    return;
                }
                state.music(voice).is_some_and(|(it, _)| state.is_bot(it.by))
            }
        };
        // A de outra pessoa: uma por chamada.
        if is_taken {
            return self.radio_answers(at, t.already.to_owned());
        }
        let me = self.identity.as_ref().map(|it| it.key());
        if !me.is_some_and(|me| self.radio_lets(&self.radio_rules().start, me)) {
            return self.radio_answers(at, t.no_start.to_owned());
        }
        let folder = self.store.as_ref().and_then(nekoyobu_storage::Store::folder);
        let folder = folder.unwrap_or_else(|| std::env::temp_dir().join("nekoyobu-radio"));
        let radio = match Radio::open(&folder) {
            Ok(radio) => radio,
            Err(fault) => return self.radio_answers(at, (t.stopped)(fault.words(t))),
        };
        let index = self.call_talk().map(|it| it.0);
        let rules = index.and_then(|index| self.hubs.lives[index].state.rules.as_ref());
        let is_lent = rules.is_some_and(|it| it.radio_rules.is_some());
        self.station = Some(Station {
            radio,
            folder: folder.join("Aeri"),
            spot,
            lent: if is_lent { Lent::Lost } else { Lent::Never },
            unsaid: Vec::new(),
            air: None,
            tap: None,
            bill: None,
            heard_by: Vec::new(),
            is_seen: false,
            is_solo: false,
            listeners: Some(Vec::new()),
            is_shared: false,
            looked: Instant::now(),
            booth: None,
            fresh: None,
            is_public: false,
            told: String::new(),
            sleeve: Dressed::default(),
            dressing: None,
            began: None,
            quiet: None,
            asked: VecDeque::new(),
            owners: VecDeque::new(),
            halted: None,
            shown: Vec::new(),
            votes: Default::default(),
        });
        let mut words = t.on.to_owned();
        if let Some(index) = index.filter(|_| !is_lent) {
            self.find_booth(index);
            let has_one = |it: &Station| it.booth.is_some() || it.fresh.is_some();
            if !self.station.as_ref().is_some_and(has_one) {
                // Já ao ligar, e não só quando não der certo.
                words = format!("{words}\n{}", self.t().radio.needs_staff);
            }
        }
        self.follow_lent();
        self.radio_answers(at, words);
    }

    /// O robô deste servidor, que é de antes da 0.32.0. Quem o administra cria um na primeira vez.
    fn find_booth(&mut self, index: usize) {
        let place = self.place_of(index);
        let (Some(station), Some(place)) = (&mut self.station, place) else { return };
        let Spot::Voice { server, voice, .. } = station.spot else { return };
        let state = &self.hubs.lives[index].state;
        let is_member = |key: &BotKey| {
            let key = key.key().map(|it| it.public());
            state.members.iter().any(|it| it.made && Some(it.key) == key)
        };
        if let Some(key) = keys::find(&station.folder, server).filter(is_member) {
            let process = station.radio.process();
            station.booth = Some(Booth::open(place, key, voice, process));
            return;
        }
        if state.role < Role::Admin {
            return;
        }
        let Ok(seed) = Key::random_seed() else { return };
        let key = BotKey { address: place.to_string(), server, seed };
        let Some(public) = key.key().map(|it| it.public()) else { return };
        if keys::save(&station.folder, &key).is_ok() {
            let grades = Vec::new();
            self.hubs.lives[index].ask(nekoyobu_hub::Ask::NewBot {
                key: public,
                name: NAME.into(),
                grades,
            });
            station.fresh = Some((key, Instant::now()));
        }
    }

    /// Pede o robô do servidor, e de novo depois de uma queda. Falso se ele não vem.
    fn follow_lent(&mut self) -> bool {
        let Some((index, _, voice, _)) = self.call_talk() else { return true };
        let Some(station) = &mut self.station else { return true };
        let live = &self.hubs.lives[index];
        let is_open = live.state.phase == nekoyobu_hub::Phase::Open;
        match station.lent {
            Lent::Never => {}
            _ if !is_open => {
                (station.lent, station.is_seen, station.bill) = (Lent::Lost, false, None);
            }
            Lent::Lost => {
                live.ask(nekoyobu_hub::Ask::Radio { voice, act: RadioAct::Take });
                station.lent = Lent::Asked(Instant::now());
            }
            Lent::Asked(since) => return since.elapsed() < ACCEPTS,
            Lent::Mine => {}
        }
        true
    }

    /// O servidor respondeu se empresta o robô.
    pub(super) fn radio_lent(&mut self, voice: i64, why: Option<Trouble>) {
        let Some(station) = &mut self.station else { return };
        let is_it = matches!(station.spot, Spot::Voice { voice: at, .. } if at == voice);
        if !is_it || !matches!(station.lent, Lent::Asked(_)) {
            return;
        }
        let Some(why) = why else {
            station.lent = Lent::Mine;
            for (at, text) in std::mem::take(&mut station.unsaid) {
                self.radio_answers(at, text);
            }
            return;
        };
        self.close_radio();
        let t = &self.t().radio;
        self.radio_says(match why {
            Trouble::Full => t.already.to_owned(),
            Trouble::NotAllowed => t.no_start.to_owned(),
            _ => (t.stopped)(t.refused),
        });
    }

    /// O que ela toca só para mim, ou para a sala.
    pub(super) fn radio_air(&self) -> Option<&Air> {
        self.station.as_ref()?.air.as_ref()
    }

    /// Pelo servidor, alguém do canal clicou em pular.
    pub(super) fn radio_skipped(&mut self, voice: i64, who: PublicKey) {
        let spot = self.station.as_ref().map(|it| it.spot);
        if matches!(spot, Some(Spot::Voice { voice: at, .. }) if at == voice) {
            self.radio_skip(who);
        }
    }

    /// Alguém quer pular, pela barra.
    pub(super) fn radio_skip(&mut self, who: PublicKey) {
        self.skip_song(who, None);
    }

    pub(super) fn skip_my_radio(&mut self) {
        if let Some(me) = self.identity.as_ref().map(|it| it.key()) {
            self.skip_song(me, None);
        }
    }

    /// Pausa a que eu liguei, ou continua, pelo cartão.
    pub(super) fn pause_my_radio(&mut self) {
        let me = self.identity.as_ref().map(|it| it.key());
        if let Some((me, at)) = me.zip(self.radio_place()) {
            self.radio_does(Wish::Pause, me, true, at);
        }
    }

    /// Volta ao começo da música, ou à anterior: quem decide é o tocador.
    pub(super) fn back_my_radio(&self) {
        if let Some(station) = self.station.as_ref().filter(|it| it.now().is_some()) {
            station.radio.order(Order::Back);
        }
    }

    /// O que a rádio toca onde estou, para o cartão ao lado dos servidores. Pausada, só para quem a ligou: os
    /// outros não têm como continuar.
    pub(super) fn radio_card(&self) -> Option<Card<'_>> {
        let Heard { music, source, .. } = self.playing_here()?;
        let is_paused = music.is_paused();
        let is_mine = match source {
            Source::Hub(_, voice) => self.is_my_radio(voice),
            Source::Mine => true,
            Source::Peer(_) => false,
        };
        // A minha, interrompida, não volta.
        let is_over =
            is_mine && self.station.as_ref().is_some_and(|station| station.now().is_none());
        if is_over || (is_paused && !is_mine) {
            return None;
        }
        let face = match source {
            Source::Hub(..) => self.portraits.of_member(music.by),
            Source::Mine | Source::Peer(_) => None,
        };
        Some(Card { title: &music.title, face, is_paused, is_mine, skips: music.skips })
    }

    /// Fui eu quem ligou a rádio que toca neste canal.
    pub(super) fn is_my_radio(&self, voice: i64) -> bool {
        let spot = self.station.as_ref().map(|it| it.spot);
        matches!(spot, Some(Spot::Voice { voice: at, .. }) if at == voice)
    }

    /// Desliga a minha, pela barra.
    pub(super) fn stop_my_radio(&mut self) {
        if self.station.is_some() {
            self.radio_says(self.t().radio.off.to_owned());
            self.close_radio();
        }
    }

    pub(super) fn close_radio(&mut self) {
        let Some(station) = self.station.take() else { return };
        if let (Lent::Mine | Lent::Asked(_), Spot::Voice { server, voice, .. }) =
            (&station.lent, station.spot)
        {
            let live = self.hubs.lives.iter().find(|it| it.state.key == Some(server));
            if let Some(live) = live {
                live.ask(nekoyobu_hub::Ask::Radio { voice, act: RadioAct::Leave });
            }
        }
        if station.spot == self.spot().unwrap_or(station.spot)
            && matches!(station.spot, Spot::Room(_))
            && station.is_public
        {
            self.with_room(|room| room.radio(None, RadioNote::Over));
        }
        if let Stage::Call(call) = &mut self.stage {
            // Se a pessoa já trocou por outra tela, ela continua.
            let sound = call.sharing().map(|it| it.choice.sound.clone());
            if sound == Some(Sound::Programs(vec![station.radio.process()])) {
                call.stop_sharing();
            }
            call.room().set_audience(None);
        }
        self.refresh_tiles();
    }

    fn radio_does(&mut self, wish: Wish, who: PublicKey, is_mine: bool, at: i64) {
        let Some(station) = &self.station else { return };
        let is_public = station.is_public || station.listeners.is_none();
        // Só para quem está no computador que toca.
        let is_personal = matches!(wish, Wish::Join | Wish::JoinGroup | Wish::Leave);
        let is_order = matches!(
            wish,
            Wish::Turn | Wish::Join | Wish::JoinGroup | Wish::Leave | Wish::Volume(_) | Wish::Pause
        );
        // Quem ligou a rádio é quem manda nela. Os outros pedem músicas, quando ela toca para todos.
        let is_ok = is_mine || (!is_personal && self.controls_radio(who));
        if !is_ok && !is_order && is_public && !self.radio_lets(&self.radio_rules().ask, who) {
            return self.radio_answers(at, self.t().radio.no_ask.to_owned());
        }
        if !is_ok && (is_order || !is_public) {
            let name = self.identity.as_ref().and_then(|it| self.known_name(it.key()));
            let name = name.unwrap_or_else(|| self.settings.interface.nickname.clone());
            let t = &self.t().radio;
            let words = if is_order { (t.only_owner)(&name) } else { t.not_yet.to_owned() };
            self.radio_answers(at, words);
            return;
        }
        match wish {
            Wish::Next => return self.skip_song(who, Some(at)),
            Wish::Stop => return self.stop_song(who, Some(at)),
            _ => {}
        }
        let t = &self.t().radio;
        let Some(station) = &mut self.station else { return };
        let now = match station.radio.state() {
            State::On(now) => now,
            _ => Now::default(),
        };
        let has_booth = station.booth.is_some()
            || station.fresh.is_some()
            || !matches!(station.lent, Lent::Never)
            || matches!(station.spot, Spot::Room(_));
        let is_full = now.up_next.len() >= MOST;
        let mut reply = String::new();
        match wish {
            Wish::Turn | Wish::Stop | Wish::Next => return,
            Wish::Volume(percent) => station.radio.order(Order::Volume(percent)),
            Wish::Join if station.is_public => reply = t.is_public.to_owned(),
            Wish::Join => station.is_solo = true,
            Wish::JoinGroup if has_booth => {
                station.is_public = true;
                station.listeners = Some(Vec::new());
                station.is_solo = false;
                station.radio.set_aloud(false);
            }
            Wish::JoinGroup => {
                station.listeners = None;
                station.is_solo = false;
                station.radio.set_aloud(true);
                reply = t.watch.to_owned();
            }
            Wish::Leave => {
                station.is_solo = false;
                station.radio.set_aloud(false);
            }
            Wish::Play(_) | Wish::Find(_) | Wish::Pick(_) if is_full => {
                reply = t.full.to_owned();
            }
            Wish::Play(id) => station.ask(Ask::Song(id), at, who),
            Wish::Find(words) => station.ask(Ask::Find(words), at, who),
            Wish::Look(words) => station.ask(Ask::Look(words), at, who),
            Wish::Pick(number) => match station.shown.get(number - 1).cloned() {
                Some(id) => station.ask(Ask::Song(id), at, who),
                None => reply = t.no_choice.to_owned(),
            },
            Wish::BadLink => {
                reply = t.how.to_owned();
            }
            // Uma interrompida não volta. Se há outra na fila, é ela que toca.
            Wish::Pause if station.halted.is_some() && now.up_next.is_empty() => {
                reply = t.quiet.to_owned();
            }
            Wish::Pause if station.halted.is_some() => station.radio.order(Order::Next),
            Wish::Pause => station.radio.order(Order::Pause),
            Wish::Queue if now.up_next.is_empty() => reply = t.empty.to_owned(),
            Wish::Queue => {
                let all = now.up_next.iter().take(10).enumerate();
                let lines = all.map(|(at, it)| format!("{}. {}", at + 1, named(it)));
                reply = lines.collect::<Vec<_>>().join("\n");
            }
        }
        let is_silent = !is_public && !station.is_public && !station.is_solo;
        if is_silent && reply.is_empty() && matches!(station.radio.state(), State::On(_)) {
            reply = t.nobody.to_owned();
        }
        // Vale só para a janela da rádio: uma tela que a pessoa mostre é de todos.
        if let Some(listeners) = station.is_shared.then(|| station.listeners.clone()) {
            self.with_room(|room| room.set_audience(listeners));
        }
        if !reply.is_empty() {
            self.radio_answers(at, reply);
        }
    }

    /// Várias vezes por segundo, durante a chamada.
    pub(super) fn follow_radio(&mut self) {
        self.read_talk();
        let Some(station) = &self.station else { return };
        if self.spot() != Some(station.spot) {
            self.close_radio();
            return;
        }
        if !self.follow_lent() {
            self.close_radio();
            let t = &self.t().radio;
            self.radio_says((t.stopped)(t.refused));
            return;
        }
        let Some(station) = &self.station else { return };
        let state = station.radio.state();
        if let State::Over(why) = state {
            self.close_radio();
            let t = &self.t().radio;
            self.radio_says((t.stopped)(why.words(t)));
            return;
        }
        let State::On(now) = state else { return };
        let Some(station) = &mut self.station else { return };
        station.follow_halt(&now);
        let quiet = *station.quiet.get_or_insert_with(Instant::now);
        if now.playing {
            station.quiet = None;
        } else if quiet.elapsed() > IDLE {
            self.radio_says(self.t().radio.off.to_owned());
            self.close_radio();
            return;
        }
        self.dress(&now);
        self.follow_booth(&now);
        self.follow_air(&now);
        self.follow_search();
        let Some(station) = &self.station else { return };
        // Sem ninguém para ouvir por ela, a janela não vai ao ar.
        if station.listeners.as_ref().is_none_or(|it| !it.is_empty()) || station.is_shared {
            self.share_radio();
        }
        let Some(station) = &mut self.station else { return };
        let id = now.song.id.clone().unwrap_or_default();
        if station.votes.0 != id {
            station.votes = (id.clone(), Default::default());
            // As de antes já tocaram.
            let at = station.owners.iter().position(|(song, _)| *song == id);
            station.owners.drain(..at.unwrap_or(0));
        }
        let is_heard = now.playing && station.halted.is_none();
        if is_heard && !now.song.title.is_empty() && station.told != id {
            station.told = id;
            self.radio_says(announced(&now.song));
        }
        for what in [Ballot::Skip, Ballot::Stop] {
            self.count_votes(what, None);
        }
    }

    /// Procura a capa e a letra de cada música nova, e acompanha em que ponto ela está.
    fn dress(&mut self, now: &Now) {
        let Some(station) = &mut self.station else { return };
        if let Some(found) = station.dressing.as_ref().and_then(|it| it.try_recv().ok()) {
            (station.sleeve, station.dressing) = (found, None);
        }
        let began = Instant::now().checked_sub(Duration::from_millis(now.at()));
        let id = now.song.id.clone().unwrap_or_default();
        let is_near = station.began.zip(began).is_some_and(|(old, new)| {
            old.max(new).duration_since(old.min(new)) < DRIFT && station.sleeve.0 == id
        });
        if !now.playing {
            station.began = None;
        } else if !is_near {
            station.began = began;
        }
        // A duração chega um instante depois do nome.
        if id.is_empty() || station.sleeve.0 == id || now.duration == 0 {
            return;
        }
        station.sleeve = (id.clone(), Sleeve::default());
        let ((tell, found), song, lasts) = (channel(), now.song.clone(), now.duration);
        station.dressing = Some(found);
        std::thread::spawn(move || {
            let reader = nekoyobu_links::Reader::default();
            let mut sleeve = Sleeve::default();
            let cover = song.cover_url.as_deref().and_then(|it| small(&reader.picture(it)?));
            if let Some(cover) = cover {
                sleeve.set_cover(&cover);
            }
            let album = song.album.as_deref().unwrap_or_default();
            let verses = reader.verses((&song.title, &song.artist, album), lasts);
            let verse = |it: nekoyobu_links::Verse| Verse(it.at, it.ends, it.pieces);
            sleeve.verses = verses.unwrap_or_default().into_iter().map(verse).collect();
            let _ = tell.send((id, sleeve.fitting()));
        });
    }

    /// O que a barra mostra, e para onde vai o som: pelo robô do servidor, direto a cada um da sala, ou só
    /// para mim.
    fn follow_air(&mut self, now: &Now) {
        let index = self.call_talk().map(|it| it.0);
        let me = self.identity.as_ref().map(|it| it.key());
        let Stage::Call(call) = &self.stage else { return };
        let Some(station) = &mut self.station else { return };
        let way = match (station.spot, &station.lent) {
            (Spot::Room(_), _) if station.is_public => Some(Way::Room),
            (Spot::Voice { voice, .. }, Lent::Mine) if station.is_public => Some(Way::Lent(voice)),
            _ => station.is_solo.then_some(Way::Mine),
        };
        // Sem música, não há o que mostrar.
        let has_song = now.song.id.is_some() && !now.song.title.is_empty();
        let (Some(way), Some(me), true) = (way, me, has_song) else {
            if way.is_none() {
                (station.air, station.tap, station.bill) = (None, None, None);
            }
            return;
        };
        let bill = bill_of(station, now);
        let is_changed = station.bill.as_ref() != Some(&bill);
        let voice = if let Way::Lent(voice) = way { voice } else { 0 };
        let mut music = Music {
            voice,
            by: me,
            title: bill.title.clone(),
            sha256: String::new(),
            size: 0,
            lasts: 0,
            at: 0,
            live: true,
            next: bill.next.clone(),
            skips: true,
            sleeve: Some(bill.sleeve()),
        };
        match (way, index.map(|index| &self.hubs.lives[index])) {
            (Way::Lent(voice), Some(live)) => {
                station.air = None;
                let bot = live.state.rules.as_ref().and_then(|it| it.radio_bot);
                let is_shown = live.state.music(voice).is_some_and(|(it, _)| Some(it.by) == bot);
                if station.is_seen && !is_shown {
                    // Alguém que cuida do servidor a parou.
                    self.radio_says(self.t().radio.off.to_owned());
                    self.close_radio();
                    return;
                }
                station.is_seen |= is_shown;
                if is_changed {
                    let act = RadioAct::Play(Box::new(music));
                    live.ask(nekoyobu_hub::Ask::Radio { voice, act });
                }
            }
            _ => {
                if is_changed || station.air.is_none() {
                    let old = station.air.take();
                    let mut air = Air::new(music.clone());
                    if let Some(old) = old {
                        air.stream = old.stream;
                    }
                    station.air = Some(air);
                }
                if way == Way::Room {
                    let people: Vec<_> = call.snapshot.people.iter().map(|it| it.id).collect();
                    let mut text = serde_json::to_string(&music).unwrap_or_default();
                    if text.len() > MOST_BILL {
                        if let Some(sleeve) = &mut music.sleeve {
                            sleeve.verses.clear();
                        }
                        text = serde_json::to_string(&music).unwrap_or_default();
                    }
                    let tell = |to| call.room().radio(to, RadioNote::Bill(text.clone()));
                    if is_changed {
                        tell(None);
                    } else {
                        // Quem acabou de chegar.
                        let new = people.iter().filter(|it| !station.heard_by.contains(it));
                        new.for_each(|it| tell(Some(*it)));
                    }
                    station.heard_by = people;
                }
            }
        }
        station.bill = Some(bill);
        if station.tap.as_ref().is_some_and(|it| it.0 == way) {
            return;
        }
        let process = station.radio.process();
        let stream = station.air.as_ref().map(|it| it.stream.clone());
        let tap = match (way, index) {
            (Way::Lent(voice), Some(index)) => {
                let Some(send) = self.hubs.lives[index].messenger() else { return };
                Tap::open(process, move |piece: Piece| {
                    let act = RadioAct::Sound(piece.write());
                    send(nekoyobu_hub::Ask::Radio { voice, act });
                })
            }
            (Way::Room, _) => {
                let send = call.room().antenna();
                Tap::open(process, move |piece: Piece| {
                    send(RadioNote::Sound(piece.write()));
                    if let Some(stream) = &stream {
                        piece.pour(stream);
                    }
                })
            }
            _ => Tap::open(process, move |piece: Piece| {
                if let Some(stream) = &stream {
                    piece.pour(stream);
                }
            }),
        };
        match tap {
            Some(tap) => station.tap = Some((way, tap)),
            None => {
                self.close_radio();
                let t = &self.t().radio;
                self.radio_says((t.stopped)(t.no_sound));
            }
        }
    }

    fn follow_booth(&mut self, now: &Now) {
        let index = self.call_talk().map(|(index, ..)| index);
        let place = index.and_then(|index| self.place_of(index));
        let Some(station) = &mut self.station else { return };
        if let (Some((key, since)), Some(index), Some(place)) = (&station.fresh, index, place) {
            let public = key.key().map(|it| it.public());
            let members = &self.hubs.lives[index].state.members;
            if members.iter().any(|it| Some(it.key) == public) {
                let process = station.radio.process();
                let Spot::Voice { voice, .. } = station.spot else { return };
                station.booth = Some(Booth::open(place, key.clone(), voice, process));
                station.fresh = None;
            } else if since.elapsed() > ACCEPTS {
                (station.fresh, station.is_public) = (None, false);
                let t = &self.t().radio;
                self.radio_says((t.stopped)(t.refused));
                return;
            }
        }
        let Some(booth) = station.booth.as_ref().filter(|_| station.is_public) else { return };
        if !now.song.title.is_empty() {
            booth.play(bill_of(station, now));
        }
        match booth.news() {
            Some(News::Skip(who)) => self.skip_song(who, None),
            Some(News::Over(why)) => {
                station.booth = None;
                self.close_radio();
                let t = &self.t().radio;
                let off = || t.off.to_owned();
                self.radio_says(why.map_or_else(off, |it| (t.stopped)(it.words(t))));
            }
            None => {}
        }
    }

    /// Alguém da chamada quer pular a música de agora. `at`: onde escreveu, se não foi pela barra. Sem
    /// nenhuma depois, é o mesmo que parar.
    fn skip_song(&mut self, who: PublicKey, at: Option<i64>) {
        let Some(station) = &self.station else { return };
        let State::On(player) = station.radio.state() else { return };
        if player.up_next.is_empty() {
            return self.stop_song(who, at);
        }
        if station.now().is_none() {
            // Parada, com outras esperando: segue para a próxima.
            if self.radio_lets(&self.radio_rules().ask, who) || self.controls_radio(who) {
                self.decide(Ballot::Skip);
            }
            return;
        }
        self.choose(Ballot::Skip, who, at);
    }

    /// Quem pediu a música a interrompe na hora. Os outros votam. A rádio continua ligada.
    fn stop_song(&mut self, who: PublicKey, at: Option<i64>) {
        let Some(station) = &self.station else { return };
        let Some(now) = station.now() else {
            if let Some(at) = at {
                self.radio_answers(at, self.t().radio.quiet.to_owned());
            }
            return;
        };
        let is_alone = !station.is_public && station.listeners.is_some();
        if station.is_owner(who, &now) || is_alone {
            let words = self.decide(Ballot::Stop);
            self.tell_of(words, at);
            return;
        }
        self.choose(Ballot::Stop, who, at);
    }

    /// Pelos votos ou, se a administração não os quis, por quem controla a rádio.
    fn choose(&mut self, what: Ballot, who: PublicKey, at: Option<i64>) {
        let rules = self.radio_rules();
        if rules.votes {
            if self.radio_lets(&rules.ask, who) || self.controls_radio(who) {
                self.vote(what, who, at);
            }
        } else if self.controls_radio(who) {
            let words = self.decide(what);
            self.radio_says(words);
        } else if let Some(at) = at {
            self.radio_answers(at, self.t().radio.no_skip.to_owned());
        }
    }

    /// Faz, e devolve o que contar.
    fn decide(&mut self, what: Ballot) -> String {
        if let Some(station) = &mut self.station {
            station.votes.1 = Default::default();
            match (what, station.now()) {
                (Ballot::Skip, _) => station.radio.order(Order::Next),
                (Ballot::Stop, Some(now)) => station.halt(&now),
                (Ballot::Stop, None) => {}
            }
        }
        let t = &self.t().radio;
        if what == Ballot::Skip { t.skipped } else { t.silenced }.to_owned()
    }

    /// A todos da chamada, e também a quem escreveu de outro canal.
    fn tell_of(&mut self, words: String, at: Option<i64>) {
        if let Some(at) = at.filter(|at| Some(*at) != self.radio_place()) {
            self.radio_answers(at, words.clone());
        }
        self.radio_says(words);
    }

    fn vote(&mut self, what: Ballot, who: PublicKey, at: Option<i64>) {
        let Some(station) = &mut self.station else { return };
        let votes = &mut station.votes.1[what as usize];
        if !votes.contains(&who) {
            votes.push(who);
            self.count_votes(what, Some(at));
        }
    }

    /// Só contam os que estão na chamada agora. Se alguém sai, a conta muda. `voted`: houve
    /// um voto, e onde. A conta aparece para todos, e também para quem votou de outro canal.
    fn count_votes(&mut self, what: Ballot, voted: Option<Option<i64>>) {
        let people: Vec<PublicKey> = if let Some((index, _, voice, _)) = self.call_talk() {
            let state = &self.hubs.lives[index].state;
            let people = state.voices.iter().find(|it| it.id == voice).map(|it| &it.people);
            people.into_iter().flatten().filter(|it| !state.is_bot(**it)).copied().collect()
        } else {
            let Stage::Call(call) = &self.stage else { return };
            let me = self.identity.as_ref().map(|it| it.key());
            let others = call.snapshot.people.iter().map(|it| voter(it.id, it.identity));
            others.chain(me).collect()
        };
        let Some(station) = &self.station else { return };
        let count = station.votes.1[what as usize].iter().filter(|it| people.contains(it)).count();
        let needed = majority(people.len());
        let words = if count >= needed {
            self.decide(what)
        } else if voted.is_some() {
            let t = &self.t().radio;
            let ask = if what == Ballot::Skip { t.vote } else { t.vote_stop };
            ask(&count.to_string(), &needed.to_string())
        } else {
            return;
        };
        self.tell_of(words, voted.flatten());
    }

    fn follow_search(&mut self) {
        let place = self.radio_place();
        let t = &self.t().radio;
        let Some(station) = &mut self.station else { return };
        let Some(found) = station.radio.found() else { return };
        let talk = if let Spot::Voice { talk, .. } = station.spot { talk } else { 0 };
        let (at, who) = station.asked.pop_front().map_or((talk, None), |(at, who)| (at, Some(who)));
        if let (Found::Queued(_, song), Some(who)) = (&found, who)
            && let Some(id) = &song.id
        {
            station.owners.push_back((id.clone(), who));
        }
        let reply = match found {
            Found::Silent => t.silent.to_owned(),
            Found::Nothing => t.nothing.to_owned(),
            // A que já toca é contada na chamada quando começa.
            Found::Queued(0, _) if Some(at) == place => return,
            Found::Queued(0, song) => announced(&song),
            Found::Queued(place, song) => (t.queued)(&place.to_string(), &named(&song)),
            Found::Listed(songs) => {
                let songs: Vec<_> = songs.into_iter().take(5).collect();
                let line = |(place, it): (usize, &nekoyobu_links::Song)| {
                    format!("{}. {} · {}", place + 1, it.title, it.about)
                };
                let lines: Vec<_> = songs.iter().enumerate().map(line).collect();
                station.shown = songs.into_iter().map(|it| it.id).collect();
                format!("{}\n{}", lines.join("\n"), t.choose)
            }
        };
        self.radio_answers(at, reply);
    }

    /// Põe a janela dele no ar, uma vez. Se a pessoa trocar por outra tela, só a rádio por ela sai.
    fn share_radio(&mut self) {
        let (Some(station), Stage::Call(call)) = (&mut self.station, &mut self.stage) else {
            return;
        };
        let sound = Sound::Programs(vec![station.radio.process()]);
        let is_mine = call.sharing().is_some_and(|it| it.choice.sound == sound);
        if station.is_shared {
            let is_empty = station.listeners.as_ref().is_some_and(Vec::is_empty);
            if is_mine && !is_empty {
                return;
            }
            // Ninguém mais ouve por ela, ou a pessoa quis mostrar outra coisa.
            if is_mine {
                call.stop_sharing();
            }
            (station.is_shared, station.listeners) = (false, Some(Vec::new()));
            call.room().set_audience(None);
            self.refresh_tiles();
            return;
        }
        if station.looked.elapsed() < LOOKS {
            return;
        }
        station.looked = Instant::now();
        // Uma tela que a pessoa já mostra fica.
        if call.sharing().is_some() {
            station.listeners = Some(Vec::new());
            self.radio_says(self.t().radio.sharing.to_owned());
            return;
        }
        let process = Some(station.radio.process());
        let Some(source) = nekoyobu_video::list().into_iter().find(|it| it.process == process)
        else {
            return;
        };
        station.is_shared = true;
        call.room().set_audience(station.listeners.clone());
        let video = &self.settings.video;
        call.share(Choice {
            source,
            region: None,
            quality: QUALITY,
            format: video.format,
            device: Device::Automatic,
            sound,
            upload: video.upload * 1_000_000,
            bitrate: BITRATE,
            picture: None,
            veil: None,
        });
        self.refresh_tiles();
    }
}

fn bill_of(station: &Station, now: &Now) -> Bill {
    let is_told = now.song.id.as_ref() == Some(&station.sleeve.0);
    let sleeve = if is_told { station.sleeve.1.clone() } else { Sleeve::default() };
    let at = if now.playing { 0 } else { now.at() };
    Bill {
        title: named(&now.song),
        next: now.up_next.iter().map(named).collect(),
        sleeve: Sleeve { at, paused: !now.playing, ..sleeve },
        began: station.began,
    }
}

/// O meio da capa, pequeno, como vai a quem ouve.
fn small(cover: &[u8]) -> Option<Vec<u8>> {
    let mut reader = ImageReader::new(Cursor::new(cover)).with_guessed_format().ok()?;
    reader.limits(pictures::limits());
    let cover = reader.decode().ok()?;
    let side = cover.width().min(cover.height());
    let corner = ((cover.width() - side) / 2, (cover.height() - side) / 2);
    let cover = cover.crop_imm(corner.0, corner.1, side, side).thumbnail_exact(COVER, COVER);
    // Escrita em base64, ela cresce um terço.
    pictures::jpeg(&cover.into_rgba8(), Sleeve::MOST_COVER / 4 * 3)
}

fn announced(song: &crate::radio::Song) -> String {
    match song.artist.as_str() {
        "" => format!("♪ **{}**", song.title),
        artist => format!("♪ **{}** · {artist}", song.title),
    }
}

fn named(song: &crate::radio::Song) -> String {
    match song.artist.as_str() {
        "" => song.title.clone(),
        artist => format!("{} · {artist}", song.title),
    }
}
