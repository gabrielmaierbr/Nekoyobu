//! Regras, punições e o freio para quem acabou de chegar.

use nekoyobu_hub::{
    Ask, Deed, Member, Named, Order, Penalty, Power, Refusal, Role, Sentence, Tell, Trouble,
    clean_reason, sha256,
};
use nekoyobu_protocol::{PublicKey, clean_text};

use super::{APPROVAL, Answer, Hub, broken, lock, now};
use crate::rights::Rights;
use crate::store::Standing;

const HOUR: u64 = 3600 * 1000;
const DAY: u64 = 24 * HOUR;
const ORDER: &str = "regras";
const FRESH: &str = "novos";
/// Quando a aprovação, ligada por um tempo, se desliga.
const APPROVAL_UNTIL: &str = "aprovacao_ate";

type Result<T> = std::result::Result<T, Trouble>;

/// Um link, escrito de um dos jeitos que o programa abre.
fn has_link(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    text.contains("://") || text.contains("www.")
}

impl Hub {
    pub(super) fn judge(&self, rights: &Rights, ask: Ask) -> Answer {
        let is_admin = || (rights.role >= Role::Admin).then_some(()).ok_or(Trouble::NotAllowed);
        match ask {
            Ask::Punish { key, penalty, hours, reason, erase } => {
                let erases = erase && penalty == Penalty::Ban;
                if erases && !rights.can(Power::Messages) {
                    return Err(Trouble::NotAllowed);
                }
                let who = self.named(key);
                self.punish(rights, key, penalty, hours, &reason)?;
                if erases {
                    let gone = lock(&self.store).erase(key).map_err(broken)?;
                    let count = u32::try_from(gone.len()).unwrap_or(u32::MAX);
                    self.tell_deleted(gone);
                    self.note(rights.key, &Deed::Erased { who, count });
                }
                Ok(())
            }
            Ask::Pardon(key) => {
                self.is_under(rights, key)?;
                let store = lock(&self.store);
                if !store.drop_sentence(key, Penalty::Mute).map_err(broken)? {
                    return Err(Trouble::Gone);
                }
                drop(store);
                self.note(rights.key, &Deed::Pardoned { who: self.named(key) });
                self.show_members();
                Ok(())
            }
            Ask::Order { text, fresh } => {
                is_admin()?;
                let text = clean_text(text.trim());
                if text.chars().count() > Order::LONGEST {
                    return Err(Trouble::TooBig);
                }
                let store = lock(&self.store);
                store.set_fact(ORDER, &text).map_err(broken)?;
                let fresh = fresh.min(Order::MOST_FRESH).to_string();
                store.set_fact(FRESH, &fresh).map_err(broken)?;
                drop(store);
                self.note(rights.key, &Deed::Ordered);
                self.show_order(|_| true);
                Ok(())
            }
            Ask::Accept => {
                let store = lock(&self.store);
                let text = store.fact(ORDER).map_err(broken)?.unwrap_or_default();
                store.set_agreed(rights.key, &sha256(text.as_bytes())).map_err(broken)?;
                drop(store);
                self.show_order(|key| key == rights.key);
                Ok(())
            }
            Ask::ApprovalFor(hours) => {
                is_admin()?;
                self.set_approval(rights.key, true)?;
                let until = now() + u64::from(hours.clamp(1, Sentence::LONGEST)) * HOUR;
                lock(&self.store).set_fact(APPROVAL_UNTIL, &until.to_string()).map_err(broken)?;
                self.show_order(|_| true);
                Ok(())
            }
            _ => Err(Trouble::NotAllowed),
        }
    }

    /// Só quem cuida das pessoas, e só sobre quem está abaixo.
    fn is_under(&self, rights: &Rights, other: PublicKey) -> Answer {
        let theirs = self.rights_of(other).ok_or(Trouble::Gone)?;
        let is_right = rights.can(Power::People) && other != rights.key && rights.is_above(&theirs);
        is_right.then_some(()).ok_or(Trouble::NotAllowed)
    }

    fn punish(
        &self,
        rights: &Rights,
        other: PublicKey,
        penalty: Penalty,
        hours: Option<u32>,
        reason: &str,
    ) -> Answer {
        self.is_under(rights, other)?;
        let hours = hours.filter(|_| penalty.has_term()).map(|it| it.clamp(1, Sentence::LONGEST));
        let sentence = Sentence {
            penalty,
            until: hours.map(|hours| now() + u64::from(hours) * HOUR),
            reason: clean_reason(reason),
            by: self.named(rights.key).name,
        };
        let who = self.named(other);
        let is_here = {
            let seats = lock(&self.seats);
            seats.values().any(|seat| seat.key == other && seat.level > 8)
        };
        let mut store = lock(&self.store);
        // Quem não está aqui lê quando voltar.
        store.set_sentence(other, &sentence, is_here).map_err(broken)?;
        match penalty {
            Penalty::Warn | Penalty::Mute => drop(store),
            Penalty::Kick => {
                store.forget_member(other).map_err(broken)?;
                drop(store);
            }
            Penalty::Ban => {
                store.grant(other, &[]).map_err(broken)?;
                store.place(other, "", Standing::Banned, now()).map_err(broken)?;
                drop(store);
            }
        }
        self.tell(&Tell::Punished(sentence.clone()), |key| key == other);
        if matches!(penalty, Penalty::Kick | Penalty::Ban) {
            let is_ban = penalty == Penalty::Ban;
            let why = if is_ban { Refusal::Banned } else { Refusal::No };
            self.tell(&Tell::Refused(why), |key| key == other);
            self.reseat(other);
            self.shut_out(other);
        }
        let Sentence { reason, .. } = sentence;
        self.note(rights.key, &Deed::Punished { who, penalty, hours, reason });
        self.show_members();
        Ok(())
    }

    /// O banimento já acabou: a pessoa volta a ser alguém de fora.
    pub(super) fn release(&self, store: &crate::store::Store, key: PublicKey) -> Result<bool> {
        let sentence = store.sentence(key, Penalty::Ban).map_err(broken)?;
        let is_over = sentence.is_some_and(|(it, _)| it.until.is_some_and(|until| until <= now()));
        if is_over {
            store.drop_sentence(key, Penalty::Ban).map_err(broken)?;
            store.forget_member(key).map_err(broken)?;
        }
        Ok(is_over)
    }

    /// Por que esta pessoa não entra.
    pub fn sentence(&self, key: PublicKey) -> Option<Sentence> {
        lock(&self.store).sentence(key, Penalty::Ban).ok().flatten().map(|(it, _)| it)
    }

    /// O que aconteceu enquanto ela não estava aqui, uma vez só.
    pub(super) fn show_sentences(&self, key: PublicKey) {
        let store = lock(&self.store);
        let all = store.unseen(key).unwrap_or_default();
        let _ = store.set_seen(key);
        drop(store);
        for sentence in all {
            self.tell(&Tell::Punished(sentence), |it| it == key);
        }
    }

    /// Os prazos que acabaram.
    pub(super) fn end_terms(&self) {
        let ended = lock(&self.store).end_mutes(now()).unwrap_or_default();
        if ended > 0 {
            self.show_members();
        }
        let until = self.approval_until();
        if until.is_some_and(|until| until <= now()) {
            let owner = self.rights().into_iter().find(|it| it.role == Role::Owner);
            if let Some(owner) = owner {
                let _ = self.set_approval(owner.key, false);
            }
        }
    }

    fn approval_until(&self) -> Option<u64> {
        lock(&self.store).fact(APPROVAL_UNTIL).ok()??.parse().ok()
    }

    /// Se alguém precisa aceitar quem chega. Sem prazo.
    pub(super) fn set_approval(&self, by: PublicKey, on: bool) -> Answer {
        let store = lock(&self.store);
        store.set_fact(APPROVAL, if on { "1" } else { "0" }).map_err(broken)?;
        store.set_fact(APPROVAL_UNTIL, "").map_err(broken)?;
        // Quem já esperava não fica do lado de fora vendo os outros passarem.
        let waiting = if on { Vec::new() } else { store.members(true).map_err(broken)? };
        for member in &waiting {
            let inside = Standing::In(Role::Member);
            store.place(member.key, "", inside, now()).map_err(broken)?;
        }
        drop(store);
        self.show_approval(|_| true);
        self.show_order(|_| true);
        self.note(by, &Deed::Approval { on });
        for Member { key, name, .. } in waiting {
            self.receive(key)?;
            self.note(by, &Deed::Admitted { who: Named { key, name } });
        }
        self.show_members();
        Ok(())
    }

    pub(super) fn show_order(&self, wants: impl Fn(PublicKey) -> bool) {
        let _turn = lock(&self.turn);
        let store = lock(&self.store);
        let fact = |name| store.fact(name).ok().flatten().unwrap_or_default();
        let (text, fresh) = (fact(ORDER), fact(FRESH).parse().unwrap_or(0));
        let approval_until = fact(APPROVAL_UNTIL).parse().ok();
        let hash = sha256(text.as_bytes());
        let agreed = store.agreed(&hash).unwrap_or_default();
        drop(store);
        for it in self.rights().into_iter().filter(|it| wants(it.key)) {
            let agreed = text.is_empty() || it.role >= Role::Admin || agreed.contains(&it.key);
            let order = Order { text: text.clone(), agreed, fresh, approval_until };
            self.tell(&Tell::Order(order), |key| key == it.key);
        }
    }

    /// Se esta pessoa pode escrever agora.
    pub(super) fn may_speak(&self, rights: &Rights) -> Answer {
        if lock(&self.store).is_muted(rights.key, now()).map_err(broken)? {
            return Err(Trouble::Muted);
        }
        self.has_agreed(rights)
    }

    /// Se aceitou as regras. Não se pergunta a versão do programa: um alterado diria qualquer uma. Um bot não as lê,
    /// quem o criou sim.
    pub(super) fn has_agreed(&self, rights: &Rights) -> Answer {
        let store = lock(&self.store);
        let text = store.fact(ORDER).map_err(broken)?.unwrap_or_default();
        let is_bot = || store.is_made(rights.key).unwrap_or(false);
        if rights.role >= Role::Admin || text.is_empty() || is_bot() {
            return Ok(());
        }
        let agreed = store.agreed(&sha256(text.as_bytes())).map_err(broken)?;
        agreed.contains(&rights.key).then_some(()).ok_or(Trouble::Unagreed)
    }

    /// Quem acabou de chegar ainda não manda links nem arquivos.
    pub(super) fn may_share(&self, rights: &Rights, text: &str, has_files: bool) -> Answer {
        let is_plain = rights.role == Role::Member && rights.powers.is_empty();
        if !is_plain || !(has_files || has_link(text)) {
            return Ok(());
        }
        let store = lock(&self.store);
        let days = store.fact(FRESH).map_err(broken)?.and_then(|it| it.parse::<u64>().ok());
        let days = days.unwrap_or(0);
        let since = store.since(rights.key).map_err(broken)?.unwrap_or(0);
        let is_fresh = days > 0 && since + days * DAY > now();
        if is_fresh && !store.is_made(rights.key).map_err(broken)? {
            return Err(Trouble::Fresh);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Server;

    const HOME: std::net::IpAddr = std::net::IpAddr::V4(std::net::Ipv4Addr::LOCALHOST);

    /// O que tem prazo acaba sozinho, com o servidor ligado.
    #[test]
    fn terms_come_to_an_end() {
        let folder = std::env::temp_dir().join(format!("turma-prazo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let [owner, leo, bia] = [1, 2, 3].map(|it| PublicKey([it; 32]));
        let new = nekoyobu_hub::Setup::new("Toca", None).unwrap();
        let setup = nekoyobu_hub::Setup { port: 0, owner: Some(owner), approval: false, ..new };
        let here = std::net::Ipv4Addr::LOCALHOST.into();
        let server = Server::start(&folder, &setup, &[here]).unwrap();
        let hub = &server.hub;
        for (key, name) in [(owner, "Ana"), (leo, "Leo"), (bia, "Bia")] {
            hub.greet(key, name, None, HOME).unwrap();
        }
        let punish = |key, penalty| {
            let rights = hub.rights_of(owner).unwrap();
            hub.punish(&rights, key, penalty, Some(1), "").unwrap();
        };
        let is_muted = || lock(&hub.store).is_muted(leo, now()).unwrap();
        punish(leo, Penalty::Mute);
        punish(bia, Penalty::Ban);
        assert!(is_muted() && hub.greet(bia, "Bia", None, HOME) == Ok(Standing::Banned));
        // Uma hora depois.
        for (key, penalty) in [(leo, Penalty::Mute), (bia, Penalty::Ban)] {
            let store = lock(&hub.store);
            let (old, _) = store.sentence(key, penalty).unwrap().unwrap();
            let until = Some(now() - 1);
            store.set_sentence(key, &Sentence { until, ..old }, true).unwrap();
        }
        assert!(!is_muted());
        hub.end_terms();
        assert!(lock(&hub.store).sentence(leo, Penalty::Mute).unwrap().is_none());
        assert_eq!(hub.greet(bia, "Bia", None, HOME), Ok(Standing::In(Role::Member)));
        assert!(hub.sentence(bia).is_none());
        // A aprovação com prazo também se desliga.
        hub.set_approval(owner, true).unwrap();
        lock(&hub.store).set_fact(APPROVAL_UNTIL, &(now() - 1).to_string()).unwrap();
        hub.end_terms();
        assert!(!hub.approval(&lock(&hub.store)) && hub.approval_until().is_none());
        drop(server);
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Da mesma rede, a primeira pessoa nova do dia entra direto, e as outras esperam. Um convite vale por alguém
    /// que responde por ela.
    #[test]
    fn a_second_newcomer_from_the_same_network_waits() {
        let folder = std::env::temp_dir().join(format!("turma-rede-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let person = |it: u8| PublicKey([it; 32]);
        let new = nekoyobu_hub::Setup::new("Toca", None).unwrap();
        let setup = nekoyobu_hub::Setup {
            port: 0,
            owner: Some(person(1)),
            approval: false,
            home: Some(false),
            ..new
        };
        let server = Server::start(&folder, &setup, &[HOME]).unwrap();
        let hub = &server.hub;
        let (flat, other) = ("203.0.113.7".parse().unwrap(), "203.0.113.8".parse().unwrap());
        let come = |who, code: Option<&str>, from| hub.greet(person(who), "Eva", code, from);
        let (inside, outside) = (Ok(Standing::In(Role::Member)), Ok(Standing::Waiting));
        // Sem o limite, todos entram.
        assert!(come(2, None, flat) == inside && come(3, None, flat) == inside);
        lock(&hub.store).set_fact(super::super::ARRIVALS, "1").unwrap();
        assert!(come(4, None, flat) == inside && come(5, None, flat) == outside);
        assert!(come(5, None, flat) == outside, "voltar a bater na porta não a abre");
        assert!(come(4, None, flat) == inside && come(2, None, flat) == inside, "já são daqui");
        assert!(come(6, None, other) == inside, "de outra rede");
        // Aceita por alguém, ou com um convite.
        lock(&hub.store).place(person(5), "", Standing::In(Role::Member), now()).unwrap();
        assert!(come(5, None, flat) == inside);
        drop(server);
        let _ = std::fs::remove_dir_all(folder);
    }
}
