//! Opções de uma tela, câmera ou pessoa, no botão direito.

use std::cell::Cell;

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{Operation, Tree, Widget};
use iced::advanced::{Clipboard, Shell, overlay, renderer};
use iced::mouse::{self, Cursor, Interaction};
use iced::widget::{column, container, mouse_area, opaque, row, text};
use iced::{
    Center, Element, Event, Fill, Length, Padding, Point, Rectangle, Renderer, Size, Theme, Vector,
};

use nekoyobu_hub::Sign;
use nekoyobu_network::{FileId, PeerId, PublicKey};

use super::button::button;
use super::fonts;
use super::icons::{Icon, icon};
use super::motion::unfold;
use super::reach::{Press, reach};
use super::stage::Owner;
use super::theme::{self, Kind, Pick};
use super::widgets::{fitted, long};
use crate::app::{Message, ProfileMessage, Which};

const WIDTH: f32 = 244.0;
/// Um nome comprido o alarga até aqui. Daí em diante, reticências.
const WIDEST: f32 = 380.0;
/// Do nome de uma barra: as margens, e a porcentagem ao lado dele.
const BESIDE: f32 = 2.0 * (PADDING + 10.0) + 6.0 + 53.0 + 4.0;
const ITEM: f32 = 34.0;
const SLIDER: f32 = 62.0;
const TITLE: f32 = 26.0;
const GAP: f32 = 2.0;
const PADDING: f32 = 8.0;
/// Distância mínima até a borda da janela.
const MARGIN: f32 = 8.0;

/// Para que se escolhe um emoji ou um sticker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    /// Reagir a esta mensagem do servidor à vista.
    React(i64),
    /// Escrever na conversa da sala, com um amigo ou em um servidor.
    Room,
    Friend(PublicKey),
    Hub(PublicKey),
}

impl Wish {
    pub const fn writes(self) -> bool {
        !matches!(self, Self::React(_))
    }
}

/// De que são as opções.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// As legendas e o áudio do vídeo de Assistir junto, e cada lista.
    Film,
    FilmWords,
    FilmVoice,
    Tile(Owner),
    Person(PeerId),
    /// Arquivo do chat.
    File(FileId),
    /// Mensagem desta pessoa no chat.
    Said(PeerId),
    /// Mensagem de um servidor, na conversa à vista.
    Post(i64),
    /// Mensagem na conversa com este amigo, pelo lugar dela.
    Line(PublicKey, usize),
    /// Daqui a quanto tempo lembrar de uma mensagem.
    Remind(Which),
    /// Negrito e o resto, para o que se escreve nesta conversa.
    Style(Wish),
    /// Anexar e o estilo, onde só cabe um botão.
    Attach(Wish),
    /// Alguém da lista de amigos.
    Friend(PublicKey),
    /// Uma pasta da lista de amigos, e em qual pôr um deles.
    Folder(usize),
    Filing(PublicKey),
    /// O meu cartão: como apareço, e o meu perfil.
    Me,
    /// Por quanto tempo ficar com este status.
    MoodTime,
    /// Por quanto tempo silenciar as mensagens dele.
    Quiet(PublicKey),
    /// E as deste canal de um servidor da lista.
    QuietChannel(usize, i64),
    /// E as do servidor inteiro.
    QuietServer(usize),
    /// Um servidor da lista.
    Server(usize),
    /// Sala da lista, pelo lugar nela.
    Room(usize),
    /// Um servidor a mais.
    Servers,
    /// Os canais deste servidor da lista.
    Channels(usize),
    /// Um canal deste servidor da lista.
    Channel(usize, Sign),
    /// O mesmo que [`Target::Member`] e, em Gerenciar, o que muda o que a pessoa é ali.
    Staff(usize, PublicKey),
    /// Os cargos dela.
    Grades(usize, PublicKey),
    /// Em que categoria pôr este canal.
    Category(usize, Sign),
    /// Alguém em um canal de voz deste servidor da lista.
    Member(usize, PublicKey),
    /// Para que canal de voz levar esta pessoa.
    Carry(usize, PublicKey),
    /// A janela de emojis, em vez de opções.
    Emoji(Wish),
    /// O jogo aberto.
    Game,
    /// A minha transmissão, na chamada minimizada.
    Sharing,
    /// O convite da sala: copiar, ou trocar.
    Invite,
    /// Em que resolução quero receber a tela desta pessoa, e com quantos quadros por segundo.
    Lines(PeerId),
    Rate(PeerId),
}

impl Target {
    pub const fn of(owner: Owner) -> Self {
        match owner {
            Owner::Person(Some(id)) => Self::Person(id),
            owner => Self::Tile(owner),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Menu {
    pub target: Target,
    /// Onde o mouse clicou. Pelo teclado, abre no meio.
    pub at: Option<Point>,
}

pub enum Item<'a> {
    /// O nome lá em cima abre o perfil desta pessoa.
    Profile(PublicKey),
    /// Uma ação com o nome de algo.
    Named(String, Message),
    Action(&'a str, Message),
    /// Abre outra lista, no mesmo lugar.
    More(&'a str, Target),
    /// Algo que fica ligado ou desligado.
    Check(&'a str, bool, Message),
    /// O mesmo, com o nome de algo.
    Choice(String, bool, Message),
    /// Chama alguém: a ação principal, em verde.
    Call(&'a str, Message),
    /// Encerra algo.
    Danger(&'a str, Message),
    Slider(Element<'a, Message>),
    /// Uma barra com o nome de alguém em cima: o menu se alarga para ele caber.
    Volume(String, Element<'a, Message>),
}

/// O nome de uma barra como cabe no menu mais largo.
pub fn roomy(name: &str) -> String {
    fitted(name, (14.0, fonts::REGULAR), WIDEST - BESIDE)
}

/// Um clique fora fecha, e escolher também.
pub fn view<'a>(
    title: String,
    items: Vec<Item<'a>>,
    at: Option<Point>,
    window: Size,
) -> Element<'a, Message> {
    let mut height = TITLE + 2.0 * PADDING;
    let needs = items.iter().filter_map(|item| match item {
        Item::Volume(name, _) => Some(long(&roomy(name), (14.0, fonts::REGULAR)) + BESIDE),
        _ => None,
    });
    let most = WIDEST.min(window.width - 2.0 * MARGIN);
    let width = needs.fold(WIDTH, f32::max).ceil().min(most);
    let profile = items.iter().find_map(|item| match item {
        Item::Profile(key) => Some(*key),
        _ => None,
    });
    let title = text(title).size(13).font(fonts::BOLD).wrapping(text::Wrapping::None);
    let title: Element<'_, Message> = if let Some(key) = profile {
        height += ITEM - TITLE;
        let line = row![
            container(title).width(Fill).clip(true),
            icon(Icon::Person, 14.0, |c| c.secondary)
        ];
        chosen(line.spacing(8).align_y(Center), Message::Profile(ProfileMessage::Open(key)))
    } else {
        container(title).padding([0, 10]).center_y(TITLE).clip(true).into()
    };
    let mut list = column![title].spacing(GAP);
    for item in items {
        let (view, tall) = match item {
            Item::Profile(_) => continue,
            Item::Named(label, message) => (action(label, message, |c| c.text), ITEM),
            Item::Action(label, message) => (action(label, message, |c| c.text), ITEM),
            Item::Call(label, message) => (action(label, message, |c| c.success), ITEM),
            Item::Danger(label, message) => (action(label, message, |c| c.danger), ITEM),
            Item::Check(label, on, message) => (check(label, on, message), ITEM),
            Item::Choice(label, on, message) => (check(label, on, message), ITEM),
            Item::More(label, target) => {
                let label = text(label).size(13).font(fonts::SEMIBOLD);
                let line =
                    row![container(label).width(Fill), icon(Icon::Forward, 13.0, |c| c.secondary)];
                let open = Message::Menu(Some(Menu { target, at }));
                (chosen(line.align_y(Center), open), ITEM)
            }
            Item::Slider(bar) | Item::Volume(_, bar) => {
                (container(bar).padding([0, 10]).center_y(SLIDER).into(), SLIDER)
            }
        };
        list = list.push(view);
        height += tall + GAP;
    }
    let menu = container(list).padding(PADDING).width(width).style(theme::panel);
    let middle = Point::new((window.width - width) / 2.0, (window.height - height) / 2.0);
    let at = at.unwrap_or(middle);
    let left = at.x.min(window.width - width - MARGIN).max(MARGIN);
    // Uma lista maior que o que sobra usa a janela inteira.
    let last = window.height - height - MARGIN;
    let first = super::frame::below(MARGIN).min(last.max(MARGIN));
    let top = at.y.min(last).max(first);
    // Abre do lado em que o mouse está: para cima, quando não cabe embaixo.
    let from = if height > 0.0 { (at.y - top) / height } else { 0.0 };
    let place = container(opaque(unfold(from, menu))).padding(Padding::ZERO.left(left).top(top));
    let close = Message::Menu(None);
    let back = mouse_area(place.width(Fill).height(Fill));
    opaque(back.on_press(close.clone()).on_right_press(close))
}

/// Um cartão no lugar da lista de opções. Fecha do mesmo jeito.
pub fn card(content: Element<'_, Message>, at: Option<Point>) -> Element<'_, Message> {
    let card = super::peek::float(opaque(unfold(1.0, content)), super::peek::Spot::At(at));
    let close = Message::Menu(None);
    opaque(mouse_area(card).on_press(close.clone()).on_right_press(close))
}

fn action<'a>(
    label: impl text::IntoFragment<'a>,
    message: Message,
    color: Pick,
) -> Element<'a, Message> {
    let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
    let label = label.style(theme::tinted(color));
    chosen(container(label).width(Fill).clip(true), message)
}

fn check<'a>(
    label: impl text::IntoFragment<'a>,
    on: bool,
    message: Message,
) -> Element<'a, Message> {
    let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
    let tick = on.then(|| icon(Icon::Check, 11.0, |c| c.accent));
    let tick = container(column![].push(tick)).center(18).style(theme::tick(on));
    let line = row![container(label).width(Fill).clip(true), tick];
    chosen(line.spacing(8).align_y(Center), message)
}

/// Onde o mouse está, para uma lista que um desenho do próprio vídeo abre.
pub fn pointer() -> Option<Point> {
    POINTER.get()
}

fn chosen<'a>(content: impl Into<Element<'a, Message>>, message: Message) -> Element<'a, Message> {
    button(container(content).center_y(Fill))
        .kind(Kind::Quiet)
        .padding([0, 10])
        .width(Fill)
        .height(ITEM)
        .on_press(Message::Chosen(Box::new(message)))
        .into()
}

/// Abre as opções de `target` no botão direito, e no teclado com Enter ou a tecla de menu.
pub fn with_menu<'a>(
    content: impl Into<Element<'a, Message>>,
    target: Target,
) -> Element<'a, Message> {
    let spot = spot(content, target);
    let open = Message::Menu(Some(Menu { target, at: None }));
    reach(spot, move |press| matches!(press, Press::Use | Press::Menu).then(|| open.clone())).into()
}

/// Só o botão direito.
pub fn spot<'a>(content: impl Into<Element<'a, Message>>, target: Target) -> Element<'a, Message> {
    Element::new(Spot { content: content.into(), target, by_left: false })
}

/// Um botão que abre as opções onde o mouse está. Pelo teclado, o próprio botão as abre no meio.
pub fn opener<'a>(button: impl Into<Element<'a, Message>>, target: Target) -> Element<'a, Message> {
    Element::new(Spot { content: button.into(), target, by_left: true })
}

thread_local! {
    /// Onde o mouse está na janela. Dentro de uma lista rolada, o lugar que se recebe conta desde o
    /// começo dela, e o menu abriria longe do clique.
    static POINTER: Cell<Option<Point>> = const { Cell::new(None) };
}

struct Spot<'a> {
    content: Element<'a, Message>,
    target: Target,
    by_left: bool,
}

impl Widget<Message, Theme, Renderer> for Spot<'_> {
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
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
        let child = self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits);
        layout::Node::with_children(child.size(), vec![child])
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        let Some(layout) = layout.children().next() else { return };
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let Some(inner) = layout.children().next() else { return };
        let pressed = match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                POINTER.set(Some(*position));
                None
            }
            Event::Mouse(mouse::Event::ButtonPressed(button)) => Some(*button),
            _ => None,
        };
        let opens = pressed == Some(mouse::Button::Right)
            || (self.by_left && pressed == Some(mouse::Button::Left));
        // No botão de opções, a vez é dele antes da do conteúdo. Fora dele, o clique segue.
        if !(opens && self.by_left && cursor.is_over(layout.bounds())) {
            let child = self.content.as_widget_mut();
            let tree = &mut tree.children[0];
            child.update(tree, event, inner, cursor, renderer, clipboard, shell, viewport);
        }
        if !shell.is_event_captured()
            && opens
            && let Some(at) = cursor.position_over(layout.bounds())
        {
            let at = POINTER.get().unwrap_or(at);
            shell.publish(Message::Menu(Some(Menu { target: self.target, at: Some(at) })));
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> Interaction {
        let Some(layout) = layout.children().next() else { return Interaction::None };
        let child = self.content.as_widget();
        child.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: Cursor,
        viewport: &Rectangle,
    ) {
        let Some(layout) = layout.children().next() else { return };
        let child = self.content.as_widget();
        child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let layout = layout.children().next()?;
        let child = self.content.as_widget_mut();
        child.overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}
