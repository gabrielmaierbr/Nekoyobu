//! O aviso novo do Windows, com a foto de quem escreveu. Se ela for um GIF, ela se mexe.
#![allow(unsafe_code)] // Grava no registro o nome e o ícone do programa.

use std::collections::VecDeque;
use std::fmt::Write as _;
use std::path::Path;
use std::sync::{Mutex, OnceLock, PoisonError};

use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{
    NotificationSetting, ToastFailedEventArgs, ToastNotification, ToastNotificationManager,
};
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_SZ, RegSetKeyValueW};
use windows::core::{HSTRING, IInspectable, Result};

use crate::TrayEvent;

/// Como o Windows conhece quem avisa.
const NAME: &str = "Nekoyobu";
const ICON: &[u8] = include_bytes!("../../../assets/brand/icone-64.png");
/// Quantos avisos ainda respondem a um clique, na central do Windows.
const KEPT: usize = 30;

static SHOWN: Mutex<VecDeque<ToastNotification>> = Mutex::new(VecDeque::new());

fn kept() -> std::sync::MutexGuard<'static, VecDeque<ToastNotification>> {
    SHOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn escaped(text: &str) -> String {
    let mut all = String::with_capacity(text.len());
    for letter in text.chars() {
        match letter {
            '&' => all.push_str("&amp;"),
            '<' => all.push_str("&lt;"),
            '>' => all.push_str("&gt;"),
            '"' => all.push_str("&quot;"),
            '\'' => all.push_str("&apos;"),
            // O XML não aceita estas, nem escritas de outro jeito.
            '\u{fffe}' | '\u{ffff}' => {}
            letter if letter.is_control() => all.push(' '),
            letter => all.push(letter),
        }
    }
    all
}

/// Um arquivo, como o Windows o quer.
fn address(path: &Path) -> String {
    let mut all = "file:///".to_owned();
    for byte in path.to_string_lossy().replace('\\', "/").bytes() {
        if byte.is_ascii_alphanumeric() || b"/:-._~".contains(&byte) {
            all.push(byte.into());
        } else {
            let _ = write!(all, "%{byte:02X}");
        }
    }
    all
}

fn written(title: &str, text: &str, picture: Option<&Path>) -> String {
    let picture = picture.map_or_else(String::new, |path| {
        format!("<image placement=\"appLogoOverride\" src=\"{}\"/>", escaped(&address(path)))
    });
    let (title, text) = (escaped(title), escaped(text));
    format!(
        "<toast><visual><binding template=\"ToastGeneric\"><text hint-maxLines=\"1\">{title}</text>\
         <text>{text}</text>{picture}</binding></visual><audio silent=\"true\"/></toast>"
    )
}

/// Diz ao Windows o nome e o ícone de quem avisa. Sem isto, ele não mostra o aviso.
fn introduce(folder: &Path) -> bool {
    static IS_KNOWN: OnceLock<bool> = OnceLock::new();
    *IS_KNOWN.get_or_init(|| {
        let icon = folder.join("programa.png");
        if std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&icon, ICON)).is_err() {
            return false;
        }
        let place = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{NAME}"));
        let put = |name: &str, value: &str| {
            let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
            let size = u32::try_from(size_of_val(&value[..])).unwrap_or(0);
            // SAFETY: os textos vivem durante a chamada, e `size` é o tamanho do valor em bytes.
            let done = unsafe {
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    &place,
                    &HSTRING::from(name),
                    REG_SZ.0,
                    Some(value.as_ptr().cast()),
                    size,
                )
            };
            done.is_ok()
        };
        put("DisplayName", NAME) && put("IconUri", &icon.to_string_lossy())
    })
}

/// Mostra um aviso, sem som. Clicar nele manda [`TrayEvent::Notice`] com este número. `folder`: onde fica o ícone do
/// programa. `failed` é chamada se o Windows não conseguir mostrá-lo.
///
/// # Errors
/// Quando este Windows não tem o aviso novo.
pub fn show_toast(
    (title, text): (&str, &str),
    picture: Option<&Path>,
    (number, folder): (u64, &Path),
    send: fn(TrayEvent),
    failed: impl Fn() + Send + Sync + 'static,
) -> Result<()> {
    if !introduce(folder) {
        return Err(windows::core::Error::empty());
    }
    let page = XmlDocument::new()?;
    page.LoadXml(&HSTRING::from(written(title, text, picture)))?;
    let toast = ToastNotification::CreateToastNotification(&page)?;
    toast.Activated(&TypedEventHandler::<ToastNotification, IInspectable>::new(move |_, _| {
        send(TrayEvent::Notice(number));
        Ok(())
    }))?;
    toast.Failed(&TypedEventHandler::<ToastNotification, ToastFailedEventArgs>::new(
        move |_, _| {
            failed();
            Ok(())
        },
    ))?;
    let notifier = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(NAME))?;
    // A pessoa os desligou no Windows: não é uma falha, e o aviso antigo seria um jeito de passar por cima.
    let is_off = |it| it != NotificationSetting::Enabled;
    if notifier.Setting().is_ok_and(is_off) {
        return Ok(());
    }
    notifier.Show(&toast)?;
    let mut kept = kept();
    kept.push_back(toast);
    let over = kept.len().saturating_sub(KEPT);
    kept.drain(..over);
    Ok(())
}

/// Tira os avisos deste programa da central. Os de quando ele esteve aberto antes já não levam a lugar nenhum.
pub fn clear_toasts() {
    kept().clear();
    if let Ok(history) = ToastNotificationManager::History() {
        let _ = history.ClearWithId(&HSTRING::from(NAME));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_someone_writes_never_becomes_part_of_the_notice() {
        let path = Path::new("C:\\Usuários\\Zé & Cia\\foto 1.gif");
        let page = written("<b>\"Leo\"</b>", "a & b\u{1}\u{ffff}'", Some(path));
        let xml = XmlDocument::new().unwrap();
        xml.LoadXml(&HSTRING::from(&page)).unwrap();
        let texts = xml.GetElementsByTagName(&HSTRING::from("text")).unwrap();
        let text = |at| texts.Item(at).unwrap().InnerText().unwrap().to_string();
        assert_eq!(
            (texts.Length().unwrap(), text(0), text(1)),
            (2, "<b>\"Leo\"</b>".into(), "a & b '".into())
        );
        assert!(
            page.contains("file:///C:/Usu%C3%A1rios/Z%C3%A9%20%26%20Cia/foto%201.gif"),
            "{page}"
        );
        assert!(!written("a", "b", None).contains("<image"));
    }
}
