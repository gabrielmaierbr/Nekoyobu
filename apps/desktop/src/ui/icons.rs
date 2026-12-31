//! Ícones de traço, todos na mesma grade de 24.

use iced::Theme;
use iced::widget::{Svg, svg};

use super::theme::{self, Pick};

macro_rules! icons {
    ($($name:ident => $shape:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Icon { $($name),+ }

        impl Icon {
            const fn source(self) -> &'static [u8] {
                match self {
                    $(Self::$name => concat!(
                        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"##,
                        $shape,
                        "</svg>"
                    ).as_bytes()),+
                }
            }
        }
    };
}

icons! {
    Words => r#"<rect x="2" y="4" width="20" height="16" rx="2"/><path d="M6 12h4M13 12h5M6 16h7M16 16h2"/>"#,
    Bell => r#"<path d="M18 8A6 6 0 0 0 6 8c0 7-3 9-3 9h18s-3-2-3-9M13.73 21a2 2 0 0 1-3.46 0"/>"#,
    BellOff => r#"<path d="M13.73 21a2 2 0 0 1-3.46 0M18.63 13A17.9 17.9 0 0 1 18 8M6.26 6.26A5.9 5.9 0 0 0 6 8c0 7-3 9-3 9h14M18 8a6 6 0 0 0-9.33-5M1 1l22 22"/>"#,
    Game => r#"<path d="M17.3 5H6.7a4 4 0 0 0-4 3.6C2.6 9.4 2 14.5 2 16a3 3 0 0 0 3 3c1 0 1.5-.5 2-1l1.4-1.4a2 2 0 0 1 1.4-.6h4.4a2 2 0 0 1 1.4.6L17 18c.5.5 1 1 2 1a3 3 0 0 0 3-3c0-1.5-.6-6.6-.7-7.4A4 4 0 0 0 17.3 5zM6 11h4M8 9v4M15.5 12.5h.01M18 10h.01"/>"#,
    Back => r#"<path d="M19 12H5M12 19l-7-7 7-7"/>"#,
    CameraOff => r#"<path d="M16 16v1a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2h2m5.66 0H14a2 2 0 0 1 2 2v3.34l1 1L23 7v10"/><path d="M1 1l22 22"/>"#,
    Photo => r#"<path d="M23 19a2 2 0 0 1-2 2H3a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4l2-3h6l2 3h4a2 2 0 0 1 2 2z"/><circle cx="12" cy="13" r="4"/>"#,
    Camera => r#"<path d="M23 7l-7 5 7 5V7z"/><rect x="1" y="5" width="15" height="14" rx="2"/>"#,
    Chat => r#"<path d="M21 15a2 2 0 0 1-2 2H7l-4 4V5a2 2 0 0 1 2-2h14a2 2 0 0 1 2 2z"/>"#,
    Check => r#"<path d="M20 6 9 17l-5-5"/>"#,
    ScreenOff => r#"<path d="M17 17H4a2 2 0 0 1-2-2V5c0-.6.3-1.200.7-1.500M8 3h12a2 2 0 0 1 2 2v10c0 .5-.2 1-.5 1.300M8 21h8M12 17v4M2 1.500l20 20"/>"#,
    ChevronDown => r#"<path d="M6 9l6 6 6-6"/>"#,
    ChevronUp => r#"<path d="M18 15l-6-6-6 6"/>"#,
    Clip => r#"<path d="M21.44 11.05l-9.19 9.19a6 6 0 0 1-8.49-8.49l9.19-9.19a4 4 0 0 1 5.66 5.66l-9.2 9.19a2 2 0 0 1-2.83-2.83l8.49-8.48"/>"#,
    Close => r#"<path d="M3 3l18 18M21 3 3 21"/>"#,
    Crop => r#"<path d="M6 2v14a2 2 0 0 0 2 2h14M18 22V8a2 2 0 0 0-2-2H2"/>"#,
    Copy => r#"<rect x="9" y="9" width="12" height="12" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/>"#,
    Paste => r#"<path d="M16 4h2a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2h2"/><rect x="8" y="2" width="8" height="4" rx="1"/><path d="M12 10v7M9 14l3 3 3-3"/>"#,
    Download => r#"<path d="M12 3v12M6.5 10 12 15.5 17.5 10M4 20.5h16"/>"#,
    Expand => r#"<path d="M15 3h6v6M9 21H3v-6M21 3l-7 7M3 21l7-7"/>"#,
    Enter => r#"<path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4M10 17l5-5-5-5M15 12H3"/>"#,
    HangUp => r#"<path transform="rotate(135 12 12)" d="M22 16.92v3a2 2 0 0 1-2.18 2 19.79 19.79 0 0 1-8.63-3.07 19.5 19.5 0 0 1-6-6 19.79 19.79 0 0 1-3.07-8.67A2 2 0 0 1 4.11 2h3a2 2 0 0 1 2 1.72 12.84 12.84 0 0 0 .7 2.81 2 2 0 0 1-.45 2.11L8.09 9.91a16 16 0 0 0 6 6l1.27-1.27a2 2 0 0 1 2.11-.45 12.84 12.84 0 0 0 2.81.7A2 2 0 0 1 22 16.92z"/>"#,
    Eye => r#"<path d="M1.5 12S5.5 4.5 12 4.5 22.5 12 22.5 12 18.5 19.5 12 19.5 1.5 12 1.5 12z"/><circle cx="12" cy="12" r="3.2"/>"#,
    EyeOff => r#"<path d="M9.9 4.7A10 10 0 0 1 12 4.5c6.5 0 10.5 7.5 10.5 7.5a19 19 0 0 1-2.7 3.6M6.3 6.3A18 18 0 0 0 1.5 12S5.5 19.5 12 19.5a10 10 0 0 0 5.2-1.5M9.7 9.7a3.2 3.2 0 0 0 4.6 4.6M2 2l20 20"/>"#,
    File => r#"<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8z"/><path d="M14 2v6h6"/>"#,
    Folder => r#"<path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/><path d="M12 11v6M9 14h6"/>"#,
    Files => r#"<path d="M22 19a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h5l2 3h9a2 2 0 0 1 2 2z"/><path d="M2 10h20"/>"#,
    Forward => r#"<path d="M9 5l7 7-7 7"/>"#,
    Forbidden => r#"<circle cx="12" cy="12" r="10"/><path d="M4.93 4.93l14.14 14.14"/>"#,
    Gear => r#"<circle cx="12" cy="12" r="3"/><path d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 0 1-4 0v-.09A1.65 1.65 0 0 0 9 19.4a1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 0 1 0-4h.09A1.65 1.65 0 0 0 4.6 9a1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33H9a1.65 1.65 0 0 0 1-1.51V3a2 2 0 0 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82V9a1.65 1.65 0 0 0 1.51 1H21a2 2 0 0 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"/>"#,
    // O fundo cheio, e o desenho vazado nele: a cor é uma só.
    Spotify => r##"<mask id="m"><path stroke="none" fill="#fff" d="M0 0h24v24H0z"/><path stroke="#000" stroke-width="1.7" d="M6.7 9.3c3.7-1.1 7.7-.7 11 1.2M7.3 12.5c3-.9 6.3-.5 9.1 1.1M7.9 15.5c2.4-.6 4.9-.3 7.1.9"/></mask><circle cx="12" cy="12" r="10.5" stroke="none" fill="#fff" mask="url(#m)"/>"##,
    YtMusic => r##"<mask id="m"><path stroke="none" fill="#fff" d="M0 0h24v24H0z"/><circle cx="12" cy="12" r="6" stroke="#000" stroke-width="1.4"/><path stroke="none" fill="#000" d="M10.2 8.9l5.2 3.1-5.2 3.1z"/></mask><circle cx="12" cy="12" r="10.5" stroke="none" fill="#fff" mask="url(#m)"/>"##,
    Clock => r#"<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3.5 2"/>"#,
    Moment => r#"<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M20 4 8.1 15.9M14.5 14.5 20 20M8.1 8.1 12 12"/>"#,
    Moon => r#"<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>"#,
    Bot => r#"<rect x="4" y="8" width="16" height="12" rx="3"/><path d="M12 4v4M9 13h.01M15 13h.01M9.5 16.5h5"/><path d="M12 3.5h.01" stroke-width="3"/>"#,
    Aa => r#"<path d="M2 18 7 6l5 12M3.8 14h6.4"/><circle cx="17.5" cy="14.5" r="3.5"/><path d="M21 11v7"/>"#,
    Servers => r#"<rect x="3" y="4" width="18" height="7" rx="1.500"/><rect x="3" y="13" width="18" height="7" rx="1.500"/><path d="M6.500 7.500h.01M6.500 16.500h.01M10 7.500h3M10 16.500h3"/>"#,
    Log => r#"<path d="M11 18H8l-4 3.500V5a2 2 0 0 1 2-2h12a2 2 0 0 1 2 2v4M8 7.500h8M8 11.500h3"/><circle cx="17" cy="16" r="4.500"/><path d="M17 14v2l1.300 1"/>"#,
    Leap => r#"<path d="M7 17 17 7M9 7h8v8"/>"#,
    Power => r#"<path d="M12 2.500v9M18 6.500a8.500 8.500 0 1 1-12 0"/>"#,
    Wave => r#"<path d="M3 10v4M7.500 6.500v11M12 3v18M16.500 7.500v9M21 10v4"/>"#,
    Phone => r#"<path d="M22 16.9v3a2 2 0 0 1-2.2 2 19.8 19.8 0 0 1-8.6-3.1 19.5 19.5 0 0 1-6-6A19.8 19.8 0 0 1 2.1 4.2 2 2 0 0 1 4.1 2h3a2 2 0 0 1 2 1.7c.1 1 .4 1.9.7 2.8a2 2 0 0 1-.5 2.1L8.1 9.9a16 16 0 0 0 6 6l1.3-1.3a2 2 0 0 1 2.1-.4c.9.3 1.8.5 2.8.7a2 2 0 0 1 1.7 2z"/>"#,
    Alert => r#"<path d="M7.9 2h8.2L22 7.9v8.2L16.1 22H7.9L2 16.1V7.9zM12 7.5v5M12 16.5h.01"/>"#,
    Shield => r#"<path d="M12 2.5 4 5.5v6c0 5 3.4 8.6 8 10 4.6-1.4 8-5 8-10v-6z"/>"#,
    Star => r#"<path d="M12 2.5l2.94 5.96 6.58.96-4.76 4.64 1.12 6.55L12 17.52l-5.88 3.09 1.12-6.55L2.48 9.42l6.58-.96z"/>"#,
    Heart => r#"<path d="M20.84 4.61a5.5 5.5 0 0 0-7.78 0L12 5.67l-1.06-1.06a5.5 5.5 0 0 0-7.78 7.78L12 21.23l8.84-8.84a5.5 5.5 0 0 0 0-7.78z"/>"#,
    Grip => r#"<path stroke-width="3" d="M9 5h.01M9 12h.01M9 19h.01M15 5h.01M15 12h.01M15 19h.01"/>"#,
    Headphones => r#"<path d="M3 18v-6a9 9 0 0 1 18 0v6"/><path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z"/>"#,
    HeadphonesOff => r#"<path d="M1 1l22 22M3 18v-6a9 9 0 0 1 15.2-6.5M21 12v6"/><path d="M21 19a2 2 0 0 1-2 2h-1a2 2 0 0 1-2-2v-3a2 2 0 0 1 2-2h3zM3 19a2 2 0 0 0 2 2h1a2 2 0 0 0 2-2v-3a2 2 0 0 0-2-2H3z"/>"#,
    Keyboard => r#"<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.01M10 9h.01M14 9h.01M18 9h.01M6 13h.01M18 13h.01M9 15h6"/>"#,
    Lock => r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/>"#,
    Tag => r#"<path d="M20.6 13.4 13.4 20.6a2 2 0 0 1-2.8 0L3 13V3h10l7.6 7.6a2 2 0 0 1 0 2.8z"/><path d="M7.5 7.5h.01"/>"#,
    Link => r#"<path d="M10 13a5 5 0 0 0 7.54.54l3-3a5 5 0 0 0-7.07-7.07l-1.72 1.71"/><path d="M14 11a5 5 0 0 0-7.54-.54l-3 3a5 5 0 0 0 7.07 7.07l1.71-1.71"/>"#,
    Maximize => r#"<rect x="3" y="3" width="18" height="18" rx="2"/>"#,
    Mic => r#"<path d="M12 1a3 3 0 0 0-3 3v8a3 3 0 0 0 6 0V4a3 3 0 0 0-3-3z"/><path d="M19 10v2a7 7 0 0 1-14 0v-2M12 19v4M8 23h8"/>"#,
    Minimize => r#"<path d="M2 12h20"/>"#,
    MicOff => r#"<path d="M1 1l22 22M9 9v3a3 3 0 0 0 5.12 2.12M15 9.34V4a3 3 0 0 0-5.94-.6"/><path d="M17 16.95A7 7 0 0 1 5 12v-2m14 0v2a7 7 0 0 1-.11 1.23M12 19v4M8 23h8"/>"#,
    More => r#"<path stroke-width="3" d="M5 12h.01M12 12h.01M19 12h.01"/>"#,
    Outside => r#"<path d="M14 3h7v7M21 3l-9.5 9.5M18 14v5a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h5"/>"#,
    Picture => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><circle cx="8.5" cy="9.5" r="1.6"/><path d="M21 16l-5-5-9 9"/>"#,
    Pause => r#"<path stroke-width="4" d="M8 5.5v13M16 5.5v13"/>"#,
    Play => r##"<path fill="#fff" d="M8 5l11 7-11 7z"/>"##,
    People => r#"<path d="M17 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="9" cy="7" r="4"/><path d="M23 21v-2a4 4 0 0 0-3-3.87M16 3.13a4 4 0 0 1 0 7.75"/>"#,
    Pin => r#"<path d="M9 3h6l-1 7 4 3v2H6v-2l4-3zM12 15v6"/>"#,
    Poll => r#"<path stroke-width="3" d="M5 20v-7M12 20V4M19 20v-10"/>"#,
    Reply => r#"<path d="M9 14 4 9l5-5"/><path d="M4 9h9a7 7 0 0 1 7 7v4"/>"#,
    Music => r#"<path d="M9 18V5l11-2v13"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>"#,
    Pencil => r#"<path d="M17 3a2.83 2.83 0 0 1 4 4L7.5 20.5 2 22l1.5-5.5z"/>"#,
    Speaking => r#"<circle cx="9" cy="8" r="4"/><path d="M2 21v-1a5 5 0 0 1 5-5h4a5 5 0 0 1 5 5v1M17 5.5a5 5 0 0 1 0 5M20 3a9.5 9.5 0 0 1 0 10"/>"#,
    Badge => r#"<rect x="2" y="4" width="20" height="16" rx="2.5"/><circle cx="8.5" cy="10.2" r="2.3"/><path d="M4.8 16.6a3.8 3.8 0 0 1 7.4 0M15.5 9.5h3M15.5 13.5h3"/>"#,
    Person => r#"<path d="M20 21v-2a4 4 0 0 0-4-4H8a4 4 0 0 0-4 4v2"/><circle cx="12" cy="7" r="4"/>"#,
    Plus => r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v8M8 12h8"/>"#,
    Pulse => r#"<path d="M22 12h-4l-3 9L9 3l-3 9H2"/>"#,
    Refresh => r#"<path d="M21 4v6h-6M3 20v-6h6"/><path d="M20.5 10A9 9 0 0 0 5.6 6.2L3 9M3.5 14a9 9 0 0 0 14.9 3.8L21 15"/>"#,
    Restore => r#"<rect x="2" y="7" width="15" height="15" rx="2"/><path d="M7 7V4a2 2 0 0 1 2-2h11a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2h-3"/>"#,
    Friend => r#"<path d="M16 21v-2a4 4 0 0 0-4-4H5a4 4 0 0 0-4 4v2"/><circle cx="8.5" cy="7" r="4"/><path d="M20 8v6M23 11h-6"/>"#,
    Sidebar => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M9.5 4v16"/>"#,
    Float => r#"<path d="M21 10V5a2 2 0 0 0-2-2H5a2 2 0 0 0-2 2v12a2 2 0 0 0 2 2h4"/><rect x="12" y="13" width="9" height="7" rx="1.5"/>"#,
    Film => r#"<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 5v14M17 5v14M3 9.7h4M3 14.3h4M17 9.7h4M17 14.3h4"/>"#,
    Search => r#"<circle cx="10.5" cy="10.5" r="7"/><path d="M20.5 20.5 15.6 15.6"/>"#,
    Home => r#"<path d="M3.5 11 12 3.5 20.5 11"/><path d="M5.5 9.5V20h13V9.5M9.5 20v-6h5v6"/>"#,
    Add => r#"<path d="M12 5v14M5 12h14"/>"#,
    Palette => r#"<path d="M12 2.5a9.5 9.5 0 1 0 0 19c1.7 0 2.4-1 2.4-2.1 0-1.5-1.5-1.7-1.5-3.1 0-1 .8-1.8 2-1.8h2.4a4.2 4.2 0 0 0 4.2-4.2C21.500 5.800 17.200 2.500 12 2.500z"/><path d="M7 11.500h.01M9.500 7.300h.01M14.500 7.300h.01"/>"#,
    Sliders => r#"<path d="M3 6h9M18 6h3M3 12h3M12 12h9M3 18h9M18 18h3"/><circle cx="15" cy="6" r="2.500"/><circle cx="9" cy="12" r="2.500"/><circle cx="15" cy="18" r="2.500"/>"#,
    Info => r#"<circle cx="12" cy="12" r="9.500"/><path d="M12 11v5.500M12 7.500h.01"/>"#,
    Mail => r#"<rect x="2.500" y="4.500" width="19" height="15" rx="2"/><path d="M3 6.500 12 13l9-6.500"/>"#,
    Trash => r#"<path d="M3.500 6h17M8.500 6V3.500h7V6M5.500 6l1 14.500h11l1-14.500M10 10.500v6M14 10.500v6"/>"#,
    Upload => r#"<path d="M12 15.500V3.500M6.500 9 12 3.500 17.500 9M4 15.500v5h16v-5"/>"#,
    Sparkles => r#"<path d="M10 4.500 12 10l5.500 2-5.500 2-2 5.500L8 14l-5.500-2L8 10zM18.500 2.500v5M16 5h5M19.500 17v4M17.500 19h4"/>"#,
    Window => r#"<rect x="2.500" y="4" width="19" height="16" rx="2"/><path d="M2.500 9h19M6 6.500h.01M9 6.500h.01"/>"#,
    History => r#"<path d="M3 4v5h5"/><path d="M3.500 9a9 9 0 1 1-.5 4M12 7.500V12l3 2"/>"#,
    Document => r#"<path d="M14 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8zM14 2v6h6M8 13h8M8 17h6"/>"#,
    Globe => r#"<circle cx="12" cy="12" r="9.500"/><path d="M2.500 12h19M12 2.500c5 5 5 14 0 19M12 2.500c-5 5-5 14 0 19"/>"#,
    Code => r#"<path d="M7.500 7 2.500 12l5 5M16.500 7l5 5-5 5M14 4.500l-4 15"/>"#,
    Flag => r#"<path d="M5 21.500v-18c4-2 7 2 14 0v10c-7 2-10-2-14 0"/>"#,
    Aside => r#"<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M15.500 4v16M7 12h5M10 9.500l2.500 2.500-2.500 2.500"/>"#,
    Hash => r#"<path d="M9.500 3.500 7 20.500M17 3.500l-2.500 17M4 9h16.500M3.500 15.500H20"/>"#,
    Onward => r#"<path d="M5 12h14M12 5l7 7-7 7"/>"#,
    Grid => r#"<path d="M3.5 3.5h7v7h-7zM13.5 3.5h7v7h-7zM3.5 13.5h7v7h-7zM13.5 13.5h7v7h-7z"/>"#,
    Ticket => r#"<path d="M3 5.500h18v4.200a2.300 2.300 0 0 0 0 4.600v4.200H3v-4.200a2.300 2.300 0 0 0 0-4.600zM14.500 5.500v2.500M14.500 10.700v2.600M14.500 16v2.500"/>"#,
    Book => r#"<path d="M12 6C9.500 4 6 3.500 2 4.500v14.500c4-1 7.500-.5 10 1.500 2.500-2 6-2.500 10-1.500V4.500C18 3.500 14.500 4 12 6zM12 6v14.500"/>"#,
    Crown => r#"<path d="M2.500 7 7.500 11.500 12 4.500l4.500 7L21.500 7 19 17.500H5zM6 21h12"/>"#,
    Exit => r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4M16 17l5-5-5-5M21 12H9"/>"#,
    Queue => r#"<path d="M3 6h18M3 12h8M3 18h8M15.5 12.5v7l5.5-3.5z"/>"#,
    Verses => r#"<path d="M3 6h11M3 12h8M3 18h6M14 17.5V9.5l6.5-1.5v8"/><circle cx="12" cy="17.5" r="2"/><circle cx="18.5" cy="16" r="2"/>"#,
    Next => r#"<path d="M5 5l9 7-9 7zM19 5v14"/>"#,
    Previous => r#"<path d="M19 5l-9 7 9 7zM5 5v14"/>"#,
    Screen => r#"<rect x="2" y="3" width="20" height="14" rx="2"/><path d="M8 21h8M12 17v4"/>"#,
    Send => r#"<path d="M22 2 11 13M22 2l-7 20-4-9-9-4z"/>"#,
    Smile => r#"<circle cx="12" cy="12" r="10"/><path d="M8 14s1.5 2 4 2 4-2 4-2M9 9h.01M15 9h.01"/>"#,
    Inbox => r#"<path d="M22 12h-6l-2 3h-4l-2-3H2"/><path d="M5.5 5.1 2 12v6a2 2 0 0 0 2 2h16a2 2 0 0 0 2-2v-6l-3.5-6.9A2 2 0 0 0 16.8 4H7.2a2 2 0 0 0-1.7 1.1z"/>"#,
    Megaphone => r#"<path d="M3 11v3a1 1 0 0 0 1 1h3l8 4V6L7 10H4a1 1 0 0 0-1 1zM19 9a4 4 0 0 1 0 7M8 15v4a2 2 0 0 0 4 0v-2"/>"#,
    Sound => r#"<path d="M11 5 6 9H2v6h4l5 4z"/><path d="M15.54 8.46a5 5 0 0 1 0 7.07M18.5 5.5a9.2 9.2 0 0 1 0 13"/>"#,
    SoundOff => r#"<path d="M11 5 6 9H2v6h4l5 4zM23 9l-6 6M17 9l6 6"/>"#,
    Warning => r#"<path d="M10.29 3.86 1.82 18a2 2 0 0 0 1.71 3h16.94a2 2 0 0 0 1.71-3L13.71 3.86a2 2 0 0 0-3.42 0zM12 9v4M12 17h.01"/>"#,
}

impl Icon {
    pub fn handle(self) -> svg::Handle {
        svg::Handle::from_memory(self.source())
    }
}

/// O ícone em pontos RGBA desta cor, para o que o próprio sistema desenha.
#[cfg(windows)]
pub fn points(icon: Icon, side: u32, color: iced::Color) -> Vec<u8> {
    let [red, green, blue, _] = color.into_rgba8();
    let mut points = super::loader::paint(icon.source(), side).unwrap_or_default();
    for point in points.chunks_mut(4) {
        point[..3].copy_from_slice(&[red, green, blue]);
    }
    points
}

/// Quantas coisas há por ler, em uma bolha, em pontos RGBA. Só cabe um algarismo: acima de 9, `9+`.
#[cfg(windows)]
pub fn bubble(count: usize, side: u32) -> Vec<u8> {
    /// Cada algarismo em um traço só: o desenho não depende de fonte nenhuma.
    const DIGITS: [&str; 9] = [
        "M9.6 9.4 12.8 7V17",
        "M9 9.8A3 2.9 0 0 1 15 9.8C15 12.4 9 13.6 9 17H15.2",
        "M9 7H14.6L11.6 11C13.8 11 15.2 12.2 15.2 14A3.1 3 0 0 1 9 14.8",
        "M13.6 17V7L8.4 14.2H15.8",
        "M14.6 7H9.9L9.5 11.6C12.4 10.2 15.2 11.4 15.2 13.9A3.1 3.1 0 0 1 9 14.8",
        "M14.2 7.2C10.6 7.8 9 10.6 9 13.8A3 3.2 0 1 0 15 13.8A3 3 0 0 0 9 13.8",
        "M8.8 7H15.2L11.2 17",
        "M12 7A2.4 2.3 0 1 1 11.9 7M12 11.6A2.9 2.7 0 1 1 11.9 11.6",
        "M9.8 16.8C13.4 16.2 15 13.4 15 10.2A3 3.2 0 1 0 9 10.2A3 3 0 0 0 15 10.2",
    ];
    let c = theme::colors_of(theme::Tone::Dark);
    let hex = |color: iced::Color| {
        let [red, green, blue, _] = color.into_rgba8();
        format!("#{red:02x}{green:02x}{blue:02x}")
    };
    let digit = DIGITS[count.clamp(1, 9) - 1];
    let ink = if count > 9 {
        format!(
            r#"<path transform="translate(-4 0)" d="{digit}"/><path d="M14 12H20.4M17.2 8.8V15.2"/>"#
        )
    } else {
        format!(r#"<path transform="matrix(1.22 0 0 1.22 -2.64 -2.64)" d="{digit}"/>"#)
    };
    let (fill, pen) = (hex(c.notice), hex(c.on_notice));
    let drawing = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="11.5" fill="{fill}"/><g fill="none" stroke="{pen}" stroke-width="2.7" stroke-linecap="round" stroke-linejoin="round">{ink}</g></svg>"#
    );
    super::loader::paint(drawing.as_bytes(), side).unwrap_or_default()
}

pub fn icon<'a>(icon: Icon, size: f32, color: Pick) -> Svg<'a, Theme> {
    svg(icon.handle()).width(size).height(size).style(theme::icon(color))
}

/// Tamanho do gato no topo da janela, com ou sem o nome ao lado.
pub const CAT: f32 = 31.0;
/// No desenho da marca: quanto o gato foi reduzido, de quanto ele é, e onde o nome começa.
const DRAWN: f32 = 0.63 * 196.0;
const NAME: f32 = 121.0;
/// Do começo do gato ao começo do nome, no tamanho [`CAT`].
pub const CAT_TO_NAME: f32 = (NAME + 5.0) * CAT / DRAWN;

/// O nome da marca, sem o gato. É o mesmo desenho, visto a partir de onde o gato acaba: o gato fica à
/// parte, para não sair do lugar quando o nome some.
pub fn name<'a>(dark: bool) -> Svg<'a, Theme> {
    named(dark, 1.0)
}

/// O mesmo, tantas vezes maior.
pub fn named<'a>(dark: bool, times: f32) -> Svg<'a, Theme> {
    let (on_dark, on_light) = (
        include_bytes!("../../../../assets/brand/logo-fundo-escuro.svg"),
        include_bytes!("../../../../assets/brand/logo-fundo-claro.svg"),
    );
    let file: &[u8] = if dark { on_dark } else { on_light };
    let width = 554.0 - NAME;
    let file = String::from_utf8_lossy(file)
        .replacen("viewBox=\"0 0 554 112\"", &format!("viewBox=\"{NAME} 0 {width} 112\""), 1)
        .replacen("width=\"554\"", &format!("width=\"{width}\""), 1);
    let scale = times * CAT / DRAWN;
    svg(svg::Handle::from_memory(file.into_bytes())).height(112.0 * scale).width(width * scale)
}

/// Só o gato.
pub fn symbol<'a>(dark: bool, size: f32) -> Svg<'a, Theme> {
    let (on_dark, on_light) = (
        include_bytes!("../../../../assets/brand/simbolo-fundo-escuro.svg"),
        include_bytes!("../../../../assets/brand/simbolo-fundo-claro.svg"),
    );
    let file: &[u8] = if dark { on_dark } else { on_light };
    svg(svg::Handle::from_memory(file)).height(size).width(size)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    /// Cada número tem um desenho seu, e acima de 9 é sempre o mesmo. A folha fica em `target/telas`.
    #[test]
    fn every_count_has_its_bubble() {
        const SIDE: u32 = 32;
        let all: Vec<_> = (1..=10).map(|count| bubble(count, SIDE)).collect();
        for (index, one) in all.iter().enumerate() {
            assert_eq!(one.len(), (SIDE * SIDE * 4) as usize);
            assert!(all[..index].iter().all(|other| other != one), "{}", index + 1);
        }
        assert_eq!(bubble(10, SIDE), bubble(480, SIDE));
        let mut sheet = image::RgbaImage::new(SIDE * 10, SIDE);
        for (at, one) in (0..).zip(all) {
            let one = image::RgbaImage::from_raw(SIDE, SIDE, one).unwrap();
            image::imageops::replace(&mut sheet, &one, i64::from(at * SIDE), 0);
        }
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
        std::fs::create_dir_all(&folder).unwrap();
        sheet.save(folder.join("bolhas.png")).unwrap();
    }
}
