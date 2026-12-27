//! Quanto cabe na conexão até uma pessoa.
//!
//! O motor de rede mede a banda pelo atraso dos pacotes. Uma pausa curta, comum no Wi-Fi, parece
//! falta de banda para ele, e a estimativa cai a uma fração do que cabe, para voltar só muitos
//! segundos depois. Aqui, a cada queda, um eco diz se a conexão está mesmo cheia: com a fila
//! vazia, volta a valer o que já estava provado.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use str0m::Rtc;
use str0m::bwe::Bitrate;

use crate::pace::Image;

/// Palpite inicial, até a primeira medida, em bits por segundo.
pub const START_BPS: u32 = 8_000_000;
/// O resto da banda fica para voz e retransmissões, em porcentagem.
const VIDEO_SHARE: u64 = 80;
/// Abaixo disto a imagem não presta. Melhor atrasar.
const MIN_VIDEO_BPS: u32 = 300_000;
/// Intervalo para tentar de novo quando a banda medida é menor que a desejada.
const PROBE_EVERY: Duration = Duration::from_secs(3);
/// Por quanto tempo o que coube na conexão com outra pessoa ainda é só esperança nesta, e de onde ela
/// recomeça se não couber.
const HOPING: Duration = Duration::from_secs(10);
const CAUTIOUS: f64 = 4_000_000.0;
/// O que fica acima desta parte do provado não conta como queda.
const FELL: f64 = 0.9;
/// Espera na fila que ainda é variação normal.
const CLEAR: Duration = Duration::from_millis(25);
/// Sem perguntas repetidas mais perto que isto.
const ASK_EVERY: Duration = Duration::from_millis(80);
/// Enquanto a resposta não chega, a imagem continua como estava, por no máximo este tempo.
const DOUBT: Duration = Duration::from_millis(400);
const MOST_DOUBT: Duration = Duration::from_millis(900);
/// Com pouca fila no caminho, a falta de banda aparece como perda, e não como espera.
const TOO_LOST: f32 = 0.03;
/// Uma taxa está provada depois de valer por este tempo com a fila vazia.
const PROVEN: Duration = Duration::from_secs(4);
/// Voltar ao provado mais vezes que isto neste tempo quer dizer que ele não cabe mais.
const MOST_RETURNS: usize = 6;
const RETURNS: Duration = Duration::from_secs(15);
const SAME: Duration = Duration::from_millis(1200);
/// A partir desta ida e volta, esperar o reenvio do que se perdeu para a imagem à vista de todos.
const FAR: Duration = Duration::from_millis(140);
/// A partir daqui, a espera já se nota: com perdas o tempo todo, a imagem passava de 45 para 100 ms de
/// atraso com 60 ms de ida e volta. Mas não vale piorar a imagem por isso: só com lugar de sobra.
const MIDDLE: Duration = Duration::from_millis(35);
/// Então cada pacote vai duas ou três vezes, uma um pouco depois da outra: o que apaga uma não apaga as
/// outras. Um programa antigo também aproveita, porque elas chegam como um reenvio comum.
const AGAIN_AFTER: Duration = Duration::from_millis(30);
const AGAIN_AFTER_NEAR: Duration = Duration::from_millis(8);
/// Por quanto tempo depois da última perda. Em uma rota limpa, nada é gasto à toa.
const LOSSY: Duration = Duration::from_secs(120);
/// A partir de quanta perda valem três vias: com folga, e mesmo piorando a imagem.
const THRICE: (f32, f32) = (0.007, 0.02);
/// Quanto cabe por via, em relação ao que a imagem pede, para começar e para parar. Com perdas de vez em
/// quando, só com folga: uma parada rara incomoda menos que uma imagem pior.
const ROOM: (f64, f64) = (0.65, 0.55);
/// Em distâncias médias, só com lugar para a imagem inteira.
const WHOLE_ROOM: (f64, f64) = (0.97, 0.9);
/// Com perdas o tempo todo, a imagem ficaria parada metade dele: vale uma qualidade menor, enquanto cada
/// via ainda tiver esta taxa. Para começar e para parar.
const LEAST: (u32, u32) = (800_000, 600_000);
/// Ecos altos sem trégua por este tempo: a fila encheu e ficou. O motor só repara nela enquanto cresce,
/// e o atraso não voltaria mais. Então a imagem usa só esta parte, até a fila esvaziar.
const JAMMED: Duration = Duration::from_millis(1200);
const EASE: f64 = 0.65;
/// Se nem assim esvaziou, a fila não é minha, ou o caminho ficou mais longo: passa a ser o normal.
const NOT_MINE: Duration = Duration::from_secs(10);
/// Fila cheia há menos que isto, junto com muita perda, é falta de lugar: mais vias só piorariam.
const CROWDED: Duration = Duration::from_secs(3);
/// Perdas em tantas medidas deste tempo são o tempo todo. São duas medidas por segundo.
const OFTEN: usize = 8;
const LATELY: Duration = Duration::from_secs(30);

#[derive(Debug)]
pub struct Band {
    /// Última estimativa do motor.
    estimate: Option<f64>,
    /// O que as imagens pedem, sem contar as cópias.
    wanted: u32,
    /// Banda que as minhas imagens precisam. Zero quando a pessoa não está assistindo.
    needed: u32,
    probed: Instant,
    /// O pedido foi reduzido e sobe na próxima volta.
    lowered: bool,
    /// Menor eco visto, com a conexão livre.
    floor: Option<Duration>,
    /// A maior taxa que já coube sem encher a fila, e a que está sendo provada.
    proven: Option<f64>,
    proving: Option<(f64, Instant)>,
    /// Desde quando a estimativa está abaixo do provado.
    fell: Option<Instant>,
    asked: Option<Instant>,
    /// Os pacotes estão se perdendo mais do que uma rede sem fio explica.
    is_losing: bool,
    /// Quando o provado voltou a valer.
    returns: VecDeque<Instant>,
    /// Desde quando esta conexão vale pelo que coube na de outra pessoa.
    hoped: Option<Instant>,
    /// Quantas vezes já pediram um reenvio, e quando foram as últimas.
    requests: u64,
    requested: VecDeque<Instant>,
    /// Quantas vezes cada pacote está indo.
    copies: u32,
    /// Parte que se perde, em média, há uns segundos.
    loss: f32,
    /// Quando a fila esteve cheia por último.
    crowded: Option<Instant>,
    /// Desde quando nenhum eco volta depressa.
    jammed: Option<Instant>,
    /// Passa pelo servidor de alguém: o dobro sairia da internet dele.
    pub is_relayed: bool,
}

/// Tempo de alguns ecos, em conexões longas.
fn doubt(floor: Duration) -> Duration {
    (floor * 3).clamp(DOUBT, MOST_DOUBT)
}

impl Band {
    pub const fn new(now: Instant) -> Self {
        Self {
            estimate: None,
            wanted: 0,
            needed: 0,
            probed: now,
            lowered: false,
            floor: None,
            proven: None,
            proving: None,
            fell: None,
            asked: None,
            is_losing: false,
            returns: VecDeque::new(),
            hoped: None,
            requests: 0,
            requested: VecDeque::new(),
            copies: 1,
            loss: 0.0,
            crowded: None,
            jammed: None,
            is_relayed: false,
        }
    }

    /// O que vale a pena provar: mais que o necessário não faz diferença.
    fn useful(&self, estimate: f64) -> f64 {
        estimate.min(f64::from(self.needed))
    }

    /// O motor mudou a estimativa. Verdadeiro pede um eco agora.
    pub fn estimated(&mut self, estimate: f64, now: Instant) -> bool {
        self.estimate = Some(estimate);
        if self.needed == 0 {
            return false;
        }
        let useful = self.useful(estimate);
        let has_fallen = self.proven.is_some_and(|proven| useful < self.useful(proven) * FELL);
        if !has_fallen {
            self.fell = None;
        } else if self.fell.is_none() {
            self.fell = Some(now);
        }
        // O que caiu recomeça a ser provado de onde está.
        if self.proving.is_none_or(|(rate, _)| useful < rate * FELL) {
            self.proving = Some((useful, now));
        }
        self.asks(now)
    }

    /// Parte dos pacotes que se perdeu há pouco, de 0 a 1.
    pub fn lost(&mut self, part: f32) {
        self.is_losing = part > TOO_LOST;
        self.loss += (part - self.loss) * 0.1;
        if self.is_losing {
            self.proving = None;
            if self.fell.is_some() {
                self.give_up();
            }
        }
    }

    /// Quantos pedidos de reenvio das minhas imagens já chegaram, desde o começo.
    pub fn requested(&mut self, total: u64, now: Instant) {
        if total > self.requests {
            if self.requested.len() == OFTEN {
                self.requested.pop_front();
            }
            self.requested.push_back(now);
        }
        self.requests = total;
    }

    fn is_far(&self) -> bool {
        self.floor.is_some_and(|floor| floor >= FAR)
    }

    /// Há perdas o tempo todo.
    fn is_often(&self, now: Instant) -> bool {
        let first = self.requested.front().filter(|_| self.requested.len() == OFTEN);
        // Com mais de uma via, as perdas quase somem: vale o que se sabia delas por mais tempo.
        let lately = if self.copies > 1 { LOSSY } else { LATELY };
        first.is_some_and(|at| now.duration_since(*at) < lately)
    }

    /// Quantas vezes valeria mandar cada pacote. Uma, se esperar por um reenvio não custa caro.
    fn wants_copies(&self, now: Instant) -> u32 {
        let is_lossy = self.requested.back().is_some_and(|at| now.duration_since(*at) < LOSSY);
        let is_middle = self.floor.is_some_and(|floor| floor >= MIDDLE) && self.is_often(now);
        let is_crowded = self.crowded.is_some_and(|at| now.duration_since(at) < CROWDED);
        if !(self.is_far() || is_middle)
            || !is_lossy
            || self.is_relayed
            || (is_crowded && self.is_losing)
        {
            1
        } else if self.is_far() && self.loss >= THRICE.0 {
            3
        } else {
            2
        }
    }

    /// Quantas cabem agora.
    fn choose_copies(&self, wanted: u32, bitrate: u32, now: Instant) -> u32 {
        let (is_often, is_far) = (self.is_often(now), self.is_far());
        let whole = if is_far { ROOM } else { WHOLE_ROOM };
        let share = self.share(now);
        let fits = |copies: &u32| {
            let each = share / copies;
            let part = f64::from(each) / f64::from(bitrate.max(1));
            let is_on = *copies <= self.copies;
            let is_worth = is_far && is_often && (*copies == 2 || self.loss >= THRICE.1);
            let (room, least) = if is_on { (whole.1, LEAST.1) } else { (whole.0, LEAST.0) };
            part >= room || (is_worth && each >= least)
        };
        (2..=wanted).rev().find(fits).unwrap_or(1)
    }

    /// Quanto depois mandar cada pacote de novo, e quantas vezes. `None`: uma vez só.
    pub fn again(&self) -> Option<(Duration, usize)> {
        let after = if self.is_far() { AGAIN_AFTER } else { AGAIN_AFTER_NEAR };
        (self.copies > 1).then_some((after, self.copies as usize - 1))
    }

    fn asks(&mut self, now: Instant) -> bool {
        let is_early = self.asked.is_some_and(|at| now.duration_since(at) < ASK_EVERY);
        let asks = self.fell.is_some() && !is_early;
        if asks {
            self.asked = Some(now);
        }
        asks
    }

    /// Verdadeiro pede outro eco. Chamar várias vezes por segundo.
    pub fn wants_echo(&mut self, now: Instant) -> bool {
        self.asks(now)
    }

    /// Quando perguntar de novo, enquanto houver dúvida.
    pub fn next_echo(&self) -> Option<Instant> {
        self.fell.and(self.asked).map(|at| at + ASK_EVERY)
    }

    /// Um eco voltou.
    pub fn heard(&mut self, echo: Duration, now: Instant, rtc: &mut Rtc) {
        // Sobe um pouco com o tempo, para o caso de o caminho ter mudado.
        let floor = self.floor.map_or(echo, |floor| (floor + floor / 1000).min(echo));
        self.floor = Some(floor);
        if echo <= floor + CLEAR.max(floor / 4) {
            self.jammed = None;
        } else if now.duration_since(*self.jammed.get_or_insert(now)) > NOT_MINE {
            (self.floor, self.jammed) = (Some(echo), None);
        }
        let Some(estimate) = self.estimate.filter(|_| self.needed > 0) else { return };
        if self.is_losing || echo > floor + CLEAR.max(floor / 4) {
            // A fila está enchendo: nada fica provado agora.
            self.proving = None;
            if echo > floor + CLEAR.max(floor / 4) {
                self.crowded = Some(now);
            }
            if self.hoped.take().is_some_and(|at| now.duration_since(at) < HOPING) {
                // A internet dela é menor que a dos outros: recomeça de baixo.
                rtc.bwe().reset(Bitrate::from(CAUTIOUS));
                (self.estimate, self.lowered) = (Some(CAUTIOUS), true);
                return self.give_up();
            }
            let is_late = |since| now.duration_since(since) > doubt(floor);
            if self.fell.is_some_and(|since| self.is_losing || is_late(since)) {
                self.give_up();
            }
            return;
        }
        let useful = self.useful(estimate);
        let (rate, since) = *self.proving.get_or_insert((useful, now));
        if self.fell.is_none() && now.duration_since(since) >= PROVEN {
            self.proving = Some((useful, now));
            self.proven = Some(self.proven.map_or(rate, |proven| proven.max(rate)));
        }
        let (Some(proven), Some(fell)) = (self.proven, self.fell) else { return };
        // Um eco de antes da queda não diz nada sobre ela.
        if now.duration_since(fell) < echo {
            return;
        }
        while self.returns.front().is_some_and(|at| now.duration_since(*at) > RETURNS) {
            self.returns.pop_front();
        }
        // Depois de uma pausa, o motor ainda cai algumas vezes: é tudo uma volta só.
        let is_same = self.returns.back().is_some_and(|at| now.duration_since(*at) < SAME);
        if !is_same && self.returns.len() >= MOST_RETURNS {
            return self.give_up();
        }
        if !is_same {
            self.returns.push_back(now);
        }
        rtc.bwe().reset(Bitrate::from(proven));
        self.estimate = Some(proven);
        self.fell = None;
        // O pedido é refeito, porque a medida recomeçou.
        self.lowered = true;
    }

    /// A queda é de verdade: vale a estimativa, e o que couber agora será provado de novo.
    fn give_up(&mut self) {
        (self.proven, self.proving, self.fell) = (None, None, None);
        self.returns.clear();
    }

    /// Quanto da taxa pedida pelas minhas imagens cabe agora, e quanto a conexão leva ao todo, em
    /// bytes por segundo. `None` sem imagem nenhuma saindo.
    pub fn image(&self, now: Instant) -> Option<Image> {
        let part = || f64::from(self.limit(self.wanted, now)) / f64::from(self.wanted);
        (self.needed > 0 && self.wanted > 0)
            .then(|| Image { part: part(), whole: f64::from(self.share(now)) / 8.0 })
    }

    /// O que já coube aqui de verdade, enquanto as minhas imagens saem.
    pub fn proven(&self) -> Option<f64> {
        self.proven.filter(|_| self.needed > 0)
    }

    /// Diz quanto as minhas imagens precisam, em bits por segundo. Com zero, nada é sondado.
    ///
    /// `hope` é o que já coube na conexão com outra pessoa. A imagem é a mesma para todos: se quem
    /// chega começasse do palpite, a de quem já assiste pioraria até esta ser medida.
    pub fn need(&mut self, bitrate: u32, hope: Option<f64>, now: Instant, rtc: &mut Rtc) {
        let wanted = if bitrate > 0 { self.wants_copies(now) } else { 1 };
        self.copies = self.choose_copies(wanted, bitrate, now);
        self.wanted = bitrate;
        // Procura lugar para todas antes de começar.
        let bitrate = bitrate.saturating_mul(wanted);
        let needed = u32::try_from(u64::from(bitrate) * 100 / VIDEO_SHARE).unwrap_or(u32::MAX);
        let is_new = self.needed == 0 && needed > 0 && self.proven.is_none();
        let known = self.estimate.unwrap_or_else(|| f64::from(START_BPS));
        if let Some(hope) = hope.filter(|hope| is_new && *hope > known) {
            let hope = hope.min(f64::from(needed));
            rtc.bwe().reset(Bitrate::from(hope));
            (self.estimate, self.hoped) = (Some(hope), Some(now));
        }
        let is_short = self.estimate.is_some_and(|estimate| estimate < f64::from(needed));
        let full = Bitrate::from(f64::from(needed));
        // Só um pedido maior que o anterior faz a conexão procurar mais banda. O menor precisa
        // ser visto antes, em outra volta. Sem isto, ela não sobe mais depois de uma queda.
        if self.needed != needed || self.lowered {
            rtc.bwe().set_bitrate(Bitrate::ZERO, full);
            (self.needed, self.lowered) = (needed, false);
        } else if is_short && now.duration_since(self.probed) > PROBE_EVERY {
            rtc.bwe().set_bitrate(Bitrate::ZERO, full * 0.5);
            (self.probed, self.lowered) = (now, true);
        }
    }

    /// Quanto do que as imagens pedem cabe nesta conexão.
    pub fn limit(&self, bitrate: u32, now: Instant) -> u32 {
        let share = self.share(now) / self.copies;
        share.clamp(MIN_VIDEO_BPS.min(bitrate), bitrate)
    }

    /// Quanto há para as imagens, em bits por segundo.
    fn share(&self, now: Instant) -> u32 {
        let estimate = self.estimate.unwrap_or_else(|| f64::from(START_BPS));
        let doubt = doubt(self.floor.unwrap_or_default());
        let is_doubtful = self.fell.is_some_and(|since| now.duration_since(since) < doubt);
        let estimate =
            if is_doubtful { estimate.max(self.proven.unwrap_or(0.0)) } else { estimate };
        let is_jammed = self.jammed.is_some_and(|since| now.duration_since(since) > JAMMED);
        let estimate = if is_jammed { estimate * EASE } else { estimate };
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        u32::try_from(estimate as u64 * VIDEO_SHARE / 100).unwrap_or(u32::MAX)
    }
}

#[cfg(test)]
mod tests {
    //! Dois motores de rede de verdade ligados por uma conexão simulada, em tempo acelerado.

    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    use std::net::SocketAddr;

    use str0m::bwe::BweKind;
    use str0m::change::{SdpAnswer, SdpOffer};
    use str0m::format::Codec;
    use str0m::media::{Direction, Frequency, MediaKind, MediaTime, Mid};
    use str0m::net::{Protocol, Receive};
    use str0m::{Candidate, Event, Input, Output};

    use super::*;

    /// O que a imagem pede, em bits por segundo.
    const TARGET: u32 = 5_900_000;

    #[derive(Clone, Copy)]
    struct Net {
        /// Bits por segundo, e quanto passa a ser depois de um minuto.
        capacity: [f64; 2],
        /// Fila do roteador, em segundos. O que passa disto se perde.
        queue: f64,
        /// Pausas do Wi-Fi: quanto duram e o intervalo médio entre elas, em segundos.
        pause: (f64, f64),
        /// A tela alterna entre parada e em movimento.
        rests: bool,
        /// Parte dos pacotes que se perde ao acaso.
        loss: f64,
        /// Quanto demora de uma ponta à outra, em segundos.
        delay: f64,
    }

    const FAST: Net = Net {
        capacity: [50e6; 2],
        queue: 0.25,
        pause: (0.0, 1e9),
        rests: false,
        loss: 0.0,
        delay: 0.043,
    };

    /// Sorteio que se repete igual a cada vez.
    struct Luck(u64);

    impl Luck {
        #[allow(clippy::cast_precision_loss)]
        fn part(&mut self) -> f64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            (self.0 >> 11) as f64 / (1_u64 << 53) as f64
        }

        fn around(&mut self, mean: f64) -> f64 {
            -mean * (1.0 - self.part()).ln()
        }
    }

    struct Way {
        free: f64,
        last: f64,
        paused_until: f64,
        next_pause: f64,
    }

    impl Way {
        /// Quando este pacote chega. `None` se não couber na fila.
        fn carry(&mut self, net: Net, luck: &mut Luck, now: f64, bytes: usize) -> Option<f64> {
            let start = self.free.max(now);
            if start - now > net.queue || (net.loss > 0.0 && luck.part() < net.loss) {
                return None;
            }
            if now >= self.next_pause {
                self.paused_until = now + net.pause.0;
                self.next_pause = now + net.pause.1 * (0.5 + luck.part());
            }
            #[allow(clippy::cast_precision_loss)]
            let bits = (bytes + 40) as f64 * 8.0;
            self.free = start + bits / net.capacity[usize::from(now > 60.0)];
            let at = self.free.max(self.paused_until) + net.delay + luck.around(0.002);
            self.last = self.last.max(at);
            Some(self.last)
        }
    }

    #[derive(Debug, Default)]
    struct Seen {
        /// Parte do tempo com menos de 85% da taxa pedida.
        poor: f64,
        /// Menor parte da taxa pedida.
        worst: f64,
        /// Espera na fila que quase nunca é passada, em segundos.
        wait: f64,
        lost: f64,
    }

    /// Quando chega, ordem, para quem e o quê.
    type Flying = (u64, u64, usize, Vec<u8>);

    struct Lab {
        start: Instant,
        net: Net,
        luck: Luck,
        ways: [Way; 2],
        flying: BinaryHeap<Reverse<Flying>>,
        count: u64,
        sent: f64,
        lost: f64,
    }

    impl Lab {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        fn send(&mut self, from: usize, now: f64, data: Vec<u8>) {
            let arrives = self.ways[from].carry(self.net, &mut self.luck, now, data.len());
            if from == 0 {
                self.sent += 1.0;
                self.lost += f64::from(u8::from(arrives.is_none()));
            }
            if let Some(at) = arrives {
                self.count += 1;
                self.flying.push(Reverse(((at * 1e9) as u64, self.count, 1 - from, data)));
            }
        }

        /// Esvazia a saída de um motor. Devolve quando ele quer voltar.
        fn drain(&mut self, who: usize, rtc: &mut Rtc, band: &mut Band, now: f64) -> f64 {
            loop {
                match rtc.poll_output().unwrap() {
                    Output::Timeout(at) => return at.duration_since(self.start).as_secs_f64(),
                    Output::Transmit(packet) => self.send(who, now, packet.contents.to_vec()),
                    Output::Event(event) if who == 0 => match event {
                        Event::EgressBitrateEstimate(BweKind::Twcc { estimate, .. }) => {
                            band.estimated(estimate.as_f64(), self.at(now));
                        }
                        Event::PeerStats(stats) => {
                            band.lost(stats.egress_loss_fraction.unwrap_or(0.0));
                        }
                        _ => {}
                    },
                    Output::Event(_) => {}
                }
            }
        }

        fn at(&self, now: f64) -> Instant {
            self.start + Duration::from_secs_f64(now)
        }
    }

    fn connect(start: Instant, places: [SocketAddr; 2]) -> ([Rtc; 2], Mid) {
        let mut both = places.map(|place| {
            let mut rtc = Rtc::builder()
                .clear_codecs()
                .enable_opus(true, false)
                .enable_h264(true)
                .enable_bwe(Some(Bitrate::from(f64::from(START_BPS))))
                .set_stats_interval(Some(Duration::from_millis(500)))
                .set_send_buffer_video(4096)
                .set_sctp_max_buffered_amount(24 * 1024 * 1024)
                .build(start);
            rtc.add_local_candidate(Candidate::host(place, "udp").unwrap());
            rtc
        });
        let [a, b] = &mut both;
        let mut changes = a.sdp_api();
        let video = changes.add_media(MediaKind::Video, Direction::SendRecv, None, None, None);
        let (offer, waiting) = changes.apply().unwrap();
        let offer = SdpOffer::from_sdp_string(&offer.to_sdp_string()).unwrap();
        let answer = b.sdp_api().accept_offer(offer).unwrap().to_sdp_string();
        a.sdp_api().accept_answer(waiting, SdpAnswer::from_sdp_string(&answer).unwrap()).unwrap();
        (both, video)
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn show(rtc: &mut Rtc, video: Mid, now: (Instant, f64), bytes: f64) {
        show_kind(rtc, video, now, bytes, 0x41);
    }

    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    fn show_kind(rtc: &mut Rtc, video: Mid, now: (Instant, f64), bytes: f64, kind: u8) {
        let Some(writer) = rtc.writer(video) else { return };
        let is_h264 = |params: &&str0m::format::PayloadParams| params.spec().codec == Codec::H264;
        let Some(pt) = writer.payload_params().find(is_h264).map(|params| params.pt()) else {
            return;
        };
        let mut data = vec![0, 0, 0, 1, kind];
        data.resize(5 + bytes.max(120.0) as usize, 0xAB);
        let time = MediaTime::new((now.1 * 90_000.0) as u64, Frequency::NINETY_KHZ);
        let _ = writer.write(pt, now.0, time, data);
    }

    /// Dois minutos de transmissão. As medidas começam depois dos primeiros dez segundos.
    fn watch(net: Net, seed: u64) -> Seen {
        let start = Instant::now();
        let places = ["1.1.1.1:1000", "2.2.2.2:2000"].map(|place| place.parse().unwrap());
        let (mut both, video) = connect(start, places);
        let mut luck = Luck(0x9E37_79B9_7F4A_7C15 ^ (seed << 40));
        let ways = [(); 2].map(|()| {
            let next_pause = luck.around(net.pause.1);
            Way { free: 0.0, last: 0.0, paused_until: 0.0, next_pause }
        });
        let flying = BinaryHeap::new();
        let mut lab = Lab { start, net, luck, ways, flying, count: 0, sent: 0.0, lost: 0.0 };
        let mut band = Band::new(start);
        let (mut frame, mut tick, mut now) = (0.0, 0.0, 0.0_f64);
        let mut echoes: Vec<(f64, f64, bool)> = Vec::new();
        let (mut rate, mut poor, mut worst) = (f64::from(TARGET), Vec::new(), 1.0_f64);
        let mut waits = Vec::new();
        while now < 120.0 {
            let [a, b] = &mut both;
            let wakes = [lab.drain(0, a, &mut band, now), lab.drain(1, b, &mut band, now)];
            #[allow(clippy::cast_precision_loss)]
            let arrives = lab.flying.peek().map_or(f64::MAX, |it| it.0.0 as f64 / 1e9);
            let echo = echoes.iter().map(|echo| echo.0).fold(f64::MAX, f64::min);
            let next = [wakes[0], wakes[1], arrives, echo, frame, tick];
            now = next.into_iter().fold(f64::MAX, f64::min).max(now + 0.000_05);
            let at = lab.at(now);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let nanos = (now * 1e9) as u64;
            while lab.flying.peek().is_some_and(|it| it.0.0 <= nanos) {
                let Some(Reverse((_, _, to, data))) = lab.flying.pop() else { break };
                let (source, destination) = (places[1 - to], places[to]);
                let contents = data.as_slice().try_into().unwrap();
                let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                let _ = both[to].handle_input(Input::Receive(at, packet));
                lab.drain(to, &mut both[to], &mut band, now);
            }
            for (rtc, wake) in both.iter_mut().zip(wakes) {
                if wake <= now {
                    rtc.handle_input(Input::Timeout(at)).unwrap();
                }
            }
            let is_usual = now >= tick;
            if band.wants_echo(at) || is_usual {
                // Um aviso pequeno, que espera nas mesmas filas.
                let there = lab.ways[0].carry(net, &mut lab.luck, now, 60);
                let back = there.and_then(|at| lab.ways[1].carry(net, &mut lab.luck, at, 60));
                echoes.extend(back.map(|back| (back, now, is_usual)));
            }
            echoes.retain(|(back, sent, is_usual)| {
                if *back <= now {
                    band.heard(Duration::from_secs_f64(now - sent), at, &mut both[0]);
                    waits.extend((*is_usual && now > 10.0).then_some(now - sent - 0.086));
                }
                *back > now
            });
            let limit = f64::from(band.limit(TARGET, at));
            if (limit - rate).abs() > rate * 0.05 {
                rate = limit;
            }
            if now >= frame {
                frame += 1.0 / 60.0;
                let is_resting = net.rests && (now / 7.0) % 2.0 < 1.0;
                let motion = if is_resting { 0.04 } else { 0.75 + 0.25 * (now * 0.7).sin() };
                let bytes = rate * motion / 480.0 * (0.7 + lab.luck.around(0.3));
                show(&mut both[0], video, (at, now), bytes);
            }
            if is_usual {
                tick += 0.5;
                band.need(TARGET, None, at, &mut both[0]);
                if now > 10.0 {
                    let part = limit / f64::from(TARGET);
                    poor.push(part < 0.85);
                    worst = worst.min(part);
                }
            }
        }
        waits.sort_by(f64::total_cmp);
        #[allow(clippy::cast_precision_loss)]
        let poor = poor.iter().filter(|it| **it).count() as f64 / poor.len() as f64;
        let wait = waits[waits.len() * 95 / 100];
        Seen { poor, worst, wait, lost: lab.lost / lab.sent }
    }

    /// Alguém passa a assistir a uma tela que já estava no ar. Uma imagem completa tem `whole` bytes.
    /// As duas pontas seguem as regras do programa: quem envia repete a imagem parada de tempos em
    /// tempos, e quem espera pede de novo. Devolve quando ela aparece.
    fn arrive(net: Net, seed: u64, whole: f64, is_still: bool) -> Option<f64> {
        const BEATS: [f64; 4] = [0.1, 0.25, 0.5, 1.0];
        let (mut beat, mut beats) = (f64::MAX, 0);
        let start = Instant::now();
        let places = ["1.1.1.1:1000", "2.2.2.2:2000"].map(|place| place.parse().unwrap());
        let (mut both, video) = connect(start, places);
        let mut luck = Luck(0x9E37_79B9_7F4A_7C15 ^ (seed << 40) ^ seed);
        let ways = [(); 2].map(|()| Way {
            free: 0.0,
            last: 0.0,
            paused_until: 0.0,
            next_pause: luck.around(net.pause.1),
        });
        let flying = BinaryHeap::new();
        let mut lab = Lab { start, net, luck, ways, flying, count: 0, sent: 0.0, lost: 0.0 };
        let mut band = Band::new(start);
        let (mut frame, mut tick, mut now) = (1.0, 0.0, 0.0_f64);
        // O pedido chega junto com o aviso de que esta pessoa assiste.
        let (mut wanted, mut last_whole, mut asked, mut again) = (true, -9.0, -9.0, 2.5);
        let mut lost = true;
        while now < 21.0 {
            let mut seen = Vec::new();
            let mut wakes = [0.0; 2];
            for who in 0..2 {
                wakes[who] = loop {
                    match both[who].poll_output().unwrap() {
                        Output::Timeout(at) => break at.duration_since(start).as_secs_f64(),
                        Output::Transmit(packet) => lab.send(who, now, packet.contents.to_vec()),
                        Output::Event(Event::KeyframeRequest(_)) => {
                            wanted = true;
                        }
                        Output::Event(Event::EgressBitrateEstimate(BweKind::Twcc {
                            estimate,
                            ..
                        })) if who == 0 => {
                            band.estimated(estimate.as_f64(), lab.at(now));
                        }
                        Output::Event(Event::MediaData(media)) if who == 1 => seen.push(media),
                        Output::Event(_) => {}
                    }
                };
            }
            for media in seen {
                let is_whole = media.data.get(4) == Some(&0x65);
                lost = !is_whole && (lost || !media.contiguous);
                if !lost {
                    return Some(now - 1.0);
                }
                if now - asked > 0.3 {
                    asked = now;
                    if let Some(mut writer) = both[1].writer(video) {
                        use str0m::media::KeyframeRequestKind;
                        let _ = writer.request_keyframe(None, KeyframeRequestKind::Pli);
                    }
                }
            }
            #[allow(clippy::cast_precision_loss)]
            let arrives = lab.flying.peek().map_or(f64::MAX, |it| it.0.0 as f64 / 1e9);
            let next = [wakes[0], wakes[1], arrives, frame, tick, again];
            now = next.into_iter().fold(f64::MAX, f64::min).max(now + 0.000_05);
            let at = lab.at(now);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let nanos = (now * 1e9) as u64;
            while lab.flying.peek().is_some_and(|it| it.0.0 <= nanos) {
                let Some(Reverse((_, _, to, data))) = lab.flying.pop() else { break };
                let (source, destination) = (places[1 - to], places[to]);
                let contents = data.as_slice().try_into().unwrap();
                let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                let _ = both[to].handle_input(Input::Receive(at, packet));
                if to == 0 {
                    break;
                }
            }
            for (rtc, wake) in both.iter_mut().zip(wakes) {
                if wake <= now {
                    rtc.handle_input(Input::Timeout(at)).unwrap();
                }
            }
            if now >= again {
                // Pelo canal de avisos, que não perde nada.
                (again, wanted) = (now + 1.5, true);
            }
            if now >= tick {
                tick += 0.1;
                band.need(TARGET, None, at, &mut both[0]);
            }
            if now >= frame {
                frame += 1.0 / 60.0;
                let rate = f64::from(band.limit(TARGET, at));
                if wanted && now - last_whole >= 1.0 {
                    (wanted, last_whole, beats, beat) = (false, now, 0, now + BEATS[0]);
                    show_kind(&mut both[0], video, (at, now), whole, 0x65);
                } else if !is_still {
                    show(&mut both[0], video, (at, now), rate / 480.0);
                } else if now >= beat {
                    beats = (beats + 1).min(BEATS.len() - 1);
                    beat = now + BEATS[beats];
                    show(&mut both[0], video, (at, now), 200.0);
                }
            }
        }
        None
    }

    /// O que quem assiste vê em um minuto.
    #[derive(Debug, Default)]
    struct Watched {
        /// Paradas de mais de um quarto de segundo, por minuto, e a pior, em segundos.
        stops: u32,
        worst: f64,
        /// Parte do tempo com a imagem parada.
        frozen: f64,
        /// Imagens inteiras pedidas de novo, por minuto.
        whole: u32,
        /// Do quadro sair até aparecer: o de sempre e o que quase nunca é passado, em segundos.
        delay: [f64; 2],
        /// A taxa em que a imagem ficou, em milhões de bits por segundo.
        rate: f64,
        /// Quantas vezes cada pacote foi, em média.
        copies: f64,
    }

    /// Um minuto de tela, com as regras de quem envia e de quem assiste.
    fn follow(net: Net, seed: u64, target: u32) -> Watched {
        let start = Instant::now();
        let places = ["1.1.1.1:1000", "2.2.2.2:2000"].map(|place| place.parse().unwrap());
        let (mut both, video) = connect(start, places);
        let mut luck = Luck(0x9E37_79B9_7F4A_7C15 ^ (seed << 40) ^ seed);
        let ways = [(); 2].map(|()| Way {
            free: 0.0,
            last: 0.0,
            paused_until: 0.0,
            next_pause: luck.around(net.pause.1),
        });
        let flying = BinaryHeap::new();
        let mut lab = Lab { start, net, luck, ways, flying, count: 0, sent: 0.0, lost: 0.0 };
        let mut band = Band::new(start);
        let (mut frame, mut tick, mut now) = (1.0, 0.0, 0.0_f64);
        let (mut wanted, mut last_whole, mut asked) = (true, -9.0, -9.0);
        let (mut lost, mut last_shown) = (true, 10.0_f64);
        let mut copies = Vec::new();
        let mut echoes: Vec<(f64, f64)> = Vec::new();
        let (mut all, mut delays, mut rates) = (Watched::default(), Vec::new(), Vec::new());
        while now < 70.0 {
            let mut seen = Vec::new();
            let mut wakes = [0.0; 2];
            for who in 0..2 {
                wakes[who] = loop {
                    match both[who].poll_output().unwrap() {
                        Output::Timeout(at) => break at.duration_since(start).as_secs_f64(),
                        Output::Transmit(packet) => lab.send(who, now, packet.contents.to_vec()),
                        Output::Event(Event::KeyframeRequest(_)) => wanted = true,
                        Output::Event(Event::EgressBitrateEstimate(BweKind::Twcc {
                            estimate,
                            ..
                        })) if who == 0 => {
                            band.estimated(estimate.as_f64(), lab.at(now));
                        }
                        Output::Event(Event::PeerStats(stats)) if who == 0 => {
                            band.lost(stats.egress_loss_fraction.unwrap_or(0.0));
                        }
                        Output::Event(Event::MediaEgressStats(stats)) if who == 0 => {
                            band.requested(stats.nacks, lab.at(now));
                        }
                        Output::Event(Event::MediaData(media)) if who == 1 => seen.push(media),
                        Output::Event(_) => {}
                    }
                };
            }
            for media in seen {
                let is_whole = media.data.get(4) == Some(&0x65);
                lost = !is_whole && (lost || !media.contiguous);
                if lost && now - asked > 0.3 {
                    asked = now;
                    if let Some(mut writer) = both[1].writer(video) {
                        use str0m::media::KeyframeRequestKind;
                        let _ = writer.request_keyframe(None, KeyframeRequestKind::Pli);
                    }
                }
                if !lost && now > 10.0 {
                    let gap = now - last_shown;
                    if gap > 0.25 {
                        all.stops += 1;
                        all.frozen += gap / 60.0;
                    }
                    all.worst = all.worst.max(gap);
                    delays.push(now - media.time.as_seconds());
                    last_shown = now;
                }
            }
            #[allow(clippy::cast_precision_loss)]
            let arrives = lab.flying.peek().map_or(f64::MAX, |it| it.0.0 as f64 / 1e9);
            let echo = echoes.iter().map(|echo| echo.0).fold(f64::MAX, f64::min);
            let next = [wakes[0], wakes[1], arrives, echo, frame, tick];
            now = next.into_iter().fold(f64::MAX, f64::min).max(now + 0.000_05);
            let at = lab.at(now);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let nanos = (now * 1e9) as u64;
            while lab.flying.peek().is_some_and(|it| it.0.0 <= nanos) {
                let Some(Reverse((_, _, to, data))) = lab.flying.pop() else { break };
                let (source, destination) = (places[1 - to], places[to]);
                let contents = data.as_slice().try_into().unwrap();
                let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                let _ = both[to].handle_input(Input::Receive(at, packet));
                if to == 0 {
                    break;
                }
            }
            for (rtc, wake) in both.iter_mut().zip(wakes) {
                if wake <= now {
                    rtc.handle_input(Input::Timeout(at)).unwrap();
                }
            }
            let is_usual = now >= tick;
            if band.wants_echo(at) || is_usual {
                let there = lab.ways[0].carry(net, &mut lab.luck, now, 60);
                let back = there.and_then(|at| lab.ways[1].carry(net, &mut lab.luck, at, 60));
                echoes.extend(back.map(|back| (back, now)));
            }
            echoes.retain(|(back, sent)| {
                if *back <= now {
                    band.heard(Duration::from_secs_f64(now - sent), at, &mut both[0]);
                }
                *back > now
            });
            if is_usual {
                tick += 0.5;
                band.need(target, None, at, &mut both[0]);
                let echo = band.again();
                if now > 10.0 {
                    copies.push(f64::from(band.copies));
                }
                if let Some(stream) = both[0].direct_api().stream_tx_by_mid(video, None) {
                    stream.set_echo(echo);
                }
            }
            if now >= frame {
                frame += 1.0 / 60.0;
                let rate = f64::from(band.limit(target, at));
                if now > 10.0 {
                    rates.push(rate / 1e6);
                }
                if wanted && now - last_whole >= 1.0 {
                    (wanted, last_whole) = (false, now);
                    all.whole += u32::from(now > 10.0);
                    // Uma imagem inteira pesa como uns seis quadros.
                    show_kind(&mut both[0], video, (at, now), rate / 80.0, 0x65);
                } else {
                    let bytes = rate / 480.0 * (0.7 + lab.luck.around(0.3));
                    show(&mut both[0], video, (at, now), bytes);
                }
            }
        }
        // O que ficou parado até o fim também conta.
        all.frozen += (now - last_shown) / 60.0;
        all.worst = all.worst.max(now - last_shown);
        delays.sort_by(f64::total_cmp);
        if !delays.is_empty() {
            all.delay = [delays[delays.len() / 2], delays[delays.len() * 95 / 100]];
        }
        #[allow(clippy::cast_precision_loss)]
        let rate = rates.iter().sum::<f64>() / rates.len() as f64;
        all.rate = rate;
        #[allow(clippy::cast_precision_loss)]
        let copies = copies.iter().sum::<f64>() / copies.len() as f64;
        all.copies = copies;
        all
    }

    /// O que se perde em uma rota de um lado ao outro do planeta não para a imagem. Antes, com uma perda
    /// em mil, ela ficava parada a maior parte do tempo: o reenvio chegava quando ninguém o aceitava mais.
    #[test]
    fn a_friend_far_away_still_sees_the_screen_move() {
        let far = Net { delay: 0.1565, ..FAST };
        let near = Net { delay: 0.045, capacity: [100e6; 2], ..FAST };
        let tight = |capacity| Net { loss: 0.01, capacity: [capacity; 2], ..far };
        // A rede, o que a imagem pede, quanto dela pode ficar parada e a menor taxa aceita.
        for (name, net, target, frozen, rate) in [
            ("90 ms, 0,1%", Net { loss: 0.001, ..near }, 20_000_000, 0.02, 19.0),
            ("90 ms, 1%", Net { loss: 0.01, ..near }, 20_000_000, 0.08, 19.0),
            ("313 ms, limpa", far, 20_000_000, 0.01, 19.0),
            ("313 ms, 0,1%", Net { loss: 0.001, ..far }, 6_000_000, 0.03, 5.5),
            ("313 ms, 0,1%, forte", Net { loss: 0.001, ..far }, 20_000_000, 0.03, 15.0),
            ("313 ms, 1%", Net { loss: 0.01, ..far }, 6_000_000, 0.1, 5.5),
            ("313 ms, 1%, forte", Net { loss: 0.01, ..far }, 20_000_000, 0.15, 11.0),
            // Sem lugar para as duas vias, a qualidade cede, e a imagem anda.
            ("313 ms, 1%, cabem 20", tight(20e6), 20_000_000, 0.2, 5.0),
            ("313 ms, 1%, cabem 8", tight(8e6), 6_000_000, 0.25, 1.8),
            ("313 ms, 1%, cabem 4", tight(4e6), 6_000_000, 0.25, 1.0),
        ] {
            for seed in 1..=2 {
                let seen = follow(net, seed, target);
                println!("{name}: {seen:.3?}");
                assert!(seen.frozen < frozen && seen.rate > rate, "{name}: {seen:?}");
                // De graça onde não precisa. Longe, sempre que há perda. Perto, só quando a conexão prova que
                // cabem duas inteiras, o que com perdas nem sempre acontece: sem elas, é como sem isto.
                let is_far = net.delay > 0.1;
                assert!(net.loss > 0.0 || seen.copies < 1.1, "{name}: {seen:?}");
                assert!(!is_far || net.loss <= 0.0 || seen.copies > 1.5, "{name}: {seen:?}");
                assert!(is_far || seen.delay[0] < 0.17, "{name}: {seen:?}");
            }
        }
    }

    /// Com muita distância, mais de mil pacotes saem antes da primeira resposta. Esquecidos, a fila
    /// crescia sem ninguém ver, e o atraso ia de 0,2 para mais de 3 segundos.
    #[test]
    fn the_delay_does_not_grow_with_the_distance() {
        for seed in 1..=2 {
            let net = Net { capacity: [20e6; 2], queue: 1.0, delay: 0.1565, ..FAST };
            let seen = follow(net, seed, 20_000_000);
            let [usual, late] = seen.delay;
            let is_quick = usual < 0.4 && late < 1.5;
            assert!(is_quick && seen.frozen < 0.05 && seen.rate > 11.0, "{seen:?}");
        }
    }

    /// Um arquivo sem fim, por alguns segundos, com uma imagem que pede `image` ou sem ela. Devolve MB/s, a
    /// espera a mais dos ecos, comum e pior, e da imagem a taxa em Mb/s e o atraso, comum e pior.
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        clippy::too_many_lines
    )]
    fn download(net: Net, seed: u64, seconds: f64, image: u32) -> (f64, f64, f64, [f64; 3]) {
        use crate::pace::Pace;
        let start = Instant::now();
        let places = ["1.1.1.1:1000", "2.2.2.2:2000"].map(|place| place.parse().unwrap());
        let (mut both, video) = connect(start, places);
        let mut band = Band::new(start);
        let (mut frame, mut tick, mut limits, mut ages) = (0.0, 0.0, Vec::new(), Vec::new());
        let mut luck = Luck(0x9E37_79B9_7F4A_7C15 ^ (seed << 40) ^ seed);
        let ways = [(); 2].map(|()| Way {
            free: 0.0,
            last: 0.0,
            paused_until: 0.0,
            next_pause: luck.around(net.pause.1),
        });
        let flying = BinaryHeap::new();
        let mut lab = Lab { start, net, luck, ways, flying, count: 0, sent: 0.0, lost: 0.0 };
        let mut pace = Pace::new(start);
        let ids = {
            let mut changes = both[0].sdp_api();
            let ids =
                [changes.add_channel("controle".into()), changes.add_channel("arquivos".into())];
            let (offer, waiting) = changes.apply().unwrap();
            let offer = SdpOffer::from_sdp_string(&offer.to_sdp_string()).unwrap();
            let answer = both[1].sdp_api().accept_offer(offer).unwrap().to_sdp_string();
            let answer = SdpAnswer::from_sdp_string(&answer).unwrap();
            both[0].sdp_api().accept_answer(waiting, answer).unwrap();
            ids
        };
        let (mut now, mut ping, mut open, mut got) = (0.0_f64, 0.0, 0.0, 0.0);
        let mut waits = Vec::new();
        let mut confirmed = 0_u64;
        let mut sent = 0_u64;
        let mut arrived = 0_u64;
        while open == 0.0 || now < open + seconds {
            let mut wakes = [0.0; 2];
            let mut heard = None;
            for who in 0..2 {
                let mut back = Vec::new();
                wakes[who] = loop {
                    match both[who].poll_output().unwrap() {
                        Output::Timeout(at) => break at.duration_since(start).as_secs_f64(),
                        Output::Transmit(packet) => lab.send(who, now, packet.contents.to_vec()),
                        Output::Event(Event::EgressBitrateEstimate(BweKind::Twcc {
                            estimate,
                            ..
                        })) if who == 0 => {
                            band.estimated(estimate.as_f64(), lab.at(now));
                        }
                        Output::Event(Event::PeerStats(stats)) if who == 0 => {
                            band.lost(stats.egress_loss_fraction.unwrap_or(0.0));
                        }
                        Output::Event(Event::MediaEgressStats(stats)) if who == 0 => {
                            band.requested(stats.nacks, lab.at(now));
                        }
                        Output::Event(Event::MediaData(media)) if who == 1 => {
                            ages.push(now - media.time.as_seconds());
                        }
                        Output::Event(Event::ChannelOpen(id, _)) if who == 0 && id == ids[1] => {
                            open = now
                        }
                        Output::Event(Event::ChannelData(data)) if who == 1 => {
                            if data.data.len() == 8 {
                                back.push((data.id, data.data.clone()));
                            } else {
                                got += data.data.len() as f64;
                                arrived += data.data.len() as u64;
                                if arrived / 262_144 != (arrived - data.data.len() as u64) / 262_144
                                {
                                    let mut told = arrived.to_be_bytes().to_vec();
                                    told.push(0);
                                    back.push((data.id, told));
                                }
                            }
                        }
                        Output::Event(Event::ChannelData(data)) => {
                            let number = u64::from_be_bytes(data.data[..8].try_into().unwrap());
                            if data.data.len() == 9 {
                                confirmed = number;
                            } else {
                                let echo = now - f64::from_bits(number);
                                waits.push(echo - net.delay * 2.0);
                                let (echo, at) = (Duration::from_secs_f64(echo), lab.at(now));
                                pace.heard(echo, at);
                                heard = Some(echo);
                            }
                        }
                        Output::Event(_) => {}
                    }
                };
                for (id, data) in back {
                    if let Some(mut channel) = both[1].channel(id) {
                        let _ = channel.write(true, &data);
                        wakes[1] = now;
                    }
                }
            }
            let arrives = lab.flying.peek().map_or(f64::MAX, |it| it.0.0 as f64 / 1e9);
            now = wakes[0].min(wakes[1]).min(arrives).min(now + 0.002).max(now + 0.000_000_1);
            let at = lab.at(now);
            // Um de cada vez, e o motor responde antes do próximo, como no programa.
            if lab.flying.peek().is_some_and(|it| it.0.0 <= (now * 1e9) as u64) {
                let Some(Reverse((_, _, to, data))) = lab.flying.pop() else { continue };
                let (source, destination) = (places[1 - to], places[to]);
                let contents = data.as_slice().try_into().unwrap();
                let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                let _ = both[to].handle_input(Input::Receive(at, packet));
            }
            for (rtc, wake) in both.iter_mut().zip(wakes) {
                if wake <= now {
                    rtc.handle_input(Input::Timeout(at)).unwrap();
                }
            }
            if open == 0.0 {
                continue;
            }
            if let Some(echo) = heard {
                band.heard(echo, at, &mut both[0]);
            }
            if image > 0 && now >= tick {
                tick = now + 0.5;
                band.need(image, None, at, &mut both[0]);
                if let Some(stream) = both[0].direct_api().stream_tx_by_mid(video, None) {
                    stream.set_echo(band.again());
                }
                if now > open + 5.0 {
                    limits.push(f64::from(band.limit(image, at)) / 1e6);
                }
            }
            if image > 0 && now >= frame {
                frame = now + 1.0 / 60.0;
                let bytes = f64::from(band.limit(image, at)) / 480.0;
                show(&mut both[0], video, (at, now), bytes);
            }
            if now >= ping {
                ping = now + 0.1;
                if let Some(mut channel) = both[0].channel(ids[0]) {
                    let _ = channel.write(true, &now.to_bits().to_be_bytes());
                }
            }
            if let Some(mut channel) = both[0].channel(ids[1]) {
                pace.beside(band.image(at));
                pace.carried(channel.set_window(pace.window()), at);
                while sent - confirmed + 8192 <= 16 * 1024 * 1024
                    && pace.allows(channel.buffered_amount(), at)
                {
                    if !channel.write(true, &[0xAB; 8192]).unwrap_or(false) {
                        break;
                    }
                    pace.spend(8192);
                    sent += 8192;
                }
            }
        }
        waits.sort_by(f64::total_cmp);
        let part =
            |part: f64| waits.get((waits.len() as f64 * part) as usize).copied().unwrap_or(9.9);
        ages.sort_by(f64::total_cmp);
        let age = |part: f64| ages.get((ages.len() as f64 * part) as usize).copied().unwrap_or(0.0);
        let limit = limits.iter().sum::<f64>() / limits.len().max(1) as f64;
        (got / seconds / 1e6, part(0.5), part(0.95), [limit, age(0.5), age(0.95)])
    }

    /// Longe e com perdas, um arquivo ia a 40 KB/s em qualquer internet. E a tela passa na frente dele.
    #[test]
    fn a_file_uses_what_the_connection_has() {
        for (delay, loss, least) in [(0.015, 0.0, 1.7), (0.015, 0.01, 1.6), (0.1565, 0.001, 0.9)] {
            let net = Net { capacity: [20e6; 2], delay, loss, ..FAST };
            let (rate, usual, ..) = download(net, 1, 20.0, 0);
            println!("{delay} s, perda {loss}: {rate:.2} MB/s, espera {usual:.3} s");
            assert!(rate > least && usual < 0.06, "{delay} s, perda {loss}: {rate}, {usual}");
        }
        let net = Net { capacity: [20e6; 2], delay: 0.015, ..FAST };
        let (rate, _, _, [screen, usual, _]) = download(net, 1, 25.0, 6_000_000);
        println!("com a tela: {rate:.2} MB/s, tela {screen:.1} Mb/s, atraso {usual:.3} s");
        assert!(rate > 0.3 && screen > 4.5 && usual < 0.05, "{rate}, {screen}, {usual}");
    }

    #[test]
    #[ignore = "só mede"]
    fn a_file_beside_a_screen() {
        for (name, delay) in [("5 ms", 0.0025), ("30 ms", 0.015), ("313 ms", 0.1565)] {
            for (capacity, image) in [(20e6, 6_000_000), (20e6, 20_000_000), (100e6, 20_000_000)] {
                let net = Net { capacity: [capacity; 2], delay, ..FAST };
                let (rate, _, _, [limit, usual, late]) = download(net, 1, 25.0, image);
                println!(
                    "{name}, cabem {:.1} MB/s, tela pede {}: tela {limit:.1} Mb/s, atraso {:.0} e {:.0} ms; arquivo {rate:.2} MB/s",
                    capacity / 8e6,
                    image / 1_000_000,
                    usual * 1e3,
                    late * 1e3
                );
            }
        }
    }

    #[test]
    #[ignore = "só mede"]
    fn how_fast_a_file_goes() {
        for (name, delay) in [("5 ms", 0.0025), ("30 ms", 0.015), ("313 ms", 0.1565)] {
            for capacity in [20e6, 100e6, 300e6] {
                for loss in [0.0, 0.001, 0.01] {
                    let net = Net { loss, capacity: [capacity; 2], delay, ..FAST };
                    let (rate, usual, worst, _) = download(net, 1, 20.0, 0);
                    println!(
                        "{name}, cabem {:.1} MB/s, perda {:.1}%: {rate:.2} MB/s, espera {:.0} e {:.0} ms",
                        capacity / 8e6,
                        loss * 100.0,
                        usual * 1e3,
                        worst * 1e3
                    );
                }
            }
        }
    }

    #[test]
    #[ignore = "só mede"]
    fn the_delay_of_a_usual_friend() {
        for loss in [0.0, 0.0005, 0.002, 0.005, 0.01, 0.02] {
            for (capacity, target) in [(100e6, 24_000_000), (50e6, 12_000_000), (20e6, 12_000_000)]
            {
                let net = Net { loss, capacity: [capacity; 2], delay: 0.03, ..FAST };
                let it = follow(net, 1, target);
                println!(
                    "perda {:.2}%, cabem {}: parada {:2.0}%, pior {:.2} s, atraso {:.0} e {:.0} ms, {:.1} Mb/s, {:.1} vias",
                    loss * 100.0,
                    capacity / 1e6,
                    it.frozen * 100.0,
                    it.worst,
                    it.delay[0] * 1e3,
                    it.delay[1] * 1e3,
                    it.rate,
                    it.copies
                );
            }
        }
    }

    #[test]
    #[ignore = "só mede"]
    fn how_much_loss_is_too_much() {
        for loss in [0.001, 0.01, 0.03, 0.05, 0.08] {
            for (capacity, target) in [(50e6, 10_000_000), (20e6, 20_000_000), (8e6, 6_000_000)] {
                let net = Net { loss, capacity: [capacity; 2], delay: 0.1565, ..FAST };
                for seed in 1..=3 {
                    let it = follow(net, seed, target);
                    println!(
                        "perda {loss}, cabem {}, pede {}: parada {:3.0}%, pior {:.2} s, {:2} inteiras, atraso {:.2?}, {:.1} Mb/s, {:.1} vias",
                        capacity / 1e6,
                        target / 1_000_000,
                        it.frozen * 100.0,
                        it.worst,
                        it.whole,
                        it.delay,
                        it.rate,
                        it.copies
                    );
                }
            }
        }
    }

    /// Parada ou em movimento, a primeira imagem sempre aparece, mesmo com pacotes se perdendo.
    #[test]
    fn the_first_picture_always_arrives() {
        for (name, net, most) in [
            ("limpa", FAST, 0.5),
            ("1% de perda", Net { loss: 0.01, ..FAST }, 3.0),
            ("3% de perda", Net { loss: 0.03, ..FAST }, 7.0),
            ("10 Mbps e 1%", Net { capacity: [10e6; 2], loss: 0.01, ..FAST }, 3.0),
            ("10 Mbps, fila curta", Net { capacity: [10e6; 2], queue: 0.05, ..FAST }, 3.0),
        ] {
            for whole in [60_000.0, 190_000.0] {
                for is_still in [false, true] {
                    let all = (1..=8).map(|seed| arrive(net, seed, whole, is_still));
                    let all: Vec<_> = all.map(|at| at.unwrap_or(f64::MAX)).collect();
                    let slowest = all.iter().copied().fold(0.0, f64::max);
                    println!("{name}, {whole} bytes, parada {is_still}: {all:.1?}");
                    assert!(slowest < most, "{name}: {all:?}");
                }
            }
        }
    }

    /// Há banda de sobra, e o Wi-Fi para por um décimo de segundo de vez em quando.
    #[test]
    fn short_pauses_do_not_lower_the_picture() {
        for rests in [false, true] {
            for seed in 0..3 {
                let seen = watch(Net { pause: (0.1, 5.0), rests, ..FAST }, seed);
                println!("pausas, parada {rests}: {seen:?}");
                assert!(seen.poor < 0.05, "{seen:?}");
            }
        }
    }

    /// Wi-Fi longe do roteador, com fila comprida: a imagem cede, e a voz espera pouco. Nas pausas
    /// dele, ela só espera a própria pausa.
    #[test]
    fn a_poor_wireless_network_spares_the_voice() {
        let long = Net { queue: 1.0, ..FAST };
        for (name, net, most) in [
            ("cai para 4 Mbps", Net { capacity: [50e6, 4e6], ..long }, 0.3),
            ("cai para 2 Mbps", Net { capacity: [50e6, 2e6], ..long }, 0.2),
            ("pausas em 8 Mbps", Net { capacity: [8e6; 2], pause: (0.15, 3.0), ..long }, 0.15),
        ] {
            let seen = watch(net, 0);
            println!("{name}: {seen:?}");
            assert!(seen.wait < most && seen.lost < 0.01, "{name}: {seen:?}");
        }
    }

    /// A banda acaba de verdade no meio. A imagem cede, e a voz não espera nem se perde.
    #[test]
    fn real_shortage_is_respected() {
        for queue in [0.25, 0.03] {
            for rests in [false, true] {
                let net = Net { capacity: [50e6, 3e6], queue, rests, ..FAST };
                let seen = watch(net, 0);
                println!("falta de banda, fila {queue}, parada {rests}: {seen:?}");
                assert!(seen.poor > 0.4 && seen.worst < 0.6, "{seen:?}");
                assert!(seen.wait < 0.16 && seen.lost < 0.03, "{seen:?}");
            }
        }
    }

    /// A transmissão já ia bem para outra pessoa quando esta chegou. Devolve por quantos segundos, dos
    /// primeiros vinte, a imagem de todos fica pior, a menor parte da taxa e o que se perdeu.
    fn join(net: Net, hope: Option<f64>, target: u32) -> (f64, f64, f64) {
        let start = Instant::now();
        let places = ["1.1.1.1:1000", "2.2.2.2:2000"].map(|place| place.parse().unwrap());
        let (mut both, video) = connect(start, places);
        let ways =
            [(); 2].map(|()| Way { free: 0.0, last: 0.0, paused_until: 0.0, next_pause: 1e9 });
        let (luck, flying) = (Luck(0x9E37_79B9_7F4A_7C15), BinaryHeap::new());
        let mut lab = Lab { start, net, luck, ways, flying, count: 0, sent: 0.0, lost: 0.0 };
        let mut band = Band::new(start);
        let (mut frame, mut tick, mut now) = (1.0, 0.0, 0.0_f64);
        let mut echoes: Vec<(f64, f64)> = Vec::new();
        let (mut poor, mut worst) = (0.0, 1.0_f64);
        while now < 21.0 {
            let [a, b] = &mut both;
            let wakes = [lab.drain(0, a, &mut band, now), lab.drain(1, b, &mut band, now)];
            #[allow(clippy::cast_precision_loss)]
            let arrives = lab.flying.peek().map_or(f64::MAX, |it| it.0.0 as f64 / 1e9);
            let echo = echoes.iter().map(|echo| echo.0).fold(f64::MAX, f64::min);
            let next = [wakes[0], wakes[1], arrives, echo, frame, tick];
            now = next.into_iter().fold(f64::MAX, f64::min).max(now + 0.000_05);
            let at = lab.at(now);
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let nanos = (now * 1e9) as u64;
            while lab.flying.peek().is_some_and(|it| it.0.0 <= nanos) {
                let Some(Reverse((_, _, to, data))) = lab.flying.pop() else { continue };
                let (source, destination) = (places[1 - to], places[to]);
                let contents = data.as_slice().try_into().unwrap();
                let packet = Receive { proto: Protocol::Udp, source, destination, contents };
                let _ = both[to].handle_input(Input::Receive(at, packet));
                lab.drain(to, &mut both[to], &mut band, now);
            }
            for (rtc, wake) in both.iter_mut().zip(wakes) {
                if wake <= now {
                    rtc.handle_input(Input::Timeout(at)).unwrap();
                }
            }
            let is_usual = now >= tick;
            if band.wants_echo(at) || is_usual {
                let there = lab.ways[0].carry(net, &mut lab.luck, now, 60);
                let back = there.and_then(|at| lab.ways[1].carry(net, &mut lab.luck, at, 60));
                echoes.extend(back.map(|back| (back, now)));
            }
            echoes.retain(|(back, sent)| {
                if *back <= now {
                    band.heard(Duration::from_secs_f64(now - sent), at, &mut both[0]);
                }
                *back > now
            });
            if is_usual {
                tick += 0.1;
                if now > 1.0 {
                    band.need(target, hope, at, &mut both[0]);
                }
            }
            if now >= frame {
                frame += 1.0 / 90.0;
                let limit = f64::from(band.limit(target, at));
                let part = limit / f64::from(target);
                poor += f64::from(u8::from(part < 0.85)) / 90.0;
                worst = worst.min(part);
                let bytes = limit / 720.0 * (0.7 + lab.luck.around(0.3));
                show(&mut both[0], video, (at, now), bytes);
            }
        }
        (poor, worst, lab.lost / lab.sent)
    }

    #[test]
    fn whoever_arrives_does_not_spoil_it_for_the_others() {
        for (name, net) in [
            ("sobra", Net { capacity: [100e6; 2], ..FAST }),
            ("50 Mbps", FAST),
            ("10 Mbps", Net { capacity: [10e6; 2], ..FAST }),
            ("4 Mbps", Net { capacity: [4e6; 2], ..FAST }),
        ] {
            let [alone, hoping] = [None, Some(30e6)].map(|hope| join(net, hope, 24_000_000));
            println!("{name}: {alone:.2?} sem esperança, {hoping:.2?} com ela");
            // Se cabe, ninguém nota. Se não cabe, quase nada a mais se perde.
            assert!(hoping.2 < alone.2 + 0.03, "{name}: {hoping:?}");
            assert!(net.capacity[0] < 50e6 || hoping.0 < alone.0, "{name}: {hoping:?}");
        }
    }
}
