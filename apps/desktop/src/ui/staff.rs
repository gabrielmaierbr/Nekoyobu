//! O que cuida de um servidor: a segunda verificação, o IP escondido e o registro da administração.

use iced::widget::{column, container, row, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_core::orders::sentenced;
use nekoyobu_hub::{Ceiling, Deed, Record, Role};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{PublicKey, shown_id};

use super::extra::up_to;
use super::fonts;
use super::hubs::{HubView, chips, toggled, when};
use super::icons::Icon;
use super::motion::glide;
use super::sheet::{head, head_with, sheet};
use super::theme::{self, Kind};
use super::widgets::{
    action, caption, card, field, footer, input, option, quiet, rolling, shorten, small, title,
};
use crate::app::extra::ExtraMessage;
use crate::app::{HubDialog, HubLive, HubMessage, HubPage, Message};

/// O desenho que o celular lê, em pontos.
const PICTURE: f32 = 176.0;

const fn send(message: HubMessage) -> Message {
    Message::Hub(message)
}

pub use nekoyobu_core::orders::span;

/// O que aconteceu, sem o nome de quem fez.
fn deed(t: &Texts, deed: &Deed) -> String {
    let d = &t.deeds;
    let name = |who: &nekoyobu_hub::Named| shorten(&who.name, 24);
    if let Some(words) = sentenced(t, deed) {
        return words;
    }
    match deed {
        Deed::Joined => d.joined.to_owned(),
        Deed::Left => d.left.to_owned(),
        Deed::Admitted { who } => (d.admitted)(&name(who)),
        Deed::TurnedAway { who } => (d.turned_away)(&name(who)),
        Deed::Ordered => d.ordered.to_owned(),
        Deed::Role { who, role } => match role {
            Role::Owner => (d.gave)(&name(who)),
            Role::Admin => (d.promoted)(&name(who)),
            Role::Member => (d.demoted)(&name(who)),
        },
        Deed::Granted { who, grades } if grades.is_empty() => (d.granted)(&name(who), d.no_grades),
        Deed::Granted { who, grades } => (d.granted)(&name(who), &grades.join(", ")),
        Deed::Carried { who, place } => (d.carried)(&name(who), place),
        Deed::Deleted { who, place } => (d.deleted)(&name(who), place),
        Deed::ChannelNew { place } => (d.channel_new)(place),
        Deed::ChannelRenamed { from, to } => (d.channel_renamed)(from, to),
        Deed::ChannelAccess { place } => (d.channel_access)(place),
        Deed::ChannelKept { place, days } => {
            let time = days.map_or_else(
                || t.hub.forever.to_lowercase(),
                |days| (t.hub.days)(&days.to_string()),
            );
            (d.channel_kept)(place, &time)
        }
        Deed::Slowed { place, seconds: 0 } => (d.slowed)(place, &t.hub.slow_off.to_lowercase()),
        Deed::Slowed { place, seconds } => (d.slowed)(place, &span(u64::from(*seconds))),
        Deed::ChannelGone { place } => (d.channel_gone)(place),
        Deed::Sorted => d.sorted.to_owned(),
        Deed::GradeNew { grade } => (d.grade_new)(grade),
        Deed::GradeChanged { grade } => (d.grade_changed)(grade),
        Deed::GradeGone { grade } => (d.grade_gone)(grade),
        Deed::ServerRenamed { to } => (d.server_renamed)(to),
        Deed::Pictured { place: None } => d.pictured.to_owned(),
        Deed::Pictured { place: Some(place) } => (d.pictured_at)(place),
        Deed::Approval { on } => (if *on { d.approval_on } else { d.approval_off }).to_owned(),
        Deed::Strict { on } => (if *on { d.strict_on } else { d.strict_off }).to_owned(),
        Deed::Guarded { on } => (if *on { d.guarded_on } else { d.guarded_off }).to_owned(),
        Deed::Unguarded { who } => (d.unguarded)(&name(who)),
        Deed::Pinned { place, on } => (if *on { d.pinned } else { d.unpinned })(place),
        Deed::SoundNew { name } => (d.sound_new)(name),
        Deed::SoundGone { name } => (d.sound_gone)(name),
        Deed::CategoryNew { name } => (d.category_new)(name),
        Deed::CategoryGone { name } => (d.category_gone)(name),
        Deed::Bot { who, on } => (if *on { d.bot_on } else { d.bot_off })(&name(who)),
        Deed::Locked { place, on } => (if *on { d.locked_on } else { d.locked_off })(place),
        Deed::CircleAsked { place, people } => (d.circle_asked)(&people.join(", "), place),
        Deed::CircleAnswered { place, yes } => {
            (if *yes { d.circle_yes } else { d.circle_no })(place)
        }
        Deed::Circled { place, on } => (if *on { d.circled_on } else { d.circled_off })(place),
        Deed::ReportClosed { who } => (d.report_closed)(&name(who)),
        Deed::Invited => d.invited.to_owned(),
        Deed::InviteGone => d.invite_gone.to_owned(),
        Deed::CameBy { who } => (d.came_by)(&name(who)),
        Deed::Nicknamed { who, to: Some(to) } => (d.nicknamed)(&name(who), &shorten(to, 24)),
        Deed::Nicknamed { who, to: None } => (d.unnicknamed)(&name(who)),
        Deed::BotNew { who } => (d.bot_new)(&name(who)),
        Deed::BotGone { who } => (d.bot_gone)(&name(who)),
        Deed::Rested { place: Some(place) } => (d.rested)(place),
        Deed::Rested { place: None } => d.unrested.to_owned(),
        Deed::Shouted { on } => (if *on { d.shouted } else { d.unshouted }).to_owned(),
        Deed::AdultFor { on } => (if *on { d.adult_for_on } else { d.adult_for_off }).to_owned(),
        Deed::Arrivals { most: 0 } => d.arrivals_off.to_owned(),
        Deed::Arrivals { most } => (d.arrivals)(&most.to_string()),
        Deed::Age { days: 0 } => d.age_off.to_owned(),
        Deed::Age { days } => (d.age)(&days_of(t, *days)),
        Deed::Share { percent: 0 } => d.share_off.to_owned(),
        Deed::Share { percent } => (d.share)(&format!("{percent}%")),
        Deed::Previews { on } => (if *on { d.previews_on } else { d.previews_off }).to_owned(),
        Deed::Screens(most) if most.is_open() => d.screens_off.to_owned(),
        Deed::Screens(most) => (d.screens)(&ceiling_name(*most)),
        Deed::MemberRooms { on } => (if *on { d.rooms_on } else { d.rooms_off }).to_owned(),
        Deed::RadioRoom { place: Some(place) } => (d.radio_in)(place),
        Deed::RadioRoom { place: None } => d.radio_free.to_owned(),
        Deed::Adult { place: Some(place), on: true } => (d.adult_on)(place),
        Deed::Adult { place: Some(place), on: false } => (d.adult_off)(place),
        Deed::Adult { place: None, on: true } => d.adult_all_on.to_owned(),
        Deed::Adult { place: None, on: false } => d.adult_all_off.to_owned(),
        Deed::RadioRules => d.radio_rules.to_owned(),
        Deed::Limited { file, total } => {
            (d.limited)(&super::files::size(*total, t), &super::files::size(*file, t))
        }
        Deed::NewDevice => d.new_device.to_owned(),
        _ => d.unknown.to_owned(),
    }
}

fn days_of(t: &Texts, days: u32) -> String {
    if days == 1 { span(24 * 3600) } else { (t.hub.days)(&days.to_string()) }
}

fn ceiling_name(most: Ceiling) -> String {
    let size = if most.height == 2160 { "4K".to_owned() } else { format!("{}p", most.height) };
    format!("{size} · {} FPS", most.fps)
}

impl<'a> HubView<'a> {
    /// O servidor à vista.
    fn live(self) -> Option<&'a HubLive> {
        let (HubPage::Talk(index) | HubPage::Manage(index)) = self.hubs.page?;
        self.hubs.lives.get(index)
    }

    /// Segurança: para todos a segunda verificação, e para a administração o resto.
    /// O que o servidor confere por si, diga o programa de cada um o que disser. O que só vale onde tudo passa por ele
    /// não aparece em um na casa de alguém.
    pub fn manage_limits(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        const ARRIVALS: [u32; 5] = [0, 1, 2, 5, 10];
        const AGES: [u32; 5] = [0, 1, 3, 7, 30];
        const SHARES: [u32; 5] = [0, 50, 25, 10, 5];
        let t = &self.t.hub;
        let rules = live.state.rules.as_ref().filter(|_| live.state.role >= Role::Admin)?;
        let some = rules.adult_for.as_ref()?;
        let extra = |message| HubMessage::Extra(message);
        let first = (t.adult_for_any, some.is_empty(), extra(ExtraMessage::AdultFor(Vec::new())));
        let grades = live.state.grades.iter().map(|grade| {
            let next = toggled(some, grade.id);
            let message = extra(ExtraMessage::AdultFor(next));
            (grade.name.as_str(), some.contains(&grade.id), message)
        });
        let all: Vec<_> = std::iter::once(first).chain(grades).collect();
        let is_long = all.len() > 7;
        let adult = field(t.adult_for, up_to(112.0, chips(all), is_long));
        let arrivals = rules.arrivals.map(|now| {
            let name = |it: &u32| if *it == 0 { t.no_limit.to_owned() } else { it.to_string() };
            let pick = move |most| send(extra(ExtraMessage::Arrivals(most)));
            let pick = super::manage::choose(ARRIVALS, now, name, pick);
            column![field(t.arrivals, pick), caption(t.arrivals_hint)].spacing(6)
        });
        let screens = rules.screens.map(|now| {
            let name = |it: &Ceiling| {
                if it.is_open() { t.no_limit.to_owned() } else { ceiling_name(*it) }
            };
            let pick = move |most| send(extra(ExtraMessage::Screens(most)));
            field(t.screens, super::manage::choose(rules.ceilings(), now, name, pick))
        });
        let age = rules.age.map(|now| {
            let name =
                |it: &u32| if *it == 0 { t.no_limit.to_owned() } else { days_of(self.t, *it) };
            let pick = move |days| send(extra(ExtraMessage::Age(days)));
            let pick = super::manage::choose(AGES, now, name, pick);
            column![field(t.age, pick), caption(t.age_hint)].spacing(6)
        });
        let share = rules.share.map(|now| {
            let name = |it: &u32| if *it == 0 { t.no_limit.to_owned() } else { format!("{it}%") };
            let pick = move |percent| send(extra(ExtraMessage::Share(percent)));
            field(t.share, super::manage::choose(SHARES, now, name, pick))
        });
        let previews = rules.previews.map(|on| {
            super::widgets::option(t.previews, "", on, |on| send(extra(ExtraMessage::Previews(on))))
        });
        let content = column![head(Icon::Gear, t.limits), adult].push(age).push(arrivals);
        let content = content.push(share).push(screens).push(previews);
        Some(sheet(content.spacing(16)).into())
    }

    pub fn manage_safety(self, live: &'a HubLive) -> [Option<Element<'a, Message>>; 2] {
        let t = &self.t.hub;
        let Some(rules) = &live.state.rules else { return [None, None] };
        let is_admin = live.state.role >= Role::Admin;
        let label = if rules.guarded { t.guard_off } else { t.guard_on };
        let kind = if rules.guarded { Kind::Secondary } else { Kind::Primary };
        let turn = small(label, kind, theme::SMALL)
            .on_press(send(HubMessage::Open(Some(HubDialog::Guard))));
        let guard = head_with(Icon::Lock, t.guard, t.guard_text);
        let guard = sheet(column![guard, turn].spacing(16)).into();
        let strict = (live.state.role == Role::Owner)
            .then(|| option(t.strict, "", rules.strict, |on| send(HubMessage::Strict(on))));
        let log = is_admin.then(|| {
            small(t.log, Kind::Secondary, 0.0)
                .width(Fill)
                .on_press(send(HubMessage::Open(Some(HubDialog::Log))))
        });
        let staff = is_admin.then(|| {
            let content = column![head(Icon::Shield, t.staff)].push(strict).push(log);
            sheet(content.spacing(16)).into()
        });
        [Some(guard), staff]
    }

    fn proof_field(self, ready: Option<Message>) -> iced::widget::TextInput<'a, Message> {
        let t = &self.t.hub;
        input(t.guard_code, &self.hubs.proof, |code| send(HubMessage::Proof(code)))
            .on_submit_maybe(ready)
    }

    /// Falta o código, porque este computador é novo aqui.
    pub fn prove(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let ready = (!self.hubs.proof.trim().is_empty()).then(|| send(HubMessage::Prove));
        let enter = action(t.enter, Kind::Primary, theme::MEDIUM).on_press_maybe(ready.clone());
        let content = column![
            title(t.new_device),
            quiet(t.new_device_text),
            self.proof_field(ready),
            container(enter).align_right(Fill),
        ];
        container(card(content.spacing(16)).max_width(420)).padding(24).center(Fill).into()
    }

    /// Ligar, guardar as senhas de reserva, ou desligar.
    pub fn guard_dialog(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let Some(live) = self.live() else { return title(t.guard).into() };
        if !live.state.spare.is_empty() {
            return self.spare(live);
        }
        let is_on = live.state.rules.as_ref().is_some_and(|rules| rules.guarded);
        let is_ready = !self.hubs.proof.trim().is_empty();
        let ready = is_ready.then(|| send(HubMessage::Guard(!is_on)));
        let cancel = action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM)
            .on_press(send(HubMessage::Open(None)));
        let (label, kind) =
            if is_on { (t.guard_off, Kind::Danger) } else { (t.guard_on, Kind::Primary) };
        let buttons =
            footer(cancel, action(label, kind, theme::MEDIUM).on_press_maybe(ready.clone()));
        let setup = self.hubs.guarding.as_ref().filter(|_| !is_on).map(|guarding| {
            let picture = iced::widget::qr_code(&guarding.picture).total_size(PICTURE);
            // Preto no branco em qualquer tema: é o que toda câmera lê.
            let picture = picture.style(|_| iced::widget::qr_code::Style {
                cell: iced::Color::BLACK,
                background: iced::Color::WHITE,
            });
            let key = guarding.guard.to_string();
            let key = key.as_bytes().chunks(4).map(String::from_utf8_lossy).collect::<Vec<_>>();
            let key = text(key.join(" ")).size(13).font(fonts::SEMIBOLD);
            let words = column![
                text(t.guard_scan).size(14).font(fonts::SEMIBOLD),
                column![caption(t.guard_key), key].spacing(4),
            ];
            row![picture, words.spacing(16).width(Fill)].spacing(16).align_y(Center)
        });
        column![title(t.guard)]
            .push(setup)
            .push(self.proof_field(ready))
            .push(buttons)
            .spacing(18)
            .into()
    }

    fn spare(self, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        let half = live.state.spare.len().div_ceil(2);
        let list = live.state.spare.chunks(half.max(1)).map(|part| {
            let words = part.iter().map(|word| text(word).size(15).font(fonts::BOLD).into());
            column(words).spacing(8).width(Fill).into()
        });
        let list = container(row(list).spacing(16)).padding(16).width(Fill).style(theme::inset);
        let copy = action(self.t.friends.copy, Kind::Secondary, theme::MEDIUM)
            .on_press(send(HubMessage::CopySpare));
        let done = action(t.spare_done, Kind::Primary, theme::MEDIUM)
            .on_press(send(HubMessage::SpareKept));
        column![title(t.spare), quiet(t.spare_text), list, footer(copy, done)].spacing(16).into()
    }

    fn record(self, record: &'a Record) -> Element<'a, Message> {
        let name = text(shorten(&record.by.name, 24)).size(13).font(fonts::BOLD);
        let words = text(deed(self.t, &record.deed)).size(13).width(Fill);
        let words = row![name, words].spacing(6);
        container(column![words, caption(when(record.at))].spacing(2))
            .padding([8, 12])
            .width(Fill)
            .style(theme::inset)
            .into()
    }

    /// Desde quando esta pessoa está aqui, os cargos e as punições dela. `only`: só as punições.
    pub fn about(self, index: usize, key: PublicKey, only: bool) -> Element<'a, Message> {
        let t = &self.t.orders;
        let state = self.hubs.lives.get(index).map(|live| &live.state);
        let all = state.into_iter().flat_map(|it| it.members.iter().chain(&it.banned));
        let member = all.into_iter().find(|member| member.key == key);
        let name = member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 24));
        let heading = |name: String| text(name).size(18).font(fonts::BOLD);
        let close = action(self.t.actions.dismiss, Kind::Secondary, theme::MEDIUM)
            .on_press(send(HubMessage::Open(None)));
        let close = container(close).align_right(Fill);
        let found = state.and_then(|it| it.about.as_ref()).filter(|(who, ..)| *who == key);
        let Some((_, since, records)) = found else {
            return column![heading(name), quiet("…"), close].spacing(16).into();
        };
        let since = (!only).then(|| {
            let words = since.map_or_else(|| t.gone.to_owned(), |at| (t.since)(&when(at)));
            let grades = state.into_iter().flat_map(|it| &it.grades);
            let has = |id: i64| member.is_some_and(|member| member.grades.contains(&id));
            let grades = grades.filter(|it| has(it.id)).map(|it| {
                let name = text(shorten(&it.name, 20)).size(12).font(fonts::SEMIBOLD);
                name.style(theme::grade(it.color)).into()
            });
            let grades: Vec<_> = grades.collect();
            let grades = (!grades.is_empty()).then(|| row(grades).spacing(10).wrap());
            column![text(words).size(14).style(theme::tinted(|c| c.secondary))]
                .push(grades)
                .spacing(8)
        });
        let list = if records.is_empty() {
            quiet(t.clean).into()
        } else {
            let list = column(records.iter().map(|record| self.record(record))).spacing(6);
            let list = rolling(container(list).padding(Padding::ZERO.right(12)));
            Element::from(container(list.width(Fill)).max_height(320))
        };
        column![heading(name)].push(since).push(list).push(close).spacing(16).into()
    }

    /// Quem fez o quê, e quando.
    pub fn log(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let log = self.live().and_then(|live| live.state.log.as_ref());
        let (all, more) = log.map_or((&[][..], false), |(all, more)| (all, *more));
        let older = more.then(|| {
            let older = small(t.older, Kind::Secondary, theme::LARGE);
            container(older.on_press(send(HubMessage::OlderLog))).center_x(Fill)
        });
        let empty = (log.is_some() && all.is_empty()).then(|| quiet(t.log_empty));
        let list =
            column(all.iter().map(|record| self.record(record))).push(empty).push(older).spacing(6);
        let list = rolling(container(list).padding(Padding::ZERO.right(12)));
        let list = container(glide(list.width(Fill))).max_height(420);
        let close = action(self.t.actions.dismiss, Kind::Secondary, theme::MEDIUM)
            .on_press(send(HubMessage::Open(None)));
        column![title(t.log), list, container(close).align_right(Fill)].spacing(16).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_short() {
        let some = [5, 60, 90, 300, 3600, 5400, 21_600].map(span);
        assert_eq!(some, ["5 s", "1 min", "1 min 30 s", "5 min", "1 h", "1 h 30 min", "6 h"]);
    }
}
