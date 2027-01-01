//! Excluir a conta. O pedido espera 45 dias, aparece em todos os dispositivos dela, e qualquer um deles desiste.
//!
//! Não há um servidor que guarde a conta: quem a apaga são os dispositivos dela. O primeiro que abrir depois do prazo
//! sai dos servidores de grupo e apaga o que há nos pontos de encontro. Cada um apaga o que tem.

use nekoyobu_network::{
    FAREWELL_WAIT, Farewell, Identity, Pair, PublicKey, Roster, Vault, forget_drawer, hash, stamp,
    sweep_notes,
};
use nekoyobu_storage::Links;

use crate::devices::{pair, unlock};
use crate::journal::seconds;

const DAY: u64 = 24 * 60 * 60;

/// O último que se conhece, se é mesmo desta conta.
fn known(links: &Links) -> Option<Farewell> {
    serde_json::from_str(links.farewell.as_ref()?).ok()
}

fn roster(links: &Links) -> Option<Roster> {
    serde_json::from_str(&links.roster).ok()
}

/// Um pedido à espera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Leaving {
    /// Quando a conta some, em segundos desde 1970.
    pub due: u64,
    /// Apaga também o que se escreveu nos servidores de grupo.
    pub erases: bool,
}

impl Leaving {
    /// Quantos dias faltam. Zero no dia.
    pub fn days(&self, now: u64) -> u64 {
        self.due.saturating_sub(now).div_ceil(DAY)
    }
}

/// O pedido que vale, conferido.
pub fn leaving(links: &Links, account: PublicKey) -> Option<Leaving> {
    let it = known(links).filter(|it| roster(links).is_some_and(|all| it.is_for(account, &all)))?;
    Some(Leaving { due: it.due()?, erases: it.erases })
}

/// Sempre depois do que já se conhece, mesmo com o relógio atrasado.
fn next_at(links: &Links) -> u64 {
    known(links).map_or(0, |it| it.at + 1).max(seconds())
}

fn with(links: &Links, farewell: &Farewell) -> Option<Links> {
    Some(Links { farewell: Some(serde_json::to_string(farewell).ok()?), ..links.clone() })
}

/// Pede. `None` com o código de recuperação errado.
pub fn ask(links: &Links, account: [u8; 32], code: &str, erases: bool) -> Option<Links> {
    let keeper = pair(&unlock(links, code)?)?;
    with(links, &Farewell::ask(&Pair::from_seed(account)?, &keeper, next_at(links), erases))
}

/// Desiste, sem código.
pub fn cancel(links: &Links, account: [u8; 32]) -> Option<Links> {
    let device = pair(&links.device)?;
    with(links, &Farewell::cancel(&Pair::from_seed(account)?, &device, next_at(links)))
}

/// O que se conta aos outros dispositivos, e de quando é.
pub fn tell(links: &Links) -> Option<(u64, String)> {
    Some((known(links)?.at, links.farewell.clone()?))
}

/// Outro dispositivo pediu ou desistiu. `None` se não é novidade, ou se quem assinou não podia.
pub fn hear(links: &Links, account: PublicKey, words: &str) -> Option<Links> {
    let it: Farewell = serde_json::from_str(words).ok()?;
    let is_new = known(links).is_none_or(|old| it.at > old.at);
    // O relógio de outro pode estar adiantado, mas não tanto: um pedido do futuro não poderia ser desfeito.
    let is_sane = it.at <= seconds() + DAY;
    let can = roster(links).is_some_and(|all| it.is_for(account, &all));
    (is_new && is_sane && can).then(|| with(links, &it)).flatten()
}

/// O prazo passou mesmo? Um relógio adiantado não pode apagar uma conta: quem diz a hora é um ponto de encontro, que
/// a assina. Demora: chame fora da janela.
pub fn has_passed(servers: &[String], due: u64) -> bool {
    stamp(servers, &hash(b"adeus")).is_some_and(|it| it.at / 1000 >= due)
}

/// Apaga o que esta conta deixou nos pontos de encontro. O pedido fica lá mais um pouco, para os outros dispositivos
/// dela também saberem. Demora: chame fora da janela.
pub fn sweep(servers: &[String], me: &Identity, links: &Links, page: Option<&[u8]>) {
    if let Some(vault) = links.vault.as_ref().and_then(|it| Vault::read(it)) {
        vault.forget(servers);
    }
    if let Some(device) = pair(&links.device) {
        forget_drawer(servers, me, &device);
    }
    sweep_notes(servers, me, page);
}

/// O prazo, para os textos.
pub const DAYS: u64 = FAREWELL_WAIT / DAY;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::devices;

    const ACCOUNT: [u8; 32] = [5; 32];

    #[test]
    fn only_the_recovery_code_asks_and_any_device_gives_up() {
        let me = Pair::from_seed(ACCOUNT).unwrap().public();
        let bare = devices::first(ACCOUNT, "mesa").unwrap();
        let (locked, code) = devices::lock(bare.keeper.as_ref().unwrap()).unwrap();
        let desk = devices::protect(bare, locked, &code);
        let (desk, phone) = devices::with(&desk, ACCOUNT, "bolso", &code).unwrap();
        assert!(ask(&desk, ACCOUNT, "AAAA", false).is_none());
        let desk = ask(&desk, ACCOUNT, &code, true).unwrap();
        let wait = leaving(&desk, me).unwrap();
        assert!(wait.erases && wait.days(seconds()) == DAYS);
        // O celular fica sabendo, e desiste por todos.
        let phone = hear(&phone, me, &tell(&desk).unwrap().1).unwrap();
        assert_eq!(leaving(&phone, me), Some(wait));
        let phone = cancel(&phone, ACCOUNT).unwrap();
        let back = hear(&desk, me, &tell(&phone).unwrap().1).unwrap();
        assert!(leaving(&back, me).is_none());
        // O pedido antigo, de volta, não vale mais que a desistência.
        assert!(hear(&back, me, &tell(&desk).unwrap().1).is_none());
        // Quem só tem a chave da conta e a de um dispositivo não consegue pedir: falta a guardiã.
        let (account, device) =
            (Pair::from_seed(ACCOUNT).unwrap(), devices::pair(&phone.device).unwrap());
        let forged = Farewell::ask(&account, &device, seconds() + 60, false);
        assert!(hear(&back, me, &serde_json::to_string(&forged).unwrap()).is_none());
        // Nem quem saiu da lista consegue desistir por ela, ou alguém de outra conta pedir.
        let gone = Pair::from_seed([9; 32]).unwrap();
        let other = Farewell::cancel(&account, &gone, seconds() + 60);
        assert!(hear(&desk, me, &serde_json::to_string(&other).unwrap()).is_none());
        assert!(leaving(&desk, gone.public()).is_none());
    }
}
