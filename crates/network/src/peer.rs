//! Conexão direta e cifrada com uma pessoa.

use std::collections::{HashSet, VecDeque};
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nekoyobu_clock as clock;
use nekoyobu_protocol::{
    Badge, Block, Codec, Control, Member, Mood, PeerId, Pens, PublicKey, RadioNote, Stream, Taste,
    Ways, number_of,
};
use str0m::bwe::{Bitrate, BweKind};
use str0m::change::{SdpAnswer, SdpOffer, SdpPendingOffer};
use str0m::channel::{ChannelConfig, ChannelId, Reliability};
use str0m::format::Codec as WireCodec;
use str0m::media::{
    Direction, Frequency, KeyframeRequestKind, MediaData, MediaKind, MediaTime, Mid,
};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::band::{Band, START_BPS};
use crate::feed::{Each, Feed};
use crate::flood::Flood;
use crate::holes::Dig;
use crate::identity::{Prints, print_of};
use crate::offset::{self, Offset};
use crate::pace::Pace;
use crate::photo::{self, Arriving};
use crate::snapshot::{Listening, Path, Playing, Why};
use crate::sockets::Sockets;
use crate::trace::{half, halves, note, note_once};
use crate::{Lane, Look, Photo, Picture, Result, Sink};

/// Nomes dos canais de dados.
const CONTROL: &str = "controle";
const FILES: &str = "arquivos";
const PACKETS: &str = "pacotes";
/// Fila de saída dos canais. Bem maior que a dos arquivos, para os avisos sempre caberem.
const SEND_QUEUE: usize = 24 * 1024 * 1024;
const VOICE_RATE: u64 = 48_000;
/// Pacotes de som por segundo que se aceitam de cada pessoa. O normal são cem.
const SOUND_RATE: f64 = 150.0;
const SOUND_BURST: f64 = 300.0;
/// O mesmo com os avisos e as mensagens. As fotos animadas chegam em muitos pedaços.
const NOTE_RATE: f64 = 200.0;
const NOTE_BURST: f64 = 2000.0;
const VIDEO_RATE: u64 = 90_000;
/// De quanto em quanto tempo o motor conta as perdas.
const STATS_EVERY: Duration = Duration::from_millis(500);
/// Silêncio total por este tempo significa que a pessoa sumiu. Os ecos são bem mais frequentes.
const SILENCE_LIMIT: Duration = Duration::from_secs(3);
/// Espera pela conexão direta.
const CONNECT_LIMIT: Duration = Duration::from_secs(15);
/// De quanto em quanto tempo se olha se mudou como sou visto.
const NEWS: Duration = Duration::from_millis(500);
/// Quando se tenta ir direto de novo, contando da primeira vez.
const INSISTS: [Duration; 4] = [
    Duration::from_secs(60),
    Duration::from_secs(300),
    Duration::from_secs(900),
    Duration::from_secs(3600),
];
/// Quantas vezes se ouve por onde alguém é alcançado, na mesma ligação.
const MOST_WAYS: u32 = 24;
/// O mesmo, quando é preciso procurar uma porta. Ver [`crate::holes`].
const SEARCH_LIMIT: Duration = Duration::from_secs(22);
/// O que as imagens usam da rede de quem hospeda, quando passam por lá. A central corta acima de
/// 4 Mb/s.
const RELAYED_VIDEO: u32 = 2_500_000;
/// O mesmo quando é o único caminho. A central, nesse caso, corta acima de 30 Mb/s. Eram 24 na
/// 0.16.1 e 16 antes dela, e ali a conexão cede sozinha.
const AMPLE_VIDEO: u32 = 20_000_000;
/// Antes de a conexão se formar, cada pacote vai de novo depois destas esperas. São poucos e pequenos, e um só
/// perdido custava de um a vários segundos: a cifra espera cada vez mais para o mandar outra vez. Com muita gente
/// na chamada, quase sempre faltava um.
const TWICE: [Duration; 2] = [Duration::from_millis(50), Duration::from_millis(170)];
/// O que pode esperar para ir de novo, de uma ligação.
const MOST_TWICE: usize = 64;

/// Um pacote que vai de novo: quando, de onde, para onde, e o quê.
type Twice = (Instant, SocketAddr, SocketAddr, Arc<[u8]>);

/// Uma proposta se perde quando a outra pessoa também está voltando.
const ANSWER_LIMIT: Duration = Duration::from_secs(2);

/// Como a internet vê a outra pessoa, pelos caminhos que ela ofereceu.
fn public(sdp: &str) -> Vec<SocketAddr> {
    let lines = sdp.lines().filter_map(|line| line.trim().strip_prefix("a=candidate:"));
    let mut all: Vec<_> = lines
        .filter_map(|line| {
            let words: Vec<_> = line.split_whitespace().collect();
            let [_, _, _, _, ip, port, _, "srflx", ..] = words[..] else { return None };
            Some(SocketAddr::new(ip.parse().ok()?, port.parse().ok()?))
        })
        .collect();
    // O mesmo caminho aparece uma vez para cada mídia.
    let mut known = HashSet::new();
    all.retain(|address| known.insert(*address));
    // Os primeiros são os da placa principal. Só eles dizem como é a rede.
    let count = sdp.lines().find_map(|line| main_count(line.trim())?.parse().ok());
    all.truncate(count.unwrap_or(usize::MAX));
    all
}

/// Só os caminhos pelo repasse. Os outros não podem nem ser tentados: a própria tentativa contaria o
/// meu endereço.
fn relayed_only(sdp: &str) -> String {
    let is_kept = |line: &&str| {
        let Some(candidate) = line.trim().strip_prefix("a=candidate:") else {
            return main_count(line).is_none();
        };
        let ip = candidate.split_whitespace().nth(4).and_then(|ip| ip.parse().ok());
        ip.is_some_and(|ip| number_of(SocketAddr::new(ip, 0)).is_some())
    };
    sdp.lines()
        .filter(is_kept)
        .fold(String::with_capacity(sdp.len()), |all, line| all + line.trim_end() + "\r\n")
}

/// Se esta proposta tem algum caminho pelo repasse.
pub fn is_relayed(sdp: &str) -> bool {
    relayed_only(sdp).contains("a=candidate:")
}

/// A mesma proposta, sem dizer onde estou.
pub fn without_ways(sdp: &str) -> String {
    let is_kept = |line: &&str| {
        let line = line.trim();
        !line.starts_with("a=candidate:") && main_count(line).is_none()
    };
    sdp.lines()
        .filter(is_kept)
        .fold(String::with_capacity(sdp.len()), |all, line| all + line.trim_end() + "\r\n")
}

/// Tipo e metade do endereço de cada caminho do outro lado, para o registro.
fn offered(sdp: &str) -> String {
    let mut known = HashSet::new();
    let lines = sdp.lines().filter_map(|line| line.trim().strip_prefix("a=candidate:"));
    let all = lines.filter_map(|line| {
        let words: Vec<_> = line.split_whitespace().collect();
        let [_, _, _, _, ip, port, _, kind, ..] = words[..] else { return None };
        let address = SocketAddr::new(ip.parse().ok()?, port.parse().ok()?);
        known.insert((address, kind)).then(|| format!("{} ({kind})", half(address)))
    });
    all.collect::<Vec<_>>().join(", ")
}

/// Quantos dos caminhos vistos de fora são da placa principal.
const MAIN: &str = "a=x-bando-principal:";
/// O mesmo, dito por um programa com o outro nome.
const OTHER_MAIN: &str = "a=x-neko-principal:";

fn main_count(line: &str) -> Option<&str> {
    line.strip_prefix(MAIN).or_else(|| line.strip_prefix(OTHER_MAIN))
}

fn with_count(sdp: String, sockets: &Sockets) -> String {
    format!("{sdp}{MAIN}{}\r\n", sockets.public().len())
}

pub struct Peer {
    pub member: Member,
    /// Pronta para voz e avisos.
    pub connected: bool,
    /// Desde quando.
    pub since: Option<Instant>,
    pub mic_muted: bool,
    pub deafened: bool,
    /// Já contou se me ouve. Antes disso, nenhum som vai para lá.
    pub told_mute: bool,
    /// O meu áudio total está desligado: o som que chegar é descartado sem ser aberto.
    pub is_deaf: bool,
    /// Eu a silenciei ou bloqueei: a voz dela também não é aberta.
    pub is_unheard: bool,
    /// Quanto de voz, de som da tela e de avisos se aceita dela.
    floods: [Flood; 3],
    /// Quantos pacotes de voz e de som da tela foram descartados assim, para não contarem como
    /// perdidos no caminho.
    dropped: (u64, u64),
    pub round_trip: Duration,
    pub voice_received: u32,
    pub voice_lost: u32,
    pub path: Option<Path>,
    /// De onde vêm os pacotes dela.
    pub address: Option<SocketAddr>,
    /// O que esta pessoa compartilha.
    pub stream: Each<Option<Stream>>,
    /// Ela quer receber o que eu envio.
    pub watches_me: Each<bool>,
    /// O máximo que quer da minha tela, e se o programa dela sabe mandar uma mais leve.
    pub taste: Taste,
    pub has_tastes: bool,
    /// Deve receber a versão mais leve dela, e já a recebe.
    pub wants_light: bool,
    pub is_on_light: bool,
    /// A hora do último quadro da minha tela que mandei: as duas versões não chegam na ordem.
    last_shown: u64,
    /// Pediu a minha tela, mesmo que ainda não possa recebê-la.
    pub asks_screen: bool,
    /// Assisto à tela dela. Sem isso, o som da tela não toca, mesmo que chegue.
    pub wants_sound: bool,
    /// Quem assiste à tela dela.
    pub watchers: Vec<PeerId>,
    /// Quem pode desenhar na tela dela.
    pub pens: Pens,
    pub plays: Vec<Codec>,
    pub photo: Photo,
    pub motion: Photo,
    pub arriving: Arriving,
    pub banner: Look,
    pub arriving_banner: Arriving,
    pub effect: Look,
    pub arriving_effect: Arriving,
    pub mood: Mood,
    pub on_phone: bool,
    pub playing: Option<Playing>,
    pub listening: Option<Listening>,
    pub phrase: String,
    /// Partes das minhas imagens de perfil que faltam mandar.
    pub leaving: VecDeque<Control>,
    pub reduced: u8,
    /// Quem ela provou ser.
    pub identity: Option<PublicKey>,
    /// O que ela mostrou do computador em que está.
    pub badge: Option<Badge>,
    pub prints: Prints,
    /// A procura por uma porta, se as redes pedirem.
    dig: Option<Dig>,
    /// Como a internet vê cada lado: eu e ela.
    ways: (Vec<SocketAddr>, Vec<SocketAddr>),
    rtc: Rtc,
    /// Só pelo repasse, sem contar endereços.
    is_hidden: bool,
    /// O que vai de novo, enquanto ela não se forma.
    twice: Vec<Twice>,
    /// Os dois se querem direto, e eu já contei por onde. Ver [`Peer::draw_near`].
    is_near: bool,
    /// Eu disse que por mim podia, e ela disse que por ela também.
    near: (bool, bool),
    /// O que contei a ela por último, e quando. Enquanto passar pelo servidor, conto de novo.
    told: Option<(Ways, Instant)>,
    /// Desde quando os dois se querem direto, quantas vezes já insisti e quantas ela contou.
    since_near: Instant,
    insisted: usize,
    heard_ways: u32,
    is_ample: bool,
    /// Quanto da minha imagem cabia, da última vez que anotei.
    noted_fit: u32,
    /// Quanto depois cada pacote das minhas imagens vai de novo, e quantas vezes.
    again: Option<(Duration, usize)>,
    /// Desde quando se procura uma porta.
    digs_since: Instant,
    /// O caminho dos pacotes soltos, em um túnel.
    packets: Option<ChannelId>,
    offer: Option<SdpPendingOffer>,
    /// Número da proposta que fiz.
    pub attempt: u32,
    audio: Option<Mid>,
    sound: Option<Mid>,
    video: Each<Option<Mid>>,
    /// Quanto cabe até esta pessoa.
    band: Band,
    /// A banda caiu: um eco vai dizer se é de verdade.
    asks: bool,
    channel: Option<ChannelId>,
    /// Por onde mando arquivos. Aberto só quando ela aceita o primeiro.
    files: Option<ChannelId>,
    pace: Pace,
    pinged: Instant,
    /// Só uma conversa escrita, sem nada passando: basta saber de vez em quando se a pessoa está aí.
    pub is_calm: bool,
    offset: Offset,
    sink: Box<dyn Sink>,
    created: Instant,
    last_heard: Instant,
    timeout: Instant,
}

/// O que a conexão contou à sala.
pub enum Notice {
    Connected,
    Said(Control),
    /// Precisa de uma imagem completa da minha tela ou câmera.
    KeyframeWanted(Feed),
    /// Pedaço de um arquivo dela.
    Block(Block),
    /// Um pacote solto, em um túnel.
    Packet(Vec<u8>),
    /// Caiu, ou não chegou a se formar.
    Gone,
}

/// Em calma, de quanto em quanto tempo pergunto se a pessoa está aí, e quanto silêncio aguento.
const PING_CALM: Duration = Duration::from_secs(5);
const CALM_SILENCE: Duration = Duration::from_secs(14);

impl Peer {
    fn new(member: Member, sink: Box<dyn Sink>, sockets: &Sockets) -> Result<Self> {
        let now = Instant::now();
        let mut rtc = Rtc::builder()
            .clear_codecs()
            .enable_opus(true, false)
            .enable_av1(true)
            .enable_h264(true)
            .set_sctp_max_buffered_amount(SEND_QUEUE)
            .enable_bwe(Some(Bitrate::from(f64::from(START_BPS))))
            .set_stats_interval(Some(STATS_EVERY))
            .set_reordering_timeout_audio(Some(Duration::from_millis(30)))
            // Mais de um segundo de uma tela forte: o pedido de reenvio de quem está longe demora.
            .set_send_buffer_video(4096)
            .build(now);
        for candidate in sockets.candidates()? {
            rtc.add_local_candidate(candidate);
        }
        Ok(Self {
            member,
            connected: false,
            since: None,
            mic_muted: false,
            deafened: false,
            told_mute: false,
            is_deaf: false,
            is_unheard: false,
            floods: [
                Flood::new(SOUND_RATE, SOUND_BURST, now),
                Flood::new(SOUND_RATE, SOUND_BURST, now),
                Flood::new(NOTE_RATE, NOTE_BURST, now),
            ],
            dropped: (0, 0),
            round_trip: Duration::ZERO,
            voice_received: 0,
            voice_lost: 0,
            path: None,
            address: None,
            stream: Each::default(),
            watches_me: Each::default(),
            taste: Taste::default(),
            has_tastes: false,
            wants_light: false,
            is_on_light: false,
            last_shown: 0,
            asks_screen: false,
            wants_sound: false,
            watchers: Vec::new(),
            pens: Pens::default(),
            plays: Vec::new(),
            photo: None,
            motion: None,
            arriving: Arriving::default(),
            banner: Look::default(),
            arriving_banner: Arriving::default(),
            effect: Look::default(),
            arriving_effect: Arriving::default(),
            leaving: VecDeque::new(),
            reduced: 0,
            mood: Mood::default(),
            on_phone: false,
            playing: None,
            listening: None,
            phrase: String::new(),
            identity: None,
            badge: None,
            prints: Prints::default(),
            dig: None,
            ways: Default::default(),
            rtc,
            is_hidden: sockets.hidden,
            twice: Vec::new(),
            is_near: false,
            told: None,
            since_near: now,
            insisted: 0,
            heard_ways: 0,
            near: (false, false),
            is_ample: sockets.is_ample,
            noted_fit: 0,
            again: None,
            digs_since: now,
            packets: None,
            offer: None,
            attempt: 0,
            audio: None,
            sound: None,
            video: Each::default(),
            band: Band::new(now),
            asks: false,
            channel: None,
            files: None,
            pace: Pace::new(now),
            pinged: now,
            is_calm: false,
            offset: Offset::default(),
            sink,
            created: now,
            last_heard: now,
            timeout: now,
        })
    }

    /// Propõe uma conexão. O texto vai para a outra pessoa.
    pub fn offer(member: Member, sink: Box<dyn Sink>, sockets: &Sockets) -> Result<(String, Self)> {
        let mut peer = Self::new(member, sink, sockets)?;
        let mut changes = peer.rtc.sdp_api();
        let both = Direction::SendRecv;
        // A ordem importa: a outra pessoa reconhece cada uma por ela. A tela é a última porque
        // as versões sem câmera ficam com o último vídeo.
        peer.audio = Some(changes.add_media(MediaKind::Audio, both, None, None, None));
        peer.sound = Some(changes.add_media(MediaKind::Audio, both, None, None, None));
        peer.video.camera = Some(changes.add_media(MediaKind::Video, both, None, None, None));
        peer.video.screen = Some(changes.add_media(MediaKind::Video, both, None, None, None));
        changes.add_channel(CONTROL.into());
        let (offer, waiting) = changes.apply().ok_or("oferta vazia")?;
        peer.offer = Some(waiting);
        let offer = with_count(offer.to_sdp_string(), sockets);
        peer.prints.mine = print_of(&offer);
        Ok((offer, peer))
    }

    /// Aceita uma proposta e devolve a resposta.
    pub fn answer(
        member: Member,
        sink: Box<dyn Sink>,
        sockets: &Sockets,
        offer: &str,
    ) -> Result<(String, Self)> {
        let kept = sockets.hidden.then(|| relayed_only(offer));
        let offer = kept.as_deref().unwrap_or(offer);
        let mut peer = Self::new(member, sink, sockets)?;
        let answer = peer.rtc.sdp_api().accept_offer(SdpOffer::from_sdp_string(offer)?)?;
        let answer = with_count(answer.to_sdp_string(), sockets);
        peer.prints = Prints { mine: print_of(&answer), theirs: print_of(offer) };
        peer.ways = (sockets.public(), public(offer));
        peer.dig = Dig::new(&peer.ways.0, &peer.ways.1, peer.created);
        peer.trace_ways(offer);
        Ok((answer, peer))
    }

    /// Fiz uma proposta e ninguém respondeu a tempo.
    /// `tries`: as que já ficaram assim. Cada uma espera mais: a resposta passa pelo anfitrião, e se ela
    /// demora mais que o prazo, propor de novo desfaz o que a outra pessoa já começou, sem nunca acabar.
    pub fn is_ignored(&self, now: Instant, tries: u32) -> bool {
        let limit = ANSWER_LIMIT * (1 << tries.min(2));
        self.offer.is_some() && now.duration_since(self.created) > limit
    }

    /// `mine` é como me veem de fora.
    pub fn accept(&mut self, answer: &str, mine: &[SocketAddr]) -> Result<()> {
        // O anfitrião pode ter demorado a decidir. O prazo da conexão conta daqui.
        self.created = Instant::now();
        self.digs_since = self.created;
        let offer = self.offer.take().ok_or("resposta sem oferta")?;
        let kept = self.is_hidden.then(|| relayed_only(answer));
        let answer = kept.as_deref().unwrap_or(answer);
        self.prints.theirs = print_of(answer);
        self.ways = (mine.to_vec(), public(answer));
        self.dig = Dig::new(&self.ways.0, &self.ways.1, self.created);
        self.trace_ways(answer);
        Ok(self.rtc.sdp_api().accept_answer(offer, SdpAnswer::from_sdp_string(answer)?)?)
    }

    /// Envia e entrega o que estiver pronto. Devolve quando precisa ser chamado de novo.
    pub fn poll(
        &mut self,
        sockets: &mut Sockets,
        now: Instant,
        notices: &mut Vec<Notice>,
    ) -> Instant {
        let search = self.search(sockets, now);
        self.send_again(sockets, now);
        let result = self.advance(sockets, now, notices);
        if result.is_err() || self.is_silent(now) {
            let why =
                result.err().map_or_else(|| "ninguém responde".to_owned(), |it| it.to_string());
            let (tag, age) = (self.tag(), self.age());
            if self.connected {
                note(format_args!("{tag}: caiu{age}: {why}"));
            } else {
                note(format_args!("{tag}: NÃO SE FORMOU{age}: {why}; {:?}", self.why()));
            }
            notices.push(Notice::Gone);
        }
        if std::mem::take(&mut self.asks) | self.band.wants_echo(now) {
            self.ping();
            // O eco acabou de entrar na fila: sai já na próxima volta.
            return now;
        }
        [search, self.twice.iter().map(|it| it.0).min(), self.band.next_echo()]
            .into_iter()
            .flatten()
            .fold(self.timeout, Instant::min)
    }

    fn send_again(&mut self, sockets: &Sockets, now: Instant) {
        for (_, from, to, data) in self.twice.extract_if(.., |it| it.0 <= now) {
            sockets.send(from, to, &data);
        }
    }

    /// Enquanto a conexão não se forma, tenta por outras portas. Devolve quando voltar.
    fn search(&mut self, sockets: &mut Sockets, now: Instant) -> Option<Instant> {
        // Pelo servidor já se conversa, mas direto é melhor: continua a procurar, por um tempo.
        let is_done = self.connected && self.path != Some(Path::Relayed);
        if is_done || now.duration_since(self.digs_since) > SEARCH_LIMIT {
            self.dig = None;
        }
        self.insist(sockets, now);
        let (wake, found) = self.dig.as_mut()?.work(sockets, now);
        for local in found {
            if let Ok(candidate) = Candidate::host(local, "udp") {
                self.rtc.add_local_candidate(candidate);
                self.timeout = now;
            }
        }
        Some(wake)
    }

    /// Como esta conexão aparece no registro.
    fn tag(&self) -> String {
        format!("conexão {:04x}", self.member.id.0 & 0xFFFF)
    }

    fn age(&self) -> String {
        format!(" aos {:.1} s", self.created.elapsed().as_secs_f32())
    }

    fn trace_ways(&self, sdp: &str) {
        let (mine, theirs) = &self.ways;
        let tag = self.tag();
        note(format_args!(
            "{tag}: eu sou visto como {}, e o outro como {}",
            halves(mine),
            halves(theirs)
        ));
        note(format_args!("{tag}: caminhos que o outro oferece: {}", offered(sdp)));
    }

    /// Por que a conexão não se formou, pelo que se sabe das duas redes.
    pub fn why(&self) -> Why {
        if self.is_hidden {
            return Why::NoRelay;
        }
        let (mine, theirs) = &self.ways;
        match (mine.as_slice(), theirs.as_slice()) {
            ([], _) => Why::MineBlocked,
            (_, []) => Why::TheirsBlocked,
            ([one, ..], [other, ..]) if one.ip() == other.ip() => Why::SameAddress,
            ([_, _, ..], [_, _, ..]) => Why::BothStrict,
            _ => Why::Unknown,
        }
    }

    fn is_silent(&self, now: Instant) -> bool {
        if self.connected {
            // Em calma, o próximo sinal ainda pode estar por vir.
            let limit = if self.is_calm { CALM_SILENCE } else { SILENCE_LIMIT };
            now.duration_since(self.last_heard) > limit
        } else {
            let limit = if self.dig.is_some() { SEARCH_LIMIT } else { CONNECT_LIMIT };
            now.duration_since(self.created) > limit
        }
    }

    fn advance(
        &mut self,
        sockets: &mut Sockets,
        now: Instant,
        notices: &mut Vec<Notice>,
    ) -> Result<()> {
        if now >= self.timeout {
            self.rtc.handle_input(Input::Timeout(now))?;
        }
        loop {
            match self.rtc.poll_output()? {
                Output::Timeout(at) => {
                    self.timeout = at;
                    return Ok(());
                }
                Output::Transmit(packet) => {
                    sockets.send(packet.source, packet.destination, &packet.contents);
                    // Os do caminho e os da cifra. Quem os recebe duas vezes ignora a segunda.
                    let is_early = !self.connected && packet.contents.first() < Some(&64);
                    if is_early && self.twice.len() < MOST_TWICE {
                        let data = Arc::<[u8]>::from(&*packet.contents);
                        let (from, to) = (packet.source, packet.destination);
                        let again = TWICE.map(|wait| (now + wait, from, to, data.clone()));
                        self.twice.extend(again);
                    }
                }
                Output::Event(Event::Closed) => {
                    // A outra pessoa desligou de propósito, mesmo sem ter dado tchau.
                    notices.push(Notice::Said(Control::Bye));
                    return Err("conexão encerrada".into());
                }
                Output::Event(Event::IceConnectionStateChange(state)) => {
                    note(format_args!("{}: caminho {state:?}{}", self.tag(), self.age()));
                    // Antes de se formar, ainda pode aparecer um caminho: quem decide é o prazo.
                    let is_down = state == IceConnectionState::Disconnected;
                    if is_down && self.connected && self.dig.is_none() {
                        return Err("conexão encerrada".into());
                    }
                }
                Output::Event(event) => self.react(event, notices),
            }
        }
    }

    fn react(&mut self, event: Event, notices: &mut Vec<Notice>) {
        match event {
            // Quem recebeu a proposta só conhece a mídia aqui.
            Event::MediaAdded(media) if self.offer.is_none() => self.found(media.mid, media.kind),
            Event::KeyframeRequest(request) => {
                if let Some(feed) = self.feed(request.mid) {
                    notices.push(Notice::KeyframeWanted(feed));
                }
            }
            Event::EgressBitrateEstimate(BweKind::Twcc { estimate, .. }) => {
                self.asks |= self.band.estimated(estimate.as_f64(), Instant::now());
            }
            Event::PeerStats(stats) => {
                if let Some(part) = stats.egress_loss_fraction {
                    self.band.lost(part);
                }
            }
            Event::MediaEgressStats(stats) if self.feed(stats.mid) == Some(Feed::Screen) => {
                self.band.requested(stats.nacks, Instant::now());
            }
            Event::ChannelOpen(id, label) if label == PACKETS => self.packets = Some(id),
            Event::ChannelOpen(id, label) if self.channel.is_none() && label != FILES => {
                self.channel = Some(id);
                note(format_args!("{}: PRONTA{}", self.tag(), self.age()));
                (self.connected, self.since) = (true, Some(Instant::now()));
                notices.push(Notice::Connected);
            }
            Event::ChannelData(data) if Some(data.id) == self.packets => {
                notices.push(Notice::Packet(data.data));
            }
            Event::ChannelData(data) if Some(data.id) != self.channel => {
                notices.extend(Block::decode(data.data).map(Notice::Block));
            }
            Event::ChannelData(_) if !self.floods[2].allows(Instant::now()) => {
                note_once(self.tag(), format_args!("{}: avisos demais, ignorados", self.tag()));
            }
            Event::ChannelData(data) => match Control::decode(&data.data) {
                Some(Control::Ping(sent)) => self.send(&Control::Pong(sent, clock::now())),
                Some(Control::Pong(sent, remote)) => {
                    let now = clock::now();
                    self.offset.add(sent, remote, now);
                    self.round_trip = Duration::from_nanos(now.saturating_sub(sent));
                    let now = Instant::now();
                    self.pace.heard(self.round_trip, now);
                    self.band.heard(self.round_trip, now, &mut self.rtc);
                }
                Some(message) => notices.push(Notice::Said(message)),
                None => {}
            },
            Event::MediaData(media) if Some(media.mid) == self.audio => self.hear(&media),
            Event::MediaData(media) if Some(media.mid) == self.sound => {
                if self.is_deaf || !self.wants_sound || !self.floods[1].allows(Instant::now()) {
                    self.dropped.1 += 1;
                    return;
                }
                let at = self.captured_at(&media, VOICE_RATE);
                let sequence = media.seq_range.start().saturating_sub(self.dropped.1);
                self.sink.sound(sequence, &media.data, at);
            }
            Event::MediaData(media) => {
                if let Some(feed) = self.feed(media.mid) {
                    self.see(feed, &media);
                }
            }
            _ => {}
        }
    }

    /// Quem recebeu a proposta descobre as mídias uma a uma, na ordem dela.
    fn found(&mut self, mid: Mid, kind: MediaKind) {
        let known = [self.audio, self.sound, self.video.camera, self.video.screen];
        if known.contains(&Some(mid)) {
            return;
        }
        match kind {
            MediaKind::Audio if self.audio.is_none() => self.audio = Some(mid),
            MediaKind::Audio => self.sound = Some(mid),
            // Um só é a tela. Com dois, o primeiro era a câmera.
            MediaKind::Video => {
                self.video.camera = self.video.screen.replace(mid);
            }
        }
    }

    fn feed(&self, mid: Mid) -> Option<Feed> {
        Feed::ALL.into_iter().find(|feed| self.video[*feed] == Some(mid))
    }

    fn see(&mut self, feed: Feed, media: &MediaData) {
        let Some(codec) = ours(media.params.spec().codec) else { return };
        let picture = Picture {
            codec,
            data: media.data.clone(),
            is_keyframe: media.is_keyframe(),
            contiguous: media.contiguous,
            captured_at: self.captured_at(media, VIDEO_RATE),
        };
        self.sink.picture(feed, picture);
    }

    fn hear(&mut self, media: &MediaData) {
        // Um programa até a 0.15.3 ainda manda a quem não ouve. E nada do que não vai tocar é aberto:
        // um pacote feito de má-fé só faz mal a quem o abre.
        if self.is_deaf || self.is_unheard || !self.floods[0].allows(Instant::now()) {
            self.dropped.0 += 1;
            return;
        }
        let at = self.captured_at(media, VOICE_RATE);
        let sequence = media.seq_range.start().saturating_sub(self.dropped.0);
        self.voice_lost += self.sink.voice(sequence, &media.data, at);
        self.voice_received += 1;
    }

    /// Quando a mídia foi captada, no relógio deste computador.
    ///
    /// Até o primeiro eco não se conhece o relógio do outro lado. Nesse instante inicial,
    /// conta a partir da chegada.
    fn captured_at(&self, media: &MediaData, rate: u64) -> u64 {
        let now = clock::now();
        if !self.offset.is_known() {
            return now;
        }
        let age = offset::age(media.time.numer(), self.offset.remote(now), rate);
        now.saturating_sub(clock::nanos(age))
    }

    /// Por mim, podemos nos ligar direto. Quando ela também quiser, conto por onde me alcança. Tudo
    /// isto vai dentro da ligação que já existe, e o servidor não vê.
    pub fn draw_near(&mut self, sockets: &Sockets) {
        if !self.is_hidden || self.is_near {
            return;
        }
        if !std::mem::replace(&mut self.near.0, true) {
            self.send(&Control::Near);
        }
        if !self.near.1 {
            return;
        }
        (self.is_near, self.since_near) = (true, Instant::now());
        note(format_args!("{}: os dois se conhecem, tenta direto", self.tag()));
        self.tell_ways(sockets.ways());
    }

    /// Conta por onde ela me alcança.
    fn tell_ways(&mut self, ways: Ways) {
        for local in &ways.own {
            if let Ok(candidate) = Candidate::host(*local, "udp") {
                self.rtc.add_local_candidate(candidate);
            }
        }
        let now = Instant::now();
        // A parte de cada lado na procura depende de como os dois são vistos. O endereço dela pode ter
        // chegado antes de eu saber o meu.
        if self.ways.0 != ways.seen {
            self.ways.0.clone_from(&ways.seen);
            if !self.ways.1.is_empty() {
                self.dig = Dig::new(&self.ways.0, &self.ways.1, now);
                self.digs_since = now;
            }
        }
        self.send(&Control::Ways(ways.clone()));
        (self.told, self.timeout) = (Some((ways, now)), now);
    }

    /// Os dois se querem direto, e ainda passa pelo servidor. Conta de novo quando mudou como sou visto
    /// e, de tempos em tempos, mesmo sem mudar: a rede de um dos dois pode ter melhorado. Um programa
    /// até a 0.31.0 só ouve a primeira vez.
    fn insist(&mut self, sockets: &Sockets, now: Instant) {
        if !self.is_near || !self.connected || self.path != Some(Path::Relayed) {
            return;
        }
        let Some((told, at)) = &self.told else { return };
        if now.duration_since(*at) < NEWS {
            return;
        }
        let is_due = INSISTS
            .get(self.insisted)
            .is_some_and(|after| now.duration_since(self.since_near) >= *after);
        self.insisted += usize::from(is_due);
        let ways = sockets.ways();
        if is_due || ways != *told {
            self.tell_ways(ways);
        }
    }

    /// Se está entre os que podem receber a minha tela.
    pub fn is_in(&self, audience: Option<&[PublicKey]>) -> bool {
        audience.is_none_or(|all| self.identity.is_some_and(|key| all.contains(&key)))
    }

    /// Ela disse que por ela podemos.
    pub const fn wants_near(&mut self) {
        self.near.1 = true;
    }

    /// Por onde ela é alcançada. Só vale se eu também contei, e enquanto não vamos direto.
    pub fn come_near(&mut self, mut ways: Ways, sockets: &Sockets) {
        let is_direct = self.path.is_some_and(|path| path != Path::Relayed);
        if !self.is_near || is_direct || self.heard_ways >= MOST_WAYS {
            return;
        }
        self.heard_ways += 1;
        // Ela insistiu: conto de novo também, para as duas redes se abrirem ao mesmo tempo.
        if self.told.as_ref().is_none_or(|(_, at)| at.elapsed() > SEARCH_LIMIT) {
            self.tell_ways(sockets.ways());
        }
        for all in [&mut ways.own, &mut ways.seen, &mut ways.aside] {
            all.truncate(Ways::MOST);
            // Um número do repasse não é um endereço.
            all.retain(|it| number_of(*it).is_none() && it.port() != 0);
        }
        let any = |it: &SocketAddr| match it {
            SocketAddr::V4(_) => SocketAddr::from(([0, 0, 0, 0], 0)),
            SocketAddr::V6(_) => SocketAddr::from(([0_u16; 8], 0)),
        };
        let own = ways.own.iter().map(|it| Candidate::host(*it, "udp"));
        let seen = ways.seen.iter().chain(&ways.aside);
        let seen = seen.map(|it| Candidate::server_reflexive(*it, any(it), "udp"));
        for candidate in own.chain(seen).flatten() {
            self.rtc.add_remote_candidate(candidate);
        }
        let now = Instant::now();
        self.ways.1 = ways.seen;
        note(format_args!(
            "{}: tentativa {}: eu sou visto como {}, e o outro como {}",
            self.tag(),
            self.heard_ways,
            halves(&self.ways.0),
            halves(&self.ways.1)
        ));
        self.dig = Dig::new(&self.ways.0, &self.ways.1, now);
        (self.digs_since, self.timeout) = (now, now);
    }

    /// Entrega um datagrama, se for desta conexão.
    pub fn receive(
        &mut self,
        (from, to): (SocketAddr, SocketAddr),
        path: Path,
        data: &[u8],
        now: Instant,
    ) -> bool {
        // Escondido, o que vem por fora não é dela.
        if self.is_hidden && !self.is_near && path != Path::Relayed {
            return false;
        }
        // O que não for da chamada é ignorado, não derruba a conexão.
        let Ok(contents) = data.try_into() else { return false };
        let packet = Receive { proto: Protocol::Udp, source: from, destination: to, contents };
        let input = Input::Receive(now, packet);
        if !self.rtc.accepts(&input) {
            return false;
        }
        let kind = match data.first() {
            Some(0..=3) => "pergunta ou resposta de caminho",
            Some(20..=63) => "começo da cifra",
            _ => "conversa",
        };
        if !self.connected {
            let key = format!("{} {from} {to} {kind}", self.tag());
            let (age, from, to) = (self.age(), half(from), half(to));
            note_once(key, format_args!("{}: chegou {kind} de {from} em {to}{age}", self.tag()));
        }
        self.last_heard = now;
        // As perguntas de caminho vão por todos, também pelo que está de reserva: o que vale é por onde vem a
        // conversa. Contando com elas, uma ligação direta parecia passar pelo servidor várias vezes por minuto.
        let is_question = matches!(data.first(), Some(0..=3));
        let is_way = !self.connected || self.path.is_none() || !is_question;
        if is_way && self.connected && self.path != Some(path) {
            let by = if path == Path::Relayed { "pelo servidor" } else { "direto" };
            let key = format!("{} {by} {}", self.tag(), self.heard_ways);
            note_once(key, format_args!("{}: agora {by}{}", self.tag(), self.age()));
        }
        if is_way {
            (self.path, self.address) = (Some(path), Some(from));
        }
        // Um erro aqui aparece como conexão encerrada na próxima volta.
        let _ = self.rtc.handle_input(input);
        true
    }

    pub fn send(&mut self, message: &Control) {
        if let Some(mut channel) = self.channel.and_then(|id| self.rtc.channel(id)) {
            let _ = channel.write(true, &message.encode());
        }
    }

    /// Um pedaço de som só vai a quem está ouvindo e dando conta. O resto não se perde.
    pub fn radio(&mut self, message: &Control) {
        const MOST_QUEUED: usize = 96 * 1024;
        let is_sound = matches!(message, Control::Radio(RadioNote::Sound(_)));
        let queued = self.channel.and_then(|id| self.rtc.channel(id));
        let queued = queued.map_or(0, |mut channel| channel.buffered_amount());
        if self.connected && (!is_sound || (!self.deafened && queued < MOST_QUEUED)) {
            self.send(message);
        }
    }

    /// Troca o que falta mandar de uma das imagens, sem mexer no das outras.
    pub fn leave_later(&mut self, parts: Vec<Control>, kind: photo::Kind) {
        self.leaving.retain(|part| photo::kind(part) != kind);
        self.leaving.extend(parts);
    }

    /// Manda a foto animada aos poucos: os avisos e as mensagens passam na frente.
    pub fn send_motion(&mut self) {
        const MOST_QUEUED: usize = 32 * 1024;
        if self.leaving.is_empty() {
            return;
        }
        if let Some(mut channel) = self.channel.and_then(|id| self.rtc.channel(id))
            && channel.buffered_amount() < MOST_QUEUED
            && let Some(part) = self.leaving.front()
            && channel.write(true, &part.encode()).unwrap_or(false)
        {
            self.leaving.pop_front();
        }
    }

    /// Abre o canal dos arquivos, se ainda não existir.
    pub fn open_files(&mut self) {
        if self.files.is_none() && self.connected {
            let mut changes = self.rtc.sdp_api();
            self.files = Some(changes.add_channel(FILES.into()));
            // Só o primeiro canal da conexão precisa de um novo acordo.
            let _ = changes.apply();
        }
    }

    /// Abre um caminho para pacotes soltos, que não esperam uns pelos outros nem são repetidos. Um
    /// programa até a 0.15.4 não o conhece, e nada passa por ele.
    pub fn open_packets(&mut self) {
        if self.packets.is_none() && self.connected {
            let mut changes = self.rtc.sdp_api();
            let _ = changes.add_channel_with_config(ChannelConfig {
                label: PACKETS.into(),
                ordered: false,
                reliability: Reliability::MaxRetransmits { retransmits: 0 },
                ..ChannelConfig::default()
            });
            let _ = changes.apply();
        }
    }

    /// Um pacote que não couber agora se perde, como na rede. Os de voz são pequenos, e passam na
    /// frente.
    pub fn send_packet(&mut self, data: &[u8]) {
        const SMALL: usize = 400;
        const MOST_QUEUED: usize = 96 * 1024;
        if let Some(mut channel) = self.packets.and_then(|id| self.rtc.channel(id))
            && (data.len() <= SMALL || channel.buffered_amount() < MOST_QUEUED)
        {
            let _ = channel.write(true, data);
        }
    }

    /// Se cabe mais um bloco agora, sem atrasar a voz nem os avisos.
    pub fn has_room(&mut self, now: Instant) -> bool {
        let Some(channel) = self.files.and_then(|id| self.rtc.channel(id)) else { return false };
        let mut channel = channel;
        self.pace.beside(self.band.image(now));
        let flight = channel.set_window(self.pace.window());
        self.pace.carried(flight, now);
        let queued = channel.buffered_amount();
        self.pace.allows(queued, now)
    }

    pub fn send_block(&mut self, block: &[u8]) -> bool {
        let Some(mut channel) = self.files.and_then(|id| self.rtc.channel(id)) else {
            return false;
        };
        let is_sent = channel.write(true, block).unwrap_or(false);
        if is_sent {
            self.pace.spend(block.len());
        }
        is_sent
    }

    /// Troca a saída de voz, quando só depois da proposta se sabe quem é a pessoa.
    pub fn replace_sink(&mut self, sink: Box<dyn Sink>) {
        self.sink = sink;
    }

    /// Para medir de perto enquanto um arquivo sai.
    pub fn ping_every(&mut self, interval: Duration) {
        if self.pinged.elapsed() >= interval {
            self.ping();
        }
    }

    /// Uma vez a cada tanto, ou bem menos em uma conversa parada.
    pub fn ping_in_turn(&mut self, is_calm: bool) {
        // Recém-ligados, a medida do caminho ainda precisa se firmar.
        self.is_calm = is_calm && self.connected && self.created.elapsed() > PING_CALM * 2;
        self.ping_every(if self.is_calm { PING_CALM } else { Duration::ZERO });
    }

    pub fn ping(&mut self) {
        self.pinged = Instant::now();
        self.send(&Control::Ping(clock::now()));
    }

    /// Quem desligou o áudio total não recebe som nenhum, nem para jogar fora.
    const fn hears(&self) -> bool {
        self.told_mute && !self.deafened
    }

    pub fn speak(&mut self, at: u64, packet: &[u8]) {
        if !self.hears() {
            return;
        }
        let time = MediaTime::new(offset::mark(at, VOICE_RATE), Frequency::FORTY_EIGHT_KHZ);
        self.write(self.audio, None, time, packet);
    }

    pub fn play(&mut self, at: u64, packet: &[u8]) {
        if !self.hears() {
            return;
        }
        let time = MediaTime::new(offset::mark(at, VOICE_RATE), Frequency::FORTY_EIGHT_KHZ);
        self.write(self.sound, None, time, packet);
    }

    /// Se um quadro desta versão da minha tela vai para esta pessoa. Muda de versão em uma imagem completa: as
    /// outras dependem das de antes, que ela não tem.
    pub const fn takes(&mut self, lane: Lane) -> bool {
        if lane.is_light != self.is_on_light {
            if lane.is_light != self.wants_light || !lane.is_whole {
                return false;
            }
            self.is_on_light = lane.is_light;
        }
        true
    }

    pub fn show(&mut self, feed: Feed, mut at: u64, codec: Codec, data: &[u8]) {
        if feed == Feed::Screen {
            // Um instante depois do anterior.
            at = at.max(self.last_shown.saturating_add(1_000_000));
            self.last_shown = at;
        }
        let time = MediaTime::new(offset::mark(at, VIDEO_RATE), Frequency::NINETY_KHZ);
        self.write(self.video[feed], Some(codec), time, data);
    }

    fn write(&mut self, mid: Option<Mid>, codec: Option<Codec>, time: MediaTime, data: &[u8]) {
        if !self.connected {
            return;
        }
        let Some(writer) = mid.and_then(|mid| self.rtc.writer(mid)) else { return };
        let pt = writer
            .payload_params()
            .find(|params| ours(params.spec().codec) == codec)
            .map(str0m::format::PayloadParams::pt);
        if let Some(pt) = pt {
            let _ = writer.write(pt, Instant::now(), time, data.to_vec());
        }
    }

    pub fn ask_keyframe(&mut self, feed: Feed) {
        if let Some(mut writer) = self.video[feed].and_then(|mid| self.rtc.writer(mid)) {
            // Antes do primeiro quadro não há a quem pedir.
            let _ = writer.request_keyframe(None, KeyframeRequestKind::Pli);
        }
    }

    /// Diz quanto as minhas imagens precisam, em bits por segundo. Com zero, nada é sondado.
    /// `hope`: o que já coube na conexão com outra pessoa.
    pub fn need_video(&mut self, bitrate: u32, hope: Option<f64>, now: Instant) {
        self.band.is_relayed = self.path == Some(Path::Relayed);
        self.band.need(bitrate, hope, now, &mut self.rtc);
        let again = self.band.again();
        if self.again != again {
            self.again = again;
            for mid in Feed::ALL.into_iter().filter_map(|feed| self.video[feed]) {
                if let Some(stream) = self.rtc.direct_api().stream_tx_by_mid(mid, None) {
                    stream.set_echo(again);
                }
            }
            let times = again.map_or(1, |(_, more)| more + 1);
            note(format_args!("{}: cada pacote da imagem vai {times}x", self.tag()));
        }
        // Para o registro da conexão: por causa de quem a imagem de todos piorou, e quando.
        let fits = if bitrate == 0 { 0 } else { self.video_limit(bitrate) };
        if self.noted_fit.abs_diff(fits) > bitrate / 5 {
            self.noted_fit = fits;
            let tenths = |bits: u32| f64::from(bits / 100_000) / 10.0;
            let (fits, wanted) = (tenths(fits), tenths(bitrate));
            note(format_args!("{}: cabem {fits} de {wanted} Mb/s da imagem", self.tag()));
        }
    }

    /// O que já coube nesta.
    pub fn proven_band(&self) -> Option<f64> {
        self.band.proven()
    }

    /// Quanto do que elas pedem cabe nesta conexão.
    pub fn video_limit(&self, bitrate: u32) -> u32 {
        let most = match self.path {
            Some(Path::Relayed) if !self.is_hidden && !self.is_ample => RELAYED_VIDEO,
            Some(Path::Relayed) => AMPLE_VIDEO,
            None if self.is_hidden => AMPLE_VIDEO,
            _ => u32::MAX,
        };
        self.band.limit(bitrate, Instant::now()).min(most)
    }

    /// Despede-se, para a outra pessoa não esperar pelo silêncio.
    pub fn close(&mut self, sockets: &mut Sockets) {
        let _ = self.rtc.close();
        let _ = self.advance(sockets, Instant::now(), &mut Vec::new());
    }
}

const fn ours(codec: WireCodec) -> Option<Codec> {
    match codec {
        WireCodec::H264 => Some(Codec::H264),
        WireCodec::Av1 => Some(Codec::Av1),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_public_addresses_in_the_offer() {
        let sdp = "v=0\r\na=candidate:1 1 udp 2130706175 192.168.0.7 50000 typ host\r\n\
            a=candidate:2 1 udp 1694498559 200.1.2.3 41000 typ srflx raddr 0.0.0.0 rport 0\r\n\
            a=candidate:2 1 udp 1694498559 200.1.2.3 41000 typ srflx raddr 0.0.0.0 rport 0\r\n\
            a=candidate:x\r\n";
        let first: SocketAddr = "200.1.2.3:41000".parse().unwrap();
        assert_eq!(public(sdp), [first]);
        // Por outra placa. Uma versão antiga não separa, e a nova olha só a principal.
        let other = "a=candidate:3 1 udp 1694498558 100.9.9.9:1 9 typ srflx raddr 0.0.0.0 rport 0";
        let other = other.replace("100.9.9.9:1 9", "100.9.9.9 900");
        assert_eq!(public(&format!("{sdp}{other}\r\n")).len(), 2);
        for main in [MAIN, OTHER_MAIN] {
            assert_eq!(public(&format!("{sdp}{other}\r\n{main}1\r\n")), [first]);
        }
    }
}
