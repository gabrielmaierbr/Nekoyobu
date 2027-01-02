//! Gerenciar: o que há em um servidor, uma parte de cada vez.

use iced::widget::{column, container, row, space, text};
use iced::{Center, Element, Fill, Length, Padding};
use nekoyobu_hub::{
    Access, Channel, Limits, Member, Mode, Mood, Phase, Power, RadioRules, Rest, Role, Sign,
};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{PublicKey, shown_id};
use nekoyobu_storage::SavedServer;

use super::button::{Button, button, mark};
use super::call::hinted;
use super::extra::{talks, up_to};
use super::files::size;
use super::hubs::{
    HubView, SIGNS, chips, grades_of, has_faces, has_grades, has_signs, mode_mark, send, status,
    toggled, tool, version,
};
use super::icons::{self, Icon};
use super::menu::{self, Item, Menu, Target};
use super::motion::enter;
use super::peek::{Whom, keep, peek};
use super::sheet::{BETWEEN, columns, group, head, ruled, seek, sheet};
use super::shell::{GAP, block, line};
use super::staff::span;
use super::theme::{self, Kind, Pick, Voice};
use super::widgets::{
    action, avatar, caption, field, footer, input, level, long_select, option, quiet, scroll,
    select, shorten, small, tally, title, with_icon,
};
use super::{fonts, friends, widgets};
use crate::app::{
    DoorMessage, Duty, HubDialog, HubLive, HubMessage, ManageMessage, Message, Plan, Presence,
    Rooms, Section, mood_name, read_place,
};
use crate::emoji::flat;
use crate::portraits::Shape;

/// Linhas mais compridas que isto cansam a leitura: em uma janela grande, sobra dos lados.
const WIDEST: f32 = 1180.0;
/// E a de uma coluna só de cartões.
const ONE_COLUMN: f32 = 720.0;
const TWO_COLUMNS: f32 = 820.0;
/// A partir desta largura, a entrada, os convites e as regras ficam ao lado dos membros.
const BESIDE: f32 = 1280.0;
/// Mais baixa que isto, tudo rola junto: com o título parado, sobrariam duas linhas.
const LOW: f32 = 520.0;
/// Sem lugar para a coluna do status, e sem lugar para as duas do meio dos canais.
const NARROW: f32 = 620.0;
const ROOMY: f32 = 860.0;
const SAVE: f32 = 84.0;
const FACE: f32 = 34.0;
const MARK: f32 = 34.0;

/// Os grupos do menu, na ordem.
const GROUPS: [&[Section]; 3] = [
    &[Section::Overview, Section::Megaphone, Section::Channels, Section::Bots, Section::Sounds],
    &[
        Section::Members,
        Section::Grades,
        Section::Entry,
        Section::Rules,
        Section::Reports,
        Section::Banned,
    ],
    &[Section::Safety],
];

impl Section {
    fn face(self, t: &Texts) -> (Icon, &'static str) {
        let h = &t.hub;
        match self {
            Self::Overview => (Icon::Grid, h.overview),
            Self::Megaphone => (Icon::Megaphone, h.megaphone),
            Self::Channels => (Icon::Hash, h.channels),
            Self::Bots => (Icon::Bot, h.bots),
            Self::Sounds => (Icon::Sound, h.sounds),
            Self::Members => (Icon::People, h.members),
            Self::Grades => (Icon::Tag, h.grades),
            Self::Entry => (Icon::Ticket, h.entry),
            Self::Rules => (Icon::Book, h.rules),
            Self::Reports => (Icon::Flag, h.reports),
            Self::Banned => (Icon::Forbidden, h.banned_people),
            Self::Safety => (Icon::Lock, h.safety),
        }
    }
}

/// O lugar que uma parte tem para o que mostra.
#[derive(Clone, Copy)]
struct Room {
    width: f32,
    /// A janela é baixa.
    is_low: bool,
    /// Há lugar de sobra: as linhas respiram mais.
    is_airy: bool,
}

/// O que rola em uma parte e, em uma lista, o nome das colunas, que fica parado.
#[derive(Default)]
struct Body<'a> {
    names: Option<Element<'a, Message>>,
    content: Option<Element<'a, Message>>,
}

impl<'a> From<Option<Element<'a, Message>>> for Body<'a> {
    fn from(content: Option<Element<'a, Message>>) -> Self {
        Self { names: None, content }
    }
}

/// Uma opção de uma lista, com o nome dela.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Choice<T>(T, String);

impl<T> std::fmt::Display for Choice<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

/// Uma lista com `now` escolhido. O que não está entre as opções aparece no fim.
pub fn choose<'a, T: Clone + PartialEq + 'a>(
    all: impl IntoIterator<Item = T>,
    now: T,
    name: impl Fn(&T) -> String,
    pick: impl Fn(T) -> Message + 'a,
) -> Element<'a, Message> {
    let mut all: Vec<_> = all.into_iter().map(|it| Choice(it.clone(), name(&it))).collect();
    let now = Choice(now.clone(), name(&now));
    if !all.contains(&now) {
        all.push(now.clone());
    }
    let pick = move |Choice(it, _)| pick(it);
    if all.len() > 8 { long_select(all, Some(now), pick) } else { select(all, Some(now), pick) }
}

const fn manage(message: ManageMessage) -> Message {
    send(HubMessage::Manage(message))
}

const fn open(dialog: HubDialog) -> Message {
    send(HubMessage::Open(Some(dialog)))
}

const fn go(section: Section) -> Message {
    manage(ManageMessage::Section(section))
}

/// A largura do menu.
fn side_of(width: f32) -> f32 {
    if width < 760.0 { 190.0 } else { (width * 0.24).clamp(212.0, 258.0) }
}

/// Uma célula, com a parte da linha que lhe cabe.
fn cell<'a>(content: impl Into<Element<'a, Message>>, part: u16) -> Element<'a, Message> {
    container(content).width(Length::FillPortion(part)).clip(true).into()
}

/// Uma palavra em uma célula.
fn word<'a>(label: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    caption(label).size(13).wrapping(text::Wrapping::None).into()
}

/// O nome das colunas, no lugar das de cada linha. `gap`: o que há entre elas.
fn heads<'a>(
    all: impl IntoIterator<Item = (&'a str, u16)>,
    gap: f32,
    end: f32,
) -> Element<'a, Message> {
    let all = all.into_iter().map(|(label, part)| cell(group(label), part));
    let all = row(all).push(space().width(end)).spacing(gap).align_y(Center);
    // À direita fica a barra de rolagem.
    let all = container(all).padding(Padding::from([0, 8]).bottom(8));
    column![all, line()].into()
}

/// Uma linha da lista que se abre inteira, com o lápis no fim.
fn opens<'a>(cells: Vec<Element<'a, Message>>, height: f32, press: Message) -> Button<'a, Message> {
    let pencil = container(mark(Icon::Pencil, 15.0)).center_x(MARK);
    let cells = row(cells).push(pencil).spacing(10).align_y(Center);
    button(container(cells).center_y(Fill))
        .kind(Kind::Quiet)
        .padding([0, 8])
        .width(Fill)
        .height(height)
        .on_press(press)
}

/// Linhas com um traço entre elas ou, sem nenhuma, o que dizer.
fn rows<'a>(all: Vec<Element<'a, Message>>, none: &'a str) -> Element<'a, Message> {
    if all.is_empty() {
        return container(quiet(none)).center_x(Fill).padding([32, 0]).into();
    }
    ruled(all, 0.0)
}

/// O botão do alto, à direita.
fn create<'a>(label: &'a str, press: Option<Message>) -> Element<'a, Message> {
    let size = (theme::MEDIUM + 18.0, theme::CONTROL);
    with_icon(Icon::Add, label, (13.0, 8.0), Kind::Primary, size).on_press_maybe(press).into()
}

/// Uma ação que apaga, sem chamar atenção.
fn drops<'a>(label: &'a str, press: Message) -> Element<'a, Message> {
    let words = text(label).size(13).font(fonts::BOLD).style(theme::tinted(|c| c.danger));
    button(container(words).center_y(Fill))
        .kind(Kind::Quiet)
        .padding([0, 10])
        .height(theme::CONTROL)
        .on_press(press)
        .into()
}

/// O papel de alguém, com o desenho e a cor dele.
fn duty<'a>(icon: Icon, label: &'a str, color: Pick) -> Element<'a, Message> {
    let label = text(label).size(12).font(fonts::SEMIBOLD).style(theme::tinted(color));
    let label = level(label.wrapping(text::Wrapping::None));
    row![icons::icon(icon, 14.0, color), label].spacing(6).align_y(Center).into()
}

impl<'a> HubView<'a> {
    /// As partes que cabem a mim neste servidor, agora.
    fn sections(self, live: &HubLive) -> Vec<Section> {
        let state = &live.state;
        if state.phase != Phase::Open {
            return vec![Section::Overview];
        }
        let is_admin = state.role >= Role::Admin;
        let can_people = state.can(self.me, Power::People);
        let has = |section: &Section| match section {
            Section::Overview | Section::Members => true,
            Section::Channels => state.can(self.me, Power::Channels),
            Section::Megaphone => is_admin && state.has_megaphone,
            Section::Bots => is_admin && state.is_newest,
            Section::Sounds => state.role == Role::Owner && talks(&state.running),
            Section::Grades => is_admin && has_grades(&state.running),
            Section::Entry => {
                (can_people && state.is_newest) || (is_admin && state.approval.is_some())
            }
            Section::Rules => {
                state.order.as_ref().is_some_and(|it| is_admin || !it.text.is_empty())
            }
            Section::Reports => !state.reports.is_empty(),
            Section::Banned => !state.banned.is_empty(),
            Section::Safety => state.rules.is_some(),
        };
        GROUPS.concat().into_iter().filter(has).collect()
    }

    /// À esquerda, as partes. No resto, a que está aberta.
    pub fn manage(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
    ) -> Element<'a, Message> {
        iced::widget::responsive(move |whole| {
            let all = self.sections(live);
            let wanted = self.hubs.managing.section(&saved.key);
            let now = [wanted, Section::Members].into_iter().find(|it| all.contains(it));
            let now = now.unwrap_or(Section::Overview);
            let is_low = whole.height < LOW;
            let side = side_of(whole.width);
            let parts = self.parts((index, saved, live), &all, now, whole.height);
            let is_admin = live.state.role >= Role::Admin;
            let has_more = whole.width >= BESIDE && now == Section::Members && is_admin;
            let more = if has_more { (whole.width * 0.23).clamp(300.0, 375.0) } else { 0.0 };
            let taken = side + GAP + if has_more { more + GAP } else { 0.0 };
            let padding = if whole.width < 760.0 { 14.0 } else { 22.0 };
            let width = (whole.width - taken - 2.0 * padding).min(WIDEST);
            let room = Room { width, is_low, is_airy: whole.width >= BESIDE && !is_low };
            let page = match now {
                Section::Overview => self.overview(index, saved, live, room),
                Section::Channels => self.channel_page(live, room),
                Section::Megaphone => {
                    self.page(room, now, None, vec![], Some(self.megaphone_page(live)).into())
                }
                Section::Bots => self.bot_page(live, room),
                Section::Sounds => self.sound_page(live, room),
                Section::Members => self.member_page(index, live, room, has_more),
                Section::Grades => self.grade_page(live, room),
                Section::Entry => self.entry_page(live, room),
                Section::Rules => {
                    self.page(room, now, None, vec![], self.manage_order(live).into())
                }
                Section::Reports => {
                    self.page(room, now, None, vec![], self.manage_reports(live).into())
                }
                Section::Banned => {
                    self.page(room, now, None, vec![], Some(self.banned(live)).into())
                }
                Section::Safety => self.safety_page(live, room),
            };
            let page = container(page).max_width(WIDEST).width(Fill).height(Fill);
            let page = block(container(page).center_x(Fill).padding(padding));
            let more = has_more.then(|| {
                let cards =
                    [self.entry_card(live), self.manage_invites(live), self.manage_order(live)];
                let cards = column(cards.into_iter().flatten()).spacing(GAP);
                container(scroll(cards)).width(more)
            });
            let page = enter(now as u64, page);
            row![container(parts).width(side), page].push(more).spacing(GAP).into()
        })
        .into()
    }

    /// O servidor, as partes dele em grupos e, embaixo, como sair.
    fn parts(
        self,
        (index, saved, live): (usize, &'a SavedServer, &'a HubLive),
        all: &[Section],
        now: Section,
        height: f32,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let is_low = height < LOW;
        let each = if is_low { 31.0 } else { (height * 0.05).clamp(33.0, 40.0) };
        // Em uma janela baixa, o nome no alto da tela já diz de que servidor se trata.
        let who = (!is_low).then(|| {
            let photo = live.state.key.and_then(|key| self.portraits.of_member(key));
            let face = avatar(&saved.name, index + 1, 42.0, Voice::Quiet, photo);
            let below: Element<'a, Message> = match status(self.t, saved, Some(live)) {
                Some((words, color)) => caption(words).style(theme::tinted(color)).into(),
                None => self.my_duty(live),
            };
            let name = text(shorten(&saved.name, 34)).size(14).font(fonts::BOLD);
            let who = row![face, column![name, below].spacing(2).width(Fill)].spacing(12);
            column![container(who.align_y(Center)).padding([16, 14]), line()]
        });
        let mut list = column![].spacing(2);
        for (part, name) in GROUPS.iter().zip([t.server, t.community, t.my_account]) {
            let mut mine = part.iter().filter(|it| all.contains(it)).peekable();
            if mine.peek().is_none() {
                continue;
            }
            let above = if is_low { 8 } else { 14 };
            list = list.push(container(group(name)).padding(Padding::from([4, 11]).top(above)));
            for section in mine {
                list = list.push(self.part(live, *section, *section == now, each));
            }
        }
        let list = scroll(container(list).padding(Padding::new(10.0).top(0)));
        let out = self
            .way_out(index, saved, live)
            .map(|out| column![line(), container(out.height(each.max(36.0))).padding([8, 10])]);
        block(column![].push(who).push(container(list).height(Fill)).push(out))
    }

    /// O que sou aqui: é o que decide as partes que aparecem.
    fn my_duty(self, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        let mine = live.state.members.iter().find(|it| Some(it.key) == self.me);
        let has =
            |grade: &&nekoyobu_hub::Grade| mine.is_some_and(|it| it.grades.contains(&grade.id));
        match live.state.role {
            Role::Owner => duty(Icon::Crown, t.one_owner, |c| c.warning),
            Role::Admin => duty(Icon::Shield, t.one_admin, |c| c.accent),
            // Um cargo que cuida de algo também diz o que a pessoa é.
            Role::Member => {
                match live.state.grades.iter().filter(|it| !it.powers.is_empty()).find(has) {
                    Some(grade) => {
                        let name = text(shorten(&grade.name, 24)).size(12).font(fonts::SEMIBOLD);
                        let name = name.wrapping(text::Wrapping::None);
                        name.style(theme::grade(grade.color)).into()
                    }
                    None => caption(t.one_member).into(),
                }
            }
        }
    }

    fn part(
        self,
        live: &HubLive,
        section: Section,
        is_now: bool,
        height: f32,
    ) -> Element<'a, Message> {
        let (icon, label) = section.face(self.t);
        let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
        let state = &live.state;
        // O que espera alguém fica em amarelo, como tudo o que há por ler.
        let waits = match section {
            Section::Entry => state.waiting.len(),
            Section::Reports => state.reports.len(),
            _ => 0,
        };
        let count: Option<Element<'a, Message>> = match section {
            Section::Members => Some(caption(state.members.len().to_string()).into()),
            _ => (waits > 0).then(|| tally(waits.to_string())),
        };
        let line = row![mark(icon, 17.0), container(level(label)).width(Fill).clip(true)];
        let line = line.push(count).spacing(10).align_y(Center);
        button(container(line).center_y(Fill))
            .kind(if is_now { Kind::Selected } else { Kind::Quiet })
            .padding([0, 12])
            .width(Fill)
            .height(height)
            .on_press(go(section))
            .into()
    }

    /// Sair, ou só tirar da lista. Nada enquanto ele funciona aqui: a chave sairia junto.
    fn way_out(
        self,
        index: usize,
        saved: &SavedServer,
        live: &HubLive,
    ) -> Option<Button<'a, Message>> {
        let t = &self.t.hub;
        let is_inside = live.state.phase == Phase::Open && live.state.role != Role::Owner;
        let (label, dialog) = if is_inside {
            (t.leave, HubDialog::Quit(false))
        } else if saved.here {
            return None;
        } else {
            (t.remove, HubDialog::Leave(index))
        };
        let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
        let label = label.style(theme::tinted(|c| c.danger));
        let line = row![icons::icon(Icon::Exit, 17.0, |c| c.danger), level(label)];
        let line = container(line.spacing(10).align_y(Center)).center_y(Fill);
        Some(button(line).kind(Kind::Quiet).padding([0, 12]).width(Fill).on_press(open(dialog)))
    }

    /// Uma parte: o nome, a ação dela, o que fica parado e o que rola.
    fn page(
        self,
        room: Room,
        section: Section,
        action: Option<Element<'a, Message>>,
        above: Vec<Element<'a, Message>>,
        body: Body<'a>,
    ) -> Element<'a, Message> {
        let name = text(section.face(self.t).1).size(22).font(fonts::BOLD);
        self.titled(room, name.into(), action, above, body)
    }

    fn titled(
        self,
        room: Room,
        name: Element<'a, Message>,
        action: Option<Element<'a, Message>>,
        above: Vec<Element<'a, Message>>,
        body: Body<'a>,
    ) -> Element<'a, Message> {
        let head = row![container(name).width(Fill).clip(true)].push(action).spacing(12);
        let head = head.align_y(Center).height(theme::CONTROL);
        let fixed = column![head].extend(above).spacing(14);
        let Body { names, content } = body;
        if room.is_low {
            scroll(fixed.push(column![].push(names).push(content)))
        } else {
            let has_names = names.is_some();
            let names =
                names.map(|names| container(names).padding(Padding::ZERO.right(widgets::BAR)));
            let roll = if has_names { widgets::scroll_list } else { scroll };
            fixed.push(column![].push(names).push(content.map(roll))).into()
        }
    }

    /// Cartões em duas colunas ou, sem lugar, em uma.
    fn cards(room: Room, all: [Vec<Element<'a, Message>>; 2]) -> Element<'a, Message> {
        let is_wide = room.width >= TWO_COLUMNS && all.iter().all(|side| !side.is_empty());
        let most = if is_wide { WIDEST } else { ONE_COLUMN };
        container(columns(is_wide, (1, 1), all)).max_width(most).into()
    }

    /// Imagem, nome, onde ele fica, espaço e versão.
    fn overview(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
        room: Room,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let is_open = live.state.phase == Phase::Open;
        let wide = room.width >= TWO_COLUMNS;
        let each = if wide { (room.width - BETWEEN) / 2.0 } else { room.width.min(ONE_COLUMN) };
        let used = live.state.limits.filter(|_| is_open).map(|limits| {
            #[allow(clippy::cast_precision_loss)]
            let part = limits.used as f32 / limits.total.max(1) as f32;
            let words = (t.used)(&size(limits.used, self.t), &size(limits.total, self.t));
            let bar = iced::widget::progress_bar(0.0..=1.0, part).girth(6).style(theme::meter);
            let running = live.state.running.as_str();
            let running = if version(running) < version(env!("CARGO_PKG_VERSION")) {
                caption((t.old_server)(running)).style(theme::tinted(|c| c.warning))
            } else {
                caption((t.running)(running))
            };
            let used = row![caption(words)].push(self.free_space(live)).spacing(12);
            let content = column![head(Icon::File, t.storage), bar, used]
                .push(self.space_choices(live))
                .push(line())
                .push(running);
            sheet(content.spacing(12)).into()
        });
        let first = if is_open {
            self.identity(index, saved, live, each)
        } else {
            sheet(container(self.waiting(saved, live, false)).height(250)).padding(0).into()
        };
        let place = self.connection(saved, live);
        let used = used.into_iter();
        let all = if wide {
            [std::iter::once(first).chain(used).collect(), vec![place]]
        } else {
            [[first, place].into_iter().chain(used).collect(), vec![]]
        };
        let all = Self::cards(room, all);
        self.page(room, Section::Overview, None, vec![], Some(all).into())
    }

    /// O nome é de quem é dono. As imagens, também da administração.
    fn identity(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
        width: f32,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let photo = live.state.key.and_then(|key| self.portraits.of_member(key));
        let face = avatar(&saved.name, index + 1, 60.0, Voice::Quiet, photo);
        let online = super::hubs::online(self.t, live.state.online());
        let name = text(shorten(&saved.name, 40)).size(16).font(fonts::BOLD);
        let who = row![face, column![name, online].spacing(3).width(Fill)];
        let who = who.spacing(14).align_y(Center);
        let is_owner = live.state.role == Role::Owner;
        let running = version(&live.state.running);
        let is_admin = live.state.role >= Role::Admin && running >= SIGNS;
        let pick = |choose, drop, has_one: bool, words: (&'a str, &'a str)| {
            let choose = small(words.0, Kind::Secondary, 0.0).width(Fill).on_press(send(choose));
            let remove = small(words.1, Kind::Quiet, 0.0).width(Fill).on_press(send(drop));
            column![choose].push(has_one.then_some(remove)).spacing(6).width(Fill)
        };
        let image = ((is_owner && running >= [0, 13, 0]) || is_admin).then(|| {
            let words = (self.t.settings.photo_choose, t.drop_image);
            let has_one = live.state.image.is_some();
            pick(HubMessage::ChooseImage, HubMessage::DropImage, has_one, words)
        });
        let of = Sign::Server;
        let banner = is_admin.then(|| {
            let (choose, drop) =
                (HubMessage::ChooseSign(index, of), HubMessage::DropSign(index, of));
            pick(choose, drop, live.state.sign(of).is_some(), (t.sign_choose, t.sign_drop))
        });
        let shown = live.state.key.and_then(|key| self.portraits.sign(key, of));
        let shown = shown.map(|shown| {
            let picture = super::profile::banner(Some(shown), index, theme::RADIUS.into());
            let inside = width - 2.0 * super::sheet::INSIDE;
            container(picture).height((inside / Shape::Wide.ratio()).floor())
        });
        let has_tools = image.is_some() || banner.is_some();
        let tools = has_tools.then(|| row![].push(image).push(banner).spacing(8));
        let rename = is_owner.then(|| {
            let is_new = self.hubs.name.trim() != saved.name && !self.hubs.name.trim().is_empty();
            let ready = is_new.then(|| send(HubMessage::Rename));
            let name = input(t.name, &self.hubs.name, |name| send(HubMessage::Name(name)));
            self.saving(t.name, name.on_submit_maybe(ready.clone()), ready)
        });
        let age = is_admin.then(|| self.age_mark(live, of)).flatten();
        sheet(column![who].push(shown).push(tools).push(rename).push(age).spacing(16)).into()
    }

    fn free_space(self, live: &HubLive) -> Option<Element<'a, Message>> {
        let free = live.state.rules.as_ref()?.space?.free?;
        let words = (self.t.hub.space_free)(&size(free, self.t));
        Some(container(caption(words)).align_right(Fill).into())
    }

    /// Quanto cabe, e o tamanho de cada arquivo. Só para o dono, até onde quem hospeda deixou.
    fn space_choices(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        const GB: u64 = 1 << 30;
        const MB: u64 = 1 << 20;
        const TOTALS: [u64; 9] =
            [GB, 5 * GB, 10 * GB, 20 * GB, 50 * GB, 100 * GB, 200 * GB, 500 * GB, 1024 * GB];
        const FILES: [u64; 9] =
            [10 * MB, 25 * MB, 50 * MB, 100 * MB, 250 * MB, 500 * MB, GB, 2 * GB, 5 * GB];
        let t = &self.t.hub;
        let now = live.state.limits?;
        let most = live.state.rules.as_ref()?.space?.most?;
        let name = |it: &u64| super::files::round_size(*it, self.t);
        let fits = |all: [u64; 9], most: u64| {
            let mut all: Vec<_> = all.into_iter().filter(|it| *it <= most).collect();
            // O máximo de quem hospeda também é uma escolha, se ele é um número redondo.
            all.extend((most.is_multiple_of(MB) && !all.contains(&most)).then_some(most));
            all
        };
        let pick = |total, file| send(HubMessage::Space(Some(Limits { total, file, used: 0 })));
        let totals =
            choose(fits(TOTALS, most.total), now.total, name, move |it| pick(it, now.file));
        let files = fits(FILES, most.file.min(now.total));
        let files = choose(files, now.file, name, move |it| pick(now.total, it));
        let totals = field(t.space_total, totals).width(Fill);
        Some(row![totals, field(t.space_file, files).width(Fill)].spacing(12).into())
    }

    /// Onde ele fica.
    fn connection(self, saved: &'a SavedServer, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        // Enquanto ele não existe em lugar nenhum, não há endereço nem o que levar para outro.
        let is_blank = saved.folder.is_none() && saved.seen.is_empty();
        if is_blank && super::hubs::can_host(saved, live) {
            let content = column![head(Icon::Link, t.connection)];
            return sheet(content.push(self.hosting(saved, live)).spacing(16)).into();
        }
        let place = read_place(&self.hubs.address).filter(|place| *place != saved.address);
        let ready = place.map(|_| send(HubMessage::SaveAddress));
        let address = input(t.address_hint, &self.hubs.address, |it| send(HubMessage::Address(it)));
        let label = if saved.here { t.server_code } else { t.address };
        let address = self.saving(label, address.on_submit_maybe(ready.clone()), ready);
        // Quem criou aqui tem a chave: é o único lugar de onde ela sai.
        let kit = (!saved.setup.is_empty()).then(|| {
            let export = small(t.export, Kind::Secondary, 0.0).width(Fill);
            let export = export.on_press(send(HubMessage::Export));
            column![line(), caption(t.export_note), export].spacing(12)
        });
        let content = column![head(Icon::Link, t.connection), address];
        sheet(content.push(self.hosting(saved, live)).push(kit).spacing(16)).into()
    }

    /// Um campo com o botão de salvar, que só acende quando há o que salvar.
    pub fn saving(
        self,
        label: &'a str,
        input: iced::widget::TextInput<'a, Message>,
        ready: Option<Message>,
    ) -> Element<'a, Message> {
        let save = action(self.t.hub.save, Kind::Primary, SAVE).on_press_maybe(ready);
        field(label, row![input, save].spacing(8)).into()
    }

    /// Quem é do servidor, com o que faz nele e como está.
    fn member_page(
        self,
        index: usize,
        live: &'a HubLive,
        room: Room,
        has_more: bool,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let it = &self.hubs.managing;
        let wanted = flat(it.seek.trim());
        let mut all: Vec<_> = live.state.members.iter().enumerate().collect();
        all.sort_by_cached_key(|(_, member)| flat(&member.name));
        all.retain(|(_, member)| {
            let duty = match it.duty {
                Duty::All => true,
                Duty::Staff => member.role >= Role::Admin,
                Duty::Members => member.role == Role::Member && !member.bot,
                Duty::Bots => member.bot,
            };
            let mood = self.mood_of(member).filter(|mood| *mood != Mood::Invisible);
            let presence = match it.presence {
                Presence::All => true,
                Presence::Online => mood == Some(Mood::Online),
                Presence::Away => mood == Some(Mood::Away),
                Presence::Busy => mood == Some(Mood::Busy),
                Presence::Offline => mood.is_none(),
            };
            duty && presence && (wanted.is_empty() || flat(&member.name).contains(&wanted))
        });
        let count = text(all.len().to_string()).size(13).font(fonts::BOLD);
        let count = container(count).padding([3, 8]).style(theme::badge(|c| c.secondary));
        let name = text(t.members).size(22).font(fonts::BOLD);
        let name = row![name, count].spacing(10).align_y(Center);

        let is_admin = live.state.role >= Role::Admin;
        let door = (is_admin && !has_more).then(|| self.door_line(live)).flatten();
        let seek = seek(t.find_member, &it.seek, |text| manage(ManageMessage::Seek(text)));
        let duties = [Duty::All, Duty::Staff, Duty::Members, Duty::Bots];
        let duty = choose(
            duties,
            it.duty,
            |it| {
                let name = match it {
                    Duty::All => t.any_duty,
                    Duty::Staff => t.staff,
                    Duty::Members => t.members,
                    Duty::Bots => t.bots,
                };
                name.to_owned()
            },
            |it| manage(ManageMessage::Duty(it)),
        );
        let moods =
            [Presence::All, Presence::Online, Presence::Away, Presence::Busy, Presence::Offline];
        let presence = choose(
            moods,
            it.presence,
            |it| {
                let name = match it {
                    Presence::All => t.any_status,
                    Presence::Online => self.t.moods.online,
                    Presence::Away => self.t.moods.away,
                    Presence::Busy => self.t.moods.busy,
                    Presence::Offline => self.t.friends.offline,
                };
                name.to_owned()
            },
            |it| manage(ManageMessage::Presence(it)),
        );
        let tools: Element<'a, Message> = if room.width < NARROW {
            let filters = row![duty, presence].spacing(8);
            column![seek, filters].spacing(8).into()
        } else {
            let side = |list| container(list).width(168);
            row![container(seek).width(Fill), side(duty), side(presence)].spacing(10).into()
        };
        let is_narrow = room.width < NARROW;
        let mut names = vec![(t.column_name, 11), (t.column_duty, 5)];
        names.extend((!is_narrow).then_some((self.t.moods.status, 4)));
        let above = [
            self.wishes(live).map(|it| container(it).max_width(ONE_COLUMN).into()),
            self.askers(live),
            door,
            Some(tools),
        ];
        let names = heads(names, 0.0, 2.0 * theme::CONTROL_SMALL);
        let list =
            all.into_iter().map(|(at, member)| self.member_row(index, live, (at, member), room));
        let list = rows(list.collect(), self.t.friends.nobody);
        let invite =
            self.can_invite(live).then(|| create(t.invite_new, Some(open(HubDialog::Invite))));
        self.titled(
            room,
            name.into(),
            invite,
            above.into_iter().flatten().collect(),
            Body { names: Some(names), content: Some(list) },
        )
    }

    /// Eu me vejo como escolhi aparecer, mesmo invisível para os outros.
    fn mood_of(self, member: &Member) -> Option<Mood> {
        if Some(member.key) == self.me {
            Some(self.home.mood)
        } else {
            member.online.then_some(member.mood)
        }
    }

    fn member_row(
        self,
        index: usize,
        live: &'a HubLive,
        (at, member): (usize, &'a Member),
        room: Room,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let key = member.key;
        let mood = self.mood_of(member);
        let is_narrow = room.width < NARROW;
        let is_me = Some(key) == self.me;
        let height = if room.is_airy { 58.0 } else { 47.0 };

        let dot = super::widgets::mood_mark(mood, member.on_phone, 12.0);
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        let face = self.face(at, key, &member.name, FACE);
        let face = container(iced::widget::stack![face, dot]).width(FACE).height(FACE);
        let name = text(shorten(&member.name, 28)).size(14).font(fonts::SEMIBOLD);
        let name = name.wrapping(text::Wrapping::None).style(theme::tinted(|c| c.text));
        let name = super::more::colored(name, Some(member));
        let you = is_me.then(|| caption(self.t.room.you).size(11));
        let is_hushed = member.hushed.contains(&Member::EVERYWHERE) || member.muted.is_some();
        let hushed = is_hushed.then(|| icons::icon(Icon::MicOff, 13.0, |c| c.hushed));
        let name = row![name].push(you).push(hushed).spacing(6).align_y(Center);

        let (words, color): (_, Pick) = match mood {
            Some(mood) => (mood_name(self.t, mood), theme::mood_color(Some(mood))),
            None => (self.t.friends.offline, |c| c.secondary),
        };
        let word_of = |size| caption(words).size(size).style(theme::tinted(color));
        let grades: Vec<_> = grades_of(live, member)
            .map(|grade| {
                let name = text(shorten(&grade.name, 18)).size(11).font(fonts::SEMIBOLD);
                name.wrapping(text::Wrapping::None).style(theme::grade(grade.color)).into()
            })
            .collect();
        let phrase = if is_me { self.home.phrase } else { &member.phrase };
        let below: Option<Element<'a, Message>> = if !grades.is_empty() {
            Some(row(grades).spacing(8).into())
        } else if is_narrow {
            Some(word_of(11).into())
        } else {
            (!phrase.is_empty()).then(|| friends::phrase_line(phrase, 40))
        };
        let words = column![name].push(below).spacing(1);
        let who = row![face, container(words).width(Fill).clip(true)].spacing(11).align_y(Center);
        let who = button(container(who).center_y(Fill)).kind(Kind::Quiet).padding([0, 6]);
        let who = peek(who.width(Fill).height(height - 5.0).on_press(keep(key)), Whom::Key(key));

        let duty = match member.role {
            _ if member.bot => duty(Icon::Bot, t.one_bot, |c| c.info),
            Role::Owner => duty(Icon::Crown, t.one_owner, |c| c.warning),
            Role::Admin => duty(Icon::Shield, t.one_admin, |c| c.accent),
            Role::Member => word(t.one_member),
        };
        let status = (!is_narrow).then(|| {
            let dot = container(space()).width(7).height(7).style(theme::dot_alone(mood));
            let line = row![dot, word_of(13).wrapping(text::Wrapping::None)];
            cell(line.spacing(7).align_y(Center), 4)
        });

        let is_new = !is_me && !self.home.friends.has(key) && !member.bot;
        let befriend = (is_new && self.home.friends.is_on).then(|| {
            let add = Message::Friends(friends::FriendsMessage::AddKey(key));
            hinted(tool(Icon::Friend, Kind::Quiet).on_press(add), self.t.friends.befriend)
        });
        let befriend = befriend.unwrap_or_else(|| space().width(theme::CONTROL_SMALL).into());
        let target = Target::Staff(index_of(self, live).unwrap_or(index), key);
        let more =
            tool(Icon::More, Kind::Quiet).on_press(Message::Menu(Some(Menu { target, at: None })));
        let more = menu::opener(hinted(more, t.members_menu), target);
        let line = row![cell(who, 11), cell(duty, 5)].push(status).push(befriend).push(more);
        let line = container(line.align_y(Center).height(height)).padding([0, 8]);
        menu::spot(line, target)
    }

    fn can_invite(self, live: &HubLive) -> bool {
        live.state.is_newest && live.state.can(self.me, Power::People)
    }

    /// Como se entra, em uma linha, e o caminho para mudar.
    fn door_line(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        let t = &self.t.hub;
        let approval = live.state.approval?;
        let until = live.state.order.as_ref().and_then(|order| order.approval_until);
        let label = if approval || until.is_some() { t.entry_manual } else { t.open_door };
        let words = match until {
            Some(until) => (self.t.justice.approval_until)(&super::hubs::when(until)),
            None => t.entry_on.to_owned(),
        };
        let dot = container(space()).width(7).height(7).style(theme::dot_alone(Some(Mood::Online)));
        let words = caption(words).style(theme::tinted(|c| c.success));
        let change = row![text(t.entry_set).size(12).font(fonts::BOLD), mark(Icon::Forward, 12.0)];
        let change = button(container(change.spacing(8).align_y(Center)).center_y(Fill));
        let change = change.kind(Kind::Quiet).padding([0, 10]).height(theme::CONTROL_SMALL);
        let line = row![
            icons::icon(Icon::Ticket, 17.0, |c| c.accent),
            text(label).size(13).font(fonts::BOLD).wrapping(text::Wrapping::None),
            container(row![dot, words].spacing(7).align_y(Center)).width(Fill).clip(true),
            change.on_press(go(Section::Entry)),
        ];
        let line =
            container(line.spacing(10).align_y(Center)).padding(Padding::from([5, 8]).left(14));
        Some(line.width(Fill).style(theme::sheet).into())
    }

    /// Quem espera para entrar, com lugar para os botões ao lado do nome.
    fn askers(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        if live.state.waiting.is_empty() {
            return None;
        }
        let f = &self.t.friends;
        let all = live.state.waiting.iter().map(|member| {
            let answer = |yes| send(HubMessage::Admit(member.key, yes));
            let name = text(shorten(&member.name, 24)).size(13).font(fonts::BOLD);
            let words = column![name, caption(shown_id(member.key))].spacing(1).width(Fill);
            let button = |label, kind, yes| small(label, kind, theme::SMALL).on_press(answer(yes));
            row![
                words,
                button(f.refuse, Kind::Secondary, false),
                button(f.accept, Kind::Primary, true)
            ]
            .spacing(8)
            .align_y(Center)
            .into()
        });
        let all = ruled(all, 10.0);
        let content = column![head(Icon::Friend, self.t.hub.knocking), all].spacing(14);
        Some(sheet(content).padding(16).into())
    }

    fn entry_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let left = self.entry_card(live).into_iter().collect();
        let right = self.manage_invites(live).into_iter().collect();
        let cards = Self::cards(room, [left, right]);
        let action = self.can_invite(live);
        let action = action.then(|| create(self.t.hub.invite_new, Some(open(HubDialog::Invite))));
        let above = self.askers(live).into_iter().collect();
        self.page(room, Section::Entry, action, above, Some(cards).into())
    }

    /// Se quem chega entra direto, e por quanto tempo precisa ser aceito.
    fn entry_card(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        let t = &self.t.hub;
        let approval = live.state.approval.filter(|_| live.state.role >= Role::Admin)?;
        let change = |on: bool| send(HubMessage::Approval(!on));
        let hint = if approval { t.entry_manual_hint } else { t.open_door_hint };
        let door = option(t.open_door, hint, !approval, change);
        let term = self.approval_time(live).map(|term| column![line(), term].spacing(14));
        let content = column![head(Icon::Ticket, t.entry_head), door].push(term).spacing(16);
        Some(sheet(content).into())
    }

    /// Quem está bloqueado.
    fn banned(self, live: &'a HubLive) -> Element<'a, Message> {
        let all = live.state.banned.iter().map(|member| {
            let name = text(shorten(&member.name, 24)).size(14).font(fonts::SEMIBOLD);
            let words = column![name, caption(shown_id(member.key))].spacing(1).width(Fill);
            let free = small(self.t.hub.unban, Kind::Secondary, theme::MEDIUM);
            let free = free.on_press(send(HubMessage::Unban(member.key)));
            let line = row![words, free].spacing(8).align_y(Center);
            container(line).padding([8, 0]).into()
        });
        container(ruled(all, 0.0)).max_width(ONE_COLUMN).into()
    }

    fn safety_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let [mine, staff] = self.manage_safety(live);
        let left = mine.into_iter().chain(staff).collect();
        let right = self.manage_limits(live).into_iter().collect();
        let cards = Self::cards(room, [left, right]);
        self.page(room, Section::Safety, None, vec![], Some(cards).into())
    }

    fn sound_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let add = create(self.t.hub.sound_add, self.sound_add(live));
        let list = container(self.manage_sounds(live)).max_width(ONE_COLUMN);
        self.page(room, Section::Sounds, Some(add), vec![], Some(list.into()).into())
    }

    fn bot_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let t = &self.t.hub;
        let add = create(t.bot_new, Some(open(HubDialog::Bot)));
        let list = rows(self.bot_rows(live), t.no_bots);
        let radio = self.radio_card(live).into_iter().collect();
        self.page(room, Section::Bots, Some(add), radio, Some(list).into())
    }

    /// Em que canal de texto a rádio atende.
    fn radio_card(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        if cfg!(not(feature = "aeri")) {
            return None;
        }
        let t = &self.t.hub;
        // Um servidor de antes não deixa escolher.
        let now = live.state.rules.as_ref().filter(|it| it.radio.is_some())?.radio_room();
        let all = live.state.channels.iter().map(|it| Some(it.id));
        let name = |it: &Option<i64>| {
            let channel = it.and_then(|id| live.state.channel(id));
            channel.map_or_else(|| t.radio_any.to_owned(), |it| format!("# {}", it.name))
        };
        let pick = |room| send(HubMessage::More(crate::app::MoreMessage::RadioRoom(room)));
        let list = choose(std::iter::once(None).chain(all), now, name, pick);
        let label =
            row![icons::icon(Icon::Music, 16.0, |c| c.secondary), text(t.radio_room).size(14)];
        let label = label.spacing(10).align_y(Center).width(Fill);
        let line = row![label, container(list).max_width(260)].spacing(16).align_y(Center);
        let rules = live.state.rules.as_ref().and_then(|it| it.radio_rules.as_ref());
        let Some(rules) = rules else {
            return Some(sheet(line).padding(16).max_width(ONE_COLUMN).into());
        };
        let set = |rules| {
            let rules = crate::app::MoreMessage::RadioRules(Box::new(rules));
            HubMessage::More(rules)
        };
        let start =
            self.who_of(live, &rules.start, |start| set(RadioRules { start, ..rules.clone() }));
        let asks = self.who_of(live, &rules.ask, |ask| set(RadioRules { ask, ..rules.clone() }));
        // Quem a ligou sempre manda nela. Estes, também.
        let only = Access::Only(Vec::new());
        let mut control = self.who_of(live, rules.control.as_ref().unwrap_or(&only), |it| {
            set(RadioRules { control: Some(it), ..rules.clone() })
        });
        control[1].1 &= rules.control.is_some();
        let starter = set(RadioRules { control: None, ..rules.clone() });
        control.insert(0, (t.radio_starter, rules.control.is_none(), starter));
        let votes = option(t.radio_votes, "", rules.votes, |votes| {
            send(set(RadioRules { votes, ..rules.clone() }))
        });
        let more = |message| send(HubMessage::More(message));
        let typed = &self.hubs.more.radio_key;
        let is_ready = !typed.trim().is_empty();
        let key = input(t.radio_key, typed, move |it| more(crate::app::MoreMessage::RadioKey(it)));
        let key = key.secure(true);
        let using = action(t.radio_use, Kind::Secondary, theme::MEDIUM);
        let using =
            using.on_press_maybe(is_ready.then(|| more(crate::app::MoreMessage::UseRadioKey)));
        let credit = button(caption(t.radio_credit)).kind(Kind::Quiet).padding([4, 0]);
        let credit = credit.on_press(more(crate::app::MoreMessage::RadioCredit));
        let content = column![
            line,
            field(t.radio_start, chips(start)),
            field(t.radio_ask, chips(asks)),
            field(t.radio_control, chips(control)),
            votes,
            row![key, using].spacing(8),
            credit
        ];
        Some(sheet(content.spacing(16)).max_width(ONE_COLUMN).into())
    }

    /// Todos, só a administração, ou alguns cargos.
    fn who_of(
        self,
        live: &'a HubLive,
        now: &Access,
        change: impl Fn(Access) -> HubMessage,
    ) -> Vec<(&'a str, bool, HubMessage)> {
        let t = &self.t.hub;
        let some = match now {
            Access::Everyone => &[][..],
            Access::Only(some) => some,
        };
        let admin = Access::Only(Vec::new());
        let first = [
            (t.everyone, *now == Access::Everyone, change(Access::Everyone)),
            (t.only_admin, *now == admin, change(admin.clone())),
        ];
        let grades = live.state.grades.iter().map(|grade| {
            let next = change(Access::Only(toggled(some, grade.id)));
            (grade.name.as_str(), some.contains(&grade.id), next)
        });
        first.into_iter().chain(grades).collect()
    }

    fn grade_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let t = &self.t.hub;
        let is_narrow = room.width < NARROW;
        let all = live.state.grades.iter().map(|grade| {
            let color = container(space()).width(12).height(12);
            let color = color.style(theme::swatch(grade.color, false));
            let name = text(shorten(&grade.name, 28)).size(14).font(fonts::SEMIBOLD);
            let name = name.wrapping(text::Wrapping::None).style(theme::grade(grade.color));
            let powers: Vec<_> = Power::ALL
                .into_iter()
                .filter(|power| grade.powers.contains(power))
                .map(|power| self.power_name(power))
                .collect();
            let powers =
                if powers.is_empty() { t.no_powers.to_owned() } else { powers.join(" · ") };
            let name = row![color, name].spacing(10).align_y(Center);
            let mut cells = vec![cell(name, 5)];
            cells.extend((!is_narrow).then(|| cell(word(powers), 8)));
            opens(cells, 47.0, open(HubDialog::Grade(grade.id))).into()
        });
        let mut names = vec![(t.column_name, 5)];
        names.extend((!is_narrow).then_some((t.column_powers, 8)));
        let names = (!live.state.grades.is_empty()).then(|| heads(names, 10.0, MARK));
        let add = create(t.new_grade, Some(open(HubDialog::NewGrade)));
        let list = rows(all.collect(), t.no_grades);
        self.page(room, Section::Grades, Some(add), vec![], Body { names, content: Some(list) })
    }

    const fn power_name(self, power: Power) -> &'static str {
        let t = &self.t.hub;
        match power {
            Power::Messages => t.power_messages,
            Power::People => t.power_people,
            Power::Channels => t.power_channels,
        }
    }

    /// Os canais de texto, os de voz ou as categorias.
    fn channel_page(self, live: &'a HubLive, room: Room) -> Element<'a, Message> {
        let t = &self.t.hub;
        let it = &self.hubs.managing;
        let state = &live.state;
        let mut kinds = vec![(Rooms::Texts, t.texts, state.channels.len())];
        if has_faces(&state.running) {
            kinds.push((Rooms::Voices, t.voices, state.voices.len()));
        }
        if self.can_place(live) {
            kinds.push((Rooms::Categories, t.categories, state.categories.len()));
        }
        let tabs = kinds.into_iter().map(|(rooms, label, count)| {
            let label = text(format!("{label} · {count}")).size(13).font(fonts::BOLD);
            let label = label.wrapping(text::Wrapping::None);
            let kind = if rooms == it.rooms { Kind::Selected } else { Kind::Secondary };
            button(iced::widget::center(label))
                .kind(kind)
                .padding(0)
                .width(Fill)
                .height(theme::CONTROL_SMALL + 2.0)
                .on_press(manage(ManageMessage::Rooms(rooms)))
                .into()
        });
        let tabs = row(tabs).spacing(8);
        let (hint, new) = match it.rooms {
            Rooms::Texts | Rooms::Voices => (t.find_channel, t.new_channel),
            Rooms::Categories => (t.find_category, t.new_category),
        };
        let seek = seek(hint, &it.seek, |text| manage(ManageMessage::Seek(text)));
        let wanted = flat(it.seek.trim());
        let fits = |name: &str| wanted.is_empty() || flat(name).contains(&wanted);
        let (names, list) = match it.rooms {
            Rooms::Texts => self.text_rows(live, room, &fits),
            Rooms::Voices => self.voice_rows(live, room, &fits),
            Rooms::Categories => self.category_rows(live, &fits),
        };
        let has_none = list.is_empty();
        let none = if it.rooms == Rooms::Categories && wanted.is_empty() {
            t.no_categories
        } else {
            t.nothing_found
        };
        let mut above: Vec<Element<'a, Message>> = Vec::new();
        above.extend(self.wishes(live).map(|it| container(it).max_width(ONE_COLUMN).into()));
        above.extend([tabs.into(), seek]);
        let rooms = state.rules.as_ref().and_then(|it| it.rooms);
        let rooms = rooms.filter(|_| it.rooms == Rooms::Voices && state.role >= Role::Admin);
        above.extend(rooms.map(|on| {
            option(t.rooms_allow, t.room_idle, on, |on| {
                send(HubMessage::Extra(crate::app::extra::ExtraMessage::Rooms(on)))
            })
        }));
        let names = (!has_none).then(|| heads(names, 10.0, MARK));
        let apart = (it.rooms != Rooms::Categories).then(|| self.apart(live)).flatten();
        let list = column![rows(list, none)].push(apart).spacing(20);
        let add = create(new, Some(open(HubDialog::NewRoom)));
        self.page(
            room,
            Section::Channels,
            Some(add),
            above,
            Body { names, content: Some(list.into()) },
        )
    }

    fn keep_name(self, days: Option<u32>) -> String {
        let t = &self.t.hub;
        days.map_or_else(|| t.forever.to_owned(), |days| (t.days)(&days.to_string()))
    }

    fn slow_name(self, seconds: u32) -> String {
        if seconds == 0 { self.t.hub.slow_off.to_owned() } else { span(u64::from(seconds)) }
    }

    const fn mode_name(self, mode: Mode) -> &'static str {
        let t = &self.t.hub;
        match mode {
            Mode::Open | Mode::Other => t.mode_open,
            Mode::Tickets => t.mode_tickets,
            Mode::Notices => t.mode_notices,
        }
    }

    /// Quem vê um canal, em poucas palavras.
    fn access_name(
        self,
        live: &HubLive,
        access: Option<&Access>,
        circle: Option<&Vec<PublicKey>>,
    ) -> String {
        let t = &self.t.hub;
        if circle.is_some() {
            return t.some_people.to_owned();
        }
        match access {
            None | Some(Access::Everyone) => t.everyone.to_owned(),
            Some(Access::Only(some)) => {
                let names = live.state.grades.iter().filter(|it| some.contains(&it.id));
                let names: Vec<_> = names.map(|it| it.name.as_str()).collect();
                if names.is_empty() { t.only_admin.to_owned() } else { names.join(", ") }
            }
        }
    }

    fn text_rows(
        self,
        live: &'a HubLive,
        room: Room,
        fits: &dyn Fn(&str) -> bool,
    ) -> (Vec<(&'a str, u16)>, Vec<Element<'a, Message>>) {
        let t = &self.t.hub;
        let (is_roomy, is_narrow) = (room.width >= ROOMY, room.width < NARROW);
        let all = live.state.channels.iter().filter(|it| fits(&it.name)).map(|channel| {
            let lock = channel.locked.map(|_| icons::icon(Icon::Lock, 12.0, |c| c.secondary));
            let age = super::adult::is_marked(live, Sign::Text(channel.id));
            let name = row![icons::icon(Icon::Hash, 15.0, |c| c.muted), room_name(&channel.name)]
                .push(super::adult::tag(age))
                .push(mode_mark(channel.mode, 13.0))
                .push(lock);
            let mut cells = vec![cell(name.spacing(9).align_y(Center), 7)];
            if !is_narrow {
                cells.push(cell(word(self.mode_name(channel.mode.unwrap_or_default())), 4));
            }
            if is_roomy {
                cells.push(cell(word(self.slow_name(channel.slow.unwrap_or(0))), 4));
            }
            cells.push(cell(word(self.keep_name(channel.keep_days)), 4));
            if is_roomy {
                let access =
                    self.access_name(live, channel.access.as_ref(), channel.circle.as_ref());
                cells.push(cell(word(shorten(&access, 26)), 5));
            }
            let open = open(HubDialog::Room(Sign::Text(channel.id)));
            opens(cells, if room.is_airy { 52.0 } else { 45.0 }, open).into()
        });
        let mut names = vec![(t.column_name, 7)];
        names.extend((!is_narrow).then_some((t.mode, 4)));
        names.extend(is_roomy.then_some((t.slow, 4)));
        names.push((t.keep, 4));
        names.extend(is_roomy.then_some((t.column_access, 5)));
        (names, all.collect())
    }

    fn voice_rows(
        self,
        live: &'a HubLive,
        room: Room,
        fits: &dyn Fn(&str) -> bool,
    ) -> (Vec<(&'a str, u16)>, Vec<Element<'a, Message>>) {
        let t = &self.t.hub;
        let all = live.state.voices.iter().filter(|it| fits(&it.name)).map(|voice| {
            let is_rest = live.state.rest.is_some_and(|rest| rest.voice == voice.id);
            let lock = voice.locked.map(|_| icons::icon(Icon::Lock, 12.0, |c| c.secondary));
            let rest = is_rest.then(|| icons::icon(Icon::Moon, 12.0, |c| c.secondary));
            let name = row![icons::icon(Icon::Sound, 15.0, |c| c.muted), room_name(&voice.name)];
            let age = super::adult::is_marked(live, Sign::Voice(voice.id));
            let name = name.push(super::adult::tag(age)).push(rest).push(lock);
            let name = name.spacing(9).align_y(Center);
            let access = self.access_name(live, voice.access.as_ref(), voice.circle.as_ref());
            let cells = vec![cell(name, 3), cell(word(shorten(&access, 30)), 2)];
            let open = open(HubDialog::Room(Sign::Voice(voice.id)));
            opens(cells, if room.is_airy { 52.0 } else { 45.0 }, open).into()
        });
        (vec![(t.column_name, 3), (t.column_access, 2)], all.collect())
    }

    /// O que muda o que alguém é no servidor. Só em Gerenciar.
    pub fn staff_options(self, index: usize, key: PublicKey) -> Vec<Item<'a>> {
        let t = &self.t.hub;
        let Some(live) = self.hubs.lives.get(index) else { return Vec::new() };
        let members = &live.state.members;
        let Some(member) = members.iter().find(|it| it.key == key) else { return Vec::new() };
        if live.state.phase != Phase::Open {
            return Vec::new();
        }
        let role = live.state.role;
        let mut items = Vec::new();
        let is_new = Some(key) != self.me && !self.home.friends.has(key) && !member.bot;
        if is_new && self.home.friends.is_on {
            let add = Message::Friends(friends::FriendsMessage::AddKey(key));
            items.push(Item::Action(self.t.friends.befriend, add));
        }
        if role >= Role::Admin && !live.state.grades.is_empty() {
            items.push(Item::More(t.grades, Target::Grades(index, key)));
        }
        if role == Role::Owner && member.role != Role::Owner && !member.made {
            let (label, next) = match member.role {
                Role::Admin => (t.demote, Role::Member),
                _ => (t.promote, Role::Admin),
            };
            items.push(Item::Action(label, send(HubMessage::SetRole(key, next))));
            if version(&live.state.running) >= super::hubs::GIVES {
                items.push(Item::Danger(t.give, open(HubDialog::Give(key))));
            }
        }
        if member.guarded && role > member.role && role >= Role::Admin {
            items.push(Item::Danger(t.unguard, open(HubDialog::Unguard(key))));
        }
        items
    }

    /// Os cargos de alguém, cada um ligado ou não.
    pub fn grade_options(self, index: usize, key: PublicKey) -> Option<(String, Vec<Item<'a>>)> {
        let live = self.hubs.lives.get(index).filter(|live| live.state.role >= Role::Admin)?;
        let member = live.state.members.iter().find(|it| it.key == key)?;
        let items = live.state.grades.iter().map(|grade| {
            let next = toggled(&member.grades, grade.id);
            let is_on = member.grades.contains(&grade.id);
            Item::Check(&grade.name, is_on, send(HubMessage::Grant(key, next)))
        });
        Some((shorten(&member.name, 24), items.collect()))
    }

    /// Mudar um canal. O que se escolhe só vale ao salvar.
    pub fn room_dialog(self, of: Sign, window: iced::Size) -> Element<'a, Message> {
        /// O nome, os botões de baixo e o que há em volta deles.
        const REST: f32 = 150.0;
        let t = &self.t.hub;
        let live = self.shown();
        let Some((live, plan)) = live.zip(self.hubs.managing.plan.as_ref()) else {
            return column![quiet(t.gone), self.cancel()].spacing(16).into();
        };
        let name = live.room_name(of).unwrap_or_default();
        let (is_dropping, asks, never, sure, text_of) = match of {
            Sign::Voice(id) => (
                self.hubs.dropping_voice == Some(id),
                HubMessage::AskDropVoice(Some(id)),
                HubMessage::AskDropVoice(None),
                HubMessage::DropVoice(id),
                t.drop_voice_text,
            ),
            Sign::Text(id) => (
                self.hubs.dropping == Some(id),
                HubMessage::AskDrop(Some(id)),
                HubMessage::AskDrop(None),
                HubMessage::Drop(id),
                t.drop_text,
            ),
            Sign::Server => return space().into(),
        };
        if is_dropping {
            return self.ask_drop(&name, text_of, never, sure);
        }
        let icon = if matches!(of, Sign::Voice(_)) { Icon::Sound } else { Icon::Hash };

        let door = live.door(of);
        let circle = door.0;
        let access = |access: &'a Access, change: Box<dyn Fn(Access) -> Plan + 'a>| {
            let shown = has_grades(&live.state.running) && circle.is_none();
            shown.then(|| self.gate(live, of, access, change))
        };
        let (fields, access) = match plan {
            Plan::Text(channel) => {
                let fields = self.text_fields(live, of, channel);
                let now = channel.access.as_ref().unwrap_or(&Access::Everyone);
                let change =
                    move |access| Plan::Text(Channel { access: Some(access), ..channel.clone() });
                (fields, access(now, Box::new(change)))
            }
            Plan::Voice { id, name, access: now, rest } => {
                let (id, rest) = (*id, *rest);
                let change = move |access| Plan::Voice { id, name: name.clone(), access, rest };
                let away = live.state.is_newest.then(|| {
                    let all = std::iter::once(None).chain(Rest::TIMES.map(Some));
                    let label = |it: &Option<u32>| {
                        let time = it.map(|minutes| span(u64::from(minutes) * 60));
                        time.unwrap_or_else(|| t.rest_off.to_owned())
                    };
                    let pick = move |rest| {
                        let (name, access) = (name.clone(), now.clone());
                        manage(ManageMessage::Plan(Plan::Voice { id, name, access, rest }))
                    };
                    field(t.rest, choose(all, rest, label, pick)).width(Fill)
                });
                let fields = row![].push(away).push(self.sign_field(live, of)).spacing(12);
                (fields.into(), access(now, Box::new(change)))
            }
        };
        let is_new = live.plan(of).as_ref() != Some(plan);
        let ready = (is_new && !plan.name().trim().is_empty()).then(|| manage(ManageMessage::Save));
        let write = |name| manage(ManageMessage::Plan(plan.named(name)));
        let called = input(t.room_name, plan.name(), write).on_submit_maybe(ready.clone());
        let head = row![icons::icon(icon, 18.0, |c| c.accent), called.width(Fill)];
        let head = head.spacing(10).align_y(Center);
        let save = action(t.save, Kind::Primary, theme::SMALL).on_press_maybe(ready);
        let cancel = action(self.t.actions.cancel, Kind::Secondary, theme::SMALL);
        let cancel = cancel.on_press(send(HubMessage::Open(None)));
        // O último canal de texto não se apaga: a conversa ficaria sem lugar.
        let is_last = matches!(of, Sign::Text(_)) && live.state.channels.len() < 2;
        let drop: Element<'a, Message> =
            if is_last { space().into() } else { drops(t.drop_channel, send(asks)) };
        let body = column![fields].push(access);
        let body = body.push(self.age_mark(live, of)).push(self.doors(live, of, door)).spacing(14);
        let most = (super::dialog::room(window).height - REST).max(80.0);
        column![head, up_to(most, body, most < 300.0)]
            .push(footer(drop, row![cancel, save].spacing(8)))
            .spacing(14)
            .into()
    }

    /// O tipo, o modo lento, até quando ficam as mensagens e a imagem.
    fn text_fields(
        self,
        live: &'a HubLive,
        of: Sign,
        channel: &'a Channel,
    ) -> Element<'a, Message> {
        const PACES: [u32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
        const KEEPS: [Option<u32>; 5] = [None, Some(365), Some(90), Some(30), Some(7)];
        let t = &self.t.hub;
        let plan = |channel| manage(ManageMessage::Plan(Plan::Text(channel)));
        let mode = channel.mode.filter(|_| talks(&live.state.running)).map(|now| {
            let all = [Mode::Open, Mode::Tickets, Mode::Notices];
            let name = |it: &Mode| self.mode_name(*it).to_owned();
            let pick = move |mode| plan(Channel { mode: Some(mode), ..channel.clone() });
            field(t.mode, choose(all, now, name, pick)).width(Fill)
        });
        let slow = channel.slow.map(|now| {
            let pick = move |slow| plan(Channel { slow: Some(slow), ..channel.clone() });
            field(t.slow, choose(PACES, now, |it| self.slow_name(*it), pick)).width(Fill)
        });
        let pick = move |keep_days| plan(Channel { keep_days, ..channel.clone() });
        let keep = choose(KEEPS, channel.keep_days, |it| self.keep_name(*it), pick);
        let keep = field(t.keep, keep).width(Fill);
        let has_first = mode.is_some() || slow.is_some();
        let first = has_first.then(|| row![].push(mode).push(slow).spacing(12));
        let second = row![keep].push(self.sign_field(live, of)).spacing(12);
        column![].push(first).push(second).spacing(12).into()
    }

    /// A imagem de um canal: escolher e, se há uma, tirar.
    fn sign_field(self, live: &'a HubLive, of: Sign) -> Option<Element<'a, Message>> {
        let index = index_of(self, live).filter(|_| has_signs(&live.state.running))?;
        let t = &self.t.hub;
        let choose = action(t.sign_choose, Kind::Secondary, 0.0).width(Fill);
        let choose = choose.on_press(send(HubMessage::ChooseSign(index, of)));
        let drop = live.state.sign(of).is_some().then(|| {
            let drop = tool(Icon::Trash, Kind::Quiet).height(theme::CONTROL);
            hinted(drop.on_press(send(HubMessage::DropSign(index, of))), t.sign_drop)
        });
        Some(field(t.sign, row![choose].push(drop).spacing(4)).width(Fill).into())
    }

    /// Quem vê um canal, pelos cargos.
    fn gate(
        self,
        live: &'a HubLive,
        of: Sign,
        now: &'a Access,
        change: Box<dyn Fn(Access) -> Plan + 'a>,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let plan = |access| HubMessage::Manage(ManageMessage::Plan(change(access)));
        let some = match now {
            Access::Everyone => &[][..],
            Access::Only(some) => some,
        };
        let admin = Access::Only(Vec::new());
        let first = [
            (t.everyone, *now == Access::Everyone, plan(Access::Everyone)),
            (t.only_admin, *now == admin, plan(admin.clone())),
        ];
        let grades = live.state.grades.iter().map(|grade| {
            let next = Access::Only(toggled(some, grade.id));
            (grade.name.as_str(), some.contains(&grade.id), plan(next))
        });
        // Só algumas pessoas, seja qual for o cargo: abre a lista delas.
        let some = self
            .can_choose(live, of)
            .then(|| (t.some_only, false, HubMessage::Door(DoorMessage::Choose(of))));
        let all: Vec<_> = first.into_iter().chain(grades).chain(some).collect();
        let is_long = all.len() > 7;
        field(t.who_sees, up_to(74.0, chips(all), is_long)).into()
    }

    /// Apagar algo de vez: pergunta antes, com o nome.
    fn ask_drop(
        self,
        name: &str,
        words: &'a str,
        never: HubMessage,
        sure: HubMessage,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let ask = text((t.drop_ask)(&shorten(name, 28))).size(18).font(fonts::BOLD);
        let no = action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM);
        let yes = action(t.drop_sure, Kind::Danger, theme::LARGE).on_press(send(sure));
        column![ask, quiet(words), footer(no.on_press(send(never)), yes)].spacing(16).into()
    }

    /// Um canal, uma categoria ou um cargo novo: só o nome.
    fn new_one(
        self,
        (name, label): (&'a str, &'a str),
        value: &'a str,
        write: impl Fn(String) -> HubMessage + 'a,
        add: HubMessage,
    ) -> Element<'a, Message> {
        let ready = (!value.trim().is_empty()).then(|| send(add));
        let input = input(label, value, move |name| send(write(name)));
        let input = input.id(NEW).on_submit_maybe(ready.clone());
        let add = action(self.t.friends.add, Kind::Primary, theme::MEDIUM).on_press_maybe(ready);
        column![title(name), field(label, input), footer(self.cancel(), add)].spacing(18).into()
    }

    pub fn new_room_dialog(self) -> Element<'a, Message> {
        let (t, h) = (&self.t.hub, self.hubs);
        match h.managing.rooms {
            Rooms::Texts => self.new_one(
                (t.new_channel, t.room_name),
                &h.new_channel,
                HubMessage::NewChannel,
                HubMessage::AddChannel,
            ),
            Rooms::Voices => self.new_one(
                (t.new_voice, t.room_name),
                &h.new_voice,
                HubMessage::NewVoice,
                HubMessage::AddVoice,
            ),
            Rooms::Categories => self.new_one(
                (t.new_category, t.category_name),
                &h.new_category,
                HubMessage::NewCategory,
                HubMessage::AddCategory,
            ),
        }
    }

    pub fn new_grade_dialog(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let names = (t.new_grade, t.grade_name);
        self.new_one(names, &self.hubs.new_grade, HubMessage::NewGrade, HubMessage::AddGrade)
    }

    /// Nome, cor e o que o cargo deixa fazer.
    pub fn grade_dialog(self, id: i64) -> Element<'a, Message> {
        use nekoyobu_hub::Grade;
        let t = &self.t.hub;
        let live = self.shown();
        let Some(grade) = live.and_then(|it| it.state.grades.iter().find(|it| it.id == id)) else {
            return column![quiet(t.gone), self.cancel()].spacing(16).into();
        };
        if self.hubs.dropping_grade == Some(id) {
            let (never, sure) = (HubMessage::AskDropGrade(None), HubMessage::DropGrade(id));
            return self.ask_drop(&grade.name, t.drop_grade_text, never, sure);
        }
        let name = self.hubs.grade_name.trim();
        let is_new = !name.is_empty() && name != grade.name;
        let renamed = Grade { name: name.to_owned(), ..grade.clone() };
        let ready = is_new.then(|| send(HubMessage::ChangeGrade(renamed)));
        let name =
            input(&grade.name, &self.hubs.grade_name, |name| send(HubMessage::GradeName(name)));
        let name = self.saving(t.grade_name, name.on_submit_maybe(ready.clone()), ready);
        let colors = (0..Grade::COLORS).map(|color| {
            let swatch = container(space()).width(Fill).height(Fill);
            let swatch = swatch.style(theme::swatch(color, color == grade.color));
            button(swatch)
                .kind(Kind::Quiet)
                .padding(3)
                .width(theme::CONTROL_SMALL)
                .height(theme::CONTROL_SMALL)
                .on_press(send(HubMessage::ChangeGrade(Grade { color, ..grade.clone() })))
                .into()
        });
        let powers = Power::ALL.map(|power| {
            option(self.power_name(power), "", grade.powers.contains(&power), move |on| {
                let mut powers = grade.powers.clone();
                powers.retain(|it| *it != power);
                powers.extend(on.then_some(power));
                send(HubMessage::ChangeGrade(Grade { powers, ..grade.clone() }))
            })
        });
        // Um servidor antigo não sabe disto.
        let apart = grade.apart.map(|apart| {
            option(t.grade_apart, "", apart, move |on| {
                send(HubMessage::ChangeGrade(Grade { apart: Some(on), ..grade.clone() }))
            })
        });
        let drop = drops(t.drop_grade, send(HubMessage::AskDropGrade(Some(id))));
        let content = column![title(t.edit_grade), name, row(colors).spacing(4)];
        let content = content.extend(powers).push(apart);
        content.push(footer(drop, self.done())).spacing(14).into()
    }

    /// O que já vale na hora só precisa de um jeito de fechar.
    pub fn done(self) -> Button<'a, Message> {
        action(self.t.profiles.done, Kind::Primary, theme::MEDIUM)
            .on_press(send(HubMessage::Open(None)))
    }

    fn name_of(self, key: PublicKey) -> String {
        let members = self.shown().map(|live| &live.state.members);
        let member = members.and_then(|all| all.iter().find(|member| member.key == key));
        member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 24))
    }

    pub fn give_dialog(self, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.hub;
        let ask = text((t.give_ask)(&self.name_of(key))).size(18).font(fonts::BOLD);
        let give = action(t.give_sure, Kind::Danger, theme::LARGE);
        let give = give.on_press(send(HubMessage::Give(key)));
        column![ask, quiet(t.give_text), footer(self.cancel(), give)].spacing(16).into()
    }

    /// Para quem perdeu o celular.
    pub fn unguard_dialog(self, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.hub;
        let ask = text((t.unguard_ask)(&self.name_of(key))).size(18).font(fonts::BOLD);
        let off = action(t.guard_off, Kind::Danger, theme::LARGE);
        let off = off.on_press(send(HubMessage::Unguard(key)));
        column![ask, footer(self.cancel(), off)].spacing(18).into()
    }

    /// Sair deste servidor: o que escrevi fica ou some. Apagar pergunta outra vez.
    pub fn quit_dialog(self, is_erasing: bool) -> Element<'a, Message> {
        let t = &self.t.hub;
        if is_erasing {
            let ask = text(t.erase_ask).size(18).font(fonts::BOLD);
            let erase = action(t.erase, Kind::Danger, 230.0);
            let erase = erase.on_press(send(HubMessage::Leave { erase: true }));
            return column![ask, quiet(t.erase_text), footer(self.cancel(), erase)]
                .spacing(16)
                .into();
        }
        let name = self.shown().map_or("", |live| &live.state.server);
        let ask = text((t.leave_ask)(&shorten(name, 30))).size(18).font(fonts::BOLD);
        let button = |label, kind, press| action(label, kind, 0.0).width(Fill).on_press(press);
        let choices = column![
            button(t.leave_keep, Kind::Primary, send(HubMessage::Leave { erase: false })),
            button(t.erase, Kind::Danger, open(HubDialog::Quit(true))),
            self.cancel().width(Fill),
        ];
        column![ask, quiet(t.leave_text), choices.spacing(8)].spacing(16).into()
    }
}

/// Para o cursor já estar no campo de um quadro que só pede um nome.
pub const NEW: &str = "nome-novo";

/// O nome de um canal em uma linha.
fn room_name<'a>(name: &str) -> text::Text<'a> {
    let name = text(shorten(name, 30)).size(14).font(fonts::SEMIBOLD);
    name.wrapping(text::Wrapping::None).style(theme::tinted(|c| c.text))
}

/// O lugar deste servidor na lista.
fn index_of(view: HubView<'_>, live: &HubLive) -> Option<usize> {
    view.hubs.lives.iter().position(|it| std::ptr::eq(it, live))
}
