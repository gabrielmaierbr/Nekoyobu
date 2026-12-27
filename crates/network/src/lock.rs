//! O PIN de uma sala. Quem a abre confere o de quem chega. O PIN não vai aos outros: só o que serve para
//! conferir, porque qualquer um deles pode virar o anfitrião ou abrir a sala outro dia.

use std::num::NonZeroU32;
use std::time::{Duration, Instant};

use aws_lc_rs::{constant_time, pbkdf2};
use nekoyobu_protocol::random_secret;

use crate::Result;
use crate::friends::{hex, unhex};

/// Alguns milésimos de segundo: quem confere também está levando a voz dos outros.
const ROUNDS: NonZeroU32 = NonZeroU32::new(20_000).unwrap();
/// Tantos erros neste tempo, e nem o certo passa até o tempo acabar.
const MOST: usize = 10;
const WHILE: Duration = Duration::from_secs(5 * 60);

fn derive(salt: &str, pin: &str) -> [u8; 32] {
    let mut out = [0; 32];
    pbkdf2::derive(pbkdf2::PBKDF2_HMAC_SHA256, ROUNDS, salt.as_bytes(), pin.as_bytes(), &mut out);
    out
}

/// O que serve para conferir este PIN.
///
/// # Errors
/// Quando o sistema não dá números ao acaso.
pub fn seal_pin(pin: &str) -> Result<String> {
    let salt = random_secret()?;
    Ok(format!("{salt} {}", hex(&derive(&salt, pin))))
}

/// `sealed` veio de [`seal_pin`]. Estragado, nenhum PIN serve.
pub fn pin_fits(sealed: &str, pin: &str) -> bool {
    let Some((salt, known)) = sealed.split_once(' ') else { return false };
    unhex(known).is_some_and(|known| {
        constant_time::verify_slices_are_equal(&known, &derive(salt, pin)).is_ok()
    })
}

/// Segura quem sai tentando.
#[derive(Default)]
pub struct Guesses(Vec<Instant>);

impl Guesses {
    pub fn fits(&mut self, sealed: &str, pin: &str) -> bool {
        self.0.retain(|at| at.elapsed() < WHILE);
        if self.0.len() >= MOST {
            return false;
        }
        let fits = pin_fits(sealed, pin);
        // Quem ainda não digitou nada não está tentando adivinhar.
        if !fits && !pin.is_empty() {
            self.0.push(Instant::now());
        }
        fits
    }
}

#[test]
fn only_the_pin_fits_and_guessing_is_held() {
    // Comprido: quatro algarismos aparecem no resumo por acaso, uma vez a cada mil.
    let long = "432109876543";
    assert!(!seal_pin(long).unwrap().contains(long));
    let sealed = seal_pin("4321").unwrap();
    assert!(sealed != seal_pin("4321").unwrap());
    assert!(pin_fits(&sealed, "4321") && !pin_fits(&sealed, "1234") && !pin_fits(&sealed, ""));
    assert!(!pin_fits("", "") && !pin_fits("sal", "4321") && !pin_fits("sal zz", "4321"));
    let mut guesses = Guesses::default();
    for _ in 0..50 {
        assert!(!guesses.fits(&sealed, ""));
    }
    assert!(guesses.fits(&sealed, "4321"));
    for guess in 0..MOST {
        assert!(!guesses.fits(&sealed, &guess.to_string()));
    }
    assert!(!guesses.fits(&sealed, "4321"), "espera");
}
