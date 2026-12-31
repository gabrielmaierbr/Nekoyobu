//! O que já li, igual em todos os meus dispositivos. Quem guarda é o servidor. Em um que não guarda, vale o
//! que está salvo aqui.

use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use nekoyobu_hub::{Ask, Phase, Shout, State};

/// Com a conversa aberta, cada mensagem nova é uma lida: contam-se juntas.
const EVERY: Duration = Duration::from_secs(2);

#[derive(Debug, Default)]
pub struct Reads {
    /// O que já contei nesta ligação.
    told: HashMap<i64, i64>,
    at: Option<Instant>,
}

impl Reads {
    /// Junta o que o servidor sabe a `seen`, o que está salvo aqui, e devolve o que falta contar a ele.
    pub fn follow(&mut self, state: &State, seen: &mut BTreeMap<String, i64>) -> Option<Ask> {
        let Some(known) = state.reads.as_ref().filter(|_| state.phase == Phase::Open) else {
            *self = Self::default();
            return None;
        };
        for (channel, last) in known {
            let mine = seen.entry(channel.to_string()).or_default();
            *mine = (*mine).max(*last);
        }
        if self.at.is_some_and(|at| at.elapsed() < EVERY) {
            return None;
        }
        let new = seen.iter().filter_map(|(channel, last)| {
            let channel = channel.parse().ok()?;
            let there = known.get(&channel).max(self.told.get(&channel)).copied();
            // O megafone não é um canal, mas dispensar um aviso também vale em todos.
            let is_here = channel == Shout::READ || state.channel(channel).is_some();
            let is_new = there.unwrap_or(0) < *last && is_here;
            is_new.then_some((channel, *last))
        });
        let new: Vec<_> = new.collect();
        if new.is_empty() {
            return None;
        }
        self.at = Some(Instant::now());
        self.told.extend(new.iter().copied());
        Some(Ask::Read(new))
    }
}

/// Esquece o que li em canais que não existem mais. Os de voz chegam um instante depois dos outros, e um
/// trancado vem sem a conversa: sem conhecer todas, não se sabe de quem são os números que sobram, e a de
/// cada um voltaria toda como nova.
pub fn forget_gone(state: &State, seen: &mut BTreeMap<String, i64>) {
    let knows_all = !state.voices.is_empty() && state.voices.iter().all(|it| it.talk.is_some());
    if state.phase == Phase::Open && knows_all {
        let is_here = |id: i64| id == Shout::READ || state.channel(id).is_some();
        seen.retain(|id, _| id.parse().is_ok_and(is_here));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(id: i64) -> nekoyobu_hub::Channel {
        nekoyobu_hub::Channel {
            id,
            ..serde_json::from_str(r#"{"id":0,"name":"a","last":9}"#).unwrap()
        }
    }

    #[test]
    fn what_i_read_goes_both_ways_and_is_told_once() {
        let mut state =
            State { phase: Phase::Open, channels: vec![text(1), text(2)], ..State::default() };
        let mut seen =
            BTreeMap::from([("1".to_owned(), 5), ("2".to_owned(), 3), ("77".to_owned(), 8)]);
        let mut reads = Reads::default();
        assert!(reads.follow(&state, &mut seen).is_none(), "um servidor que não guarda");
        state.reads = Some(HashMap::from([(1, 2), (2, 7)]));
        let told = reads.follow(&state, &mut seen);
        assert!(matches!(told, Some(Ask::Read(all)) if all == [(1, 5)]));
        assert_eq!(seen["2"], 7, "lida em outro dispositivo");
        assert!(reads.follow(&state, &mut seen).is_none());
        reads.at = None;
        assert!(reads.follow(&state, &mut seen).is_none(), "já contada");
        // Caiu e voltou: se ele não ficou sabendo, conta de novo.
        state.phase = Phase::Lost;
        assert!(reads.follow(&state, &mut seen).is_none());
        state.phase = Phase::Open;
        assert!(reads.follow(&state, &mut seen).is_some());
    }

    #[test]
    fn a_shout_i_closed_stays_closed_everywhere() {
        let by =
            nekoyobu_hub::Named { key: nekoyobu_network::PublicKey([1; 32]), name: "Ana".into() };
        let shout = Some(Shout { id: 50, by, text: "oi".into(), until: None });
        let reads = Some(HashMap::new());
        let mut state = State { phase: Phase::Open, shout, reads, ..State::default() };
        let mut seen = BTreeMap::new();
        assert!(state.shouted(&seen).is_some());
        seen.insert("0".into(), 50);
        assert!(state.shouted(&seen).is_none());
        forget_gone(&state, &mut seen);
        let told = Reads::default().follow(&state, &mut seen);
        assert!(matches!(told, Some(Ask::Read(all)) if all == [(0, 50)]));
        // Em outro aparelho.
        let mut other = BTreeMap::new();
        state.reads = Some(HashMap::from([(0, 50)]));
        Reads::default().follow(&state, &mut other);
        assert!(state.shouted(&other).is_none());
        // O seguinte aparece de novo.
        state.shout.as_mut().unwrap().id = 51;
        assert!(state.shouted(&other).is_some());
    }

    #[test]
    fn a_talk_is_not_forgotten_before_its_voice_channel_arrives() {
        let state = State { phase: Phase::Open, channels: vec![text(1)], ..State::default() };
        let mut seen = BTreeMap::from([("1".to_owned(), 5), ("9".to_owned(), 3)]);
        forget_gone(&state, &mut seen);
        assert_eq!(seen.len(), 2);
        // Trancado por um PIN, ele chega sem a conversa.
        let voice = |talk| nekoyobu_hub::VoiceChannel {
            talk,
            ..serde_json::from_str(r#"{"id":3,"name":"voz","secret":"","pass":"","people":[]}"#)
                .unwrap()
        };
        let mut state = State { voices: vec![voice(None)], ..state };
        forget_gone(&state, &mut seen);
        assert_eq!(seen.len(), 2);
        // Aberto, sai só o que não é de ninguém.
        seen.insert("50".into(), 1);
        state.voices = vec![voice(Some(text(9)))];
        forget_gone(&state, &mut seen);
        assert!(seen.len() == 2 && seen.contains_key("9"));
    }
}
