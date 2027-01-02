//! A chave da equipe do Nekoyobu, e o que chega a ela: denúncias e recursos.
//!
//! Tudo vai lacrado pelos pontos de encontro, que não sabem o que há dentro nem de quem é. A denúncia é grande demais
//! para a porta: fica em um cofre, e na porta vai só o código dele. Quem sai da equipe não abre o que vier depois,
//! porque a chave troca.

use aws_lc_rs::agreement::{self, EphemeralPrivateKey, X25519};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use nekoyobu_protocol::{
    Approach, Crew, Lock, Medals, Mint, Pair, PublicKey, Request, Tidings, code,
};
use serde::{Deserialize, Serialize};

use crate::drawer::{squeeze, stretch};
use crate::friends::{empty, hex, unhex};
use crate::identity::is_mailbox_of;
use crate::meeting::{collect, keep_at, kept_at, leave};
use crate::seal::Seal;
use crate::{Identity, Vault};

const LOCK: &[u8] = b"Nekoyobu equipe tranca 1\0";
const CARD: &[u8] = b"Nekoyobu equipe cartao 1\0";
const DOOR: &[u8] = b"Nekoyobu equipe porta 1\0";
const SHELF: &[u8] = b"Nekoyobu equipe registro 1\0";
const PAPER: &[u8] = b"Nekoyobu equipe papel 1\0";
const BOARD: &[u8] = b"Nekoyobu equipe mural 1\0";
const HEAD: &[u8] = b"Nekoyobu equipe aviso 1\0";
const STEP: &[u8] = b"Nekoyobu equipe passo 1\0";

/// O que alguém manda à equipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Paper {
    /// Uma denúncia, no cofre deste código.
    Report { code: String },
    /// O recurso contra um banimento, dito pela hora dele.
    Appeal { ban: u64, text: String },
}

impl Paper {
    /// Letras de um recurso.
    pub const LONGEST: usize = 1000;
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    from: Approach,
    paper: Paper,
}

fn sum(parts: &[&[u8]]) -> [u8; 32] {
    let mut out = [0; 32];
    out.copy_from_slice(digest(&SHA256, &parts.concat()).as_ref());
    out
}

/// Onde o que é para esta equipe fica. Não é segredo: o que há lá, sim.
fn door(card: PublicKey) -> String {
    format!("nekoyobu equipe {card}")
}

fn paper_seal(shared: &[u8], once: &[u8], card: PublicKey) -> Option<Seal> {
    Seal::new(&hex(&sum(&[PAPER, shared, once, &card.0])))
}

/// A chave da equipe, aberta: só quem é dela a tem.
pub struct CrewKey {
    pair: Pair,
    box_key: agreement::PrivateKey,
    card: PublicKey,
}

impl std::fmt::Debug for CrewKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CrewKey")
    }
}

impl CrewKey {
    fn of(pair: Pair) -> Option<Self> {
        let seed = sum(&[CARD, &pair.seed()]);
        let box_key = agreement::PrivateKey::from_private_key(&X25519, &seed).ok()?;
        let mut card = [0; 32];
        card.copy_from_slice(box_key.compute_public_key().ok()?.as_ref());
        Some(Self { pair, box_key, card: PublicKey(card) })
    }

    /// Forma uma equipe nova, com uma chave que ninguém de antes conhece. `members`: a chave e a caixa de cada um. Quem a
    /// forma também faz parte.
    pub fn form(
        mint: &Mint,
        me: &Identity,
        members: &[(PublicKey, PublicKey)],
        at: u64,
    ) -> Option<(Crew, Self)> {
        let key = Self::of(Pair::random()?)?;
        let mine = (me.key(), me.approach("").mailbox);
        let others = members.iter().filter(|(member, _)| *member != mine.0);
        let locks = std::iter::once(&mine).chain(others).map(|to| {
            let (sealed, _) = Self::lock(me, *to)?.close(&key.pair.seed(), None)?;
            Some(Lock { holder: Medals::holder_of(&code(to.0)), sealed: hex(&sealed) })
        });
        let locks = locks.collect::<Option<Vec<_>>>()?;
        let board = key.board()?.place();
        Some((Crew::new(mint, at, (key.pair.public(), key.card), mine, (board, locks)), key))
    }

    fn lock(me: &Identity, (key, mailbox): (PublicKey, PublicKey)) -> Option<Seal> {
        Seal::new(&hex(&sum(&[LOCK, me.pair(key, mailbox)?.as_bytes()])))
    }

    /// A minha, se eu for desta equipe.
    pub fn open(crew: &Crew, me: &Identity) -> Option<Self> {
        let holder = Medals::holder_of(&code(me.key()));
        let lock = crew.locks.iter().find(|lock| lock.holder == holder)?;
        let (seed, _) = Self::lock(me, crew.from)?.open(&unhex(&lock.sealed)?, None)?;
        let key = Self::of(Pair::from_seed(seed.try_into().ok()?)?)?;
        (key.pair.public() == crew.key() && key.card == crew.card()).then_some(key)
    }

    /// Com que se assinam os banimentos.
    pub const fn pair(&self) -> &Pair {
        &self.pair
    }

    fn board(&self) -> Option<Vault> {
        Vault::read(&hex(&sum(&[BOARD, &self.pair.seed()])))
    }

    /// Deixa no mural quem está banido, para quem não encontra ninguém que conte. Antes, quem chama aprende o que já
    /// está lá: outro da equipe pode ter escrito. Demora: chame fora da janela.
    pub fn post(&self, servers: &[String], medals: &Medals) -> bool {
        self.board().is_some_and(|board| put(servers, &board, medals))
    }

    /// O registro que a equipe divide.
    pub fn shelf(&self) -> Option<Vault> {
        Vault::read(&hex(&sum(&[SHELF, &self.pair.seed()])))
    }

    fn read(&self, offer: &str) -> Option<(PublicKey, Paper)> {
        let content = unhex(offer)?;
        let (once, sealed) = content.split_first_chunk::<32>()?;
        let theirs = agreement::UnparsedPublicKey::new(&X25519, once);
        let seal = |shared: &[u8]| Ok(paper_seal(shared, once, self.card));
        let seal = agreement::agree(&self.box_key, theirs, (), seal).ok()??;
        let (content, _) = seal.open(sealed, None)?;
        let it: Envelope = serde_json::from_slice(&content).ok()?;
        // Ninguém denuncia nem recorre em nome de outra pessoa.
        is_mailbox_of(&it.from, &door(self.card)).then_some((it.from.key, it.paper))
    }

    /// Recolhe o que espera na porta, e o tira de lá: quem chama guarda no registro antes de mais nada.
    pub fn gather(&self, servers: &[String]) -> Vec<(PublicKey, Paper)> {
        let pass = Seal::new(&hex(&sum(&[DOOR, &self.pair.seed()]))).and_then(|it| it.owner());
        let Some(pass) = pass else { return Vec::new() };
        let all = collect(servers, &door(self.card), &pass);
        let mut found: Vec<(PublicKey, Paper)> = Vec::new();
        for it in all.iter().filter_map(|it| self.read(&it.offer)) {
            // O mesmo papel espera nos dois servidores.
            if !found.contains(&it) {
                found.push(it);
            }
        }
        found
    }
}

/// Um passo do registro da equipe, assinado por quem o deu.
pub fn sign_step(me: &Identity, words: &[u8]) -> String {
    hex(&me.sign(&[STEP, words].concat()))
}

pub fn is_step(by: PublicKey, words: &[u8], signature: &str) -> bool {
    let key = UnparsedPublicKey::new(&ED25519, by.0);
    unhex(signature).is_some_and(|it| key.verify(&[STEP, words].concat(), &it).is_ok())
}

fn put(servers: &[String], board: &Vault, medals: &Medals) -> bool {
    let packed = serde_json::to_vec(&medals.justice()).ok().and_then(|it| squeeze(&it));
    let (Some(packed), place, owner) = (packed, board.place(), board.owner()) else { return false };
    let put = |server: &&String| keep_at(server, &place, &owner, &packed).unwrap_or(false);
    servers.iter().filter(put).count() > 0
}

/// Onde quem criou o programa deixa dito qual é a equipe de agora. Quem ficou com uma notícia velha acha por aqui a nova.
fn head(mint: &Mint) -> Option<Vault> {
    Vault::read(&hex(&mint.derive(HEAD)))
}

/// O desse aviso, com a chave que assina as insígnias. Ver o exemplo `equipe`.
pub const CREW_BOARD: &str = "6377cae3ffcbd9b990bc3f5b6fd2c830e70182ef0b357515fa8cf1651b5011a0";

/// O lugar dele, que não é segredo.
pub fn head_of(mint: &Mint) -> Option<String> {
    Some(head(mint)?.place())
}

/// Só no computador de quem criou o programa.
pub fn post_crew(servers: &[String], mint: &Mint, medals: &Medals) -> bool {
    head(mint).is_some_and(|board| put(servers, &board, medals))
}

/// O que está escrito neste lugar. Quem lê confere as assinaturas. Demora: chame fora da janela.
pub fn read_board(servers: &[String], place: &str) -> Vec<Tidings> {
    let read = |server: &String| {
        let content = stretch(&kept_at(server, place).ok()?)?;
        serde_json::from_slice::<Vec<Tidings>>(&content).ok()
    };
    servers.iter().filter_map(read).flatten().collect()
}

/// Lacra para a equipe.
fn close(me: &Identity, crew: &Crew, paper: &Paper) -> Option<String> {
    let card = crew.card();
    let mine = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).ok()?;
    let once = mine.compute_public_key().ok()?.as_ref().to_vec();
    let theirs = agreement::UnparsedPublicKey::new(&X25519, card.0);
    let seal = |shared: &[u8]| Ok(paper_seal(shared, &once, card));
    let seal = agreement::agree_ephemeral(mine, theirs, (), seal).ok()??;
    let it = Envelope { from: me.approach(&door(card)), paper: paper.clone() };
    let (sealed, _) = seal.close(&serde_json::to_vec(&it).ok()?, None)?;
    Some(hex(&[once, sealed].concat()))
}

/// Deixa o papel na porta da equipe. Devolve se algum servidor ficou com ele. O mesmo papel troca o anterior. Demora:
/// chame fora da janela.
pub fn send_paper(servers: &[String], me: &Identity, crew: &Crew, paper: &Paper) -> bool {
    let door = door(crew.card());
    let which = match paper {
        Paper::Report { code } => format!("{door}{code}"),
        // Um recurso por banimento.
        Paper::Appeal { ban, .. } => format!("{door}{ban}"),
    };
    let (Some(offer), Some(letter)) = (close(me, crew, paper), me.letter(&which)) else {
        return false;
    };
    leave(servers, &door, &letter, Some(&Request { offer, ..empty(&door, "") }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_crew_opens_what_is_sent_to_it() {
        let new = || Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let place = |it: &Identity| (it.key(), it.approach("").mailbox);
        let mint = Mint::random().unwrap();
        let (ana, leo, bia, eva) = (new(), new(), new(), new());
        let (crew, mine) = CrewKey::form(&mint, &ana, &[place(&leo), place(&bia)], 1).unwrap();
        // Todos abrem a mesma chave, também quem a formou, e mais ninguém.
        let keys = [&ana, &leo, &bia].map(|it| CrewKey::open(&crew, it).unwrap());
        assert!(keys.iter().all(|it| it.pair().public() == crew.key() && it.card == mine.card));
        assert!(CrewKey::open(&crew, &eva).is_none());
        let shelves = keys.each_ref().map(|it| it.shelf().unwrap().saved());
        assert!(shelves[0] == shelves[1] && shelves[1] == shelves[2]);

        let paper = Paper::Appeal { ban: 7, text: "não fui eu".into() };
        let offer = close(&eva, &crew, &paper).unwrap();
        assert_eq!(keys[1].read(&offer), Some((eva.key(), paper.clone())));
        assert!(!offer.contains(&eva.key().to_string()) && offer.len() < 8000);
        // Bia sai: a chave troca, e ela não abre o que vier depois.
        let (next, _) = CrewKey::form(&mint, &ana, &[place(&leo)], 2).unwrap();
        let offer = close(&eva, &next, &paper).unwrap();
        assert!(CrewKey::open(&next, &bia).is_none() && keys[2].read(&offer).is_none());
        assert!(CrewKey::open(&next, &leo).unwrap().read(&offer).is_some());
        // O maior recurso cabe na porta.
        let long = Paper::Appeal { ban: 7, text: "ã".repeat(Paper::LONGEST) };
        assert!(close(&eva, &next, &long).unwrap().len() / 2 < 3000);
    }
}
