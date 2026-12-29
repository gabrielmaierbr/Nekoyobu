//! Ritmo do envio de arquivos: usa o que sobra, e recua antes de a voz sentir.
//!
//! Quando a conexão enche, os pacotes esperam na fila do roteador e o eco demora mais. O ritmo
//! procura manter essa espera pequena: sobe quando há folga e desce quando ela passa do alvo.

use std::time::{Duration, Instant};

use str0m::channel::Flight;

/// Espera que ainda não atrapalha uma conversa.
const TARGET: f64 = 0.03;
/// E a que não atrapalha uma imagem, que já desconfia da rede com 25 ms.
const TARGET_WITH_IMAGE: f64 = 0.02;
/// A imagem passa na frente: com menos que esta parte do que ela pede, o arquivo recua. E só volta a
/// crescer depois de ela ter tudo por este tempo.
const ENOUGH: f64 = 0.93;
const SETTLED: Duration = Duration::from_secs(2);
/// O que sobra para o arquivo mesmo assim, da conexão toda. Sem isso, ele pararia.
const LEFT: f64 = 0.1;
/// Em bytes por segundo. Começa devagar, para não entupir uma internet lenta.
const START: f64 = 100_000.0;
const LEAST: f64 = 16_000.0;
const MOST: f64 = 80_000_000.0;
/// De quanto em quanto tempo o ritmo é revisto, enquanto um arquivo sai.
const REVIEW: Duration = Duration::from_millis(100);
/// Quanto cresce a cada revisão sem espera nenhuma: até achar o limite, e depois dele.
const EXPLORING: f64 = 0.2;
/// O mesmo, com os próprios pedaços do arquivo dizendo quanto demoram: o aviso de que encheu vem logo.
const SPRINTING: f64 = 0.6;
/// Até este ritmo. Acima dele, passar do ponto derrubaria muitos pacotes de uma vez, também os da voz.
const SPRINT_LIMIT: f64 = 5_000_000.0;
const CAREFUL: f64 = 0.05;
/// Ao achar o limite, já passou dele: esvazia a fila que criou.
const OVERSHOT: f64 = -0.5;
/// Maior queda de uma vez.
const RETREAT: f64 = 0.3;
/// Quanto pode sair de uma vez, em segundos de envio.
const BURST: f64 = 0.05;
/// Quanto pode estar a caminho, em segundos de envio, além de uma ida e volta. O que saiu só deixa de
/// contar quando o outro confirma: sem a ida e volta, um amigo longe receberia 12 KB por vez.
const QUEUE: f64 = 0.05;
const QUEUE_LIMITS: (f64, f64) = (32_000.0, 8_000_000.0);
/// Perdas acima desta parte são falta de lugar em um roteador sem fila. Abaixo, são do caminho, e ir mais
/// devagar não ajudaria.
const TOO_LOST: f64 = 0.04;
/// Pacotes por conta: com poucos, um só já seria muito.
const COUNTED: u64 = 100;

/// Uma imagem que sai pela mesma conexão.
#[derive(Debug, Clone, Copy)]
pub struct Image {
    /// Quanto do que ela pede está cabendo, de 0 a 1.
    pub part: f64,
    /// Quanto a conexão leva ao todo, em bytes por segundo.
    pub whole: f64,
}

pub struct Pace {
    rate: f64,
    /// Ainda não encontrou o limite da conexão.
    is_exploring: bool,
    tokens: f64,
    refilled: Instant,
    /// Menor eco visto, com a conexão livre.
    floor: Option<Duration>,
    /// Eco anterior. Um só atrasado é variação da rede, e não fila.
    previous: Duration,
    /// Enviado desde o último eco.
    sent: f64,
    reviewed: Instant,
    target: f64,
    /// A imagem que sai junto, e desde quando ela tem tudo o que pede.
    image: Option<Image>,
    settled: Option<Instant>,
    /// O caminho mais rápido de um pedaço de arquivo desde a última revisão, e quando houve um.
    quickest: Option<Duration>,
    measured: Option<Instant>,
    last: Option<Duration>,
    /// Quando desceu por último.
    fell: Option<Instant>,
    /// Pacotes enviados e perdidos até a última conta, e se nela foram perdas demais.
    counted: (u64, u64),
    is_losing: bool,
}

#[allow(clippy::cast_precision_loss)]
impl Pace {
    pub const fn new(now: Instant) -> Self {
        Self {
            rate: START,
            is_exploring: true,
            tokens: 0.0,
            refilled: now,
            floor: None,
            previous: Duration::ZERO,
            sent: 0.0,
            reviewed: now,
            target: TARGET,
            image: None,
            settled: None,
            quickest: None,
            measured: None,
            last: None,
            fell: None,
            counted: (0, 0),
            is_losing: false,
        }
    }

    /// Diz se há uma imagem saindo junto: o arquivo cede antes dela.
    pub const fn beside(&mut self, image: Option<Image>) {
        self.target = if image.is_some() { TARGET_WITH_IMAGE } else { TARGET };
        self.image = image;
    }

    /// Quanto pode estar a caminho, em bytes.
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    pub fn window(&self) -> u32 {
        let there = self.floor.unwrap_or_default().as_secs_f64();
        let window = self.rate * there.mul_add(1.25, QUEUE);
        window.clamp(QUEUE_LIMITS.0, QUEUE_LIMITS.1) as u32
    }

    /// Como os pedaços de arquivo estão chegando.
    pub fn carried(&mut self, flight: Flight, now: Instant) {
        let new = flight.sent.saturating_sub(self.counted.0);
        if new >= COUNTED {
            let part = flight.lost.saturating_sub(self.counted.1) as f64 / new as f64;
            (self.counted, self.is_losing) = ((flight.sent, flight.lost), part > TOO_LOST);
        }
        if let Some(took) = flight.quickest {
            self.quickest = Some(self.quickest.map_or(took, |least| least.min(took)));
            self.measured = Some(now);
        }
        if now.duration_since(self.reviewed) >= REVIEW
            && let Some(took) = self.quickest.take()
        {
            // Ao lado de uma imagem, os quadros dela fazem cada medida variar: valem duas seguidas.
            let previous = self.last.replace(took).unwrap_or(took);
            let steady =
                if self.is_exploring && self.image.is_none() { took } else { took.min(previous) };
            self.review(took, steady, true, now);
        }
    }

    /// Um eco voltou. Só decide sem arquivo no caminho: um eco perdido segura os que vêm atrás dele, e
    /// todos parecem demorar.
    pub fn heard(&mut self, echo: Duration, now: Instant) {
        let previous = std::mem::replace(&mut self.previous, echo);
        let is_recent = |at| now.duration_since(at) < Duration::from_secs(1);
        if !self.measured.is_some_and(is_recent) {
            // Procurando o limite, o primeiro sinal já vale.
            let steady = if self.is_exploring { echo } else { echo.min(previous) };
            self.review(echo, steady, false, now);
        }
    }

    /// `is_sure`: a medida é dos próprios pedaços do arquivo, e não de um eco.
    fn review(&mut self, echo: Duration, steady: Duration, is_sure: bool, now: Instant) {
        // Sobe um pouco com o tempo, para o caso de o caminho ter mudado.
        let floor = self.floor.map_or(echo, |floor| (floor + floor / 1000).min(echo));
        self.floor = Some(floor);
        let elapsed = now.duration_since(self.reviewed).as_secs_f64().max(0.05);
        let used = self.sent / elapsed;
        (self.sent, self.reviewed) = (0.0, now);
        let slack = (self.target - steady.saturating_sub(floor).as_secs_f64()) / self.target;
        // Cada conta vale uma vez.
        let slack = if std::mem::take(&mut self.is_losing) { slack.min(-1.0) } else { slack };
        // Longe, cada sinal conta como estava há muito tempo: sobe mais devagar, e só desce de novo
        // depois de ver o que a última descida fez.
        let far = floor.as_secs_f64().mul_add(3.0, 1.0);
        let found_limit = self.is_exploring && slack < 0.0;
        self.is_exploring &= !found_limit;
        let is_waiting = self.fell.is_some_and(|at| now.duration_since(at) < steady);
        let change = if found_limit {
            OVERSHOT
        } else if slack < 0.0 {
            if is_waiting { 0.0 } else { (CAREFUL * slack * far * far).max(-RETREAT) }
        } else if used * 2.0 < self.rate {
            // Quem limita é o disco ou a outra ponta: crescer não provaria nada.
            0.0
        } else {
            let growth = match (
                self.is_exploring,
                is_sure && self.image.is_none() && self.rate < SPRINT_LIMIT,
            ) {
                (false, _) => CAREFUL,
                (true, true) => SPRINTING,
                (true, false) => EXPLORING,
            };
            slack * growth / far
        };
        let (change, least) = self.give_way(change, now);
        if change < 0.0 {
            self.fell = Some(now);
        }
        self.rate = (self.rate * (1.0 + change)).clamp(least, MOST);
    }

    /// O que muda por causa da imagem que sai junto, e o mínimo do arquivo.
    fn give_way(&mut self, change: f64, now: Instant) -> (f64, f64) {
        let Some(image) = self.image else {
            self.settled = None;
            return (change, LEAST);
        };
        let least = (image.whole * LEFT).max(LEAST);
        if image.part < ENOUGH {
            self.settled = None;
            return (-RETREAT, least);
        }
        let since = *self.settled.get_or_insert(now);
        let is_settled = now.duration_since(since) >= SETTLED;
        (if is_settled { change } else { change.min(0.0) }, least)
    }

    /// Se cabe mais um bloco agora, com `queued` bytes ainda na fila.
    pub fn allows(&mut self, queued: usize, now: Instant) -> bool {
        let elapsed = now.duration_since(self.refilled).as_secs_f64();
        self.refilled = now;
        self.tokens = elapsed.mul_add(self.rate, self.tokens).min(self.rate * BURST);
        self.tokens > 0.0 && queued < self.window() as usize
    }

    pub fn spend(&mut self, bytes: usize) {
        self.tokens -= bytes as f64;
        self.sent += bytes as f64;
    }
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    /// Conexão com esta capacidade, em bytes por segundo, e uma fila que atrasa o eco. Devolve a
    /// parte usada, a pior espera e a média depois de descobrir o limite.
    fn simulate(capacity: f64) -> (f64, f64, f64) {
        const SECONDS: u32 = 30;
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let (mut queue, mut sent, mut worst, mut total) = (0.0_f64, 0.0, 0.0_f64, 0.0);
        let base = Duration::from_millis(20);
        let mut echoes = VecDeque::from([base; 2]);
        for step in 1..=SECONDS * 1000 {
            let now = start + Duration::from_millis(step.into());
            while pace.allows(0, now) {
                pace.spend(8_000);
                queue += 8_000.0;
            }
            let leaves = queue.min(capacity / 1000.0);
            queue -= leaves;
            sent += leaves;
            let wait = queue / capacity;
            worst = worst.max(wait);
            if step > 10_000 {
                total += wait;
            }
            if step % 100 == 0 {
                // O eco conta como a fila estava há pouco.
                echoes.push_back(base + Duration::from_secs_f64(wait));
                pace.heard(echoes.pop_front().unwrap(), now);
            }
        }
        let seconds = f64::from(SECONDS);
        (sent / capacity / seconds, worst, total / (seconds - 10.0) / 1000.0)
    }

    #[test]
    fn uses_the_connection_without_filling_the_queue() {
        for capacity in [125_000.0, 250_000.0, 2_000_000.0, 12_000_000.0] {
            let (used, worst, usual) = simulate(capacity);
            println!("{capacity}: usou {used:.2}, espera {usual:.3} s, pior {worst:.3} s");
            assert!(used > 0.55, "{capacity}: usou {used:.2}");
            assert!(usual < 0.06 && worst < 0.4, "{capacity}: esperou {usual:.3}, {worst:.3}");
        }
    }

    /// Um arquivo deste tamanho por um caminho com esta capacidade e esta ida e volta, com a fila de um
    /// roteador comum. Devolve quanto levou e a pior espera, em segundos.
    fn carry(size: f64, capacity: f64, there: f64) -> (f64, f64) {
        let start = Instant::now();
        let mut pace = Pace::new(start);
        let (mut queue, mut left, mut worst) = (0.0_f64, size, 0.0_f64);
        let mut flying: VecDeque<(f64, f64)> = VecDeque::new();
        let (mut in_flight, mut arrived, mut counted) = (0.0, 0.0, 0_u64);
        for step in 1..600_000_u32 {
            let at = f64::from(step) / 1000.0;
            let now = start + Duration::from_millis(step.into());
            let leaves = queue.min(capacity / 1000.0);
            queue -= leaves;
            if leaves > 0.0 {
                flying.push_back((at + there, leaves));
            }
            let mut came = false;
            while flying.front().is_some_and(|(when, _)| *when <= at) {
                let (_, bytes) = flying.pop_front().unwrap();
                in_flight -= bytes;
                arrived += bytes;
                came = true;
            }
            if arrived >= size - 1.0 {
                return (at, worst);
            }
            if came {
                counted += 1;
                let took = Duration::from_secs_f64(there + queue / capacity);
                let flight = Flight { sent: counted, lost: 0, quickest: Some(took) };
                pace.carried(flight, now);
            }
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            while left > 0.0 && pace.allows(in_flight as usize, now) {
                let piece = left.min(8_000.0);
                pace.spend(8_000);
                queue += piece;
                in_flight += piece;
                left -= piece;
            }
            worst = worst.max(queue / capacity);
        }
        (600.0, worst)
    }

    #[test]
    #[ignore = "só mede"]
    fn how_long_files_take() {
        println!("arquivo, rede, ida e volta: tempo (o melhor possível), pior espera");
        for size in [1.0, 10.0, 100.0] {
            for (mbits, there) in [(10.0, 0.02), (50.0, 0.02), (50.0, 0.2), (300.0, 0.02)] {
                let capacity = mbits * 1e6 / 8.0;
                let (took, worst) = carry(size * 1e6, capacity, there);
                let best = size * 1e6 / capacity + there;
                println!(
                    "{size:>4} MB, {mbits:>3} Mb/s, {there:.2} s: {took:6.1} s ({best:.1}), {worst:.3} s"
                );
            }
        }
    }
}
