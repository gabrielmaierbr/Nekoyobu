//! Os botões embaixo da miniatura que o Windows mostra ao parar o mouse no ícone da barra de tarefas.
//!
//! O Windows só os aceita depois de criar o lugar da janela na barra, e avisa quando isso acontece, também
//! se o Explorer recomeçar. Depois de postos não saem mais: fora de uma chamada, ficam escondidos.
#![allow(unsafe_code)]

use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS, DeleteObject,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, THB_FLAGS, THB_ICON,
    THB_TOOLTIP, THBF_ENABLED, THBF_HIDDEN, THBN_CLICKED, THUMBBUTTON, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    ChangeWindowMessageFilterEx, CreateIconIndirect, DestroyIcon, GetSystemMetrics, HICON,
    ICONINFO, MSGFLT_ALLOW, RegisterWindowMessageW, SM_CXSMICON, WM_COMMAND, WM_NCDESTROY,
};
use windows::core::{HSTRING, w};

/// Quantos são.
pub const BUTTONS: usize = 3;

/// Um deles: o que diz ao parar o mouse, e o desenho, em RGBA, do lado de [`icon_side`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThumbButton {
    pub label: String,
    pub icon: Vec<u8>,
}

/// `None` esconde todos.
type Shown = Option<[ThumbButton; BUTTONS]>;

enum Ask {
    /// O lugar da janela na barra acaba de nascer.
    Born,
    Show(Shown),
    /// O desenho no canto do ícone, ou nenhum, e o que ele diz.
    Mark(Option<(Vec<u8>, String)>),
}

struct Watch {
    asks: Sender<Ask>,
    press: Box<dyn Fn(usize)>,
}

/// Os desta janela, enquanto ela existir.
#[derive(Debug)]
pub struct ThumbButtons {
    asks: Sender<Ask>,
}

/// O lado do desenho de cada um, em pontos da tela.
pub fn icon_side() -> u32 {
    // SAFETY: só consulta uma medida do sistema.
    unsafe { GetSystemMetrics(SM_CXSMICON) }.unsigned_abs().max(16)
}

/// A barra de tarefas está clara, e os desenhos precisam ser escuros.
pub fn is_taskbar_light() -> bool {
    let (mut light, mut size) = (0_u32, 4_u32);
    let place = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    // SAFETY: lê um número de quatro bytes para uma variável deste tamanho.
    let found = unsafe {
        let to = Some((&raw mut light).cast());
        let name = w!("SystemUsesLightTheme");
        RegGetValueW(
            HKEY_CURRENT_USER,
            place,
            name,
            RRF_RT_REG_DWORD,
            None,
            to,
            Some(&raw mut size),
        )
    };
    found.is_ok() && light == 1
}

const ID: usize = 0x4E45_4B4F;

fn born() -> u32 {
    static BORN: OnceLock<u32> = OnceLock::new();
    // SAFETY: registra o nome de uma mensagem do sistema. Sempre o mesmo número.
    *BORN.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) })
}

impl ThumbButtons {
    /// Chamar na thread da janela. `press` recebe qual foi clicado, a partir de 0.
    pub fn attach(handle: isize, press: impl Fn(usize) + 'static) -> Option<Self> {
        let window = HWND(handle as *mut _);
        let (asks, received) = channel();
        let watch = Box::new(Watch { asks: asks.clone(), press: Box::new(press) });
        let watch = Box::into_raw(watch);
        // SAFETY: a janela é desta thread. `listen` devolve a memória quando ela é destruída.
        unsafe {
            // O Explorer pode ter menos permissão que um programa aberto como administrador.
            let _ = ChangeWindowMessageFilterEx(window, born(), MSGFLT_ALLOW, None);
            let _ = ChangeWindowMessageFilterEx(window, WM_COMMAND, MSGFLT_ALLOW, None);
            if !SetWindowSubclass(window, Some(listen), ID, watch as usize).as_bool() {
                drop(Box::from_raw(watch));
                return None;
            }
        }
        // Com o Explorer travado, quem espera é esta thread, e não a janela.
        std::thread::spawn(move || run(handle, &received));
        Some(Self { asks })
    }

    pub fn show(&self, buttons: Shown) {
        let _ = self.asks.send(Ask::Show(buttons));
    }

    /// Põe um desenho pequeno no canto do ícone da barra, com o que ele quer dizer, ou o tira.
    pub fn mark(&self, mark: Option<(Vec<u8>, String)>) {
        let _ = self.asks.send(Ask::Mark(mark));
    }
}

unsafe extern "system" fn listen(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    _: usize,
    watch: usize,
) -> LRESULT {
    let place = watch as *mut Watch;
    // SAFETY: a memória é nossa até a janela ser destruída, e só esta thread mexe nela.
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(window, Some(listen), ID);
            drop(Box::from_raw(place));
        } else if message == born() {
            let _ = (*place).asks.send(Ask::Born);
        } else if message == WM_COMMAND && (w.0 >> 16) & 0xFFFF == THBN_CLICKED as usize {
            ((*place).press)(w.0 & 0xFFFF);
            return LRESULT(0);
        }
        DefSubclassProc(window, message, w, l)
    }
}

/// Um desenho pronto para o Windows. Some junto com isto.
struct Icon(HICON);

impl Icon {
    fn new(points: &[u8], side: u32) -> Option<Self> {
        if points.len() != (side * side * 4) as usize {
            return None;
        }
        let width = i32::try_from(side).ok()?;
        let header = BITMAPINFOHEADER {
            biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
            biWidth: width,
            // Negativa: a primeira linha é a de cima.
            biHeight: -width,
            biPlanes: 1,
            biBitCount: 32,
            ..BITMAPINFOHEADER::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..BITMAPINFO::default() };
        let mut bits = std::ptr::null_mut();
        // SAFETY: o Windows dá `side * side` pontos de quatro bytes em `bits`, e copia as duas imagens
        // para o ícone, que não precisa mais delas.
        unsafe {
            let color =
                CreateDIBSection(None, &raw const info, DIB_RGB_COLORS, &raw mut bits, None, 0);
            let color = color.ok()?;
            let to = std::slice::from_raw_parts_mut(bits.cast::<u8>(), points.len());
            for (to, from) in to.chunks_mut(4).zip(points.chunks(4)) {
                to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
            }
            let mask = CreateBitmap(width, width, 1, 1, None);
            let about = ICONINFO {
                fIcon: true.into(),
                hbmMask: mask,
                hbmColor: color,
                ..ICONINFO::default()
            };
            let icon = CreateIconIndirect(&raw const about);
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon.ok().map(Self)
        }
    }
}

impl Drop for Icon {
    fn drop(&mut self) {
        // SAFETY: o ícone é nosso, e o Windows já fez a cópia dele.
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

fn put_mark(bar: &ITaskbarList3, window: HWND, mark: Option<&(Vec<u8>, String)>) {
    let icon = mark.and_then(|(points, _)| Icon::new(points, icon_side()));
    let words = HSTRING::from(mark.map_or("", |(_, words)| words.as_str()));
    let handle = icon.as_ref().map(|it| it.0).unwrap_or_default();
    // SAFETY: o ícone e o texto vivem durante a chamada, e o Windows os copia.
    let done = unsafe { bar.SetOverlayIcon(window, handle, &words) };
    #[cfg(test)]
    tests::MARKS.lock().unwrap().push(done.is_ok());
    let _ = done;
}

fn run(handle: isize, asks: &Receiver<Ask>) {
    // SAFETY: esta thread é só para isto, e a barra é usada nela até o fim.
    let bar: ITaskbarList3 = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let Ok(bar) = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) else { return };
        bar
    };
    // SAFETY: prepara a barra, como ela pede antes de tudo.
    if unsafe { bar.HrInit() }.is_err() {
        return;
    }
    let window = HWND(handle as *mut _);
    // O lugar pode ter nascido antes de alguém escutar: na primeira vez, tenta pôr assim mesmo.
    let (mut shown, mut are_there): (Shown, bool) = (None, false);
    let mut mark = None;
    while let Ok(ask) = asks.recv() {
        match ask {
            // Um lugar novo na barra vem sem nada.
            Ask::Born => {
                are_there = false;
                put_mark(&bar, window, mark.as_ref());
            }
            Ask::Show(new) => shown = new,
            Ask::Mark(new) => {
                mark = new;
                put_mark(&bar, window, mark.as_ref());
                continue;
            }
        }
        // Sem chamada nem botões, não há o que pôr nem o que esconder.
        if shown.is_none() && !are_there {
            continue;
        }
        let side = icon_side();
        let icons: Vec<_> = shown.iter().flatten().map(|it| Icon::new(&it.icon, side)).collect();
        let buttons: [THUMBBUTTON; BUTTONS] = std::array::from_fn(|index| {
            let mut button = THUMBBUTTON {
                dwMask: THB_FLAGS | THB_ICON | THB_TOOLTIP,
                iId: u32::try_from(index).unwrap_or_default(),
                dwFlags: if shown.is_some() { THBF_ENABLED } else { THBF_HIDDEN },
                ..THUMBBUTTON::default()
            };
            button.hIcon = icons.get(index).and_then(|it| Some(it.as_ref()?.0)).unwrap_or_default();
            let label = shown.as_ref().map_or("", |all| all[index].label.as_str());
            let room = button.szTip.len() - 1;
            for (to, from) in button.szTip[..room].iter_mut().zip(label.encode_utf16()) {
                *to = from;
            }
            button
        });
        // SAFETY: os botões e os ícones vivem durante a chamada, e o Windows os copia.
        are_there = unsafe {
            if are_there {
                bar.ThumbBarUpdateButtons(window, &buttons).is_ok()
            } else {
                bar.ThumbBarAddButtons(window, &buttons).is_ok()
            }
        };
        #[cfg(test)]
        tests::ANSWERS.lock().unwrap().push((are_there, shown.is_some()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Se o Windows aceitou cada pedido, e se era para mostrar.
    pub static MARKS: std::sync::Mutex<Vec<bool>> = std::sync::Mutex::new(Vec::new());
    pub static ANSWERS: std::sync::Mutex<Vec<(bool, bool)>> = std::sync::Mutex::new(Vec::new());

    /// Uma janela de verdade, fora da tela, que não toma a vez de nenhuma.
    ///
    /// `cargo test -p nekoyobu-window the_taskbar -- --ignored`
    #[test]
    #[ignore = "aparece por um instante na barra de tarefas"]
    fn the_taskbar_takes_the_buttons_and_tells_the_clicks() {
        use std::sync::{Arc, Mutex};
        use std::time::{Duration, Instant};

        use windows::Win32::UI::WindowsAndMessaging::{
            CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, MSG, PM_REMOVE,
            PeekMessageW, RegisterClassW, SW_SHOWNOACTIVATE, SendMessageW, ShowWindow,
            WINDOW_EX_STYLE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
        };

        unsafe extern "system" fn usual(a: HWND, b: u32, c: WPARAM, d: LPARAM) -> LRESULT {
            unsafe { DefWindowProcW(a, b, c, d) }
        }
        let pump = |time: u64| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(time) {
                let mut message = MSG::default();
                while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
                    unsafe { DispatchMessageW(&raw const message) };
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        let class = w!("Nekoyobu.Teste.Botoes");
        let window = unsafe {
            let kind = WNDCLASSW {
                lpfnWndProc: Some(usual),
                lpszClassName: class,
                ..WNDCLASSW::default()
            };
            RegisterClassW(&raw const kind);
            let (style, look) = (WINDOW_EX_STYLE::default(), WS_OVERLAPPEDWINDOW);
            CreateWindowExW(
                style, class, class, look, -9000, -9000, 300, 200, None, None, None, None,
            )
        };
        let window = window.unwrap();
        let clicked = Arc::new(Mutex::new(Vec::new()));
        let heard = clicked.clone();
        let buttons =
            ThumbButtons::attach(window.0 as isize, move |index| heard.lock().unwrap().push(index));
        let buttons = buttons.unwrap();
        let _ = unsafe { ShowWindow(window, SW_SHOWNOACTIVATE) };
        pump(800);
        let side = icon_side();
        let one = |label: &str| ThumbButton {
            label: label.into(),
            icon: vec![255; (side * side * 4) as usize],
        };
        buttons.show(Some([one("a"), one("b"), one("c")]));
        pump(500);
        buttons.show(None);
        buttons.mark(Some((one("").icon, "3".into())));
        // Para olhar a bolha na barra: `NEKO_ESPERA=8000`.
        pump(std::env::var("NEKO_ESPERA").map_or(0, |time| time.parse().unwrap()));
        buttons.mark(None);
        pump(500);
        let click = WPARAM(((THBN_CLICKED as usize) << 16) | 2);
        unsafe { SendMessageW(window, WM_COMMAND, Some(click), Some(LPARAM(0))) };
        assert_eq!(*clicked.lock().unwrap(), [2]);
        assert!(MARKS.lock().unwrap().ends_with(&[true, true]));
        assert_eq!(*ANSWERS.lock().unwrap(), [(true, true), (true, false)]);
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn a_picture_becomes_an_icon() {
        let side = icon_side();
        let points = vec![200; (side * side * 4) as usize];
        assert!(Icon::new(&points, side).is_some());
        assert!(Icon::new(&points[4..], side).is_none(), "falta um ponto");
    }
}
