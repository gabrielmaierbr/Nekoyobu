//! O fogo em volta da foto: o contorno em brasa, as línguas que sobem dele e as fagulhas.
//!
//! O desenho é o de `Identidade visual/Efeitos de perfil/Fogo`, nas medidas do modelo: 1000 de lado,
//! com a foto nos 400 do meio. Cada ponto daqui vale dois de lá.

use std::f32::consts::{PI, TAU};

use image::imageops::{self, FilterType};
use image::{Rgba, RgbaImage};

/// Quantas medidas do modelo cabem em um ponto, e quantos pontos há de cada lado.
const STEP: f32 = 2.0;
const SIDE: usize = 500;
/// Nada aceso.
const COLD: f32 = -2.0;

/// Da beira da foto até aqui. Dentro dela é negativo.
fn border(x: f32, y: f32) -> f32 {
    let (across, down) = ((x - 500.0).abs() - 152.0, (y - 500.0).abs() - 152.0);
    across.max(0.0).hypot(down.max(0.0)) + across.max(down).min(0.0) - 48.0
}

fn smooth(value: f32) -> f32 {
    let part = value.clamp(0.0, 1.0);
    part * part * 2.0f32.mul_add(-part, 3.0)
}

/// Um número entre 0 e 1 que parece sorteado, e é sempre o mesmo.
#[allow(clippy::cast_precision_loss)]
fn noise(index: u32) -> f32 {
    let mut it = index.wrapping_mul(0x9E37_79B9);
    it = (it ^ (it >> 16)).wrapping_mul(0x7FEB_352D);
    it = (it ^ (it >> 15)).wrapping_mul(0x846C_A68B);
    (it ^ (it >> 16)) as f32 / 4_294_967_296.0
}

/// Duas chamas que se encostam viram uma só.
fn unite(one: f32, two: f32) -> f32 {
    let near = (0.16 - (one - two).abs()).max(0.0);
    one.max(two) + near * near / 0.64
}

/// O calor em cada ponto, neste instante da volta.
struct Heat {
    spots: Vec<f32>,
    turn: f32,
}

/// Uma língua: onde nasce, a altura, a largura e para onde pende.
struct Lick {
    from: (f32, f32),
    height: f32,
    width: f32,
    lean: f32,
    seed: u32,
    heat: f32,
}

#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
impl Heat {
    /// As linhas entre estas alturas, com o meio de cada uma nas medidas do modelo.
    fn lines(from: f32, to: f32) -> impl Iterator<Item = (usize, f32)> {
        let line = |at: f32| ((at / STEP).max(0.0) as usize).min(SIDE);
        (line(from)..line(to)).map(|line| (line, (line as f32 + 0.5) * STEP))
    }

    /// Um pedaço deitado, mais quente no meio.
    fn span(&mut self, line: usize, middle: f32, width: f32, power: f32) {
        if width < 0.28 {
            return;
        }
        for (across, x) in Self::lines(middle - width - STEP, middle + width + STEP) {
            let away = ((x - middle) / width).abs();
            if away < 1.12 {
                let spot = &mut self.spots[line * SIDE + across];
                *spot = unite(*spot, (1.0 - away.powf(1.26)) * power);
            }
        }
    }

    /// Cada onda sai da raiz e vai até a ponta. Todas dão voltas inteiras, e o fim emenda no começo.
    fn lick(&mut self, it: &Lick) {
        let Lick { from: (x, y), width: wide, seed, heat, .. } = *it;
        let turn = self.turn;
        let start = noise(seed + 44) * TAU;
        let phase = turn.mul_add(2.0, start);
        let sway = noise(seed + 13).mul_add(TAU, turn).sin();
        let high = it.height
            * (0.98
                + 0.135 * phase.sin()
                + 0.088 * start.mul_add(3.0, 3.0 * turn).sin()
                + 0.07 * sway);
        let amount = (it.height * 0.195).min(34.0);
        let lean = it.lean + amount * 0.64 * sway;
        let bend = |up: f32| {
            let wave = phase - up * 7.7;
            let ripple = 0.76 * wave.sin() + 0.24 * (start + turn * 3.0 - up * 10.0).sin();
            x + lean * up
                + amount * (0.16 + up * 0.91) * ripple
                + amount * 0.31 * (up * PI).sin() * (phase - up * 3.0).cos()
        };
        for (line, at) in Self::lines(y - high, y + wide * 0.78) {
            let part = (y - at) / high;
            if part >= 1.0 {
                continue;
            }
            let up = part.clamp(0.0, 1.0);
            // A raiz é redonda.
            let foot = if part < 0.0 {
                (1.0 - (part * high / (wide * 0.78)).powi(2)).max(0.0).sqrt()
            } else {
                1.0
            };
            let pulse = 1.0
                + 0.20 * (phase - 9.0 * up).sin()
                + 0.10 * (turn * 3.0 - up * 14.0 + start * 4.0).cos();
            let thin = 1.0 - 0.24 * (PI * up).sin().powi(2);
            let width = wide * (1.0 - up).powf(0.89) * pulse * foot * thin;
            let power = heat * (1.0 - up * 0.86) * (0.93 + 0.075 * (phase - 6.0 * up).sin()) * foot;
            self.span(line, bend(up), width, power);
            // As altas têm um ramo.
            let along = (part - 0.14) / 0.52;
            if it.height >= 94.0 && along > 0.0 && along < 1.0 {
                let side = if seed % 2 == 0 { 1.0 } else { -1.0 };
                let reach =
                    side * wide * (0.46 + 0.57 * along + 0.12 * (phase - along * 4.0).sin());
                let width = wide * 0.39 * (1.0 - along).powf(0.82) * smooth(along * 6.0);
                let place = bend(0.14 + 0.34 * along) + reach;
                self.span(line, place, width, 0.55 * (1.0 - along) * heat);
            }
        }
    }

    fn ember(&mut self, (x, y): (f32, f32), size: f32, slant: f32, heat: f32) {
        for (line, at) in Self::lines(y - 2.1 * size, y + 2.0 * size + STEP) {
            let part = (y - at) / (size * 2.0);
            if part.abs() < 1.0 {
                let shape = if part > 0.0 { 0.95 } else { 0.46 };
                let width = size * (1.0 - part.abs()).powf(shape);
                let middle = x + slant * part + size * 0.45 * part * part;
                self.span(line, middle, width, heat * (1.0 - part.abs() * 0.75));
            }
        }
    }

    /// O contorno, de espessura que varia.
    fn rim(&mut self) {
        let turn = self.turn;
        for (line, y) in Self::lines(256.0, 765.0) {
            for (across, x) in Self::lines(245.0, 755.0) {
                let away = border(x, y);
                if !(0.0..50.0).contains(&away) {
                    continue;
                }
                let angle = (x - 500.0).atan2(y - 500.0).abs();
                let side = if x > 500.0 { 1.0 } else { -1.0 };
                let wave = 0.14 * (angle * 12.0 - turn * 3.0 + side * 0.9).sin()
                    + 0.085 * (angle * 19.0 - turn * 4.0 - side * 2.0).sin()
                    + 0.08 * (x * 0.046 + y * 0.035 + turn).sin();
                let size = (19.0
                    + 8.0 * smooth((angle - 0.55) * 1.6)
                    + 6.0 * smooth((angle - 2.15) * 2.0))
                    * (1.0 + wave);
                self.spots[line * SIDE + across] = 1.08 - 1.09 * (away / size).powf(0.76)
                    + 0.034 * (away * 0.4 + angle * 12.0 - 2.0 * turn).cos();
            }
        }
    }

    /// Altas e baixas intercaladas em cima, e as dos lados e dos cantos de baixo.
    fn licks(&mut self) {
        const TOP: [(f32, f32, f32, f32, f32); 11] = [
            (301.0, 322.0, 110.0, 33.0, -17.0),
            (337.0, 301.0, 82.0, 30.0, 19.0),
            (374.0, 307.0, 145.0, 50.0, -12.0),
            (421.0, 301.0, 88.0, 31.0, 21.0),
            (465.0, 304.0, 119.0, 41.0, 12.0),
            (520.0, 307.0, 198.0, 56.0, 29.0),
            (555.0, 302.0, 96.0, 34.0, 24.0),
            (599.0, 301.0, 140.0, 41.0, -20.0),
            (637.0, 302.0, 93.0, 36.0, 14.0),
            (683.0, 319.0, 152.0, 46.0, -3.0),
            (711.0, 348.0, 98.0, 30.0, 24.0),
        ];
        for (seed, (x, y, height, width, lean)) in (1..).zip(TOP) {
            self.lick(&Lick { from: (x, y), height, width, lean, seed, heat: 1.03 });
        }
        for index in 0..9 {
            self.lick(&Lick {
                from: ((index as f32).mul_add(43.0, 326.0), 301.0),
                height: 41.0 + noise(919 + index) * 36.0,
                width: 23.0,
                lean: 9.0 - noise(144 + index) * 20.0,
                seed: index + 50,
                heat: 1.14,
            });
        }
        for (half, side) in [(0, -1.0), (1, 1.0)] {
            for place in 0..6 {
                let index = half * 6 + place;
                let out = 212.0 + noise(77 + index) * 7.0;
                let down = (place as f32).mul_add(57.0, 390.0) + 10.0 * noise(index + 432);
                self.lick(&Lick {
                    from: (500.0 + side * out, down),
                    height: 77.0 + noise(index + 112) * 73.0,
                    width: 24.0 + noise(index + 66) * 12.0,
                    lean: side * (15.0 + noise(120 + index) * 29.0),
                    seed: 70 + index,
                    heat: 0.92,
                });
            }
            let corners = [
                (191.0, 694.0, 99.0, 35.0, 48.0, 84, 0.97),
                (161.0, 707.0, 54.0, 25.0, 42.0, 87, 0.88),
            ];
            for (out, y, height, width, lean, seed, heat) in corners {
                let from = (500.0 + side * out, y);
                self.lick(&Lick {
                    from,
                    height,
                    width,
                    lean: side * lean,
                    seed: seed + half,
                    heat,
                });
            }
        }
    }

    /// As fagulhas nascem e somem sem tamanho nenhum.
    fn embers(&mut self, now: f32) {
        for index in 0..41 {
            let life = (now + noise(index + 906)).fract();
            let side = if index % 2 == 0 { -1.0 } else { 1.0 };
            let (place, height, wind) = if index < 22 {
                let x = 500.0 + side * (247.0 + 37.0 * noise(index + 156));
                ((x, 394.0 + noise(index + 564) * 335.0), 149.0, side * 45.0)
            } else {
                let x = 290.0 + noise(345 + index) * 420.0;
                ((x, 257.0 + noise(822 + index) * 69.0), 166.0, 30.0)
            };
            let size =
                (2.1 + noise(index + 55).powi(2) * 6.8) * (PI * life).sin().max(0.0).powf(0.8);
            let x = place.0 + wind * life + 10.0 * life.mul_add(7.0, index as f32).sin();
            let y = place.1 - life * (height + 35.0 * noise(78 + index));
            self.ember((x, y), size, wind * size / 70.0, 0.28 + 0.6 * noise(index + 201));
        }
    }
}

/// Do vermelho das pontas ao quase branco da raiz, em degraus.
fn color(heat: f32) -> [f32; 3] {
    const STOPS: [(f32, [f32; 3]); 12] = [
        (0.0, [212.0, 34.0, 19.0]),
        (0.09, [249.0, 40.0, 13.0]),
        (0.17, [255.0, 61.0, 7.0]),
        (0.18, [255.0, 87.0, 0.0]),
        (0.31, [255.0, 105.0, 0.0]),
        (0.33, [255.0, 137.0, 4.0]),
        (0.47, [255.0, 163.0, 5.0]),
        (0.49, [255.0, 204.0, 14.0]),
        (0.70, [255.0, 219.0, 42.0]),
        (0.73, [255.0, 237.0, 103.0]),
        (0.90, [255.0, 248.0, 150.0]),
        (1.0, [255.0, 252.0, 213.0]),
    ];
    let next = STOPS.iter().position(|(at, _)| *at >= heat).unwrap_or(STOPS.len() - 1).max(1);
    let ((from, one), (to, two)) = (STOPS[next - 1], STOPS[next]);
    super::mix(one, two, (heat - from) / (to - from))
}

/// Um quadro, com este lado. `now` vai de 0 a 1 em uma volta.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss, clippy::cast_precision_loss)]
pub fn frame(now: f32, side: u32) -> RgbaImage {
    let mut heat = Heat { spots: vec![COLD; SIDE * SIDE], turn: TAU * now };
    heat.rim();
    heat.licks();
    heat.embers(now);
    // Ao diminuir, uma cor que não se vê não pode manchar a do lado: elas vão já multiplicadas pela
    // transparência.
    let whole = RgbaImage::from_fn(SIDE as u32, SIDE as u32, |across, down| {
        let (x, y) = ((across as f32 + 0.5) * STEP, (down as f32 + 0.5) * STEP);
        let spot = heat.spots[down as usize * SIDE + across as usize];
        if spot <= 0.0 || border(x, y) < 0.0 {
            return Rgba([0; 4]);
        }
        let [red, green, blue] = color(spot.min(1.0)).map(|part| part.round() as u8);
        Rgba([red, green, blue, 255])
    });
    let mut small = imageops::resize(&whole, side, side, FilterType::Triangle);
    for spot in small.pixels_mut() {
        let alpha = u32::from(spot.0[3]);
        for part in &mut spot.0[..3] {
            *part = (u32::from(*part) * 255).checked_div(alpha).unwrap_or(0).min(255) as u8;
        }
    }
    small
}
