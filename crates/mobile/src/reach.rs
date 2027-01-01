//! Até onde vai este celular: quem transmite em uma resolução que ele não abre o deixaria com a tela preta. O
//! Android diz o que o aparelho aguenta e, como nem todos dizem a verdade, a imagem que não aparece desce um degrau.

use nekoyobu_network::Taste;
use serde::Deserialize;

/// As alturas que se pedem, da maior à menor.
const STEPS: [u32; 7] = [2160, 1440, 1080, 720, 480, 360, 240];
const SLOW: u32 = 30;

/// O que o aparelho diz que abre em H.264.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub struct Reach {
    /// O lado maior e o menor, em pontos.
    pub long: u32,
    pub short: u32,
    /// Pontos por segundo.
    pub rate: u64,
}

impl Default for Reach {
    /// Sem ele dizer, vale o que vier.
    fn default() -> Self {
        Self { long: u32::MAX, short: u32::MAX, rate: u64::MAX }
    }
}

/// Uma tela deste tamanho, com estas linhas.
pub fn sized((width, height): (u32, u32), lines: u32) -> (u32, u32) {
    if height == 0 || lines >= height {
        return (width, height);
    }
    let wide = u64::from(width) * u64::from(lines) / u64::from(height);
    (u32::try_from(wide).unwrap_or(width) & !1, lines & !1)
}

/// O degrau abaixo de uma imagem com estas linhas.
pub fn below(lines: u32) -> Option<u32> {
    STEPS.into_iter().find(|step| *step < lines)
}

impl Reach {
    fn opens(self, size: (u32, u32), fps: u32) -> bool {
        let (long, short) = (size.0.max(size.1), size.0.min(size.1));
        let rate = u64::from(size.0) * u64::from(size.1) * u64::from(fps);
        long <= self.long && short <= self.short && rate <= self.rate
    }

    /// O que pedir de uma tela deste tamanho. `ceiling`: o máximo de linhas que já se viu aparecer.
    pub fn taste(self, size: (u32, u32), fps: u32, ceiling: Option<u32>) -> Taste {
        let top = ceiling.unwrap_or(u32::MAX).min(size.1);
        let lower = STEPS.into_iter().filter(|step| *step < size.1 && *step <= top);
        let all = (top == size.1).then_some(size.1).into_iter().chain(lower);
        for lines in all {
            let size = sized(size, lines);
            let height = (lines < top || ceiling.is_some()).then_some(lines);
            if self.opens(size, fps) {
                return Taste { height, fps: None };
            }
            if fps > SLOW && self.opens(size, SLOW) {
                return Taste { height, fps: Some(SLOW) };
            }
        }
        Taste { height: Some(STEPS[STEPS.len() - 1]), fps: Some(SLOW) }
    }
}

/// O menor dos dois pedidos.
pub fn least(one: Taste, other: Taste) -> Taste {
    let least = |one: Option<u32>, other: Option<u32>| match (one, other) {
        (Some(one), Some(other)) => Some(one.min(other)),
        (one, other) => one.or(other),
    };
    Taste { height: least(one.height, other.height), fps: least(one.fps, other.fps) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn wants(height: Option<u32>, fps: Option<u32>) -> Taste {
        Taste { height, fps }
    }

    #[test]
    fn a_phone_asks_for_what_it_can_open() {
        let weak = Reach { long: 1920, short: 1088, rate: 1920 * 1088 * 30 };
        let strong = Reach { long: 4096, short: 2304, rate: 3840 * 2160 * 60 };
        // O que cabe vem como está.
        assert_eq!(strong.taste((3840, 2160), 60, None), Taste::default());
        assert_eq!(weak.taste((1280, 720), 60, None), Taste::default());
        // O que não cabe perde quadros antes de perder linhas, e depois as duas coisas.
        assert_eq!(weak.taste((1920, 1080), 60, None), wants(None, Some(30)));
        assert_eq!(weak.taste((3840, 2160), 60, None), wants(Some(1080), Some(30)));
        assert_eq!(weak.taste((2560, 1440), 30, None), wants(Some(1080), None));
        // Um monitor bem largo passa do lado maior antes.
        assert_eq!(weak.taste((3440, 1440), 30, None), wants(Some(720), None));
        // Em pé, o lado maior é a altura.
        assert_eq!(strong.taste((1080, 1920), 60, None), Taste::default());
        // Sem o aparelho dizer nada, vale o que vier, até algo não aparecer.
        assert_eq!(Reach::default().taste((7680, 4320), 60, None), Taste::default());
        assert_eq!(Reach::default().taste((1920, 1080), 60, below(1080)), wants(Some(720), None));
        // O menor aparelho de todos ainda recebe algo.
        let least_of_all = Reach { long: 100, short: 100, rate: 1 };
        assert_eq!(least_of_all.taste((1920, 1080), 60, None), wants(Some(240), Some(30)));
    }

    #[test]
    fn steps_go_down_and_keep_the_shape() {
        assert_eq!(sized((3840, 2160), 1080), (1920, 1080));
        assert_eq!(sized((3440, 1440), 1080), (2580, 1080));
        assert_eq!(sized((1280, 720), 1080), (1280, 720));
        assert_eq!([below(1080), below(800), below(240)], [Some(720), Some(720), None]);
        assert_eq!(
            least(wants(Some(720), None), wants(Some(1080), Some(30))),
            wants(Some(720), Some(30))
        );
    }
}
