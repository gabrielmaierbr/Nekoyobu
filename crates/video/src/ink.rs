//! Os desenhos dos outros por cima da minha tela de verdade: uma janela que não recebe cliques, que só
//! existe enquanto há um traço, e que nenhuma captura vê.

/// Um traço pronto: a cor, o quanto já sumiu e os pontos, em pixels da tela.
#[derive(Debug, Clone, PartialEq)]
pub struct Trace {
    pub color: [u8; 3],
    /// De 0 a 1.
    pub alpha: f32,
    pub points: Vec<(f32, f32)>,
}

/// Esquerda, alto, direita e embaixo.
pub type Place = [i32; 4];

/// Raio do traço, em pixels, e a beira escura que o separa de qualquer fundo.
const RADIUS: f32 = 2.6;
const EDGE: f32 = 1.4;

#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss)]
#[cfg_attr(not(windows), allow(dead_code))]
/// Pinta os traços em `pixels`, em BGRA já multiplicado pela transparência.
fn paint(pixels: &mut [u32], (width, height): (i32, i32), corner: (i32, i32), traces: &[Trace]) {
    for trace in traces {
        let points: Vec<_> =
            trace.points.iter().map(|(x, y)| (x - corner.0 as f32, y - corner.1 as f32)).collect();
        // Um ponto só também aparece.
        let single = points.first().map(|only| [*only, *only]);
        let single = single.filter(|_| points.len() == 1);
        for pair in single.iter().map(|it| &it[..]).chain(points.windows(2)) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            let reach = RADIUS + EDGE + 1.0;
            let from = ((ax.min(bx) - reach).max(0.0) as i32, (ay.min(by) - reach).max(0.0) as i32);
            let to = ((ax.max(bx) + reach) as i32, (ay.max(by) + reach) as i32);
            let (dx, dy) = (bx - ax, by - ay);
            let long = (dx * dx + dy * dy).max(1e-6);
            for y in from.1..=to.1.min(height - 1) {
                for x in from.0..=to.0.min(width - 1) {
                    let (px, py) = (x as f32 - ax, y as f32 - ay);
                    let along = ((px * dx + py * dy) / long).clamp(0.0, 1.0);
                    let (ex, ey) = (px - dx * along, py - dy * along);
                    let away = (ex * ex + ey * ey).sqrt();
                    let inside = (RADIUS + 0.5 - away).clamp(0.0, 1.0);
                    let around = (RADIUS + EDGE + 0.5 - away).clamp(0.0, 1.0) * 0.6;
                    let alpha = inside.max(around) * trace.alpha;
                    if alpha <= 0.0 {
                        continue;
                    }
                    let at = (y * width + x) as usize;
                    let Some(pixel) = pixels.get_mut(at) else { continue };
                    let value = (alpha * 255.0) as u32;
                    // Dois pedaços do mesmo traço não se somam.
                    if value <= *pixel >> 24 && inside <= 0.0 {
                        continue;
                    }
                    let strong =
                        if inside.max(around) > 0.0 { inside / inside.max(around) } else { 0.0 };
                    let [red, green, blue] =
                        trace.color.map(|part| (f32::from(part) * strong * alpha) as u32);
                    let value = value.max(*pixel >> 24);
                    *pixel = value << 24
                        | red.min(value) << 16
                        | green.min(value) << 8
                        | blue.min(value);
                }
            }
        }
    }
}

#[cfg(windows)]
pub use system::{Ink, place};

#[cfg(not(windows))]
pub use elsewhere::{Ink, place};

#[cfg(not(windows))]
mod elsewhere {
    use super::{Place, Trace};
    use crate::SourceId;

    /// Só o Windows tem uma janela assim.
    #[derive(Debug, Default)]
    pub struct Ink;

    impl Ink {
        #[allow(clippy::needless_pass_by_value)]
        pub fn show(&mut self, _: Place, _: Vec<Trace>) {}
        pub const fn hide(&mut self) {}
    }

    pub const fn place(_: SourceId) -> Option<Place> {
        None
    }
}

#[cfg(windows)]
mod system {
    #![allow(unsafe_code)] // Uma janela transparente do Windows.

    use std::ffi::c_void;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows::Win32::Graphics::Gdi::{
        AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, HBITMAP, HDC,
        SelectObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, HWND_TOPMOST, MSG,
        PM_REMOVE, PeekMessageW, RegisterClassW, SW_HIDE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW, SetWindowDisplayAffinity, SetWindowPos, ShowWindow, ULW_ALPHA,
        UpdateLayeredWindow, WDA_EXCLUDEFROMCAPTURE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
        WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    };
    use windows::core::w;

    use super::{Place, Trace, paint};
    pub use crate::sources::place;

    enum Order {
        Show(Place, Vec<Trace>),
        Hide,
    }

    /// A camada. A janela nasce no primeiro traço, em uma thread só dela, e some com ele.
    #[derive(Debug, Default)]
    pub struct Ink {
        orders: Option<Sender<Order>>,
        is_shown: bool,
        /// O que já está lá. Pintar a tela inteira de novo, igual, só gastaria o processador.
        last: Option<(Instant, Place, Vec<Trace>)>,
    }

    /// Mesmo igual, de vez em quando volta para a frente dos outros programas.
    const AGAIN: Duration = Duration::from_secs(1);

    impl Ink {
        pub fn show(&mut self, place: Place, traces: Vec<Trace>) {
            if traces.is_empty() {
                return self.hide();
            }
            let is_same = |(at, there, shown): &(Instant, Place, Vec<Trace>)| {
                at.elapsed() < AGAIN && *there == place && *shown == traces
            };
            if self.is_shown && self.last.as_ref().is_some_and(is_same) {
                return;
            }
            self.last = Some((Instant::now(), place, traces.clone()));
            let orders = self.orders.get_or_insert_with(|| {
                let (orders, received) = channel();
                thread::spawn(move || run(&received));
                orders
            });
            self.is_shown = orders.send(Order::Show(place, traces)).is_ok();
            if !self.is_shown {
                self.orders = None;
            }
        }

        pub fn hide(&mut self) {
            self.last = None;
            if std::mem::take(&mut self.is_shown)
                && let Some(orders) = &self.orders
            {
                let _ = orders.send(Order::Hide);
            }
        }
    }

    unsafe extern "system" fn answer(
        window: HWND,
        message: u32,
        wide: WPARAM,
        long: LPARAM,
    ) -> LRESULT {
        // SAFETY: repassa ao sistema o que ele mandou.
        unsafe { DefWindowProcW(window, message, wide, long) }
    }

    /// Os pixels, do tamanho da área.
    struct Canvas {
        dc: HDC,
        bitmap: HBITMAP,
        pixels: *mut u32,
        size: (i32, i32),
    }

    impl Canvas {
        fn new((width, height): (i32, i32)) -> Option<Self> {
            let header = BITMAPINFOHEADER {
                biSize: u32::try_from(size_of::<BITMAPINFOHEADER>()).ok()?,
                biWidth: width,
                // Negativa: a primeira linha é a de cima.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            };
            let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let mut pixels: *mut c_void = std::ptr::null_mut();
            // SAFETY: a estrutura descreve a imagem, e os dois são soltos em `drop`.
            unsafe {
                let dc = CreateCompatibleDC(None);
                let made = CreateDIBSection(
                    Some(dc),
                    &raw const info,
                    DIB_RGB_COLORS,
                    &raw mut pixels,
                    None,
                    0,
                );
                let Ok(bitmap) = made else {
                    let _ = DeleteDC(dc);
                    return None;
                };
                SelectObject(dc, bitmap.into());
                Some(Self { dc, bitmap, pixels: pixels.cast(), size: (width, height) })
            }
        }

        fn pixels(&mut self) -> &mut [u32] {
            let len = usize::try_from(self.size.0 * self.size.1).unwrap_or(0);
            // SAFETY: a imagem tem quatro bytes por pixel, e vive enquanto `self` viver.
            unsafe { std::slice::from_raw_parts_mut(self.pixels, len) }
        }
    }

    impl Drop for Canvas {
        fn drop(&mut self) {
            // SAFETY: os dois são daqui, e ninguém mais os usa.
            unsafe {
                let _ = DeleteDC(self.dc);
                let _ = DeleteObject(self.bitmap.into());
            }
        }
    }

    fn open() -> Option<HWND> {
        let class = w!("NekoyobuDesenho");
        let styles =
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        // SAFETY: os textos vivem para sempre. Registrar de novo só falha.
        unsafe {
            let new =
                WNDCLASSW { lpfnWndProc: Some(answer), lpszClassName: class, ..Default::default() };
            RegisterClassW(&raw const new);
            let window = CreateWindowExW(
                styles,
                class,
                w!(""),
                WS_POPUP,
                0,
                0,
                1,
                1,
                None,
                None,
                None,
                None,
            );
            let window = window.ok()?;
            // Quem recebe a minha tela já vê os traços no vídeo dele.
            let _ = SetWindowDisplayAffinity(window, WDA_EXCLUDEFROMCAPTURE);
            Some(window)
        }
    }

    /// Cuida da janela até ninguém mais desenhar por um tempo, ou o programa fechar.
    fn run(orders: &Receiver<Order>) {
        const TURN: std::time::Duration = std::time::Duration::from_millis(200);
        let Some(window) = open() else { return };
        let mut canvas: Option<Canvas> = None;
        loop {
            let mut order = match orders.recv_timeout(TURN) {
                Ok(order) => Some(order),
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            };
            // Só a última importa.
            while let Ok(newer) = orders.try_recv() {
                order = Some(newer);
            }
            match order {
                Some(Order::Show(place, traces)) => show(window, &mut canvas, place, &traces),
                Some(Order::Hide) => {
                    canvas = None;
                    // SAFETY: a janela é daqui.
                    let _ = unsafe { ShowWindow(window, SW_HIDE) };
                }
                None => {}
            }
            let mut message = MSG::default();
            // SAFETY: a janela é desta thread, que lê as mensagens dela.
            unsafe {
                while PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&raw const message);
                }
            }
        }
        // SAFETY: a janela é desta thread.
        let _ = unsafe { DestroyWindow(window) };
    }

    fn show(window: HWND, canvas: &mut Option<Canvas>, place: Place, traces: &[Trace]) {
        let [left, top, right, bottom] = place;
        let size = (right - left, bottom - top);
        // Uma medida absurda pediria uma memória enorme.
        if !(1..=16_384).contains(&size.0) || !(1..=16_384).contains(&size.1) {
            return;
        }
        if canvas.as_ref().is_none_or(|canvas| canvas.size != size) {
            *canvas = Canvas::new(size);
        }
        let Some(canvas) = canvas else { return };
        let pixels = canvas.pixels();
        pixels.fill(0);
        paint(pixels, size, (left, top), traces);
        let (corner, zero) = (POINT { x: left, y: top }, POINT::default());
        let size = SIZE { cx: size.0, cy: size.1 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: tudo vive durante as chamadas, e a janela é desta thread.
        unsafe {
            let _ = UpdateLayeredWindow(
                window,
                None,
                Some(&raw const corner),
                Some(&raw const size),
                Some(canvas.dc),
                Some(&raw const zero),
                COLORREF(0),
                Some(&raw const blend),
                ULW_ALPHA,
            );
            let how = SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, how);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trace_covers_its_line_and_nothing_else() {
        let mut pixels = vec![0_u32; 100 * 60];
        let trace =
            Trace { color: [255, 0, 0], alpha: 1.0, points: vec![(110.0, 30.0), (190.0, 30.0)] };
        paint(&mut pixels, (100, 60), (100, 0), std::slice::from_ref(&trace));
        assert_eq!(pixels[30 * 100 + 50], 0xFFFF_0000);
        assert_eq!((pixels[10 * 100 + 50], pixels[30 * 100 + 1]), (0, 0));
        // Fora da área, e com a metade da força.
        let far = Trace { points: vec![(-500.0, -500.0), (900.0, 900.0)], ..trace.clone() };
        paint(&mut pixels, (100, 60), (0, 0), &[far]);
        let mut pixels = vec![0_u32; 100 * 60];
        paint(&mut pixels, (100, 60), (100, 0), &[Trace { alpha: 0.5, ..trace }]);
        assert_eq!(pixels[30 * 100 + 50], 0x7F7F_0000);
    }
}
