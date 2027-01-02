//! O que foi dito em volta do que se denuncia, para quem vai julgar. Quem monta é o servidor, e quem denuncia só marca:
//! não escolhe o que fica de fora. Cada mensagem ainda leva a assinatura de quem a escreveu.

use nekoyobu_protocol::PublicKey;
use serde::{Deserialize, Serialize};

use crate::{Key, Named, Said};

const SCENE: &str = "Nekoyobu contexto 1\0";

/// Tempos em milésimos desde 1970.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scene {
    /// O nome do servidor, e o do canal.
    pub server: String,
    pub place: String,
    pub by: Named,
    pub about: Named,
    pub reason: String,
    pub at: u64,
    /// Quando o que veio depois estará completo.
    pub until: u64,
    /// Já está.
    pub is_whole: bool,
    pub marked: Vec<i64>,
    pub said: Vec<Said>,
}

impl Scene {
    /// Mensagens que se marcam de uma vez.
    pub const MOST_MARKS: usize = 20;
    /// Quanto antes e depois de cada uma vai junto.
    pub const AROUND: u64 = 60 * 60 * 1000;
    /// Linhas e bytes, para caber lacrada em um ponto de encontro. Ficam as mais perto das marcadas.
    pub const MOST: usize = 400;
    pub const MOST_BYTES: usize = 200_000;

    /// O que alguém disse de verdade: o texto é de quem o assina.
    pub fn is_proven(said: &Said, server: PublicKey) -> bool {
        said.post.is_from(said.author, server)
            && said
                .edit
                .as_ref()
                .is_none_or(|it| it.is_from(said.author, server, &said.post.signature))
    }

    /// Junta o que se sabia com o que há agora: o que foi apagado depois da denúncia continua.
    pub fn gather(&mut self, more: impl IntoIterator<Item = Said>) {
        for said in more {
            if self.said.iter().all(|it| it.id != said.id) {
                self.said.push(lean(said));
            }
        }
        let marked = self.said.iter().filter(|it| self.marked.contains(&it.id));
        let times: Vec<_> = marked.map(|it| it.post.at).collect();
        let far = |it: &Said| times.iter().map(|at| at.abs_diff(it.post.at)).min().unwrap_or(0);
        self.said.sort_by_key(|it| (!self.marked.contains(&it.id), far(it)));
        let mut bytes = 0;
        let fits = self.said.iter().take(Self::MOST).take_while(|it| {
            bytes += serde_json::to_string(it).map_or(0, |it| it.len());
            bytes <= Self::MOST_BYTES
        });
        let count = fits.count().max(1);
        self.said.truncate(count);
        self.said.sort_by_key(|it| it.id);
    }
}

/// Só o que se lê: sem imagens, votos nem reações.
fn lean(mut said: Said) -> Said {
    (said.preview, said.quoted, said.tally, said.post.small) = (None, None, None, None);
    said.reactions.clear();
    said
}

/// Com a assinatura do servidor: quem o leva adiante não mexe em nada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    pub server: PublicKey,
    /// Como foi escrito: uma versão que não conhece tudo ainda confere a assinatura.
    content: String,
    signature: String,
}

impl Evidence {
    pub fn seal(key: &Key, scene: &Scene) -> Option<Self> {
        let content = serde_json::to_string(scene).ok()?;
        let signature = key.sign(format!("{SCENE}{content}").as_bytes());
        Some(Self { server: key.public(), content, signature })
    }

    /// `None` se alguém mexeu.
    pub fn open(&self) -> Option<Scene> {
        let words = format!("{SCENE}{}", self.content);
        let is_whole = Key::is_signed(self.server, words.as_bytes(), &self.signature);
        is_whole.then(|| serde_json::from_str(&self.content).ok()).flatten()
    }
}
