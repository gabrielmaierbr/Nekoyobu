//! No lugar de `station.rs`, em um programa feito sem a rádio. Quem ouve a de outra pessoa continua ouvindo.

use nekoyobu_hub::Trouble;
use nekoyobu_network::PublicKey;

use super::App;
use super::air::{Air, Heard, Source};

/// A rádio de outra pessoa, no cartão ao lado dos servidores. Igual ao de `station.rs`.
#[derive(Clone, Copy)]
pub struct Card<'a> {
    pub title: &'a str,
    pub face: Option<&'a iced::widget::image::Handle>,
    pub is_paused: bool,
    pub is_mine: bool,
    pub skips: bool,
}

pub struct Station;

pub struct Read;

impl Station {
    #[allow(clippy::unused_self)]
    pub const fn is_shared(&self) -> bool {
        false
    }
}

#[allow(clippy::unused_self)]
impl App {
    pub(super) fn follow_radio(&mut self) {
        self.radio_inbox.clear();
        self.radio_lines.clear();
        (self.station, self.radio_read) = (None, None);
    }

    pub(super) const fn radio_air(&self) -> Option<&Air> {
        None
    }

    pub(super) const fn is_my_radio(&self, _voice: i64) -> bool {
        false
    }

    pub(super) const fn radio_lent(&mut self, _voice: i64, _why: Option<Trouble>) {}

    pub(super) const fn radio_skipped(&mut self, _voice: i64, _who: PublicKey) {}

    pub(super) const fn radio_skip(&mut self, _who: PublicKey) {}

    pub(super) const fn skip_my_radio(&mut self) {}

    pub(super) const fn stop_my_radio(&mut self) {}

    pub(super) const fn pause_my_radio(&mut self) {}

    pub(super) const fn back_my_radio(&self) {}

    pub(super) fn radio_card(&self) -> Option<Card<'_>> {
        let Heard { music, source, .. } = self.playing_here()?;
        if music.is_paused() {
            return None;
        }
        let face = match source {
            Source::Hub(..) => self.portraits.of_member(music.by),
            Source::Mine | Source::Peer(_) => None,
        };
        let (is_paused, is_mine) = (false, false);
        Some(Card { title: &music.title, face, is_paused, is_mine, skips: music.skips })
    }
}
