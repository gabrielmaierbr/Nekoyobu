//! As regras de um servidor, e o que acontece com quem não as segue: do aviso ao banimento, sempre com
//! um motivo que a pessoa lê.

use serde::{Deserialize, Serialize};

/// Da mais leve à mais dura.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Penalty {
    /// Só um recado.
    Warn,
    /// Não escreve nem é ouvida, por um tempo ou até a perdoarem.
    Mute,
    /// Sai do servidor. Pode pedir para voltar.
    Kick,
    /// Sai, e não volta até o prazo acabar.
    Ban,
}

impl Penalty {
    pub const ALL: [Self; 4] = [Self::Warn, Self::Mute, Self::Kick, Self::Ban];

    pub const fn has_term(self) -> bool {
        matches!(self, Self::Mute | Self::Ban)
    }
}

/// O que a pessoa punida fica sabendo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sentence {
    pub penalty: Penalty,
    /// Em milésimos desde 1970. `None` não acaba sozinha.
    pub until: Option<u64>,
    pub reason: String,
    /// O nome de quem a deu.
    pub by: String,
}

impl Sentence {
    /// Letras do motivo.
    pub const LONGEST_REASON: usize = 200;
    /// Um ano, em horas.
    pub const LONGEST: u32 = 24 * 366;
}

/// Em uma linha, sem o que não se vê.
pub fn clean_reason(reason: &str) -> String {
    let reason: String = reason
        .chars()
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .filter(|letter| !letter.is_control())
        .take(Sentence::LONGEST_REASON)
        .collect();
    reason.trim().to_owned()
}

/// O que vale para todos no servidor.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Order {
    /// As regras. Vazio, não há.
    pub text: String,
    /// Já aceitei estas.
    pub agreed: bool,
    /// Por quantos dias quem chegou agora não manda links nem arquivos.
    pub fresh: u32,
    /// Até quando a administração precisa aceitar quem chega, se isso tem prazo.
    pub approval_until: Option<u64>,
}

impl Order {
    pub const LONGEST: usize = nekoyobu_protocol::MAX_TEXT_LETTERS;
    pub const MOST_FRESH: u32 = 30;
}
