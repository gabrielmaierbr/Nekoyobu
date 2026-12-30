//! Quem está na chamada, por cima do jogo, ou de qualquer programa para quem quer. Todos ficam à vista,
//! apagados, e acendem ao falar. Para quem prefere só quem fala, a janela some no resto do tempo, e o jogo
//! desenha direto no monitor, como se ela não existisse.

use std::time::{Duration, Instant};

use iced::{Element, Size, Task, window};
use nekoyobu_network::PeerId;
use nekoyobu_video::SourceId;
use nekoyobu_window::Corner;

use super::{App, Message, Stage};
use crate::bootstrap::overlay_settings;
use crate::ui::overlay::{self, MOST, MOST_TALKING};
use crate::ui::stage::is_talking;

/// Uma pausa entre duas palavras não faz ninguém piscar.
const LINGER: Duration = Duration::from_millis(900);

#[derive(Debug, Clone, Copy)]
pub enum OverlayMessage {
    /// A janela abriu, com este identificador do sistema.
    Ready(window::Id, u64),
    Enable(bool),
    /// Também sem jogo nenhum.
    Always(bool),
    /// Todos à vista, ou só quem fala.
    Everyone(bool),
    Corner(Corner),
    /// Em porcentagem.
    Opacity(u8),
}

#[derive(Debug, Default)]
pub struct Overlay {
    pub window: Option<window::Id>,
    handle: Option<u64>,
    /// Quem falou há pouco, na ordem em que começou. `None` sou eu.
    talked: Vec<(Option<PeerId>, Instant)>,
    size: Option<Size>,
    is_shown: bool,
}

impl Overlay {
    /// Quem continua falando fica no mesmo lugar, e quem parou sai depois de um instante.
    fn hear(&mut self, speaking: &[Option<PeerId>], now: Instant) {
        for id in speaking {
            match self.talked.iter_mut().find(|(other, _)| other == id) {
                Some((_, at)) => *at = now,
                None => self.talked.push((*id, now)),
            }
        }
        self.talked.retain(|(_, at)| now.duration_since(*at) < LINGER);
    }

    fn hide(&mut self) {
        if std::mem::take(&mut self.is_shown)
            && let Some(handle) = self.handle
        {
            nekoyobu_window::vanish(handle, crate::ui::motion::is_on());
        }
    }

    /// Acaba junto com a chamada, ou com o jogo se for só para ele.
    pub fn close(&mut self) -> Task<Message> {
        let window = self.window;
        *self = Self::default();
        window.map_or_else(Task::none, window::close)
    }
}

impl App {
    /// Há uma chamada, e a pessoa quer ver quem fala.
    pub(super) fn wants_overlay(&self) -> bool {
        self.settings.interface.overlay && matches!(self.stage, Stage::Call(_))
    }

    pub(super) fn follow_overlay(&mut self) -> Task<Message> {
        let game = self.open_game().and_then(|game| match game.source.id {
            SourceId::Window(window) => Some(window),
            _ => None,
        });
        let is_always = self.settings.interface.overlay_always;
        if !self.wants_overlay() || (game.is_none() && !is_always) {
            return self.overlay.close();
        }
        let Some(id) = self.overlay.window else {
            let (id, opening) = window::open(overlay_settings(overlay::size(1)));
            self.overlay.window = Some(id);
            return opening
                .then(window::raw_id::<Message>)
                .map(move |handle| Message::Overlay(OverlayMessage::Ready(id, handle)));
        };
        let speaking = self.talkers();
        self.overlay.hear(&speaking, Instant::now());
        let place = || {
            let front = game.and_then(nekoyobu_window::in_front);
            front.or_else(|| is_always.then(|| nekoyobu_window::desktop(self.shown_monitor()))?)
        };
        let count = self.in_overlay().len();
        let place = (count > 0).then(place).flatten();
        let (Some(place), Some(handle)) = (place, self.overlay.handle) else {
            self.overlay.hide();
            return Task::none();
        };
        let size = overlay::size(count);
        if self.overlay.size != Some(size) {
            // Aparece na volta seguinte, já do tamanho certo e no lugar certo.
            self.overlay.size = Some(size);
            return window::resize(id, size);
        }
        let interface = &self.settings.interface;
        let corner = Corner::from_code(&interface.overlay_corner);
        let is_smooth = crate::ui::motion::is_on();
        nekoyobu_window::hover(handle, place, corner, interface.overlay_opacity, is_smooth);
        self.overlay.is_shown = true;
        Task::none()
    }

    /// O monitor que compartilho: é para ele que estou olhando em uma apresentação.
    fn shown_monitor(&self) -> Option<[i32; 4]> {
        let Stage::Call(call) = &self.stage else { return None };
        nekoyobu_video::place_of(call.sharing()?.choice.source.id)
    }

    /// Quem fala neste instante, eu também. Quem silenciei não aparece.
    fn talkers(&self) -> Vec<Option<PeerId>> {
        let Stage::Call(call) = &self.stage else { return Vec::new() };
        let heard = self.heard();
        let people = call.snapshot.people.iter();
        let people = people.filter(|it| is_talking(it, heard.speaking));
        let people = people.filter(|it| !heard.silenced.contains(&it.id)).map(|it| Some(it.id));
        call.am_speaking().then_some(None).into_iter().chain(people).collect()
    }

    /// Quem aparece, e se está aceso.
    fn in_overlay(&self) -> Vec<(Option<PeerId>, bool)> {
        let Stage::Call(call) = &self.stage else { return Vec::new() };
        let talked = self.overlay.talked.iter().map(|(id, _)| *id);
        if !self.settings.interface.overlay_everyone {
            return talked.take(MOST_TALKING).map(|id| (id, true)).collect();
        }
        let talked: Vec<_> = talked.collect();
        let people = call.snapshot.people.iter().filter(|it| it.connected).map(|it| Some(it.id));
        let all = std::iter::once(None).chain(people);
        let mut all: Vec<_> = all.map(|id| (id, talked.contains(&id))).collect();
        // Sem lugar para todos, saem os últimos calados: quem fala sempre aparece.
        while all.len() > MOST {
            let quiet = all.iter().rposition(|(_, is_lit)| !is_lit);
            all.remove(quiet.unwrap_or(all.len() - 1));
        }
        all
    }

    pub(super) fn overlay_view(&self) -> Element<'_, Message> {
        let Stage::Call(call) = &self.stage else { return iced::widget::space().into() };
        let people = self.in_overlay().into_iter().filter_map(|(id, is_lit)| {
            let Some(id) = id else {
                return Some((0, None, self.settings.interface.nickname.as_str(), is_lit));
            };
            let mut all = call.snapshot.people.iter().enumerate();
            let (index, person) = all.find(|(_, person)| person.id == id)?;
            Some((index + 1, Some(id), person.name.as_str(), is_lit))
        });
        overlay::view(people.collect(), &self.portraits)
    }

    pub(super) fn change_overlay(&mut self, message: OverlayMessage) {
        let interface = &mut self.settings.interface;
        match message {
            OverlayMessage::Ready(id, handle) => {
                if self.overlay.window == Some(id) {
                    self.overlay.handle = Some(handle);
                    // Quem recebe o meu monitor inteiro não precisa dela.
                    nekoyobu_window::hide_from_capture(handle);
                }
                return;
            }
            OverlayMessage::Enable(on) => interface.overlay = on,
            OverlayMessage::Always(on) => interface.overlay_always = on,
            OverlayMessage::Everyone(on) => interface.overlay_everyone = on,
            OverlayMessage::Corner(corner) => {
                corner.code().clone_into(&mut interface.overlay_corner)
            }
            OverlayMessage::Opacity(opacity) => interface.overlay_opacity = opacity.clamp(30, 100),
        }
        self.persist();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, until};
    use super::*;

    /// Só existe com a opção ligada, em uma chamada e com um jogo aberto.
    #[test]
    fn it_comes_and_goes_with_the_call_and_the_game() {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let _ = ana.update(Message::PrepareRoom);
        let _ = ana.update(Message::Enter);
        until([&mut ana, &mut leo], "sala", |ana, _| matches!(ana.stage, Stage::Call(_)));
        let shows = |ana: &mut App| {
            drop(ana.follow_overlay());
            ana.overlay.window.is_some()
        };
        assert!(!ana.settings.interface.overlay, "começa desligado");
        ana.moods_play_for_test("Counter-Strike 2", 60);
        assert!(!shows(&mut ana));
        let _ = ana.update(Message::Overlay(OverlayMessage::Enable(true)));
        assert!(shows(&mut ana));
        // O jogo fechou.
        let _ = ana.update(Message::Game(super::super::GameMessage::Found(None)));
        assert!(!shows(&mut ana));
        ana.moods_play_for_test("Counter-Strike 2", 60);
        assert!(shows(&mut ana));
        // Quem quer sempre a tem sem jogo nenhum.
        let _ = ana.update(Message::Game(super::super::GameMessage::Found(None)));
        let _ = ana.update(Message::Overlay(OverlayMessage::Always(true)));
        assert!(shows(&mut ana));
        let id = ana.overlay.window.unwrap();
        let _ = ana.update(Message::Overlay(OverlayMessage::Ready(id, 1)));
        // Todos à vista, apagados. Quem fala acende. Com a opção desligada, só quem fala.
        assert_eq!(ana.in_overlay(), [(None, false)]);
        ana.overlay.hear(&[None], Instant::now());
        assert_eq!(ana.in_overlay(), [(None, true)]);
        let person = |id: u16| nekoyobu_core::trial::person(PeerId(id.into()), "Leo");
        let Stage::Call(call) = &mut ana.stage else { panic!() };
        call.snapshot.people = (1..=14).map(person).collect();
        ana.overlay.hear(&[Some(PeerId(14))], Instant::now());
        let shown = ana.in_overlay();
        assert_eq!(shown.len(), MOST);
        assert_eq!(
            (shown[1], shown[MOST - 1]),
            ((Some(PeerId(1)), false), (Some(PeerId(14)), true))
        );
        let _ = ana.update(Message::Overlay(OverlayMessage::Everyone(false)));
        assert_eq!(ana.in_overlay(), [(None, true), (Some(PeerId(14)), true)]);
        drop(ana.overlay_view());
        // Um valor estranho no arquivo não a deixa invisível.
        let _ = ana.update(Message::Overlay(OverlayMessage::Opacity(5)));
        assert_eq!(ana.settings.interface.overlay_opacity, 30);
        let _ = ana.handle(Message::Leave);
        assert!(ana.overlay.window.is_none() && !ana.wants_overlay());
    }

    #[test]
    fn who_talks_stays_in_place_and_leaves_after_a_pause() {
        let (mut overlay, start) = (Overlay::default(), Instant::now());
        let (ana, leo) = (Some(PeerId(1)), Some(PeerId(2)));
        let who = |overlay: &Overlay| -> Vec<_> { overlay.talked.iter().map(|it| it.0).collect() };
        let at = |millis| start + Duration::from_millis(millis);
        overlay.hear(&[leo], at(0));
        overlay.hear(&[ana, None], at(100));
        assert_eq!(who(&overlay), [leo, ana, None]);
        // Leo respira, e continua no lugar dele.
        overlay.hear(&[ana], at(600));
        assert_eq!(who(&overlay), [leo, ana, None]);
        overlay.hear(&[leo], at(800));
        assert_eq!(who(&overlay), [leo, ana, None]);
        overlay.hear(&[leo], at(1200));
        assert_eq!(who(&overlay), [leo, ana], "eu parei de falar");
        overlay.hear(&[], at(2200));
        assert!(who(&overlay).is_empty());
    }
}
