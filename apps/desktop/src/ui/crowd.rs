//! As fotos de quem está em um lugar, umas sobre as outras, depois de um alto-falante. É um desenho só, com
//! a transparência do texto em volta: em uma dica que se apaga, tudo vai junto.

use iced::advanced::image::Renderer as _;
use iced::advanced::layout::{self, Layout};
use iced::advanced::svg::{self, Renderer as _};
use iced::advanced::text::Renderer as _;
use iced::advanced::widget::{Tree, Widget};
use iced::advanced::{Renderer as _, image, renderer, text};
use iced::mouse::Cursor;
use iced::widget::image::Handle;
use iced::{Element, Length, Point, Rectangle, Renderer, Size, Theme, border};

use super::fonts;
use super::icons::Icon;
use super::theme;
use super::widgets::initials;

const FACE: f32 = 24.0;
/// De uma foto ao começo da outra.
const STEP: f32 = 18.0;
/// O contorno que separa uma da outra.
const RING: f32 = 2.0;
const SOUND: f32 = 16.0;
const GAP: f32 = 6.0;

/// O nome, a cor das iniciais e a foto.
pub type Face = (String, usize, Option<Handle>);

pub fn crowd<'a, Message: 'a>(faces: Vec<Face>) -> Element<'a, Message> {
    Element::new(Crowd(faces))
}

struct Crowd(Vec<Face>);

impl<Message> Widget<Message, Theme, Renderer> for Crowd {
    fn size(&self) -> Size<Length> {
        Size::new(Length::Shrink, Length::Shrink)
    }

    #[allow(clippy::cast_precision_loss)] // São poucas.
    fn layout(&mut self, _: &mut Tree, _: &Renderer, _: &layout::Limits) -> layout::Node {
        let faces = self.0.len().saturating_sub(1) as f32 * STEP + FACE + 2.0 * RING;
        layout::Node::new(Size::new(SOUND + GAP + faces, FACE + 2.0 * RING))
    }

    fn draw(
        &self,
        _: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        _: Cursor,
        viewport: &Rectangle,
    ) {
        let (bounds, c, shown) = (layout.bounds(), theme::colors(theme), style.text_color.a);
        let sound = Rectangle {
            y: bounds.y + (bounds.height - SOUND) / 2.0,
            width: SOUND,
            height: SOUND,
            ..bounds
        };
        let mark = svg::Svg::new(Icon::Sound.handle()).color(c.success).opacity(shown);
        renderer.draw_svg(mark, sound, *viewport);
        let mut x = bounds.x + SOUND + GAP;
        for (name, index, photo) in &self.0 {
            let ring = Rectangle { x, width: bounds.height, ..bounds };
            let face = ring.shrink(RING);
            x += STEP;
            // Cada uma na sua camada: o texto de uma não passa por cima da foto da seguinte.
            renderer.with_layer(ring, |renderer| {
                let quad = |bounds, radius: f32| renderer::Quad {
                    bounds,
                    border: border::rounded(radius),
                    ..renderer::Quad::default()
                };
                renderer.fill_quad(quad(ring, theme::RADIUS), c.surface.scale_alpha(shown));
                if let Some(photo) = photo {
                    let photo = image::Image {
                        border_radius: (theme::RADIUS - RING).into(),
                        ..image::Image::new(photo.clone()).opacity(shown)
                    };
                    // Os cantos são os do recorte.
                    renderer.draw_image(photo, face, face);
                    return;
                }
                let (fill, ink) = c.avatars[index % c.avatars.len()];
                renderer.fill_quad(quad(face, theme::RADIUS - RING), fill.scale_alpha(shown));
                let words = text::Text {
                    content: initials(name),
                    bounds: face.size(),
                    size: (FACE * 0.36).into(),
                    line_height: text::LineHeight::default(),
                    font: fonts::BOLD,
                    align_x: text::Alignment::Center,
                    align_y: iced::alignment::Vertical::Center,
                    shaping: text::Shaping::Advanced,
                    wrapping: text::Wrapping::None,
                };
                let at = Point::new(face.center_x(), face.center_y());
                renderer.fill_text(words, at, ink.scale_alpha(shown), face);
            });
        }
    }
}
