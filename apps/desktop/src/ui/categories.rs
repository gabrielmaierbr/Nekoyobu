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

/// Uma parte da lista: o que está fora das categorias, ou uma delas.
struct Section<'a> {
    category: Option<&'a Category>,
    texts: Vec<&'a Channel>,
    voices: Vec<&'a VoiceChannel>,
}

fn sections(live: &HubLive) -> Vec<Section<'_>> {
    let state = &live.state;
    let placed = |of: Sign| state.categories.iter().any(|it| it.rooms.contains(&of));
    let of = |category: Option<&Category>, room: Sign| match category {
        Some(category) => category.rooms.contains(&room),
        None => !placed(room),
    };
    let all = std::iter::once(None).chain(state.categories.iter().map(Some));
    all.map(|category| Section {
        category,
        texts: state.channels.iter().filter(|it| of(category, Sign::Text(it.id))).collect(),
        voices: state.voices.iter().filter(|it| of(category, Sign::Voice(it.id))).collect(),
    })
    .collect()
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
        for section in sections(live) {
            let Section { category, mut texts, mut voices } = section;
            texts.retain(|it| fits(&it.name));
            voices.retain(|it| fits(&it.name));
            if is_seeking && texts.is_empty() && voices.is_empty() {
                continue;
            }
            let is_folded = |id: i64| saved.folded.contains(&id) && !is_free && !is_seeking;
            // Sem categoria, os de texto e os de voz se recolhem cada um por si.
            let (folded, folds_voices) = match category {
                Some(category) => (is_folded(category.id), is_folded(category.id)),
                None => (is_folded(SavedServer::TEXTS), is_folded(SavedServer::VOICES)),
            };
            match category {
                Some(category) => {
                    let count = texts.len() + voices.len();
                    rows.push(Row::Other(self.category_head(index, (category, count), folded)));
                }
                None if !texts.is_empty() => {
                    let head = format!("{} · {}", t.texts, texts.len());
                    let press = send(HubMessage::Fold(index, SavedServer::TEXTS));
                    rows.push(Row::Other(super::sheet::folding(head, folded, press).into()));
                }
                None => {}
            }
            let voice_count = voices.len();
            // Fechada, só o que pede atenção: o que há por ler, onde estou e onde há gente.
            let texts: Vec<_> = texts
                .into_iter()
                .filter(|it| !folded || self.stands_out(saved, live, it))
                .collect();
            let voices: Vec<_> =
                voices.into_iter().filter(|it| !folds_voices || !it.people.is_empty()).collect();
            let text_rows =
                texts.iter().map(|it| hubs::text_room(self, (index, saved, live), it, is_free));
            let has_voice_head = category.is_none() && voice_count > 0;
            let voice_head = has_voice_head
                .then(|| Row::Other(self.voices_head(index, voice_count, folds_voices)));
            if is_free {
                let ids: Vec<_> = texts.iter().map(|it| it.id).collect();
                rows.push(Row::Other(
                    Order::new(text_rows.collect(), move |from, before| {
                        let before = before.map(|before| ids[before]);
                        send(HubMessage::MoveChannel(ids[from], before))
                    })
                    .into(),
                ));
                rows.extend(voice_head);
                let ids: Vec<_> = voices.iter().map(|it| it.id).collect();
                let voice_rows =
                    voices.iter().map(|it| self.voice(index, it, Home::talking(live, it), true));
                rows.push(Row::Other(
                    Order::new(voice_rows.collect(), move |from, before| {
                        let before = before.map(|before| ids[before]);
                        send(HubMessage::MoveVoice(ids[from], before))
                    })
                    .into(),
                ));
            } else {
                rows.extend(text_rows.map(Row::Other));
                rows.extend(voice_head);
                rows.extend(voices.iter().map(|it| Row::Voice(self.seats(index, live, it))));
            }
        }
        // Uma lista só: dá para levar alguém de uma categoria a outra.
        let carry =
            Carry::new(rows, move |key, channel| send(HubMessage::Carry(index, key, channel)));
        carry.into()
    }

    /// O título dos canais de voz sem categoria, que os recolhe como uma.
    fn voices_head(self, index: usize, count: usize, is_folded: bool) -> Element<'a, Message> {
        let head = format!("{} · {count}", self.t.hub.voices);
        let press = send(HubMessage::Fold(index, SavedServer::VOICES));
        let head = super::sheet::folding(head, is_folded, press);
        container(head).padding(Padding::ZERO.top(8)).into()
    }

    fn stands_out(self, saved: &SavedServer, live: &HubLive, channel: &Channel) -> bool {
        self.unread_in(saved, live, channel) > 0
            || live.channel == Some(channel.id)
            || self.marks(saved, live, channel.id) > 0
    }

    fn category_head(
        self,
        index: usize,
        (category, count): (&'a Category, usize),
        is_folded: bool,
    ) -> Element<'a, Message> {
        let head = format!("{} · {count}", shorten(&category.name, 24));
        let press = send(HubMessage::Fold(index, category.id));
        let head = super::sheet::folding(head, is_folded, press);
        container(head).padding(Padding::ZERO.top(8)).into()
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
