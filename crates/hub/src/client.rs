//! O lado de quem entra: mantém a ligação, junta o que chega e insiste quando ela cai.

use nekoyobu_clock::stir;
use std::collections::HashMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use aws_lc_rs::digest::{Context, SHA256};
use nekoyobu_protocol::{Linked, Mood, PublicKey, Roster};

use crate::doors::{Circles, Proposal};
use crate::extra::{Category, line_up, move_room};
use crate::justice::{Order, Sentence};
use crate::line::Packet;
use crate::lines::{Borrowed, borrow};
use crate::{
    Address, Ask, Attached, Bell, Brief, Channel, Doing, Edit, Face, Grade, Hello, Invitation, Key,
    Letter, Likeness, Limits, Line, Member, Music, Piece, Post, Power, Purpose, Record, Refusal,
    Report, Rest, Result, Role, Rules, Said, Shout, Sign, Sound, Stream, Tell, Trouble, VERSION,
    VoiceChannel, connect, sha256,
};

/// Espera antes de cada nova tentativa.
const RETRY: [u64; 5] = [1, 2, 5, 10, 30];
/// De quanto em quanto tempo confere os prazos, sem nada para fazer.
const TURN: Duration = Duration::from_secs(5);
const PING: Duration = Duration::from_secs(20);
/// Cochilando, quem diz quando dar sinal é o despertador do celular.
const NAPS: Duration = Duration::from_secs(5 * 60);
const NAP_TURN: Duration = Duration::from_secs(60);
/// Sem ouvir nada por este tempo, a ligação caiu sem avisar.
const SILENCE: Duration = Duration::from_secs(50);
const ANSWER: Duration = Duration::from_secs(6);
/// De quanto em quanto se olha, esperando uma resposta com pressa.
const SOON: Duration = Duration::from_secs(1);
/// Quem parou de escrever some depois disto. O programa dela avisa de novo a cada [`TYPING`] / 2.
pub const TYPING: Duration = Duration::from_secs(6);
/// Pedaço de um arquivo.
const PIECE: usize = 256 * 1024;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Connecting,
    /// Falta um administrador aceitar.
    Waiting,
    /// Este computador é novo para o servidor: falta o código da segunda verificação.
    Guarded,
    Open,
    /// Caiu, e está tentando voltar.
    Lost,
    Refused(Refusal),
    /// A minha conta não pode mais ser usada neste computador.
    Unlinked,
    /// Ela entrou em outro computador depois deste.
    Elsewhere,
    /// Neste endereço há agora outro servidor, com outra chave.
    Changed,
}

impl Phase {
    /// Não adianta tentar de novo.
    pub const fn is_over(self) -> bool {
        matches!(self, Self::Refused(_) | Self::Unlinked | Self::Elsewhere | Self::Changed)
    }
}

/// Um canal já aberto aqui.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pages {
    /// Da mais antiga à mais nova.
    pub all: Vec<Said>,
    /// Há outras antes destas.
    pub more: bool,
    pub ready: bool,
}

impl Pages {
    /// Entre a última que li e a mais antiga daqui, se faltam algumas.
    pub fn unread_before(&self, seen: i64) -> Option<(i64, i64)> {
        let first = self.all.first().filter(|first| self.more && first.id > seen)?;
        Some((seen, first.id))
    }
}

#[derive(Debug, Clone, Default)]
pub struct State {
    /// Ver [`Phase::Unlinked`]. Quem recebe confere se foi mesmo a conta que a fez.
    pub unlinked: Option<Roster>,
    /// Muda junto com qualquer outra coisa aqui, para quem desenha saber quando copiar.
    pub version: u64,
    pub phase: Phase,
    /// Da última vez, nada respondeu neste endereço.
    pub is_silent: bool,
    /// O programa voltou de um cochilo, e isto é o que se sabia antes: a ligação está sendo refeita.
    pub renews: bool,
    pub server: String,
    /// Versão do programa que hospeda.
    pub running: String,
    pub key: Option<PublicKey>,
    pub role: Role,
    pub limits: Option<Limits>,
    pub channels: Vec<Channel>,
    /// Vazio também em um servidor de antes deles.
    pub voices: Vec<VoiceChannel>,
    pub grades: Vec<Grade>,
    /// A imagem do servidor.
    pub image: Option<Face>,
    /// As largas, dele e dos canais.
    pub signs: Vec<(Sign, Face)>,
    /// Só a quem pode desbloquear.
    pub banned: Vec<Member>,
    /// Se quem chega precisa ser aceito. `None` em um servidor de antes da 0.14.2.
    pub approval: Option<bool>,
    /// O servidor repassa a voz quando a ligação direta não se forma.
    pub relay: bool,
    /// `None` em um servidor de antes da 0.16.0.
    pub rules: Option<Rules>,
    /// As senhas de reserva, logo depois de ligar a segunda verificação.
    pub spare: Vec<String>,
    /// O registro da administração, do mais novo ao mais antigo, e se há outros. `None` até pedir.
    pub log: Option<(Vec<Record>, bool)>,
    /// O canal de voz em que estou, e o meu bilhete. Conta de novo quando a ligação volta.
    pub voice: Option<(i64, String, Doing)>,
    pub members: Vec<Member>,
    pub waiting: Vec<Member>,
    pub pages: HashMap<i64, Pages>,
    /// A última que li em cada canal, em qualquer dispositivo. `None`: o servidor não guarda isso.
    pub reads: Option<HashMap<i64, i64>>,
    /// De cada canal, quantas mensagens de outras pessoas há entre estas duas, sem contá-las.
    pub counted: HashMap<i64, (i64, i64, u32)>,
    pub found: Option<(String, Vec<Said>)>,
    /// Há outras mais antigas.
    pub found_more: bool,
    /// Os textos que esta mensagem já teve, da última que se quis ver.
    pub edits: Option<(i64, Vec<Edit>)>,
    /// As fixadas de cada canal que se quis ver.
    pub pins: HashMap<i64, Vec<Said>>,
    /// Os sons do grupo.
    pub sounds: Vec<Sound>,
    /// Os grupos de canais, na ordem.
    pub categories: Vec<Category>,
    /// A ordem de todos os canais. `None` em um servidor de antes da 0.30.0, que não os mistura.
    pub rooms: Option<Vec<Sign>>,
    /// As denúncias em aberto, a quem cuida das mensagens.
    pub reports: Vec<Report>,
    /// Os pedidos para separar canais, e os que não vejo. Só para a administração.
    pub circles: Circles,
    /// O servidor é de nível 5: tem convites, apelidos, bots, e o resto da 0.20.0.
    pub is_newest: bool,
    /// Os que valem, a quem cuida das pessoas.
    pub invites: Vec<Invitation>,
    /// Para onde vai quem fica parado na voz.
    pub rest: Option<Rest>,
    /// O que está no megafone.
    pub shout: Option<Shout>,
    /// O servidor tem um.
    pub has_megaphone: bool,
    /// Os lembretes da administração. `None` para quem não é dela, ou em um servidor que não os conhece.
    pub briefs: Option<Vec<Brief>>,
    /// O que toca em cada canal de voz, e quando fiquei sabendo.
    pub musics: Vec<(Music, Instant)>,
    /// A última pessoa de quem se quis saber: desde quando está aqui, e as punições.
    pub about: Option<(PublicKey, Option<u64>, Vec<Record>)>,
    /// A última punição que recebi aqui.
    pub sentence: Option<Sentence>,
    /// As regras. `None` em um servidor de antes da 0.25.0.
    pub order: Option<Order>,
    /// O que cada um transmite, em uma imagem parada: o canal e o JPEG. `None` em um servidor de antes
    /// da 0.25.0.
    pub glimpses: Option<Shown>,
    /// O som que chega ao vivo em cada canal de voz.
    pub streams: HashMap<i64, Stream>,
    /// Quem está escrevendo em cada canal, e desde quando não diz de novo.
    pub typing: Vec<(i64, PublicKey, Instant)>,
    /// O que escrevi e ainda não chegou.
    pub unsent: Vec<(u64, Post)>,
    /// O servidor sabe levar o meu perfil aos meus outros computadores.
    pub keeps: bool,
    /// O último que ele tem.
    pub kept: Option<Likeness>,
    /// O dele é mais novo que o que eu tinha ao chegar. Até eu dizer como apareço, ninguém me vê.
    pub is_behind: bool,
    /// As mensagens fechadas que esperam por mim aqui.
    pub letters: Vec<Letter>,
    /// As que deixei aqui, e se já chegaram. `None` em um servidor de antes da 0.24.0.
    pub my_letters: Option<Vec<(String, bool)>>,
    /// Os cartões que já perguntei, e quando. Ver [`Ask::CardOf`].
    pub cards: HashMap<PublicKey, (Option<nekoyobu_protocol::Approach>, Instant)>,
}

impl State {
    /// A ligação caiu: fica o que não muda sozinho, e ninguém aparece online.
    pub fn fall(&mut self) {
        self.phase = if self.server.is_empty() { Phase::Connecting } else { Phase::Lost };
        self.renews = false;
        self.members.iter_mut().for_each(|member| member.online = false);
        self.voices.iter_mut().for_each(|voice| voice.people.clear());
        // Ao vivo, sem o servidor não chega mais nada.
        self.musics.retain(|(music, _)| !music.live);
        self.streams.clear();
    }

    /// O servidor sabe esperar por um celular que cochila. Desde a 0.36.3.
    pub fn knows_naps(&self) -> bool {
        crate::version(&self.running) >= [0, 36, 3]
    }

    /// O aviso do megafone, se ainda não o dispensei. `seen`: até onde li cada canal.
    pub fn shouted(&self, seen: &std::collections::BTreeMap<String, i64>) -> Option<&Shout> {
        let last = seen.get(&Shout::READ.to_string()).copied().unwrap_or(0);
        self.shout.as_ref().filter(|it| it.id > last)
    }

    /// Todos os canais que vejo, na ordem em que aparecem.
    pub fn line_up(&self) -> Vec<Sign> {
        let (texts, voices) = (self.channels.iter(), self.voices.iter());
        let order = self.rooms.as_deref().unwrap_or_default();
        line_up(order, texts.map(|it| it.id), voices.map(|it| it.id))
    }

    /// Já põe este canal antes do outro, ou no fim, e devolve o que pedir ao servidor. Um de antes da
    /// 0.30.0 não mistura os tipos: vale o lugar entre os do mesmo.
    pub fn move_room(&mut self, room: Sign, before: Option<Sign>) -> Option<Ask> {
        let mut all = self.line_up();
        if !move_room(&mut all, room, before) {
            return None;
        }
        let place = |of: Sign| all.iter().position(|it| *it == of);
        self.channels.sort_by_key(|it| place(Sign::Text(it.id)));
        self.voices.sort_by_key(|it| place(Sign::Voice(it.id)));
        if self.rooms.is_some() {
            self.rooms = Some(all);
            return Some(Ask::MoveRoom { room, before });
        }
        let mut after = all.iter().skip_while(|it| **it != room).skip(1);
        match room {
            Sign::Server => None,
            Sign::Text(id) => {
                let before =
                    after.find_map(|it| if let Sign::Text(id) = it { Some(*id) } else { None });
                Some(Ask::MoveChannel { id, before })
            }
            Sign::Voice(id) => {
                let before =
                    after.find_map(|it| if let Sign::Voice(id) = it { Some(*id) } else { None });
                Some(Ask::MoveVoice { id, before })
            }
        }
    }

    /// Quantas pessoas estão aqui. Um bot não é uma.
    pub fn online(&self) -> usize {
        self.members.iter().filter(|member| member.online && !member.bot).count()
    }

    /// Esta conta está aqui, e aqui ela é um bot.
    pub fn is_bot(&self, key: PublicKey) -> bool {
        self.members.iter().any(|member| member.key == key && member.bot)
    }

    /// A imagem larga deste lugar, se houver.
    pub fn sign(&self, of: Sign) -> Option<&Face> {
        self.signs.iter().find(|(known, _)| *known == of).map(|(_, face)| face)
    }

    /// Um canal de texto, ou a conversa de um canal de voz.
    pub fn channel(&self, id: i64) -> Option<&Channel> {
        let talks = self.voices.iter().filter_map(|voice| voice.talk.as_ref());
        self.channels.iter().chain(talks).find(|channel| channel.id == id)
    }

    /// A conversa de qual canal de voz.
    pub fn voice_of(&self, channel: i64) -> Option<&VoiceChannel> {
        let is_it = |voice: &&VoiceChannel| voice.talk.as_ref().is_some_and(|it| it.id == channel);
        self.voices.iter().find(is_it)
    }

    /// Quem está escrevendo neste canal agora.
    pub fn writers(&self, channel: i64) -> impl Iterator<Item = &Member> {
        let is_now = move |(at, _, since): &&(i64, PublicKey, Instant)| {
            *at == channel && since.elapsed() < TYPING
        };
        let all = self.typing.iter().filter(is_now);
        all.filter_map(|(_, who, _)| self.members.iter().find(|member| member.key == *who))
    }

    /// O que toca neste canal de voz, e em que ponto está, em milésimos.
    pub fn music(&self, voice: i64) -> Option<(&Music, u64)> {
        let (music, since) = self.musics.iter().find(|(music, _)| music.voice == voice)?;
        let at = music.at + u64::try_from(since.elapsed().as_millis()).unwrap_or(u64::MAX);
        (music.live || at < music.lasts).then_some((music, at))
    }

    /// Uma conversa que deixou de estar à vista não fica na memória.
    fn forget_closed(&mut self) {
        let mut pages = std::mem::take(&mut self.pages);
        // Nem a de um canal em que falta digitar o PIN.
        let is_open = |id| self.channel(id).is_some_and(|it| it.locked != Some(true));
        pages.retain(|id, _| is_open(*id));
        self.pages = pages;
    }

    /// Esta mensagem, na conversa e no que a busca achou.
    fn copies(&mut self, id: i64, channel: i64) -> impl Iterator<Item = &mut Said> {
        let pages = self.pages.get_mut(&channel).into_iter().flat_map(|pages| &mut pages.all);
        let found = self.found.iter_mut().flat_map(|(_, found)| found);
        let pins = self.pins.get_mut(&channel).into_iter().flatten();
        pages.chain(found).chain(pins).filter(move |said| said.id == id)
    }

    /// Se `me` pode fazer isto: a administração, ou alguém com um cargo que deixa.
    pub fn can(&self, me: Option<PublicKey>, power: Power) -> bool {
        let mine = self.members.iter().find(|member| Some(member.key) == me);
        let has = |grade: &Grade| {
            grade.powers.contains(&power) && mine.is_some_and(|it| it.grades.contains(&grade.id))
        };
        self.role >= Role::Admin || self.grades.iter().any(has)
    }
}

/// Quem transmite, em que canal de voz, e o JPEG.
pub type Shown = HashMap<PublicKey, (i64, Arc<[u8]>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Uma mensagem nova, de outra pessoa.
    Said(Box<Said>),
    /// Alguém espera para entrar.
    Knocked(String),
    /// O contexto de uma denúncia, minha ou de quem cuida das mensagens.
    Case(i64, Box<crate::Evidence>),
    /// O que o servidor sabe de quem a equipe do Nekoyobu baniu. Quem ouve confere a assinatura.
    Justice(Box<nekoyobu_protocol::Tidings>),
    /// Levado a este canal de voz, por esta pessoa, e se o que mostro continua no ar.
    Carried(i64, String, bool),
    /// Entrei em um canal de voz por outro dispositivo meu.
    SpeaksElsewhere,
    /// Tirado do canal de voz, por esta pessoa.
    Expelled(String),
    Punished(Box<Sentence>),
    /// Alguém tocou este som do grupo, no canal de voz em que estou.
    Played(i64, PublicKey),
    /// A um bot: esta pessoa quer pular o que ele toca neste canal.
    Skipped(i64, PublicKey),
    /// Pediram uma guardiã nova para a minha conta, ou desistiram.
    Changing(Box<nekoyobu_protocol::Change>),
    /// O robô da rádio é meu neste canal, ou por que não.
    Radio(i64, Option<Trouble>),
    /// Um recado fechado de um amigo.
    Whispered(PublicKey, String),
    /// Uma denúncia nova, de alguém sobre alguém.
    Reported(Box<Report>),
    /// Alguém quer separar um canal, e falta a minha resposta ou a de outro.
    Proposed(Box<Proposal>),
    Trouble(Trouble),
}

impl State {
    /// Este servidor pode ligar entre si os meus dispositivos que não se alcançam.
    pub fn bridges(&self) -> bool {
        let has = |rules: &crate::Rules| {
            rules.bridges || (rules.relay && self.role == crate::Role::Owner)
        };
        self.phase == Phase::Open && self.rules.as_ref().is_some_and(has)
    }

    /// Leva a conversa entre dois membros que são amigos e ainda não confiam um no outro.
    pub fn paths(&self) -> bool {
        self.phase == Phase::Open && self.rules.as_ref().is_some_and(|rules| rules.paths)
    }

    /// O pedido que apresenta a ele a senha deste caminho. Um de antes da 0.37.0 só atende o dono.
    pub fn bridge(&self, pass: &[u8; 12]) -> crate::Ask {
        let pass = pass.iter().map(|byte| format!("{byte:02x}")).collect();
        if self.rules.as_ref().is_some_and(|rules| rules.bridges) {
            crate::Ask::Bridge(pass)
        } else {
            crate::Ask::Lend(pass)
        }
    }
}

/// A ligação com um servidor. Descartar a encerra.
#[derive(Debug)]
pub struct Client {
    asks: Sender<Ask>,
    events: Mutex<Receiver<Event>>,
    state: Arc<Mutex<State>>,
    closed: Arc<AtomicBool>,
    bell: Arc<Mutex<Option<Bell>>>,
    mood: Arc<Mutex<Mood>>,
    phrase: Arc<Mutex<String>>,
    linked: Arc<Mutex<Option<Arc<Linked>>>>,
    look: Arc<AtomicU64>,
    name: Arc<Mutex<String>>,
    nap: Arc<Mutex<Napping>>,
}

/// Como o celular cochila nesta ligação.
#[derive(Debug, Clone, Default)]
struct Napping {
    /// Os canais que não avisam. `None`: acordado.
    hushed: Option<Vec<i64>>,
    /// Quantos sinais de vida já foram pedidos.
    beats: u64,
    /// Voltou: a ligação é refeita, para saber de tudo o que mudou.
    renews: bool,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Drop for Client {
    fn drop(&mut self) {
        self.closed.store(true, Ordering::Relaxed);
        self.ring();
    }
}

impl Client {
    /// `known` é a chave deste servidor na última visita. `code`, o que ele mostra a quem o ligou.
    pub fn open(
        address: Address,
        me: Key,
        name: String,
        known: Option<PublicKey>,
        code: Option<String>,
    ) -> Self {
        let (asks, asked) = channel();
        let (tells, events) = channel();
        let state = Arc::new(Mutex::new(State { key: known, ..State::default() }));
        let closed = Arc::new(AtomicBool::new(false));
        let bell = Arc::<Mutex<Option<Bell>>>::default();
        let (mood, phrase, linked) = (me.mood().clone(), me.phrase().clone(), me.linked().clone());
        let (look, name) = (me.look().clone(), Arc::new(Mutex::new(name)));
        let mine = name.clone();
        let nap = Arc::<Mutex<Napping>>::default();
        let mut worker = Worker {
            address,
            me,
            name,
            code,
            told: String::new(),
            asked,
            tells,
            state: state.clone(),
            closed: closed.clone(),
            bell: bell.clone(),
            nap: nap.clone(),
        };
        thread::spawn(move || worker.run());
        Self {
            asks,
            events: Mutex::new(events),
            state,
            closed,
            bell,
            mood,
            phrase,
            linked,
            look,
            name: mine,
            nap,
        }
    }

    /// O app saiu da tela, e o aparelho vai dormir. Chega só o que pode virar um aviso.
    pub fn nap(&self, hushed: Vec<i64>) {
        let mut nap = lock(&self.nap);
        if nap.hushed.as_ref() != Some(&hushed) {
            nap.hushed = Some(hushed);
            drop(nap);
            self.ring();
        }
    }

    /// A pessoa voltou.
    pub fn wake(&self) {
        let mut nap = lock(&self.nap);
        if nap.hushed.take().is_some() {
            nap.renews = true;
            drop(nap);
            self.ring();
        }
    }

    /// Dá sinal de vida agora, e espera a resposta por pouco tempo: cochilando, ou com o app parado pelo sistema, o
    /// relógio desta ligação para, e ela pode ter morrido há muito.
    pub fn beat(&self) {
        lock(&self.nap).beats += 1;
        self.ring();
    }

    /// Quanto o servidor espera por um sinal de quem cochila.
    pub fn patience(&self) -> Duration {
        let is_patient = self.with(|it| it.phase != Phase::Open || it.knows_naps());
        if is_patient { NAPS } else { PING * 2 }
    }

    fn ring(&self) {
        if let Some(bell) = &*lock(&self.bell) {
            bell.ring();
        }
    }

    /// Como apareço agora, e depois de uma queda.
    pub fn set_mood(&self, mood: Mood) {
        if std::mem::replace(&mut *lock(&self.mood), mood) != mood {
            self.ask(Ask::Mood(mood));
        }
    }

    /// A lista dos computadores da minha conta mudou.
    pub fn set_linked(&self, linked: Option<Arc<Linked>>) {
        let badge = lock(&self.state).key.and_then(|key| Some(linked.as_ref()?.badge(&key.0)));
        *lock(&self.linked) = linked;
        if let Some(badge) = badge {
            self.ask(Ask::Badge(badge));
        }
    }

    /// A frase do meu perfil agora, e depois de uma queda.
    pub fn set_phrase(&self, phrase: &str) {
        let mut mine = lock(&self.phrase);
        if *mine != phrase {
            phrase.clone_into(&mut mine);
            drop(mine);
            self.ask(Ask::Phrase(phrase.to_owned()));
        }
    }

    /// O meu nome agora, e depois de uma queda. Um servidor antigo só o vê quando a ligação volta.
    pub fn set_name(&self, name: &str) {
        let mut mine = lock(&self.name);
        if *mine != name {
            name.clone_into(&mut mine);
            drop(mine);
            if self.with(|state| state.keeps && state.phase == Phase::Open) {
                self.ask(Ask::Name(name.to_owned()));
            }
        }
    }

    /// Manda o meu perfil aos meus outros computadores.
    pub fn keep(&self, likeness: Likeness) {
        self.look.fetch_max(likeness.at, Ordering::Relaxed);
        lock(&self.state).kept = Some(likeness.clone());
        self.ask(Ask::Keep(likeness));
    }

    /// Já apareço como no perfil mais novo, de `at`. Se o servidor esperava por isso, conto como é.
    pub fn catch_up(&self, at: u64) {
        self.look.fetch_max(at, Ordering::Relaxed);
        if std::mem::take(&mut lock(&self.state).is_behind) {
            let (name, phrase, mood) =
                (lock(&self.name).clone(), lock(&self.phrase).clone(), *lock(&self.mood));
            self.ask(Ask::Name(name));
            self.ask(Ask::Phrase(phrase));
            self.ask(Ask::Mood(mood));
        }
    }

    pub fn ask(&self, ask: Ask) {
        if let Ask::Say { ticket, post } = &ask {
            let mut state = lock(&self.state);
            state.version += 1;
            state.unsent.push((*ticket, post.clone()));
        }
        if let Ask::Voice { channel, ticket, doing } = &ask {
            lock(&self.state).voice = channel.map(|channel| (channel, ticket.clone(), *doing));
        }
        let _ = self.asks.send(ask);
        self.ring();
    }

    /// O mesmo que [`Self::ask`], para outra thread. Só para o que não espera resposta.
    pub fn messenger(&self) -> impl Fn(Ask) + Send + 'static {
        let (asks, bell) = (self.asks.clone(), self.bell.clone());
        move |ask| {
            let _ = asks.send(ask);
            if let Some(bell) = &*lock(&bell) {
                bell.ring();
            }
        }
    }

    /// A pessoa saiu da busca: o que ela achou não volta com a próxima novidade.
    pub fn forget_found(&self) {
        let mut state = lock(&self.state);
        if state.found.take().is_some() {
            state.version += 1;
        }
    }

    /// A pessoa já guardou as senhas de reserva.
    pub fn forget_spare(&self) {
        let mut state = lock(&self.state);
        state.spare.clear();
        state.version += 1;
    }

    pub fn state(&self) -> State {
        lock(&self.state).clone()
    }

    /// Copia só se algo mudou desde `old`.
    pub fn refresh(&self, old: &mut State) {
        let state = lock(&self.state);
        if state.version != old.version {
            *old = state.clone();
        }
    }

    /// Lê sem copiar o histórico.
    pub fn with<T>(&self, read: impl FnOnce(&State) -> T) -> T {
        read(&lock(&self.state))
    }

    pub fn poll(&self) -> Option<Event> {
        lock(&self.events).try_recv().ok()
    }
}

struct Worker {
    address: Address,
    me: Key,
    name: Arc<Mutex<String>>,
    /// O nome com que me apresentei.
    told: String,
    code: Option<String>,
    asked: Receiver<Ask>,
    tells: Sender<Event>,
    state: Arc<Mutex<State>>,
    closed: Arc<AtomicBool>,
    bell: Arc<Mutex<Option<Bell>>>,
    nap: Arc<Mutex<Napping>>,
}

impl Worker {
    fn is_closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }

    fn run(&mut self) {
        let mut tries = 0;
        while !self.is_closed() {
            let was_open = self.visit().unwrap_or_else(|_| self.was_open());
            if std::mem::take(&mut lock(&self.nap).renews) {
                let mut state = lock(&self.state);
                (state.renews, state.version) = (true, state.version + 1);
                continue;
            }
            if lock(&self.state).phase.is_over() {
                return;
            }
            if was_open && lock(&self.nap).hushed.is_some() {
                // Religar precisa do processador acordado.
                stir();
            }
            tries = if was_open { 0 } else { tries + 1 };
            {
                let mut state = lock(&self.state);
                state.version += 1;
                state.fall();
            }
            let until = Instant::now() + Duration::from_secs(RETRY[tries.min(RETRY.len() - 1)]);
            // Um sinal de vida pedido aqui é também a hora de tentar de novo.
            let beats = lock(&self.nap).beats;
            while Instant::now() < until && !self.is_closed() && lock(&self.nap).beats == beats {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }

    fn was_open(&self) -> bool {
        lock(&self.state).phase == Phase::Open
    }

    fn visit(&mut self) -> Result<bool> {
        let known = lock(&self.state).key;
        let mut line = match connect(&self.address, &self.me, known) {
            Ok(line) => line,
            Err(error) => {
                let tls = error.downcast_ref::<io::Error>().and_then(io::Error::get_ref);
                let tls = tls.and_then(|error| error.downcast_ref::<rustls::Error>());
                if matches!(tls, Some(rustls::Error::InvalidCertificate(_))) && known.is_some() {
                    let mut state = lock(&self.state);
                    (state.phase, state.version) = (Phase::Changed, state.version + 1);
                }
                let mut state = lock(&self.state);
                (state.is_silent, state.version) = (true, state.version + 1);
                drop(state);
                return Err(error);
            }
        };
        {
            let mut state = lock(&self.state);
            (state.key, state.is_silent) = (Some(line.other), false);
        }
        *lock(&self.bell) = Some(line.bell());
        let purpose = Purpose::Talk { code: self.code.clone() };
        self.told = lock(&self.name).clone();
        let hello = hello(&self.me, line.other, self.told.clone(), purpose);
        {
            let mut state = lock(&self.state);
            (state.keeps, state.kept, state.is_behind) = (false, None, false);
            state.reads = None;
            (state.is_newest, state.has_megaphone) = (false, false);
            state.briefs = None;
            state.musics.clear();
            state.glimpses = None;
        }
        line.send(&hello)?;
        let now = Instant::now();
        let (mut heard, mut pinged) = (now, now);
        // Como apareço, se mudou depois da apresentação e antes de o servidor responder.
        let mut later = Vec::new();
        let (mut told, mut beats) = (None, lock(&self.nap).beats);
        // Alguém pediu o sinal, e quer saber logo.
        let mut is_urgent = false;
        while !self.is_closed() {
            let nap = lock(&self.nap).clone();
            if nap.renews {
                // Voltar a se ligar traz tudo o que não veio. A tela continua com o que já sabia.
                break;
            }
            let naps = nap.hushed.is_some();
            if naps && told != nap.hushed && self.was_open() {
                if lock(&self.state).knows_naps() {
                    line.send(&Ask::Nap { hushed: nap.hushed.clone().unwrap_or_default() })?;
                }
                told.clone_from(&nap.hushed);
            }
            if self.was_open() {
                for ask in later.drain(..) {
                    line.send(&ask)?;
                }
            }
            loop {
                match self.asked.try_recv() {
                    // O que se escreve fora do ar espera em `unsent`.
                    Ok(ask) if self.was_open() || matches!(ask, Ask::Code(_)) => line.send(&ask)?,
                    Ok(ask @ (Ask::Mood(_) | Ask::Phrase(_) | Ask::Badge(_))) => later.push(ask),
                    Ok(_) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => return Ok(true),
                }
            }
            let is_waiting = heard < pinged;
            let turn = match (naps && !is_waiting, is_urgent) {
                (true, _) => NAP_TURN,
                (_, true) => SOON,
                _ => TURN,
            };
            match line.receive::<Tell>(turn)? {
                Some(Packet::Message(tell)) => {
                    (heard, is_urgent) = (Instant::now(), false);
                    if naps && !matches!(tell, Tell::Pong) {
                        stir();
                    }
                    self.hear(tell, &mut line)?;
                    if lock(&self.state).phase.is_over() {
                        break;
                    }
                }
                Some(Packet::Data(_)) => {}
                // O tempo só passa aqui com o processador acordado: sem resposta ao sinal, a ligação morreu.
                None if naps && !(is_waiting && pinged.elapsed() > ANSWER) => {}
                None if is_urgent && is_waiting && pinged.elapsed() > ANSWER => {
                    return Err("o servidor sumiu".into());
                }
                None if naps || heard.elapsed() > SILENCE => return Err("o servidor sumiu".into()),
                None => {}
            }
            let asked = lock(&self.nap).beats;
            if beats != asked || (!naps && pinged.elapsed() > PING) {
                (pinged, is_urgent) = (Instant::now(), beats != asked);
                beats = asked;
                line.send(&Ask::Ping)?;
            }
        }
        line.close();
        Ok(true)
    }

    fn hear(&mut self, tell: Tell, line: &mut Line) -> io::Result<()> {
        let mut state = lock(&self.state);
        // Chega duas vezes por segundo e não muda a tela: ninguém precisa copiar tudo de novo.
        if let Tell::Heard { voice, piece } = tell {
            if let (Some(stream), Some(piece)) = (state.streams.get(&voice), Piece::read(&piece)) {
                piece.pour(stream);
            }
            return Ok(());
        }
        state.version += 1;
        match tell {
            Tell::Welcome { server, role, limits, channels, version } => {
                state.running = version;
                // Já serviu.
                self.code = None;
                (state.phase, state.server, state.role) = (Phase::Open, server, role);
                state.renews = false;
                (state.limits, state.channels) = (Some(limits), channels);
                let name = lock(&self.name).clone();
                if state.keeps && !state.is_behind && name != self.told {
                    line.send(&Ask::Name(name))?;
                }
                // Do que estava aberto, pede de novo: algo pode ter mudado enquanto isso.
                let opened: Vec<_> = state.pages.keys().copied().collect();
                state.pages.clear();
                for channel in opened {
                    line.send(&Ask::History { channel, before: None })?;
                }
                for (ticket, post) in state.unsent.clone() {
                    line.send(&Ask::Say { ticket, post })?;
                }
                if let Some((channel, ticket, doing)) = state.voice.clone() {
                    line.send(&Ask::Voice { channel: Some(channel), ticket, doing })?;
                }
            }
            Tell::Kept(kept) => {
                if state.phase != Phase::Open {
                    let look = self.me.look().load(Ordering::Relaxed);
                    state.is_behind = kept.as_ref().is_some_and(|it| it.at > look);
                }
                (state.keeps, state.kept) = (true, kept);
            }
            Tell::Letters(all) => state.letters = all,
            Tell::Whispered { from, data } => {
                let _ = self.tells.send(Event::Whispered(from, data));
            }
            Tell::MyLetters(all) => state.my_letters = Some(all),
            Tell::Waiting { server } => (state.phase, state.server) = (Phase::Waiting, server),
            Tell::Refused(why) => state.phase = Phase::Refused(why),
            Tell::Elsewhere => state.phase = Phase::Elsewhere,
            Tell::Changing(change) => {
                let _ = self.tells.send(Event::Changing(Box::new(change)));
            }
            Tell::Case(id, evidence) => {
                let _ = self.tells.send(Event::Case(id, evidence));
            }
            Tell::Justice(news) => {
                let _ = self.tells.send(Event::Justice(news));
            }
            Tell::Unlinked(roster) => {
                (state.phase, state.unlinked) = (Phase::Unlinked, Some(roster));
            }
            Tell::Members { members, waiting } => {
                let known = |key| state.waiting.iter().any(|it| it.key == key);
                for new in waiting.iter().filter(|it| !known(it.key)) {
                    let _ = self.tells.send(Event::Knocked(new.name.clone()));
                }
                (state.members, state.waiting) = (members, waiting);
            }
            Tell::Channels(channels) => {
                state.channels = channels;
                state.forget_closed();
            }
            Tell::Voices { all, relay } => {
                (state.voices, state.relay) = (all, relay);
                let State { voices, glimpses, .. } = &mut *state;
                let shows = |who: &PublicKey, id| {
                    let voice = voices.iter().find(|voice| voice.id == id);
                    voice.is_some_and(|it| it.doing.iter().any(|(key, it)| key == who && it.screen))
                };
                if let Some(all) = glimpses {
                    all.retain(|who, (voice, _)| shows(who, *voice));
                }
                state.forget_closed();
            }
            Tell::Grades(grades) => state.grades = grades,
            Tell::Image(image) => state.image = image,
            Tell::Signs(signs) => state.signs = signs,
            Tell::Banned(banned) => state.banned = banned,
            Tell::Approval(on) => state.approval = Some(on),
            Tell::Rules(rules) => {
                if let Some(space) = &rules.space {
                    state.limits = Some(space.limits);
                }
                state.rules = Some(rules);
            }
            Tell::Guarded { server } => (state.phase, state.server) = (Phase::Guarded, server),
            Tell::Spare(spare) => state.spare = spare,
            Tell::About { who, since, records } => state.about = Some((who, since, records)),
            Tell::Log { all, more } => {
                let (known, has_more) = state.log.get_or_insert_default();
                known.retain(|old| all.iter().all(|new| new.id != old.id));
                known.extend(all);
                known.sort_by_key(|record| std::cmp::Reverse(record.id));
                // Pedir de novo os últimos não esconde que há outros antes.
                *has_more = more;
            }
            Tell::Carried { channel, by, keep } => {
                let _ = self.tells.send(Event::Carried(channel, by, keep));
            }
            Tell::CardOf { who, card } => {
                state.cards.insert(who, (card, Instant::now()));
            }
            Tell::Radio { voice, why } => drop(self.tells.send(Event::Radio(voice, why))),
            Tell::Skipped { voice, by } => {
                let _ = self.tells.send(Event::Skipped(voice, by));
            }
            Tell::SpeaksElsewhere => drop(self.tells.send(Event::SpeaksElsewhere)),
            Tell::Expelled { by } => {
                let _ = self.tells.send(Event::Expelled(by));
            }
            Tell::Pinned { id, channel, on } => {
                state.copies(id, channel).for_each(|said| said.pinned = on);
                // Quem está vendo a lista a recebe de novo.
                if state.pins.contains_key(&channel) {
                    line.send(&Ask::Pins { channel })?;
                }
            }
            Tell::Pins { channel, all } => {
                let all = all.into_iter().filter_map(|said| said.proven(line.other));
                state.pins.insert(channel, all.collect());
            }
            Tell::Reacted { id, channel, all } => {
                state.copies(id, channel).for_each(|said| said.reactions.clone_from(&all));
            }
            Tell::Tallied { id, channel, tally } => {
                state.copies(id, channel).for_each(|said| said.tally = Some(tally.clone()));
            }
            Tell::Sounds(all) => state.sounds = all,
            Tell::Categories(all) => state.categories = all,
            Tell::Rooms(all) => state.rooms = Some(all),
            Tell::Played { id, by } => {
                let _ = self.tells.send(Event::Played(id, by));
            }
            Tell::Circles(all) => {
                let is_new =
                    |new: &&Proposal| state.circles.proposals.iter().all(|old| old.id != new.id);
                for new in all.proposals.iter().filter(is_new) {
                    let _ = self.tells.send(Event::Proposed(Box::new(new.clone())));
                }
                state.circles = all;
            }
            Tell::Reports(all) => {
                let newest = state.reports.iter().map(|it| it.id).max();
                for new in all.iter().filter(|it| newest.is_some_and(|newest| it.id > newest)) {
                    let _ = self.tells.send(Event::Reported(Box::new(new.clone())));
                }
                state.reports = all;
            }
            Tell::Invites(all) => state.invites = all,
            Tell::Rest(rest) => {
                // Vem logo depois das boas-vindas, e só de quem conhece tudo isto.
                (state.rest, state.is_newest) = (rest, true);
            }
            Tell::Shout(shout) => (state.shout, state.has_megaphone) = (shout, true),
            Tell::Briefs(all) => state.briefs = Some(all),
            Tell::Musics(all) => {
                let now = Instant::now();
                state.musics = all.into_iter().map(|music| (music, now)).collect();
                let State { musics, streams, .. } = &mut *state;
                let lives = |voice: i64| musics.iter().any(|(it, _)| it.live && it.voice == voice);
                streams.retain(|voice, _| lives(*voice));
                for (music, _) in musics.iter().filter(|(it, _)| it.live) {
                    streams.entry(music.voice).or_default();
                }
            }
            Tell::Punished(sentence) => {
                // Quem ficou de fora a lê a cada vez que tenta entrar, na própria página.
                let is_again = state.sentence.as_ref() == Some(&sentence);
                if !is_again {
                    let _ = self.tells.send(Event::Punished(Box::new(sentence.clone())));
                }
                state.sentence = Some(sentence);
            }
            Tell::Order(order) => state.order = Some(order),
            Tell::Glimpses(all) => {
                let all = all.into_iter();
                let all = all.filter_map(|it| Some((it.who, (it.voice, it.read()?.into()))));
                state.glimpses = Some(all.collect());
            }
            Tell::Glimpsed(new) => {
                let all = state.glimpses.get_or_insert_default();
                match new.read() {
                    Some(picture) => _ = all.insert(new.who, (new.voice, picture.into())),
                    None => _ = all.remove(&new.who),
                }
            }
            // De outro computador meu.
            Tell::Typing { who, .. } if who == self.me.public() => {}
            Tell::Typing { channel, who } => {
                let now = Instant::now();
                state.typing.retain(|(at, key, since)| {
                    (*at, *key) != (channel, who) && since.elapsed() < TYPING
                });
                state.typing.push((channel, who, now));
            }
            Tell::Renamed { server } => state.server = server,
            Tell::YourRole(role) => {
                state.role = role;
                // Quem deixa a administração deixa de os ter.
                state.briefs.take_if(|_| role < Role::Admin);
            }
            Tell::Said { said, ticket } => {
                state.unsent.retain(|(waiting, _)| Some(*waiting) != ticket);
                // O que não tem a assinatura de quem diz ter escrito não aparece.
                let Some(said) = said.proven(line.other) else { return Ok(()) };
                let channel = said.post.channel;
                state.typing.retain(|(at, key, _)| (*at, *key) != (channel, said.author));
                let talks = state.voices.iter_mut().filter_map(|voice| voice.talk.as_mut());
                let mut talks: Vec<_> = talks.filter(|it| it.id == channel).collect();
                if let Some(channel) = talks.pop() {
                    channel.last = channel.last.max(said.id);
                } else if let Some(channel) = state.channels.iter_mut().find(|it| it.id == channel)
                {
                    channel.last = channel.last.max(said.id);
                }
                if let Some(limits) = &mut state.limits {
                    limits.used += said.post.files.iter().map(|file| file.size).sum::<u64>();
                }
                if said.author != self.me.public() {
                    let _ = self.tells.send(Event::Said(Box::new(said.clone())));
                }
                if let Some(pages) = state.pages.get_mut(&channel).filter(|it| it.ready)
                    && pages.all.iter().all(|old| old.id != said.id)
                {
                    // Duas quase juntas podem chegar trocadas. Vale a ordem do servidor.
                    let place = pages.all.partition_point(|old| old.id < said.id);
                    pages.all.insert(place, said);
                }
            }
            Tell::Page { channel, all, more } => {
                let all = all.into_iter().filter_map(|said| said.proven(line.other));
                let mut all: Vec<_> = all.collect();
                let pages = state.pages.entry(channel).or_default();
                all.retain(|new| pages.all.iter().all(|old| old.id != new.id));
                pages.all.splice(0..0, all);
                pages.all.sort_by_key(|said| said.id);
                (pages.more, pages.ready) = (more, true);
            }
            Tell::Reads(all) => {
                let reads = state.reads.get_or_insert_default();
                for (channel, last) in all {
                    let known = reads.entry(channel).or_default();
                    *known = last.max(*known);
                }
            }
            Tell::Counted { channel, after, before, count } => {
                state.counted.insert(channel, (after, before, count));
            }
            Tell::Found { text, all, more, before } => {
                let all = all.into_iter().filter_map(|said| said.proven(line.other));
                state.found_more = more;
                match &mut state.found {
                    Some((_, found)) if before.is_some() => {
                        // Só continua a lista que ainda está aqui.
                        if found.last().map(|said| said.id) == before {
                            found.extend(all);
                        }
                    }
                    _ if before.is_some() => {}
                    found => *found = Some((text, all.collect())),
                }
            }
            Tell::Previewed { id, channel, preview } => {
                let pages = state.pages.get_mut(&channel);
                let said = pages.and_then(|it| it.all.iter_mut().find(|said| said.id == id));
                if let Some(said) = said {
                    let of = said.post.signature.as_str();
                    said.preview = Some(preview).filter(|it| {
                        let server = line.other;
                        it.is_from(said.author, server, of) || it.is_from(server, server, of)
                    });
                }
            }
            Tell::Edited { id, channel, edit } => {
                for said in state.copies(id, channel) {
                    said.change(&edit, line.other);
                }
                if state.edits.as_ref().is_some_and(|(of, _)| *of == id) {
                    line.send(&Ask::Edits { id })?;
                }
            }
            Tell::Edits { id, all } => state.edits = Some((id, all)),
            Tell::Deleted { id, channel } => {
                if let Some(pages) = state.pages.get_mut(&channel) {
                    pages.all.retain(|said| said.id != id);
                }
                if let Some((_, found)) = &mut state.found {
                    found.retain(|said| said.id != id);
                }
                if let Some(pins) = state.pins.get_mut(&channel) {
                    pins.retain(|said| said.id != id);
                }
                // Quem a respondia fica sem ela.
                let all = state.pages.get_mut(&channel).into_iter().flat_map(|it| &mut it.all);
                for said in all.filter(|said| said.quoted.as_ref().is_some_and(|it| it.id == id)) {
                    said.quoted = None;
                }
            }
            Tell::Sorry { why, ticket } => {
                state.unsent.retain(|(waiting, _)| Some(*waiting) != ticket);
                // Até a 0.13.0, o servidor respondia assim ao sinal de vida de quem ainda espera.
                if matches!(state.phase, Phase::Open | Phase::Guarded) {
                    let _ = self.tells.send(Event::Trouble(why));
                }
            }
            Tell::Heard { .. } | Tell::Ready { .. } | Tell::Done | Tell::Pong => {}
        }
        Ok(())
    }
}

fn hex(hash: &[u8]) -> String {
    hash.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Lê até encher `buffer`, ou até o arquivo acabar.
fn fill(file: &mut impl Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut len = 0;
    while len < buffer.len() {
        match file.read(&mut buffer[len..]) {
            Ok(0) => break,
            Ok(more) => len += more,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(len)
}

fn hello(me: &Key, server: PublicKey, name: String, purpose: Purpose) -> Hello {
    let (level, device) = (Hello::LEVEL, me.device().to_owned());
    let (mood, phrase) = (*lock(me.mood()), lock(me.phrase()).clone());
    let badge = lock(me.linked()).as_ref().map(|linked| linked.badge(&server.0));
    Hello {
        version: VERSION,
        name,
        purpose,
        voice: true,
        moves: true,
        level,
        device,
        mood,
        phrase,
        badge,
        look: me.look().load(Ordering::Relaxed),
        session: me.session().to_owned(),
        is_phone: me.is_phone(),
        born: me.born().cloned(),
    }
}

/// Até este tamanho, espera a vez entre as poucas ligações de coisas pequenas.
const SMALL: u64 = 4 * 1024 * 1024;

fn begin(place: (&Address, &Key, PublicKey), purpose: &Purpose, size: u64) -> Result<Borrowed> {
    let (address, me, known) = place;
    borrow(place, purpose, size <= SMALL, ANSWER, |purpose| {
        let mut line = connect(address, me, Some(known))?;
        line.send(&hello(me, line.other, String::new(), purpose))?;
        Ok(line)
    })
}

/// Manda um arquivo, para depois citá-lo em uma mensagem. Roda na thread de quem chama. `on_step`
/// recebe quanto já foi, de 0 a 1, e devolve falso para desistir.
///
/// # Errors
/// Quando o arquivo não abre, o servidor não aceita ou a ligação cai.
pub fn upload(
    place: (&Address, &Key, PublicKey),
    path: &Path,
    name: String,
    mut on_step: impl FnMut(f32) -> bool,
) -> Result<Attached> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0; PIECE];
    let (mut context, mut size) = (Context::new(&SHA256), 0_u64);
    loop {
        let len = fill(&mut file, &mut buffer)?;
        if len == 0 {
            break;
        }
        context.update(&buffer[..len]);
        size += len as u64;
    }
    let sha256 = hex(context.finish().as_ref());
    let purpose = Purpose::Upload { sha256: sha256.clone(), size };
    let mut borrowed = begin(place, &purpose, size)?;
    let (line, mut at) = (&mut borrowed.line, borrowed.from);
    if at < size {
        file.seek(SeekFrom::Start(at))?;
        while at < size {
            let len = fill(&mut file, &mut buffer)?;
            if len == 0 {
                return Err("o arquivo mudou no caminho".into());
            }
            line.send_data(&buffer[..len])?;
            at += len as u64;
            #[allow(clippy::cast_precision_loss)]
            if !on_step(at as f32 / size as f32) {
                return Err("desistência".into());
            }
        }
        // Conferir e gravar um arquivo grande leva um tempo.
        match line.wait::<Tell>(6 * ANSWER)? {
            Packet::Message(Tell::Done) => {}
            _ => return Err("o arquivo não chegou inteiro".into()),
        }
    }
    borrowed.give_back();
    Ok(Attached { sha256, name, size })
}

/// Manda algo pequeno, como uma foto de perfil. Devolve o resumo.
///
/// # Errors
/// Quando o servidor não aceita ou a ligação cai.
pub fn upload_bytes(place: (&Address, &Key, PublicKey), data: &[u8]) -> Result<String> {
    let (hash, size) = (sha256(data), data.len() as u64);
    let purpose = Purpose::Upload { sha256: hash.clone(), size };
    let mut borrowed = begin(place, &purpose, size)?;
    let (line, at) = (&mut borrowed.line, borrowed.from);
    if at < size {
        for piece in data[usize::try_from(at)?..].chunks(PIECE) {
            line.send_data(piece)?;
        }
        let Packet::Message(Tell::Done) = line.wait::<Tell>(ANSWER)? else {
            return Err("não chegou inteiro".into());
        };
    }
    borrowed.give_back();
    Ok(hash)
}

/// Recebe algo pequeno, de até `most` bytes.
///
/// # Errors
/// Quando não existe mais, é grande demais ou não confere.
pub fn fetch(place: (&Address, &Key, PublicKey), hash: &str, most: u64) -> Result<Vec<u8>> {
    let purpose = Purpose::Download { sha256: hash.to_owned(), from: 0 };
    let mut borrowed = begin(place, &purpose, most.min(SMALL))?;
    let mut all = Vec::new();
    while sha256(&all) != hash {
        let Packet::Data(data) = borrowed.line.wait::<Tell>(ANSWER)? else {
            return Err("não existe mais".into());
        };
        all.extend(data);
        if all.len() as u64 > most {
            return Err("grande demais".into());
        }
    }
    borrowed.give_back();
    Ok(all)
}

/// Recebe um arquivo em `path`. O que já veio de outra vez não vem de novo.
///
/// # Errors
/// Quando não há onde gravar, a ligação cai ou o conteúdo não confere.
pub fn download(
    place: (&Address, &Key, PublicKey),
    file: &Attached,
    path: &Path,
    mut on_step: impl FnMut(f32) -> bool,
) -> Result<()> {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".parte");
    let mut out =
        OpenOptions::new().create(true).truncate(false).read(true).write(true).open(&partial)?;
    let (mut context, mut at, mut buffer) = (Context::new(&SHA256), 0_u64, vec![0; PIECE]);
    loop {
        let len = fill(&mut out, &mut buffer)?;
        if len == 0 || at + len as u64 > file.size {
            break;
        }
        context.update(&buffer[..len]);
        at += len as u64;
    }
    out.set_len(at)?;
    out.seek(SeekFrom::Start(at))?;
    if at < file.size {
        let purpose = Purpose::Download { sha256: file.sha256.clone(), from: at };
        let mut borrowed = begin(place, &purpose, file.size)?;
        while at < file.size {
            let Packet::Data(data) = borrowed.line.wait::<Tell>(ANSWER)? else {
                return Err("o arquivo não existe mais".into());
            };
            context.update(&data);
            out.write_all(&data)?;
            at += data.len() as u64;
            #[allow(clippy::cast_precision_loss)]
            if at > file.size || !on_step(at as f32 / file.size as f32) {
                return Err("desistência".into());
            }
        }
        borrowed.give_back();
    }
    out.sync_all()?;
    drop(out);
    if hex(context.finish().as_ref()) != file.sha256 {
        std::fs::remove_file(&partial)?;
        return Err("o arquivo chegou estragado".into());
    }
    std::fs::rename(&partial, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(id: i64) -> Channel {
        let name = String::new();
        let (keep_days, access, slow, mode, circle, locked) = (None, None, None, None, None, None);
        Channel { id, name, keep_days, last: 0, access, slow, mode, circle, locked }
    }

    /// Um servidor de antes da 0.30.0 só ouve o lugar entre os do mesmo tipo.
    #[test]
    fn an_old_server_is_asked_what_it_understands() {
        let mut state = State { channels: [1, 2, 3].map(text).to_vec(), ..State::default() };
        let asked = state.move_room(Sign::Text(3), Some(Sign::Text(1)));
        assert!(matches!(asked, Some(Ask::MoveChannel { id: 3, before: Some(1) })));
        assert_eq!(state.line_up(), [3, 1, 2].map(Sign::Text));
        let asked = state.move_room(Sign::Text(1), None);
        assert!(matches!(asked, Some(Ask::MoveChannel { id: 1, before: None })));
        state.rooms = Some(Vec::new());
        let asked = state.move_room(Sign::Text(1), Some(Sign::Text(2)));
        let wanted = (Sign::Text(1), Some(Sign::Text(2)));
        assert!(matches!(asked, Some(Ask::MoveRoom { room, before }) if (room, before) == wanted));
        assert!(state.move_room(Sign::Text(9), None).is_none());
    }
}
