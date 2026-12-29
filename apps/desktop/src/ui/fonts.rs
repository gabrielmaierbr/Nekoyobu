//! A letra do programa. Vem com ele a Figtree, um arquivo estático por peso, e dá para usar qualquer uma
//! instalada no computador.
//!
//! Todos os textos pedem a letra “com serifa” do sistema de texto, e aqui se diz qual ela é: o nome é só um
//! lugar vago. Trocá-la não passa por nenhuma tela. A “sem serifa” não serve: quando a letra padrão é ela, o
//! iced põe a Fira Sans no lugar.

use std::sync::LazyLock;
use std::sync::atomic::{AtomicU64, Ordering};

use iced::Font;
use iced::advanced::graphics::text::font_system;
use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget, tree};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::font::{Family, Weight};
use iced::{Element, Event, Length, Rectangle, Renderer, Size, Theme, Vector, mouse};

pub const FILES: [&[u8]; 6] = [
    include_bytes!("../../../../assets/fonts/figtree/Figtree-Regular.ttf"),
    include_bytes!("../../../../assets/fonts/figtree/Figtree-Medium.ttf"),
    include_bytes!("../../../../assets/fonts/figtree/Figtree-SemiBold.ttf"),
    include_bytes!("../../../../assets/fonts/figtree/Figtree-Bold.ttf"),
    include_bytes!("../../../../assets/fonts/figtree/Figtree-Italic.ttf"),
    include_bytes!("../../../../assets/fonts/figtree/Figtree-BoldItalic.ttf"),
];

/// A que vem com o programa.
pub const OURS: &str = "Figtree";

pub const REGULAR: Font = Font { family: Family::Serif, ..Font::DEFAULT };
pub const MEDIUM: Font = Font { weight: Weight::Medium, ..REGULAR };
pub const SEMIBOLD: Font = Font { weight: Weight::Semibold, ..REGULAR };
/// Todas as letras da mesma largura: a que o sistema tiver.
pub const CODE: Font = Font::MONOSPACE;
pub const BOLD: Font = Font { weight: Weight::Bold, ..REGULAR };

/// Quantas vezes a letra mudou. O que já estava medido com a anterior precisa ser medido de novo.
static TURN: AtomicU64 = AtomicU64::new(0);

/// Usa esta letra em tudo. Vazia, ou que não está mais no computador, vale a do programa.
pub fn wear(name: &str) {
    let name = installed().iter().find(|it| *it == name).map_or(OURS, String::as_str);
    if let Ok(mut system) = font_system().write() {
        system.raw().db_mut().set_serif_family(name);
        TURN.fetch_add(1, Ordering::Relaxed);
    }
}

/// A do programa, uma vez só, para os testes.
#[cfg(test)]
pub fn begin() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| wear(""));
}

/// As que servem para escrever: sem as de símbolos e as que o sistema esconde.
pub fn installed() -> &'static [String] {
    const NOT_LETTERS: [&str; 11] = [
        "Symbol",
        "dings",
        "Emoji",
        "MDL2",
        "Icons",
        "Marlett",
        "Barcode",
        "MT Extra",
        "Outlook",
        "Specialty",
        "Math",
    ];
    static ALL: LazyLock<Vec<String>> = LazyLock::new(|| {
        let Ok(mut system) = font_system().write() else { return Vec::new() };
        let faces = system.raw().db().faces();
        let names = faces.filter_map(|face| face.families.first().map(|(name, _)| name.clone()));
        let is_ours = |name: &str| name == OURS || name.starts_with("Iced");
        let is_hidden = |name: &str| name.starts_with(['.', '@']);
        let mut all: Vec<_> = names
            .filter(|name| !is_ours(name) && !is_hidden(name))
            .filter(|name| !NOT_LETTERS.iter().any(|it| name.contains(it)))
            .collect();
        all.sort_by_key(|name| name.to_lowercase());
        all.dedup();
        all
    });
    &ALL
}

/// Em volta da janela inteira: quando a letra muda, tudo dentro é medido de novo.
pub fn fresh<'a, Message: 'a>(content: Element<'a, Message>) -> Element<'a, Message> {
    Element::new(Fresh { content })
}

struct Fresh<'a, Message> {
    content: Element<'a, Message>,
}

impl<Message> Widget<Message, Theme, Renderer> for Fresh<'_, Message> {
    fn tag(&self) -> tree::Tag {
        struct Turn;
        tree::Tag::of::<Turn>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(TURN.load(Ordering::Relaxed))
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        let (seen, now) = (tree.state.downcast_mut::<u64>(), TURN.load(Ordering::Relaxed));
        if *seen == now {
            tree.diff_children(std::slice::from_ref(&self.content));
        } else {
            *seen = now;
            tree.children = vec![Tree::new(&self.content)];
        }
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let child = &mut tree.children[0];
        let content = self.content.as_widget_mut();
        content.update(child, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let child = &tree.children[0];
        self.content.as_widget().mouse_interaction(child, layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let child = &tree.children[0];
        self.content.as_widget().draw(child, renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let child = &mut tree.children[0];
        self.content.as_widget_mut().overlay(child, layout, renderer, viewport, translation)
    }
}
