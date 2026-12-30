//! O que pode ser impróprio para menores: quem administra marca, e cada um confirma uma vez que pode ver.

use nekoyobu_hub::{Rules, Sign};
use nekoyobu_storage::SavedServer;

/// Como a confirmação fica salva.
fn name(of: Sign) -> String {
    match of {
        Sign::Server => SavedServer::WHOLE.to_owned(),
        Sign::Text(id) => format!("t{id}"),
        Sign::Voice(id) => format!("v{id}"),
    }
}

/// O que ainda falta confirmar para ver isto: o servidor inteiro, se a marca é dele, ou só o canal.
pub fn missing(saved: &SavedServer, rules: Option<&Rules>, of: Sign) -> Option<Sign> {
    let rules = rules?;
    let whole = rules.adult.as_ref()?.contains(&Sign::Server).then_some(Sign::Server);
    let needed = whole.or_else(|| rules.is_adult(of).then_some(of))?;
    // Quem confirmou o servidor não confirma cada canal.
    let has = |of| saved.adult.contains(&name(of));
    (!has(needed) && !has(Sign::Server)).then_some(needed)
}

/// Verdadeiro se ainda não estava confirmado.
pub fn confirm(saved: &mut SavedServer, of: Sign) -> bool {
    let is_new = !saved.adult.contains(&name(of));
    if is_new {
        saved.adult.push(name(of));
    }
    is_new
}
