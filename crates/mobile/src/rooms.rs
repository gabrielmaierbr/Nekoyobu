//! As salas da conta: as salvas e as recentes. As de outros dispositivos aparecem aqui, e as daqui, neles.

use nekoyobu_core::journal::seconds;
use nekoyobu_core::rooms::{self, invite_of, reopening};
use nekoyobu_core::same_rooms::name_of;
use nekoyobu_network::{End, Invite, Network};
use nekoyobu_storage::SavedRoom;
use serde::Serialize;

use crate::account::Account;
use crate::call::Call;
use crate::{App, Trouble};

/// Uma sala, para a tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Place {
    /// Por onde a tela a chama. Não diz o convite.
    pub id: String,
    pub name: String,
    /// Quem já esteve nela, os últimos primeiro.
    pub people: Vec<String>,
    /// Em segundos desde 1970.
    pub last: u64,
    pub is_saved: bool,
    /// As pessoas dela se ligam umas às outras, sem servidor no meio.
    pub is_direct: bool,
}

/// A sala em que estou, por um convite ou da lista.
#[derive(Debug, Default)]
pub struct Visit {
    is_on: bool,
    saved_as: Option<String>,
    has_pin: bool,
    /// Uma chamada que fiz a um amigo: sem ele atender, não é uma sala em que estive.
    pub is_between_two: bool,
}

impl Account {
    pub fn rooms(&self) -> Vec<Place> {
        let shown = |room: &SavedRoom| {
            let (key, _) = reopening(room).filter(|_| !room.passing)?;
            Some(Place {
                id: name_of(room),
                name: room.name.clone(),
                people: room.people.clone(),
                last: room.last,
                is_saved: room.favorite,
                is_direct: key.invite.lent.is_none(),
            })
        };
        self.settings.rooms.iter().filter_map(shown).collect()
    }

    fn room(&self, id: &str) -> Option<usize> {
        self.settings.rooms.iter().position(|room| name_of(room) == id)
    }
}

impl App {
    /// A sala da lista com este convite.
    pub(crate) fn known_room(&self, invite: &Invite) -> Option<String> {
        let rooms = &self.account.as_ref()?.settings.rooms;
        let is_it =
            |room: &&SavedRoom| reopening(room).is_some_and(|(key, _)| key.invite == *invite);
        rooms.iter().find(is_it).map(name_of)
    }

    pub(crate) fn reopen(&mut self, id: &str, pin: String) {
        self.trouble = None;
        self.hang_up();
        let Some(account) = &self.account else { return };
        let room = account.room(id).and_then(|at| reopening(&account.settings.rooms[at]));
        let Some((key, about)) = room else {
            self.trouble = Some(Trouble::NoRoom);
            return;
        };
        let mut network = Network { pin, ..self.network() };
        network.known.extend(about.owner);
        let has_pin = !network.pin.is_empty();
        let call = Call::reopen((key, about), &account.me.name, network, &self.eyes);
        self.enter(has_pin, call);
    }

    pub(crate) fn enter(&mut self, has_pin: bool, call: Option<Call>) {
        self.visit = Visit { is_on: call.is_some(), has_pin, ..Visit::default() };
        self.trouble = if call.is_none() { Some(Trouble::NoSound) } else { None };
        self.call = call;
    }

    /// Salva a sala desta chamada, para voltar outro dia. `leaving` marca a hora da saída.
    pub(crate) fn remember_room(&mut self, leaving: bool) {
        let (Some(call), Some(account), true) = (&self.call, &mut self.account, self.visit.is_on)
        else {
            return;
        };
        let snapshot = call.snapshot();
        let visit = rooms::Visit {
            is_mine: snapshot.owner == Some(account.key()),
            was_in: snapshot.is_host && !self.visit.is_between_two || !snapshot.people.is_empty(),
            passing: false,
            leaving,
            now: seconds(),
        };
        if rooms::remember(&mut account.settings, &mut self.visit.saved_as, &snapshot, visit) {
            account.save();
        }
    }

    /// A chamada acabou sozinha.
    pub(crate) fn end_visit(&mut self, end: &End) {
        self.remember_room(true);
        let visit = std::mem::take(&mut self.visit);
        if visit.has_pin && self.trouble == Some(Trouble::RoomPin) {
            self.trouble = Some(Trouble::WrongPin);
        }
        // Tirado dela, o convite que ficou não abre mais nada.
        if let (End::Removed, Some(key), Some(account)) = (end, visit.saved_as, &mut self.account) {
            account.settings.rooms.retain(|it| invite_of(&it.key) != invite_of(&key));
            account.save();
        }
    }

    pub(crate) fn keep_room(&mut self, id: &str, on: bool) {
        let Some(account) = &mut self.account else { return };
        if let Some(at) = account.room(id) {
            account.settings.rooms[at].favorite = on;
            account.settings.sort_rooms();
            account.save();
        }
    }

    pub(crate) fn drop_room(&mut self, id: &str) {
        let Some(account) = &mut self.account else { return };
        if let Some(at) = account.room(id) {
            account.settings.rooms.remove(at);
            account.save();
        }
    }
}
