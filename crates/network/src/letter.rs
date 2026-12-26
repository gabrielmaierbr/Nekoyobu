//! Uma mensagem para um amigo que não está aqui, que espera por ele em um servidor dos dois.
//!
//! Vai fechada com o segredo que só os dois calculam: o servidor sabe de quem é e para quem, e nada
//! do que há nela. Dentro vai a mesma frase assinada de uma conversa ao vivo.

use aws_lc_rs::digest::{SHA256, digest};
use nekoyobu_protocol::PublicKey;

use crate::Identity;
use crate::friends::{hex, unhex};
use crate::proof::{Content, Proof, Statement};
use crate::seal::Seal;

/// A chave e a caixa de um amigo.
pub type Mailbox = (PublicKey, PublicKey);

fn seal(me: &Identity, (key, mailbox): Mailbox) -> Option<Seal> {
    // Outro uso do mesmo segredo: nada daqui abre o que passa pelos pontos de encontro.
    Seal::new(&format!("{}carta", me.pair(key, mailbox)?))
}

/// A frase, assinada por mim.
pub fn sign_letter(me: &Identity, to: PublicKey, room: &str, text: &str, at: u64) -> Proof {
    let content = Content::Text(text.to_owned());
    let room = room.to_owned();
    Proof::sign(me, Statement { at, room, number: 0, to: Some(to), content })
}

/// Fecha a frase. Devolve o número dela no servidor e o que ele guarda.
pub fn close_letter(me: &Identity, to: Mailbox, proof: &Proof) -> Option<(String, String)> {
    let content = serde_json::to_vec(proof).ok()?;
    let (sealed, _) = seal(me, to)?.close(&content, None)?;
    Some((hex(digest(&SHA256, &sealed).as_ref()), hex(&sealed)))
}

/// Abre a de um amigo. `None` se não foi ele que a escreveu, ou se não era para mim.
pub fn open_letter(me: &Identity, from: Mailbox, sealed: &str) -> Option<Proof> {
    let (content, _) = seal(me, from)?.open(&unhex(sealed)?, None)?;
    let proof: Proof = serde_json::from_slice(&content).ok()?;
    let is_right = proof.key == from.0 && proof.statement.to == Some(me.key());
    (is_right && proof.is_valid()).then_some(proof)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_friend_opens_it_and_nobody_can_send_it_back() {
        let new = || Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let (ana, leo, eve) = (new(), new(), new());
        let place = |it: &Identity| (it.key(), it.approach("").mailbox);
        let proof = sign_letter(&ana, leo.key(), "Amigos", "até amanhã", 1_790_000_000_123);
        let (mark, sealed) = close_letter(&ana, place(&leo), &proof).unwrap();
        assert_eq!(mark.len(), 64);
        assert!(!sealed.contains(&hex("amanhã".as_bytes())));
        assert_eq!(open_letter(&leo, place(&ana), &sealed), Some(proof));
        // Quem guarda, ou outro amigo, não abre. E devolvida a quem escreveu, não vale.
        assert_eq!(open_letter(&eve, place(&ana), &sealed), None);
        assert_eq!(open_letter(&leo, place(&eve), &sealed), None);
        assert_eq!(open_letter(&ana, place(&leo), &sealed), None);
        assert_eq!(open_letter(&leo, place(&ana), "zz"), None);
    }
}
