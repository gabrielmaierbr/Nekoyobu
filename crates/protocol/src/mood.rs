//! Como a pessoa quer aparecer para os outros.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Mood {
    #[default]
    Online,
    Away,
    /// Nada toca, e ninguém consegue chamar.
    Busy,
    /// Aparece como se estivesse fora.
    Invisible,
}

impl Mood {
    pub const ALL: [Self; 4] = [Self::Online, Self::Away, Self::Busy, Self::Invisible];

    /// O nome nos arquivos.
    pub const fn code(self) -> &'static str {
        match self {
            Self::Online => "online",
            Self::Away => "ausente",
            Self::Busy => "ocupado",
            Self::Invisible => "invisivel",
        }
    }

    /// Um nome desconhecido, de uma versão mais nova, conta como online.
    pub fn from_code(code: &str) -> Self {
        Self::ALL.into_iter().find(|mood| mood.code() == code).unwrap_or_default()
    }

    pub const fn is_visible(self) -> bool {
        !matches!(self, Self::Invisible)
    }
}

/// O que se conta aos amigos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Presence {
    pub mood: Mood,
    /// O jogo aberto, e há quantos segundos.
    #[serde(default)]
    pub playing: Option<(String, u32)>,
    /// O que toca no Spotify. Desde a 0.21.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub listening: Option<Tune>,
    /// O mesmo, no YT Music. À parte: quem está em uma versão antiga diria que é o Spotify, e assim não
    /// vê nada. Desde a 0.26.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub youtube: Option<Box<Tune>>,
    /// O ícone do jogo, em base64: [`GAME_ICON`] pontos de lado, em RGBA, sem formato de arquivo. Quem
    /// recebe não abre nada: só confere o tamanho. Desde a 0.22.0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    /// Só pelo celular: nenhum computador da conta está aberto. Desde a 0.34.0.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_phone: bool,
}

/// Lado do ícone de um jogo, em pontos.
pub const GAME_ICON: u32 = 40;

/// Uma faixa, como vai aos amigos.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tune {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Em que ponto está e quanto dura, em milésimos. Sem duração, não se sabe.
    pub at: u32,
    pub length: u32,
    /// A capa, pequena, em base64.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cover: Option<String>,
}

impl Tune {
    /// Letras de cada um dos textos.
    pub const LONGEST: usize = 80;
    /// A capa, em bytes.
    pub const MOST_COVER: usize = 12 * 1024;
    /// Mais longa que isto não é uma faixa.
    pub const LASTS: u32 = 24 * 60 * 60 * 1000;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Quem está em uma versão antiga não diz que é o Spotify: não vê nada.
    #[test]
    fn an_old_version_ignores_the_new_player() {
        #[derive(Deserialize)]
        struct Old {
            #[serde(default)]
            listening: Option<Tune>,
        }
        let tune = Tune { title: "Uma faixa".into(), ..Tune::default() };
        let new = Presence { youtube: Some(Box::new(tune)), ..Presence::default() };
        let text = serde_json::to_string(&new).unwrap();
        assert!(serde_json::from_str::<Old>(&text).unwrap().listening.is_none());
        assert_eq!(serde_json::from_str::<Presence>(&text).unwrap(), new);
        let quiet = serde_json::to_string(&Presence::default()).unwrap();
        assert!(!quiet.contains("youtube"));
    }

    #[test]
    fn every_mood_comes_back_from_its_name() {
        for mood in Mood::ALL {
            assert_eq!(Mood::from_code(mood.code()), mood);
        }
        assert_eq!(Mood::from_code("de férias"), Mood::Online);
    }
}
