//! O megafone: o aviso da administração, no alto da conversa e da chamada, e onde ela o escreve.

use iced::widget::{Space, column, container, row, text, text_editor};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_hub::Shout;

use super::button::{button, mark};
use super::fonts;
use super::hint;
use super::hubs::{HubView, chips, send};
use super::icons::{self, Icon};
use super::sheet::{head, sheet};
use super::staff::span;
use super::theme::{self, Kind};
use super::widgets::{action, caption, field, footer, shorten};
use crate::app::{HubLive, HubMessage, ManageMessage, Message};

/// O aviso. `close`: o que fazer quando a pessoa o dispensa.
fn band<'a>(shout: &'a Shout, close: Option<(&'a str, Message)>) -> Element<'a, Message> {
    let words = text(&shout.text).size(15).font(fonts::BOLD);
    let words = words.wrapping(text::Wrapping::WordOrGlyph);
    let by = text(shorten(&shout.by.name, 32)).size(12).font(fonts::SEMIBOLD);
    let close = close.map(|(label, close)| {
        let close =
            button(iced::widget::center(mark(Icon::Close, 11.0))).kind(Kind::Loud).on_press(close);
        hint::hint(close.padding(0).width(30).height(30), label, hint::Side::Below)
    });
    let line = row![
        icons::icon(Icon::Megaphone, 22.0, |c| c.on_accent),
        column![words, by].spacing(2).width(Fill)
    ];
    let line = line.push(close).spacing(12).align_y(Center);
    container(line).padding(Padding::from([10, 10]).left(16)).width(Fill).style(theme::shout).into()
}

impl<'a> HubView<'a> {
    /// O aviso deste servidor, se há um que ainda não dispensei. O lugar dele existe sempre: se a árvore
    /// mudasse de forma, o que vem embaixo recomeçaria.
    pub fn shout(self, index: usize, around: Padding) -> Element<'a, Message> {
        let found = self.servers.get(index).zip(self.hubs.lives.get(index));
        let shout = found.and_then(|(saved, live)| live.state.shouted(&saved.seen));
        let band = shout.map(|shout| {
            let close = send(HubMessage::Heard(index, shout.id));
            container(band(shout, Some((self.t.hub.shout_close, close)))).padding(around)
        });
        container(column![].push(band)).width(Fill).into()
    }

    /// Onde a administração o escreve.
    pub fn megaphone_page(self, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        let managing = &self.hubs.managing;
        let say = |message| send(HubMessage::Manage(message));
        let writing = text_editor(&managing.shout)
            .placeholder(t.shout_hint)
            .on_action(move |action| say(ManageMessage::Shout(action)))
            .height(110)
            .padding(12)
            .size(14)
            .style(theme::editor);
        let times = Shout::TIMES.map(Some).into_iter().chain([None]).map(|time| {
            let label = time.map_or_else(|| t.shout_stays.to_owned(), |it| span(it.into()));
            let pick = HubMessage::Manage(ManageMessage::ShoutTime(time));
            (label, managing.shout_time == time, pick)
        });
        let times = field(t.shout_time, chips(times));
        let written = managing.shout.text();
        let count = caption(format!("{}/{}", written.trim().chars().count(), Shout::MOST));
        let can = !written.trim().is_empty();
        let go = action(t.shout_go, Kind::Primary, theme::MEDIUM);
        let go = go.on_press_maybe(can.then(|| say(ManageMessage::Cry)));
        let write = column![head(Icon::Megaphone, t.shout_new), writing, times, footer(count, go)];
        let now = live.state.shout.as_ref().map(|shout| {
            let off = action(t.shout_off, Kind::Danger, theme::MEDIUM);
            let off = off.on_press(say(ManageMessage::Hush));
            let now = column![head(Icon::Bell, t.shout_now), band(shout, None)];
            sheet(now.push(footer(Space::new(), off)).spacing(14))
        });
        let all = column![].push(now).push(sheet(write.spacing(14))).spacing(14);
        container(all).max_width(720).into()
    }
}
