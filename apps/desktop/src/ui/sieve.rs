//! Os filtros da busca de um servidor, e as imagens de um canal lado a lado.

use iced::widget::{column, container, image, mouse_area, row, space, text};
use iced::{Center, ContentFit, Element, Fill, mouse};
use nekoyobu_hub::Sort;
use nekoyobu_network::PublicKey;

use super::button::{button, mark};
use super::hint;
use super::hubs::{HubView, seen, send};
use super::icons::Icon;
use super::theme::{self, Kind};
use super::widgets::{caption, quiet, scroll, select, shorten, small};
use crate::app::{HubLive, HubMessage, Message, Sifting};
use crate::chat::{ChatMessage, FileCard};
use crate::friends::Other;

/// O lado de cada imagem da galeria.
const TILE: f32 = 148.0;

/// Uma opção de uma lista, com o nome dela.
#[derive(Debug, Clone, PartialEq)]
struct Choice<T>(T, String);

impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Uma lista já na opção de agora.
fn pick<'a, T: Copy + PartialEq + 'a>(
    all: Vec<Choice<T>>,
    now: T,
    change: impl Fn(T) -> Sifting + 'a,
) -> Element<'a, Message> {
    let chosen = all.iter().find(|choice| choice.0 == now).cloned();
    let list = select(all, chosen, move |choice| send(HubMessage::Sift(change(choice.0))));
    container(list).width(150).into()
}

pub fn tool<'a>(icon: Icon, label: &'a str, message: HubMessage) -> Element<'a, Message> {
    let tool = button(iced::widget::center(mark(icon, 14.0)));
    let tool = tool.kind(Kind::Quiet).padding(0).width(28).height(28).on_press(send(message));
    hint::hint(tool, label, hint::Side::Below)
}

impl<'a> HubView<'a> {
    /// Ao lado das mensagens fixadas.
    pub fn gallery_button(self, live: &HubLive) -> Option<Element<'a, Message>> {
        let is_there = live.sifts() && live.channel.is_some() && live.state.found.is_none();
        is_there.then(|| {
            let gallery = super::hubs::tool(Icon::Picture, Kind::Quiet);
            let gallery = gallery.on_press(send(HubMessage::Gallery));
            hint::hint(gallery, self.t.hub.gallery, hint::Side::Below)
        })
    }

    /// O alto da busca: o que ela precisa ter, quantas achou, e a saída.
    pub fn found_head(self, live: &HubLive, count: usize) -> Element<'a, Message> {
        let t = &self.t.hub;
        let now = self.hubs.sifting;
        let more = if live.state.found_more { "+" } else { "" };
        let close = tool(Icon::Close, t.search_close, HubMessage::StopSearch);
        let count = caption((t.found)(&format!("{count}{more}")));
        if now.gallery.is_some() {
            let title = text(t.gallery).size(14).font(super::fonts::BOLD);
            return row![title, count, space::horizontal(), close]
                .spacing(10)
                .align_y(Center)
                .into();
        }
        if !live.sifts() {
            return row![count, space::horizontal(), close].align_y(Center).into();
        }
        let mut people: Vec<_> = live.state.members.iter().collect();
        people.sort_by_cached_key(|member| crate::emoji::flat(&member.name));
        let people = people.into_iter().map(|it| Choice(Some(it.key), shorten(&it.name, 18)));
        let anyone = Choice(None::<PublicKey>, t.anyone.to_owned());
        let people = std::iter::once(anyone).chain(people).collect();
        let days = [(None, t.any_day), (Some(1), t.today), (Some(7), t.week), (Some(30), t.month)];
        let days = days.map(|(days, label)| Choice(days, label.to_owned()));
        let sorts = [
            (None, t.any_sort),
            (Some(Sort::Picture), t.pictures),
            (Some(Sort::Link), t.links),
            (Some(Sort::File), t.other_files),
        ];
        let sorts = sorts.map(|(sort, label)| Choice(sort, label.to_owned()));
        let filters = row![
            pick(people, now.author, move |author| Sifting { author, ..now }),
            pick(days.into(), now.days, move |days| Sifting { days, ..now }),
            pick(sorts.into(), now.sort, move |sort| Sifting { sort, ..now }),
            count,
        ];
        let filters = filters.spacing(8).align_y(Center).width(Fill).wrap();
        row![container(filters).width(Fill), close].spacing(8).align_y(Center).into()
    }

    pub fn older_found(self, live: &HubLive) -> Option<Element<'a, Message>> {
        live.state.found_more.then(|| {
            let older = small(self.t.hub.older, Kind::Secondary, theme::MEDIUM);
            container(older.on_press(send(HubMessage::OlderFound))).center_x(Fill).into()
        })
    }

    /// As imagens do canal, da mais nova à mais antiga.
    pub fn gallery(self, live: &'a HubLive) -> Element<'a, Message> {
        let files = live.talk.chat.lines.iter().flat_map(|line| &line.files);
        let key = live.state.key.unwrap_or(PublicKey([0; 32]));
        let tiles: Vec<_> = files
            .filter(|file| crate::pictures::is_picture(&file.name))
            .map(|file| tile(file, key))
            .collect();
        let head = self.found_head(live, tiles.len());
        let content: Element<'a, Message> = if tiles.is_empty() {
            container(quiet(self.t.hub.gallery_empty)).padding(24).center_x(Fill).into()
        } else {
            row(tiles).spacing(8).wrap().vertical_spacing(8).into()
        };
        let list = column![head, content].push(self.older_found(live)).spacing(12);
        scroll(container(list).padding(16))
    }
}

/// Uma imagem, cortada em um quadrado. Clicar a abre; a que não vem sozinha é pedida.
fn tile(file: &FileCard, key: PublicKey) -> Element<'_, Message> {
    let now = file.picture.as_ref().and_then(crate::pictures::Picture::now);
    let is_big = file.picture.is_none();
    let inside: Element<'_, Message> = match now {
        Some((handle, _)) => image::Image::new(handle.clone())
            .width(TILE)
            .height(TILE)
            .content_fit(ContentFit::Cover)
            .border_radius(theme::SMALL_RADIUS)
            .into(),
        None => {
            let icon = super::icons::icon(Icon::Picture, 22.0, |c| c.secondary);
            let name = is_big.then(|| caption(shorten(&file.name, 18)));
            let inside = column![icon].push(name).spacing(6).align_x(Center);
            container(inside).center(TILE).style(theme::inset).into()
        }
    };
    let open =
        if is_big { ChatMessage::Accept(file.id) } else { ChatMessage::Enlarge(Some(file.id)) };
    let open = crate::app::to_other(Other::Hub(key), Message::Chat(open));
    let inside = mouse_area(inside).on_press(open).interaction(mouse::Interaction::Pointer);
    let shown = (!is_big).then_some(file.id).into_iter().collect();
    seen(inside.into(), key, shown)
}
