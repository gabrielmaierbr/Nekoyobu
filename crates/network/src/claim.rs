//! O pedido de uma insígnia que se dá sozinha, como a dos primeiros cinquenta.
//!
//! Cada programa deixa um pedido no ponto de encontro, e o de quem criou o projeto os recolhe de vez em
//! quando. O pedido vai fechado para uma chave que só está no computador dele: nem o servidor, nem quem
//! souber em que porta eles ficam, descobre de quem são. A resposta espera na porta de quem pediu, a mesma
//! dos amigos, e é a própria insígnia, que ninguém consegue inventar.

use aws_lc_rs::agreement::{self, EphemeralPrivateKey, X25519};
use aws_lc_rs::digest::{SHA256, digest};
use aws_lc_rs::rand::SystemRandom;
use nekoyobu_protocol::{Approach, Mint, PublicKey, Request, Tidings};

use crate::Identity;
use crate::friends::{empty, hex, unhex};
use crate::identity::is_mailbox_of;
use crate::meeting::{Title, collect, leave};
use crate::seal::Seal;

/// Onde os pedidos ficam. Não é segredo: o que há neles, sim.
const DOOR: &str = "nekoyobu insignias pedidos 1";
const PURPOSE: &[u8] = b"Nekoyobu pedido de insignia 1\0";
/// Antes da insígnia que chega como resposta.
const NEWS: &str = "insignias:";

/// Quem recolhe os pedidos. A outra metade sai da chave que assina as insígnias.
pub const CLERK: &str = "b1b50d00696f2f806dc9375d295c622ac41f38085ff0bd32d01ff811d91bf638";

/// O segredo entre quem pede e quem recolhe.
fn seal(shared: &[u8], once: &[u8], clerk: PublicKey) -> Option<Seal> {
    let whole = [PURPOSE, shared, once, &clerk.0].concat();
    Seal::new(&hex(digest(&SHA256, &whole).as_ref()))
}

/// O que se deixa na porta: a minha apresentação, fechada para `clerk`.
fn close(me: &Identity, clerk: PublicKey) -> Option<String> {
    let mine = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).ok()?;
    let once = mine.compute_public_key().ok()?.as_ref().to_vec();
    let theirs = agreement::UnparsedPublicKey::new(&X25519, clerk.0);
    let seal = agreement::agree_ephemeral(mine, theirs, (), |it| Ok(seal(it, &once, clerk)));
    let content = serde_json::to_vec(&me.approach(DOOR)).ok()?;
    let (sealed, _) = seal.ok()??.close(&content, None)?;
    Some(hex(&[once, sealed].concat()))
}

/// Pede a minha. Devolve se algum servidor ficou com o pedido. Um novo troca o anterior.
pub fn ask_medal(servers: &[String], me: &Identity, clerk: PublicKey) -> bool {
    let (Some(offer), Some(letter)) = (close(me, clerk), me.letter(DOOR)) else { return false };
    let request = Request { offer, ..empty(DOOR, "") };
    leave(servers, DOOR, &letter, Some(&request))
}

/// Quem abre os pedidos.
pub struct Clerk {
    key: agreement::PrivateKey,
    public: PublicKey,
    /// Prova de que a porta é dele.
    pass: String,
}

impl std::fmt::Debug for Clerk {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Clerk")
    }
}

impl Clerk {
    pub fn new(mint: &Mint) -> Option<Self> {
        let key = agreement::PrivateKey::from_private_key(&X25519, &mint.derive(PURPOSE)).ok()?;
        let mut public = [0; 32];
        public.copy_from_slice(key.compute_public_key().ok()?.as_ref());
        let pass = Seal::new(&hex(&mint.derive(b"Nekoyobu porta das insignias 1\0")))?.owner()?;
        Some(Self { key, public: PublicKey(public), pass })
    }

    pub const fn public(&self) -> PublicKey {
        self.public
    }

    fn open(&self, offer: &str) -> Option<PublicKey> {
        let content = unhex(offer)?;
        let (once, sealed) = content.split_first_chunk::<32>()?;
        let theirs = agreement::UnparsedPublicKey::new(&X25519, once);
        let seal = agreement::agree(&self.key, theirs, (), |it| Ok(seal(it, once, self.public)))
            .ok()??;
        let (content, _) = seal.open(sealed, None)?;
        let who: Approach = serde_json::from_slice(&content).ok()?;
        // Só a própria pessoa pede a dela.
        is_mailbox_of(&who, DOOR).then_some(who.key)
    }

    /// Recolhe os pedidos que esperam, e os tira de lá.
    pub fn gather(&self, servers: &[String]) -> Vec<PublicKey> {
        // O endereço desta é fixo, e não sai de chave nenhuma: só pede para ela continuar minha comigo fora.
        let title = Title::new(self.public, |_| String::new());
        let all = collect(servers, DOOR, &self.pass, Some(&title));
        let mut keys: Vec<_> = all.iter().filter_map(|it| self.open(&it.offer)).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    }
}

/// Manda a insígnia a quem tem este ID, ou a deixa esperando na porta dele.
pub fn send_medal(servers: &[String], id: &str, news: &Tidings) -> bool {
    let Ok(words) = serde_json::to_string(news) else { return false };
    let Some(letter) = Seal::new(&format!("{NEWS}{id}")).and_then(|it| it.owner()) else {
        return false;
    };
    let request = Request { offer: format!("{NEWS}{words}"), ..empty("", "") };
    leave(servers, id, &letter, Some(&request))
}

/// O que veio, se é uma insígnia. Quem a lê ainda confere a assinatura.
pub fn news(request: &Request) -> Option<Tidings> {
    serde_json::from_str(request.offer.strip_prefix(NEWS)?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_clerk_reads_who_asked() {
        let new = || Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let (mint, other) = (Mint::random().unwrap(), Mint::random().unwrap());
        let (clerk, eve) = (Clerk::new(&mint).unwrap(), Clerk::new(&other).unwrap());
        assert_ne!(clerk.public(), eve.public());
        let ana = new();
        let offer = close(&ana, clerk.public()).unwrap();
        assert_eq!((clerk.open(&offer), eve.open(&offer)), (Some(ana.key()), None));
        assert!(!offer.contains(&ana.key().to_string()));
        // O mesmo pedido nunca sai igual: não dá para ligar um ao outro.
        assert_ne!(offer, close(&ana, clerk.public()).unwrap());
        // A apresentação que ela fez a um amigo não serve para pedir em nome dela.
        let forged = serde_json::to_vec(&ana.approach("AAAA-BBBB-CCCC")).unwrap();
        let once = EphemeralPrivateKey::generate(&X25519, &SystemRandom::new()).unwrap();
        let public = once.compute_public_key().unwrap().as_ref().to_vec();
        let theirs = agreement::UnparsedPublicKey::new(&X25519, clerk.public().0);
        let key = |it: &[u8]| Ok(seal(it, &public, clerk.public()));
        let key = agreement::agree_ephemeral(once, theirs, (), key).unwrap().unwrap();
        let sealed = key.close(&forged, None).unwrap().0;
        assert_eq!(clerk.open(&hex(&[public, sealed].concat())), None);
        assert_eq!(clerk.open("zz"), None);
    }
}
