//! Ícone ao lado do relógio, para o programa continuar aberto com a janela fechada.
#![allow(unsafe_code)] // Janela invisível que recebe os cliques do ícone.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIIF_LARGE_ICON, NIIF_NONE,
    NIIF_NOSOUND, NIIF_RESPECT_QUIET_TIME, NIIF_USER, NIM_ADD, NIM_DELETE, NIM_MODIFY,
    NIM_SETVERSION, NIN_SELECT, NOTIFY_ICON_MESSAGE, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    NOTIFYICONDATAW_0, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIconFromResourceEx, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, GetMessageW, GetSystemMetrics, HICON, IMAGE_ICON, LR_DEFAULTCOLOR,
    LoadImageW, MSG, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
    WM_CONTEXTMENU, WM_DESTROY, WM_USER, WNDCLASSW, WS_POPUP,
};
use windows::core::{PCWSTR, w};

use crate::{TrayEvent, TrayMenu};

const CLICK: u32 = WM_APP + 1;
const NOTICE: u32 = WM_APP + 2;
const NEWS: u32 = WM_APP + 3;
/// Quantas fotos de avisos ficam.
const KEPT: usize = 8;
const MARKED: &[u8] = include_bytes!("../../../assets/brand/icone-aviso-32.png");
/// Clicaram no aviso do sistema.
const NIN_BALLOONUSERCLICK: u32 = WM_USER + 5;
/// O mesmo que escolher com o mouse, pelo teclado.
const NIN_KEYSELECT: u32 = WM_USER + 1;

#[derive(Default)]
struct Shared {
    notice: Option<(String, String)>,
    /// O programa já toca o som dele.
    is_silent: bool,
    /// A foto que vai no aviso, em PNG.
    photo: Option<Vec<u8>>,
    /// Há algo novo para ver: o ícone ganha um ponto vermelho.
    has_news: bool,
}

/// O que a thread do ícone precisa ao receber uma mensagem.
struct State {
    shared: Arc<Mutex<Shared>>,
    send: Box<dyn Fn(TrayEvent)>,
    /// O Explorer reiniciou, e o ícone precisa voltar.
    created: u32,
    /// As dos últimos avisos.
    photos: VecDeque<HICON>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Descartar tira o ícone.
pub struct Tray(Speaker);

/// Avisa pelo ícone, de qualquer thread. Sem ele, não faz nada.
#[derive(Clone)]
pub struct Speaker {
    window: isize,
    shared: Arc<Mutex<Shared>>,
}

impl Tray {
    /// `None` quando o sistema não tem onde mostrar.
    pub fn open(_: TrayMenu, send: impl Fn(TrayEvent) + Send + 'static) -> Option<Self> {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (ready, window) = channel();
        let theirs = shared.clone();
        std::thread::spawn(move || run(theirs, Box::new(send), &ready));
        Some(Self(Speaker { window: window.recv().ok()?, shared }))
    }

    pub fn speaker(&self) -> Speaker {
        self.0.clone()
    }

    /// Aqui o menu é uma janela do programa. Ver [`TrayEvent::Menu`].
    pub fn set_menu(&self, _: TrayMenu) {}

    /// Aviso do sistema, ao lado do ícone.
    pub fn notify(&self, title: &str, text: &str) {
        self.0.put_notice(title, text, false, None);
    }

    /// Põe ou tira o ponto vermelho.
    pub fn set_news(&self, on: bool) {
        if std::mem::replace(&mut lock(&self.0.shared).has_news, on) != on {
            self.0.post(NEWS);
        }
    }
}

impl Speaker {
    /// De uma mensagem: sem o som do sistema, e só fora do "Não perturbe" dele. Clicar manda
    /// [`TrayEvent::Notice`].
    pub fn notify_message(&self, title: &str, text: &str, photo: Option<Vec<u8>>) {
        self.put_notice(title, text, true, photo);
    }

    fn put_notice(&self, title: &str, text: &str, is_silent: bool, photo: Option<Vec<u8>>) {
        let mut shared = lock(&self.shared);
        shared.notice = Some((title.to_owned(), text.to_owned()));
        (shared.is_silent, shared.photo) = (is_silent, photo);
        drop(shared);
        self.post(NOTICE);
    }

    fn post(&self, message: u32) {
        let window = HWND(self.window as *mut _);
        // SAFETY: só põe uma mensagem na fila da nossa janela. Sem ela, devolve erro.
        let _ = unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.0.post(WM_CLOSE);
    }
}

fn run(shared: Arc<Mutex<Shared>>, send: Box<dyn Fn(TrayEvent)>, ready: &Sender<isize>) {
    // SAFETY: a classe e a janela são desta thread, que cuida das mensagens até a janela fechar.
    unsafe {
        let class = w!("Nekoyobu.Bandeja");
        let kind =
            WNDCLASSW { lpfnWndProc: Some(handle), lpszClassName: class, ..WNDCLASSW::default() };
        // Já registrada, em outra vez que o ícone abriu, também serve.
        RegisterClassW(&raw const kind);
        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
        STATE.set(Some(State { shared, send, created, photos: VecDeque::new() }));
        // Invisível, mas de primeiro nível: só essas recebem o aviso do Explorer.
        let none = WINDOW_EX_STYLE::default();
        let window =
            CreateWindowExW(none, class, class, WS_POPUP, 0, 0, 0, 0, None, None, None, None);
        let Ok(window) = window else { return };
        if !add(window) || ready.send(window.0 as isize).is_err() {
            let _ = DestroyWindow(window);
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&raw const message);
        }
    }
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    let size = u32::try_from(size_of::<NOTIFYICONDATAW>()).unwrap_or_default();
    NOTIFYICONDATAW { cbSize: size, hWnd: window, uID: 1, ..NOTIFYICONDATAW::default() }
}

fn put(text: &str, target: &mut [u16]) {
    let room = target.len() - 1;
    for (to, from) in target[..room].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

fn tell(what: NOTIFY_ICON_MESSAGE, data: &NOTIFYICONDATAW) -> bool {
    // SAFETY: a estrutura diz o próprio tamanho e vive durante a chamada.
    unsafe { Shell_NotifyIconW(what, data) }.as_bool()
}

fn add(window: HWND) -> bool {
    let mut icon = data(window);
    icon.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    icon.uCallbackMessage = CLICK;
    icon.hIcon = current_icon();
    put("Nekoyobu", &mut icon.szTip);
    // Um ícone que ficou de antes sai primeiro.
    tell(NIM_DELETE, &icon);
    let added = tell(NIM_ADD, &icon);
    icon.Anonymous = NOTIFYICONDATAW_0 { uVersion: NOTIFYICON_VERSION_4 };
    added && tell(NIM_SETVERSION, &icon)
}

/// O do programa ou, quando há novidade, o mesmo com o ponto vermelho.
fn current_icon() -> HICON {
    let has_news = |state: &Option<State>| Some(lock(&state.as_ref()?.shared).has_news);
    if STATE.with_borrow(has_news) != Some(true) {
        return own_icon();
    }
    // SAFETY: a imagem faz parte do programa, e o Windows só a lê.
    unsafe {
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        CreateIconFromResourceEx(MARKED, true, 0x0003_0000, width, height, LR_DEFAULTCOLOR)
            .unwrap_or_else(|_| own_icon())
    }
}

fn show_news(window: HWND) {
    let mut icon = data(window);
    icon.uFlags = NIF_ICON;
    icon.hIcon = current_icon();
    tell(NIM_MODIFY, &icon);
}

/// O do programa, no tamanho que a bandeja usa.
fn own_icon() -> HICON {
    // SAFETY: consulta aos recursos do próprio programa. O 1 é o número do ícone nele.
    unsafe {
        let program = GetModuleHandleW(None).ok().map(Into::into);
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        let name = PCWSTR(std::ptr::without_provenance(1));
        LoadImageW(program, name, IMAGE_ICON, width, height, LR_DEFAULTCOLOR)
            .map(|icon| HICON(icon.0))
            .unwrap_or_default()
    }
}

fn show_notice(window: HWND) {
    let notice = STATE.with_borrow(|state| {
        let mut shared = lock(&state.as_ref()?.shared);
        Some((shared.notice.take()?, shared.is_silent, shared.photo.take()))
    });
    let Some(((title, text), is_silent, photo)) = notice else { return };
    let mut icon = data(window);
    icon.uFlags = NIF_INFO;
    let silent = NIIF_NOSOUND | NIIF_RESPECT_QUIET_TIME;
    icon.dwInfoFlags = if is_silent { silent } else { NIIF_NONE };
    put(&title, &mut icon.szInfoTitle);
    put(&text, &mut icon.szInfo);
    // SAFETY: o Windows só lê a imagem, e devolve erro se ela não servir.
    let photo = photo.and_then(|photo| unsafe {
        CreateIconFromResourceEx(&photo, true, 0x0003_0000, 0, 0, LR_DEFAULTCOLOR).ok()
    });
    let Some(photo) = photo else {
        tell(NIM_MODIFY, &icon);
        return;
    };
    let plain = icon;
    icon.hBalloonIcon = photo;
    icon.dwInfoFlags |= NIIF_USER | NIIF_LARGE_ICON;
    if !tell(NIM_MODIFY, &icon) {
        tell(NIM_MODIFY, &plain);
    }
    // O Windows só a lê depois, sem dizer quando: solta agora, o aviso nem aparece.
    let old = STATE.with_borrow_mut(|state| {
        let photos = &mut state.as_mut()?.photos;
        photos.push_back(photo);
        (photos.len() > KEPT).then(|| photos.pop_front())?
    });
    if let Some(old) = old {
        // SAFETY: é nossa, e de um aviso de antes dos últimos.
        let _ = unsafe { DestroyIcon(old) };
    }
}

fn send(event: TrayEvent) {
    STATE.with_borrow(|state| {
        if let Some(state) = state {
            (state.send)(event);
        }
    });
}

unsafe extern "system" fn handle(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let created =
        STATE.with_borrow(|state| state.as_ref().is_some_and(|state| state.created == message));
    match message {
        _ if created => {
            add(window);
        }
        CLICK => match (l.0 & 0xffff) as u32 {
            NIN_SELECT | NIN_KEYSELECT => send(TrayEvent::Open),
            NIN_BALLOONUSERCLICK => send(TrayEvent::Notice(0)),
            WM_CONTEXTMENU => {
                // Onde o mouse está, com sinal: o monitor pode ficar à esquerda do principal.
                let (x, y) = (w.0 as u16 as i16, (w.0 >> 16) as u16 as i16);
                // Quem recebeu o clique pode passar a vez. Sem isto, o menu abriria atrás.
                // SAFETY: a janela é desta thread.
                let _ = unsafe { SetForegroundWindow(window) };
                send(TrayEvent::Menu(x.into(), y.into()));
            }
            _ => {}
        },
        NOTICE => show_notice(window),
        NEWS => show_news(window),
        WM_CLOSE => {
            tell(NIM_DELETE, &data(window));
            // SAFETY: a janela é desta thread.
            let _ = unsafe { DestroyWindow(window) };
        }
        // SAFETY: encerra as mensagens desta thread.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: repassa o que o sistema mandou.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marked_icon_is_ready_for_the_tray() {
        // SAFETY: a imagem faz parte do programa, e o Windows só a lê.
        let icon =
            unsafe { CreateIconFromResourceEx(MARKED, true, 0x0003_0000, 20, 20, LR_DEFAULTCOLOR) };
        assert!(!icon.unwrap().is_invalid());
    }

    /// Mostra um aviso de verdade, por uns segundos.
    #[test]
    #[ignore = "aparece na tela"]
    fn a_notice_shows_the_photo() {
        let tray = Tray::open(TrayMenu::new(), |_| {}).unwrap();
        let photo = std::env::var_os("NEKO_FOTO").and_then(|path| std::fs::read(path).ok());
        assert!(photo.is_some(), "NEKO_FOTO: um PNG de 96 pontos");
        // Sem um ícone, como neste programa de provas, o Windows não mostra aviso nenhum.
        tray.set_news(true);
        std::thread::sleep(std::time::Duration::from_millis(500));
        tray.speaker().notify_message("Prova do Nekoyobu", "um aviso com foto", photo);
        std::thread::sleep(std::time::Duration::from_secs(6));
    }
}
