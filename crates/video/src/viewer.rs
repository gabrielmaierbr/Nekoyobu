//! Tela de outra pessoa: decodifica na placa da janela e publica cada quadro.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D11::{ID3D11Device, ID3D11DeviceContext};

use crate::decoder::{Decoded, Decoder};
use crate::frame::Screen;
use crate::gpu::{Converter, create_device, is_gone};
use crate::outlet::Outlet;
use crate::texture::TextureRing;
use crate::{Codec, Packet, Result};

/// Tempo para a janela dizer em qual placa desenha.
const ADAPTER_LIMIT: Duration = Duration::from_secs(5);
/// Intervalo mínimo entre pedidos de imagem completa.
const REPAIR_EVERY: Duration = Duration::from_millis(300);
/// Fila maior que isto quer dizer que a placa não acompanha.
const MAX_QUEUE: usize = 30;
/// Quantas imagens a placa desenha ao mesmo tempo. Esperar cada uma antes de abrir a seguinte
/// acumulava meio segundo de atraso em quem assistia com um jogo pesado aberto.
const AT_ONCE: usize = 5;

/// Recebe os quadros de uma tela. Descartar encerra.
#[derive(Clone)]
pub struct Viewer(Sender<Packet>);

impl Viewer {
    /// `ask` pede uma imagem completa a quem transmite.
    pub fn start(screen: Arc<Screen>, ask: impl Fn() + Send + 'static) -> Self {
        let (packets, received) = channel();
        thread::spawn(move || {
            // Um erro da placa não derruba a chamada. Tenta de novo no próximo quadro.
            while let Ok(first) = received.recv() {
                if let Err(error) = run(first, &received, &screen, &ask) {
                    screen.fail(error.to_string());
                }
            }
        });
        Self(packets)
    }

    pub fn push(&self, packet: Packet) {
        let _ = self.0.send(packet);
    }
}

fn run(
    first: Packet,
    packets: &Receiver<Packet>,
    screen: &Arc<Screen>,
    ask: &impl Fn(),
) -> Result<()> {
    let limit = Instant::now() + ADAPTER_LIMIT;
    while Screen::window_adapter().is_none() && Instant::now() < limit {
        thread::sleep(Duration::from_millis(5));
    }
    let (device, context) = create_device(Screen::window_adapter())?;
    let ring = TextureRing::long(&device, &context)?;
    let outlet = Outlet::new(screen.clone(), AT_ONCE);
    let painter = Painter { ring, outlet, device, context, converter: None };
    let mut player = Player { painter, decoder: None, is_lost: true, asked: None };
    player.play(&first, screen, ask)?;
    while let Ok(packet) = packets.recv() {
        player.play(&packet, screen, ask)?;
        let late: Vec<_> = packets.try_iter().collect();
        // Atrasado demais: recomeça da imagem completa mais nova, ou pede uma.
        let start = if late.len() > MAX_QUEUE {
            player.is_lost = true;
            late.iter().rposition(|packet| packet.is_keyframe).unwrap_or(late.len() - 1)
        } else {
            0
        };
        for packet in &late[start..] {
            player.play(packet, screen, ask)?;
        }
    }
    Ok(())
}

struct Player {
    painter: Painter,
    decoder: Option<(Codec, Decoder)>,
    /// Falta uma imagem completa para voltar a mostrar.
    is_lost: bool,
    asked: Option<Instant>,
}

impl Player {
    fn play(&mut self, packet: &Packet, screen: &Screen, ask: &impl Fn()) -> Result<()> {
        self.is_lost = !packet.is_keyframe && (self.is_lost || !packet.contiguous);
        if !self.is_lost {
            if self.decoder.as_ref().is_none_or(|(codec, _)| *codec != packet.codec) {
                let decoder = Decoder::new(&self.painter.device, packet.codec)?;
                self.decoder = Some((packet.codec, decoder));
            }
            if let Some((_, decoder)) = &mut self.decoder {
                let show = &mut |frame: Decoded| self.painter.show(&frame);
                if let Err(error) = decoder.decode(&packet.data, packet.captured_at, show) {
                    // Outro decodificador na mesma placa falharia sempre.
                    if is_gone(&self.painter.device) {
                        return Err(error);
                    }
                    screen.fail(error.to_string());
                    self.decoder = None;
                    self.is_lost = true;
                }
            }
        }
        if self.is_lost && self.asked.is_none_or(|at| at.elapsed() > REPAIR_EVERY) {
            self.asked = Some(Instant::now());
            ask();
        }
        Ok(())
    }
}

/// Tamanho da textura e tamanho visível.
type Sizes = ((u32, u32), (u32, u32));

struct Painter {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    ring: TextureRing,
    outlet: Outlet,
    converter: Option<(Sizes, Converter)>,
}

impl Painter {
    fn show(&mut self, frame: &Decoded) -> Result<()> {
        // A placa não dá conta de mostrar todas: esta só serve para abrir as próximas.
        if self.outlet.is_full() {
            return Ok(());
        }
        let sizes = (frame.coded, frame.visible);
        if self.converter.as_ref().is_none_or(|(old, _)| *old != sizes) {
            let converter =
                Converter::to_rgb(&self.device, &self.context, frame.coded, frame.visible)?;
            self.converter = Some((sizes, converter));
        }
        let Some((_, converter)) = &self.converter else { return Ok(()) };
        let written = self.ring.write_later(frame.visible, |target| {
            converter.convert(&frame.texture, frame.slice, target)
        })?;
        self.outlet.send(frame.visible, written, Some(frame.captured_at));
        Ok(())
    }
}
