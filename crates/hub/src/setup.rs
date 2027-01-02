//! `servidor.toml`: o que faz um servidor ser aquele servidor, e não outro.
//!
//! O programa escreve este arquivo ao criar um, e quem hospeda só o copia para a pasta de dados.

use std::fmt::Write as _;
use std::path::Path;
use std::{fs, io};

use nekoyobu_protocol::PublicKey;
use serde::{Deserialize, Serialize};

use crate::{Key, Limits, PORT, Result, clean_title};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Setup {
    /// Depois de ligado, o nome é o que o dono der pelo programa.
    pub name: String,
    pub port: u16,
    /// Quem tiver isto consegue se passar pelo servidor. Em hexadecimal.
    pub key: String,
    /// Quem criou. Sem isto, é quem usar o código mostrado no terminal.
    pub owner: Option<PublicKey>,
    /// Quem chega pela primeira vez espera um administrador aceitar.
    pub approval: bool,
    /// Por arquivo, em MB. É o máximo: o dono pode escolher menos pelo programa. Em um servidor que o
    /// programa hospeda, os dois são só o começo, e o máximo é o que couber no disco.
    pub file_mb: u64,
    /// Somando todos os arquivos, em GB.
    pub total_gb: u64,
    /// Até quantos de cada.
    pub most_people: usize,
    pub most_channels: usize,
    pub most_voices: usize,
    pub most_grades: usize,
    pub most_bots: usize,
    /// Repassa a voz entre duas redes que não se ligam direto. Gasta a internet daqui.
    pub relay: bool,
    /// Fica na casa de alguém, e as pessoas se ligam direto para poupar a internet de lá. Sem dizer,
    /// é o que só atende neste computador, como os que o programa hospeda.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub home: Option<bool>,
    /// Onde fazer cópias sozinho, para quem hospeda fora do programa. Vazio, não faz.
    pub backup: String,
    pub backup_hours: u32,
    pub backup_keep: u32,
    /// Vinte e cinco letras. Vazio, o código fica na pasta das cópias.
    pub backup_code: String,
    /// Outra chave mestra das insígnias, só para as provas: nunca vem do arquivo.
    #[serde(skip)]
    pub master: Option<PublicKey>,
    /// Também só para as provas: outra chave dos carimbos, e links que levam a este computador.
    #[serde(skip)]
    pub stamps: Option<PublicKey>,
    #[serde(skip)]
    pub reads_home: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            name: "Servidor do grupo".to_owned(),
            port: PORT,
            key: String::new(),
            owner: None,
            approval: true,
            file_mb: 100,
            total_gb: 20,
            most_people: 500,
            most_channels: 50,
            most_voices: 20,
            most_grades: 30,
            most_bots: 20,
            relay: true,
            home: None,
            backup: String::new(),
            backup_hours: 24,
            backup_keep: 7,
            backup_code: String::new(),
            master: None,
            stamps: None,
            reads_home: false,
        }
    }
}

impl Setup {
    pub const FILE: &str = "servidor.toml";

    /// Um servidor novo, com chave própria.
    ///
    /// # Errors
    /// Quando o sistema não consegue sortear.
    pub fn new(name: &str, owner: Option<PublicKey>) -> Result<Self> {
        let key = Key::random_seed()?.iter().fold(String::new(), |mut all, byte| {
            let _ = write!(all, "{byte:02x}");
            all
        });
        let name = clean_title(name);
        let default = Self::default();
        let name = if name.is_empty() { default.name.clone() } else { name };
        Ok(Self { name, key, owner, ..default })
    }

    pub fn key(&self) -> Option<Key> {
        // O mesmo formato de uma chave pública: 32 bytes em hexadecimal.
        Key::from_seed(self.key.parse::<PublicKey>().ok()?.0)
    }

    pub const fn limits(&self) -> Limits {
        let file = self.file_mb.saturating_mul(1 << 20);
        Limits { file, total: self.total_gb.saturating_mul(1 << 30), used: 0 }
    }

    pub fn text(&self) -> String {
        let values = toml::to_string(self).unwrap_or_default();
        format!(
            "# Servidor do Nekoyobu. Guarde uma cópia: sem a chave, ele vira outro servidor.\n\
             # Não mostre a ninguém: quem tiver a chave pode se passar por ele.\n\
             # total_gb e file_mb são o máximo para os arquivos. O dono escolhe até ali, em Gerenciar.\n\
             {values}"
        )
    }

    /// # Errors
    /// Quando o arquivo não existe, ou não dá para entender.
    pub fn read(folder: &Path) -> Result<Self> {
        Self::parse(&fs::read_to_string(folder.join(Self::FILE))?)
    }

    /// # Errors
    /// Quando não é uma configuração, ou a chave está estragada.
    pub fn parse(text: &str) -> Result<Self> {
        let setup: Self = toml::from_str(text)?;
        if setup.key().is_none() {
            return Err("a chave em servidor.toml está estragada".into());
        }
        Ok(setup)
    }

    /// # Errors
    /// Quando a pasta não aceita escrita.
    pub fn write(&self, folder: &Path) -> io::Result<()> {
        fs::create_dir_all(folder)?;
        let (path, temporary) = (folder.join(Self::FILE), folder.join("servidor.tmp"));
        fs::write(&temporary, self.text())?;
        fs::rename(temporary, path)
    }
}
