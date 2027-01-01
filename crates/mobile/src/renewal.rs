//! Uma versão nova do app. O Android baixa, e aqui se confere que veio do dono do projeto: a descrição é a mesma
//! dos programas do computador, com a mesma assinatura (`crates/updater`). O Android ainda só instala por cima um app
//! assinado com a chave do que já está aqui.

use std::fs::File;
use std::io::Read;
use std::path::Path;

use aws_lc_rs::digest::{Context, SHA256};
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use nekoyobu_hub::version;
use nekoyobu_network::{hex, unhex};
use serde::{Deserialize, Serialize};

/// Só as provas no celular simulado usam outros, dados ao compilar.
const KEY: &str = match option_env!("NEKO_TEST_KEY") {
    Some(key) => key,
    None => include_str!("../../updater/release.pub"),
};
#[cfg(any(target_os = "android", test))]
const NEWS: Option<&str> = option_env!("NEKO_TEST_NEWS");
const RELEASES: Option<&str> = option_env!("NEKO_TEST_RELEASES");
/// A do computador, e a do celular: saem juntas.
const HERE: &str = include_str!("../../../apps/desktop/Cargo.toml");

const MOST_NEWS: usize = 8 * 1024;
const MOST: u64 = 200 * 1024 * 1024;

/// O que há de novo, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Renewal {
    pub version: String,
    /// De onde o Android o baixa.
    pub place: String,
    pub size: u64,
    /// Já está aqui, inteiro e conferido.
    pub is_ready: bool,
    #[serde(skip)]
    sha256: String,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    /// Falta em um lançamento sem o app de celular.
    android: Option<Contents>,
}

#[derive(Deserialize)]
struct Contents {
    size: u64,
    sha256: String,
}

/// O endereço da descrição. O da assinatura é o mesmo, com `.sig`.
#[cfg(any(target_os = "android", test))]
pub fn news() -> String {
    let base = NEWS.map_or_else(
        || format!("https://raw.githubusercontent.com/{}/atualizacoes", brand::NEW.repository),
        str::to_owned,
    );
    format!("{base}/{}", brand::NEW.manifest)
}

fn here() -> &'static str {
    let line = HERE.lines().find_map(|line| line.strip_prefix("version = "));
    line.unwrap_or_default().trim_matches('"')
}

/// A versão que a descrição conta, se ela é mais nova e a assinatura confere.
pub fn read(text: &[u8], signature: &[u8]) -> Option<Renewal> {
    read_with(text, signature, KEY, here())
}

fn read_with(text: &[u8], signature: &[u8], key: &str, here: &str) -> Option<Renewal> {
    if text.len() > MOST_NEWS {
        return None;
    }
    UnparsedPublicKey::new(&ED25519, unhex(key.trim())?).verify(text, signature).ok()?;
    let Manifest { version: new, android } = serde_json::from_slice(text).ok()?;
    let Contents { size, sha256 } = android?;
    let is_plain = new.chars().all(|it| it.is_ascii_digit() || it == '.');
    let is_right = is_plain && (1..=MOST).contains(&size) && unhex(&sha256)?.len() == 32;
    if !is_right || version(&new) <= version(here) {
        return None;
    }
    let base = RELEASES.map_or_else(
        || format!("https://github.com/{}/releases/download/v{new}", brand::NEW.repository),
        str::to_owned,
    );
    let place = format!("{base}/{}-{new}-android.apk", brand::NEW.name);
    Some(Renewal { version: new, place, size, is_ready: false, sha256 })
}

impl Renewal {
    /// O arquivo baixado é o que foi assinado.
    pub fn check(&mut self, file: &Path) {
        self.is_ready = digest(file, self.size).is_some_and(|sum| sum == self.sha256);
    }
}

fn digest(file: &Path, size: u64) -> Option<String> {
    let mut file = File::open(file).ok()?;
    if file.metadata().ok()?.len() != size {
        return None;
    }
    let (mut context, mut buffer) = (Context::new(&SHA256), vec![0; 64 * 1024]);
    loop {
        match file.read(&mut buffer).ok()? {
            0 => return Some(hex(context.finish().as_ref())),
            len => context.update(&buffer[..len]),
        }
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    #[test]
    fn only_what_was_signed_is_installed() {
        let pair = Ed25519KeyPair::generate().unwrap();
        let key = hex(pair.public_key().as_ref());
        let apk = b"um app";
        let sum = hex(aws_lc_rs::digest::digest(&SHA256, apk).as_ref());
        let text = |version: &str, sum: &str| {
            format!(
                r#"{{"version":"{version}","size":1,"sha256":"","android":{{"size":6,"sha256":"{sum}"}}}}"#
            )
        };
        let read = |text: &str, here: &str| {
            read_with(text.as_bytes(), pair.sign(text.as_bytes()).as_ref(), &key, here)
        };
        let new = text("0.37.0", &sum);
        let mut found = read(&new, "0.36.4").unwrap();
        assert!(found.place.ends_with("/v0.37.0/Nekoyobu-0.37.0-android.apk") && !found.is_ready);
        // A mesma, uma mais antiga, uma sem o app, e uma que não fecha: nada.
        assert!(read(&new, "0.37.0").is_none() && read(&new, "0.38.0").is_none());
        assert!(read(r#"{"version":"0.37.0"}"#, "0.36.4").is_none());
        assert!(read(&text("../0.37.0", &sum), "0.36.4").is_none());
        // Mudada depois de assinada, ou assinada por outra pessoa.
        let other = text("0.37.1", &sum);
        let signature = pair.sign(new.as_bytes());
        assert!(read_with(other.as_bytes(), signature.as_ref(), &key, "0.36.4").is_none());
        assert!(super::read(new.as_bytes(), signature.as_ref()).is_none());
        // O arquivo precisa ser o da descrição.
        let file = std::env::temp_dir().join(format!("neko-novo-{}.apk", std::process::id()));
        std::fs::write(&file, b"um vir").unwrap();
        found.check(&file);
        assert!(!found.is_ready);
        std::fs::write(&file, apk).unwrap();
        found.check(&file);
        assert!(found.is_ready);
        std::fs::remove_file(file).unwrap();
        assert!(version(here()) >= [0, 36, 4] && news().ends_with("/neko.json"));
    }
}
