//! Avisos na Central de Notificações. O sistema pergunta à pessoa se pode, na primeira vez.
#![allow(unsafe_code)] // Objetos da Apple.

use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_foundation::{NSArray, NSBundle, NSError, NSObject, NSString, NSURL};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotificationAttachment,
    UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

use crate::TrayEvent;

define_class!(
    // SAFETY: a classe de cima não pede nada, e esta não tem `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "NekoyobuAvisos"]
    #[ivars = fn(TrayEvent)]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl UNUserNotificationCenterDelegate for Listener {
        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn clicked(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            (self.ivars())(TrayEvent::Notice(0));
            done.call(());
        }
    }
);

thread_local! {
    /// A central não segura quem a ouve.
    static LISTENER: RefCell<Option<Retained<Listener>>> = const { RefCell::new(None) };
}

static NUMBER: AtomicU64 = AtomicU64::new(0);

/// O sistema só aceita um arquivo, e o leva daqui.
fn attach(photo: &[u8], name: &str) -> Option<Retained<UNNotificationAttachment>> {
    let path = std::env::temp_dir().join(format!("nekoyobu-{}-{name}.png", std::process::id()));
    std::fs::write(&path, photo).ok()?;
    let place = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    // SAFETY: sem opções, não há nada do tipo errado.
    let made = unsafe {
        UNNotificationAttachment::attachmentWithIdentifier_URL_options_error(
            &NSString::from_str("foto"),
            &place,
            None,
        )
    };
    if made.is_err() {
        let _ = std::fs::remove_file(path);
    }
    made.ok()
}

/// Mostra um aviso do sistema, sem som, com uma foto em PNG. Clicar nele chama `send` com [`TrayEvent::Notice(0)`]. Só na thread da
/// janela.
pub fn notify_system(title: &str, text: &str, photo: Option<Vec<u8>>, send: fn(TrayEvent)) {
    // Fora de um .app, a central derruba o programa.
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    LISTENER.with_borrow_mut(|listener| {
        if listener.is_none() {
            let new = Listener::alloc().set_ivars(send);
            // SAFETY: o começo comum de um objeto.
            let new: Retained<Listener> = unsafe { msg_send![super(new), init] };
            center.setDelegate(Some(ProtocolObject::from_ref(&*new)));
            *listener = Some(new);
        }
    });
    let (title, text) = (title.to_owned(), text.to_owned());
    // Já respondida, a pergunta não aparece de novo.
    let answered = RcBlock::new(move |allowed: Bool, _: *mut NSError| {
        if !allowed.as_bool() {
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&title));
        content.setBody(&NSString::from_str(&text));
        let name = format!("mensagem-{}", NUMBER.fetch_add(1, Ordering::Relaxed));
        if let Some(photo) = photo.as_deref().and_then(|photo| attach(photo, &name)) {
            content.setAttachments(&NSArray::from_retained_slice(&[photo]));
        }
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&name),
            &content,
            None,
        );
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(&request, None);
    });
    center.requestAuthorizationWithOptions_completionHandler(
        UNAuthorizationOptions::Alert,
        &answered,
    );
}
