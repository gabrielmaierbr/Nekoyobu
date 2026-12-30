//! Uma janela nossa por cima de um jogo, ou de qualquer programa. Ela não toca no jogo: é só mais uma janela do Windows, que
//! deixa passar os cliques e nunca tira a vez de quem está na frente. Em tela cheia exclusiva o
//! Windows não mostra nenhuma outra, e ela nem tenta.

/// Em que canto do jogo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Corner {
    #[default]
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    /// O nome nos arquivos.
    pub const fn code(self) -> &'static str {
        match self {
            Self::TopLeft => "cima-esquerda",
            Self::TopRight => "cima-direita",
            Self::BottomLeft => "baixo-esquerda",
            Self::BottomRight => "baixo-direita",
        }
    }

    pub fn from_code(code: &str) -> Self {
        Self::ALL.into_iter().find(|corner| corner.code() == code).unwrap_or_default()
    }

    /// Onde fica algo deste tamanho em uma área: esquerda, alto, direita e baixo.
    #[cfg(any(windows, test))]
    const fn place(self, area: [i32; 4], size: (i32, i32), margin: i32) -> (i32, i32) {
        let [left, top, right, bottom] = area;
        let x = match self {
            Self::TopLeft | Self::BottomLeft => left + margin,
            Self::TopRight | Self::BottomRight => right - size.0 - margin,
        };
        let y = match self {
            Self::TopLeft | Self::TopRight => top + margin,
            Self::BottomLeft | Self::BottomRight => bottom - size.1 - margin,
        };
        (x, y)
    }
}

/// Onde a janela pode ficar, em pixels: esquerda, alto, direita e baixo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    pub place: [i32; 4],
    /// Quantos pontos por polegada o Windows usa ali.
    #[cfg_attr(not(windows), allow(dead_code))]
    dpi: i32,
}

#[cfg(not(windows))]
mod system {
    use super::{Area, Corner};

    pub const fn in_front(_: isize) -> Option<Area> {
        None
    }

    pub const fn desktop(_: Option<[i32; 4]>) -> Option<Area> {
        None
    }

    pub const fn hover(_: u64, _: Area, _: Corner, _: u8, _: bool) {}

    pub const fn vanish(_: u64, _: bool) {}
}

#[cfg(windows)]
mod system {
    #![allow(unsafe_code)] // Lugar, transparência e ordem das janelas.

    use windows::Win32::Foundation::{COLORREF, HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY,
        MONITORINFO, MonitorFromRect, MonitorFromWindow,
    };
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GetClientRect, GetForegroundWindow, GetWindowLongPtrW, GetWindowRect,
        GetWindowThreadProcessId, HWND_TOPMOST, IsIconic, IsWindowVisible, LWA_ALPHA, SW_HIDE,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowLongPtrW,
        SetWindowPos, ShowWindowAsync, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT,
    };

    use std::sync::{Mutex, PoisonError};
    use std::time::{Duration, Instant};

    use super::{Area, Corner};

    /// Distância das bordas do jogo, em 96 pontos por polegada.
    const MARGIN: i32 = 16;

    const fn handle(window: isize) -> HWND {
        HWND(window as *mut _)
    }

    /// Em tela cheia exclusiva o Windows não mostra mais nada.
    fn is_exclusive() -> bool {
        // SAFETY: consulta.
        unsafe { SHQueryUserNotificationState() }.is_ok_and(|it| it == QUNS_RUNNING_D3D_FULL_SCREEN)
    }

    /// A área da janela que está na frente, se for a do jogo ou outra do mesmo programa. `None` também
    /// em tela cheia exclusiva.
    pub fn in_front(game: isize) -> Option<Area> {
        // SAFETY: consultas sobre janelas que podem até já ter fechado.
        unsafe {
            let front = GetForegroundWindow();
            let (mut mine, mut theirs) = (0, 0);
            GetWindowThreadProcessId(front, Some(&raw mut mine));
            GetWindowThreadProcessId(handle(game), Some(&raw mut theirs));
            let is_game = mine != 0 && mine == theirs && !IsIconic(front).as_bool();
            if !is_game || is_exclusive() {
                return None;
            }
            let (mut inside, mut start) = (RECT::default(), POINT::default());
            GetClientRect(front, &raw mut inside).ok()?;
            ClientToScreen(front, &raw mut start).ok().ok()?;
            let place = [start.x, start.y, start.x + inside.right, start.y + inside.bottom];
            Some(Area { place, dpi: i32::try_from(GetDpiForWindow(front)).ok()?.max(96) })
        }
    }

    /// A área livre do monitor em que está `shown`, ou do principal. `None` em tela cheia exclusiva, e
    /// com uma janela nossa na frente ali: ela já mostra quem fala.
    pub fn desktop(shown: Option<[i32; 4]>) -> Option<Area> {
        if is_exclusive() {
            return None;
        }
        let rect = shown.map(|[left, top, right, bottom]| RECT { left, top, right, bottom });
        // SAFETY: consultas, com estruturas daqui.
        unsafe {
            let monitor = rect.map_or_else(
                || MonitorFromWindow(HWND::default(), MONITOR_DEFAULTTOPRIMARY),
                |rect| MonitorFromRect(&raw const rect, MONITOR_DEFAULTTONEAREST),
            );
            let (front, mut process) = (GetForegroundWindow(), 0);
            GetWindowThreadProcessId(front, Some(&raw mut process));
            if process == std::process::id()
                && MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST) == monitor
            {
                return None;
            }
            let size = u32::try_from(size_of::<MONITORINFO>()).ok()?;
            let mut info = MONITORINFO { cbSize: size, ..MONITORINFO::default() };
            GetMonitorInfoW(monitor, &raw mut info).ok().ok()?;
            let (mut dpi, mut same) = (96, 96);
            let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut same);
            let it = info.rcWork;
            let dpi = i32::try_from(dpi).ok()?.max(96);
            Some(Area { place: [it.left, it.top, it.right, it.bottom], dpi })
        }
    }

    /// Mostra `window` neste canto de `over`, ou a acerta se ela já estiver lá. `opacity` em
    /// porcentagem.
    pub fn hover(window: u64, over: Area, corner: Corner, opacity: u8, is_smooth: bool) {
        let Ok(window) = isize::try_from(window) else { return };
        let window = handle(window);
        let styles = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
        let alpha = u8::try_from(u16::from(opacity.min(100)) * 255 / 100).unwrap_or(u8::MAX);
        let mut now = RECT::default();
        // SAFETY: só mexe em uma janela nossa. Se ela já fechou, vem um erro.
        unsafe {
            let before = GetWindowLongPtrW(window, GWL_EXSTYLE);
            let wanted = before | styles.0 as isize;
            if before != wanted {
                SetWindowLongPtrW(window, GWL_EXSTYLE, wanted);
            }
            let is_seen = IsWindowVisible(window).as_bool();
            fade(window, alpha, Then::Stay { is_seen }, is_smooth);
            if GetWindowRect(window, &raw mut now).is_err() {
                return;
            }
            let size = (now.right - now.left, now.bottom - now.top);
            let (x, y) = corner.place(over.place, size, MARGIN * over.dpi / 96);
            // Mexer sem precisar faria o Windows recompor a tela à toa.
            if (now.left, now.top) != (x, y) || !IsWindowVisible(window).as_bool() {
                let how = SWP_NOACTIVATE | SWP_NOSIZE | SWP_SHOWWINDOW;
                let _ = SetWindowPos(window, Some(HWND_TOPMOST), x, y, 0, 0, how);
            }
        }
    }

    pub fn vanish(window: u64, is_smooth: bool) {
        let Ok(window) = isize::try_from(window) else { return };
        fade(handle(window), 0, Then::Hide, is_smooth);
    }

    /// O que fazer da janela ao chegar.
    #[derive(Clone, Copy, PartialEq)]
    enum Then {
        /// `is_seen`: ela já estava na tela.
        Stay {
            is_seen: bool,
        },
        Hide,
    }

    /// Até onde uma janela vai clarear ou apagar, e de onde saiu.
    struct Fade {
        window: isize,
        from: u8,
        now: u8,
        to: u8,
        since: Instant,
        hides: bool,
        /// Uma thread já cuida dela.
        is_moving: bool,
    }

    static FADE: Mutex<Option<Fade>> = Mutex::new(None);
    const FADES: Duration = Duration::from_millis(200);
    const FRAME: Duration = Duration::from_millis(8);

    fn show_as(window: isize, alpha: u8) {
        // SAFETY: só mexe em uma janela nossa. Se ela já fechou, vem um erro.
        let _ =
            unsafe { SetLayeredWindowAttributes(handle(window), COLORREF(0), alpha, LWA_ALPHA) };
    }

    fn hide(window: isize) {
        // SAFETY: só esconde uma janela nossa. Sem esperar por ela: quem chama pode ser outra thread.
        let _ = unsafe { ShowWindowAsync(handle(window), SW_HIDE) };
    }

    /// Leva a transparência da janela inteira até `to`. Mudar no meio do caminho continua de onde está.
    fn fade(window: HWND, to: u8, then: Then, is_smooth: bool) {
        let window = window.0 as isize;
        let hides = then == Then::Hide;
        let mut guard = FADE.lock().unwrap_or_else(PoisonError::into_inner);
        // Só existe uma dessas janelas por vez.
        let known = guard.take().filter(|it| it.window == window);
        let is_new = known.is_none() || then == Then::Stay { is_seen: false };
        let now = known.as_ref().map_or(0, |it| it.now);
        let now = if is_new && !hides { 0 } else { now };
        let was_moving = known.as_ref().is_some_and(|it| it.is_moving);
        if !is_smooth {
            show_as(window, to);
            if hides {
                hide(window);
            }
            // A thread que houver vê que não falta nada, e acaba.
            let since = Instant::now();
            let is_moving = was_moving;
            *guard = Some(Fade { window, from: to, now: to, to, since, hides, is_moving });
            return;
        }
        let same = known.filter(|it| !is_new && it.to == to && it.hides == hides);
        if let Some(same) = same {
            *guard = Some(same);
            return;
        }
        show_as(window, now);
        let since = Instant::now();
        *guard = Some(Fade { window, from: now, now, to, since, hides, is_moving: true });
        drop(guard);
        if !was_moving {
            std::thread::spawn(step_all);
        }
    }

    fn step_all() {
        loop {
            std::thread::sleep(FRAME);
            let mut guard = FADE.lock().unwrap_or_else(PoisonError::into_inner);
            let Some(it) = guard.as_mut() else { return };
            let time = (it.since.elapsed().as_secs_f32() / FADES.as_secs_f32()).min(1.0);
            // Rápido no começo e macio no fim, como o resto do programa.
            let part = 1.0 - (1.0 - time).powi(3);
            let (from, to) = (f32::from(it.from), f32::from(it.to));
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let now = (from + (to - from) * part).round() as u8;
            if it.now != now {
                it.now = now;
                show_as(it.window, now);
            }
            if time >= 1.0 {
                it.is_moving = false;
                if it.hides {
                    hide(it.window);
                }
                return;
            }
        }
    }
}

pub use system::{desktop, hover, in_front, vanish};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_corner_stays_inside_the_game() {
        let area = [1920, 0, 4480, 1440];
        let at = |corner: Corner| corner.place(area, (180, 60), 16);
        assert_eq!(at(Corner::TopLeft), (1936, 16));
        assert_eq!(at(Corner::TopRight), (4284, 16));
        assert_eq!(at(Corner::BottomLeft), (1936, 1364));
        assert_eq!(at(Corner::BottomRight), (4284, 1364));
        for corner in Corner::ALL {
            assert_eq!(Corner::from_code(corner.code()), corner);
        }
        assert_eq!(Corner::from_code("no meio"), Corner::TopLeft);
    }

    /// Qualquer janela na frente conta como a do programa dela, e nenhuma outra.
    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)]
    fn only_the_program_in_front_counts() {
        // SAFETY: sem parâmetros.
        let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        assert_eq!(in_front(0), None);
        // Uma máquina de testes pode não ter nenhuma.
        if let Some(found) = in_front(front.0 as isize) {
            assert!(found.dpi >= 96);
        }
    }

    /// Sem jogo, fica no monitor principal ou no que compartilho, sem cobrir a barra de tarefas.
    #[cfg(windows)]
    #[test]
    fn the_desktop_has_room_for_it() {
        // Com um jogo em tela cheia exclusiva não há lugar, e está certo.
        let Some(main) = desktop(None) else { return };
        let [left, top, right, bottom] = main.place;
        assert!((left, top) >= (0, 0) && right - left > 300 && bottom - top > 200, "{main:?}");
        assert_eq!(desktop(Some([left + 10, top + 10, left + 200, top + 200])), Some(main));
        println!("{main:?}");
    }

    /// Aparece e some aos poucos, e mudar no meio do caminho não dá salto.
    #[cfg(windows)]
    #[test]
    #[allow(unsafe_code)] // Uma janela de quatro pontos, e perguntas sobre ela.
    fn it_comes_and_goes_softly() {
        use std::time::Duration;

        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DestroyWindow, DispatchMessageW, GetLayeredWindowAttributes,
            IsWindowVisible, MSG, PM_REMOVE, PeekMessageW, WINDOW_EX_STYLE, WS_POPUP,
        };
        use windows::core::w;
        // Uma janela que não existe não derruba nada.
        hover(7, Area { place: [0, 0, 100, 100], dpi: 96 }, Corner::TopLeft, 200, false);
        vanish(7, false);
        let none = WINDOW_EX_STYLE::default();
        let name = w!("Static");
        // SAFETY: a janela é desta thread, que cuida das mensagens dela até a fechar.
        let window = unsafe {
            CreateWindowExW(none, name, name, WS_POPUP, 0, 0, 4, 4, None, None, None, None)
        }
        .unwrap();
        let look = || {
            let (mut alpha, mut message) = (0, MSG::default());
            // SAFETY: como acima.
            unsafe {
                while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&raw const message);
                }
                let _ = GetLayeredWindowAttributes(window, None, Some(&raw mut alpha), None);
                (alpha, IsWindowVisible(window).as_bool())
            }
        };
        let watch = |millis: u64| {
            let steps = 0..millis / 5;
            let step = |_| {
                std::thread::sleep(Duration::from_millis(5));
                look()
            };
            steps.map(step).collect::<Vec<_>>()
        };
        let number = window.0 as u64;
        let area = Area { place: [0, 0, 60, 60], dpi: 96 };
        let show = || hover(number, area, Corner::TopLeft, 100, true);
        show();
        assert!(look().0 < 160 && look().1, "{:?}", look());
        let coming = watch(500);
        assert!(coming.iter().any(|(alpha, _)| (30..220).contains(alpha)), "{coming:?}");
        assert!(coming.is_sorted() && coming.last() == Some(&(255, true)), "{coming:?}");
        // Dizer de novo que continua ali não muda nada.
        show();
        assert_eq!(look(), (255, true));
        vanish(number, true);
        let going = watch(60);
        assert!(going.iter().all(|(_, is_seen)| *is_seen), "{going:?}");
        // Voltou antes de sumir: continua de onde estava.
        let before = look().0;
        show();
        assert!(look().0 >= before.saturating_sub(40) && look().1, "{before} {:?}", look());
        assert_eq!(watch(500).last(), Some(&(255, true)));
        vanish(number, true);
        assert_eq!(watch(500).last(), Some(&(0, false)));
        // SAFETY: como acima.
        unsafe { DestroyWindow(window) }.unwrap();
    }
}
