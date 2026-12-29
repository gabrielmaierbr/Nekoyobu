//! As categorias: grupos de canais na lista, cada um com quantas salas de texto e de voz se quiser.

use iced::widget::{column, container, row, space, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_hub::{Category, Channel, Phase, Power, Sign, VoiceChannel};
use nekoyobu_storage::SavedServer;

use super::carry::{Carry, Row};
use super::extra::talks;
use super::hint::{Side, hint};
use super::home::Home;
use super::hubs::{HubView, chips, send, tool};
use super::icons::{self, Icon};
use super::menu::{Item, Target};
use super::order::Order;
use super::theme::{self, Kind};
use super::widgets::{caption, field, footer, input, quiet, shorten, small, title};
use super::{fonts, hubs};
use crate::app::{HubDialog, HubLive, HubMessage, Message};

/// Um canal da lista, de qualquer tipo.
#[derive(Clone, Copy)]
enum Room<'a> {
    Text(&'a Channel),
    Voice(&'a VoiceChannel),
}

impl Room<'_> {
    const fn is_text(self) -> bool {
        matches!(self, Self::Text(_))
    }

    const fn sign(self) -> Sign {
        match self {
            Self::Text(it) => Sign::Text(it.id),
            Self::Voice(it) => Sign::Voice(it.id),
        }
    }

    fn name(&self) -> &str {
        match self {
            Self::Text(it) => &it.name,
            Self::Voice(it) => &it.name,
        }
    }
}

/// O que há em cada parte da lista: fora das categorias, e em cada uma delas.
fn sections(live: &HubLive) -> Vec<(Option<&Category>, Vec<Room<'_>>)> {
    let state = &live.state;
    let room = |of: Sign| match of {
        Sign::Server => None,
        Sign::Text(id) => state.channels.iter().find(|it| it.id == id).map(Room::Text),
        Sign::Voice(id) => state.voices.iter().find(|it| it.id == id).map(Room::Voice),
    };
    let rooms: Vec<_> = state.line_up().into_iter().filter_map(room).collect();
    let is_in = |category: Option<&Category>, of: Sign| match category {
        Some(category) => category.rooms.contains(&of),
        None => state.categories.iter().all(|it| !it.rooms.contains(&of)),
    };
    let all = std::iter::once(None).chain(state.categories.iter().map(Some));
    let of = |category| rooms.iter().copied().filter(move |it| is_in(category, it.sign()));
    all.map(|category| (category, of(category).collect())).collect()
}

/// Sem categoria, os de texto e os de voz têm cada um o seu título. Misturados, só um para todos.
fn parts(rooms: Vec<Room<'_>>, is_one: bool) -> Vec<Vec<Room<'_>>> {
    let parts: Vec<_> =
        rooms.chunk_by(|a, b| a.is_text() == b.is_text()).map(<[_]>::to_vec).collect();
    if is_one || parts.len() > 2 { vec![rooms] } else { parts }
}

/// O título de uma parte da lista, que a recolhe.
fn folding<'a>(
    index: usize,
    id: i64,
    head: String,
    is_folded: bool,
    is_first: bool,
) -> Element<'a, Message> {
    let head = super::sheet::folding(head, is_folded, send(HubMessage::Fold(index, id)));
    container(head).padding(Padding::ZERO.top(if is_first { 0.0 } else { 8.0 })).into()
}

impl<'a> HubView<'a> {
    /// Todos os canais, com quem está nos de voz. `is_free`: soltos, para mudar a ordem.
    pub fn rooms(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
        is_free: bool,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let wanted = self.hubs.seek_room.as_deref().map(|seek| crate::emoji::flat(seek.trim()));
        let wanted = wanted.unwrap_or_default();
        let is_seeking = !wanted.is_empty();
        let fits = |name: &str| !is_seeking || crate::emoji::flat(name).contains(&wanted);
        let mut rows = Vec::new();
        let is_folded = |id: i64| saved.folded.contains(&id) && !is_free && !is_seeking;
        for (category, mut rooms) in sections(live) {
            rooms.retain(|it| fits(it.name()));
            let Some(category) = category else {
                for part in parts(rooms, is_free) {
                    let has = |is_text| part.iter().any(|it| it.is_text() == is_text);
                    let (name, id) = match (has(true), has(false)) {
                        (true, true) => (t.texts_voices, SavedServer::TEXTS),
                        (true, false) => (t.texts, SavedServer::TEXTS),
                        (false, _) => (t.voices, SavedServer::VOICES),
                    };
                    let head = format!("{name} · {}", part.len());
                    let head = folding(index, id, head, is_folded(id), rows.is_empty());
                    rows.push(Row::Other(head));
                    rows.extend(self.room_rows((index, saved, live), part, is_folded(id), is_free));
                }
                continue;
            };
            if is_seeking && rooms.is_empty() {
                continue;
            }
            let (id, is_folded) = (category.id, is_folded(category.id));
            let head = format!("{} · {}", shorten(&category.name, 24), rooms.len());
            rows.push(Row::Other(folding(index, id, head, is_folded, false)));
            rows.extend(self.room_rows((index, saved, live), rooms, is_folded, is_free));
        }
        // Uma lista só: dá para levar alguém de uma categoria a outra.
        let carry =
            Carry::new(rows, move |key, channel| send(HubMessage::Carry(index, key, channel)));
        carry.into()
    }

    /// Os canais de uma parte da lista. Fechada, só o que pede atenção: o que há por ler, onde estou e
    /// onde há gente.
    fn room_rows(
        self,
        (index, saved, live): (usize, &'a SavedServer, &'a HubLive),
        rooms: Vec<Room<'a>>,
        is_folded: bool,
        is_free: bool,
    ) -> Vec<Row<'a>> {
        let text_row = |it| hubs::text_room(self, (index, saved, live), it, is_free);
        if !is_free {
            // O que se recolhe continua na lista, sem ocupar lugar: ela se fecha e se abre aos poucos.
            let row = |it: &Room<'a>| match *it {
                Room::Text(it) => {
                    let is_shut = is_folded && !self.stands_out(saved, live, it);
                    Row::Other(super::motion::fold(is_shut, text_row(it)))
                }
                Room::Voice(it) => {
                    Row::Voice(self.seats(index, live, it, is_folded && it.people.is_empty()))
                }
            };
            return rooms.iter().map(row).collect();
        }
        let row = |it: &Room<'a>| match *it {
            Room::Text(it) => text_row(it),
            Room::Voice(it) => self.voice(index, it, Home::talking(live, it), true),
        };
        let signs: Vec<_> = rooms.iter().map(|it| it.sign()).collect();
        let order = Order::new(rooms.iter().map(row).collect(), move |from, before| {
            let before = before.map(|before| signs[before]);
            send(HubMessage::MoveRoom(signs[from], before))
        });
        vec![Row::Other(order.into())]
    }

    fn stands_out(self, saved: &SavedServer, live: &HubLive, channel: &Channel) -> bool {
        self.unread_in(saved, live, channel) > 0
            || live.channel == Some(channel.id)
            || self.marks(saved, live, channel.id) > 0
    }

    /// Se dá para pôr este canal em uma categoria.
    pub fn can_place(self, live: &HubLive) -> bool {
        live.state.phase == Phase::Open
            && talks(&live.state.running)
            && live.state.can(self.me, Power::Channels)
    }

    /// No botão direito sobre um canal.
    pub fn place_option(self, index: usize, of: Sign) -> Option<Item<'a>> {
        let live = self.hubs.lives.get(index).filter(|live| self.can_place(live))?;
        let has_any = !live.state.categories.is_empty();
        has_any.then(|| Item::More(self.t.hub.category_move, Target::Category(index, of)))
    }

    /// Para que categoria levar este canal.
    pub fn category_list(self, index: usize, of: Sign) -> Option<(String, Vec<Item<'a>>)> {
        let live = self.hubs.lives.get(index).filter(|live| self.can_place(live))?;
        let all = &live.state.categories;
        let place = |to| send(HubMessage::Place(index, of, to));
        let others = all.iter().filter(|it| !it.rooms.contains(&of));
        let mut items: Vec<_> =
            others.map(|it| Item::Named(shorten(&it.name, 26), place(Some(it.id)))).collect();
        if all.iter().any(|it| it.rooms.contains(&of)) {
            items.push(Item::Action(self.t.hub.category_none, place(None)));
        }
        (!items.is_empty()).then(|| (self.t.hub.category_move.to_owned(), items))
    }

    /// As categorias em Gerenciar, com o botão que sobe cada uma.
    pub fn category_rows(
        self,
        live: &'a HubLive,
        fits: &dyn Fn(&str) -> bool,
    ) -> (Vec<(&'a str, u16)>, Vec<Element<'a, Message>>) {
        let t = &self.t.hub;
        let all = &live.state.categories;
        let rows = all.iter().enumerate().filter(|(_, it)| fits(&it.name)).map(|(at, category)| {
            let up = at.checked_sub(1).map(|above| {
                let up = HubMessage::MoveCategory(category.id, Some(all[above].id));
                let up = tool(Icon::ChevronUp, Kind::Quiet).on_press(send(up));
                hint(up, t.category_up, Side::Above)
            });
            let up = up.unwrap_or_else(|| space().width(theme::CONTROL_SMALL).into());
            let name = text(shorten(&category.name, 30)).size(14).font(fonts::SEMIBOLD);
            let name = name.style(theme::tinted(|c| c.text));
            let count = caption(category.rooms.len().to_string()).size(13);
            let pencil = container(super::button::mark(Icon::Pencil, 15.0)).center_x(34);
            let line = row![
                container(name).width(iced::Length::FillPortion(3)),
                container(count).width(iced::Length::FillPortion(2)),
                pencil
            ];
            let line = container(line.spacing(10).align_y(Center)).center_y(Fill);
            let open = send(HubMessage::Open(Some(HubDialog::Category(category.id))));
            let line = super::button::button(line).kind(Kind::Quiet).padding([0, 8]);
            let line = line.width(Fill).height(45).on_press(open);
            row![line, up].align_y(Center).into()
        });
        (vec![(t.column_name, 3), (t.column_rooms, 2)], rows.collect())
    }

    /// O nome, os canais e apagar. Tudo vale na hora.
    pub fn category_dialog(self, id: i64) -> Element<'a, Message> {
        let t = &self.t.hub;
        let live = self.shown();
        let found = live.and_then(|live| {
            let index = self.hubs.lives.iter().position(|it| std::ptr::eq(it, live))?;
            let category = live.state.categories.iter().find(|it| it.id == id)?;
            Some((index, live, category))
        });
        let Some((index, live, category)) = found else {
            return column![quiet(t.gone), self.cancel()].spacing(16).into();
        };
        let name = self.hubs.category_name.trim();
        let is_new = !name.is_empty() && name != category.name;
        let ready = is_new.then(|| send(HubMessage::RenameCategory(category.id)));
        let name = input(&category.name, &self.hubs.category_name, |name| {
            send(HubMessage::CategoryName(name))
        });
        let name = self.saving(t.category_name, name.on_submit_maybe(ready.clone()), ready);
        let choice = |of: Sign, label: String| {
            let is_in = category.rooms.contains(&of);
            (label, is_in, HubMessage::Place(index, of, (!is_in).then_some(category.id)))
        };
        let texts = live.state.channels.iter();
        let texts = texts.map(|it| choice(Sign::Text(it.id), format!("# {}", it.name)));
        let voices = live.state.voices.iter();
        let voices = voices.map(|it| choice(Sign::Voice(it.id), it.name.clone()));
        let kind = |icon, all| {
            let icon = icons::icon(icon, 14.0, |c| c.secondary);
            row![container(icon).padding(Padding::ZERO.top(9)), all].spacing(10)
        };
        let rooms = column![kind(Icon::Hash, chips(texts))]
            .push((!live.state.voices.is_empty()).then(|| kind(Icon::Sound, chips(voices))));
        let is_long = live.state.channels.len() + live.state.voices.len() > 12;
        let rooms = field(t.edit_category, super::extra::up_to(150.0, rooms.spacing(12), is_long));
        // Nada se perde: os canais ficam, e por isso não pergunta antes.
        let drop = small(t.category_drop, Kind::Quiet, 0.0).width(iced::Shrink);
        let drop = drop.height(theme::CONTROL).on_press(send(HubMessage::DropCategory(id)));
        let drop = hint(drop, t.drop_category, Side::Above);
        let content = column![title(&category.name), name, rooms];
        content.push(footer(drop, self.done())).spacing(16).into()
    }
}
