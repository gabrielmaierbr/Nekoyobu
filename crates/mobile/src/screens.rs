//! As telas e câmeras dos outros: os quadros chegam pela rede, e quem os abre é o celular, direto na parte da
//! tela que o Kotlin separou. Só se abre o que está à vista. E a minha câmera, no sentido contrário.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nekoyobu_audio::Volume;
use nekoyobu_network::{Codec, Feed, MediaSender, PeerId, Picture};

use crate::paint::{Decoder, Window};

/// Sem a primeira imagem por este tempo, pede outra vez.
const ASK_AGAIN: Duration = Duration::from_millis(1500);
/// Com quadros chegando em AV1 e nenhum completo por este tempo, pede em H.264, como no computador.
const BLIND: Duration = Duration::from_secs(4);
/// Intervalo mínimo entre pedidos de imagem completa.
const REPAIR_EVERY: Duration = Duration::from_millis(300);
/// Fila maior que isto quer dizer que o celular não acompanha.
const MOST_WAITING: usize = 30;
/// Enquanto o celular ainda abre a última imagem, de quanto em quanto tempo ver se ela já saiu.
const PEEK: Duration = Duration::from_millis(4);
/// E por quanto tempo: depois disto, ele a segura até a próxima chegar.
const HELD: Duration = Duration::from_millis(500);
/// Chegam imagens completas, e por este tempo nenhuma aparece: o aparelho não as abre.
const DARK: Duration = Duration::from_secs(4);

type Id = (Feed, PeerId);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
struct Watched {
    size: (u32, u32),
    painter: Option<Painter>,
    /// Desde quando espera a primeira imagem, ou o último pedido dela.
    since: Option<Instant>,
    /// Desde quando só chegam pedaços em AV1.
    blind: Option<Instant>,
    has_whole: bool,
}

#[derive(Default)]
struct Inside {
    all: HashMap<Id, Watched>,
    /// Onde desenhar cada uma. A tela pode separar o lugar antes de o primeiro quadro chegar.
    windows: HashMap<Id, Window>,
    volumes: HashMap<PeerId, Volume>,
    media: Option<Arc<MediaSender>>,
}

/// Clonar compartilha as mesmas telas.
#[derive(Clone, Default)]
pub struct Screens(Arc<Mutex<Inside>>);

impl Screens {
    /// Outra chamada: os números das pessoas começam de novo.
    pub fn connect(&self, media: MediaSender) {
        let old = {
            let mut inside = lock(&self.0);
            let old = std::mem::take(&mut inside.all);
            inside.volumes.clear();
            inside.media = Some(Arc::new(media));
            old
        };
        drop(old);
    }

    pub fn disconnect(&self) {
        let old = {
            let mut inside = lock(&self.0);
            inside.media = None;
            std::mem::take(&mut inside.all)
        };
        drop(old);
    }

    /// Começa ou para de receber. Parada, não gasta nada.
    pub fn set_active(&self, id: Id, size: Option<(u32, u32)>) {
        let old = {
            let mut inside = lock(&self.0);
            let Some(size) = size else {
                let old = inside.all.remove(&id);
                drop(inside);
                return drop(old);
            };
            let window = inside.windows.get(&id).cloned();
            let media = inside.media.clone();
            let watched = inside.all.entry(id).or_default();
            if watched.size == size {
                return;
            }
            watched.size = size;
            watched.since.get_or_insert_with(Instant::now);
            let new = window.map(|window| Painter::start(id, size, window, media));
            std::mem::replace(&mut watched.painter, new)
        };
        drop(old);
    }

    /// Onde esta imagem aparece. Com `on` falso, saiu da vista, e o lugar vai deixar de existir quando isto
    /// voltar. Outro pode ter tomado a vez dele antes.
    pub fn set_window(&self, id: Id, window: Window, on: bool) {
        let old = {
            let mut inside = lock(&self.0);
            let media = inside.media.clone();
            if on {
                inside.windows.insert(id, window.clone());
            } else if inside.windows.get(&id) == Some(&window) {
                inside.windows.remove(&id);
            } else {
                return;
            }
            let Some(watched) = inside.all.get_mut(&id) else { return };
            let new = on.then(|| Painter::start(id, watched.size, window, media));
            std::mem::replace(&mut watched.painter, new)
        };
        drop(old);
    }

    /// Volume do som da tela desta pessoa.
    pub fn volume(&self, person: PeerId) -> Volume {
        lock(&self.0).volumes.entry(person).or_default().clone()
    }

    pub fn show(&self, id: Id, picture: Picture) {
        let mut inside = lock(&self.0);
        let Some(watched) = inside.all.get_mut(&id) else { return };
        watched.since = None;
        watched.has_whole |= picture.is_keyframe;
        if watched.has_whole || picture.codec != Codec::Av1 {
            watched.blind = None;
        } else {
            watched.blind.get_or_insert_with(Instant::now);
        }
        // Sem lugar na tela ela se perde, e quem começar a desenhar pede uma completa.
        if let Some(painter) = &watched.painter {
            painter.send(picture);
        }
    }

    /// Chega vídeo que este celular não consegue abrir.
    pub fn is_blind(&self) -> bool {
        lock(&self.0).all.values().any(|it| it.blind.is_some_and(|at| at.elapsed() > BLIND))
    }

    /// Ela chega e não aparece.
    pub fn is_dark(&self, id: Id) -> bool {
        let inside = lock(&self.0);
        let painter = inside.all.get(&id).and_then(|it| it.painter.as_ref());
        painter.is_some_and(|it| it.dark.load(Ordering::Relaxed))
    }

    /// As que ainda não mandaram nada depois de um tempo. O pedido pode ter se perdido.
    pub fn overdue(&self) -> Vec<Id> {
        let mut inside = lock(&self.0);
        let late = inside.all.iter_mut().filter_map(|(id, watched)| {
            let since = watched.since.filter(|since| since.elapsed() > ASK_AGAIN)?;
            watched.since = Some(since + since.elapsed());
            Some(*id)
        });
        late.collect()
    }

    /// Um quadro da minha câmera, já em H.264.
    pub fn send(&self, data: &[u8]) {
        let media = lock(&self.0).media.clone();
        if let Some(media) = media {
            media.picture(Feed::Camera, nekoyobu_clock::now(), Codec::H264, data.into());
        }
    }
}

/// Abre os quadros de uma tela em uma thread. Descartar espera ela largar o lugar em que desenhava.
struct Painter {
    sender: Option<Sender<Picture>>,
    thread: Option<JoinHandle<()>>,
    /// Ver [`DARK`].
    dark: Arc<AtomicBool>,
}

impl Painter {
    fn start(id: Id, size: (u32, u32), window: Window, media: Option<Arc<MediaSender>>) -> Self {
        let (sender, pictures) = channel();
        let ask = move || {
            if let Some(media) = &media {
                media.ask_keyframe(id.0, id.1);
            }
        };
        let dark = Arc::new(AtomicBool::new(false));
        let told = dark.clone();
        let thread = std::thread::spawn(move || {
            Brush { dark: told, ..Brush::new(size, window, ask) }.run(&pictures);
        });
        Self { sender: Some(sender), thread: Some(thread), dark }
    }

    fn send(&self, picture: Picture) {
        if let Some(sender) = &self.sender {
            let _ = sender.send(picture);
        }
    }
}

impl Drop for Painter {
    fn drop(&mut self) {
        self.sender = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Brush<A> {
    size: (u32, u32),
    window: Window,
    ask: A,
    decoder: Option<(Codec, Decoder)>,
    /// Falta uma imagem completa para voltar a mostrar.
    is_lost: bool,
    asked: Option<Instant>,
    /// O último quadro que entrou, enquanto pode haver algum por sair.
    fed: Option<Instant>,
    /// Desde que imagem completa nada aparece.
    hungry: Option<Instant>,
    dark: Arc<AtomicBool>,
}

impl<A: Fn()> Brush<A> {
    fn new(size: (u32, u32), window: Window, ask: A) -> Self {
        Self {
            size,
            window,
            ask,
            decoder: None,
            is_lost: true,
            asked: None,
            fed: None,
            hungry: None,
            dark: Arc::default(),
        }
    }

    fn run(mut self, pictures: &Receiver<Picture>) {
        self.repair();
        loop {
            let is_waiting = self.fed.is_some_and(|at| at.elapsed() < HELD);
            let first = if is_waiting {
                match pictures.recv_timeout(PEEK) {
                    Ok(picture) => Some(picture),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match pictures.recv() {
                    Ok(picture) => Some(picture),
                    Err(_) => return,
                }
            };
            let Some(first) = first else {
                self.look();
                continue;
            };
            let mut all = vec![first];
            all.extend(pictures.try_iter());
            // Atrasado demais: recomeça da imagem completa mais nova, ou pede uma.
            let start = if all.len() > MOST_WAITING {
                self.is_lost = true;
                all.iter().rposition(|it| it.is_keyframe).unwrap_or(all.len() - 1)
            } else {
                0
            };
            all.drain(start..).for_each(|picture| self.paint(&picture));
        }
    }

    /// Põe na tela o que o celular acabou de abrir.
    fn look(&mut self) {
        let is_well = self.decoder.as_mut().is_none_or(|(_, decoder)| decoder.look());
        if !is_well {
            (self.decoder, self.is_lost) = (None, true);
            self.repair();
        }
        self.follow_dark();
    }

    /// Algo apareceu, ou já faz tempo demais que devia.
    fn follow_dark(&mut self) {
        if self.decoder.as_mut().is_some_and(|(_, decoder)| decoder.has_shown()) {
            self.hungry = None;
            self.dark.store(false, Ordering::Relaxed);
        } else if self.hungry.is_some_and(|at| at.elapsed() > DARK) {
            self.hungry = None;
            self.dark.store(true, Ordering::Relaxed);
        }
    }

    fn paint(&mut self, picture: &Picture) {
        self.is_lost = !picture.is_keyframe && (self.is_lost || !picture.contiguous);
        if picture.is_keyframe {
            self.hungry.get_or_insert_with(Instant::now);
        }
        if !self.is_lost {
            if self.decoder.as_ref().is_none_or(|(codec, _)| *codec != picture.codec) {
                self.decoder = None;
                let decoder = Decoder::open(picture.codec, self.size, &self.window);
                self.decoder = decoder.map(|decoder| (picture.codec, decoder));
            }
            let is_well = self.decoder.as_mut().is_some_and(|(_, decoder)| decoder.feed(picture));
            self.fed = Some(Instant::now());
            if !is_well {
                (self.decoder, self.is_lost) = (None, true);
            }
        }
        if self.is_lost {
            self.repair();
        }
        self.follow_dark();
    }

    fn repair(&mut self) {
        if self.asked.is_none_or(|at| at.elapsed() > REPAIR_EVERY) {
            self.asked = Some(Instant::now());
            (self.ask)();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicU32;

    use super::*;

    fn picture(is_keyframe: bool, contiguous: bool) -> Picture {
        let data = Arc::from([0, 0, 1, 0x67].as_slice());
        Picture { codec: Codec::H264, data, is_keyframe, contiguous, captured_at: 0 }
    }

    /// Só abre a partir de uma imagem completa, e pede outra quando algo se perde.
    #[test]
    fn a_broken_picture_waits_for_a_whole_one() {
        let (window, asked) = (Window::default(), Arc::new(AtomicU32::new(0)));
        let count = asked.clone();
        let ask = move || _ = count.fetch_add(1, Ordering::Relaxed);
        let mut brush = Brush::new((640, 360), window.clone(), ask);
        let shown = || window.shown();
        brush.paint(&picture(false, true));
        assert_eq!((shown(), asked.load(Ordering::Relaxed)), (0, 1));
        brush.paint(&picture(true, true));
        brush.paint(&picture(false, true));
        assert_eq!(shown(), 2);
        brush.paint(&picture(false, false));
        brush.paint(&picture(false, true));
        assert_eq!(shown(), 2);
        brush.paint(&picture(true, false));
        assert_eq!(shown(), 3);
    }

    /// Chegam imagens completas e o aparelho não mostra nenhuma: quem assiste precisa pedir menos.
    #[test]
    fn a_picture_that_never_shows_is_told() {
        let window = Window::default();
        let mut brush = Brush::new((3840, 2160), window.clone(), || ());
        let is_dark = |brush: &Brush<_>| brush.dark.load(Ordering::Relaxed);
        brush.paint(&picture(true, true));
        assert!(brush.hungry.is_none() && !is_dark(&brush));
        window.close_eyes();
        brush.paint(&picture(true, true));
        brush.hungry = Instant::now().checked_sub(DARK);
        brush.paint(&picture(false, true));
        assert!(is_dark(&brush));
        // Sem nenhuma completa, falta só ela chegar.
        brush.dark.store(false, Ordering::Relaxed);
        brush.paint(&picture(false, true));
        assert!(brush.hungry.is_none() && !is_dark(&brush));
    }

    /// O lugar na tela pode chegar antes ou depois de alguém começar a transmitir, e sair a qualquer hora.
    #[test]
    fn what_is_out_of_sight_is_not_opened() {
        let (screens, id) = (Screens::default(), (Feed::Screen, PeerId(3)));
        let until = |window: &Window, count| {
            let start = Instant::now();
            while window.shown() < count {
                assert!(start.elapsed() < Duration::from_secs(5));
                std::thread::sleep(Duration::from_millis(2));
            }
        };
        let window = Window::default();
        screens.set_window(id, window.clone(), true);
        screens.show(id, picture(true, true));
        screens.set_active(id, Some((640, 360)));
        screens.show(id, picture(true, true));
        until(&window, 1);
        screens.set_window(id, window.clone(), false);
        screens.show(id, picture(true, true));
        assert_eq!(window.shown(), 1);
        let other = Window::default();
        screens.set_window(id, other.clone(), true);
        // A de antes, que só agora sai, não leva a nova junto.
        screens.set_window(id, window.clone(), false);
        screens.show(id, picture(true, true));
        until(&other, 1);
        screens.set_active(id, None);
        screens.show(id, picture(true, true));
        assert_eq!((window.shown(), other.shown()), (1, 1));
    }
}
