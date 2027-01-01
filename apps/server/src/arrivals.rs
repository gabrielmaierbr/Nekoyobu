//! Quantas pessoas novas chegaram hoje de cada rede. Fica só na memória, e de cada endereço só uma marca, feita com um
//! segredo que some quando o servidor fecha.

use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

use nekoyobu_hub::sha256;
use nekoyobu_protocol::{PublicKey, random_secret};

const DAY: Duration = Duration::from_secs(24 * 3600);
/// Redes lembradas ao mesmo tempo. Cheia, sai a mais antiga.
const MOST: usize = 50_000;

pub struct Arrivals {
    secret: String,
    all: HashMap<String, Vec<(PublicKey, Instant)>>,
}

impl Default for Arrivals {
    fn default() -> Self {
        // Sem sorteio, a marca ainda serve: só fica mais fácil de refazer, por quem já está dentro do servidor.
        Self { secret: random_secret().unwrap_or_default(), all: HashMap::new() }
    }
}

/// A rede de alguém na internet: o endereço ou, em IPv6, a casa inteira. `None` para quem está na mesma rede.
fn network(from: IpAddr) -> Option<String> {
    match from.to_canonical() {
        IpAddr::V4(it) => {
            let is_near = it.is_private() || it.is_loopback() || it.is_link_local();
            // Entre o provedor e as casas.
            let is_shared = it.octets()[0] == 100 && (64..128).contains(&it.octets()[1]);
            (!is_near && !is_shared && !it.is_unspecified()).then(|| it.to_string())
        }
        IpAddr::V6(it) => {
            let [a, b, c, d, ..] = it.segments();
            let is_near = it.is_loopback() || it.is_unspecified();
            let is_near = is_near || a & 0xfe00 == 0xfc00 || a & 0xffc0 == 0xfe80;
            (!is_near).then(|| format!("{a:x}:{b:x}:{c:x}:{d:x}"))
        }
    }
}

impl Arrivals {
    /// Conta esta pessoa, se ainda cabe.
    pub fn take(&mut self, key: PublicKey, from: IpAddr, most: u32, now: Instant) -> bool {
        let Some(network) = network(from) else { return true };
        let mark = sha256(format!("{}{network}", self.secret).as_bytes());
        let is_today = |at: &Instant| now.saturating_duration_since(*at) < DAY;
        if self.all.len() >= MOST && !self.all.contains_key(&mark) {
            self.all.retain(|_, people| people.iter().any(|(_, at)| is_today(at)));
            let oldest = self.all.iter().min_by_key(|it| it.1.last().map(|it| it.1));
            if let Some(oldest) = oldest.map(|it| it.0.clone()).filter(|_| self.all.len() >= MOST) {
                self.all.remove(&oldest);
            }
        }
        let people = self.all.entry(mark).or_default();
        people.retain(|(_, at)| is_today(at));
        if people.iter().any(|it| it.0 == key) {
            return true;
        }
        let has_room = people.len() < usize::try_from(most).unwrap_or(usize::MAX);
        if has_room {
            people.push((key, now));
        }
        has_room
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_network_has_its_own_count_for_a_day() {
        let (mut all, now) = (Arrivals::default(), Instant::now());
        let key = |number| PublicKey([number; 32]);
        let mut take = |who, from: &str, at| all.take(key(who), from.parse().unwrap(), 2, at);
        assert!(take(1, "203.0.113.7", now) && take(2, "203.0.113.7", now));
        assert!(!take(3, "203.0.113.7", now), "a terceira espera");
        assert!(!take(3, "::ffff:203.0.113.7", now), "é o mesmo endereço, escrito de outro jeito");
        assert!(take(1, "203.0.113.7", now), "quem já bateu na porta não conta de novo");
        assert!(take(3, "203.0.113.8", now), "outra rede");
        // Em IPv6, a casa inteira conta junto.
        assert!(take(1, "2001:db8:1:2::1", now) && take(2, "2001:db8:1:2:ffff::9", now));
        assert!(!take(3, "2001:db8:1:2::3", now) && take(3, "2001:db8:1:3::3", now));
        // De dentro da rede, não se sabe de onde cada um vem.
        for near in ["127.0.0.1", "192.168.0.4", "100.70.1.1", "fd00::1", "fe80::1"] {
            assert!((1..9).all(|who| take(who, near, now)), "{near}");
        }
        assert!(take(3, "203.0.113.7", now + DAY + Duration::from_secs(1)));
    }
}
