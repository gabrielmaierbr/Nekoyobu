//! Páginas dos servidores de grupo: criar, entrar, conversar e gerenciar.

use iced::widget::image::Handle;
use iced::widget::{Text, column, container, mouse_area, row, space, text};
use iced::{Center, Element, Fill, Length, Padding};
use nekoyobu_core::orders::{self, Offer, Scene};
pub use nekoyobu_hub::version;
use nekoyobu_hub::{
    Access, Channel, Doing, Grade, Invitation, Member, Mode, Mood, Phase, Power, Refusal, Role,
    Said, Sign, VoiceChannel,
};
use nekoyobu_i18n::{Language, Texts};
use nekoyobu_network::{FileId, PublicKey, Way, shown_id};
use nekoyobu_storage::SavedServer;

use super::button::{Button, button, mark};
use super::call::hinted;
use super::carry as seats;
use super::chat::ChatView;
use super::choose::{self, Pick as Choice};
use super::copied::{self, Copied};
use super::dialog;
use super::glow::{Place, glow};
use super::home::Home;
use super::icons::Icon;
use super::loader::loader;
use super::menu::{self, Item, Target, Wish};
use super::motion::{enter, fold, glide, slide};
use super::peek::{Whom, keep, peek};
use super::reach::toggle;
use super::shell::{GAP, Shell, block, line};
use super::speech::speech;
use super::stage::{Status, voice_of};
use super::theme::{self, Kind, Pick, Voice, Whose};
use super::widgets::{
    action, avatar, caption, card, field, footer, input, quiet, rolling, scroll, shorten, small,
    title,
};
use super::{chat, fonts, hint};
use crate::app::{
    Broken, Hosted, HubDialog, HubLive, HubMessage, HubPage, Hubs, Message, MoreMessage, passing,
    read_place, to_other,
};
use crate::chat::ChatMessage;
use crate::emoji::flat;
use crate::friends::Other;
use crate::mention;
use crate::people::is_silenced;
use crate::portraits::{Portraits, Shape};

const PEOPLE: f32 = super::friends::PANEL;
/// Para o cursor já estar no campo quando a busca abre.
pub const SEARCH: &str = "busca";
pub const SEEK_ROOM: &str = "busca-canal";
pub const SEEK_MEMBER: &str = "busca-membro";
/// O gato, enquanto o servidor não responde.
const LOADER: f32 = 104.0;
const FACE: f32 = 34.0;
/// O máximo que uma imagem ocupa da conversa.
const WIDE: f32 = 400.0;
/// Quanto antes de aparecer uma imagem começa a vir.
const AHEAD: f32 = 300.0;
/// Altura que os anexos ocupam antes de enviar.
const ATTACHED: f32 = 190.0;
/// Abaixo desta largura, a lista de gente fica só em Gerenciar.
const ROOMY: f32 = 1104.0;
/// Cada página de cada servidor surge ao ser aberta. As outras telas usam os números menores.
const PAGES: u64 = 1000;
#[derive(Clone, Copy)]
pub struct HubView<'a> {
    pub t: &'a Texts,
    pub hubs: &'a Hubs,
    pub servers: &'a [SavedServer],
    pub me: Option<PublicKey>,
    pub portraits: &'a Portraits,
    pub home: Home<'a>,
}

pub const fn send(message: HubMessage) -> Message {
    Message::Hub(message)
}

/// Quantas mensagens há por ler em um canal, na borda de cima dele. Com alguma marca minha, quantas são: é o
/// que mais importa saber. Clicar abre a conversa.
fn counted<'a>(
    row: impl Into<Element<'a, Message>>,
    (unread, marks): (usize, usize),
    open: Message,
    (right, has_sign): (f32, bool),
) -> Element<'a, Message> {
    let words = match (unread, marks) {
        (0, 0) => return row.into(),
        (_, 1..) => format!("@{}", marks.min(99)),
        (1000.., _) => "999+".to_owned(),
        _ => unread.to_string(),
    };
    // Um círculo com um número só, e mais largo com outros.
    let wide = words.chars().count() as f32 * 7.0 + 13.0;
    let words = text(words).size(11).font(fonts::BOLD).wrapping(text::Wrapping::None);
    let mark = container(words).center_y(22).center_x(wide.max(22.0)).style(theme::pinned);
    let mark = iced::widget::mouse_area(mark)
        .on_press(open)
        .interaction(iced::mouse::Interaction::Pointer);
    super::pin::pin(row, mark, right, has_sign)
}

/// Continua o que `first` começou: a mesma pessoa, para os mesmos, logo depois.
fn goes_with(said: &Said, first: &Said) -> bool {
    let gap = said.post.at.saturating_sub(first.post.at) / 1000;
    let is_same = (said.author, said.whose) == (first.author, first.whose);
    is_same && said.post.reply.is_none() && gap <= crate::chat::TOGETHER
}

/// O lugar de uma mensagem entre as que a mesma pessoa disse de uma vez, e o máximo do balão dela.
#[derive(Clone, Copy)]
struct Turn {
    follows: bool,
    is_last: bool,
    widest: f32,
}

/// Data e hora, no fuso daqui.
pub fn when(at: u64) -> String {
    nekoyobu_window::local_moment(at / 1000).map_or_else(String::new, |it| {
        format!("{:02}/{:02}/{} - {:02}:{:02}", it.day, it.month, it.year, it.hour, it.minute)
    })
}

/// A partir desta, o servidor aceita passar a posse.
pub const GIVES: [u32; 3] = [0, 12, 1];
/// E desta, os canais de voz e as fotos.
const SPEAKS: [u32; 3] = [0, 12, 2];

/// E desta, levar alguém a outro canal de voz.
const CARRIES: [u32; 3] = [0, 15, 2];
/// E desta, tirar alguém do canal de voz.
const EXPELS: [u32; 3] = [0, 16, 0];
/// E desta, aparecer ausente, ocupado ou invisível.
const MOODS: [u32; 3] = [0, 16, 1];
/// E desta, mudar uma mensagem já escrita.
pub const EDITS: [u32; 3] = [0, 15, 3];
/// A altura da lista de comandos.
const ORDERS: f32 = 158.0;
/// E desta, o efeito em volta da foto.
pub const EFFECTS: [u32; 3] = [0, 23, 0];
/// E desta, contar o que falta ler.
pub const COUNTS: [u32; 3] = [0, 23, 0];
/// E desta, as imagens largas, e a administração também muda a do servidor.
pub const SIGNS: [u32; 3] = [0, 15, 4];
/// Largura da lista de canais, para a altura da imagem do alto.
const CHANNELS: f32 = 196.0;
/// Do botão em volta da imagem: a cor de quem está escolhido aparece aí.
const EDGE: f32 = 2.0;
/// Canais na lista de Mover para. Aos outros, arrastando.
const MOST_CARRY: usize = 14;

/// E desta, os cargos.
pub fn has_grades(running: &str) -> bool {
    version(running) >= [0, 12, 5]
}

/// E desta, a prévia dos links.
pub fn has_previews(running: &str) -> bool {
    version(running) >= [0, 12, 3]
}

pub fn has_faces(running: &str) -> bool {
    version(running) >= SPEAKS
}

/// E desta, a imagem larga do perfil.
pub fn has_banners(running: &str) -> bool {
    version(running) >= [0, 13, 6]
}

/// E desta, as imagens largas dele e dos canais.
pub fn has_signs(running: &str) -> bool {
    version(running) >= SIGNS
}

/// E desta, levar alguém a outro canal sem parar o que ela mostra.
pub fn carries_live(running: &str) -> bool {
    version(running) >= [0, 15, 4]
}

/// Um canal na lista, sem imagem.
fn plain<'a>(line: iced::widget::Row<'a, Message>, is_chosen: bool) -> Button<'a, Message> {
    button(container(line).center_y(Fill))
        .kind(if is_chosen { Kind::Selected } else { Kind::Quiet })
        .padding([0, 10])
        .width(Fill)
        .height(theme::CONTROL_SMALL)
}

/// A marca de que dá para arrastar.
fn grip<'a>(is_free: bool) -> Option<Element<'a, Message>> {
    is_free.then(|| super::icons::icon(Icon::Grip, 14.0, |c| c.muted).into())
}

/// Os cargos de uma pessoa, na ordem em que foram criados.
pub fn grades_of<'a>(live: &'a HubLive, member: &'a Member) -> impl Iterator<Item = &'a Grade> {
    live.state.grades.iter().filter(|grade| member.grades.contains(&grade.id))
}

/// Quem cuida, cada cargo que pediu um lugar só dele, os outros, os bots e por fim quem está fora,
/// sempre em ordem alfabética. Cada
/// pessoa aparece uma vez, com o lugar dela na lista do servidor.
pub fn grouped<'a>(
    t: &'a Texts,
    members: &'a [Member],
    grades: &'a [Grade],
) -> Vec<(&'a str, Vec<(usize, &'a Member)>)> {
    let mut all: Vec<_> = members.iter().enumerate().collect();
    all.sort_by_cached_key(|(_, member)| flat(&member.name));
    let (mut here, away): (Vec<_>, Vec<_>) = all.into_iter().partition(|(_, it)| it.online);
    let mut take = |is_in: &dyn Fn(&Member) -> bool| -> Vec<_> {
        here.extract_if(.., |(_, member)| is_in(member)).collect()
    };
    let mut groups = vec![(t.hub.staff, take(&|member| member.role >= Role::Admin))];
    for grade in grades.iter().filter(|grade| grade.apart == Some(true)) {
        groups.push((&grade.name, take(&|member| member.grades.contains(&grade.id))));
    }
    let bots = take(&|member| member.bot);
    groups.push((t.moods.online, take(&|_| true)));
    groups.push((t.hub.bots, bots));
    groups.push((t.friends.offline, away));
    groups.retain(|(_, all)| !all.is_empty());
    groups
}

/// Põe ou tira.
pub fn toggled(all: &[i64], id: i64) -> Vec<i64> {
    let mut next: Vec<_> = all.iter().copied().filter(|it| *it != id).collect();
    next.extend((next.len() == all.len()).then_some(id));
    next
}

/// Escolhas lado a lado, que passam para a linha de baixo quando não cabem.
pub fn chips<'a, T: AsRef<str>>(
    all: impl IntoIterator<Item = (T, bool, HubMessage)>,
) -> Element<'a, Message> {
    let all = all.into_iter().map(|(label, is_on, message)| {
        let label = text(shorten(label.as_ref(), 24)).size(12).font(fonts::SEMIBOLD);
        button(container(label.wrapping(text::Wrapping::None)).center_y(Fill))
            .kind(if is_on { Kind::Selected } else { Kind::Secondary })
            .padding([0, 12])
            .height(theme::CONTROL_SMALL)
            .on_press(send(message))
            .into()
    });
    row(all).spacing(6).wrap().vertical_spacing(6).into()
}

/// Um canal de atendimento ou de avisos.
pub fn mode_mark<'a>(mode: Option<Mode>, size: f32) -> Option<Element<'a, Message>> {
    let icon = match mode? {
        Mode::Tickets => Icon::Inbox,
        Mode::Notices => Icon::Megaphone,
        Mode::Open | Mode::Other => return None,
    };
    Some(super::icons::icon(icon, size, |c| c.secondary).into())
}

/// Ao lado do nome de um bot.
pub fn bot_tag<'a>(t: &'a Texts, is_bot: bool) -> Option<Element<'a, Message>> {
    let words = text(t.hub.bot).size(10).font(fonts::BOLD);
    let tag = container(words).padding([1, 5]).style(theme::badge(|c| c.info));
    is_bot.then(|| tag.into())
}

/// Só alguns veem este canal.
fn lock<'a>(
    access: Option<&Access>,
    circle: Option<&Vec<PublicKey>>,
    locked: Option<bool>,
) -> Option<Element<'a, Message>> {
    let is_closed = access.is_some_and(|access| *access != Access::Everyone);
    // Falta eu digitar o PIN.
    let color: Pick = if locked == Some(true) { |c| c.warning } else { |c| c.secondary };
    let has_door = is_closed || circle.is_some() || locked.is_some();
    has_door.then(|| super::icons::icon(Icon::Lock, 11.0, color).into())
}

/// Avisa quando as imagens desta mensagem estão chegando à vista.
pub fn seen<'a>(
    content: Element<'a, Message>,
    key: PublicKey,
    ids: Vec<FileId>,
) -> Element<'a, Message> {
    ids.into_iter().fold(content, |content, id| {
        iced::widget::sensor(content)
            .key(id.number)
            .anticipate(AHEAD)
            .on_show(move |_| send(HubMessage::Seen(key, id)))
            .into()
    })
}

/// Clicar mostra o cartão desta pessoa. O perfil fica no botão direito.
fn known_by<'a>(who: impl Into<Element<'a, Message>>, key: PublicKey) -> Element<'a, Message> {
    let who = mouse_area(who).on_press(keep(key));
    peek(who.interaction(iced::mouse::Interaction::Pointer), Whom::Key(key))
}

pub fn tool<'a>(icon: Icon, kind: Kind) -> Button<'a, Message> {
    button(iced::widget::center(mark(icon, 16.0)))
        .kind(kind)
        .padding(0)
        .width(theme::CONTROL_SMALL)
        .height(theme::CONTROL_SMALL)
}

/// Quantas pessoas do servidor estão online, em verde se há alguma.
pub fn online<'a>(t: &Texts, count: usize) -> Text<'a> {
    let words = caption((t.hub.online)(&count.to_string()));
    words.style(theme::tinted(if count > 0 { |c| c.success } else { |c| c.secondary }))
}

/// Como está a ligação. `None` quando está tudo bem.
pub fn status<'a>(
    t: &'a Texts,
    saved: &SavedServer,
    live: Option<&HubLive>,
) -> Option<(&'a str, Pick)> {
    let (t, unlinked) = (&t.hub, t.profiles.unlinked);
    if saved.address.is_empty() {
        return Some((t.no_address, |c| c.warning));
    }
    match live.and_then(|live| live.broken) {
        Some(Broken::Missing) => return Some((t.folder_missing, |c| c.danger)),
        Some(Broken::Failed) => return Some((t.host_failed, |c| c.danger)),
        None => {}
    }
    let phase = live.map_or(Phase::Connecting, |live| live.state.phase);
    let is_away = matches!(phase, Phase::Connecting | Phase::Lost);
    if let Some(way) = live.and_then(|live| live.way).filter(|_| is_away) {
        return Some(match way {
            Way::Connecting | Way::Open => (t.connecting, |c| c.secondary),
            Way::Waiting => (t.waiting, |c| c.warning),
            Way::Refused => (t.refused, |c| c.danger),
            Way::Absent => (t.absent, |c| c.warning),
            Way::NoPath => (t.no_way, |c| c.warning),
            Way::Offline => (t.offline, |c| c.warning),
        });
    }
    if phase == Phase::Connecting && saved.here {
        return Some((t.hosting, |c| c.secondary));
    }
    if phase == Phase::Connecting && live.is_some_and(|live| live.state.is_silent) {
        return Some((t.nobody, |c| c.warning));
    }
    Some(match live.map_or(Phase::Connecting, |live| live.state.phase) {
        Phase::Open => return None,
        Phase::Connecting => (t.connecting, |c| c.secondary),
        Phase::Waiting => (t.waiting, |c| c.warning),
        Phase::Guarded => (t.new_device, |c| c.warning),
        Phase::Lost => (t.lost, |c| c.warning),
        Phase::Unlinked => (unlinked, |c| c.danger),
        // Some em um instante: a tela volta à escolha dos perfis.
        Phase::Elsewhere => (t.connecting, |c| c.warning),
        Phase::Refused(Refusal::No) => (t.refused, |c| c.danger),
        Phase::Refused(Refusal::Banned) => (t.banned, |c| c.danger),
        Phase::Refused(Refusal::Version) => (t.outdated, |c| c.danger),
        Phase::Changed => (t.changed, |c| c.danger),
    })
}

/// Foi criado aqui e nunca funcionou em lugar nenhum: dá para hospedar sem haver dois iguais.
pub fn can_host(saved: &SavedServer, live: &HubLive) -> bool {
    let is_new = saved.address.is_empty() || saved.seen.is_empty();
    !saved.setup.is_empty() && !saved.here && is_new && live.state.phase != Phase::Open
}

/// Um canal de texto na lista.
pub fn text_room<'a>(
    view: HubView<'a>,
    (index, saved, live): (usize, &'a SavedServer, &'a HubLive),
    channel: &'a Channel,
    is_free: bool,
) -> Element<'a, Message> {
    // Com a chamada ocupando a tela, ou em Gerenciar, a conversa não está à vista.
    let is_covered = view.home.mini.is_some_and(|mini| mini.is_large)
        || matches!(view.hubs.page, Some(HubPage::Manage(_)));
    let is_shown = live.channel == Some(channel.id) && live.state.found.is_none() && !is_covered;
    let waiting = if is_shown { 0 } else { view.unread_in(saved, live, channel) };
    let is_quiet = saved.quiet.contains_key(&channel.id.to_string());
    let marks = if is_shown { 0 } else { view.marks(saved, live, channel.id) };
    let font = if waiting > 0 { fonts::BOLD } else { fonts::MEDIUM };
    let name = text(format!("# {}", shorten(&channel.name, 20))).size(13).font(font);
    let lock = lock(channel.access.as_ref(), channel.circle.as_ref(), channel.locked);
    let mode = mode_mark(channel.mode, 12.0);
    let hushed = is_quiet.then(|| super::icons::icon(Icon::BellOff, 13.0, |c| c.secondary));
    let line = row![].push(grip(is_free));
    let line = line.push(name.wrapping(text::Wrapping::None).width(Fill));
    let age = super::adult::tag(super::adult::is_marked(live, Sign::Text(channel.id)));
    let line = line.push(age).push(mode).push(lock).push(hushed).spacing(6);
    let of = Sign::Text(channel.id);
    let row = view.entry(live, of, line.align_y(Center), is_shown);
    let open = send(HubMessage::OpenChannel(index, channel.id));
    let has_sign = live.state.key.is_some_and(|key| view.portraits.sign(key, of).is_some());
    let light = live.state.key.map(|key| Place::Hub(key, Some(channel.id)));
    let light = light.and_then(|place| view.home.friends.circle.lights.of(place));
    let row = glow(row.on_press(open.clone()), light.filter(|_| !is_shown));
    let row = counted(row, (waiting, marks), open, (10.0, has_sign));
    menu::spot(row, Target::Channel(index, of))
}

/// O espaço do nome, no alto. O mesmo no servidor, na chamada e em Gerenciar: o botão ao lado dele nunca muda
/// de lugar, seja qual for o nome ou o tempo de chamada.
const WHO: f32 = 268.0;
/// Entre o nome e o botão.
pub const WHO_GAP: f32 = 10.0;
/// O botão com o nome, e não só o desenho, a partir desta largura da janela.
pub const WAY_IN_ROOMY: f32 = 1240.0;

/// O que vai antes do botão de gerenciar.
pub fn who_block<'a>(who: iced::widget::Row<'a, Message>) -> Element<'a, Message> {
    container(who.align_y(Center)).width(WHO).clip(true).into()
}

impl<'a> HubView<'a> {
    pub fn view(self, page: HubPage) -> Element<'a, Message> {
        let index = match page {
            HubPage::Talk(index) | HubPage::Manage(index) => Some(index),
        };
        let found = index
            .and_then(|index| Some((index, self.servers.get(index)?, self.hubs.lives.get(index)?)));
        let screen = iced::widget::responsive(move |size| {
            let is_talk = matches!(page, HubPage::Talk(_));
            let home = self.home;
            let roomy = if is_talk { 0.0 } else { ROOMY };
            let shell = Shell { home, server: index, roomy, is_start: false };
            match found {
                Some((index, saved, live)) if is_talk => {
                    let head = self.talk_head(index, saved, live, size.width);
                    let talk = self.talk(live, saved, size.width);
                    shell.around(size, head, enter(PAGES + 2 * index as u64, talk))
                }
                Some((index, saved, live)) => {
                    let to = (!saved.address.is_empty()).then_some(HubPage::Talk(index));
                    let is_roomy = size.width >= WAY_IN_ROOMY;
                    let head = row![self.who(index, saved, live)]
                        .push(self.way_in(index, is_roomy, true))
                        .push(self.back(to))
                        .spacing(WHO_GAP);
                    let manage = self.manage(index, saved, live);
                    let manage = enter(PAGES + 1 + 2 * index as u64, manage);
                    shell.around(size, head.align_y(Center), manage)
                }
                None => {
                    let content = quiet(self.t.hub.connecting);
                    let content = container(card(content).max_width(560).width(Fill));
                    shell.around(size, title(self.t.hub.title), content.padding(24).center(Fill))
                }
            }
        });
        screen.into()
    }

    /// No meio da tela, por cima de onde a pessoa estiver.
    pub fn dialog(self, dialog: HubDialog, frost: Option<&Handle>) -> Element<'a, Message> {
        let content = match dialog {
            HubDialog::Create => self.create(),
            HubDialog::Enter => self.enter(),
            HubDialog::Host => self.host_folder(),
            HubDialog::Ban(index, key) => self.confirm_ban(index, key),
            HubDialog::Wipe(index, key) => self.confirm_wipe(index, key),
            HubDialog::About(index, key, only) => self.about(index, key, only),
            HubDialog::Punish(index, key) => self.punish_dialog(index, key),
            HubDialog::Order => self.order_dialog(),
            HubDialog::Delete(id) => self.confirm_delete(id),
            HubDialog::DeletePicked => self.confirm_picked(),
            HubDialog::Edits(id) => self.edits(id),
            HubDialog::CarryLive(index, key, channel) => self.ask_carry(index, key, channel),
            HubDialog::Guard => self.guard_dialog(),
            HubDialog::Log => self.log(),
            HubDialog::Queue => self.queue(),
            HubDialog::Poll => self.new_poll(),
            HubDialog::OpenRoom => self.open_room(),
            HubDialog::Backup => self.backup(),
            HubDialog::Restore => self.restore(),
            HubDialog::Context(_) => self.context(),
            HubDialog::Pin(index, of) => self.pin_dialog(index, of),
            HubDialog::Adult(index, of, voice) => self.age_dialog(index, of, voice),
            HubDialog::Circle(of) => self.circle_dialog(of),
            HubDialog::Invite => self.invite_dialog(),
            HubDialog::Bot => self.bot_dialog(),
            HubDialog::Nick(index, key) => self.nick_dialog(index, key),
            HubDialog::Leave(index) => self.confirm_leave(index),
            HubDialog::Switch => self.confirm_switch(),
            HubDialog::Quit(is_erasing) => self.quit_dialog(is_erasing),
            // Mudam com a altura da janela: os botões de baixo ficam sempre à vista.
            HubDialog::Room(_) | HubDialog::Pins | HubDialog::Report(_) => {
                let (frost, close) = (frost.cloned(), Some(send(HubMessage::Open(None))));
                return iced::widget::responsive(move |space| {
                    let content = match dialog {
                        HubDialog::Room(of) => card(self.room_dialog(of, space)).max_width(480),
                        HubDialog::Report(id) => card(self.report(id, space)).max_width(620),
                        _ => card(self.pins(space)).max_width(620),
                    };
                    dialog::over(frost.as_ref(), content, close.clone())
                })
                .into();
            }
            HubDialog::NewRoom => self.new_room_dialog(),
            HubDialog::Category(id) => self.category_dialog(id),
            HubDialog::NewGrade => self.new_grade_dialog(),
            HubDialog::Grade(id) => self.grade_dialog(id),
            HubDialog::Give(key) => self.give_dialog(key),
            HubDialog::Unguard(key) => self.unguard_dialog(key),
        };
        let is_wide = matches!(
            dialog,
            HubDialog::Log
                | HubDialog::Queue
                | HubDialog::Order
                | HubDialog::Context(_)
                | HubDialog::Backup
                | HubDialog::Category(_)
        );
        let width = if is_wide { 620 } else { 480 };
        let close = Some(send(HubMessage::Open(None)));
        if matches!(dialog, HubDialog::Adult(..)) {
            // Este traz o próprio quadro.
            return dialog::over(frost, content, close);
        }
        dialog::over(frost, card(content).max_width(width), close)
    }

    fn back(self, to: Option<HubPage>) -> Button<'a, Message> {
        tool(Icon::Back, Kind::Quiet).on_press(send(HubMessage::Go(to)))
    }

    pub fn cancel(self) -> Button<'a, Message> {
        action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM)
            .on_press(send(HubMessage::Open(None)))
    }

    fn create(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let ready = (!self.hubs.name.trim().is_empty()).then_some(send(HubMessage::Create));
        let name = input(t.name, &self.hubs.name, |name| send(HubMessage::Name(name)))
            .on_submit_maybe(ready.clone());
        let create = action(t.create, Kind::Primary, theme::LARGE).on_press_maybe(ready);
        let restore = small(t.restore, Kind::Secondary, 0.0).width(Fill);
        let restore = restore.on_press(send(HubMessage::Open(Some(HubDialog::Restore))));
        column![title(t.create), field(t.name, name), restore, footer(self.cancel(), create)]
            .spacing(20)
            .into()
    }

    /// Antes de hospedar, ou para mudar de lugar o que já está aqui.
    fn host_folder(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let folder = self.hubs.folder.as_ref();
        let place = folder.map(|folder| folder.display().to_string()).unwrap_or_default();
        let place = text(place).size(13).wrapping(text::Wrapping::WordOrGlyph);
        let place = container(place).padding(12).width(Fill).style(theme::inset);
        let choose = small(t.choose_folder, Kind::Secondary, 0.0).width(Fill);
        let choose = choose.on_press(send(HubMessage::ChooseFolder));
        let ready = action(t.use_folder, Kind::Primary, theme::LARGE)
            .on_press_maybe(folder.map(|_| send(HubMessage::Host)));
        let space = self.host_space();
        let fields = column![place, choose, caption(t.folder_note)].push(space).spacing(10);
        column![title(t.host_where), fields, footer(self.cancel(), ready)].spacing(20).into()
    }

    /// Quanto um servidor que vai começar aqui pode ocupar. Os que já têm dados mudam em Gerenciar.
    fn host_space(self) -> Option<Element<'a, Message>> {
        const ALL: [u64; 8] = [5, 10, 20, 50, 100, 200, 500, 1000];
        let Some(HubPage::Talk(index) | HubPage::Manage(index)) = self.hubs.page else {
            return None;
        };
        self.servers.get(index).filter(|it| it.folder.is_none())?;
        let now = self.hubs.host_space.unwrap_or(nekoyobu_hub::Setup::default().total_gb);
        let name = |it: &u64| super::files::round_size(it << 30, self.t);
        let pick = |it| send(HubMessage::HostSpace(Some(it)));
        let list = super::manage::choose(ALL, now, name, pick);
        Some(field(self.t.hub.space_total, list).into())
    }

    fn enter(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let (place, _) = Invitation::split(&self.hubs.address);
        let ready = read_place(place).map(|_| send(HubMessage::Enter));
        let address = input(t.ask_host, &self.hubs.address, |it| send(HubMessage::Address(it)))
            .on_submit_maybe(ready.clone());
        // Quase ninguém tem um: é só de quem ligou o servidor em outra máquina, na primeira vez.
        let asks = self.hubs.asks_code;
        let check = iced::widget::checkbox(asks)
            .label(t.i_host)
            .on_toggle(|on| send(HubMessage::AskCode(on)))
            .style(theme::check)
            .text_size(13)
            .spacing(10)
            .size(18);
        let check = toggle(check, send(HubMessage::AskCode(!asks)));
        let code = asks.then(|| {
            let code = input(t.code_hint, &self.hubs.code, |code| send(HubMessage::Code(code)))
                .on_submit_maybe(ready.clone());
            field(t.code, code)
        });
        let enter = action(t.enter, Kind::Primary, theme::LARGE).on_press_maybe(ready);
        let fields = column![field(t.address_hint, address), check].push(code).spacing(14);
        column![title(t.join), fields, footer(self.cancel(), enter)].spacing(20).into()
    }

    /// Banir tira a pessoa na hora: pergunta antes.
    fn confirm_leave(self, index: usize) -> Element<'a, Message> {
        let t = &self.t.hub;
        let name = self.servers.get(index).map_or_else(String::new, |it| shorten(&it.name, 30));
        let is_guest = self.hubs.lives.get(index).is_some_and(HubLive::is_guest);
        let (ask, label) = if is_guest { (t.leave_ask, t.leave) } else { (t.remove_ask, t.remove) };
        let ask = text(ask(&name)).size(18).font(fonts::BOLD);
        let leave = action(label, Kind::Danger, theme::LARGE);
        let leave = leave.on_press(send(HubMessage::LeaveFrom(index)));
        column![ask, footer(self.cancel(), leave)].spacing(20).into()
    }

    /// Uma chamada de cada vez.
    fn confirm_switch(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let place = self.hubs.going.as_ref().and_then(|going| going.name.as_ref());
        let ask =
            place.map_or_else(|| t.switch_ask.to_owned(), |name| (t.switch_to)(&shorten(name, 28)));
        let here = self.home.mini.map(|mini| (t.switch_text)(&shorten(mini.room, 28)));
        let here = here.unwrap_or_else(|| t.switch_device.to_owned());
        let go = action(t.switch_yes, Kind::Primary, theme::LARGE);
        let go = go.on_press(send(HubMessage::Switch));
        let words = column![text(ask).size(18).font(fonts::BOLD)];
        let words = words.push(text(here).size(14).style(theme::tinted(|c| c.secondary)));
        column![words.spacing(6), footer(self.cancel(), go)].spacing(20).into()
    }

    /// No botão direito sobre um servidor da lista.
    pub fn server_menu(self, index: usize) -> Option<(String, Vec<Item<'a>>)> {
        let (t, saved) = (&self.t.hub, self.servers.get(index)?);
        let live = self.hubs.lives.get(index);
        let mut items = vec![if saved.is_all_quiet() {
            Item::Action(t.unquiet_server, send(HubMessage::QuietServer(index, None)))
        } else {
            Item::More(t.quiet_server, Target::QuietServer(index))
        }];
        let open = live.filter(|live| live.state.phase == Phase::Open);
        if let Some((live, me)) = open.zip(self.me) {
            let nick = HubMessage::More(MoreMessage::Nick(index, me));
            let nick = if live.state.is_newest { nick } else { HubMessage::TooOld };
            items.push(Item::Action(t.nick_edit, send(nick)));
        }
        let ask = send(HubMessage::Open(Some(HubDialog::Leave(index))));
        if live.is_some_and(HubLive::is_guest) {
            items.push(Item::Danger(t.leave, ask));
        } else if !saved.here {
            items.push(Item::Danger(t.remove, ask));
        }
        Some((shorten(&saved.name, 24), items))
    }

    fn confirm_ban(self, index: usize, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.hub;
        let members = self.hubs.lives.get(index).map(|live| &live.state.members);
        let member = members.and_then(|all| all.iter().find(|member| member.key == key));
        let name = member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 24));
        let ban = action(t.ban_here, Kind::Danger, theme::LARGE);
        let ban = ban.on_press(send(HubMessage::BanFrom(index, key)));
        let words = quiet(t.ban_text);
        let ask = text((t.ban_ask)(&name)).size(18).font(fonts::BOLD);
        column![ask, words, footer(self.cancel(), ban)].spacing(16).into()
    }

    fn confirm_wipe(self, index: usize, key: PublicKey) -> Element<'a, Message> {
        let t = &self.t.orders;
        let members = self.hubs.lives.get(index).map(|live| &live.state.members);
        let member = members.and_then(|all| all.iter().find(|member| member.key == key));
        let name = member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 24));
        let go = action(t.sure_go, Kind::Danger, theme::LARGE);
        let go = go.on_press(send(HubMessage::Wipe(index, key)));
        let ask = text(t.sure).size(18).font(fonts::BOLD);
        column![
            ask,
            text((t.sure_text)(&name)).size(14).style(theme::tinted(|c| c.secondary)),
            footer(self.cancel(), go)
        ]
        .spacing(16)
        .into()
    }

    /// Os comandos que dá para dar, com o que se escreveu até agora.
    fn orders(self, live: &HubLive) -> Vec<Offer> {
        let Some((me, channel)) = self.me.zip(live.channel).filter(|_| live.rewriting.is_none())
        else {
            return Vec::new();
        };
        let scene = Scene { state: &live.state, me, channel, answers: None };
        orders::offer(&live.talk.chat.draft, scene, Language::of(self.t))
    }

    fn orders_to_give(self, key: PublicKey, all: Vec<Offer>) -> Element<'a, Message> {
        let rows = all.into_iter().enumerate().map(|(at, offer)| {
            let name = text(offer.name.clone()).size(13).font(fonts::SEMIBOLD);
            let name = row![name, caption(offer.parts)].spacing(6).align_y(Center);
            let about = caption(offer.about).wrapping(text::Wrapping::None);
            let line =
                row![name.width(Length::FillPortion(5)), about.width(Length::FillPortion(6))];
            button(line.spacing(10).align_y(Center))
                .kind(if at == 0 { Kind::Selected } else { Kind::Quiet })
                .padding([6, 8])
                .width(Fill)
                .on_press(Message::Hub(HubMessage::Order(key, offer.name)))
                .into()
        });
        let list = rolling(container(column(rows).spacing(2)).padding(Padding::ZERO.right(10)));
        let list = container(list.width(Fill)).max_height(ORDERS);
        container(list).padding(6).width(Fill).style(theme::panel).into()
    }

    /// Quem leva alguém que está transmitindo escolhe se a transmissão vai junto.
    fn ask_carry(self, index: usize, key: PublicKey, channel: i64) -> Element<'a, Message> {
        let t = &self.t.hub;
        let live = self.hubs.lives.get(index);
        let member = live.and_then(|it| it.state.members.iter().find(|member| member.key == key));
        let name = member.map_or_else(|| shown_id(key), |member| shorten(&member.name, 20));
        let voice = live.and_then(|it| it.state.voices.iter().find(|voice| voice.id == channel));
        let place = voice.map(|voice| shorten(&voice.name, 20)).unwrap_or_default();
        let ask = text((t.carry_ask)(&name, &place)).size(18).font(fonts::BOLD);
        let go = |label, kind, keep| {
            let go = action(label, kind, 0.0).width(Fill);
            go.on_press(send(HubMessage::CarryWith(index, key, channel, keep)))
        };
        let choices = column![
            go(t.carry_keep, Kind::Primary, true),
            go(t.carry_stop, Kind::Secondary, false),
            self.cancel().width(Fill)
        ];
        column![ask, quiet(t.carry_live_text), choices.spacing(8)].spacing(16).into()
    }

    /// Esta mensagem, no servidor em que ela está à vista.
    pub fn found(self, id: i64) -> Option<(&'a HubLive, &'a Said)> {
        let live = self.shown()?;
        Some((live, live.said(id)?))
    }

    /// O servidor da página, ou o da chamada com a conversa ao lado.
    pub fn shown(self) -> Option<&'a HubLive> {
        let index = match self.hubs.page {
            Some(HubPage::Talk(index) | HubPage::Manage(index)) => index,
            None => self.home.voice_talk()?.0,
        };
        self.hubs.lives.get(index)
    }

    fn confirm_delete(self, id: i64) -> Element<'a, Message> {
        let t = &self.t.hub;
        let delete = action(t.delete, Kind::Danger, theme::LARGE);
        let delete = delete.on_press(send(HubMessage::Delete(id)));
        let ask = text(t.delete_ask).size(18).font(fonts::BOLD);
        let words = self.found(id).map(|(_, said)| shorten(said.text(), 160));
        let words = words.filter(|words| !words.is_empty()).map(|words| {
            let words = text(words).size(13).wrapping(text::Wrapping::WordOrGlyph);
            container(words).padding([8, 10]).width(Fill).style(theme::inset)
        });
        let content = column![ask].push(words).push(quiet(t.delete_text));
        content.push(footer(self.cancel(), delete)).spacing(16).into()
    }

    fn confirm_picked(self) -> Element<'a, Message> {
        let t = &self.t.hub;
        let live = self.shown();
        let count = live.and_then(|live| live.picked.as_ref()).map_or(0, |it| it.len());
        let words =
            if count == 1 { t.delete_ask.to_owned() } else { (t.delete_many)(&count.to_string()) };
        let ask = text(words).size(18).font(fonts::BOLD);
        let delete = action(t.drop_picked, Kind::Danger, theme::LARGE);
        let delete = delete.on_press_maybe((count > 0).then(|| send(HubMessage::DeletePicked)));
        let note = if count == 1 { t.delete_text } else { t.delete_many_text };
        column![ask, quiet(note)].push(footer(self.cancel(), delete)).spacing(16).into()
    }

    /// Dá para apagar esta.
    pub fn can_drop(self, live: &HubLive, said: &Said) -> bool {
        live.state.phase == Phase::Open
            && (Some(said.author) == self.me || live.state.can(self.me, Power::Messages))
    }

    /// No lugar do campo de escrever, enquanto se escolhe o que apagar.
    fn picking(self, count: usize) -> Element<'a, Message> {
        let t = &self.t.hub;
        let words = match count {
            0 => t.picked_none.to_owned(),
            1 => t.picked_one.to_owned(),
            _ => (t.picked)(&count.to_string()),
        };
        let words = text(words).size(13).font(fonts::SEMIBOLD).width(Fill);
        let stop = small(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM);
        let stop = stop.on_press(send(HubMessage::StopPicking));
        let ask = send(HubMessage::Open(Some(HubDialog::DeletePicked)));
        let size = (theme::MEDIUM, theme::CONTROL_SMALL);
        let delete =
            super::widgets::with_icon(Icon::Trash, t.drop_picked, (12.0, 7.0), Kind::Danger, size);
        let delete = delete.on_press_maybe((count > 0).then_some(ask));
        let line = row![words, stop, delete].spacing(8).align_y(Center);
        container(container(line).padding([8, 12]).width(Fill).style(theme::writer))
            .padding(12)
            .into()
    }

    /// Os textos que uma mensagem já teve, do primeiro ao de agora.
    fn edits(self, id: i64) -> Element<'a, Message> {
        let t = &self.t.hub;
        let version = |head: String, words: &'a str| {
            let words = text(words).size(13).wrapping(text::Wrapping::WordOrGlyph);
            let words = column![caption(head), words].spacing(4);
            container(words).padding([8, 10]).width(Fill).style(theme::inset).into()
        };
        let found = self.found(id);
        let first = found.map(|(_, said)| {
            version(format!("{} · {}", t.first_version, when(said.post.at)), &said.post.text)
        });
        let edits = found.and_then(|(live, _)| live.state.edits.as_ref());
        let edits = edits.filter(|(of, _)| *of == id).map_or(&[][..], |(_, all)| all);
        let edits = edits.iter().map(|edit| version(when(edit.at), &edit.text));
        let list = column![].extend(first).extend(edits).spacing(8);
        let list = rolling(container(list).padding(Padding::ZERO.right(12)));
        let list = container(glide(list.anchor_bottom().width(Fill))).max_height(360);
        let close = action(self.t.actions.dismiss, Kind::Secondary, theme::MEDIUM);
        let close = close.on_press(send(HubMessage::Open(None)));
        let close = container(close).align_right(Fill);
        column![title(t.edits), list, close].spacing(16).into()
    }

    /// A conversa do canal de voz em que estou, ao lado da chamada.
    pub fn voice_chat(self) -> Element<'a, Message> {
        let found = self.home.voice_talk().and_then(|(index, talk, _)| {
            Some((self.servers.get(index)?, self.hubs.lives.get(index)?, talk))
        });
        let Some((saved, live, talk)) = found else { return space().into() };
        let name = text(shorten(&talk.name, 26)).size(14).font(fonts::BOLD);
        let close = button(iced::widget::center(mark(Icon::Close, 10.0)));
        let close = close.kind(Kind::Quiet).padding(0).width(30).height(30);
        let close = close.on_press(Message::ToggleSide(super::call::Side::Chat));
        let icon = super::icons::icon(Icon::Chat, 16.0, |c| c.secondary);
        let head = row![icon, name.width(Fill)].push(self.pins_button(live)).push(close);
        let head = head.spacing(10).align_y(Center);
        let head = container(head).padding(Padding::from([8, 8]).left(16));
        column![head, line(), self.messages(saved, live), self.compose(live)].into()
    }

    fn talk_head(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
        width: f32,
    ) -> Element<'a, Message> {
        row![self.who(index, saved, live)]
            .push(self.way_in(index, width >= WAY_IN_ROOMY, false))
            .push(space::horizontal())
            .push(glow(
                super::friends::toggle(
                    self.t,
                    self.home.friends.waiting(),
                    self.hubs.friends,
                    width >= ROOMY,
                    send(HubMessage::Friends),
                ),
                self.home.friends.circle.lights.of_friends(),
            ))
            .spacing(WHO_GAP)
            .align_y(Center)
            .into()
    }

    /// De que servidor se trata, sempre com a mesma largura.
    fn who(self, index: usize, saved: &'a SavedServer, live: &'a HubLive) -> Element<'a, Message> {
        let members = live.state.online();
        let below = match status(self.t, saved, Some(live)) {
            Some((words, color)) => caption(words).style(theme::tinted(color)),
            None => online(self.t, members),
        };
        let name = text(shorten(&saved.name, 26)).size(14).font(fonts::BOLD);
        let name = name.wrapping(text::Wrapping::None);
        let photo = live.state.key.and_then(|key| self.portraits.of_member(key));
        let face = avatar(&saved.name, index + 1, 32.0, Voice::Quiet, photo);
        let edge = container(space()).width(1).height(30).style(theme::plain(|c| c.strong_edge));
        let age = super::adult::tag(super::adult::is_marked(live, Sign::Server));
        let name = row![name].push(age).spacing(8).align_y(Center);
        let words = column![name, below.wrapping(text::Wrapping::None)];
        who_block(row![edge, face, words].spacing(12))
    }

    /// Ao lado do nome do servidor, em qualquer lugar dele e também na chamada: leva à tela de gerenciar. Para
    /// quem não cuida de nada, ela só conta como o servidor é, e o botão diz isso.
    /// `is_open`: já estou nela, e ele volta à conversa.
    pub fn way_in(
        self,
        index: usize,
        is_roomy: bool,
        is_open: bool,
    ) -> Option<Element<'a, Message>> {
        let t = &self.t.hub;
        let live = self.hubs.lives.get(index)?;
        let (icon, label) =
            if self.runs(live) { (Icon::Gear, t.manage) } else { (Icon::Info, t.about_server) };
        let page = if is_open { HubPage::Talk(index) } else { HubPage::Manage(index) };
        let open = send(HubMessage::Go(Some(page)));
        let kind = if is_open { Kind::Selected } else { Kind::Secondary };
        if !is_roomy {
            let small = tool(icon, kind).on_press(open);
            return Some(super::hint::hint(small, label, super::hint::Side::Below));
        }
        let size = (theme::SMALL + 14.0, theme::CONTROL_SMALL);
        let gate = super::widgets::with_icon(icon, label, (13.0, 8.0), kind, size);
        Some(gate.on_press(open).into())
    }

    /// Cuida de algo neste servidor.
    pub fn runs(self, live: &HubLive) -> bool {
        Power::ALL.into_iter().any(|power| live.state.can(self.me, power))
    }

    /// O nome do canal à vista, e o que há para ver dele.
    fn room_head(
        self,
        live: &'a HubLive,
        channel: &'a Channel,
        is_roomy: bool,
    ) -> Element<'a, Message> {
        let t = &self.t.hub;
        let is_voice = live.state.voice_of(channel.id).is_some();
        let icon = if is_voice { Icon::Sound } else { Icon::Hash };
        let icon = super::icons::icon(icon, 18.0, |c| c.accent);
        let name = text(shorten(&channel.name, 40)).size(17).font(fonts::BOLD);
        let slow = channel.slow.filter(|slow| *slow > 0).map(|slow| {
            let icon = super::icons::icon(Icon::Clock, 13.0, |c| c.secondary);
            let words = caption(super::staff::span(u64::from(slow)));
            let pace = row![icon, words].spacing(5).align_y(Center);
            hint::hint(pace, t.slow, hint::Side::Below)
        });
        let is_searching = self.hubs.searches || live.state.found.is_some();
        let field = is_searching.then(|| {
            let field = input(t.search, &self.hubs.search, |text| send(HubMessage::Search(text)))
                .on_submit(send(HubMessage::Find))
                .id(SEARCH)
                .size(13);
            container(super::sheet::within(Icon::Search, field, None)).max_width(260)
        });
        let search = if is_searching {
            let close = tool(Icon::Close, Kind::Quiet).on_press(send(HubMessage::Searches(false)));
            hint::hint(close, t.search_close, hint::Side::Below)
        } else {
            let search = tool(Icon::Search, Kind::Quiet);
            let search = search.on_press(send(HubMessage::Searches(true)));
            hint::hint(search, t.search, hint::Side::Below)
        };
        let people = is_roomy.then(|| {
            let is_shown = !self.hubs.hides_members;
            let label = if is_shown { t.hide_members } else { t.show_members };
            let people = tool(Icon::People, Kind::Quiet);
            let people = people.on_press(send(HubMessage::HideMembers(is_shown)));
            hint::hint(people, label, hint::Side::Below)
        });
        let tools = row![]
            .push(self.gallery_button(live))
            .push(self.pins_button(live))
            .push(field)
            .push(search)
            .push(people)
            .spacing(4)
            .align_y(Center);
        let name = row![icon, name.wrapping(text::Wrapping::None)]
            .push(mode_mark(channel.mode, 14.0))
            .push(slow)
            .spacing(8)
            .align_y(Center);
        let name = row![container(name).width(Fill).clip(true), tools].spacing(8).align_y(Center);
        let name = container(name).padding(Padding::from([0, 12]).left(18)).center_y(54);
        column![name, line()].into()
    }

    /// A conversa, e quem é do servidor.
    fn talk(self, live: &'a HubLive, saved: &'a SavedServer, width: f32) -> Element<'a, Message> {
        if live.state.channels.is_empty() {
            return block(self.waiting(saved, live, true));
        }
        let is_roomy = width >= ROOMY;
        let channel = live.channel.and_then(|id| live.state.channel(id));
        let name = channel.map(|channel| self.room_head(live, channel, is_roomy));
        let locked = channel.filter(|it| it.locked == Some(true) && live.state.found.is_none());
        let age = channel.filter(|_| live.state.found.is_none());
        let age = age.and_then(|it| self.age_page(saved, live, Sign::Text(it.id)));
        let index = self.servers.iter().position(|it| std::ptr::eq(it, saved));
        let around = Padding::from([10, 14]).bottom(0);
        let shout = index.map(|index| self.shout(index, around));
        let words = match age.or_else(|| locked.and_then(|it| self.pin_page(live, it.id))) {
            Some(page) => block(column![].push(name).push(shout).push(page)),
            None => {
                // Trocar de canal troca só a conversa: o campo de escrever não se mexe.
                let number = live.channel.unwrap_or(0).unsigned_abs() * 2;
                let number = number + u64::from(live.state.found.is_some());
                let messages = enter(number, self.messages(saved, live));
                let words = column![].push(name).push(shout).push(messages);
                block(words.push(self.compose(live)))
            }
        };
        let friends = self.hubs.friends.then(|| self.home.friends.view());
        if !is_roomy {
            // Sem espaço ao lado, a lista passa por cima da conversa.
            let above = friends
                .map(|it| container(iced::widget::opaque(slide(it))).align_right(Fill).into());
            let above = passing(above, || {
                let friends = self.home.friends_leave.then(|| slide(self.home.friends.view()))?;
                Some(container(friends).align_right(Fill).into())
            });
            return iced::widget::stack![words].push(above).into();
        }
        if self.hubs.hides_members && friends.is_none() {
            return words;
        }
        let people = friends.unwrap_or_else(|| self.people(live));
        let people = enter(u64::from(self.hubs.friends), people);
        row![words, people].spacing(GAP).into()
    }

    pub fn channels(
        self,
        index: usize,
        saved: &'a SavedServer,
        live: &'a HubLive,
    ) -> Element<'a, Message> {
        let may_move = live.state.phase == Phase::Open && live.state.can(self.me, Power::Channels);
        let can_move = self.can_arrange(live);
        let is_free = can_move && self.hubs.arranging == Some(index);
        let banner = live.state.key.and_then(|key| self.portraits.sign(key, Sign::Server));
        let banner = banner.map(|banner| {
            let picture = super::profile::banner(Some(banner), index, theme::RADIUS.into());
            let banner = container(picture).height((CHANNELS / Shape::Wide.ratio()).floor());
            container(banner).padding(Padding::ZERO.bottom(8))
        });
        let t = &self.t.hub;
        let seek = self.hubs.seek_room.as_deref();
        let press = if seek.is_some() { None } else { Some(String::new()) };
        let lens = tool(if seek.is_some() { Icon::Close } else { Icon::Search }, Kind::Quiet);
        let lens = lens.on_press(send(HubMessage::SeekRoom(press)));
        let lens = hint::hint(lens, t.find_channel, hint::Side::Below);
        let name = text(t.channels).size(15).font(fonts::BOLD).width(Fill);
        let add = self.can_open_room(live).then(|| {
            let add = tool(Icon::Add, Kind::Quiet);
            let add = add.on_press(send(HubMessage::Open(Some(HubDialog::OpenRoom))));
            hint::hint(add, t.room_open, hint::Side::Below)
        });
        let head = row![name].push(add).push(lens).align_y(Center);
        let field = seek.map(|seek| {
            let field = input(t.find_channel, seek, |text| send(HubMessage::SeekRoom(Some(text))));
            super::sheet::within(Icon::Search, field.id(SEEK_ROOM).size(13), None)
        });
        let head = column![head].push(field).spacing(8).padding(Padding::from([8, 10]).left(16));
        let list = column![].push(banner).push(self.rooms(index, saved, live, is_free));
        let list = container(list).padding(Padding::new(8.0).top(2));
        // Uma imagem que a rolagem corta para antes do contorno do cartão.
        let list = container(scroll(list)).padding(Padding::ZERO.bottom(theme::EDGE));
        let list = column![head, list.width(Fill).height(Fill)];
        if !may_move {
            return list.into();
        }
        let list = menu::spot(list, Target::Channels(index));
        let done = is_free.then(|| {
            let done = small(self.t.hub.lock_places, Kind::Primary, 0.0).width(Fill);
            container(done.on_press(send(HubMessage::Arrange(None)))).padding(10)
        });
        column![list].push(done).into()
    }

    pub fn unread_in(self, saved: &SavedServer, live: &HubLive, channel: &Channel) -> usize {
        live.unread_in(saved, channel, (self.me, &self.home.friends.circle.quiet))
    }

    /// Quantas vezes me marcaram neste canal desde que o li.
    pub fn marks(self, saved: &SavedServer, live: &HubLive, channel: i64) -> usize {
        live.marks(saved, channel, self.me, &self.home.friends.circle.quiet)
    }

    /// Só em um servidor que sabe guardar a ordem.
    fn can_arrange(self, live: &HubLive) -> bool {
        live.state.approval.is_some()
            && live.state.phase == Phase::Open
            && live.state.can(self.me, Power::Channels)
    }

    /// No botão direito sobre um canal: a imagem dele, e o que vale para todos.
    pub fn sign_options(self, index: usize, of: Sign) -> Option<(String, Vec<Item<'a>>)> {
        let state = &self.hubs.lives.get(index)?.state;
        let talk = match of {
            Sign::Text(id) => Some(id),
            Sign::Voice(id) => {
                let voice = state.voices.iter().find(|it| it.id == id)?;
                voice.talk.as_ref().map(|talk| talk.id)
            }
            Sign::Server => None,
        };
        let quiet = talk.map(|id| {
            let is_quiet = self.servers[index].quiet.contains_key(&id.to_string());
            if is_quiet {
                let back = send(HubMessage::QuietChannel(index, id, None));
                Item::Action(self.t.hub.unquiet_channel, back)
            } else {
                Item::More(self.t.hub.quiet_channel, Target::QuietChannel(index, id))
            }
        });
        let name = match of {
            Sign::Text(id) => format!("# {}", state.channels.iter().find(|it| it.id == id)?.name),
            Sign::Voice(id) => state.voices.iter().find(|it| it.id == id)?.name.clone(),
            Sign::Server => state.server.clone(),
        };
        let t = &self.t.hub;
        let shut = match of {
            Sign::Voice(id) => {
                let label = if self.is_shut(index, id) { t.voice_open } else { t.voice_shut };
                Some(Item::Action(label, send(HubMessage::Shut(index, id))))
            }
            _ => None,
        };
        // A sala que eu abri, eu fecho. Quem cuida dos canais, as de todos.
        let host = match of {
            Sign::Voice(id) => state.voices.iter().find(|it| it.id == id).and_then(|it| it.host),
            _ => None,
        };
        let may_close = |host| Some(host) == self.me || state.can(self.me, Power::Channels);
        let close = host.filter(|host| may_close(*host)).and_then(|_| match of {
            Sign::Voice(id) => {
                let close =
                    send(HubMessage::Extra(crate::app::extra::ExtraMessage::CloseRoom(index, id)));
                Some(Item::Danger(t.room_close, close))
            }
            _ => None,
        });
        let mine: Vec<_> = shut.into_iter().chain(quiet).chain(close).collect();
        let Some((_, mut items)) = self.channel_options(index) else {
            // Quem não cuida dos canais só escolhe o que vê e se eles avisam.
            return (!mine.is_empty()).then(|| (shorten(&name, 24), mine));
        };
        items.extend(mine);
        items.extend(self.place_option(index, of));
        if !has_signs(&state.running) {
            items.insert(0, Item::Action(t.sign_choose, send(HubMessage::TooOld)));
            return Some((shorten(&name, 24), items));
        }
        items.insert(0, Item::Action(t.sign_choose, send(HubMessage::ChooseSign(index, of))));
        if state.sign(of).is_some() {
            items.insert(1, Item::Action(t.sign_drop, send(HubMessage::DropSign(index, of))));
        }
        Some((shorten(&name, 24), items))
    }

    /// No botão direito sobre os canais.
    pub fn channel_options(self, index: usize) -> Option<(String, Vec<Item<'a>>)> {
        let (saved, live) = (self.servers.get(index)?, self.hubs.lives.get(index)?);
        let is_open = live.state.phase == Phase::Open;
        if !is_open || !live.state.can(self.me, Power::Channels) {
            return None;
        }
        let is_free = self.hubs.arranging == Some(index);
        let t = &self.t.hub;
        if !self.can_arrange(live) {
            // Melhor dizer o que falta do que não acontecer nada.
            let item = Item::Action(t.free_places, send(HubMessage::TooOld));
            return Some((shorten(&saved.name, 24), vec![item]));
        }
        let label = if is_free { t.lock_places } else { t.free_places };
        let next = (!is_free).then_some(index);
        let item = Item::Action(label, send(HubMessage::Arrange(next)));
        Some((shorten(&saved.name, 24), vec![item]))
    }

    /// Se posso levar outras pessoas de um canal de voz a outro. O servidor também confere.
    fn can_carry(self, live: &HubLive) -> bool {
        version(&live.state.running) >= CARRIES
            && live.state.phase == Phase::Open
            && live.state.can(self.me, Power::People)
    }

    /// O que dá para fazer com alguém do servidor: levar a outro canal, calar para todos e banir.
    pub fn member_options(self, index: usize, key: PublicKey) -> Vec<Item<'a>> {
        let mut items: Vec<_> = self.carry_option(index, key).into_iter().collect();
        let Some(live) = self.hubs.lives.get(index) else { return items };
        let member = live.state.members.iter().find(|member| member.key == key);
        let is_mine = Some(key) == self.me;
        let may_name = is_mine || member.is_some_and(|member| self.can_rule(live, member));
        if may_name && live.state.is_newest {
            let nick = HubMessage::More(MoreMessage::Nick(index, key));
            items.push(Item::Action(self.t.hub.nick, send(nick)));
        }
        // Na sala que eu abri, tiro quem está nela. O servidor não deixa com quem o administra.
        let is_my_guest = !is_mine
            && self.me.is_some()
            && live.state.voices.iter().any(|it| it.host == self.me && it.people.contains(&key));
        let can_rule = member.is_some_and(|member| self.can_rule(live, member));
        if is_my_guest && !can_rule && member.is_some_and(|it| it.role == Role::Member) {
            let out = send(HubMessage::Expel(index, key));
            items.push(Item::Danger(self.t.hub.room_out, out));
        }
        let Some(member) = member.filter(|member| self.can_rule(live, member)) else {
            return items;
        };
        let t = &self.t.hub;
        if member.muted.is_some() {
            let pardon = super::super::app::JusticeMessage::Pardon(index, key);
            items.push(Item::Action(self.t.justice.pardon, send(HubMessage::Justice(pardon))));
        } else if version(&live.state.running) >= CARRIES {
            let hush = |voice, on| send(HubMessage::Hush(index, key, voice, on));
            let is_everywhere = member.hushed.contains(&Member::EVERYWHERE);
            let here = live.state.voices.iter().find(|voice| voice.people.contains(&key));
            if let Some(voice) = here.filter(|_| !is_everywhere) {
                let is_on = member.hushed.contains(&voice.id);
                let label = if is_on { t.unhush_here } else { t.hush_here };
                items.push(Item::Action(label, hush(Some(voice.id), !is_on)));
            }
            let label = if is_everywhere { t.unhush_all } else { t.hush_all };
            items.push(Item::Action(label, hush(None, !is_everywhere)));
        }
        let is_in_voice = live.state.voices.iter().any(|voice| voice.people.contains(&key));
        if is_in_voice && version(&live.state.running) >= EXPELS {
            items.push(Item::Danger(t.expel, send(HubMessage::Expel(index, key))));
        }
        // Um bot é criado como um. A marca de antes da 0.20.0 só sai.
        if member.bot && !member.made {
            items.push(Item::Action(t.bot_unmark, send(HubMessage::Bot(index, key, false))));
        }
        let (label, dialog) = self.punishing(live, index, key);
        items.push(Item::Danger(label, send(HubMessage::Open(Some(dialog)))));
        items
    }

    /// Se cuido das pessoas deste servidor e estou acima desta. Ele também confere.
    pub fn can_rule(self, live: &HubLive, member: &Member) -> bool {
        let role = live.state.role;
        let has_power = |it: &Member| grades_of(live, it).any(|it| !it.powers.is_empty());
        let is_below = if role >= Role::Admin {
            member.role < role
        } else {
            member.role == Role::Member && !has_power(member)
        };
        let can = live.state.phase == Phase::Open && live.state.can(self.me, Power::People);
        can && is_below && Some(member.key) != self.me
    }

    /// Para que outros canais de voz esta pessoa pode ir, se estiver em um e couber a mim levá-la.
    fn ways(self, live: &'a HubLive, key: PublicKey) -> Vec<&'a VoiceChannel> {
        let is_open = live.state.phase == Phase::Open;
        let may = Some(key) == self.me || live.state.can(self.me, Power::People);
        let is_here = |voice: &&VoiceChannel| voice.people.contains(&key);
        if !is_open || !may || !live.state.voices.iter().any(|voice| is_here(&voice)) {
            return Vec::new();
        }
        // Um servidor de antes dos cargos não diz quem pode entrar: qualquer membro.
        let fits = |it: &&VoiceChannel| it.allowed.is_empty() || it.allowed.contains(&key);
        let others = live.state.voices.iter().filter(|voice| !is_here(voice));
        others.filter(fits).take(MOST_CARRY).collect()
    }

    /// Abre a lista dos canais.
    fn carry_option(self, index: usize, key: PublicKey) -> Option<Item<'a>> {
        let live = self.hubs.lives.get(index)?;
        let has_ways = !self.ways(live, key).is_empty();
        let label = self.t.hub.carry_to;
        // Melhor dizer o que falta do que não acontecer nada.
        let is_old = Some(key) != self.me && version(&live.state.running) < CARRIES;
        has_ways.then(|| {
            if is_old {
                Item::Action(label, send(HubMessage::TooOld))
            } else {
                Item::More(label, Target::Carry(index, key))
            }
        })
    }

    pub fn carry_list(self, index: usize, key: PublicKey) -> Option<(String, Vec<Item<'a>>)> {
        let live = self.hubs.lives.get(index)?;
        let member = live.state.members.iter().find(|member| member.key == key)?;
        let item = |it: &VoiceChannel| {
            Item::Named(shorten(&it.name, 24), send(HubMessage::Carry(index, key, it.id)))
        };
        let items: Vec<_> = self.ways(live, key).into_iter().map(item).collect();
        let title = (self.t.hub.carry_who)(&shorten(&member.name, 14));
        (!items.is_empty()).then_some((title, items))
    }

    /// Um canal de voz na lista em que se arrastam as pessoas.
    pub fn seats(
        self,
        index: usize,
        live: &'a HubLive,
        voice: &'a VoiceChannel,
        is_hidden: bool,
    ) -> seats::Channel<'a> {
        let can_carry = self.can_carry(live);
        let people = Home::talking(live, voice);
        let is_shut = self.is_shut(index, voice.id);
        let people = people.into_iter().map(|(place, member)| {
            let can_go = (can_carry || Some(member.key) == self.me) && !is_shut;
            (member.key, can_go, fold(is_shut, self.seated(index, voice, place, member)))
        });
        let head = self.voice_head(index, voice, false, true);
        let of = Target::Channel(index, Sign::Voice(voice.id));
        let head = fold(is_hidden, menu::spot(head, of));
        seats::Channel { id: voice.id, head, people: people.collect() }
    }

    /// Um canal de voz, com quem está nele. Clicar entra, ou volta à chamada.
    pub fn voice(
        self,
        index: usize,
        voice: &'a VoiceChannel,
        people: Vec<(usize, &'a Member)>,
        is_free: bool,
    ) -> Element<'a, Message> {
        let head = self.voice_head(index, voice, is_free, is_free);
        let has_people = !people.is_empty();
        let people = people.into_iter();
        let people = people.map(|(place, member)| self.seated(index, voice, place, member));
        let people = column(people).padding(Padding::ZERO.left(20).top(4).bottom(4));
        let people = has_people.then(|| fold(self.is_shut(index, voice.id), people));
        column![head].push(people).into()
    }

    /// Recolhido: não mostra quem está nele, nem quantos.
    pub fn is_shut(self, index: usize, voice: i64) -> bool {
        self.servers.get(index).is_some_and(|saved| saved.shut.contains(&voice))
    }

    /// `has_signs`: com a imagem dele. Na tela inicial, só o nome.
    fn voice_head(
        self,
        index: usize,
        voice: &'a VoiceChannel,
        is_free: bool,
        has_signs: bool,
    ) -> Element<'a, Message> {
        let is_mine = self.home.mini.is_some_and(|call| call.place == Some((index, voice.id)));
        let color: Pick = if is_mine { |c| c.success } else { |c| c.secondary };
        let name = text(shorten(&voice.name, 20)).size(13).font(fonts::MEDIUM);
        let name = name.wrapping(text::Wrapping::None).width(Fill);
        let line = row![].push(grip(is_free)).spacing(6);
        let line = line.push(super::icons::icon(Icon::Sound, 14.0, color)).push(name);
        let lock = lock(voice.access.as_ref(), voice.circle.as_ref(), voice.locked);
        let live = self.hubs.lives.get(index);
        let age = live.is_some_and(|live| super::adult::is_marked(live, Sign::Voice(voice.id)));
        // A de um membro, que um dia fecha sozinha.
        let passing = voice.host.map(|_| super::icons::icon(Icon::Clock, 12.0, |c| c.secondary));
        let line = line.push(super::adult::tag(age)).push(passing).push(lock);
        let talk = voice.talk.as_ref();
        let known = self.servers.get(index).zip(self.hubs.lives.get(index));
        let count = talk.zip(known).map_or((0, 0), |(talk, (saved, live))| {
            (self.unread_in(saved, live, talk), self.marks(saved, live, talk.id))
        });
        let of = Sign::Voice(voice.id);
        // Recolhido, a seta fica sempre ali: se só aparecesse com gente, contaria que há alguém.
        let is_shut = self.is_shut(index, voice.id);
        let has_arrow = !is_free && (is_shut || !voice.people.is_empty());
        // Quem toca música ali fica à vista, com o nome dela.
        let player = live.filter(|_| !is_free).and_then(|live| self.player(live, voice.id));
        let line = line.push(player.is_some().then(|| space().width(24)));
        let line = line.push(has_arrow.then(|| space().width(20))).align_y(Center);
        let enter = match self.hubs.lives.get(index).filter(|_| has_signs) {
            Some(live) => self.entry(live, of, line, is_mine),
            None => plain(line, is_mine),
        };
        let enter = enter.on_press(send(HubMessage::JoinVoice(index, voice.id)));
        // A conversa dele também avisa daqui.
        let key = self.hubs.lives.get(index).and_then(|live| live.state.key);
        let light = key.zip(talk).map(|(key, talk)| Place::Hub(key, Some(talk.id)));
        let light = light.and_then(|place| self.home.friends.circle.lights.of(place));
        let enter = glow(enter, light);
        let sign = self.hubs.lives.get(index).filter(|_| has_signs);
        let sign = sign.and_then(|live| self.portraits.sign(live.state.key?, of));
        // Sobre uma imagem, só o traço sumiria: a seta ganha o fundo de um botão.
        let (kind, size) =
            if sign.is_some() { (Kind::Secondary, 13.0) } else { (Kind::Quiet, 11.0) };
        let arrow = has_arrow.then(|| {
            let icon = if is_shut { Icon::Forward } else { Icon::ChevronDown };
            let arrow = button(iced::widget::center(mark(icon, size)))
                .kind(kind)
                .padding(0)
                .width(24)
                .height(24)
                .on_press(send(HubMessage::Shut(index, voice.id)));
            let t = &self.t.hub;
            let arrow = hinted(arrow, if is_shut { t.voice_open } else { t.voice_shut });
            container(arrow).align_right(Fill).center_y(Fill).padding(Padding::ZERO.right(3))
        });
        let at = if has_arrow { 30.0 } else { 6.0 };
        // A conversa e o que há por ler ficam antes dele.
        let shift = if player.is_some() { 28.0 } else { 0.0 };
        let player = player.map(|player| {
            let player = container(player).align_right(Fill).center_y(Fill);
            player.padding(Padding::ZERO.right(at))
        });
        let enter = iced::widget::stack![enter].push(arrow).push(player);
        let chat = send(HubMessage::OpenVoiceChat(index, voice.id));
        let place = (if has_arrow { 28.0 } else { 10.0 } + shift, sign.is_some());
        let pinned = |row| counted(row, count, chat, place);
        if talk.is_none() || is_free {
            return pinned(enter.into());
        }
        // Só com o mouse em cima do canal, como as outras coisas que quase não se usam.
        let open = button(iced::widget::center(mark(Icon::Chat, 14.0)))
            .kind(Kind::Secondary)
            .padding(0)
            .width(26)
            .height(26)
            .on_press(send(HubMessage::OpenVoiceChat(index, voice.id)));
        let open = hinted(open, self.t.hub.open_chat);
        let open = container(open).align_right(Fill).center_y(Fill);
        let right = if has_arrow { 30.0 } else { 3.0 } + shift;
        pinned(iced::widget::hover(enter, open.padding(Padding::ZERO.right(right))))
    }

    /// O bot que toca música neste canal agora.
    fn player(self, live: &'a HubLive, voice: i64) -> Option<Element<'a, Message>> {
        let (music, _) = live.state.music(voice).filter(|(it, _)| !it.is_paused())?;
        let mut members = live.state.members.iter().enumerate();
        let (place, bot) = members.find(|(_, member)| member.key == music.by)?;
        let photo = self.portraits.of_member(bot.key);
        let face = avatar(&bot.name, place + 1, 22.0, Voice::Speaking, photo);
        let words = format!("{}: {}", shorten(&bot.name, 20), shorten(&music.title, 60));
        Some(hint::hint(face, words, hint::Side::Above))
    }

    /// Um canal na lista, com a imagem dele atrás do nome, se tiver.
    pub fn entry(
        self,
        live: &'a HubLive,
        of: Sign,
        line: iced::widget::Row<'a, Message>,
        is_chosen: bool,
    ) -> Button<'a, Message> {
        let sign = live.state.key.and_then(|key| self.portraits.sign(key, of));
        let Some(sign) = sign else { return plain(line, is_chosen) };
        // Inteira, da largura da lista: é ela que dá a altura.
        let picture = iced::widget::image::Image::new(sign.clone())
            .width(Fill)
            .content_fit(iced::ContentFit::Contain)
            .border_radius(theme::RADIUS - EDGE);
        // Embaixo, sobre uma sombra: o nome se lê em qualquer imagem.
        let line = container(line).padding([5, 11]).align_bottom(Fill).style(theme::shade);
        let ring = is_chosen.then(|| container(space()).width(Fill).height(Fill));
        let ring = ring.map(|ring| ring.style(theme::chosen_sign));
        let entry = container(iced::widget::stack![picture, line]).padding(EDGE);
        button(iced::widget::stack![entry].push(ring)).kind(Kind::Quiet).padding(0).width(Fill)
    }

    /// Alguém em um canal de voz. Clicar mostra o cartão, e o botão direito, as opções.
    fn seated(
        self,
        index: usize,
        voice: &'a VoiceChannel,
        place: usize,
        member: &'a Member,
    ) -> Element<'a, Message> {
        let face = self.face(place, member.key, &member.name, 22.0);
        let name = text(shorten(&member.name, 18)).size(12).wrapping(text::Wrapping::None);
        let doing = voice.doing(member.key);
        let mark = |icon, color| super::icons::icon(icon, 13.0, color);
        let (state, sound) = self.sound_of(index, voice, member);
        let is_hushed = member.is_hushed(voice.id);
        let is_quiet = is_hushed && !sound.deafened;
        let mic: Option<Pick> = sound.mic().or_else(|| is_quiet.then_some(|c| c.hushed));
        let line = row![face, container(name).width(Fill).clip(true)]
            .push(sound.cut())
            .push(doing.camera.then(|| mark(Icon::Camera, |c| c.info)))
            .push(doing.screen.then(|| mark(Icon::Screen, |c| c.info)))
            .push(mic.map(|color| mark(Icon::MicOff, color)))
            .push(sound.deafened.then(|| mark(Icon::HeadphonesOff, |c| c.danger)))
            .spacing(6)
            .align_y(Center);
        let kind = self.seat_kind(member.key);
        let person = button(line).kind(kind).padding([2, 7]).width(Fill);
        let person = container(person.on_press(keep(member.key))).padding(1);
        let state = if is_quiet && !sound.silenced { Voice::Muted } else { state };
        let person = peek(person.style(theme::seat(state)), Whom::Key(member.key));
        menu::spot(person, Target::Member(index, member.key))
    }

    /// O cartão desta pessoa está aberto: a linha dela fica marcada.
    fn seat_kind(self, key: PublicKey) -> Kind {
        if self.home.peeked == Some(key) { Kind::Selected } else { Kind::Quiet }
    }

    /// Se fala agora e o que desligou. Do canal em que estou, quem sabe é a chamada; dos outros, o
    /// servidor, que não ouve ninguém.
    fn sound_of(self, index: usize, voice: &VoiceChannel, member: &Member) -> (Voice, Status) {
        let here = self.home.mini.filter(|call| call.place == Some((index, voice.id)));
        if let Some(call) = here {
            if Some(member.key) == self.me {
                let mine = Status::mine(self.home.mute);
                return (mine.voice(call.am_speaking), mine);
            }
            let person = call.others.iter().find(|it| it.identity == Some(member.key));
            if let Some(person) = person.filter(|person| person.connected) {
                return (voice_of(person, call.heard), Status::of(person, call.heard));
            }
        }
        let doing = voice.doing(member.key);
        let silenced = is_silenced(self.home.known, member.key);
        let Doing { muted, deaf: deafened, reduced, .. } = doing;
        let status = Status { muted, deafened, reduced, silenced };
        (status.voice(false), status)
    }

    pub fn face(self, index: usize, key: PublicKey, name: &str, size: f32) -> Element<'a, Message> {
        let photo = if Some(key) == self.me {
            self.portraits.of(None)
        } else {
            self.portraits.of_member(key)
        };
        avatar(name, index + 1, size, Voice::Quiet, photo)
    }

    /// Enquanto não há o que mostrar: como está a ligação, e o gato se ela ainda pode vir.
    /// `offers` põe aqui o botão de hospedar, que em Gerenciar já está ao lado.
    pub fn waiting(
        self,
        saved: &'a SavedServer,
        live: &'a HubLive,
        offers: bool,
    ) -> Element<'a, Message> {
        if live.state.phase == Phase::Guarded {
            return self.prove();
        }
        let words = status(self.t, saved, Some(live));
        let words = words.map_or(self.t.hub.connecting, |(words, _)| words);
        let is_stuck = live.broken.is_some()
            || live.state.is_silent
            || live.way.is_some_and(|way| !matches!(way, Way::Connecting | Way::Open));
        let is_trying = !saved.address.is_empty()
            && !is_stuck
            && matches!(live.state.phase, Phase::Open | Phase::Connecting | Phase::Lost);
        let cat = is_trying.then(|| loader(LOADER));
        let host = (offers && can_host(saved, live)).then(|| self.host());
        let is_silent = live.state.is_silent && live.state.phase == Phase::Connecting;
        let hint = is_silent.then(|| caption(self.t.hub.nobody_hint));
        let is_out = matches!(live.state.phase, Phase::Refused(_));
        let why = live
            .state
            .sentence
            .as_ref()
            .filter(|_| is_out)
            .map(|it| container(super::justice::about(self.t, None, it)).max_width(420));
        let content = column![].push(cat).push(quiet(words).center()).push(why);
        let content = content.push(hint).push(host);
        let content = content.spacing(14).align_x(Center);
        container(content).padding(24).center(Fill).into()
    }

    fn host(self) -> Button<'a, Message> {
        action(self.t.hub.host_here, Kind::Primary, theme::LARGE)
            .on_press(send(HubMessage::Open(Some(HubDialog::Host))))
    }

    /// Onde o servidor fica, para quem o criou: neste computador ou em outro.
    pub fn hosting(
        self,
        saved: &'a SavedServer,
        live: &'a HubLive,
    ) -> Option<Element<'a, Message>> {
        let t = &self.t.hub;
        if can_host(saved, live) {
            let host = self.host().width(Fill);
            return Some(column![host, caption(t.host_note)].spacing(8).into());
        }
        if !saved.here {
            return None;
        }
        let is_reachable = self.hubs.hosted.get(&saved.key).is_some_and(Hosted::is_reachable);
        let change = |label, kind| {
            let change = small(label, kind, 0.0).width(Fill);
            change.on_press(send(HubMessage::Open(Some(HubDialog::Host))))
        };
        if live.broken.is_some() {
            let stop = small(t.host_stop, Kind::Secondary, 0.0).width(Fill);
            let stop = stop.on_press(send(HubMessage::StopHosting));
            return Some(column![change(t.choose_folder, Kind::Primary), stop].spacing(8).into());
        }
        let folder = live.folder.as_ref().map(|folder| {
            caption(folder.display().to_string()).wrapping(text::Wrapping::WordOrGlyph)
        });
        let show = small(self.t.safety.open_folder, Kind::Secondary, 0.0).width(Fill);
        let show = show.on_press(send(HubMessage::ShowFolder));
        let folders = row![show, change(t.change_folder, Kind::Secondary)].spacing(8);
        let head = (live.state.phase == Phase::Open).then(|| {
            // Sem internet, funciona só para quem está neste computador.
            let (words, color): (_, Pick) =
                if is_reachable { (t.hosted, |c| c.success) } else { (t.offline, |c| c.warning) };
            caption(words).style(theme::tinted(color))
        });
        let copy = small(t.copy_code, Kind::Primary, 0.0).width(Fill);
        let copy = copy.on_press(send(HubMessage::CopyCode));
        let stop = small(t.host_stop, Kind::Secondary, 0.0).width(Fill);
        let stop = stop.on_press(send(HubMessage::StopHosting));
        let content = column![].push(head).push(copy).push(caption(t.host_note));
        let content = content.push(folder).push(folders).push(stop);
        let content = content.push(self.backup_button());
        Some(content.spacing(8).into())
    }

    fn messages(self, saved: &'a SavedServer, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        if let Some((_, found)) = &live.state.found {
            if self.hubs.sifting.gallery.is_some() {
                return self.gallery(live);
            }
            // O que ainda não confirmei poder ver também não aparece na busca.
            let is_seen = |said: &&Said| {
                crate::app::adult::missing(saved, live, Sign::Text(said.post.channel)).is_none()
            };
            let rows = found.iter().filter(is_seen).enumerate().map(|(at, said)| {
                let channel = live.state.channel(said.post.channel);
                let turn =
                    Turn { follows: false, is_last: true, widest: chat::widest(chat::WIDEST) };
                let name = channel.map_or("…", |it| it.name.as_str());
                self.said(live, (at, said), Some(name), turn)
            });
            let list = column![self.found_head(live, found.len())].extend(rows);
            let list = list.push(self.older_found(live)).spacing(8);
            return scroll(container(list).padding(16));
        }
        let pages = live.channel.and_then(|id| live.state.pages.get(&id));
        let all = pages.map_or(&[][..], |pages| &pages.all);
        let is_unsent = |post: &nekoyobu_hub::Post| Some(post.channel) == live.channel;
        if all.is_empty() && !live.state.unsent.iter().any(|(_, post)| is_unsent(post)) {
            if pages.is_none_or(|pages| !pages.ready) {
                return self.waiting(saved, live, true);
            }
            let name = live.channel.and_then(|id| live.state.channel(id));
            let name = name.map(|channel| (t.start_of)(&shorten(&channel.name, 32)));
            return super::sheet::nothing(Icon::Chat, name, t.empty);
        }
        iced::widget::responsive(move |size| self.talked(live, size)).into()
    }

    /// A conversa do canal, em balões: os meus à direita.
    fn talked(self, live: &'a HubLive, size: iced::Size) -> Element<'a, Message> {
        const SIDES: f32 = 16.0;
        let t = &self.t.hub;
        let pages = live.channel.and_then(|id| live.state.pages.get(&id));
        let all = pages.map_or(&[][..], |pages| &pages.all);
        let widest = chat::widest(size.width - 2.0 * SIDES - FACE - 10.0);
        let unsent =
            live.state.unsent.iter().filter(|(_, post)| Some(post.channel) == live.channel);
        let unsent = unsent.map(|(_, post)| {
            let words = text(&post.text).size(13).wrapping(text::Wrapping::WordOrGlyph);
            let bubble = chat::bubble(
                words,
                Whose::Mine,
                (true, true),
                None,
                widest,
                Copied { at: None, words: "" },
            );
            let note = caption(t.unsent).style(theme::tinted(|c| c.warning));
            let sent = column![bubble, note].spacing(3).align_x(iced::Alignment::End);
            container(sent).align_right(Fill).into()
        });
        let older = pages.is_some_and(|pages| pages.more).then(|| {
            let older = small(t.older, Kind::Secondary, theme::MEDIUM);
            container(older.on_press(send(HubMessage::Older))).center_x(Fill)
        });
        // Quem atende e escolheu uma pessoa só vê a conversa com ela.
        let only = live.only();
        let is_in = |said: &Said| only.is_none() || said.whose.is_none() || said.whose == only;
        let rows: Vec<_> = all.iter().enumerate().filter(|(_, said)| is_in(said)).collect();
        // O que alguém diz de uma vez fica junto, com o nome e a foto só no começo.
        let day = |said: &Said| chat::day_of(said.post.at / 1000);
        let mut follows = vec![false; rows.len()];
        let mut first: Option<&Said> = None;
        for (at, (_, said)) in rows.iter().enumerate() {
            let is_same = first.is_some_and(|it| goes_with(said, it) && day(said) == day(it));
            follows[at] = is_same;
            if !is_same {
                first = Some(said);
            }
        }
        let mut parts: Vec<Element<'a, Message>> = Vec::new();
        let mut group = Vec::new();
        for (at, (place, said)) in rows.iter().enumerate() {
            if at == 0 || day(said) != day(rows[at - 1].1) {
                parts.push(chat::day_line(chat::day_name(self.t, day(said))));
            }
            let is_last = follows.get(at + 1) != Some(&true);
            let turn = Turn { follows: follows[at], is_last, widest };
            group.push(self.said(live, (*place, said), None, turn));
            if is_last {
                let all = std::mem::take(&mut group);
                parts.push(column(all).spacing(chat::NEAR).into());
            }
        }
        let list = column![].push(older).extend(parts).extend(unsent).spacing(chat::FAR);
        let list = container(list).width(Fill).padding(SIDES);
        // Com pouco escrito, fica embaixo, perto do campo de escrever.
        let list = row![space().width(1).height(size.height), list].align_y(iced::Bottom);
        // Presa embaixo: a mensagem nova aparece, a não ser que a pessoa esteja lendo acima.
        glide(rolling(list).anchor_bottom().width(Fill).height(Fill))
    }

    fn said(
        self,
        live: &'a HubLive,
        (at, said): (usize, &'a Said),
        channel: Option<&'a str>,
        turn: Turn,
    ) -> Element<'a, Message> {
        let index = live.state.members.iter().position(|it| it.key == said.author);
        let known = index.and_then(|index| live.state.members.get(index));
        let name = known.map_or(said.name.as_str(), |member| member.name.as_str());
        let is_bot = known.is_some_and(|member| member.bot);
        // Entre os achados de uma busca, cada um diz de quem é e onde está.
        let is_mine = Some(said.author) == self.me && channel.is_none();
        let line = live.talk.chat.lines.get(at);
        let line = line.filter(|line| i64::from(line.number) == said.id);
        let copied = line.and_then(|line| live.talk.chat.copied(line));
        let mark = |at| Copied { at, words: self.t.room.copied };
        let moment = match channel {
            Some(_) => when(said.post.at),
            None => chat::stamp(said.post.at / 1000),
        };
        // Uma imagem ou um arquivo sem texto não tem balão que diga de quem é, nem quando foi.
        let is_bare = line.is_some_and(|it| it.text.is_empty() && !it.files.is_empty());
        let head = (!is_mine && !turn.follows || is_bare).then(|| {
            let who = text(shorten(name, 24)).size(13).font(fonts::BOLD);
            // Na cor do primeiro cargo. A que a própria pessoa escolheu vale mais.
            let color = known.and_then(|member| grades_of(live, member).next());
            let who = match color {
                Some(grade) => who.style(theme::grade(grade.color)),
                None => who,
            };
            let who = known_by(super::more::colored(who, known), said.author);
            let place = channel.map(|name| caption(format!("# {name}")));
            let head = row![who].push(bot_tag(self.t, is_bot)).push(caption(moment.clone()));
            head.push(place).spacing(8).align_y(Center)
        });
        let edited = said.edit.as_ref().map(|_| {
            let mark = caption(format!("({})", self.t.hub.edited)).size(11);
            let mark = iced::widget::mouse_area(mark)
                .on_press(send(HubMessage::ShowEdits(said.id)))
                .interaction(iced::mouse::Interaction::Pointer);
            hint::hint(mark, self.t.hub.edits, hint::Side::Above)
        });
        let pinned = said.pinned.then(|| super::icons::icon(Icon::Pin, 11.0, |c| c.accent));
        let has_marks = edited.is_some() || pinned.is_some();
        let marks = row![].push(edited).push(pinned).spacing(4).align_y(Center);
        let marks = has_marks.then_some(marks);

        let whose = if self.calls_me(live, said) {
            Whose::Calling
        } else if is_mine {
            Whose::Mine
        } else if is_bot {
            Whose::Bot
        } else {
            Whose::Theirs
        };
        let poll = said.post.poll.as_ref();
        let poll =
            poll.map(|poll| container(self.poll(live, said, poll)).width(turn.widest.min(WIDE)));
        let key = live.state.key;
        let has_words = line.is_some_and(|line| !line.text.is_empty()) && poll.is_none();
        let words = line.zip(key).filter(|_| has_words).map(|(line, key)| {
            let words = iced::widget::mouse_area(self.chat(live).words(at, line))
                .on_press(Message::Chat(ChatMessage::Copy(at)))
                .interaction(iced::mouse::Interaction::Pointer);
            Element::from(words).map(move |message| to_other(Other::Hub(key), message))
        });
        // Escolhendo o que apagar. Só com um balão, é ele que recua. Com anexos ou uma enquete, o
        // contorno vai em volta de tudo.
        let picked = live.picked.as_ref().filter(|_| channel.is_none());
        let picking = picked.map(|picked| Choice {
            can: self.can_drop(live, said),
            is_in: picked.contains(&said.id),
            is_first: picked.len() == 1,
            is_mine,
        });
        let is_plain = poll.is_none() && line.is_none_or(|line| line.files.is_empty());
        let (quoted, kept) = (self.quoted(live, said), self.whose(live, said));
        let has_bubble = words.is_some() || quoted.is_some() || kept.is_some();
        let spoken = has_bubble.then(|| {
            let inside = column![].push(quoted).push(kept).push(words).spacing(5);
            let when = (is_mine && turn.is_last).then(|| moment.clone());
            match picking.filter(|_| is_plain) {
                Some(pick) => {
                    let inside = chat::inside_of(inside, when, turn.widest);
                    choose::bubble(inside, (whose, turn.is_last), pick)
                }
                None => {
                    let is = (is_mine, turn.is_last);
                    chat::bubble(inside, whose, is, when, turn.widest, mark(copied))
                }
            }
        });
        let files = line.zip(key).filter(|(line, _)| !line.files.is_empty());
        let files = files.map(|(line, key)| {
            let files = container(self.chat(live).files().cards(&line.files)).max_width(WIDE);
            let shown = line.files.iter().filter(|file| file.picture.is_some());
            let shown: Vec<_> = shown.map(|file| file.id).collect();
            let files = seen(files.into(), key, shown);
            let files = files.map(move |message| to_other(Other::Hub(key), message));
            let at = copied.filter(|_| !has_bubble);
            copied::beside(files, is_mine, mark(at))
        });
        let side = if is_mine { iced::Alignment::End } else { iced::Alignment::Start };
        let body = column![].push(spoken).push(files).push(poll);
        let body: Element<'a, Message> = match picking.filter(|_| !is_plain) {
            Some(pick) => choose::whole(body.spacing(chat::NEAR).align_x(side), pick),
            None => body.spacing(chat::NEAR).align_x(side).into(),
        };
        let body = column![body].push(self.reactions(live, said));
        let body = body.spacing(chat::NEAR).align_x(side);
        let body = if is_mine { row![].push(marks).push(body) } else { row![body].push(marks) };
        let body = body.spacing(6).align_y(Center);
        let body: Element<'a, Message> = match (picking.is_some(), is_mine) {
            (true, true) => container(body).align_right(Fill).into(),
            (true, false) => body.into(),
            // Por dois segundos, o lugar dos botões é de “Copiado”.
            _ if copied.is_some() => speech(body, space(), is_mine),
            _ => speech(body, self.acts(live, said.id), is_mine),
        };
        let content = column![].push(head).push(body).spacing(5).align_x(side);
        let line = if is_mine {
            container(content.width(Fill))
        } else {
            let face: Element<'a, Message> = if turn.follows {
                space().width(FACE).into()
            } else {
                known_by(self.face(index.unwrap_or(0), said.author, name, FACE), said.author)
            };
            container(row![face, content].spacing(10))
        };
        let line = line.width(Fill);
        if picking.is_some() {
            let can = self.can_drop(live, said);
            return choose::line(line, can.then(|| send(HubMessage::Pick(said.id))));
        }
        menu::spot(line, Target::Post(said.id))
    }

    /// Alguém me marcou, ou respondeu a mim.
    fn calls_me(self, live: &HubLive, said: &Said) -> bool {
        let is_for = |me| {
            said.author != me
                && mention::is_for(said, (&live.state.members, &live.state.grades), me)
        };
        self.me.is_some_and(is_for)
    }

    /// As peças do chat da chamada, com a conversa deste servidor.
    fn chat(self, live: &'a HubLive) -> ChatView<'a> {
        ChatView {
            t: self.t,
            chat: &live.talk.chat,
            snapshot: &live.shelf.snapshot,
            showing: live.talk.showing.as_ref(),
            wish: live.state.key.map_or(Wish::Room, Wish::Hub),
            friend: Some(""),
            can_wait: false,
            besides: None,
            width: WIDE,
            members: &live.state.members,
            dark: self.home.dark,
            is_large: false,
            friend_face: None,
            portraits: None,
        }
    }

    /// Quem dá para marcar com o que se escreveu até agora.
    fn offered(self, live: &'a HubLive) -> Vec<&'a Member> {
        let channel = live.channel.and_then(|id| live.state.channel(id));
        let access = channel.and_then(|channel| channel.access.as_ref());
        let mut all = mention::offer(&live.talk.chat.draft, &live.state.members, access, self.me);
        if let Some(circle) = channel.and_then(|channel| channel.circle.as_ref()) {
            all.retain(|member| circle.contains(&member.key));
        }
        all
    }

    /// Posso chamar o servidor inteiro, e o que escrevo pode ser isso.
    fn offers_all(self, live: &HubLive) -> bool {
        let state = &live.state;
        let leads = |me| mention::leads(&state.members, &state.grades, me);
        mention::offers_all(&live.talk.chat.draft) && self.me.is_some_and(leads)
    }

    fn people_to_mark(self, live: &'a HubLive, offered: &[&'a Member]) -> Element<'a, Message> {
        let members = &live.state.members;
        let all = self.offers_all(live).then(|| {
            let t = &self.t.hub;
            let icon = iced::widget::center(mark(Icon::People, 15.0)).width(24).height(24);
            let name = text(format!("@{}", t.call_all)).size(13).font(fonts::SEMIBOLD);
            let line = row![icon, name, caption(t.call_all_text)].spacing(10).align_y(Center);
            button(line)
                .kind(if offered.is_empty() { Kind::Selected } else { Kind::Quiet })
                .padding([4, 8])
                .width(Fill)
                .on_press_maybe(live.state.key.map(|key| Message::Hub(HubMessage::Mark(key, None))))
                .into()
        });
        let rows = offered.iter().enumerate().map(|(at, member)| {
            let index = members.iter().position(|it| it.key == member.key).unwrap_or(0);
            let name = text(shorten(&member.name, 28)).size(13).font(fonts::SEMIBOLD);
            let twin = mention::is_shared(member, members).then(|| caption(shown_id(member.key)));
            let mood = member.online.then_some(member.mood);
            let dot = super::widgets::mood_mark(mood, member.on_phone, 10.0);
            let line = row![self.face(index, member.key, &member.name, 24.0), name]
                .push(twin)
                .push(space::horizontal())
                .push(dot);
            button(line.spacing(10).align_y(Center))
                .kind(if at == 0 { Kind::Selected } else { Kind::Quiet })
                .padding([4, 8])
                .width(Fill)
                .on_press_maybe(
                    live.state.key.map(|key| Message::Hub(HubMessage::Mark(key, Some(member.key)))),
                )
                .into()
        });
        container(column(rows.chain(all)).spacing(2))
            .padding(6)
            .width(Fill)
            .style(theme::panel)
            .into()
    }

    pub(super) fn compose(self, live: &'a HubLive) -> Element<'a, Message> {
        if self.is_mute_here(live) {
            let words = quiet(self.t.hub.notices_note);
            return container(words).center_x(Fill).padding([20, 12]).into();
        }
        if let Some(picked) = live.picked.as_ref().filter(|_| live.state.found.is_none()) {
            return self.picking(picked.len());
        }
        let chat = &live.talk.chat;
        let send = Message::Chat;
        let rewriting = live.rewriting.as_ref();
        let old = rewriting.and_then(|rewrite| live.said(rewrite.id));
        let is_new = rewriting.is_none();
        let files =
            (is_new && !chat.files.is_empty()).then(|| self.chat(live).attachments(ATTACHED));
        let rewriting = rewriting.map(|_| {
            let stop = button(iced::widget::center(mark(Icon::Close, 9.0)));
            let stop = stop.kind(Kind::Quiet).padding(0).width(24).height(24);
            let stop = stop.on_press(Message::Hub(HubMessage::StopRewrite));
            let icon = super::icons::icon(Icon::Pencil, 13.0, |c| c.secondary);
            row![icon, caption(self.t.hub.editing).width(Fill), stop].spacing(8).align_y(Center)
        });
        let going = live.sending.as_ref().map(|sending| {
            let percent = sending.load(std::sync::atomic::Ordering::Relaxed);
            caption((self.t.hub.sending)(&percent.to_string()))
        });
        let can_be_empty = if is_new {
            !chat.files.is_empty()
        } else {
            old.is_some_and(|old| !old.post.files.is_empty())
        };
        let has_something = !chat.draft.trim().is_empty() || can_be_empty;
        let is_ready = has_something && live.sending.is_none() && live.channel.is_some();
        let offered = self.offered(live);
        // Com a lista aberta, Enter marca a primeira pessoa, em vez de mandar.
        let offers_all = self.offers_all(live);
        let first = offered.first().map(|member| Some(member.key));
        let first = first.or_else(|| offers_all.then_some(None)).zip(live.state.key);
        let first = first.map(|(who, key)| Message::Hub(HubMessage::Mark(key, who)));
        // E com a dos comandos, escolhe o primeiro. Um que já está inteiro, e não pede mais nada, vai.
        let given = self.orders(live);
        let is_whole = |it: &Offer| it.parts.is_empty() && it.name == chat.draft.trim();
        let order = given.first().filter(|_| !given.iter().any(is_whole)).zip(live.state.key);
        let order = order.map(|(it, key)| Message::Hub(HubMessage::Order(key, it.name.clone())));
        let first = first.or(order);
        let ready = is_ready.then(|| send(ChatMessage::Send));
        // A de um canal de voz não tem o #.
        let channel = live.channel.filter(|id| live.state.voice_of(*id).is_none());
        let channel = channel.and_then(|id| live.state.channel(id));
        let hint = channel.map_or_else(
            || self.t.chat.hint.to_owned(),
            |channel| (self.t.chat.hint_in)(&shorten(&channel.name, 24)),
        );
        let view = self.chat(live);
        let submit = first.or_else(|| ready.clone());
        // A última que escrevi aqui.
        let pages = live.channel.and_then(|id| live.state.pages.get(&id));
        let mut mine = pages.into_iter().flat_map(|it| it.all.iter().rev());
        let mine = mine.find(|it| Some(it.author) == self.me && it.post.poll.is_none());
        let can_edit = is_new && version(&live.state.running) >= EDITS;
        let up = mine.filter(|_| can_edit).map(|it| Message::Hub(HubMessage::Rewrite(it.id)));
        let field = view.field(super::chat::FIELD, hint, submit, up);
        let can_speak = live.sending.is_none() && live.channel.is_some();
        let go = if is_new {
            view.go(ready, can_speak)
        } else {
            tool(Icon::Send, Kind::Primary).on_press_maybe(ready).into()
        };
        // Mudando uma mensagem, só o texto muda.
        let start = row![]
            .push(is_new.then(|| view.clip()))
            .push(is_new.then(|| self.poll_button(live)).flatten());
        let line = view.writer(start.spacing(2), field, go);
        let line: Element<'a, Message> = match &chat.recorder {
            Some(recorder) => self.chat(live).recording(recorder),
            None => line,
        };
        let people =
            (!offered.is_empty() || offers_all).then(|| self.people_to_mark(live, &offered));
        let given =
            live.state.key.filter(|_| !given.is_empty()).map(|key| self.orders_to_give(key, given));
        let above = [people, given, rewriting.map(Into::into), files, going.map(Into::into)];
        let content = super::widgets::under(above, line);
        let key = live.state.key;
        let content = content.map(move |message| match key {
            Some(key) => to_other(Other::Hub(key), message),
            None => message,
        });
        let answering = self.answering(live).filter(|_| is_new);
        let desk = self.desk(live).filter(|_| is_new);
        let names: Vec<_> = live.channel.map_or_else(Vec::new, |id| {
            live.state.writers(id).map(|member| member.name.as_str()).collect()
        });
        let content = container(super::widgets::under([desk, answering], content)).padding(12);
        column![super::chat::writing(self.t, &names), content].into()
    }

    /// Algum servidor em que estou é antigo, e mostra a todos que estou aqui.
    pub fn shows_everyone(self) -> bool {
        let mut open = self.hubs.lives.iter().filter(|live| live.state.phase == Phase::Open);
        open.any(|live| version(&live.state.running) < MOODS)
    }

    /// Quem está com o programa aberto, por cargo, e no fim quem não está.
    fn people(self, live: &'a HubLive) -> Element<'a, Message> {
        let t = &self.t.hub;
        let seek = self.hubs.seek_member.as_deref();
        let wanted = seek.map(|seek| flat(seek.trim())).unwrap_or_default();
        let is_seeking = !wanted.is_empty();
        let mut groups = grouped(self.t, &live.state.members, &live.state.grades);
        for (_, all) in &mut groups {
            all.retain(|(_, member)| !is_seeking || flat(&member.name).contains(&wanted));
        }
        groups.retain(|(_, all)| !all.is_empty());
        let has_none = is_seeking && groups.is_empty();
        let groups = groups.into_iter().map(|(name, all)| {
            let part = format!("membros {name}");
            let is_shut = !is_seeking && self.hubs.shut_parts.contains(&part);
            let head = format!("{} · {}", shorten(name, 24), all.len());
            let head = super::sheet::folding(head, is_shut, send(HubMessage::ShutPart(part)));
            let rows = all.into_iter().map(|(index, member)| self.member(index, live, member));
            let rows = container(column(rows).spacing(2)).padding(Padding::ZERO.top(2));
            column![head, fold(is_shut, rows)].into()
        });
        let list = column![].push(self.knocking(live)).push(self.wishes(live));
        let list = list
            .extend(groups)
            .push(has_none.then(|| container(quiet(self.t.friends.nobody)).padding([0, 8])));
        let press = if seek.is_some() { None } else { Some(String::new()) };
        let lens = tool(if seek.is_some() { Icon::Close } else { Icon::Search }, Kind::Quiet);
        let lens = lens.on_press(send(HubMessage::SeekMember(press)));
        let name = text(t.members).size(15).font(fonts::BOLD).width(Fill);
        let head = row![name, hint::hint(lens, t.find_member, hint::Side::Below)];
        let head = container(head.align_y(Center)).padding(Padding::from([0, 12]).left(18));
        let field = seek.map(|seek| {
            let field = input(t.find_member, seek, |text| send(HubMessage::SeekMember(Some(text))));
            let field = super::sheet::within(Icon::Search, field.id(SEEK_MEMBER).size(13), None);
            container(field).padding(Padding::new(12.0).bottom(0))
        });
        let list = scroll(container(list.spacing(12)).padding([12, 8]));
        container(column![head.center_y(54), line()].push(field).push(list))
            .width(PEOPLE)
            .height(Fill)
            .clip(true)
            .style(theme::block)
            .into()
    }

    fn member(self, index: usize, live: &'a HubLive, member: &'a Member) -> Element<'a, Message> {
        let t = &self.t.hub;
        let role = match member.role {
            Role::Owner => Some(t.owner),
            Role::Admin => Some(t.admin),
            Role::Member => None,
        };
        let name = text(shorten(&member.name, 22)).size(13).font(fonts::SEMIBOLD);
        // Eu me vejo como escolhi aparecer, mesmo invisível para os outros.
        let is_me = Some(member.key) == self.me;
        let mood = if is_me { Some(self.home.mood) } else { Some(member.mood) };
        let mood = mood.filter(|_| member.online || is_me);
        let name = if mood.is_some() {
            super::more::colored(name, Some(member))
        } else {
            name.style(theme::tinted(|c| c.secondary))
        };
        let grades: Vec<_> = grades_of(live, member)
            .map(|grade| {
                let name = text(shorten(&grade.name, 20)).size(12).font(fonts::SEMIBOLD);
                name.style(theme::grade(grade.color)).into()
            })
            .collect();
        let grades = (!grades.is_empty()).then(|| row(grades).spacing(8).wrap());
        // Quem está online tem só a bolinha verde: o resto se lê.
        let away = mood.filter(|mood| *mood != Mood::Online);
        let away = away.map(|mood| super::friends::mood_line(self.t, Some(mood), ""));
        let dash = (role.is_some() && away.is_some()).then(|| caption("·"));
        let status = (role.is_some() || away.is_some())
            .then(|| row![].push(role.map(caption)).push(dash).push(away).spacing(4));
        // A frase fica para o perfil: aqui, cada um ocupa no máximo o nome, o status e os cargos.
        let words = column![name].push(status).push(grades).spacing(1);
        let dot = super::widgets::mood_mark(mood, member.on_phone && !is_me, 12.0);
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        let face = self.face(index, member.key, &member.name, FACE);
        let face = container(iced::widget::stack![face, dot]).width(FACE).height(FACE);
        let is_hushed = member.hushed.contains(&Member::EVERYWHERE);
        let hushed = is_hushed.then(|| super::icons::icon(Icon::MicOff, 14.0, |c| c.hushed));
        let line = row![face, words.width(Fill)].push(self.doing(member)).push(hushed);
        let line = line.push(bot_tag(self.t, member.bot));
        let line = button(line.spacing(10).align_y(Center))
            .kind(self.seat_kind(member.key))
            .padding([5, 8])
            .width(Fill)
            .on_press(keep(member.key));
        let line = peek(line, Whom::Key(member.key));
        match self.hubs.lives.iter().position(|it| std::ptr::eq(it, live)) {
            Some(place) => menu::spot(line, Target::Member(place, member.key)),
            None => line,
        }
    }

    /// Os ícones do que esta pessoa ouve e joga, com os nomes ao parar o mouse. O jogo fica na ponta, e a
    /// música toma o lugar dele quando não há um. Só se sabe de mim e dos meus amigos.
    fn doing(self, member: &Member) -> Option<Element<'a, Message>> {
        use super::friends::{game_mark, played, player_mark};
        use super::shell::heard;
        let is_me = Some(member.key) == self.me;
        let live = self.home.friends.circle.lives.get(&member.key).filter(|_| !is_me);
        let playing =
            if is_me { self.home.playing } else { live.and_then(crate::friends::Live::playing) };
        let tune = if is_me {
            self.home.tune.filter(|it| !it.1).map(|it| it.0)
        } else {
            live.and_then(crate::friends::Live::listening)
        };
        let named = |mark, words| super::hint::hint(mark, words, super::hint::Side::Above);
        let game = playing.map(|playing| {
            let icon = self.portraits.icon((!is_me).then_some(member.key));
            let mark = game_mark(icon, 20.0, |c| c.success);
            named(mark, format!("{} · {}", playing.name, played(playing)))
        });
        let tune = tune.map(|tune| named(player_mark(tune.player, 18.0), heard(tune)));
        (game.is_some() || tune.is_some())
            .then(|| row![].push(tune).push(game).spacing(8).align_y(Center).into())
    }

    /// Quem espera para entrar. Só aparece para quem pode aceitar.
    fn knocking(self, live: &'a HubLive) -> Option<Element<'a, Message>> {
        if live.state.waiting.is_empty() {
            return None;
        }
        let f = &self.t.friends;
        let rows = live.state.waiting.iter().map(|member| {
            let answer = |yes| send(HubMessage::Admit(member.key, yes));
            let name = text(shorten(&member.name, 24)).size(13).font(fonts::BOLD);
            let words = column![name, caption(shown_id(member.key))].spacing(2);
            let buttons = row![
                small(f.refuse, Kind::Secondary, 0.0).width(Fill).on_press(answer(false)),
                small(f.accept, Kind::Primary, 0.0).width(Fill).on_press(answer(true)),
            ]
            .spacing(8);
            let content = column![words, buttons].spacing(8);
            container(content).padding(10).width(Fill).style(theme::panel).into()
        });
        let head = super::sheet::counted(self.t.hub.knocking, live.state.waiting.len());
        let head = container(head).padding([0, 8]);
        Some(column![head].extend(rows).spacing(8).into())
    }
}
