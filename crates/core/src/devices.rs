//! Os dispositivos que podem usar uma conta: o que está salvo, e o que se mostra aos outros.

use std::sync::Arc;

use nekoyobu_network::{Change, Linked, Pair, PublicKey, Roster};
use nekoyobu_storage::Links;

/// Um segredo salvo em hexadecimal.
pub fn pair(hex: &str) -> Option<Pair> {
    Pair::from_seed(hex.parse::<PublicKey>().ok()?.0)
}

pub fn hex(seed: [u8; 32]) -> String {
    PublicKey(seed).to_string()
}

/// O último pedido de um código novo que se conhece. Ele vai em todo crachá deste dispositivo, até haver
/// outro.
pub fn change_of(links: &Links) -> Option<Change> {
    serde_json::from_str(links.change.as_ref()?).ok()
}

/// O crachá deste dispositivo. `None` se a lista for de outra conta.
pub fn linked(links: &Links, account: PublicKey) -> Option<Arc<Linked>> {
    let roster: Roster = serde_json::from_str(&links.roster).ok()?;
    let device = pair(&links.device).filter(|_| roster.is_from(account))?;
    Some(Arc::new(Linked { device, roster, change: change_of(links) }))
}
