//! Quem dos meus amigos está em um servidor de grupo comigo: por ele nos achamos, sem gastar o ponto de
//! encontro. E o aviso de que a cota do dia dele acabou.

use std::collections::HashSet;

use nekoyobu_hub::{Ask, Phase};
use nekoyobu_network::{Lent, PublicKey, hex, unhex};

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
        let bridge = self.bridges().map(|(server, _)| server).min();
        if self.bridge.as_ref() != Some(&bridge) {
            if let Some(desk) = &self.circle.desk {
                desk.set_bridge(bridge.clone());
            }
            self.bridge = Some(bridge);
        }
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
