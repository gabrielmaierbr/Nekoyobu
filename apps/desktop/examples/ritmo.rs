//! Mede quantas vezes por segundo a janela é desenhada quando tudo pede para desenhar.
//!
//! `cargo run --release -p nekoyobu --example ritmo`. Mede a janela à vista, minimizada e
//! escondida, cinco segundos cada, e fecha.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Geometry};
use iced::widget::image::Handle;
use iced::{Element, Fill, Rectangle, Renderer, Subscription, Task, Theme, mouse, window};

static DRAWN: AtomicU32 = AtomicU32::new(0);
static TIMES: Mutex<Vec<Instant>> = Mutex::new(Vec::new());
const EACH: Duration = Duration::from_secs(5);

struct Meter {
    step: usize,
    since: Instant,
    turn: u32,
}

#[derive(Debug, Clone, Copy)]
enum Message {
    /// Como três telas a 60 quadros por segundo, cada uma na sua hora, e um pouco mais.
    Picture,
}

struct Spinner(u32);

impl canvas::Program<Message> for Spinner {
    type State = ();

    fn draw(
        &self,
        (): &(),
        renderer: &Renderer,
        _: &Theme,
        bounds: Rectangle,
        _: mouse::Cursor,
    ) -> Vec<Geometry> {
        DRAWN.fetch_add(1, Ordering::Relaxed);
        TIMES.lock().unwrap().push(Instant::now());
        let mut frame = Frame::new(renderer, bounds.size());
        #[allow(clippy::cast_precision_loss)]
        let x = (self.0 % 200) as f32;
        let size = iced::Size::new(40.0, 40.0);
        frame.fill_rectangle(iced::Point::new(x, 40.0), size, iced::Color::WHITE);
        vec![frame.into_geometry()]
    }
}

impl Meter {
    fn update(&mut self, Message::Picture: Message) -> Task<Message> {
        self.turn = self.turn.wrapping_add(1);
        if self.since.elapsed() < EACH {
            return Task::none();
        }
        let count = DRAWN.swap(0, Ordering::Relaxed);
        let names = ["à vista", "minimizada", "escondida", "de volta"];
        println!("{}: {} por segundo", names[self.step], u64::from(count) / EACH.as_secs());
        let times = std::mem::take(&mut *TIMES.lock().unwrap());
        let mut gaps: Vec<_> =
            times.windows(2).map(|it| (it[1] - it[0]).as_secs_f64() * 1000.0).collect();
        gaps.sort_by(f64::total_cmp);
        if gaps.len() > 20 {
            // Sem contar o que a janela levou para abrir.
            let lasted = (times[times.len() - 1] - times[0]).as_secs_f64();
            #[allow(clippy::cast_precision_loss)]
            let pace = gaps.len() as f64 / lasted;
            println!("  do primeiro ao último: {pace:.1} por segundo");
            let at = |part: usize| gaps[gaps.len() * part / 100];
            println!(
                "  entre dois: 5% até {:.1} ms, metade até {:.1}, 95% até {:.1}, 99% até {:.1}",
                at(5),
                at(50),
                at(95),
                at(99)
            );
        }
        // Só a janela à vista, sem mexer nela.
        if std::env::var_os("SO_A_VISTA").is_some() {
            return iced::exit();
        }
        (self.step, self.since) = (self.step + 1, Instant::now());
        let latest = window::latest();
        match self.step {
            1 => latest.and_then(|id| window::minimize(id, true)),
            2 => latest.and_then(|id| window::set_mode(id, window::Mode::Hidden)),
            3 => latest.and_then(|id| {
                window::set_mode(id, window::Mode::Windowed).chain(window::minimize(id, false))
            }),
            _ => iced::exit(),
        }
    }

    fn view(&self) -> Element<'_, Message> {
        // Uma imagem nova a cada vez, como em um GIF ou no efeito em volta da foto: ao chegar à placa, ela
        // também pede para desenhar.
        let shade = self.turn.to_le_bytes()[0];
        let picture = Handle::from_rgba(1024, 1024, vec![shade; 1024 * 1024 * 4]);
        let picture = std::env::var_os("COM_IMAGENS").map(|_| iced::widget::image(picture));
        iced::widget::stack![Canvas::new(Spinner(self.turn)).width(Fill).height(Fill)]
            .push(picture)
            .into()
    }
}

fn main() -> iced::Result {
    let start = || Meter { step: 0, since: Instant::now(), turn: 0 };
    iced::application(start, Meter::update, Meter::view)
        .subscription(|_| {
            Subscription::run(|| {
                let (mut send, received) = iced::futures::channel::mpsc::channel(1);
                // O relógio do tokio não passa de 64 por segundo no Windows.
                std::thread::spawn(move || {
                    loop {
                        std::thread::sleep(Duration::from_millis(1));
                        if send
                            .try_send(Message::Picture)
                            .is_err_and(|error| error.is_disconnected())
                        {
                            return;
                        }
                    }
                });
                received
            })
        })
        .window(window::Settings {
            size: (320.0, 200.0).into(),
            level: window::Level::AlwaysOnBottom,
            ..window::Settings::default()
        })
        .run()
}
