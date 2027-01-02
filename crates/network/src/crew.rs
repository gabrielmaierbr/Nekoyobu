//! A chave da equipe do Nekoyobu, e o que chega a ela: denúncias e recursos.
//!
//! Tudo vai lacrado pelos pontos de encontro, que não sabem o que há dentro nem de quem é. A denúncia é grande demais
//! para a porta: fica em um cofre, e na porta vai só o código dele. Quem sai da equipe não abre o que vier depois,
//! porque a chave troca.

use std::sync::Arc;

use aws_lc_rs::agreement::{self, EphemeralPrivateKey, X25519};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use aws_lc_rs::signature::{ED25519, UnparsedPublicKey};
use nekoyobu_deed::{board_of, crew_door};
use nekoyobu_protocol::{
    Approach, Crew, Gavel, Lock, Medals, Mint, Pair, PublicKey, Request, Tidings, code,
};
use serde::{Deserialize, Serialize};

use crate::drawer::{squeeze, stretch};
use crate::friends::{empty, hex, unhex};
use crate::identity::is_mailbox_of;
use crate::meeting::{Title, collect, kept_at, leave, write_at};
use crate::seal::Seal;
use crate::{Identity, Vault};

const LOCK: &[u8] = b"Nekoyobu equipe tranca 1\0";
const CARD: &[u8] = b"Nekoyobu equipe cartao 1\0";
const DOOR: &[u8] = b"Nekoyobu equipe porta 1\0";
const SHELF: &[u8] = b"Nekoyobu equipe registro 1\0";
const PAPER: &[u8] = b"Nekoyobu equipe papel 1\0";
const BOARD: &[u8] = b"Nekoyobu equipe mural 1\0";
const HEAD: &[u8] = b"Nekoyobu equipe aviso 1\0";
const HAND: &[u8] = b"Nekoyobu equipe mao 1\0";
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

/// Onde o que era para esta equipe ficava na 0.38.0, e as palavras que quem manda ainda assina.
fn door(card: PublicKey) -> String {
    format!("nekoyobu equipe {card}")
}

fn paper_seal(shared: &[u8], once: &[u8], card: PublicKey) -> Option<Seal> {
    Seal::new(&hex(&sum(&[PAPER, shared, once, &card.0])))
}

/// A chave da equipe, aberta: só quem é dela a tem.
pub struct CrewKey {
    pair: Gavel,
    box_key: agreement::PrivateKey,
    card: PublicKey,
}

impl std::fmt::Debug for CrewKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CrewKey")
    }
}

impl CrewKey {
    /// `mine`: o segredo entre mim e quem formou a equipe.
    fn of(crew: Pair, mine: &str) -> Option<Self> {
        let hand = Pair::from_seed(Self::hand(mine, crew.public()))?;
        let pair = Gavel { crew, mine: hand };
        let seed = sum(&[CARD, &pair.crew.seed()]);
        let box_key = agreement::PrivateKey::from_private_key(&X25519, &seed).ok()?;
        let mut card = [0; 32];
        card.copy_from_slice(box_key.compute_public_key().ok()?.as_ref());
        Some(Self { pair, box_key, card: PublicKey(card) })
    }

    /// Com que um membro assina: só ele e quem formou a equipe sabem calcular.
    fn hand(shared: &str, crew: PublicKey) -> [u8; 32] {
        sum(&[HAND, shared.as_bytes(), &crew.0])
    }

    /// Forma uma equipe nova, com uma chave que ninguém de antes conhece. `members`: a chave e a caixa de cada um. Quem a
    /// forma também faz parte.
    pub fn form(
        mint: &Mint,
        me: &Identity,
        members: &[(PublicKey, PublicKey)],
        at: u64,
    ) -> Option<(Crew, Self)> {
        let mine = (me.key(), me.approach("").mailbox);
        let key = Self::of(Pair::random()?, &me.pair(mine.0, mine.1)?)?;
        let others = members.iter().filter(|(member, _)| *member != mine.0);
        let all = std::iter::once(&mine).chain(others).map(|to| {
            let (sealed, _) = Self::lock(me, *to)?.close(&key.pair.crew.seed(), None)?;
            let hand = Self::hand(&me.pair(to.0, to.1)?, key.pair.public());
            let lock = Lock { holder: Medals::holder_of(&code(to.0)), sealed: hex(&sealed) };
            Some((lock, Pair::from_seed(hand)?.public()))
        });
        let (locks, signers) = all.collect::<Option<(Vec<_>, Vec<_>)>>()?;
        let board = board_of(key.pair.public());
        let keys = (key.pair.public(), key.card);
        Some((Crew::new(mint, at, keys, mine, (board, locks), signers), key))
    }

    fn lock(me: &Identity, (key, mailbox): (PublicKey, PublicKey)) -> Option<Seal> {
        Seal::new(&hex(&sum(&[LOCK, me.pair(key, mailbox)?.as_bytes()])))
    }

    /// A minha, se eu for desta equipe.
    pub fn open(crew: &Crew, me: &Identity) -> Option<Self> {
        let holder = Medals::holder_of(&code(me.key()));
        let lock = crew.locks.iter().find(|lock| lock.holder == holder)?;
        let (seed, _) = Self::lock(me, crew.from)?.open(&unhex(&lock.sealed)?, None)?;
        let (from, mailbox) = crew.from;
        let key = Self::of(Pair::from_seed(seed.try_into().ok()?)?, &me.pair(from, mailbox)?)?;
        (key.pair.public() == crew.key() && key.card == crew.card()).then_some(key)
    }

    /// Com que se assinam os banimentos.
    pub const fn pair(&self) -> &Gavel {
        &self.pair
    }

    /// Prova que a porta e o mural são desta equipe.
    fn title(&self) -> Option<Title> {
        let pair = Pair::from_seed(self.pair.crew.seed())?;
        Some(Title::new(pair.public(), move |words| pair.sign(words)))
    }

    /// Deixa no mural quem está banido, para quem não encontra ninguém que conte. Antes, quem chama aprende o que já
    /// está lá: outro da equipe pode ter escrito. Demora: chame fora da janela.
    pub fn post(&self, servers: &[String], medals: &Medals) -> bool {
        let owner = Vault::read(&hex(&sum(&[BOARD, &self.pair.crew.seed()])));
        let (Some(title), Some(owner)) = (self.title(), owner) else { return false };
        put(servers, &title, &owner.owner(), medals)
    }

    /// O registro que a equipe divide.
    pub fn shelf(&self) -> Option<Vault> {
        Vault::read(&hex(&sum(&[SHELF, &self.pair.crew.seed()])))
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
        let pass = Seal::new(&hex(&sum(&[DOOR, &self.pair.crew.seed()])));
        let (Some(pass), title) = (pass.and_then(|it| it.owner()), self.title()) else {
            return Vec::new();
        };
        let mut all = collect(servers, &crew_door(self.pair.public()), &pass, title.as_ref());
        // Quem ainda está na 0.38.0 deixa na de antes.
        all.extend(collect(servers, &door(self.card), &pass, title.as_ref()));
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

fn put(servers: &[String], title: &Title, owner: &str, medals: &Medals) -> bool {
    let packed = serde_json::to_vec(&medals.justice()).ok().and_then(|it| squeeze(&it));
    let Some(packed) = packed else { return false };
    let put = |server: &&String| write_at(server, title, owner, &packed).unwrap_or(false);
    servers.iter().filter(put).count() > 0
}

/// O mural de quem criou o programa, que diz qual é a equipe de agora: quem ficou com uma notícia velha acha por aqui a
/// nova. Sai da chave que assina as insígnias, e só ela escreve nele. Ver o exemplo `equipe`.
pub const CREW_BOARD: &str = "73d4388df0e5a060ddcb730cd095773a26fe686244ca78b19c8eff68c9468762";

/// O lugar dele, que não é segredo.
pub fn head_of(mint: &Mint) -> String {
    board_of(mint.public())
}

/// Só no computador de quem criou o programa.
pub fn post_crew(servers: &[String], mint: &Arc<Mint>, medals: &Medals) -> bool {
    let Some(owner) = Vault::read(&hex(&mint.derive(HEAD))) else { return false };
    let signer = mint.clone();
    let title = Title::new(mint.public(), move |words| signer.sign(words));
    put(servers, &title, &owner.owner(), medals)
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
    let context = door(crew.card());
    let door = crew_door(crew.key());
    let which = match paper {
        Paper::Report { code } => format!("{context}{code}"),
        // Um recurso por banimento.
        Paper::Appeal { ban, .. } => format!("{context}{ban}"),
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
