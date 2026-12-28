//! Convites, apelidos, bots, a música deles e o canal de quem está ausente.

use iced::widget::{column, container, responsive, row, space, stack, text};
use iced::{Center, Element, Fill};
use nekoyobu_hub::{Grade, Invitation, Member, Phase, Power, Role};
use nekoyobu_network::PublicKey;

use super::button::button;
use super::call::hinted;
use super::fonts;
use super::hubs::{HubView, chips, send, tool};
use super::icons::{self, Icon};
use super::sheet::{head_with, ruled, sheet};
use super::shell::line;
use super::staff::span;
use super::theme::{self, Kind};
use super::widgets::{action, caption, field, footer, input, quiet, shorten, title};
use crate::app::{
    HOURS, HubDialog, HubLive, HubMessage, Message, MoreMessage, Tuned, USES, invite_left,
};
use crate::film::clock;

/// Largura do volume da música.
const VOLUME: f32 = 110.0;
/// Altura da barra do que toca, e do nome da música nela.
const BAR: f32 = 56.0;
const NAME: f32 = 210.0;
/// Mais estreita que isto, só fica o nome e os controles.
const WIDE: f32 = 820.0;
const SWATCH: f32 = 26.0;

const fn more(message: MoreMessage) -> Message {
    send(HubMessage::More(message))
}

impl<'a> HubView<'a> {
    /// Um tempo em horas, na maior unidade que o diz inteiro.
    fn long(self, hours: u32) -> String {
        if hours > 24 && hours.is_multiple_of(24) {
            (self.t.hub.days)(&(hours / 24).to_string())
        } else {
            span(u64::from(hours) * 3600)
        }
    }

    fn about_invite(self, live: &HubLive, invite: &Invitation) -> String {
        let t = &self.t.hub;
        let until = match invite_left(invite) {
            None => t.invite_forever.to_owned(),
            Some(left) if left >= 48 * 3600 => {
                (t.invite_until)(&(t.days)(&(left / 86_400).to_string()))
            }
            Some(left) => (t.invite_until)(&span((left / 60).max(1) * 60)),
        };
        let uses = invite.left.map(|left| {
            let words = if left == 1 { t.invite_left } else { t.invite_lefts };
            words(&left.to_string())
        });
        let grade = invite.grade.and_then(|id| live.state.grades.iter().find(|it| it.id == id));
        let grade = grade.map(|grade| shorten(&grade.name, 20));
        let all = [Some(until), uses, grade];
        all.into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }

    /// Os convites que valem, a quem cuida das pessoas.
    pub fn manage_invites(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        let t = &self.t.hub;
        let is_open = live.state.phase == Phase::Open && live.state.is_newest;
        if !is_open || !live.state.can(self.me, Power::People) {
            return None;
        }
        let rows = live.state.invites.iter().map(|invite| {
            let code = text(&invite.code).size(13).font(fonts::SEMIBOLD);
            let words = column![code, caption(self.about_invite(live, invite))].spacing(1);
            let copy = tool(Icon::Copy, Kind::Secondary)
                .on_press(more(MoreMessage::Copy(invite.code.clone())));
            let drop = tool(Icon::Close, Kind::Quiet)
                .on_press(more(MoreMessage::DropInvite(invite.code.clone())));
            row![words.width(Fill), hinted(copy, t.invite_copy), hinted(drop, t.invite_drop)]
                .spacing(8)
                .align_y(Center)
                .into()
        });
        let empty = live.state.invites.is_empty().then(|| quiet(t.invite_empty).size(13));
        let rows = empty.is_none().then(|| ruled(rows, 12.0));
        let head = head_with(Icon::Link, t.invites, t.invite_note);
        let content = column![head, line()].push(empty).push(rows).spacing(14);
        Some(sheet(content).into())
    }

    pub fn invite_dialog(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let it = &self.hubs.more;
        let hours = HOURS.map(|hours| {
            let label = hours.map_or_else(|| t.invite_never.to_owned(), |hours| self.long(hours));
            (label, it.hours == hours, HubMessage::More(MoreMessage::Hours(hours)))
        });
        let uses = USES.map(|uses| {
            let label = uses.map_or_else(|| t.invite_any.to_owned(), |uses| uses.to_string());
            (label, it.uses == uses, HubMessage::More(MoreMessage::Uses(uses)))
        });
        let live = self.shown();
        // Quem só cuida das pessoas não dá cargos.
        let grades = live.filter(|live| live.state.role >= Role::Admin);
        let grades = grades.filter(|live| !live.state.grades.is_empty()).map(|live| {
            let none = (
                t.invite_no_grade.to_owned(),
                it.grade.is_none(),
                HubMessage::More(MoreMessage::Grade(None)),
            );
            let all = live.state.grades.iter().map(|grade| {
                let is_on = it.grade == Some(grade.id);
                (
                    shorten(&grade.name, 24),
                    is_on,
                    HubMessage::More(MoreMessage::Grade(Some(grade.id))),
                )
            });
            field(t.invite_grade, chips(std::iter::once(none).chain(all)))
        });
        let go = action(t.invite_new, Kind::Primary, theme::LARGE);
        let go = go.on_press(more(MoreMessage::Invite));
        column![title(t.invite_new)]
            .push(field(t.invite_ends, chips(hours)))
            .push(field(t.invite_uses, chips(uses)))
            .push(grades)
            .push(footer(self.cancel(), go))
            .spacing(20)
            .into()
    }

    /// O apelido e a cor de alguém, só neste servidor.
    pub fn nick_dialog(self, index: usize, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.hub;
        let live = self.hubs.lives.get(index);
        let member = live.and_then(|live| live.state.members.iter().find(|it| it.key == key));
        let name = member.map_or("", |it| it.real.as_ref().unwrap_or(&it.name));
        let it = &self.hubs.more;
        let save = more(MoreMessage::SaveNick);
        let typed = input(t.nick_hint, &it.nick, |name| more(MoreMessage::NickName(name)));
        let typed = typed.on_submit(save.clone());
        let none =
            button(iced::widget::center(icons::icon(Icon::Forbidden, 13.0, |c| c.secondary)))
                .kind(if it.color.is_none() { Kind::Selected } else { Kind::Quiet })
                .padding(0)
                .width(SWATCH)
                .height(SWATCH)
                .on_press(more(MoreMessage::NickColor(None)));
        let colors = (0..Grade::COLORS).map(|color| {
            let swatch = container(space().width(SWATCH).height(SWATCH));
            let swatch = swatch.style(theme::swatch(color, it.color == Some(color)));
            iced::widget::mouse_area(swatch)
                .on_press(more(MoreMessage::NickColor(Some(color))))
                .interaction(iced::mouse::Interaction::Pointer)
                .into()
        });
        let colors = row![none].extend(colors).spacing(8).align_y(Center);
        // Como o nome vai ficar.
        let shown = if it.nick.trim().is_empty() { name } else { it.nick.trim() };
        let sample = text(shorten(shown, 24)).size(15).font(fonts::BOLD);
        let sample = match it.color {
            Some(color) => sample.style(theme::grade(color)),
            None => sample,
        };
        let sample = container(sample).padding([10, 12]).width(Fill).style(theme::inset);
        let go = action(t.save, Kind::Primary, theme::MEDIUM).on_press(save);
        column![title(t.nick), typed, field(t.nick_color, colors), sample]
            .push(footer(self.cancel(), go))
            .spacing(18)
            .into()
    }

    /// Os bots do servidor, à administração.
    pub fn bot_rows(self, live: &'a HubLive) -> Vec<Element<'a, Message>> {
        let t = &self.t.hub;
        let rows = live.state.members.iter().filter(|it| it.made).map(|bot| {
            let name = text(shorten(&bot.name, 24)).size(13).font(fonts::SEMIBOLD);
            let words = if bot.online { t.bot_on } else { t.bot_off };
            let words = column![name, caption(words)].spacing(1).width(Fill);
            let icon = icons::icon(Icon::Bot, 16.0, |c| c.info);
            let drop = tool(Icon::Close, Kind::Quiet);
            let drop = drop.on_press(more(MoreMessage::DropBot(bot.key)));
            let line = row![icon, words, hinted(drop, t.bot_drop)].spacing(12).align_y(Center);
            container(line).padding([8, 8]).into()
        });
        rows.collect()
    }

    /// Criar um bot e, criado, a chave dele.
    pub fn bot_dialog(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let it = &self.hubs.more;
        if let Some(bot) = &it.made {
            let key = text(bot.to_string()).size(12).font(fonts::CODE);
            let key = key.wrapping(text::Wrapping::WordOrGlyph);
            let key = container(key).padding(12).width(Fill).style(theme::inset);
            let label =
                if it.copied.is_some() { self.t.friends.copied } else { self.t.friends.copy };
            let copy = action(label, Kind::Primary, theme::MEDIUM);
            let copy = copy.on_press(more(MoreMessage::CopyBot));
            let help = action(t.bot_help, Kind::Secondary, theme::LARGE);
            let help = help.on_press(more(MoreMessage::BotHelp));
            let content = column![title(t.bot_key), quiet(t.bot_key_text), key];
            return content.push(footer(help, copy)).spacing(16).into();
        }
        let ready = (!it.bot.trim().is_empty()).then(|| more(MoreMessage::MakeBot));
        let name = input(t.bot_name, &it.bot, |name| more(MoreMessage::BotName(name)));
        let name = name.on_submit_maybe(ready.clone());
        let live = self.shown();
        let grades = live.filter(|live| !live.state.grades.is_empty()).map(|live| {
            let all = live.state.grades.iter().map(|grade| {
                let is_on = it.bot_grades.contains(&grade.id);
                (shorten(&grade.name, 24), is_on, HubMessage::More(MoreMessage::BotGrade(grade.id)))
            });
            field(t.bot_grades, chips(all))
        });
        let go = action(t.bot_new, Kind::Primary, theme::LARGE).on_press_maybe(ready);
        column![title(t.bot_new), field(t.bot_name, name)]
            .push(grades)
            .push(footer(self.cancel(), go))
            .spacing(20)
            .into()
    }

    /// O que vem depois do que toca agora.
    pub fn queue(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let next = self.home.music.map_or(&[][..], |music| &music.next);
        let rows = next.iter().enumerate().map(|(at, name)| {
            let number = caption((at + 1).to_string()).width(22);
            let name = text(shorten(name, 60)).size(13).wrapping(text::Wrapping::None);
            row![number, name].spacing(6).align_y(Center).height(28).into()
        });
        let list: Element<'a, Message> = if next.is_empty() {
            container(quiet(t.music_no_next)).center_x(Fill).padding([28, 0]).into()
        } else {
            super::extra::up_to(360.0, column(rows), next.len() > 10)
        };
        let close = action(self.t.actions.dismiss, Kind::Secondary, theme::MEDIUM);
        let close = container(close.on_press(send(HubMessage::Open(None)))).align_right(Fill);
        column![title(t.music_next), list, close].spacing(16).into()
    }

    /// O que um bot toca no canal de voz, em cima dos controles. `is_still`: há outro programa na frente.
    pub fn music(
        self,
        by: &'a str,
        tuned: Tuned<'a>,
        volume: (u8, bool),
        is_still: bool,
    ) -> Element<'a, Message> {
        let tint = tuned.art.map(|it| it.tint);
        let bar = responsive(move |size| self.music_line(by, tuned, volume, is_still, size.width));
        container(bar).height(BAR).width(Fill).style(theme::sleeve(tint)).into()
    }

    fn music_line(
        self,
        by: &'a str,
        Tuned { music, at, can_stop, art, bands, has_verses }: Tuned<'a>,
        (volume, is_off): (u8, bool),
        is_still: bool,
        width: f32,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        // “Nome · Artista”: o artista vai na linha de baixo.
        let (title, artist) = music.title.split_once(" · ").unwrap_or((&music.title, ""));
        let title = text(shorten(title, 60)).size(14).font(fonts::BOLD);
        let time = |millis| clock(std::time::Duration::from_millis(millis));
        let when = (!music.live).then(|| format!("{} / {}", time(at), time(music.lasts)));
        let artist = Some(shorten(artist, 40)).filter(|it| !it.is_empty());
        let below = [artist, Some((t.music_by)(&shorten(by, 20))), when];
        let below = below.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let words = column![
            title.wrapping(text::Wrapping::None),
            caption(below).wrapping(text::Wrapping::None)
        ];
        let sleeve = music.sleeve.as_deref();
        let is_paused = sleeve.is_some_and(|it| it.paused);
        let is_moving = !is_paused && !is_still;
        let cover = art.map(|it| it.picture.clone());
        let mark = cover.is_none().then(|| {
            container(icons::icon(Icon::Music, 18.0, |c| c.text)).center(super::record::COVER)
        });
        let tint = art.map(|it| it.tint);
        let disc = stack![super::record::disc(cover, tint, is_moving)].push(mark);

        let is_wide = width >= WIDE;
        let verses = sleeve.map_or(&[][..], |it| &it.verses);
        let shows_verses = has_verses && !verses.is_empty();
        let middle = is_wide.then(|| match bands {
            Some(_) | None if shows_verses => {
                super::record::lyrics(verses, at, is_paused, is_still)
            }
            Some(bands) => super::record::spectrum(Some(bands.clone()), is_moving),
            None => space().into(),
        });
        let toggle = (is_wide && !verses.is_empty()).then(|| {
            let kind = if has_verses { Kind::Primary } else { Kind::Secondary };
            let label = text(t.music_verses).size(13).font(fonts::SEMIBOLD);
            let label =
                row![super::button::mark(Icon::Verses, 15.0), label.wrapping(text::Wrapping::None)];
            button(label.spacing(7).align_y(Center))
                .kind(kind)
                .padding([6, 10])
                .on_press(more(MoreMessage::Verses))
        });
        let next = (!music.next.is_empty()).then(|| {
            let count = text(music.next.len()).size(11).font(fonts::BOLD);
            let count = container(count).padding([2, 7]).style(theme::chip);
            let label = is_wide.then(|| {
                let label = text(t.music_next).size(13).font(fonts::SEMIBOLD);
                label.wrapping(text::Wrapping::None)
            });
            let label = row![super::button::mark(Icon::Queue, 15.0)].push(label).push(count);
            button(label.spacing(8).align_y(Center))
                .kind(Kind::Secondary)
                .padding([5, 10])
                .on_press(send(HubMessage::Open(Some(HubDialog::Queue))))
        });
        let skip = music.skips.then(|| {
            let skip = tool(Icon::Next, Kind::Quiet).on_press(more(MoreMessage::SkipMusic));
            hinted(skip, t.music_skip)
        });
        let mute = tool(
            if is_off { Icon::SoundOff } else { Icon::Sound },
            if is_off { Kind::Deaf } else { Kind::Quiet },
        );
        let mute = mute.on_press(more(MoreMessage::MuteMusic));
        let room = &self.t.room;
        let mute = hinted(mute, if is_off { room.unsilence } else { room.silence });
        let volume = if is_off { 0 } else { volume };
        let slider = super::widgets::grip(volume.into(), 100, |percent| {
            more(MoreMessage::MusicVolume(u8::try_from(percent).unwrap_or(100)))
        });
        let slider = super::hint::hint(
            container(slider).width(VOLUME),
            t.music_volume,
            super::hint::Side::Above,
        );
        let stop = can_stop.then(|| {
            let stop = tool(Icon::Close, Kind::Quiet).on_press(more(MoreMessage::StopMusic));
            row![rule(), hinted(stop, t.music_stop)].spacing(8).align_y(Center)
        });
        // Com algo no meio, o nome tem uma largura certa, e o meio não anda quando a música muda.
        let words = container(words).clip(true);
        let words = if middle.is_some() { words.width(NAME) } else { words.width(Fill) };
        let middle = middle.map(|it| container(it).width(Fill).center_x(Fill));
        let line = row![disc, words]
            .push(middle)
            .push(toggle)
            .push(next)
            .push(skip)
            .push(row![rule(), mute, slider].spacing(8).align_y(Center))
            .push(stop);
        container(line.spacing(10).align_y(Center)).padding([0, 8]).center_y(Fill).into()
    }
}

/// Uma linha em pé entre os botões.
fn rule<'a>() -> Element<'a, Message> {
    container(space()).width(1).height(20).style(theme::rule).into()
}

/// O nome de alguém, com a cor que escolheu para ele.
pub fn colored<'a>(name: text::Text<'a>, member: Option<&Member>) -> text::Text<'a> {
    match member.and_then(|member| member.color) {
        Some(color) => name.style(theme::grade(color)),
        None => name,
    }
}
