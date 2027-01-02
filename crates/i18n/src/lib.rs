//! Textos da interface nos três idiomas do Nekoyobu.
//!
//! Cada idioma fica no próprio arquivo e preenche a mesma estrutura [`Texts`].
//! Se faltar uma tradução, o programa não compila.

mod en;
mod es;
mod language;
mod ptbr;
mod texts;

pub use language::Language;
pub use texts::{
    AboutTexts, ActionTexts, CameraTexts, ChatTexts, CrashTexts, CueTexts, DangerTexts, DeedTexts,
    EndTexts, FileTexts, FriendTexts, GuideTexts, HomeTexts, HubTexts, JusticeTexts, KeyTexts,
    LobbyTexts, MedalTexts, MoodTexts, OrderTexts, OverlayTexts, PickerTexts, PrefsTexts,
    ProfileTexts, RadioTexts, RoomTexts, SafetyTexts, SettingsTexts, ShareTexts, StaffTexts, Texts,
    TrayTexts, UpdateTexts, VaultTexts,
};
