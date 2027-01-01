//! Desenha a imagem mais nova de cada tela direto na placa de vídeo.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, PoisonError};

use iced::widget::shader;
use iced::{Element, Fill, Rectangle, Size, mouse, wgpu};
use nekoyobu_video::{Frame, Screen, adapter, import, refresh};

use super::zoom::Zoom;

/// Texturas abertas ao mesmo tempo por tela. Cobre todas as que o decodificador e a minha prévia
/// reutilizam: abrir de novo a cada imagem custaria caro.
const MAX_IMAGES: usize = 8;

/// Como desenhar. O padrão mostra a imagem inteira, sem cortar nem distorcer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Look {
    /// Ocupa toda a área, cortando o que sobra.
    fills: bool,
    /// Invertida, como em um espelho.
    mirrored: bool,
    /// Na janela flutuante, que pode mostrar a mesma tela que a principal, em outro tamanho.
    floating: bool,
}

/// Quadros sem uso até soltar as imagens de uma tela. As duas janelas dividem esta lista, e cada
/// uma só desenha as suas.
const PATIENCE: u8 = 120;

pub struct View {
    screen: Arc<Screen>,
    look: Look,
    /// Aproximada por quem assiste. Só vale para a imagem inteira, sem corte nem espelho.
    zoom: Zoom,
}

impl View {
    pub fn new(screen: Arc<Screen>) -> Self {
        Self { screen, look: Look::default(), zoom: Zoom::default() }
    }

    /// Nada à vista. Mas a janela só sabe em que placa é desenhada depois de preparar uma destas, e a
    /// prévia da própria tela precisa saber para começar.
    pub fn nothing() -> Self {
        static NOTHING: std::sync::LazyLock<Arc<Screen>> = std::sync::LazyLock::new(Arc::default);
        Self::new(NOTHING.clone())
    }

    pub const fn zoomed(mut self, zoom: Zoom) -> Self {
        self.zoom = zoom;
        self
    }

    pub const fn filling(mut self) -> Self {
        self.look.fills = true;
        self
    }

    pub const fn mirrored(mut self) -> Self {
        self.look.mirrored = true;
        self
    }

    pub const fn floating(mut self) -> Self {
        self.look.floating = true;
        self
    }

    pub fn view<'a, Message: 'a>(self) -> Element<'a, Message> {
        iced::widget::shader(self).width(Fill).height(Fill).into()
    }
}

impl<Message> shader::Program<Message> for View {
    type State = ();
    type Primitive = Primitive;

    fn draw(&self, (): &(), _: mouse::Cursor, _: Rectangle) -> Primitive {
        Primitive { id: (self.screen.id, self.look), frame: self.screen.latest(), zoom: self.zoom }
    }
}

#[derive(Debug)]
pub struct Primitive {
    /// De que tela é, e como aparece. A mesma pode estar em dois lugares.
    id: (u64, Look),
    frame: Option<Arc<Frame>>,
    zoom: Zoom,
}

impl shader::Primitive for Primitive {
    type Pipeline = Pipeline;

    fn prepare(
        &self,
        pipeline: &mut Pipeline,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        bounds: &Rectangle,
        _: &shader::Viewport,
    ) {
        let Some(frame) = &self.frame else { return };
        let Pipeline { render, sampler, slots } = pipeline;
        let mut slots = lock(slots);
        let slot = slots.entry(self.id).or_insert_with(|| Slot::new(device));
        slot.idle = 0;
        let [width, height] = self.id.1.scale(frame.size, (bounds.width, bounds.height));
        let place = if self.zoom.is_whole() {
            [width, height, 0.0, 0.0]
        } else {
            placed(self.zoom.picture(frame.size, bounds.size()), bounds.size())
        };
        let bytes: Vec<u8> = place.iter().flat_map(|value| value.to_ne_bytes()).collect();
        queue.write_buffer(&slot.uniforms, 0, &bytes);
        if slot.current.as_ref().is_some_and(|current| Arc::ptr_eq(current, frame))
            || !slot.load((device, queue), render, sampler, frame)
        {
            return;
        }
        if let Some(previous) = slot.current.replace(frame.clone()) {
            // O último envio que leu a imagem anterior já foi feito. Solta quando ele acabar.
            queue.on_submitted_work_done(move || drop(previous));
        }
    }

    fn draw(&self, pipeline: &Pipeline, pass: &mut wgpu::RenderPass<'_>) -> bool {
        let slots = lock(&pipeline.slots);
        let slot = slots.get(&self.id);
        if let Some(image) = slot.and_then(|slot| slot.images.get(slot.shown)) {
            pass.set_pipeline(&pipeline.render);
            pass.set_bind_group(0, &image.bindings, &[]);
            pass.draw(0..4, 0..1);
        }
        true
    }
}

struct Image {
    /// Identificador da textura compartilhada.
    id: u64,
    size: (u32, u32),
    texture: wgpu::Texture,
    bindings: wgpu::BindGroup,
}

/// O que cada tela precisa para ser desenhada.
struct Slot {
    uniforms: wgpu::Buffer,
    images: Vec<Image>,
    shown: usize,
    /// Mantém a textura reservada enquanto está à vista.
    current: Option<Arc<Frame>>,
    idle: u8,
}

type Slots = HashMap<(u64, Look), Slot>;

pub struct Pipeline {
    render: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    slots: Arc<Mutex<Slots>>,
}

/// O que há na placa agora, para soltar sem a janela estar à vista.
struct Card {
    device: wgpu::Device,
    slots: Arc<Mutex<Slots>>,
}

static CARD: LazyLock<Mutex<Option<Card>>> = LazyLock::new(Mutex::default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Solta as imagens das telas. Só com a janela escondida: à vista, elas piscariam.
pub fn let_go() {
    if let Some(card) = &*lock(&CARD) {
        lock(&card.slots).clear();
    }
}

/// Sem nada a desenhar, ninguém pergunta à placa o que ela já terminou, e o que foi solto continuaria
/// lá.
pub fn settle() {
    if let Some(card) = &*lock(&CARD) {
        let _ = card.device.poll(wgpu::PollType::Poll);
    }
}

impl shader::Pipeline for Pipeline {
    fn new(device: &wgpu::Device, _: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        // Quem recebe decodifica na placa que desenha a janela.
        if let Some(luid) = adapter(device) {
            Screen::set_window_adapter(luid);
        }
        let module = device.create_shader_module(wgpu::include_wgsl!("screen.wgsl"));
        let render = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("tela"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..wgpu::PrimitiveState::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(format.into())],
            }),
            multiview: None,
            cache: None,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..wgpu::SamplerDescriptor::default()
        });
        let slots = Arc::<Mutex<Slots>>::default();
        *lock(&CARD) = Some(Card { device: device.clone(), slots: slots.clone() });
        Self { render, sampler, slots }
    }

    fn trim(&mut self) {
        lock(&self.slots).retain(|_, slot| {
            slot.idle += 1;
            slot.idle < PATIENCE
        });
    }
}

impl Slot {
    fn new(device: &wgpu::Device) -> Self {
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tela: proporção"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { uniforms, images: Vec::new(), shown: 0, current: None, idle: 0 }
    }

    /// Deixa a imagem pronta para desenhar. `false` se a textura não puder ser aberta.
    fn load(
        &mut self,
        (device, queue): (&wgpu::Device, &wgpu::Queue),
        render: &wgpu::RenderPipeline,
        sampler: &wgpu::Sampler,
        frame: &Frame,
    ) -> bool {
        let id = frame.texture.id;
        let known = |image: &Image| image.id == id && image.size == frame.size;
        if let Some(index) = self.images.iter().position(known) {
            // Onde a imagem vem pela memória, a textura é a mesma e o conteúdo é outro.
            refresh(queue, &self.images[index].texture, &frame.texture);
            self.shown = index;
            return true;
        }
        let (width, height) = frame.size;
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let Some(texture) = import(device, queue, &frame.texture, size) else { return false };
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bindings = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("tela"),
            layout: &render.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        if self.images.len() == MAX_IMAGES {
            self.images.remove(0);
        }
        self.images.push(Image { id, size: frame.size, texture, bindings });
        self.shown = self.images.len() - 1;
        true
    }
}

/// Este lugar da área como a placa o pede: a metade de cada lado, e o meio, com o alto positivo.
fn placed(place: Rectangle, area: Size) -> [f32; 4] {
    let middle = place.center();
    [
        place.width / area.width,
        place.height / area.height,
        middle.x / area.width * 2.0 - 1.0,
        1.0 - middle.y / area.height * 2.0,
    ]
}

impl Look {
    /// Fração da área usada em cada eixo, sem distorcer. Acima de um, sobra e é cortado.
    /// Negativa, inverte.
    #[allow(clippy::cast_precision_loss)]
    fn scale(self, (width, height): (u32, u32), (area_width, area_height): (f32, f32)) -> [f32; 2] {
        let image = width as f32 / height as f32;
        let area = area_width / area_height;
        let [x, y] =
            if (image > area) == self.fills { [image / area, 1.0] } else { [1.0, area / image] };
        [if self.mirrored { -x } else { x }, y]
    }
}

#[cfg(test)]
mod tests {
    use iced::{Rectangle, Size};

    use super::{Look, placed};

    #[test]
    fn a_place_becomes_what_the_card_asks_for() {
        let area = Size::new(1000.0, 500.0);
        let at = |x, y, width, height| placed(Rectangle { x, y, width, height }, area);
        assert_eq!(at(0.0, 0.0, 1000.0, 500.0), [1.0, 1.0, 0.0, 0.0]);
        // O dobro, mostrando o canto de cima à esquerda.
        assert_eq!(at(0.0, 0.0, 2000.0, 1000.0), [2.0, 2.0, 1.0, -1.0]);
        assert_eq!(at(-1000.0, -500.0, 2000.0, 1000.0), [2.0, 2.0, -1.0, 1.0]);
    }

    #[test]
    fn keeps_aspect_ratio() {
        let fit = |image, area| Look::default().scale(image, area);
        assert_eq!(fit((1920, 1080), (1920.0, 1080.0)), [1.0, 1.0]);
        assert_eq!(fit((2000, 1000), (1000.0, 1000.0)), [1.0, 0.5]);
        assert_eq!(fit((1000, 2000), (1000.0, 1000.0)), [0.5, 1.0]);
        let mirror = Look { fills: true, mirrored: true, ..Look::default() };
        assert_eq!(mirror.scale((2000, 1000), (1000.0, 1000.0)), [-2.0, 1.0]);
        assert_eq!(mirror.scale((1000, 2000), (1000.0, 1000.0)), [-1.0, 2.0]);
    }
}
