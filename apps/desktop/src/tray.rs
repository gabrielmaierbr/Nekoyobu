//! O ícone ao lado do relógio, e uma cópia só do programa aberta.

use std::sync::{Mutex, MutexGuard, PoisonError};

use nekoyobu_i18n::Texts;
use nekoyobu_session::MuteState;
use nekoyobu_storage::place;
use nekoyobu_window::{Instance, Tray, TrayEvent, TrayMenu, only};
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

/// Um aviso do sistema, fora da janela, com a foto de alguém em PNG. No Windows, ele sai do ícone.
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn notify(tray: Option<&Tray>, title: &str, text: &str, photo: Option<Vec<u8>>) {
    #[cfg(windows)]
    if let Some(tray) = tray {
        tray.notify_message(title, text, photo);
    }
    #[cfg(not(windows))]
    nekoyobu_window::notify_system(title, text, photo, send);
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
