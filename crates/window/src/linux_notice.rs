//! Avisos do ambiente da pessoa, pelo serviço que todos eles têm: `org.freedesktop.Notifications`.

use std::collections::HashMap;
use std::future::poll_fn;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};

use zbus::export::futures_core::Stream;
use zbus::{Connection, Proxy, Structure, Variant};

use crate::TrayEvent;

const LOGO: &[u8] = include_bytes!("../../../assets/brand/icone-64.png");
const PLACE: &str = "org.freedesktop.Notifications";
type Words = (String, String, Option<Vec<u8>>);

static LINE: Mutex<Option<Sender<Words>>> = Mutex::new(None);

/// Mostra um aviso do sistema, sem som, com uma foto em PNG ou o desenho do programa. Clicar nele chama
/// `send` com [`TrayEvent::Notice(0)`].
pub fn notify_system(title: &str, text: &str, photo: Option<Vec<u8>>, send: fn(TrayEvent)) {
    let mut line = LINE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut words = (title.to_owned(), text.to_owned(), photo);
    if let Some(open) = &*line {
        match open.send(words) {
            Ok(()) => return,
            // O serviço caiu: começa de novo.
            Err(lost) => words = lost.0,
        }
    }
    let (sender, received) = channel();
    let _ = sender.send(words);
    *line = Some(sender);
    drop(line);
    std::thread::spawn(move || {
        if let Err(error) = show_all(&received, send) {
            eprintln!("Avisos do sistema: {error}");
        }
    });
}

fn show_all(received: &Receiver<Words>, send: fn(TrayEvent)) -> zbus::Result<()> {
    let service = zbus::block_on(async {
        let bus = Connection::session().await?;
        Proxy::new_owned(bus, PLACE, "/org/freedesktop/Notifications", PLACE).await
    })?;
    let abilities: zbus::Result<Vec<String>> = zbus::block_on(service.call("GetCapabilities", &()));
    let reads_marks = abilities.is_ok_and(|all| all.iter().any(|it| it == "body-markup"));
    let last = Arc::new(AtomicU32::new(0));
    let mut clicks = zbus::block_on(service.receive_signal("ActionInvoked"))?;
    let theirs = last.clone();
    std::thread::spawn(move || {
        zbus::block_on(async {
            while let Some(click) = poll_fn(|it| Pin::new(&mut clicks).poll_next(it)).await {
                // Só o último leva a algum lugar. O serviço conta os cliques de todos os programas.
                if let Ok((id, _)) = click.body().deserialize::<(u32, String)>()
                    && id == theirs.load(Ordering::SeqCst)
                {
                    send(TrayEvent::Notice(0));
                }
            }
        });
    });
    for (title, text, photo) in received {
        let picture = photo.as_deref().and_then(picture).or_else(|| picture(LOGO));
        let text = if reads_marks { plain(&text) } else { text };
        let mut hints = HashMap::from([
            ("suppress-sound", Variant::from(true)),
            ("desktop-entry", Variant::from("nekoyobu")),
            ("category", Variant::from("im.received")),
        ]);
        if let Some(picture) = picture {
            hints.insert("image-data", Variant::from(picture));
        }
        let actions = ["default", "Nekoyobu"].as_slice();
        let body = ("Nekoyobu", 0_u32, "nekoyobu", title, text, actions, hints, -1_i32);
        last.store(zbus::block_on(service.call("Notify", &body))?, Ordering::SeqCst);
    }
    Ok(())
}

/// O texto de alguém não vira negrito nem link.
fn plain(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// Largura, altura, bytes por linha, se é transparente, bits por cor, cores, e os pontos.
fn picture(png: &[u8]) -> Option<Structure<'static>> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().ok()?;
    let mut data = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut data).ok()?;
    data.truncate(info.buffer_size());
    let size = |side: u32| i32::try_from(side).ok();
    let (width, height) = (size(info.width)?, size(info.height)?);
    Some(Structure::from((width, height, width * 4, true, 8_i32, 4_i32, data)))
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicBool;
    use std::time::{Duration, Instant};

    use super::*;

    static CLICKED: AtomicBool = AtomicBool::new(false);
    static SEEN: Mutex<Vec<(String, String)>> = Mutex::new(Vec::new());

    /// Faz o papel do ambiente: mostra, e a pessoa clica.
    struct Desktop;

    #[zbus::interface(name = "org.freedesktop.Notifications")]
    impl Desktop {
        fn get_capabilities(&self) -> Vec<String> {
            vec!["body".into(), "body-markup".into(), "actions".into()]
        }

        #[allow(clippy::too_many_arguments)] // O serviço é assim.
        async fn notify(
            &self,
            _name: String,
            _replaces: u32,
            _icon: String,
            title: String,
            text: String,
            actions: Vec<String>,
            hints: HashMap<String, zbus::OwnedVariant>,
            _lasts: i32,
            #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
        ) -> u32 {
            assert!(actions[0] == "default" && hints.contains_key("image-data"));
            SEEN.lock().unwrap().push((title, text));
            let emitter = emitter.to_owned();
            std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(300));
                zbus::block_on(Self::action_invoked(&emitter, 7, "default")).unwrap();
            });
            7
        }

        #[zbus(signal)]
        async fn action_invoked(
            emitter: &zbus::object_server::SignalEmitter<'_>,
            id: u32,
            key: &str,
        ) -> zbus::Result<()>;
    }

    /// Precisa de um barramento só dele: `dbus-run-session`.
    #[test]
    #[ignore = "mexe nos avisos do ambiente"]
    fn a_notice_on_linux_shows_and_is_clicked() {
        let _desktop = zbus::block_on(async {
            zbus::connection::Builder::session()
                .name(PLACE)
                .serve_at("/org/freedesktop/Notifications", Desktop)
                .build()
                .await
        })
        .unwrap();
        notify_system("Leo", "a <b>&</b> c", Some(LOGO.to_vec()), |event| {
            assert_eq!(event, TrayEvent::Notice(0));
            CLICKED.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        while !CLICKED.load(Ordering::SeqCst) {
            assert!(start.elapsed() < Duration::from_secs(10), "ninguém clicou");
            std::thread::sleep(Duration::from_millis(20));
        }
        let seen = SEEN.lock().unwrap().clone();
        assert_eq!(seen, [("Leo".to_owned(), "a &lt;b&gt;&amp;&lt;/b&gt; c".to_owned())]);
    }
}
