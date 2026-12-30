//! Tela inicial: à esquerda, os servidores e quem está em cada canal de voz. No centro, entrar ou
//! criar, o que está acontecendo agora e as salas. À direita, os amigos.

use std::collections::HashSet;

use iced::widget::image::Handle;
use iced::widget::{column, container, responsive, row, space, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_hub::{Channel, Member, Phase, VoiceChannel};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{Mood, PublicKey};
use nekoyobu_session::MuteState;
use nekoyobu_storage::{Bond, KnownPerson, SavedRoom, SavedServer};

use super::button::{Button, button, mark};
use super::call::hinted;
use super::friends::{self, FriendsMessage, FriendsView, PANEL};
use super::glow::{Place, glow};
use super::hubs::{HubView, status, tool};
use super::icons::{self, Icon};
use super::menu::{self, Item, Target};
use super::motion::enter;
use super::order::Order;
use super::shell::{GAP, Mini, Shell, clock, line, voice_tools};
use super::theme::{self, Kind, Voice};
use super::veil::{blurred, reveal};
use super::widgets::{action, avatar, caption, card, faces, footer, input, shorten, title};
use super::{dialog, fonts, hint, widgets};
use crate::app::{CallPlace, HubDialog, HubLive, HubMessage, HubPage, Hubs, Message, my_menu};
use crate::chat::Author;
use crate::portraits::Portraits;

/// Abaixo desta largura, a lista da esquerda vira uma faixa só de ícones.
pub const ROOMY: f32 = 1080.0;
const CENTER: f32 = 1400.0;
/// Salas lado a lado, e o convite e o botão em uma linha, a partir desta largura do centro.
const PAIR: f32 = 560.0;
/// Entre uma parte da tela e outra.
const APART: f32 = 18.0;
/// De cada pessoa em um lugar com gente, e quantas cabem.
const FACE: f32 = 28.0;
const MOST_FACES: usize = 5;
/// Largura da imagem parada do que alguém transmite.
const GLIMPSE: f32 = 128.0;
/// Altura de uma conversa recente.
const TALK: f32 = 66.0;
/// Sem isto no centro, a lista de amigos dá lugar.
const NARROWEST: f32 = 400.0;
/// De cada servidor na faixa, e na lista.
const LARGE: f32 = 40.0;
const SMALL: f32 = 35.0;
/// De cada linha da lista.
const LINE: f32 = 54.0;
/// A altura da arte no alto, que acompanha a largura do centro.
const ART: [f32; 2] = [130.0, 162.0];

/// Há quanto tempo foi isto, em horas ou em dias. `now` e `at` em segundos desde 1970.
pub fn ago(t: &Texts, now: u64, at: u64) -> String {
    let hours = now.saturating_sub(at) / 3600;
    match (hours, hours / 24) {
        (0, _) => t.home.just_now.to_owned(),
        (hours, 0) => (t.home.hours_ago)(&hours.to_string()),
        (_, 1) => t.home.day_ago.to_owned(),
        (_, days) => (t.home.days_ago)(&days.to_string()),
    }
}

/// Este servidor da coluna, antes deste outro ou no fim.
const fn shuffle(from: usize, before: Option<usize>) -> Message {
    Message::Hub(HubMessage::Shuffle(from, before))
}

#[derive(Clone, Copy)]
pub struct Home<'a> {
    pub t: &'a Texts,
    pub dark: bool,
    pub nickname: &'a str,
    pub portraits: &'a Portraits,
    pub invite: &'a str,
    pub bad_invite: bool,
    /// Quando algo foi colado no campo.
    pub pasted: Option<std::time::Instant>,
    pub rooms: &'a [SavedRoom],
    /// Segundos desde 1970.
    pub now: u64,
    /// Sala que a pessoa talvez queira esquecer.
    pub forgetting: Option<usize>,
    /// Sala com o nome sendo trocado, e o que já foi escrito.
    pub renaming: Option<(usize, &'a str)>,
    /// Quem eu sou: só dou nome às salas que criei.
    pub me: Option<PublicKey>,
    /// Salas com gente agora, pela chave.
    pub open: &'a HashSet<String>,
    /// A sala em que estou, pela chave.
    pub here: Option<&'a str>,
    pub friends: FriendsView<'a>,
    /// A lista de amigos por cima de uma conversa acabou de fechar.
    pub friends_leave: bool,
    /// Como apareço, e se falo e ouço. Fora de uma chamada, vale para a próxima.
    pub mood: Mood,
    /// A frase do meu perfil. Vazia, não há.
    pub phrase: &'a str,
    pub mute: MuteState,
    /// O volume dos sons que o grupo toca, de 0 a 100.
    pub group_volume: u8,
    /// E da música dos bots.
    /// O volume da música dos bots, e se está muda para mim.
    pub music_volume: (u8, bool),
    /// O que toca no canal de voz em que estou.
    pub music: Option<&'a nekoyobu_hub::Music>,
    /// O jogo aberto agora.
    pub game: Option<&'a nekoyobu_video::Game>,
    /// O que os amigos sabem que jogo.
    pub playing: Option<&'a nekoyobu_network::Playing>,
    /// O que toca neste computador.
    pub tune: Option<&'a nekoyobu_network::Listening>,
    /// Nos canais de voz, só quem é amigo aparece.
    pub only_friends: bool,
    /// As conversas recentes ficam desfocadas até o mouse chegar.
    pub blurs: bool,
    /// Na chamada, só os ícones dos servidores, sem os canais.
    pub hides_channels: bool,
    pub servers: &'a [SavedServer],
    pub hubs: &'a Hubs,
    /// A chamada em andamento.
    pub mini: Option<Mini<'a>>,
    /// Quem já esteve comigo, com o volume de cada um.
    pub known: &'a [KnownPerson],
    /// Quantos estão com o programa aberto, se já se sabe.
    pub online: Option<u32>,
    /// De quem é o cartão que um clique deixou aberto.
    pub peeked: Option<PublicKey>,
}

/// Conversas à mostra.
const MOST_TALKS: usize = 6;

/// Uma conversa, com o que há de mais novo primeiro.
struct Talking<'a> {
    face: Element<'a, Message>,
    name: String,
    unread: usize,
    at: u64,
    /// O que se escreveu por último.
    last: Option<Spoken<'a>>,
    open: Message,
}

struct Spoken<'a> {
    who: &'a str,
    what: String,
    /// Segundos desde 1970.
    at: u64,
}

/// O texto em uma linha só ou, sem ele, os nomes dos arquivos.
fn spoken<'a>(text: &str, files: impl Iterator<Item = &'a str>) -> String {
    let words = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if words.is_empty() { files.collect::<Vec<_>>().join(", ") } else { words }
}

const fn go(page: Option<HubPage>) -> Message {
    Message::Hub(HubMessage::Go(page))
}

const fn open(dialog: HubDialog) -> Message {
    Message::Hub(HubMessage::Open(Some(dialog)))
}

fn live_dot<'a>() -> Element<'a, Message> {
    container(space()).width(10).height(10).style(theme::dot(Some(Mood::Online))).into()
}

/// Os nomes que cabem, e quantos faltam.
fn names<'a>(all: impl Iterator<Item = &'a str>) -> String {
    const SHOWN: usize = 4;
    let all: Vec<_> = all.collect();
    let shown: Vec<_> = all.iter().take(SHOWN).map(|name| shorten(name, 16)).collect();
    let more = all.len().saturating_sub(SHOWN);
    let more = if more > 0 { format!(" +{more}") } else { String::new() };
    format!("{}{more}", shown.join(", "))
}

impl<'a> Home<'a> {
    pub fn view(self) -> Element<'a, Message> {
        let is_start = self.friends.large().is_none();
        let shell = Shell { home: self, server: None, roomy: ROOMY, is_start };
        let body = responsive(move |size| {
            let center = shell.center(size);
            let has_friends = center - PANEL - GAP >= NARROWEST;
            let talk = (!is_start).then(|| self.friends.middle()).flatten();
            let middle = talk.unwrap_or_else(|| {
                let middle = if has_friends { center - PANEL - GAP } else { center };
                enter(1_u64, widgets::scroll(self.center(middle)))
            });
            let friends = has_friends.then(|| self.friends.beside());
            shell.around(size, self.counter(), row![middle].push(friends).spacing(GAP))
        });
        body.into()
    }

    /// Quantos estão com o programa aberto agora. Só o número.
    fn counter(self) -> Element<'a, Message> {
        let Some(count) = self.online else { return space().into() };
        let dot = container(space()).width(10).height(10).style(theme::dot(Some(Mood::Online)));
        let words = widgets::caption((self.t.hub.online)(&count.to_string()));
        let words = words.wrapping(text::Wrapping::None);
        let counter = row![dot, widgets::level(words)].spacing(7).align_y(Center);
        counter.into()
    }

    /// As páginas de servidor, com o que esta tela já sabe.
    pub fn hub(self) -> HubView<'a> {
        let Self { t, hubs, servers, me, portraits, .. } = self;
        HubView { t, hubs, servers, me, portraits, home: self }
    }

    // ---------- à esquerda

    fn server_face(self, index: usize, saved: &SavedServer, size: f32) -> Element<'a, Message> {
        let key = self.hubs.lives.get(index).and_then(|live| live.state.key);
        let photo = key.and_then(|key| self.portraits.of_member(key));
        avatar(&saved.name, index + 1, size, Voice::Quiet, photo)
    }

    /// Sem endereço ainda não há o que abrir.
    fn page_of(index: usize, saved: &SavedServer) -> HubPage {
        if saved.address.is_empty() { HubPage::Manage(index) } else { HubPage::Talk(index) }
    }

    pub fn unread(self, index: usize, saved: &SavedServer) -> usize {
        let who = (self.me, &self.friends.circle.quiet);
        self.hubs.lives.get(index).map_or(0, |live| live.unread(saved, who))
    }

    /// O canal de voz em que estou.
    pub fn voice_place(self) -> Option<(usize, i64)> {
        self.mini?.place
    }

    /// A conversa escrita do canal de voz em que estou: o servidor, o canal, e quanto há por ler.
    pub fn voice_talk(self) -> Option<(usize, &'a Channel, usize)> {
        let (index, voice) = self.mini?.place?;
        let live = self.hubs.lives.get(index)?;
        let voice = live.state.voices.iter().find(|it| it.id == voice)?;
        let talk = voice.talk.as_ref()?;
        let who = (self.me, &self.friends.circle.quiet);
        Some((index, talk, live.unread_in(self.servers.get(index)?, talk, who)))
    }

    /// Quem está neste canal de voz, com o lugar de cada um entre os membros.
    pub fn talking(live: &'a HubLive, voice: &'a VoiceChannel) -> Vec<(usize, &'a Member)> {
        let members = live.state.members.iter().enumerate();
        members.filter(|(_, member)| voice.people.contains(&member.key)).collect()
    }

    /// Os canais de voz com gente, e quem está neles. Quem escolheu só ver os que têm amigos vê neles
    /// também as outras pessoas.
    fn busy(
        self,
        live: &'a HubLive,
    ) -> impl Iterator<Item = (&'a VoiceChannel, Vec<(usize, &'a Member)>)> {
        let counts =
            move |key| !self.only_friends || Some(key) == self.me || self.friends.knows(key);
        live.state.voices.iter().filter_map(move |voice| {
            let people = Self::talking(live, voice);
            people.iter().any(|(_, member)| counts(member.key)).then_some((voice, people))
        })
    }

    /// Os servidores, e quem está conversando em cada um.
    pub fn list(self) -> Element<'a, Message> {
        let label = super::sheet::group(self.t.hub.title);
        let head = row![label, space::horizontal(), self.add(theme::CONTROL_SMALL)];
        let head = container(head.align_y(Center)).padding([0, 8]);
        let mut rows = vec![head.into()];
        if self.servers.is_empty() {
            let choices =
                [(self.t.hub.join, HubDialog::Enter), (self.t.hub.create, HubDialog::Create)];
            let choices = choices.map(|(label, page)| {
                let choice = widgets::small(label, Kind::Secondary, 0.0).width(Fill);
                choice.on_press(open(page)).into()
            });
            rows.push(container(column(choices).spacing(8)).padding(8).into());
        }
        let all = self.servers.iter().enumerate().map(|(index, saved)| {
            let live = self.hubs.lives.get(index).filter(|live| live.state.phase == Phase::Open);
            let voices = live.into_iter().flat_map(|live| {
                let hub = self.hub();
                // Recolhido, some só a lista de quem está nele.
                self.busy(live).map(move |(voice, people)| hub.voice(index, voice, people, false))
            });
            let voices: Vec<_> = voices.collect();
            let voices = (!voices.is_empty())
                .then(|| container(column(voices)).padding(Padding::ZERO.left(26)));
            column![self.server(index, saved)].push(voices).spacing(4).into()
        });
        rows.push(Order::new(all.collect(), shuffle).loose(LINE).into());
        widgets::scroll(container(column(rows).spacing(4)).padding(12))
    }

    /// Embaixo de tudo, do começo ao fim da coluna.
    pub fn me(self) -> Element<'a, Message> {
        // Com a chamada na tela, os controles já estão embaixo dela.
        let has_dock = self.mini.is_some_and(|mini| mini.is_large);
        self.my_card(!has_dock, self.gear())
    }

    /// O mesmo, nas Preferências. A engrenagem volta.
    pub fn me_in_settings(self, has_voice: bool) -> Element<'a, Message> {
        let gear = tool(Icon::Gear, Kind::Selected).on_press(Message::CloseSettings);
        self.my_card(has_voice, hinted(gear, self.t.settings.back))
    }

    fn my_card(self, has_voice: bool, gear: Element<'a, Message>) -> Element<'a, Message> {
        let status = if self.phrase.is_empty() {
            friends::mood_line(self.t, Some(self.mood), "")
        } else {
            friends::phrase_line(self.phrase, 20)
        };
        let words = container(column![self.my_name(), status].spacing(1)).width(Fill).clip(true);
        let who = row![self.my_face(36.0), words].spacing(10).align_y(Center);
        let who = button(container(who).center_y(Fill))
            .kind(Kind::Quiet)
            .padding([0, 6])
            .width(Fill)
            .height(theme::CONTROL_LARGE)
            .on_press(my_menu());
        let who = menu::opener(who, Target::Me);
        let voice = voice_tools(self.t, self.mute).map(|(tool, label)| hinted(tool, label));
        let voice = has_voice.then(|| row(voice).spacing(2));
        let tools = row![].push(voice).push(gear).spacing(2);
        let me = row![who, tools].spacing(4).align_y(Center).padding(9);
        container(me).width(Fill).style(theme::block).into()
    }

    /// Só a foto, onde não há lugar para o nome.
    pub fn my_tile(self) -> Element<'a, Message> {
        let me = button(iced::widget::center(self.my_face(LARGE)))
            .kind(Kind::Quiet)
            .padding(0)
            .width(LARGE + 8.0)
            .height(LARGE + 8.0)
            .on_press(my_menu());
        menu::opener(me, Target::Me)
    }

    fn add(self, size: f32) -> Element<'a, Message> {
        let add =
            button(iced::widget::center(mark(Icon::Add, 17.0)))
                .kind(Kind::Quiet)
                .padding(0)
                .width(size)
                .height(size)
                .on_press_maybe((self.servers.len() < SavedServer::MOST).then_some(Message::Menu(
                    Some(menu::Menu { target: Target::Servers, at: None }),
                )));
        let add = hinted(add, self.t.hub.add);
        if self.servers.len() < SavedServer::MOST {
            menu::opener(add, Target::Servers)
        } else {
            add
        }
    }

    /// Entrar em um que já existe, ou criar o meu.
    pub fn server_options(self) -> (String, Vec<Item<'a>>) {
        let t = &self.t.hub;
        let items = vec![
            Item::Action(t.join, open(HubDialog::Enter)),
            Item::Action(t.create, open(HubDialog::Create)),
        ];
        (t.title.to_owned(), items)
    }

    pub fn gear(self) -> Element<'a, Message> {
        let gear = tool(Icon::Gear, Kind::Quiet).on_press(Message::OpenSettings);
        hinted(gear, self.t.home.settings)
    }

    fn my_face(self, size: f32) -> Element<'a, Message> {
        let face = avatar(self.nickname, 0, size, Voice::Quiet, self.portraits.of(None));
        let dot = container(space()).width(12).height(12).style(theme::dot(Some(self.mood)));
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        container(iced::widget::stack![face, dot]).width(size).height(size).into()
    }

    fn my_name(self) -> Element<'a, Message> {
        let name = if self.has_name() { self.nickname } else { self.t.settings.no_name };
        text(shorten(name, 16)).size(14).font(fonts::BOLD).wrapping(text::Wrapping::None).into()
    }

    /// Uma linha da lista: imagem ou ícone, nome e detalhe.
    fn line(
        face: Element<'a, Message>,
        name: String,
        detail: Element<'a, Message>,
        end: Option<Element<'a, Message>>,
    ) -> Button<'a, Message> {
        let name = text(name).size(14).font(fonts::BOLD).wrapping(text::Wrapping::None);
        let words = container(column![name, detail].spacing(1)).width(Fill).clip(true);
        let line = row![face, words].push(end).spacing(10).align_y(Center);
        button(container(line).center_y(Fill))
            .kind(Kind::Quiet)
            .padding([0, 8])
            .width(Fill)
            .height(LINE)
    }

    fn server(self, index: usize, saved: &'a SavedServer) -> Element<'a, Message> {
        let live = self.hubs.lives.get(index);
        let detail = match status(self.t, saved, live) {
            Some((words, color)) => caption(shorten(words, 26)).style(theme::tinted(color)),
            None => {
                let members = live.map_or(0, |live| live.state.online());
                caption((self.t.hub.online)(&members.to_string()))
            }
        };
        let detail = detail.wrapping(text::Wrapping::None).into();
        let unread = widgets::count(self.unread(index, saved));
        let quiet = || icons::icon(Icon::BellOff, 14.0, |c| c.secondary).into();
        let end = unread.or_else(|| saved.is_all_quiet().then(quiet));
        let face = self.server_face(index, saved, SMALL);
        let line = Self::line(face, shorten(&saved.name, 20), detail, end)
            .on_press(go(Some(Self::page_of(index, saved))));
        menu::spot(glow(line, self.server_light(index)), Target::Server(index))
    }

    /// Um aviso acabou de vir deste servidor.
    fn server_light(self, index: usize) -> Option<super::glow::Light> {
        let key = self.hubs.lives.get(index)?.state.key?;
        self.friends.circle.lights.of(Place::Hub(key, None))
    }

    fn room(self, index: usize, room: &'a SavedRoom) -> Element<'a, Message> {
        let (icon, color): (_, theme::Pick) =
            if room.favorite { (Icon::Star, |c| c.accent) } else { (Icon::Clock, |c| c.secondary) };
        // Com PIN, um cadeado no lugar do relógio.
        let icon = if room.pin.is_some() { Icon::Lock } else { icon };
        let icon = container(icons::icon(icon, 15.0, color)).center(SMALL);
        let is_open = self.open.contains(&room.key);
        let detail = if is_open || room.people.is_empty() {
            self.ago(room)
        } else {
            format!("{} · {}", self.ago(room), names(room.people.iter().map(String::as_str)))
        };
        let detail = caption(shorten(&detail, 24)).wrapping(text::Wrapping::None);
        let line =
            Self::line(icon.into(), shorten(&room.name, 23), detail.into(), is_open.then(live_dot));
        let line = line.on_press(Message::Reopen(index));
        let target = Target::Room(index);
        let more = tool(Icon::More, Kind::Quiet)
            .on_press(Message::Menu(Some(menu::Menu { target, at: None })));
        let more = menu::opener(hinted(more, self.t.home.more), target);
        let room = container(row![line, more].spacing(4).align_y(Center));
        menu::spot(room.padding(6).style(theme::panel), target)
    }

    /// Só os ícones: na janela estreita, e ao lado dos canais.
    /// O nome de um servidor e, embaixo, quem está na voz dele agora.
    fn about(self, index: usize, saved: &SavedServer) -> Element<'a, Message> {
        const FACE: f32 = 24.0;
        const STEP: f32 = 18.0;
        const MOST: usize = 5;
        let name = text(shorten(&saved.name, 28)).size(13).font(fonts::SEMIBOLD);
        let live = self.hubs.lives.get(index).filter(|live| live.state.phase == Phase::Open);
        let members = live.map_or(&[][..], |live| &live.state.members);
        let talking = live.into_iter().flat_map(|live| &live.state.voices);
        let talking: Vec<_> = talking
            .flat_map(|voice| &voice.people)
            .filter_map(|key| members.iter().enumerate().find(|(_, member)| member.key == *key))
            .collect();
        if talking.is_empty() {
            return name.into();
        }
        let count = talking.len();
        let shown = if count > MOST { MOST - 1 } else { count };
        // Umas por cima das outras, com um contorno do fundo entre elas.
        let faces = (0_u16..).zip(talking.into_iter().take(shown)).map(|(at, (index, member))| {
            let photo = self.portraits.of_member(member.key);
            let face = avatar(&member.name, index + 1, FACE, Voice::Quiet, photo);
            let face = container(face).padding(2).style(|theme| container::Style {
                border: iced::border::rounded(theme::RADIUS + 2.0),
                ..container::background(theme::colors(theme).surface)
            });
            container(face).padding(Padding::ZERO.left(f32::from(at) * STEP)).into()
        });
        // A pilha tem o tamanho da primeira: um vão com o de todas vem antes.
        #[allow(clippy::cast_precision_loss)] // Cinco, no máximo.
        let wide = FACE + 4.0 + (shown - 1) as f32 * STEP;
        let faces = std::iter::once(space().width(wide).height(FACE + 4.0).into()).chain(faces);
        let faces = iced::widget::stack(faces);
        let more = (count > shown).then(|| text(format!("+{}", count - shown)).size(12));
        let sound = super::icons::icon(Icon::Sound, 16.0, |c| c.success);
        let line = row![sound, faces].push(more).spacing(6).align_y(Center);
        column![name, line].spacing(6).into()
    }

    pub fn rail(self, shown: Option<usize>) -> Element<'a, Message> {
        let center = |content: Element<'a, Message>| container(content).center_x(Fill);
        let tile = |face: Element<'a, Message>, is_shown, about, press: Option<Message>| {
            let tile = button(iced::widget::center(face))
                .kind(if is_shown { Kind::Selected } else { Kind::Quiet })
                .padding(0)
                .width(LARGE + 8.0)
                .height(LARGE + 8.0)
                .on_press_maybe(press);
            hint::rich(tile, about, hint::Side::Beside)
        };
        let all = self.servers.iter().enumerate().map(|(index, saved)| {
            let face = self.server_face(index, saved, LARGE);
            let press = Some(go(Some(Self::page_of(index, saved))));
            let view = tile(face, shown == Some(index), self.about(index, saved), press);
            let view = glow(view, self.server_light(index));
            let badge = widgets::count(self.unread(index, saved))
                .map(|badge| container(badge).align_right(LARGE + 8.0).align_bottom(LARGE + 8.0));
            let view = iced::widget::stack![view].push(badge);
            menu::spot(view, Target::Server(index))
        });
        let all = Order::new(all.collect(), shuffle).loose(LARGE + 8.0).gap(6.0);
        let all =
            (!self.servers.is_empty()).then(|| center(container(all).width(LARGE + 8.0).into()));
        let rows = column![].push(all).push(center(self.add(LARGE))).spacing(6);
        widgets::scroll(container(rows).padding([9, 0]))
    }

    // ---------- no centro

    fn center(self, width: f32) -> Element<'a, Message> {
        let content = column![]
            .push((!self.has_name()).then(|| self.nameless()))
            .push(self.start(width))
            .push(self.happening(width >= PAIR))
            .extend(self.saved(if width >= PAIR { 2 } else { 1 }))
            .push(self.recent_talks())
            .spacing(APART)
            .max_width(CENTER);
        container(content).center_x(Fill).padding(Padding::ZERO.bottom(APART)).into()
    }

    /// Uma parte da tela: o nome dela solto em cima, e o que há embaixo.
    fn part(
        name: &'a str,
        before: Option<Element<'a, Message>>,
        end: Option<Element<'a, Message>>,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let name = text(name).size(17).font(fonts::BOLD);
        let head = row![].push(before).push(name).push(space::horizontal()).push(end);
        let head = head.spacing(10).align_y(Center).height(theme::CONTROL_SMALL);
        column![container(head).padding([0, 4]), content.into()].spacing(8).into()
    }

    /// As salas fixadas e as recentes.
    fn saved(self, columns: usize) -> impl Iterator<Item = Element<'a, Message>> {
        let groups = [(true, self.t.home.fixed), (false, self.t.home.recent)];
        groups.into_iter().filter_map(move |(favorite, label)| {
            let some = self.rooms.iter().enumerate().filter(|(_, room)| room.favorite == favorite);
            let some: Vec<_> = some.map(|(index, room)| self.room(index, room)).collect();
            let grid = iced::widget::grid(some)
                .columns(columns)
                .spacing(8)
                .height(iced::widget::grid::Sizing::EvenlyDistribute(iced::Shrink));
            let is_empty = self.rooms.iter().all(|room| room.favorite != favorite);
            (!is_empty).then(|| Self::part(label, None, None, grid))
        })
    }

    fn configure(self) -> Element<'a, Message> {
        let configure = action(self.t.settings.configure, Kind::Primary, theme::LARGE);
        configure.on_press(Message::OpenProfile).into()
    }

    fn nameless(self) -> Element<'a, Message> {
        let words = widgets::quiet(self.t.home.nickname_hint).width(Fill);
        card(row![words, self.configure()].spacing(16).align_y(Center)).width(Fill).into()
    }

    /// Criar uma sala, ou entrar em uma com o convite dela.
    fn start(self, width: f32) -> Element<'a, Message> {
        let t = &self.t.home;
        let room = width.min(CENTER) - 2.0;
        let art = (room * 0.2).clamp(ART[0], ART[1]);
        let size = (theme::MEDIUM, theme::CONTROL);
        let create = widgets::with_icon(Icon::Add, t.create, (14.0, 8.0), Kind::Primary, size);
        let create = create.on_press(Message::PrepareRoom);
        let words = column![text(t.join_title).size(22).font(fonts::BOLD), create].spacing(14);
        let words = container(words).width(Fill).center_y(art).padding([0, 22]);
        // Sem lugar ao lado, a arte passa por trás do texto, e escurece ali.
        let is_tight = room < 560.0;
        let words = if is_tight { words.style(theme::dusk) } else { words };
        let above = iced::widget::stack![super::sheet::landscape(art, room), words];
        let above = container(above).width(Fill).style(theme::night);

        let press = self.has_invite().then_some(Message::PrepareJoin);
        let field = input(t.invite_hint, self.invite, Message::Invite);
        let field = field.on_submit_maybe(press.clone());
        let paste = (Icon::Paste, self.pasted);
        let paste =
            super::done::done_as(Kind::Quiet, paste, t.paste, theme::CONTROL_SMALL, Message::Paste);
        let field = super::sheet::within(Icon::Link, field, Some(paste));
        let label = text(t.join).size(14).font(fonts::SEMIBOLD);
        let label = row![widgets::level(label), mark(Icon::Onward, 16.0)].spacing(9);
        let join = button(iced::widget::center(label.align_y(Center)))
            .kind(Kind::Secondary)
            .padding(0)
            .width(theme::SMALL)
            .height(theme::CONTROL)
            .on_press_maybe(press);
        let invite = row![field, join].spacing(12).align_y(Center);
        let warning = self.bad_invite.then(|| {
            text(t.bad_invite).size(12).font(fonts::MEDIUM).style(theme::tinted(|c| c.danger))
        });
        let calm = (!self.has_places()).then(|| {
            let mark = icons::icon(Icon::Pulse, 16.0, |c| c.secondary);
            let words = row![mark, caption(t.quiet).size(13)].spacing(9).align_y(Center);
            column![line(), words].spacing(14)
        });
        let below = column![invite].push(warning).push(calm).spacing(14);
        let all = column![above, container(below).padding(Padding::new(20.0).top(18).bottom(16))];
        container(all).padding(1).width(Fill).style(theme::sheet).into()
    }

    /// Há gente conversando em algum lugar que conheço.
    fn has_places(self) -> bool {
        let here = self.mini.and_then(|mini| mini.place);
        let is_elsewhere = |room: &SavedRoom| {
            self.open.contains(&room.key) && self.here != Some(room.key.as_str())
        };
        self.mini.is_some()
            || self.rooms.iter().any(is_elsewhere)
            || self.lives().any(|(index, _, live)| {
                self.busy(live).any(|(voice, _)| here != Some((index, voice.id)))
            })
    }

    /// Esquecer uma sala ou trocar o nome dela, no meio da tela.
    pub fn question(self, frost: Option<&Handle>) -> Option<Element<'a, Message>> {
        let (card, close) = match (self.forgetting, self.renaming) {
            (Some(index), _) => (self.forget(index)?, Message::AskForget(None)),
            (_, Some((index, name))) => (self.rename(index, name), Message::AskRename(None)),
            _ => return None,
        };
        Some(dialog::over(frost, container(card).width(440), Some(close)))
    }

    fn rename(self, index: usize, name: &'a str) -> Element<'a, Message> {
        let t = &self.t.home;
        let ready = (!name.trim().is_empty()).then_some(Message::RenameSaved);
        let old = self.rooms.get(index).map_or("", |room| &room.name);
        let field = input(t.rename, name, Message::SavedName).on_submit_maybe(ready.clone());
        let buttons = footer(
            action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM)
                .on_press(Message::AskRename(None)),
            action(self.t.hub.save, Kind::Primary, theme::MEDIUM).on_press_maybe(ready),
        );
        card(column![title(old), field, buttons].spacing(14)).width(Fill).into()
    }

    fn forget(self, index: usize) -> Option<Element<'a, Message>> {
        let t = &self.t.home;
        let room = self.rooms.get(index)?;
        let buttons = footer(
            action(self.t.actions.cancel, Kind::Secondary, theme::MEDIUM)
                .on_press(Message::AskForget(None)),
            action(t.forget, Kind::Danger, theme::MEDIUM).on_press(Message::Forget(index)),
        );
        let words = widgets::quiet(t.forget_text);
        Some(card(column![title(&room.name), words, buttons].spacing(14)).width(Fill).into())
    }

    /// Os servidores ligados, com o lugar de cada um na lista.
    fn lives(self) -> impl Iterator<Item = (usize, &'a SavedServer, &'a HubLive)> {
        let all = self.servers.iter().zip(&self.hubs.lives).enumerate();
        all.map(|(index, (saved, live))| (index, saved, live))
            .filter(|(_, _, live)| live.state.phase == Phase::Open)
    }

    /// A chamada em que estou, e quem está comigo.
    fn my_call(self, is_wide: bool) -> Option<Element<'a, Message>> {
        let mini = self.mini?;
        let place = mini.place.and_then(|(index, _)| Some((index, self.servers.get(index)?)));
        let room = if mini.room.is_empty() { self.t.room.entering } else { mini.room };
        // O mesmo contorno dos outros: mudo, sem ouvir ou falando.
        let mine = super::stage::Status::mine(self.mute).voice(mini.am_speaking);
        let others = mini.others.iter().enumerate().map(|(index, person)| {
            let voice = super::stage::voice_of(person, mini.heard);
            (person.name.as_str(), index + 1, self.portraits.of(Some(person.id)), voice)
        });
        let me = (self.t.room.you, 0, self.portraits.of(None), mine);
        let people = std::iter::once(me).chain(others).collect();
        let time = clock(mini.lasted);
        let (face, name, detail) = if let Some((index, saved)) = place {
            let detail = format!("{} · {time}", shorten(room, 20));
            (self.server_face(index, saved, LARGE), saved.name.as_str(), detail)
        } else {
            let icon = icons::icon(Icon::Sound, 18.0, |c| c.success);
            (container(icon).center(LARGE).into(), room, time)
        };
        let press = (self.t.hub.show_call, Message::PlaceCall(CallPlace::Large));
        let glimpse = mini.place.and_then(|(index, voice)| {
            let live = self.hubs.lives.get(index)?;
            self.glimpse(live, live.state.voices.iter().find(|it| it.id == voice)?)
        });
        Some(self.now((face, name, detail), people, press, glimpse.filter(|_| is_wide), is_wide))
    }

    /// O que se transmite neste canal de voz, em uma imagem parada.
    fn glimpse(self, live: &HubLive, voice: &VoiceChannel) -> Option<&'a Handle> {
        let server = live.state.key?;
        voice.people.iter().find_map(|who| self.hubs.glimpses.of(server, *who))
    }

    /// Onde há gente conversando: a minha chamada primeiro, e depois canais de voz e salas.
    fn happening(self, is_wide: bool) -> Option<Element<'a, Message>> {
        let join = self.t.home.join;
        let mut places: Vec<Element<'a, Message>> = self.my_call(is_wide).into_iter().collect();
        for (index, saved, live) in self.lives() {
            // Onde já estou está em cima.
            let here = self.mini.and_then(|mini| mini.place);
            let voices = self.busy(live).filter(|(voice, _)| here != Some((index, voice.id)));
            for (voice, people) in voices {
                let people = people.into_iter().map(|(index, member)| {
                    let photo = if Some(member.key) == self.me {
                        self.portraits.of(None)
                    } else {
                        self.portraits.of_member(member.key)
                    };
                    (member.name.as_str(), index + 1, photo, Voice::Quiet)
                });
                let press = Message::Hub(HubMessage::JoinVoice(index, voice.id));
                let face = self.server_face(index, saved, LARGE);
                let words = (face, saved.name.as_str(), shorten(&voice.name, 20));
                let glimpse = self.glimpse(live, voice).filter(|_| is_wide);
                let people = people.collect();
                places.push(self.now(words, people, (join, press), glimpse, is_wide));
            }
        }
        for (index, room) in self.rooms.iter().enumerate() {
            if self.open.contains(&room.key) && self.here != Some(&room.key) {
                let icon = if room.favorite { Icon::Star } else { Icon::Clock };
                let face = container(icons::icon(icon, 18.0, |c| c.accent)).center(LARGE);
                // Quem está lá agora só se sabe ao entrar.
                let detail = self.t.home.room_open.to_owned();
                let words = (face.into(), room.name.as_str(), detail);
                let press = (join, Message::Reopen(index));
                places.push(self.now(words, Vec::new(), press, None, is_wide));
            }
        }
        if places.is_empty() {
            return None;
        }
        let dot = container(space()).width(9).height(9);
        let dot = dot.style(|theme: &iced::Theme| container::Style {
            border: iced::border::rounded(3),
            ..theme::plain(|c| c.success)(theme)
        });
        let places = column(places).spacing(8);
        Some(Self::part(self.t.home.now, Some(dot.into()), None, places))
    }

    /// Um lugar com gente: o que é, quem está nele, e como entrar.
    fn now(
        self,
        (face, name, detail): (Element<'a, Message>, &'a str, String),
        people: Vec<widgets::Face<'a>>,
        (label, press): (&'a str, Message),
        glimpse: Option<&Handle>,
        is_wide: bool,
    ) -> Element<'a, Message> {
        let name = text(shorten(name, 32)).size(15).font(fonts::BOLD);
        let name = name.wrapping(text::Wrapping::None);
        let words: Element<'a, Message> = if is_wide {
            let soft = |words: String| {
                let words = text(words).size(14).wrapping(text::Wrapping::None);
                words.style(theme::tinted(|c| c.secondary))
            };
            row![name, soft("·".into()), soft(detail)].spacing(6).align_y(Center).into()
        } else {
            column![name, caption(detail).wrapping(text::Wrapping::None)].spacing(1).into()
        };
        let head = row![face, container(words).width(Fill).clip(true)].spacing(12);
        let people = (!people.is_empty()).then(|| {
            let count = match people.len() {
                1 => self.t.home.one_here.to_owned(),
                count => (self.t.home.people_here)(&count.to_string()),
            };
            let count = caption(count).wrapping(text::Wrapping::None);
            row![faces(people, FACE, MOST_FACES), count].spacing(10).align_y(Center)
        });
        let join = widgets::small(label, Kind::Open, theme::MEDIUM).on_press(press);
        let left = column![head.align_y(Center)].push(people).spacing(12).width(Fill);
        let glimpse = glimpse.map(|it| super::profile::glimpse(it, GLIMPSE));
        let content = row![left].push(glimpse).push(join).spacing(12).align_y(Center);
        let content = container(content);
        content.padding([14, 16]).width(Fill).style(theme::panel).into()
    }

    /// O que se escreveu por último em cada conversa particular. A mais nova vem antes.
    fn talks(self) -> Vec<Talking<'a>> {
        let mut all = Vec::new();
        let friends = self.friends.friends.iter().enumerate();
        for (index, friend) in friends.filter(|(_, friend)| friend.bond == Bond::Friends) {
            let Ok(key) = friend.key.parse::<PublicKey>() else { continue };
            let Some(talk) = self.friends.circle.talk(key) else { continue };
            let Some(line) = talk.chat.lines.last() else { continue };
            let at =
                line.since.unwrap_or_else(|| self.now.saturating_sub(line.at.elapsed().as_secs()));
            let last = Some(Spoken {
                who: match line.author {
                    Author::Me(_) => self.t.room.you,
                    Author::Peer(_) => &friend.name,
                },
                what: spoken(
                    &crate::marks::plain(&line.text),
                    line.files.iter().map(|file| file.name.as_str()),
                ),
                at,
            });
            let photo = self.friends.photo(Some(key), self.friends.circle.lives.get(&key));
            let live = self.friends.circle.lives.get(&key).filter(|live| live.is_online());
            let mood = live.and_then(|live| live.mood()).filter(|mood| mood.is_visible());
            let on_phone = live.is_some_and(|live| live.on_phone());
            let dot = widgets::mood_mark(mood, on_phone, 12.0);
            let dot = container(dot).align_right(Fill).align_bottom(Fill);
            let face = avatar(&friend.name, index + 1, LARGE, Voice::Quiet, photo);
            let face = container(iced::widget::stack![face, dot]).width(LARGE).height(LARGE);
            all.push(Talking {
                face: face.into(),
                name: shorten(&friend.name, 40),
                unread: talk.chat.unread,
                at,
                last,
                open: Message::Friends(FriendsMessage::Expand(key)),
            });
        }
        all.sort_by_key(|talk| std::cmp::Reverse(talk.at));
        all.truncate(MOST_TALKS);
        all
    }

    /// As conversas recentes, com o que se escreveu por último.
    fn recent_talks(self) -> Option<Element<'a, Message>> {
        let talks = self.talks().into_iter().map(|talk| {
            let when = talk.last.as_ref().map(|line| self.moment(line.at));
            let last = talk
                .last
                .map(|line| format!("{}: {}", shorten(line.who, 16), shorten(&line.what, 80)));
            let head = |name| {
                let when = when.clone().map(|it| caption(it).wrapping(text::Wrapping::None));
                let head = row![name].push(when);
                head.spacing(8).align_y(Center)
            };
            let hidden = self.blurs.then(|| {
                let name = blurred(talk.name.clone(), 14.0, fonts::BOLD, |c| c.text);
                let last =
                    last.clone().map(|last| blurred(last, 12.0, fonts::REGULAR, |c| c.secondary));
                column![head(name)].push(last).spacing(2).width(Fill)
            });
            let name = text(talk.name).size(14).font(fonts::BOLD).wrapping(text::Wrapping::None);
            let last = last.map(|last| {
                let last = caption(last).wrapping(text::Wrapping::None);
                container(last).width(Fill).clip(true)
            });
            let shown = column![head(container(name).width(Fill).clip(true).into())];
            let shown = shown.push(last).spacing(2).width(Fill);
            let words = match hidden {
                Some(hidden) => reveal(hidden, shown),
                None => shown.into(),
            };
            let unread = widgets::count(talk.unread);
            let line = row![talk.face, words].push(unread).spacing(12).align_y(Center);
            button(container(line).center_y(Fill))
                .kind(Kind::Quiet)
                .padding([0, 14])
                .width(Fill)
                .height(TALK)
                .on_press(talk.open)
                .into()
        });
        let talks: Vec<Element<'a, Message>> = talks.collect();
        if talks.is_empty() {
            return None;
        }
        // Uma linha fina entre uma e outra.
        let mut list = column![].spacing(5);
        for (at, talk) in talks.into_iter().enumerate() {
            let between = (at > 0).then(|| container(line()).padding([0, 6]));
            list = list.push(between).push(talk);
        }
        let (icon, label) = if self.blurs {
            (Icon::EyeOff, self.t.home.talks_hidden)
        } else {
            (Icon::Eye, self.t.home.talks_seen)
        };
        let label = text(label).size(13).font(fonts::MEDIUM).wrapping(text::Wrapping::None);
        let blur = row![mark(icon, 16.0), widgets::level(label)].spacing(8).align_y(Center);
        let blur = button(container(blur).center_y(Fill)).kind(Kind::Quiet).padding([0, 10]);
        let blur = blur.height(theme::CONTROL_SMALL).on_press(Message::BlurTalks(!self.blurs));
        let list = container(list).padding(5).width(Fill).style(theme::sheet);
        Some(Self::part(self.t.home.talks, None, Some(blur.into()), list))
    }

    /// Hoje, a hora. Antes disso, há quantos dias.
    fn moment(self, at: u64) -> String {
        let t = &self.t.home;
        let day = |at| nekoyobu_window::local_moment(at).map(|it| (it.year, it.month, it.day));
        if day(at) == day(self.now) || at > self.now {
            return nekoyobu_window::local_moment(at)
                .map_or_else(String::new, |it| format!("{:02}:{:02}", it.hour, it.minute));
        }
        match (self.now - at) / 86_400 {
            0 | 1 => t.day_ago.to_owned(),
            days => (t.days_ago)(&days.to_string()),
        }
    }

    fn ago(self, room: &SavedRoom) -> String {
        ago(self.t, self.now, room.last)
    }

    fn has_name(self) -> bool {
        !self.nickname.trim().is_empty()
    }

    fn has_invite(self) -> bool {
        !self.invite.trim().is_empty()
    }

    /// O que dá para fazer com uma sala da lista.
    pub fn room_options(self, index: usize) -> Option<(String, Vec<Item<'a>>)> {
        let t = &self.t.home;
        let room = self.rooms.get(index)?;
        let is_open = self.open.contains(&room.key);
        let label = if is_open || room.is_locked() { t.join } else { t.reopen };
        let owner = room.owner.as_ref().and_then(|owner| owner.parse::<PublicKey>().ok());
        // Com gente lá, o nome é o que a sala já tem.
        let is_mine = owner.is_some() && owner == self.me && !is_open;
        let keep = if room.favorite { t.unfavorite } else { t.favorite };
        let mut items = Vec::new();
        items.push(Item::Action(label, Message::Reopen(index)));
        items.push(Item::Action(keep, Message::Favorite(index)));
        items.extend(is_mine.then_some(Item::Action(t.rename, Message::AskRename(Some(index)))));
        items.push(Item::Danger(t.forget, Message::AskForget(Some(index))));
        Some((shorten(&room.name, 24), items))
    }
}
