//! A equipe do Nekoyobu, e os banimentos que ela dá.
//!
//! Quem criou o programa diz quem é da equipe, com a chave que assina as insígnias. Ela tem uma chave própria, trancada
//! para cada membro: com ela se abrem as denúncias e se assinam os banimentos. Mudar o próprio programa não põe ninguém
//! na equipe: sem a chave, as denúncias não abrem, e um banimento inventado não vale em programa nenhum.
//!
//! Um banimento corre entre os programas, como as insígnias. Quem o faz valer são os outros: os programas das pessoas e
//! os servidores de grupo recusam a conta. Ele não diz quem da equipe o deu, e leva só um resumo do ID da pessoa.

use serde::{Deserialize, Serialize};

use crate::medal::Mint;
use crate::roster::{Pair, is_signed};
use crate::who::PublicKey;

const CREW: &[u8] = b"Nekoyobu equipe 1\0";
const BAN: &[u8] = b"Nekoyobu banimento 1\0";

/// O tipo da insígnia de quem é da equipe.
pub const STAFF: u8 = 11;

/// A chave da equipe, trancada para um dos membros.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    /// O resumo do ID dele, como nas insígnias.
    pub holder: String,
    pub sealed: String,
}

/// Quem é da equipe. Vale a mais nova.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Crew {
    /// Em segundos desde 1970.
    at: u64,
    /// Com que ela assina os banimentos.
    key: PublicKey,
    /// Com que se tranca algo para ela.
    card: PublicKey,
    /// Quem a formou: a chave e a caixa, com que cada membro abre a dele.
    pub from: (PublicKey, PublicKey),
    /// Onde, nos pontos de encontro, ela deixa a lista de quem baniu, para qualquer um ler.
    pub board: String,
    pub locks: Vec<Lock>,
    by: PublicKey,
    signature: String,
}

impl Crew {
    /// Mais do que isto não é uma equipe de verdade.
    const MOST: usize = 100;

    pub fn new(
        mint: &Mint,
        at: u64,
        (key, card): (PublicKey, PublicKey),
        from: (PublicKey, PublicKey),
        (board, locks): (String, Vec<Lock>),
    ) -> Self {
        let by = mint.public();
        let mut crew = Self { at, key, card, from, board, locks, by, signature: String::new() };
        crew.signature = mint.sign(&crew.statement());
        crew
    }

    fn statement(&self) -> Vec<u8> {
        let first = [CREW, &self.at.to_be_bytes(), &self.key.0, &self.card.0];
        let mut all = first.concat();
        all.extend([self.from.0.0, self.from.1.0].concat());
        // Com o tamanho de cada parte, duas listas diferentes nunca dão a mesma conta.
        let locks = self.locks.iter().flat_map(|lock| [&lock.holder, &lock.sealed]);
        for part in std::iter::once(&self.board).chain(locks) {
            all.extend((part.len() as u64).to_be_bytes());
            all.extend(part.as_bytes());
        }
        all
    }

    pub const fn at(&self) -> u64 {
        self.at
    }

    pub const fn key(&self) -> PublicKey {
        self.key
    }

    pub const fn card(&self) -> PublicKey {
        self.card
    }

    pub fn has(&self, key: PublicKey) -> bool {
        self.has_id(&crate::code(key))
    }

    pub fn has_id(&self, id: &str) -> bool {
        let holder = crate::Medals::holder_of(id);
        self.locks.iter().any(|lock| lock.holder == holder)
    }

    /// Quantos são.
    pub const fn size(&self) -> usize {
        self.locks.len()
    }

    /// Onde ela escreve quem baniu. Vazio se não escreve.
    pub fn board(&self) -> &str {
        &self.board
    }

    /// Quem a assinou. Se ele pode, quem sabe são as licenças.
    pub(crate) const fn by(&self) -> PublicKey {
        self.by
    }

    pub(crate) fn is_signed(&self) -> bool {
        self.locks.len() <= Self::MOST && is_signed(self.by, &self.statement(), &self.signature)
    }
}

/// Por que alguém foi banido. Fixos, e não um texto livre: quem conhece o ID da pessoa consegue ler.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BanReason {
    Harassment,
    Threats,
    /// Conteúdo ilegal, ou que explora alguém.
    Illegal,
    Scam,
    Spam,
    /// Voltou com outra conta depois de um banimento.
    Evasion,
    /// Um que só existe em versões mais novas.
    #[serde(other)]
    Other,
}

impl BanReason {
    pub const ALL: [Self; 7] = [
        Self::Harassment,
        Self::Threats,
        Self::Illegal,
        Self::Scam,
        Self::Spam,
        Self::Evasion,
        Self::Other,
    ];

    const fn number(self) -> u8 {
        match self {
            Self::Harassment => 0,
            Self::Threats => 1,
            Self::Illegal => 2,
            Self::Scam => 3,
            Self::Spam => 4,
            Self::Evasion => 5,
            Self::Other => 255,
        }
    }
}

/// Um banimento do programa inteiro. Para cada pessoa vale o mais novo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ban {
    /// O resumo do ID, como nas insígnias.
    pub(crate) holder: String,
    /// Em segundos desde 1970. Junto com a pessoa, diz qual é.
    pub at: u64,
    /// `None`, para sempre.
    pub until: Option<u64>,
    /// Como foi escrito: um motivo desconhecido aqui ainda precisa dar a mesma conta.
    pub(crate) number: u8,
    pub why: BanReason,
    /// A equipe voltou atrás.
    pub(crate) is_lifted: bool,
    pub(crate) signature: String,
}

impl Ban {
    pub(crate) fn new(
        crew: &Pair,
        holder: String,
        at: u64,
        (until, why): (Option<u64>, BanReason),
        is_lifted: bool,
    ) -> Self {
        let (number, signature) = (why.number(), String::new());
        let mut ban = Self { holder, at, until, number, why, is_lifted, signature };
        ban.signature = crew.sign(&ban.statement());
        ban
    }

    fn statement(&self) -> Vec<u8> {
        let until = self.until.unwrap_or(u64::MAX).to_be_bytes();
        let marks = [self.number, u8::from(self.is_lifted)];
        [BAN, &self.at.to_be_bytes(), &until, &marks, self.holder.as_bytes()].concat()
    }

    /// O mesmo, com a chave nova da equipe.
    pub(crate) fn signed_by(mut self, crew: &Pair) -> Self {
        self.signature = crew.sign(&self.statement());
        self
    }

    pub(crate) fn holder(&self) -> &str {
        &self.holder
    }

    pub(crate) fn is_from(&self, crew: PublicKey) -> bool {
        // Quem trocasse só a palavra mudaria o motivo sem a assinatura reclamar.
        let is_named = self.why == BanReason::Other || self.why.number() == self.number;
        is_named && self.holder.len() == 64 && is_signed(crew, &self.statement(), &self.signature)
    }

    /// `now` em segundos desde 1970.
    pub fn holds(&self, now: u64) -> bool {
        !self.is_lifted && self.until.is_none_or(|until| now < until)
    }

    /// Nem vale, nem serve mais para desfazer um mais velho que ainda ande por aí.
    pub(crate) fn is_forgotten(&self, now: u64) -> bool {
        const KEPT: u64 = 180 * 24 * 60 * 60;
        let end = if self.is_lifted { Some(self.at) } else { self.until };
        end.is_some_and(|end| end.saturating_add(KEPT) < now)
    }
}
