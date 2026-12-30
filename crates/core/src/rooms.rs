//! As salas em que esta pessoa esteve, para voltar a elas outro dia.

use nekoyobu_network::{About, Keeping, Key as RoomKey, Snapshot};
use nekoyobu_storage::{SavedRoom, Settings};

/// O convite, sem a senha. A mesma sala tem sempre o mesmo, mesmo que a regra de quem a abre mude.
pub fn invite_of(key: &str) -> Option<&str> {
    let (invite, _) = key.rsplit_once(' ')?;
    Some(brand::bare_invite(invite).unwrap_or(invite))
}

/// O que é preciso para entrar de novo nela.
pub fn reopening(room: &SavedRoom) -> Option<(RoomKey, About)> {
    let key = room.key.parse().ok()?;
    let owner = room.owner.as_ref().and_then(|owner| owner.parse().ok());
    let keeping = if room.passing {
        Keeping::Nobody
    } else if room.only_owner {
        Keeping::Owner
    } else {
        Keeping::Everyone
    };
    Some((key, About { name: room.name.clone(), owner, keeping, pin: room.pin.clone() }))
}

/// Como estou na sala desta chamada.
#[derive(Debug, Clone, Copy, Default)]
pub struct Visit {
    pub is_mine: bool,
    /// Só bati na porta, e ninguém abriu, ou chamei um amigo, e ele não atendeu: ainda não estive nela.
    pub was_in: bool,
    /// Fica só até voltar de uma atualização.
    pub passing: bool,
    pub leaving: bool,
    /// Em segundos desde 1970.
    pub now: u64,
}

/// Salva a sala desta chamada. `saved_as` é a chave com que ela já ficou, nesta visita. Verdadeiro se mudou algo.
pub fn remember(
    settings: &mut Settings,
    saved_as: &mut Option<String>,
    snapshot: &Snapshot,
    visit: Visit,
) -> bool {
    let Some(key) = snapshot.key.clone() else { return false };
    // Quem não pode abrir a sala nem fica com o que a abre: só entra com ela aberta.
    let only_owner = snapshot.keeping != Keeping::Everyone;
    let pass = if only_owner && !visit.is_mine { SavedRoom::LOCKED.to_owned() } else { key.pass };
    let key = RoomKey { pass, ..key }.to_string();
    let rooms = &mut settings.rooms;
    let known = |room: &SavedRoom| {
        invite_of(&room.key) == invite_of(&key) || saved_as.as_ref() == Some(&room.key)
    };
    let position = rooms.iter().position(known);
    if position.is_none() && !visit.was_in {
        return false;
    }
    let old = position.map(|index| rooms[index].clone()).unwrap_or_default();
    let mut people = old.people.clone();
    for person in snapshot.people.iter().filter(|person| !old.people.contains(&person.name)) {
        people.insert(0, person.name.clone());
    }
    people.truncate(SavedRoom::MOST_PEOPLE);
    let mut keys = old.keys.clone();
    for key in snapshot.people.iter().filter_map(|person| person.identity) {
        let key = key.to_string();
        if !keys.contains(&key) {
            keys.insert(0, key);
        }
    }
    keys.truncate(SavedRoom::MOST_PEOPLE);
    let is_first = saved_as.is_none();
    let room = SavedRoom {
        name: snapshot.room.clone(),
        people,
        keys,
        last: if is_first || visit.leaving { visit.now } else { old.last },
        key,
        favorite: old.favorite,
        // Quem já se sabe que é o dono não muda porque outro anfitrião disse.
        owner: old.owner.clone().or_else(|| snapshot.owner.map(|key| key.to_string())),
        only_owner,
        pin: snapshot.pin.clone(),
        // Salva, ela fica mesmo que desta vez fosse só de passagem.
        passing: visit.passing && !old.favorite,
        changed: old.changed,
    };
    *saved_as = Some(room.key.clone());
    let before = rooms.clone();
    if let Some(index) = position {
        rooms.remove(index);
    }
    // Uma salva continua no lugar dela. As recentes começam pela última.
    let place = position.filter(|_| room.favorite).unwrap_or(0);
    rooms.insert(place, room);
    settings.sort_rooms();
    settings.rooms != before
}
