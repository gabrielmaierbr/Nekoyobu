//! Quem dos meus amigos está em um servidor de grupo comigo: por ele nos achamos, sem gastar o ponto de
//! encontro. E o aviso de que a cota do dia dele acabou.

use std::collections::{HashMap, HashSet};

use nekoyobu_hub::{Ask, Phase};
use nekoyobu_network::{Bypass, Lent, Path, PublicKey, code, hex, unhex};

use super::alerts::Topic;
use super::hubs::Live as Hub;
use super::{App, now};

/// A cota volta à meia-noite de Londres. A hora daqui, para dizer à pessoa.
pub fn back_at() -> String {
    const DAY: u64 = 24 * 3600;
    let next = (now() / DAY + 1) * DAY;
    nekoyobu_window::local_moment(next)
        .map_or_else(String::new, |it| format!("{:02}:{:02}", it.hour, it.minute))
}

fn is_open(hub: &Hub) -> bool {
    hub.state.phase == Phase::Open && hub.state.my_letters.is_some()
}

impl App {
    pub(super) fn follow_reach(&mut self) {
        let Some(desk) = &self.circle.desk else { return };
        let members = self.hubs.lives.iter().filter(|hub| is_open(hub));
        let members = members.flat_map(|hub| &hub.state.members).filter(|it| it.whispers);
        let here: HashSet<_> = members.map(|member| member.key).collect();
        let expects = self.hubs.lives.iter().any(|hub| hub.state.phase == Phase::Connecting);
        let reach = (here, expects);
        if self.reach != reach {
            desk.set_reach(reach.0.clone(), expects);
            self.reach = reach;
        }
        let ways = self.ways();
        if self.ways != ways {
            if let Some(desk) = &self.circle.desk {
                desk.set_ways(ways.clone());
            }
            self.ways = ways;
        }
        let bridge = self.bridges().map(|(server, _)| server).min();
        if self.bridge.as_ref() != Some(&bridge) {
            if let Some(desk) = &self.circle.desk {
                desk.set_bridge(bridge.clone());
            }
            self.bridge = Some(bridge);
        }
    }

    /// Os servidores em que estou com cada amigo, e que podem levar a nossa conversa.
    fn ways(&self) -> HashMap<PublicKey, Vec<Bypass>> {
        let mut all: HashMap<_, Vec<_>> = HashMap::new();
        for (index, hub) in self.hubs.lives.iter().enumerate().filter(|(_, it)| it.state.paths()) {
            let saved = self.settings.servers.get(index).filter(|it| !it.key.is_empty());
            let Some((saved, address)) = saved.zip(self.far_place(index)) else { continue };
            let way = Bypass { server: saved.key.clone(), address };
            for member in hub.state.members.iter().filter(|it| !it.bot) {
                if self.circle.lives.contains_key(&member.key) {
                    all.entry(member.key).or_default().push(way.clone());
                }
            }
        }
        all
    }

    /// A pessoa deste ID está em um servidor comigo, que pode levar a nossa conversa.
    pub(super) fn has_bypass(&self, id: &str) -> bool {
        let hubs = self.hubs.lives.iter().enumerate();
        let mut hubs =
            hubs.filter(|(index, it)| it.state.paths() && self.far_place(*index).is_some());
        hubs.any(|(_, hub)| hub.state.members.iter().any(|it| !it.bot && code(it.key) == id))
    }

    /// A sala em que vou chamar este amigo. Se a conversa com ele passa por um servidor, ela também.
    pub(super) fn friend_lent(&self, key: PublicKey) -> Option<Lent> {
        let person = self.circle.lives.get(&key)?.snapshot.people.first()?;
        if person.path != Some(Path::Relayed) {
            return None;
        }
        let way = self.ways().remove(&key)?.into_iter().next()?;
        let seed = nekoyobu_hub::Key::random_seed().ok()?;
        let lent = Lent { server: way.address, pass: *seed.first_chunk()? };
        self.cross(&lent);
        Some(lent)
    }

    /// Os servidores longe de casa que podem ligar os meus dispositivos entre si.
    fn bridges(&self) -> impl Iterator<Item = (String, &Hub)> {
        let open = self.hubs.lives.iter().enumerate().filter(|(_, hub)| hub.state.bridges());
        open.filter_map(|(index, hub)| Some((self.far_place(index)?, hub)))
    }

    /// Este computador vai se ligar a outro dispositivo meu por este servidor, que precisa conhecer a senha.
    pub(super) fn cross(&self, lent: &Lent) {
        if let Some((_, hub)) = self.bridges().find(|(server, _)| *server == lent.server) {
            hub.ask(hub.state.bridge(&lent.pass));
        }
    }

    /// Manda um recado fechado por um servidor em que os dois estão.
    pub(super) fn whisper(&self, to: PublicKey, data: &[u8]) {
        let mut hubs = self.hubs.lives.iter().filter(|hub| is_open(hub));
        let hub = hubs
            .find(|hub| hub.state.members.iter().any(|member| member.key == to && member.whispers));
        if let Some(hub) = hub {
            hub.ask(Ask::Whisper { to, data: hex(data) });
        }
    }

    pub(super) fn heard_whisper(&self, from: PublicKey, data: &str) {
        if let Some((desk, data)) = self.circle.desk.as_ref().zip(unhex(data)) {
            desk.carried(from, data);
        }
    }

    pub(super) fn meeting_is_full(&mut self, on: bool) {
        if on {
            let words = (self.t().room.reach_meeting_full)(&back_at());
            self.news = Topic::Trouble.tell(words);
        }
    }
}
