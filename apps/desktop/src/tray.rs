//! O ícone ao lado do relógio, e uma cópia só do programa aberta.

#[cfg(windows)]
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use nekoyobu_i18n::Texts;
use nekoyobu_network::Look;
use nekoyobu_session::MuteState;
use nekoyobu_storage::place;
use nekoyobu_window::{Instance, Tray, TrayEvent, TrayMenu, only};
#[cfg(windows)]
use nekoyobu_window::{clear_toasts, show_toast};
use tokio::sync::Notify;

static EVENTS: Mutex<Vec<TrayEvent>> = Mutex::new(Vec::new());
static ARRIVED: Notify = Notify::const_new();
/// Enquanto existir, abrir de novo só traz esta janela.
static HELD: Mutex<Option<Instance>> = Mutex::new(None);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn send(event: TrayEvent) {
    lock(&EVENTS).push(event);
    ARRIVED.notify_one();
}

/// O que a pessoa pediu fora da janela.
pub async fn next() -> TrayEvent {
    loop {
        let first = {
            let mut events = lock(&EVENTS);
            (!events.is_empty()).then(|| events.remove(0))
        };
        match first {
            Some(event) => return event,
            None => ARRIVED.notified().await,
        }
    }
}

/// Um aviso do sistema, fora da janela, com a foto de alguém. No Windows, a animada se mexe. Se ele não souber mostrar
/// este, vai o antigo, que sai do ícone, com a parada. Clicar manda [`TrayEvent::Notice`] com `number`.
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn notify(
    tray: Option<&Tray>,
    (title, text): (String, String),
    face: Option<Look>,
    number: u64,
) {
    #[cfg(windows)]
    {
        let speaker = tray.map(Tray::speaker);
        // Abrir os quadros leva um instante, e a janela não espera.
        std::thread::spawn(move || {
            let photo = face.as_ref().and_then(|it| crate::portraits::badge(it.still.as_ref()?));
            let old = {
                let (words, photo) = ((title.clone(), text.clone()), photo.clone());
                move || {
                    if let Some(speaker) = &speaker {
                        speaker.notify_message(&words.0, &words.1, photo.clone());
                    }
                }
            };
            let folder = notices();
            let moving = face.and_then(|it| crate::portraits::moving_badge(&it.motion?));
            let picture = moving.map(|it| (it, "gif")).or_else(|| Some((photo?, "png")));
            let picture = picture.and_then(|(file, kind)| kept(&folder, &file, kind));
            let words = (title.as_str(), text.as_str());
            let at = (number, folder.as_path());
            let shown = show_toast(words, picture.as_deref(), at, send, old.clone());
            if shown.is_err() {
                old();
            }
        });
    }
    #[cfg(not(windows))]
    {
        let photo = face.and_then(|it| crate::portraits::badge(&it.still?));
        nekoyobu_window::notify_system(&title, &text, photo, send);
    }
}

/// Onde ficam as fotos dos avisos: o Windows só as lê de um arquivo, e depois.
#[cfg(windows)]
fn notices() -> PathBuf {
    std::env::temp_dir().join("Nekoyobu-avisos")
}

/// A mesma foto é sempre o mesmo arquivo.
#[cfg(windows)]
fn kept(folder: &Path, file: &[u8], kind: &str) -> Option<PathBuf> {
    let path = folder.join(format!("{}.{kind}", nekoyobu_hub::sha256(file)));
    if !path.exists() {
        std::fs::create_dir_all(folder).ok()?;
        std::fs::write(&path, file).ok()?;
    }
    Some(path)
}

/// Ao abrir e ao fechar: os avisos que ficaram já não levam a lugar nenhum, e as fotos deles não fazem falta.
#[cfg(windows)]
pub fn forget_notices() {
    clear_toasts();
    let _ = std::fs::remove_dir_all(notices());
}

#[cfg(all(test, windows))]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    /// O aviso de verdade, com a foto que se mexe: `NEKO_ESPERA` diz por quantos segundos esperar um clique nele.
    #[test]
    #[ignore = "aparece na tela"]
    fn a_real_notice_moves_and_is_clicked() {
        let picture = |color: [u8; 3]| {
            let mut file = std::io::Cursor::new(Vec::new());
            let picture = image::RgbImage::from_pixel(160, 160, image::Rgb(color));
            picture.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
            file.into_inner()
        };
        let pace = Duration::from_millis(400);
        let frames = [(picture([255, 0, 0]), pace), (picture([0, 255, 0]), pace)];
        let motion = crate::portraits::write_frames(&frames).unwrap();
        let look = Look { still: Some(frames[0].0.clone().into()), motion: Some(motion.into()) };
        let wait = std::env::var("NEKO_ESPERA").ok().and_then(|it| it.parse().ok()).unwrap_or(6);
        notify(
            None,
            ("Leo <Prova>".into(), "a foto se mexe & clicar leva à conversa".into()),
            Some(look),
            7,
        );
        let start = Instant::now();
        let mut clicked = None;
        while clicked.is_none() && start.elapsed() < Duration::from_secs(wait) {
            std::thread::sleep(Duration::from_millis(50));
            clicked = lock(&EVENTS).pop();
        }
        println!("clique: {clicked:?}");
        forget_notices();
        assert!(clicked.is_none_or(|it| it == TrayEvent::Notice(7)));
    }
}

pub fn open(t: &Texts) -> Option<Tray> {
    Tray::open(menu(t, None, false, false), send)
}

/// O que o ícone oferece. `mute` só existe em uma chamada, e `has_profile`, com um perfil aberto. Dele só
/// se sai fora de uma chamada, como em Preferências.
///
/// No Windows quem o desenha é o programa. Ver [`crate::ui::tray`].
pub fn menu(t: &Texts, mute: Option<MuteState>, is_sharing: bool, has_profile: bool) -> TrayMenu {
    let t = &t.tray;
    let mut all = vec![(t.open, TrayEvent::Open)];
    if let Some(mute) = mute {
        let mic = if mute.is_mic_muted() { t.mic_on } else { t.mic_off };
        let sound = if mute.is_deafened() { t.all_on } else { t.all_off };
        all.push((mic, TrayEvent::ToggleMic));
        all.push((sound, TrayEvent::ToggleAll));
        if is_sharing {
            all.push((t.stop_sharing, TrayEvent::StopSharing));
        }
        all.push((t.leave, TrayEvent::Leave));
    } else if has_profile {
        all.push((t.leave_profile, TrayEvent::LeaveProfile));
    }
    if has_profile {
        all.push((t.settings, TrayEvent::Settings));
    }
    all.push((t.quit, TrayEvent::Quit));
    all.into_iter().map(|(label, event)| (label.to_owned(), event)).collect()
}

/// Os botões na miniatura da barra de tarefas do Windows: microfone, áudio total e sair.
#[cfg(windows)]
pub mod thumbs {
    use std::time::Instant;

    use nekoyobu_window::{BUTTONS, ThumbButton, ThumbButtons, icon_side, is_taskbar_light};

    use super::{MuteState, Texts, TrayEvent, send};
    use crate::ui::icons::{Icon, points};
    use crate::ui::theme::{Tone, colors_of};

    /// O lugar da janela na barra, e o que está nele.
    #[derive(Default)]
    pub struct Taskbar {
        pub buttons: Option<ThumbButtons>,
        /// Como os botões estão. Só em uma chamada.
        pub shown: Option<MuteState>,
        /// O número na bolha, e quando foi contado.
        pub bubble: usize,
        pub counted: Option<Instant>,
    }

    impl Taskbar {
        pub fn of(window: isize) -> Self {
            Self { buttons: attach(window), ..Self::default() }
        }
    }

    fn attach(window: isize) -> Option<ThumbButtons> {
        const PRESSED: [TrayEvent; BUTTONS] =
            [TrayEvent::ToggleMic, TrayEvent::ToggleAll, TrayEvent::Leave];
        ThumbButtons::attach(window, |index| {
            if let Some(event) = PRESSED.get(index) {
                send(*event);
            }
        })
    }

    /// Os nomes não mudam com o estado: só o desenho e a cor.
    pub fn buttons(t: &Texts, mute: MuteState) -> [ThumbButton; BUTTONS] {
        let c = colors_of(if is_taskbar_light() { Tone::Light } else { Tone::Dark });
        let (is_deaf, is_mute) = (mute.is_deafened(), mute.is_mic_muted() || mute.is_hushed());
        let mic = match (is_deaf, is_mute) {
            (true, _) => (Icon::MicOff, c.muted),
            (_, true) => (Icon::MicOff, c.hushed),
            _ => (Icon::Mic, c.text),
        };
        let all =
            if is_deaf { (Icon::HeadphonesOff, c.danger) } else { (Icon::Headphones, c.text) };
        let labels = [t.room.mic, t.room.all, t.room.leave];
        let looks = [mic, all, (Icon::HangUp, c.danger)];
        std::array::from_fn(|index| {
            let (icon, color) = looks[index];
            let label = labels[index].to_owned();
            ThumbButton { label, icon: points(icon, icon_side(), color) }
        })
    }
}

/// Falso quando o programa já está aberto neste computador, venha de que pasta vier. A janela de lá
/// aparece, e este deve fechar. `NEKO_OUTRO` separa as cópias de teste da que está em uso.
pub fn claim() -> bool {
    let Some(data) = place::data() else { return true };
    let only = only().map(|name| match std::env::var("NEKO_OUTRO") {
        Ok(other) => format!("{name}-{other}"),
        Err(_) => name,
    });
    let instance = Instance::claim(&only, &data, || send(TrayEvent::Open));
    let is_first = instance.is_some();
    *lock(&HELD) = instance;
    is_first
}

/// Deixa outro assumir, como a versão nova que está para abrir.
pub fn release() {
    *lock(&HELD) = None;
}
