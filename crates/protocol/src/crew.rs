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
const MARK: &[u8] = b"Nekoyobu quem baniu 1\0";
/// O nome da tranca que não tranca nada: leva com que chaves os membros assinam. Ali, a assinatura da equipe já a cobre,
/// e um programa da 0.38.0 a passa adiante sem a conhecer.
const SIGNERS: &str = "assinaturas";

/// O tipo da insígnia de quem é da equipe.
pub const STAFF: u8 = 11;

/// A chave da equipe, trancada para um dos membros.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lock {
    /// O resumo do ID dele, como nas insígnias.
    pub holder: String,
    pub sealed: String,
}

/// Com que alguém da equipe bane: a chave dela, que é de todos, e a dele. A dele não diz quem ele é, e só serve nesta
/// equipe. Roubada a de um, as decisões dele têm limite, e a de outro não sai dela.
#[derive(Debug)]
pub struct Gavel {
    pub crew: Pair,
    pub mine: Pair,
}

impl Gavel {
    /// A chave da equipe.
    pub fn public(&self) -> PublicKey {
        self.crew.public()
    }
}

/// Quem assinou um banimento, além da equipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Mark {
    pub by: PublicKey,
    signature: String,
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
        (board, mut locks): (String, Vec<Lock>),
        mut signers: Vec<PublicKey>,
    ) -> Self {
        let by = mint.public();
        // Em ordem: a posição não diz de quem é cada uma.
        signers.sort_unstable();
        let sealed = signers.iter().map(ToString::to_string).collect::<Vec<_>>().join(",");
        locks.push(Lock { holder: SIGNERS.to_owned(), sealed });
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

    /// Com que chaves os membros assinam. Vazio em uma formada pela 0.38.0.
    pub fn signers(&self) -> Vec<PublicKey> {
        let all = self.locks.iter().find(|lock| lock.holder == SIGNERS);
        let all = all.map(|lock| lock.sealed.split(',').filter_map(|it| it.parse().ok()));
        all.into_iter().flatten().collect()
    }

    /// Quantos são.
    pub fn size(&self) -> usize {
        // A das assinaturas não é de ninguém.
        let extra = if self.signers().is_empty() { 0 } else { 1 };
        self.locks.len() - extra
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
        self.locks.len() <= Self::MOST + 1 && is_signed(self.by, &self.statement(), &self.signature)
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
    /// Um programa da 0.38.0 não o conhece, e o tira ao passar adiante: sem ele, não vale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mark: Option<Mark>,
}

impl Ban {
    pub(crate) fn new(
        gavel: &Gavel,
        holder: String,
        at: u64,
        (until, why): (Option<u64>, BanReason),
        is_lifted: bool,
    ) -> Self {
        let (number, signature) = (why.number(), String::new());
        let ban = Self { holder, at, until, number, why, is_lifted, signature, mark: None };
        let signature = gavel.mine.sign(&ban.marked());
        ban.signed_by(&gavel.crew, Mark { by: gavel.mine.public(), signature })
    }

    fn statement(&self) -> Vec<u8> {
        let until = self.until.unwrap_or(u64::MAX).to_be_bytes();
        let marks = [self.number, u8::from(self.is_lifted)];
        [BAN, &self.at.to_be_bytes(), &until, &marks, self.holder.as_bytes()].concat()
    }

    fn marked(&self) -> Vec<u8> {
        [MARK, &self.statement()].concat()
    }

    fn signed_by(mut self, crew: &Pair, mark: Mark) -> Self {
        self.signature = crew.sign(&self.statement());
        self.mark = Some(mark);
        self
    }

    /// O mesmo, com a chave nova da equipe e a de quem a formou.
    pub(crate) fn renewed(self, crew: &Pair, mint: &Mint) -> Self {
        let mark = Mark { by: mint.public(), signature: mint.sign(&self.marked()) };
        self.signed_by(crew, mark)
    }

    /// Quem o assinou, conferido.
    pub(crate) fn signer(&self) -> Option<PublicKey> {
        let mark = self.mark.as_ref()?;
        is_signed(mark.by, &self.marked(), &mark.signature).then_some(mark.by)
    }

    /// Quem diz ter assinado. Só para contar os que já foram conferidos.
    pub(crate) fn named(&self) -> Option<PublicKey> {
        self.mark.as_ref().map(|it| it.by)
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
