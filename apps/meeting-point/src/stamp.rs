//! Carimbo de horário: assina que um resumo (SHA-256) já existia agora. Nada é guardado, e o resumo não revela o
//! que foi resumido.

use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// A chave que carimba. É a mesma dos dois servidores da Cloudflare, senão os programas não aceitam o carimbo.
pub struct Stamper(Ed25519KeyPair);

impl Stamper {
    /// Lê a chave no formato do segredo `STAMP_KEY`, um JWK. `None` se não for uma.
    pub fn read(text: &str) -> Option<Self> {
        let key: serde_json::Value = serde_json::from_str(text).ok()?;
        let part = |name: &str| URL_SAFE_NO_PAD.decode(key.get(name)?.as_str()?).ok();
        Ed25519KeyPair::from_seed_and_public_key(&part("d")?, &part("x")?).ok().map(Self)
    }

    /// A hora e a assinatura.
    pub fn stamp(&self, hash: &str, now: u64) -> (String, String) {
        // Estas palavras entram na conta: mudá-las invalidaria os carimbos já feitos.
        self.sign(now, &format!("BandoLargo carimbo 1\0{now}\0{hash}"))
    }

    /// O mesmo, de desde quando uma conta existe.
    pub fn birth(&self, born: &str, now: u64) -> (String, String) {
        self.sign(now, &nekoyobu_deed::birth(now, born))
    }

    fn sign(&self, now: u64, signed: &str) -> (String, String) {
        let proof = self.0.sign(signed.as_bytes());
        let proof = proof.as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
        (now.to_string(), proof)
    }

    pub fn public(&self) -> &[u8] {
        self.0.public_key().as_ref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};

    #[test]
    fn the_stamp_is_the_one_the_programs_expect() {
        let pair = Ed25519KeyPair::from_seed_unchecked(&[7; 32]).unwrap();
        let (d, x) =
            (URL_SAFE_NO_PAD.encode([7; 32]), URL_SAFE_NO_PAD.encode(pair.public_key().as_ref()));
        let key = Stamper::read(&format!(r#"{{"kty":"OKP","crv":"Ed25519","d":"{d}","x":"{x}"}}"#));
        let (now, proof) = key.as_ref().unwrap().stamp("ab", 12);
        assert_eq!(now, "12");
        let proof: Vec<u8> = (0..proof.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(&proof[at..at + 2], 16).unwrap())
            .collect();
        let public = UnparsedPublicKey::new(&ED25519, key.unwrap().public().to_vec());
        public.verify(b"BandoLargo carimbo 1\x0012\0ab", &proof).unwrap();
        assert!(Stamper::read("{}").is_none() && Stamper::read("nada").is_none());
    }
}
