//! Em quem confio. Só com a confiança dos dois lados a conversa com um amigo vai direto de um aparelho ao outro, e
//! cada um pode saber onde o outro está. Sem ela, passa por um servidor de grupo em que os dois estão.

use nekoyobu_network::{PublicKey, code};
use nekoyobu_storage::{Bond, Settings};

use crate::people::{is_checked, set_checked};

/// Até a 0.37.0 bastava ser amigo. Quem já era continua como estava: cada um já pôde ver o endereço do outro.
/// Verdadeiro na vez em que isso muda algo.
pub fn settle(settings: &mut Settings, now: u64) -> bool {
    if std::mem::replace(&mut settings.interface.trust_apart, true) {
        return false;
    }
    let friends = settings.friends.iter().filter(|it| it.bond == Bond::Friends);
    let friends: Vec<_> =
        friends.filter_map(|it| Some((it.key.parse().ok()?, it.name.clone()))).collect();
    for (key, name) in friends {
        set_checked(&mut settings.people, (key, &name), true, now);
    }
    // Um pedido que já ia a caminho também foi feito quando bastava isso.
    for friend in settings.friends.iter_mut().filter(|it| it.bond == Bond::Asked) {
        friend.trusted = true;
    }
    true
}

/// A quem pedi amizade confiando, ou aceitei assim. Com a chave dela na mão, a confiança passa a ser da pessoa.
pub fn keep(settings: &mut Settings, now: u64) -> bool {
    let friends = settings.friends.iter_mut();
    let mut new = Vec::new();
    for friend in friends.filter(|it| it.trusted && it.bond == Bond::Friends) {
        if let Ok(key) = friend.key.parse::<PublicKey>() {
            friend.trusted = false;
            new.push((key, friend.name.clone()));
        }
    }
    for (key, name) in &new {
        set_checked(&mut settings.people, (*key, name), true, now);
    }
    !new.is_empty()
}

/// Amigos em quem ainda não confio.
pub fn wary(settings: &Settings) -> Vec<PublicKey> {
    let friends = settings.friends.iter().filter(|it| it.bond == Bond::Friends && !it.trusted);
    let friends = friends.filter_map(|it| it.key.parse().ok());
    friends.filter(|key| !is_checked(&settings.people, *key)).collect()
}

/// Dos pedidos que fiz, os de quem confio.
pub fn vouched(settings: &Settings) -> Vec<String> {
    let asked = settings.friends.iter().filter(|it| it.bond == Bond::Asked);
    asked.filter(|it| vouches(settings, &it.code)).map(|it| it.code.clone()).collect()
}

/// Quem pode saber onde estou.
pub fn trusted(settings: &Settings) -> Vec<PublicKey> {
    let all = settings.people.iter().filter(|it| it.checked && !it.blocked);
    all.filter_map(|it| it.key.parse().ok()).collect()
}

/// Confio na pessoa deste ID, a quem peço amizade ou que a pediu.
pub fn vouch(settings: &mut Settings, id: &str) {
    if let Some(friend) = settings.friends.iter_mut().find(|it| it.code == id) {
        friend.trusted = true;
    }
}

/// Se já confio na pessoa deste ID.
pub fn vouches(settings: &Settings, id: &str) -> bool {
    settings.friends.iter().any(|it| it.code == id && it.trusted)
        || trusted(settings).into_iter().any(|key| code(key) == id)
}

#[cfg(test)]
mod tests {
    use nekoyobu_network::{Identity, PublicKey};
    use nekoyobu_storage::Friend;

    use super::*;

    fn friend(seed: u8, bond: Bond) -> (PublicKey, Friend) {
        let key = Identity::from_seed(&[seed; 32]).unwrap().key();
        let (code, hex) = (code(key), key.to_string());
        (key, Friend { code, key: hex, name: "Leo".into(), bond, ..Friend::default() })
    }

    #[test]
    fn old_friends_stay_trusted_and_new_ones_wait() {
        let ((leo, one), (bia, two)) = (friend(1, Bond::Friends), friend(2, Bond::Wants));
        let mut settings = Settings { friends: vec![one, two], ..Settings::default() };
        assert!(settle(&mut settings, 5) && !settle(&mut settings, 6));
        assert!(wary(&settings).is_empty() && trusted(&settings) == [leo]);
        // Quem aceito depois disso espera a confiança.
        settings.friends[1].bond = Bond::Friends;
        assert_eq!(wary(&settings), [bia]);
        let id = settings.friends[1].code.clone();
        vouch(&mut settings, &id);
        assert!(vouches(&settings, &id) && wary(&settings).is_empty());
        assert!(keep(&mut settings, 7) && !keep(&mut settings, 8));
        assert_eq!(trusted(&settings).len(), 2);
        // Mudar de ideia vale.
        set_checked(&mut settings.people, (bia, ""), false, 9);
        assert!(wary(&settings) == [bia] && !vouches(&settings, &id));
    }

    /// Só vai de confiança para a rede o pedido que fiz assim. O resto, ao aceitarem, não conta onde estou.
    #[test]
    fn only_a_vouched_request_is_told_as_such() {
        let mut settings = Settings::default();
        for id in ["A", "B"] {
            let friend = Friend { code: id.into(), bond: Bond::Asked, ..Friend::default() };
            settings.friends.push(friend);
        }
        assert!(vouched(&settings).is_empty());
        vouch(&mut settings, "B");
        assert_eq!(vouched(&settings), ["B"]);
    }
}
