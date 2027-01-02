//! Preferências. Tudo vale na hora, sem botão de salvar.

use std::collections::HashSet;

use iced::widget::image::Handle;
use iced::widget::{Column, column, container, progress_bar, responsive, row, space, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_audio::Cue;
use nekoyobu_i18n::{Language, Texts};
use nekoyobu_network::{Nat, PublicKey, code, read_code, shown_code};
use nekoyobu_storage::{
    Audio, Bond, Computer, KnownPerson, SavedServer, Shortcuts, Sounds, ThemeChoice, Video,
};
use nekoyobu_window::{Corner, Firewall};

use super::button::button;
use super::call::hinted;
use super::fonts;
use super::frame::bar;
use super::friends::FriendsMessage;
use super::home::{Home, ROOMY};
use super::icons::Icon;
use super::lobby::{self, Lobby};
use super::medal::Amount;
use super::motion::enter;
use super::profile;
use super::safety::{POLICY, Safety};
use super::share::{self, ShareMessage};
use super::sheet::{
    BETWEEN, INSIDE, columns, counted, entry, find, group, head, head_with, heading, key, ruled,
    sheet,
};
use super::shell::{GAP, block};
use super::theme::{self, Kind, Pick, Tone, Voice};
use super::widgets::{
    action, alert, avatar, caption, field, footer, input, measured, option, scroll, segmented,
    select, shorten, slide, slide_between, small, volume, with_icon,
};
use crate::app::{
    Carry, CarryMessage, Computers, DeviceChoice, DressMessage, FLAVORS, GameMessage, HubMessage,
    Hubs, MedalMessage, Message, OWN, Out, OverlayMessage, OwnSound, PhotoMessage, PinForm,
    PinMessage, RecoveryMessage, VaultMessage, VaultState,
};
use crate::effect::Ready;
use crate::portraits::{Portraits, Shape};
use crate::shortcuts::{Action, name};
use crate::update::{Status, version};

/// O atalho comum de lá usa outra tecla.
const IS_MAC: bool = cfg!(target_os = "macos");
/// Largura da janela a partir da qual os cartões ficam em duas colunas.
const TWO_COLUMNS: f32 = 1024.0;
/// Linhas mais compridas que isto cansam a leitura.
const ONE_COLUMN: f32 = 720.0;
/// E a de duas colunas, em uma janela grande. O menu não sai da esquerda.
const WIDEST: f32 = 1760.0;

/// Largura do botão das atualizações.
const UPDATE: f32 = 154.0;

const SITE: &str = "https://nekoyobu.gmaier.com.br/";
const SOURCE: &str = "https://github.com/gabrielmaierbr/Nekoyobu";
const NEWS: &str = "https://github.com/gabrielmaierbr/Nekoyobu/releases/latest";
pub const BOTS: &str = "https://github.com/gabrielmaierbr/Nekoyobu/blob/main/BOTS.md";
pub const TROUBLE: &str = "https://github.com/gabrielmaierbr/Nekoyobu/issues";

/// Como a rede trata quem vem de fora, quando a pessoa pede para ver.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NatTest {
    Running,
    Done(Nat),
}

/// O teste dos servidores, pedido pela pessoa.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServersTest {
    Running,
    /// Se cada um respondeu, na ordem da lista.
    Done(Vec<bool>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Profile,
    Voice,
    Keys,
    Stream,
    /// O jogo aberto e o que aparece por cima dele. Só onde se sabe que há um.
    Games,
    Sounds,
    Look,
    Connection,
    /// O PIN deste perfil e a verificação em duas etapas.
    Security,
    Privacy,
    Updates,
    About,
    /// Dar insígnias. Só no computador que tem a chave que as assina.
    Medals,
    /// Denúncias e recursos. Só para quem é da equipe do Nekoyobu.
    Staff,
}

/// Os grupos do menu, na ordem em que aparecem.
const GROUPS: [fn(&nekoyobu_i18n::PrefsTexts) -> &'static str; 5] =
    [|t| t.account, |t| t.calls, |t| t.app, |t| t.system, |_| "Nekoyobu"];

impl Tab {
    /// Quem eu sou, o que se muda por causa de uma chamada, o programa e, por fim, o que quase nunca
    /// se abre.
    pub const ALL: [Self; 14] = [
        Self::Profile,
        Self::Privacy,
        Self::Security,
        Self::Voice,
        Self::Keys,
        Self::Stream,
        Self::Sounds,
        Self::Look,
        Self::Games,
        Self::Connection,
        Self::Updates,
        Self::About,
        Self::Staff,
        Self::Medals,
    ];

    /// Sem saber que jogo está aberto, não há o que mostrar por cima dele. E `gives` é de quem pode dar
    /// insígnias.
    pub fn shown(gives: bool, is_staff: bool) -> impl Iterator<Item = Self> {
        let has_games = nekoyobu_video::KNOWS_GAMES;
        Self::ALL.into_iter().filter(move |tab| match tab {
            Self::Games => has_games,
            Self::Medals => gives,
            Self::Staff => is_staff,
            _ => true,
        })
    }

    const fn group(self) -> usize {
        match self {
            Self::Profile | Self::Privacy | Self::Security => 0,
            Self::Voice | Self::Keys | Self::Stream | Self::Sounds => 1,
            Self::Look | Self::Games | Self::Connection => 2,
            Self::Updates | Self::About => 3,
            Self::Medals | Self::Staff => 4,
        }
    }

    fn face(self, t: &Texts) -> (Icon, &'static str) {
        let s = &t.settings;
        match self {
            Self::Profile => (Icon::Person, s.profile),
            Self::Voice => (Icon::Mic, s.voice),
            Self::Keys => (Icon::Keyboard, t.keys.tab),
            Self::Stream => (Icon::Screen, t.share.settings),
            Self::Games => (Icon::Game, t.over.games),
            Self::Sounds => (Icon::Sound, s.sounds),
            Self::Look => (Icon::Palette, s.look),
            Self::Connection => (Icon::Pulse, s.connection),
            Self::Security => (Icon::Lock, s.security),
            Self::Privacy => (Icon::Shield, t.safety.tab),
            Self::Updates => (Icon::Refresh, t.update.tab),
            Self::About => (Icon::Info, t.about.tab),
            Self::Medals => (Icon::Star, t.medals.title),
            Self::Staff => (Icon::Flag, t.staff.tab),
        }
    }
}

/// Os grupos dos avisos sonoros.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CueGroup {
    #[default]
    Rooms,
    Audio,
    Sharing,
    Camera,
    Friends,
    Files,
}

impl CueGroup {
    const ALL: [Self; 6] =
        [Self::Rooms, Self::Audio, Self::Sharing, Self::Camera, Self::Friends, Self::Files];

    const fn face(self, t: &Texts) -> (Icon, &'static str) {
        let p = &t.prefs;
        match self {
            Self::Rooms => (Icon::Headphones, p.rooms),
            Self::Audio => (Icon::Mic, p.audio),
            Self::Sharing => (Icon::Screen, p.sharing),
            Self::Camera => (Icon::Camera, p.camera),
            Self::Friends => (Icon::Person, p.friends),
            Self::Files => (Icon::Document, p.files),
        }
    }
}

/// Cada aviso, com o grupo e o nome dele. O que liga vem antes do que desliga.
fn cues(t: &Texts) -> [(CueGroup, Cue, &'static str); 25] {
    use CueGroup::{Audio, Camera, Files, Friends, Rooms, Sharing};
    let c = &t.cues;
    [
        (Rooms, Cue::CallJoinSelf, c.join_self),
        (Rooms, Cue::CallLeaveSelf, c.leave_self),
        (Rooms, Cue::CallJoinPeer, c.join_peer),
        (Rooms, Cue::CallLeavePeer, c.leave_peer),
        (Rooms, Cue::CallEnded, c.ended),
        (Rooms, Cue::FriendCall, c.friend_call),
        (Rooms, Cue::JoinRequest, c.join_request),
        (Audio, Cue::MicOn, c.mic_on),
        (Audio, Cue::MicOff, c.mic_off),
        (Audio, Cue::DeafenOff, c.deafen_off),
        (Audio, Cue::DeafenOn, c.deafen_on),
        (Sharing, Cue::ScreenStartPeer, c.share_peer),
        (Sharing, Cue::ScreenStopPeer, c.unshare_peer),
        (Sharing, Cue::ScreenStopSelf, c.unshare_self),
        (Sharing, Cue::ScreenAudioOnSelf, c.sound_on),
        (Sharing, Cue::ScreenAudioOffSelf, c.sound_off),
        (Camera, Cue::CameraOnSelf, c.camera_on_self),
        (Camera, Cue::CameraOffSelf, c.camera_off_self),
        (Camera, Cue::CameraOnPeer, c.camera_on),
        (Camera, Cue::CameraOffPeer, c.camera_off),
        (Friends, Cue::FriendRequest, c.friend_request),
        (Friends, Cue::MessageGroup, c.message_all),
        (Friends, Cue::MessagePrivate, c.message_private),
        (Files, Cue::FileOffer, c.file_offer),
        (Files, Cue::FileComplete, c.file_done),
    ]
}

/// O que se procura nas preferências, e o que está aberto em cada tela.
#[derive(Debug, Clone, Default)]
pub struct Seeking {
    /// No menu.
    pub tab: String,
    /// A quem dar uma insígnia, e qual.
    pub holder: String,
    pub badge: u8,
    pub cue: String,
    pub cues: CueGroup,
    /// O que fica registrado está recolhido.
    pub hides_kept: bool,
}

/// Este nome tem o que se procura, sem ligar para acentos nem maiúsculas.
fn fits(name: &str, wanted: &str) -> bool {
    let wanted = crate::emoji::flat(wanted.trim());
    wanted.is_empty() || crate::emoji::flat(name).contains(&wanted)
}

/// A opacidade de sempre, em porcentagem.
const OPACITY: u16 = 70;

/// Um canto do jogo, com o nome dele.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place(Corner, &'static str);

impl std::fmt::Display for Place {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.1)
    }
}

/// O dia, no jeito de quem lê.
fn day(at: u64) -> String {
    nekoyobu_window::local_moment(at)
        .map_or_else(String::new, |it| format!("{:02}/{:02}/{}", it.day, it.month, it.year))
}

#[derive(Clone, Copy)]
pub struct Preferences<'a> {
    /// O meu cartão, embaixo do menu, é o mesmo da tela inicial.
    pub home: Home<'a>,
    pub t: &'a Texts,
    pub tab: Tab,
    pub language: Language,
    /// `None` quando são outras cores.
    pub theme: Option<ThemeChoice>,
    pub palette: Option<Tone>,
    /// As cores que a pessoa trouxe.
    pub scheme: Option<&'a super::scheme::Scheme>,
    pub font: &'a str,
    pub nickname: &'a str,
    pub portraits: &'a Portraits,
    /// A última imagem escolhida não abriu.
    pub bad_photo: bool,
    pub sounds: &'a Sounds,
    pub shortcuts: &'a Shortcuts,
    /// Esperando as teclas desta ação.
    pub recording: Option<Action>,
    /// A ação que acabou de perder o atalho para outra.
    pub robbed: Option<Action>,
    pub devices: Lobby<'a>,
    pub video: &'a Video,
    /// A altura do maior monitor.
    pub tallest: Option<u32>,
    /// Os amigos veem o jogo aberto.
    pub show_game: bool,
    /// E o que ouço no Spotify.
    pub show_music: bool,
    /// Para a verificação em duas etapas de cada um.
    pub servers: &'a [SavedServer],
    pub hubs: &'a Hubs,
    /// Mostrar quem fala por cima do jogo: o canto, a opacidade, e se também sem jogo. `None` desligado.
    /// O canto, a opacidade, se vale fora dos jogos e se todos ficam à vista.
    pub overlay: Option<(Corner, u8, bool, bool)>,
    /// Os que podem usar a conta. Vazio enquanto não vinculei nenhum.
    pub computers: &'a Computers,
    /// A frase do perfil, enquanto se escreve.
    pub phrase: &'a str,
    /// Nomes das placas de vídeo.
    pub cards: &'a [String],
    pub auto_update: bool,
    pub update: &'a Status,
    /// Com uma sala aberta, trocar o programa sai dela e volta.
    pub in_call: bool,
    /// Fechar a janela deixa o programa na bandeja. `None` quando não há bandeja.
    pub to_tray: Option<bool>,
    /// O programa abre junto com o computador.
    pub starts: bool,
    /// Buscar a prévia dos links que mando.
    pub previews: bool,
    /// Nos canais de voz da tela inicial, só quem é amigo.
    pub only_friends: bool,
    pub system_notices: bool,
    /// O meu ID, e se acabou de ser copiado.
    pub code: Option<&'a str>,
    pub code_copied: Option<std::time::Instant>,
    /// Resultado do último teste.
    pub servers_test: Option<&'a ServersTest>,
    pub nat: Option<NatTest>,
    pub carrying: &'a Carry,
    /// Em que pé está a cópia do perfil na internet.
    pub vault: VaultState,
    pub pin_form: Option<&'a PinForm>,
    pub has_pin: bool,
    pub safety: Safety<'a>,
    pub seeking: &'a Seeking,
    /// O medidor só existe com o microfone aberto.
    pub show_level: bool,
    /// Só para quem pode dar insígnias.
    pub holders: Option<Holders<'a>>,
    /// Só para quem é da equipe.
    pub desk: Option<super::bureau::Desk<'a>>,
}

/// De quem o programa se lembra, na hora de dar uma insígnia.
#[derive(Clone, Copy)]
pub struct Holders<'a> {
    /// Quem já esteve em uma chamada comigo.
    pub people: &'a [KnownPerson],
    /// Os IDs de quem já recebeu uma.
    pub decorated: &'a [String],
    /// As dos primeiros vão sozinhas a quem entra.
    pub is_auto: bool,
}

/// Alguém que pode receber uma.
struct Holder {
    id: String,
    key: Option<PublicKey>,
    name: String,
}

/// Um efeito para escolher em uma lista.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Around(Option<Ready>, bool, &'static str);

impl std::fmt::Display for Around {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.2)
    }
}

/// A largura do menu: a mesma da coluna da tela inicial, para nada mudar de lugar entre as duas. Onde
/// lá só cabem os ícones, a menor em que se leem os nomes.
fn side_width(whole: f32) -> f32 {
    if whole >= ROOMY { super::shell::side(whole) } else { 204.0 }
}

/// A pergunta antes de limpar o cache.
pub fn clearing<'a>(t: &'a Texts, frost: Option<&'a Handle>) -> Element<'a, Message> {
    let p = &t.prefs;
    let buttons = super::widgets::footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(Message::AskCache(false)),
        action(p.cache_clear, Kind::Primary, theme::MEDIUM).on_press(Message::ClearCache),
    );
    let words = super::widgets::quiet(p.cache_text);
    let card = super::widgets::card(
        column![super::widgets::title(p.cache_ask), words, buttons].spacing(14),
    );
    super::dialog::over(
        frost,
        container(card.width(Fill)).width(440),
        Some(Message::AskCache(false)),
    )
}

impl<'a> Preferences<'a> {
    pub fn view(self) -> Element<'a, Message> {
        responsive(move |size| self.page(size)).into()
    }

    fn page(self, size: iced::Size) -> Element<'a, Message> {
        let t = &self.t.settings;
        let divider = container(space()).width(1).height(18).style(theme::plain(|c| c.strong_edge));
        let name = text(t.title).size(17).font(fonts::BOLD);
        let top = row![lobby::back(t.back).on_press(Message::CloseSettings), divider, name];
        let top = top.spacing(17).align_y(Center);
        let whole = size.width;
        let side = side_width(whole);
        let gap = (whole * 0.021).clamp(BETWEEN, 34.0);
        let room = (whole - side - gap - 2.0 * GAP).min(WIDEST);
        let is_wide = size.width >= TWO_COLUMNS && room >= 740.0;
        let page = self.page_of(is_wide, room - 6.0);
        let page = page.max_width(if is_wide { WIDEST } else { ONE_COLUMN });
        // A barra de rolagem não encosta no conteúdo.
        let page = container(page).center_x(Fill).padding(Padding::ZERO.bottom(GAP).right(6));
        let page = enter(10 + self.tab as u64, scroll(page));
        let all = row![
            container(self.side(size.height - super::frame::BAR - 2.0 * GAP, whole >= ROOMY))
                .width(side),
            page
        ]
        .spacing(gap)
        .width(Fill);
        column![bar(top), container(all).padding(GAP)].into()
    }

    /// `room`: a largura dela.
    fn page_of(self, is_wide: bool, room: f32) -> Column<'a, Message> {
        let (_, name) = self.tab.face(self.t);
        let page = match self.tab {
            Tab::Profile => self.profile(is_wide, room),
            Tab::Voice => self.voice(is_wide),
            Tab::Sounds => self.sounds(is_wide),
            Tab::Keys => self.keys(is_wide),
            Tab::Stream => self.stream(is_wide),
            Tab::Games => self.games(is_wide),
            Tab::Security => self.security(is_wide),
            Tab::Look => self.look(is_wide),
            Tab::Connection => self.connection(is_wide),
            Tab::Privacy => self.safety.view(self.t, is_wide, self.seeking.hides_kept),
            Tab::Updates => self.updates(is_wide, room),
            Tab::About => self.about(is_wide),
            Tab::Medals => self.medals(),
            Tab::Staff => self.desk.map_or_else(|| column![].into(), |desk| desk.view(self.t)),
        };
        let name = container(heading(name)).padding(Padding::from([4, 0]).bottom(18));
        column![name, page]
    }

    /// A busca, as telas em grupos e quem eu sou.
    fn side(self, height: f32, is_whole: bool) -> Element<'a, Message> {
        let p = &self.t.prefs;
        // Em uma janela baixa, o perfil sai primeiro, e o que não couber rola.
        let is_low = height < 620.0;
        let each = if is_low { 31.0 } else { (height * 0.047).clamp(33.0, 40.0) };
        let shown = Tab::shown(self.holders.is_some(), self.desk.is_some())
            .filter(|tab| fits(tab.face(self.t).1, &self.seeking.tab));
        let shown: Vec<_> = shown.collect();
        let part = |at: usize| {
            let tabs: Vec<_> = shown.iter().filter(|tab| tab.group() == at).collect();
            let above = if is_low { 8 } else { 14 };
            let name = container(group(GROUPS[at](p)));
            let name = name.padding(Padding::from([4, 11]).top(above));
            let is_empty = tabs.is_empty();
            let tabs = tabs.into_iter().map(|tab| {
                let (icon, label) = tab.face(self.t);
                let entry = super::widgets::tab(icon, label, *tab == self.tab, each);
                entry.width(Fill).on_press(Message::Tab(*tab)).into()
            });
            (!is_empty).then(|| column![name].extend(tabs).spacing(2))
        };
        let last = GROUPS.len() - 1;
        let list = (0..last).fold(column![].spacing(2), |list, at| list.push(part(at)));
        // O de quem criou o programa fica à parte, sempre à vista. Em uma janela baixa, rola também.
        let (inside, apart) = if is_low { (part(last), None) } else { (None, part(last)) };
        let apart = apart.map(|apart| column![super::shell::line(), apart]);
        let list = list.push(inside);
        let none = shown.is_empty().then(|| container(caption(p.find_none)).padding([16, 11]));
        let me = (!is_low).then(|| self.home.me_in_settings(is_whole));
        let find = find(p.find, &self.seeking.tab, Message::FindTab);
        let list = container(scroll(list.push(none))).height(Fill);
        let list = block(container(column![find, list].push(apart).spacing(4)).padding(12));
        column![list].push(me).spacing(GAP).into()
    }

    /// Como os outros me veem, e como me acham.
    fn profile(self, is_wide: bool, room: f32) -> Element<'a, Message> {
        let (t, p) = (&self.t.settings, &self.t.prefs);
        let name = input(self.t.home.nickname_hint, self.nickname, Message::Nickname)
            .on_submit(Message::Persist);
        let later = self.in_call.then(|| caption(t.name_later));
        let name = column![field(t.name, name)].push(later).spacing(6);
        let phrase = input(t.phrase_hint, self.phrase, Message::Phrase).on_submit(Message::Persist);
        let who = column![head(Icon::Person, p.who), name, field(t.phrase, phrase)];
        let who = sheet(who.spacing(16)).into();
        let music = option(self.t.moods.show_music, p.music_hint, self.show_music, |on| {
            Message::ShowMusic(on)
        });
        let left = [Some(who), Some(self.pictures()), self.my_medals(), Some(sheet(music).into())];
        let left = left.into_iter().flatten().collect();
        let wide = if is_wide { (room - BETWEEN) * 5.0 / 11.0 } else { room.min(ONE_COLUMN) };
        let right = vec![self.card(wide), self.carry(), self.danger()];
        columns(is_wide, (6, 5), [left, right])
    }

    /// As minhas insígnias, e quais aparecem no meu perfil. Sem nenhuma, não há o que escolher.
    fn my_medals(self) -> Option<Element<'a, Message>> {
        let (me, medals) = (self.home.me?, &self.portraits.medals);
        let all = super::medal::mine(self.t, &medals.of(me), medals.hidden(me))?;
        Some(sheet(column![head(Icon::Star, self.t.medals.mine), all].spacing(14)).into())
    }

    /// A foto, a imagem larga e o efeito: um botão para trocar, e outro para tirar o que houver.
    fn pictures(self) -> Element<'a, Message> {
        let (t, p) = (&self.t.settings, &self.t.prefs);
        let send = Message::Photo;
        let side = |icon, label: &'a str, message| {
            let button = super::hubs::tool(icon, Kind::Quiet).on_press(send(message));
            hinted(button, label)
        };
        let empty = || space().width(theme::CONTROL_SMALL).into();
        let line =
            |icon, label: &'a str, control: Element<'a, Message>, side: Element<'a, Message>| {
                let icon = super::icons::icon(icon, 17.0, |c| c.secondary);
                let label = text(label).size(14).font(fonts::SEMIBOLD);
                row![icon, label.width(Fill), container(control).width(148), side]
                    .spacing(10)
                    .align_y(Center)
                    .height(theme::CONTROL)
            };
        let change =
            |label, message| action(label, Kind::Secondary, 148.0).on_press(send(message)).into();
        let has_photo = self.portraits.mine().0.is_some();
        let drop = if has_photo {
            side(Icon::Trash, t.photo_remove, PhotoMessage::Remove)
        } else {
            empty()
        };
        let photo = line(Icon::Photo, t.photo, change(p.photo_change, PhotoMessage::Choose), drop);
        let drop = if self.portraits.my_banner().still.is_some() {
            side(Icon::Trash, t.banner_remove, PhotoMessage::RemoveBanner)
        } else {
            empty()
        };
        let banner = line(
            Icon::Picture,
            t.banner,
            change(p.banner_change, PhotoMessage::ChooseBanner),
            drop,
        );
        let template = side(Icon::Download, t.effect_template, PhotoMessage::Template);
        let effect = line(Icon::Sparkles, t.effect, self.effect(), template);
        let trouble =
            self.bad_photo.then(|| caption(t.photo_bad).style(theme::tinted(|c| c.danger)));
        // Só uma foto animada tem o que parar.
        let talking = self.portraits.only_talking().map(|only| {
            let change = |on| send(PhotoMessage::OnlyTalking(on));
            let icon = super::icons::icon(Icon::Speaking, 17.0, |c| c.secondary);
            let choice = option(p.photo_talking, "", only, change);
            row![icon, choice].spacing(10).align_y(Center).height(theme::CONTROL)
        });
        let lines = column![photo].push(talking).push(banner).push(effect).spacing(10);
        let content = column![head_with(Icon::Picture, p.pictures, p.pictures_hint)];
        sheet(content.push(trouble).push(lines).spacing(12)).into()
    }

    /// O que há em volta da foto: nada, um pronto ou um que a pessoa criou.
    fn effect(self) -> Element<'a, Message> {
        let t = &self.t.settings;
        let mine = self.portraits.my_effect();
        let has_one = mine.still.is_some();
        let ready = mine.motion.as_ref().and_then(|motion| Ready::of(motion));
        let none = Around(None, false, t.effect_none);
        let all = Ready::ALL.map(|it| Around(Some(it), false, it.name(self.t)));
        let own = Around(None, true, t.effect_own);
        let now = match ready {
            Some(ready) => Around(Some(ready), false, ready.name(self.t)),
            None if has_one => own.clone(),
            None => none.clone(),
        };
        let all = [none].into_iter().chain(all).chain([own]).collect();
        select(all, Some(now), |choice| {
            Message::Photo(match choice {
                Around(_, true, _) => PhotoMessage::ChooseEffect,
                Around(ready, ..) => PhotoMessage::Effect(ready),
            })
        })
    }

    /// Como os outros me veem, e o meu ID.
    fn card(self, wide: f32) -> Element<'a, Message> {
        const INSIDE: f32 = 12.0;
        const FACE: f32 = 73.0;
        const RAISED: f32 = 36.0;
        let p = &self.t.prefs;
        let banner = profile::banner(self.portraits.banner(None), 0, 8.0.into());
        let tall = (wide - 2.0 * INSIDE) / Shape::Wide.ratio();
        let banner = container(banner).width(Fill).height(tall);
        let effect = self.portraits.effect(None);
        let face = avatar(self.nickname, 0, FACE, Voice::Quiet, self.portraits.of(None));
        let face = container(super::halo::halo(face, effect)).padding(4).style(theme::ring);
        let name =
            if self.nickname.trim().is_empty() { self.t.settings.no_name } else { self.nickname };
        let phrase = (!self.phrase.is_empty()).then(|| caption(self.phrase));
        let name = text(shorten(name, 28)).size(19).font(fonts::BOLD);
        let words = column![name].push(phrase).spacing(2);
        let words = container(super::halo::front(words)).padding(Padding::ZERO.top(RAISED + 8.0));
        // Com um efeito, a foto sai da beira para ele caber.
        let side = if effect.is_some() { 40.0 } else { 8.0 };
        let above = tall - RAISED;
        let who = row![face, words].spacing(12).padding(Padding::ZERO.left(side).top(above));
        let id = self.code.map(|code| {
            let is_done = self.code_copied.is_some_and(|at| at.elapsed().as_secs() < 2);
            let (icon, label) =
                if is_done { (Icon::Check, self.t.room.copied) } else { (Icon::Copy, p.copy_id) };
            let copy = with_icon(icon, label, (13.0, 8.0), Kind::Secondary, (120.0, 34.0));
            let copy = copy.on_press(Message::Friends(FriendsMessage::CopyId));
            let code = text(code).size(16).font(fonts::BOLD).style(theme::tinted(|c| c.accent));
            let words = column![caption(self.t.friends.your_id), code].spacing(1);
            let line = row![words.width(Fill), copy].spacing(12).align_y(Center);
            let all = column![super::shell::line(), line, caption(p.id_hint)].spacing(12);
            container(all).padding(Padding::from([0, 8]).bottom(4))
        });
        let rest = FACE + 8.0 - RAISED;
        let under = column![banner, space().height(rest)];
        let content = column![iced::widget::stack![under, who]].push(id).spacing(14);
        container(content).padding(INSIDE).width(Fill).style(theme::sheet).into()
    }

    /// Os outros computadores da conta, e os outros perfis deste.
    fn carry(self) -> Element<'a, Message> {
        let (t, p, send) = (&self.t.settings, &self.t.prefs, Message::Carry);
        let head = head(Icon::Screen, t.carry);
        let content = match self.carrying {
            Carry::Idle => {
                let import = with_icon(
                    Icon::Download,
                    t.carry_in,
                    (13.0, 8.0),
                    Kind::Secondary,
                    (0.0, theme::CONTROL),
                );
                let import = import.width(Fill);
                let import =
                    import.on_press_maybe((!self.in_call).then(|| send(CarryMessage::Import)));
                let all = self.computers.all.iter().map(|it| self.computer(it)).collect::<Vec<_>>();
                let all = (!all.is_empty()).then(|| column(all).spacing(4));
                // Só quem tem a chave muda a lista, e só a cópia dele serve para alguma coisa.
                let is_main = self.computers.is_main;
                let link = is_main.then(|| {
                    let link = with_icon(
                        Icon::Add,
                        p.link,
                        (13.0, 8.0),
                        Kind::Primary,
                        (108.0, theme::CONTROL_SMALL),
                    );
                    link.on_press(send(CarryMessage::Link))
                });
                let other = text(p.other_computer).size(14).font(fonts::SEMIBOLD).width(Fill);
                let other = row![other].push(link).spacing(12).align_y(Center);
                let copy = is_main.then(|| {
                    let copy = with_icon(
                        Icon::Upload,
                        t.carry_out,
                        (13.0, 8.0),
                        Kind::Secondary,
                        (0.0, theme::CONTROL),
                    );
                    copy.width(Fill).on_press(send(CarryMessage::Export))
                });
                let files = row![].push(copy).push(import).spacing(8);
                let vault = (is_main && !self.computers.all.is_empty()).then(|| self.vault());
                let rescue = with_icon(
                    Icon::Shield,
                    self.t.vault.rescue,
                    (13.0, 8.0),
                    Kind::Secondary,
                    (0.0, theme::CONTROL),
                );
                let rescue = rescue.width(Fill).on_press_maybe(
                    (!self.in_call).then_some(Message::Vault(VaultMessage::Rescue)),
                );
                let switch = action(self.t.profiles.switch, Kind::Secondary, theme::MEDIUM)
                    .on_press_maybe((!self.in_call).then_some(Message::SwitchProfile));
                let here = entry(p.this_computer, None, switch);
                let busy = self.in_call.then(|| {
                    let icon = super::icons::icon(Icon::Info, 14.0, |c| c.secondary);
                    row![icon, caption(p.busy).width(Fill)].spacing(7).align_y(Center)
                });
                column![head, other]
                    .push(all)
                    .push(files)
                    .push(rescue)
                    .push(vault.is_some().then(super::shell::line))
                    .push(vault)
                    .push(super::shell::line())
                    .push(here)
                    .push(busy)
            }
            Carry::Naming { name, key, is_wrong, is_busy } => {
                let needs_key = self.computers.is_locked;
                let is_ready = !name.trim().is_empty() && !(needs_key && key.trim().is_empty());
                let is_ready = is_ready && !is_busy;
                let ready = is_ready.then(|| send(CarryMessage::Show));
                let file = is_ready.then(|| send(CarryMessage::Make));
                let typed_key = needs_key.then(|| {
                    input(t.recovery, key, move |key| send(CarryMessage::Key(key)))
                        .on_submit_maybe(ready.clone())
                });
                let wrong =
                    is_wrong.then(|| caption(t.carry_wrong).style(theme::tinted(|c| c.danger)));
                let typed = input(t.link_name, name, move |name| send(CarryMessage::Name(name)))
                    .on_submit_maybe(ready.clone());
                let fields = column![head, field(t.link_name, typed)];
                let file = action(t.link_file, Kind::Secondary, theme::LARGE).on_press_maybe(file);
                let label = if *is_busy { t.link_making } else { t.link_show };
                fields.push(typed_key).push(wrong).push(file).push(footer(
                    action(self.t.actions.cancel, Kind::Quiet, theme::MEDIUM)
                        .on_press(send(CarryMessage::Close)),
                    action(label, Kind::Primary, theme::LARGE).on_press_maybe(ready),
                ))
            }
            Carry::Showing { code, picture, .. } => {
                let picture = iced::widget::qr_code(&picture.0).total_size(188);
                // Preto no branco em qualquer tema: é o que toda câmera lê.
                let picture = picture.style(|_| iced::widget::qr_code::Style {
                    cell: iced::Color::BLACK,
                    background: iced::Color::WHITE,
                });
                let words = column![
                    text(t.link_scan).size(15).font(fonts::SEMIBOLD),
                    caption(t.link_short).style(theme::tinted(|c| c.warning)),
                ];
                let typed =
                    column![caption(t.link_type), text(code).size(18).font(fonts::BOLD)].spacing(4);
                let back = action(t.back, Kind::Secondary, theme::MEDIUM);
                let back = back.on_press(send(CarryMessage::Close));
                let shown = row![picture, words.spacing(16).width(Fill)];
                column![head, shown.spacing(18).align_y(Center), typed, back]
            }
            Carry::Saved { code, copied, links } => {
                let f = &self.t.friends;
                let copy = send(CarryMessage::Copy);
                let copy = super::done::done(Icon::Copy, *copied, f.copy, theme::CONTROL, copy);
                let code = text(code).size(18).font(fonts::BOLD).width(Fill);
                let words = column![
                    caption(t.carry_code),
                    row![code, copy].spacing(12).align_y(Center),
                    caption(t.carry_note).style(theme::tinted(|c| c.warning)),
                ];
                let hint = links.then(|| text(t.link_hint).size(14));
                let back = action(t.back, Kind::Secondary, theme::MEDIUM);
                let back = back.on_press(send(CarryMessage::Close));
                column![head].push(hint).push(words.spacing(4)).push(back)
            }
            Carry::Opening { code, is_wrong, .. } => {
                let typed = input(t.carry_code, code, move |code| send(CarryMessage::Code(code)))
                    .on_submit(send(CarryMessage::Open));
                let wrong =
                    is_wrong.then(|| caption(t.carry_wrong).style(theme::tinted(|c| c.danger)));
                let open =
                    (!code.trim().is_empty() && !self.in_call).then(|| send(CarryMessage::Open));
                column![head, typed].push(wrong).push(footer(
                    action(self.t.actions.cancel, Kind::Quiet, theme::MEDIUM)
                        .on_press(send(CarryMessage::Close)),
                    action(t.carry_in, Kind::Primary, theme::LARGE).on_press_maybe(open),
                ))
            }
        };
        sheet(content.spacing(13)).into()
    }

    /// O que não dá para desfazer fica atrás de mais um clique.
    fn danger(self) -> Element<'a, Message> {
        let d = &self.t.danger;
        let open = action(d.open, Kind::Danger, theme::MEDIUM);
        let open = open.on_press(Message::Danger(crate::app::DangerMessage::Open));
        let line = row![container(head(Icon::Warning, d.title)).width(Fill), open];
        sheet(line.spacing(12).align_y(Center)).into()
    }

    /// A cópia do perfil para quem perder o computador: como está, e o botão que a liga ou desliga.
    fn vault(self) -> Element<'a, Message> {
        let v = &self.t.vault;
        let (words, label, turn): (_, _, bool) = match self.vault {
            VaultState::Off => (v.off.to_owned(), v.turn_on, true),
            VaultState::Waiting => (v.waiting.to_owned(), v.turn_off, false),
            VaultState::Kept(at) => {
                ((v.kept)(&super::home::ago(self.t, self.home.now, at)), v.turn_off, false)
            }
        };
        let kind = if turn { Kind::Primary } else { Kind::Secondary };
        let button = action(label, kind, theme::MEDIUM);
        let button = button.on_press(Message::Vault(VaultMessage::Turn(turn)));
        let words = column![text(v.title).size(14).font(fonts::SEMIBOLD), caption(words)];
        let copy = row![words.spacing(1).width(Fill), button].spacing(12).align_y(Center);
        column![copy].push(self.new_code()).spacing(12).into()
    }

    /// Para quem perdeu o código: pedir outro, ou o que já se pediu.
    fn new_code(self) -> Option<Element<'a, Message>> {
        let v = &self.t.vault;
        let (name, words, label, kind, message) = match self.computers.waiting {
            Some(it) => {
                let days = match it.days {
                    0 | 1 => v.one_day.to_owned(),
                    days => (v.days)(&days.to_string()),
                };
                let words = (v.new_in)(&days);
                (v.new_code, words, v.stop, Kind::Danger, RecoveryMessage::Refuse)
            }
            None if self.computers.is_locked => {
                let words = v.lost_text.to_owned();
                (v.lost, words, v.lost_go, Kind::Secondary, RecoveryMessage::Lost)
            }
            None => return None,
        };
        let words = column![text(name).size(14).font(fonts::SEMIBOLD), caption(words)];
        let go = action(label, kind, theme::MEDIUM).on_press(Message::Recovery(message));
        Some(row![words.spacing(1).width(Fill), go].spacing(12).align_y(Center).into())
    }

    fn voice(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p, lobby) = (&self.t.lobby, &self.t.prefs, self.devices);
        let missing = (self.show_level && !lobby.has_microphone)
            .then(|| alert(|c| c.warning, "", t.no_microphone, None));
        let input =
            select(lobby.inputs.to_vec(), chosen(lobby.inputs, lobby.input), Message::Input);
        let microphone = column![head(Icon::Mic, t.microphone), field(p.input, input)]
            .push(missing)
            .push(volume(t.mic_volume, lobby.mic_volume, lobby.limit, Message::MicVolume))
            .push(option(t.auto_gain, "", lobby.auto_gain, Message::AutoGain));
        let output =
            select(lobby.outputs.to_vec(), chosen(lobby.outputs, lobby.output), Message::Output);
        let listening = column![
            head(Icon::Headphones, t.output),
            field(p.output, output),
            volume(t.output_volume, lobby.output_volume, lobby.limit, Message::OutputVolume),
            option(t.even, "", lobby.even_voices, Message::EvenVoices),
        ];
        let quality = ruled(
            [
                option(t.noise, p.noise_hint, lobby.reduce_noise, Message::ReduceNoise),
                option(t.echo, p.echo_hint, lobby.cancel_echo, Message::CancelEcho),
                option(t.boost, t.boost_hint, lobby.limit > Audio::USUAL_LIMIT, Message::Boost),
            ],
            14.0,
        );
        let quality = column![head(Icon::Sliders, p.quality), quality].spacing(16);
        let before = option(t.show_before, "", !lobby.skips, |on| Message::SkipLobby(!on));
        let icon = super::icons::icon(Icon::Camera, 20.0, |c| c.accent);
        let before = container(row![icon, before].spacing(12).align_y(Center));
        let before = before.padding([15.0, INSIDE]).width(Fill).style(theme::sheet);
        let left = vec![sheet(microphone.spacing(16)).into(), self.sensitivity()];
        let right = vec![sheet(listening.spacing(16)).into(), sheet(quality).into()];
        // Em uma coluna, o que se ouve vem logo depois do que se fala.
        let cards = columns(is_wide, (1, 1), [left, right]);
        column![cards, before].spacing(BETWEEN).into()
    }

    /// O que soa mais baixo que o limite não é enviado. O medidor logo abaixo tem a mesma escala.
    fn sensitivity(self) -> Element<'a, Message> {
        let (t, p, lobby) = (&self.t.lobby, &self.t.prefs, self.devices);
        let send = |on: bool| Message::Threshold((!on).then_some(Audio::FIRST_THRESHOLD));
        let choose = option(t.sensitivity, "", lobby.threshold.is_none(), send);
        let bar = lobby.threshold.map(|limit| {
            // À esquerda, o que não passa. À direita, o que os outros ouvem.
            let sides: (Pick, Pick) = (|c| c.warning, |c| c.success);
            let send = |it| Message::Threshold(Some(it));
            let bar = slide_between(Audio::THRESHOLDS, limit, sides, send);
            measured(t.threshold, format!("{limit} dB"), 66.0, send(Audio::FIRST_THRESHOLD), bar)
        });
        let (first, last) = (*Audio::THRESHOLDS.start(), *Audio::THRESHOLDS.end());
        let limit = lobby.threshold.map(|it| f32::from(it - first) / f32::from(last - first));
        let meter = self.show_level.then(|| {
            let passes = lobby.level > limit.unwrap_or(0.02);
            let state = match (lobby.has_microphone, passes) {
                (false, _) => p.no_mic,
                (true, true) => p.heard,
                (true, false) => p.silent,
            };
            let name = text(t.level).size(13).style(theme::tinted(|c| c.secondary)).width(Fill);
            let head = row![name, caption(state)].align_y(Center);
            column![head, meter(lobby.level, limit)].spacing(9)
        });
        let below = lobby.threshold.map(|limit| caption((p.below)(&format!("{limit} dB"))));
        let content = column![head(Icon::Pulse, p.voice_level), choose].push(bar).push(meter);
        sheet(content.push(below).spacing(14)).into()
    }

    fn sounds(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.settings, &self.t.prefs);
        let switch =
            option(t.play_sounds, t.play_sounds_hint, self.sounds.enabled, Message::SoundsEnabled);
        let volume = volume(t.volume, self.sounds.volume.into(), 100, |now| {
            Message::SoundsVolume(u8::try_from(now).unwrap_or(100))
        });
        // O que o grupo toca tem o volume dele, separado dos avisos e das vozes.
        let board =
            super::widgets::volume(p.board_volume, self.home.group_volume.into(), 100, |now| {
                let now = u8::try_from(now).unwrap_or(100);
                Message::Hub(HubMessage::Extra(crate::app::extra::ExtraMessage::SoundsVolume(now)))
            });
        let board = column![board, caption(p.board_hint)].spacing(8);
        let alerts = column![head(Icon::Sound, p.alerts), switch, volume];
        let (on, hint) = (self.system_notices, t.system_notices_hint);
        let system = option(t.system_notices, hint, on, Message::SystemNotices);
        let alerts = alerts.push(super::shell::line()).push(system);
        let alerts = alerts.push(super::shell::line()).push(board).spacing(16);
        let all = cues(self.t);
        let is_seeking = !self.seeking.cue.trim().is_empty();
        let groups = CueGroup::ALL.map(|group| {
            let (icon, name) = group.face(self.t);
            let count = all.iter().filter(|(it, ..)| *it == group).count();
            let is_open = !is_seeking && group == self.seeking.cues;
            let kind = if is_open { Kind::Selected } else { Kind::Quiet };
            let name = text(name).size(14).font(fonts::SEMIBOLD).width(Fill);
            let count = text(count.to_string()).size(14).font(fonts::SEMIBOLD);
            let line = row![super::button::mark(icon, 16.0), name, count].spacing(12);
            button(container(line.align_y(Center)).center_y(Fill))
                .kind(kind)
                .padding([0, 14])
                .width(Fill)
                .height(41)
                .on_press(Message::CueGroup(group))
                .into()
        });
        let groups = column![head(Icon::Sliders, p.groups), column(groups).spacing(4)].spacing(16);
        // A busca olha todos os grupos.
        let shown = all.iter().filter(|(group, _, name)| {
            if is_seeking { fits(name, &self.seeking.cue) } else { *group == self.seeking.cues }
        });
        let shown: Vec<_> = shown.collect();
        let name = if is_seeking { p.hear } else { self.seeking.cues.face(self.t).1 };
        let count = counted(name, shown.len());
        let rows = shown.iter().map(|(_, cue, name)| {
            let size = (theme::SMALL - 18.0, 34.0);
            let listen = with_icon(Icon::Play, t.listen, (13.0, 8.0), Kind::Secondary, size);
            let listen = listen.on_press(Message::TryCue(*cue));
            let own = self.sounds.own.get(cue.name());
            // O nome do arquivo diz que este não é o de sempre.
            let file = own.map(|file| caption(shorten(file, 34)).wrapping(text::Wrapping::None));
            let name = column![text(*name).size(14).font(fonts::MEDIUM)].push(file).spacing(1);
            let send = |message| Message::OwnSound(message);
            let back = own.map(|_| {
                let back = super::hubs::tool(Icon::History, Kind::Quiet);
                hinted(back.on_press(send(OwnSound::Restore(*cue))), p.sound_back)
            });
            let change = super::hubs::tool(Icon::Upload, Kind::Quiet);
            let change = hinted(change.on_press(send(OwnSound::Choose(*cue))), p.sound_change);
            let name = container(name).width(Fill).clip(true);
            row![name].push(back).push(change).push(listen).spacing(8).align_y(Center).into()
        });
        let none = shown.is_empty().then(|| caption(p.find_none));
        let find =
            find(&(p.find_sound)(&all.len().to_string()), &self.seeking.cue, Message::FindCue);
        // Todos de uma vez, só quando há algum trocado.
        let all_back = (!self.sounds.own.is_empty()).then(|| {
            let back = small(p.sounds_back, Kind::Secondary, theme::LARGE);
            back.on_press(Message::OwnSound(OwnSound::RestoreAll))
        });
        let title = container(head(Icon::Headphones, p.hear)).width(Fill);
        let title = row![title].push(all_back).align_y(Center).height(theme::CONTROL_SMALL);
        let hear = column![title, find, count];
        let hear = hear.push(none).push(ruled(rows, 9.0)).spacing(14);
        let left = vec![sheet(alerts).into(), sheet(groups).into()];
        columns(is_wide, (2, 3), [left, vec![sheet(hear).into()]])
    }

    fn keys(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.keys, &self.t.prefs);
        let is_push = self.shortcuts.push_to_talk;
        let modes = [(false, t.open), (true, t.push)];
        let modes = segmented(modes, &is_push, Message::PushToTalk);
        let hint = caption(if is_push { p.mode_push } else { p.mode_open });
        let mode = sheet(column![head(Icon::Mic, p.mode), modes, hint].spacing(12));
        let missing = (is_push && Action::Talk.combo(self.shortcuts).is_none())
            .then(|| alert(|c| c.warning, "", t.missing, None));
        let label = |action| match action {
            Action::Talk => (Icon::Pulse, t.talk),
            Action::ToggleMic => (Icon::Mic, t.toggle_mic),
            Action::ToggleDeafen => (Icon::Headphones, t.toggle_all),
            Action::StopDrawing => (Icon::Pencil, t.stop_drawing),
        };
        let all = Action::ALL.into_iter().filter(|action| is_push || *action != Action::Talk);
        let rows = all.map(|action| {
            let combo = action.combo(self.shortcuts);
            let (icon, label) = label(action);
            let size = (theme::MEDIUM, 36.0);
            let choose = match combo {
                _ if self.recording == Some(action) => {
                    super::widgets::action(t.press, Kind::Selected, 0.0)
                }
                Some(combo) => {
                    let name = text(shorten(&name(&combo, self.t), 22)).size(13);
                    button(iced::widget::center(name.font(fonts::SEMIBOLD)))
                        .kind(Kind::Secondary)
                        .padding([0, theme::BUTTON_PADDING])
                }
                None => with_icon(Icon::Add, t.choose, (13.0, 8.0), Kind::Secondary, size),
            };
            let choose = choose.width(size.0).height(size.1).on_press(Message::Record(action));
            // Só há o que tirar quando há uma tecla.
            let clear = combo.map(|_| {
                let clear = super::hubs::tool(Icon::Close, Kind::Quiet);
                hinted(clear.on_press(Message::ClearShortcut(action)), t.clear)
            });
            let icon = super::icons::icon(icon, 17.0, |c| c.secondary);
            let label = text(label).size(14).font(fonts::SEMIBOLD).width(Fill);
            row![icon, label, choose].push(clear).spacing(10).align_y(Center).into()
        });
        let robbed = self
            .robbed
            .map(|action| caption((t.moved)(label(action).1)).style(theme::tinted(|c| c.warning)));
        let global = column![head_with(Icon::Keyboard, p.global, p.global_hint)];
        let global = global.push(super::shell::line()).push(ruled(rows, 11.0));
        let global = sheet(global.push(missing).push(robbed).spacing(12));
        let ctrl = if IS_MAC { "Command" } else { "Ctrl" };
        let plus = || caption("+").into();
        let line = |what, keys: Vec<Element<'a, Message>>| {
            let what = text(what).size(14).width(Fill);
            row![what, row(keys).spacing(6).align_y(Center)].spacing(8).align_y(Center).into()
        };
        let call = [
            line(t.toggle_mic, vec![key(ctrl), plus(), key("M")]),
            line(t.toggle_all, vec![key(ctrl), plus(), key("D")]),
        ];
        let moving = [
            line(t.window_escape, vec![key("Esc")]),
            line(t.window_tab, vec![key("Tab")]),
            line(t.window_enter, vec![key("Enter"), caption(p.or).into(), key(p.space)]),
            line(t.window_menu, vec![key("Shift"), plus(), key("F10")]),
        ];
        let fixed = column![
            head_with(Icon::Window, t.window, t.window_hint),
            column![group(p.call), ruled(call, 9.0)].spacing(12),
            column![group(p.moving), ruled(moving, 9.0)].spacing(12),
        ];
        let fixed = sheet(fixed.spacing(22));
        columns(is_wide, (50, 53), [vec![mode.into(), global.into()], vec![fixed.into()]])
    }

    fn stream(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p, video) = (&self.t.share, &self.t.prefs, self.video);
        let mega = f64::from(video.bitrate) / 1000.0;
        let mega = format!("{mega}").replace('.', self.t.files.decimal);
        let picture = column![
            head(Icon::Screen, p.picture),
            share::quality(self.t, video, self.tallest),
            share::bitrate(self.t, video),
            caption((p.picture_hint)(&mega)),
        ];
        let send = |limit| Message::Share(ShareMessage::Upload(limit));
        let bar = slide(Video::UPLOAD, video.upload, 5, send);
        let usual = send(Video::default().upload);
        let bar = measured(p.upload, format!("{} Mbps", video.upload), 80.0, usual, bar);
        let upload = column![head(Icon::Upload, p.sending), bar, caption(p.upload_hint)];
        let coding = column![
            head(Icon::Sliders, p.coding),
            share::format(self.t, video),
            share::encoder(self.t, video, self.cards),
        ];
        let part = |name, value: String| {
            let words = column![caption(name), text(value).size(18).font(fonts::BOLD)];
            let edge = container(space()).width(2).height(Fill);
            let edge = edge.style(theme::plain(|c| c.accent.scale_alpha(0.65)));
            row![edge, words].spacing(10).height(44).width(Fill).into()
        };
        let parts = row([
            part(
                t.resolution,
                share::height_name(self.t, share::within(video.height, self.tallest)),
            ),
            part(p.frames, format!("{} FPS", video.fps)),
            part(t.bitrate, format!("{mega} Mbps")),
        ]);
        let summary =
            column![head(Icon::Pulse, p.summary), parts.spacing(8), caption(p.summary_hint)];
        let left = vec![sheet(picture.spacing(14)).into(), sheet(upload.spacing(14)).into()];
        let right = vec![sheet(coding.spacing(16)).into(), sheet(summary.spacing(16)).into()];
        columns(is_wide, (1, 1), [left, right])
    }

    /// O jogo aberto: sugerir a janela dele, mostrar aos amigos e quem fala por cima.
    fn games(self, is_wide: bool) -> Element<'a, Message> {
        let p = &self.t.prefs;
        let send = Message::Game;
        let suggest = option(p.suggest, p.suggest_hint, self.video.suggest_games, |on| {
            Message::Game(GameMessage::Suggest(on))
        });
        let show = option(self.t.moods.show_game, p.game_hint, self.show_game, |on| {
            Message::Game(GameMessage::Show(on))
        });
        let ignored = self.video.not_games.iter().rev().map(|program| {
            let name = text(shorten(program, 30)).size(13).width(Fill);
            let drop = small(self.t.friends.yes_remove, Kind::Quiet, theme::SMALL)
                .on_press(send(GameMessage::Allow(program.clone())));
            row![name, drop].align_y(Center).into()
        });
        let ignored: Vec<_> = ignored.collect();
        let list = (!ignored.is_empty())
            .then(|| column![caption(self.t.share.not_games)].extend(ignored).spacing(4));
        let found = column![head(Icon::Game, p.game), ruled([suggest, show], 14.0)].push(list);
        let [over, sample] = self.overlay();
        let left = vec![sheet(found.spacing(16)).into(), over];
        columns(is_wide, (1, 1), [left, vec![sample]])
    }

    /// Quem fala, por cima do jogo, e uma amostra de como fica.
    fn overlay(self) -> [Element<'a, Message>; 2] {
        let (t, p, send) = (&self.t.over, &self.t.prefs, Message::Overlay);
        let on = option(t.on, t.on_hint, self.overlay.is_some(), move |on| {
            send(OverlayMessage::Enable(on))
        });
        let name = |corner| match corner {
            Corner::TopLeft => t.top_left,
            Corner::TopRight => t.top_right,
            Corner::BottomLeft => t.bottom_left,
            Corner::BottomRight => t.bottom_right,
        };
        let adjust = self.overlay.map(|(corner, opacity, is_always, has_everyone)| {
            let all = Corner::ALL.map(|corner| Place(corner, name(corner)));
            let place = select(all.to_vec(), Some(Place(corner, name(corner))), move |place| {
                send(OverlayMessage::Corner(place.0))
            });
            let fade = move |opacity: u16| {
                send(OverlayMessage::Opacity(u8::try_from(opacity).unwrap_or(100)))
            };
            let bar = slide(30..=100, u16::from(opacity), 5, fade);
            let bar = measured(t.opacity, format!("{opacity}%"), 65.0, fade(OPACITY), bar);
            let always = option(t.always, t.always_hint, is_always, move |on| {
                send(OverlayMessage::Always(on))
            });
            let everyone = option(t.everyone, t.everyone_hint, has_everyone, move |on| {
                send(OverlayMessage::Everyone(on))
            });
            column![everyone, always, field(t.place, place), bar].spacing(16)
        });
        let over = column![head(Icon::Mic, p.over_game), on].push(adjust).spacing(16);
        let people = [self.nickname, t.friend];
        let shown = self.overlay.map(|(corner, opacity, _, has_everyone)| {
            (corner, f32::from(opacity) / 100.0, has_everyone)
        });
        let sample = column![
            head(Icon::Screen, p.sample),
            super::overlay::sample(people, shown),
            caption(if shown.is_some() { p.sample_on } else { p.sample_off }),
        ];
        [sheet(over).into(), sheet(sample.spacing(14)).into()]
    }

    /// O PIN deste perfil, e a verificação em duas etapas de cada servidor.
    fn security(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.hub, &self.t.prefs);
        let mut rows: Vec<Element<'a, Message>> = Vec::new();
        for (index, (saved, live)) in self.servers.iter().zip(&self.hubs.lives).enumerate() {
            let Some(rules) = &live.state.rules else { continue };
            let (words, color): (_, Pick) = if rules.guarded {
                (p.guard_on, |c| c.success)
            } else {
                (p.guard_off, |c| c.secondary)
            };
            let label = if rules.guarded { t.guard_off } else { t.guard_on };
            let turn = small(label, Kind::Secondary, theme::SMALL)
                .on_press(Message::Hub(HubMessage::GuardOf(index)));
            let photo = live.state.key.and_then(|key| self.portraits.of_member(key));
            let face = avatar(&saved.name, index + 1, 36.0, Voice::Quiet, photo);
            let words = column![
                text(shorten(&saved.name, 28)).size(14).font(fonts::SEMIBOLD),
                caption(words).style(theme::tinted(color))
            ];
            let line = row![face, words.spacing(1).width(Fill), turn].spacing(11);
            rows.push(line.align_y(Center).into());
        }
        let none = rows.is_empty().then(|| super::widgets::quiet(self.t.settings.guard_none));
        let guard = column![head_with(Icon::Shield, t.guard, t.guard_hint), group(p.servers)];
        let guard = sheet(guard.push(none).push(ruled(rows, 12.0)).spacing(14));
        columns(is_wide, (1, 1), [vec![self.pin()], vec![guard.into()]])
    }

    /// Escolhe-se a insígnia e, pelo nome ou pelo ID, a pessoa.
    fn medals(self) -> Element<'a, Message> {
        let (t, medals) = (&self.t.medals, &self.portraits.medals);
        let badge = super::medal::chosen(self.seeking.badge);
        let wanted = self.seeking.holder.as_str();
        // Um ID inteiro serve, mesmo de quem nunca vi.
        let typed = read_code(wanted);
        let me = self.home.me.map(code);
        let is_full = medals.given(badge.kind) >= badge.amount.most();
        let [mut has, mut others] = [const { Vec::new() }; 2];
        for (index, it) in self.candidates(typed.as_deref()).into_iter().enumerate() {
            let is_wanted = typed.as_ref() == Some(&it.id)
                || fits(&it.name, wanted)
                || fits(shown_code(&it.id), wanted);
            if !is_wanted {
                continue;
            }
            let all = medals.of_id(&it.id);
            let award = all.into_iter().find(|award| award.kind == badge.kind);
            let photo = if me.as_ref() == Some(&it.id) {
                self.portraits.of(None)
            } else {
                it.key.and_then(|key| self.portraits.of_member(key))
            };
            let id = shown_code(&it.id);
            // De quem não se sabe o nome, o ID já está no lugar dele.
            let is_bare = it.name == id;
            let detail = match award {
                Some(award) if matches!(badge.amount, Amount::Numbered(..)) => {
                    Some((t.numbered)(id, &award.number.to_string()))
                }
                _ => (!is_bare).then(|| id.to_owned()),
            };
            let words = column![text(shorten(&it.name, 28)).size(14).font(fonts::SEMIBOLD)];
            let words = words.push(detail.map(caption));
            let (label, message) = match award {
                // As que vêm com o programa são para sempre.
                Some(award) if medals.is_fixed(award) => (t.take, None),
                Some(award) => (t.take, Some(MedalMessage::Take(it.id, award))),
                None => (t.give, (!is_full).then_some(MedalMessage::Give(it.id, badge.kind))),
            };
            let switch = small(label, Kind::Secondary, theme::SMALL);
            let line = row![
                avatar(&it.name, index, 36.0, Voice::Quiet, photo),
                words.spacing(1).width(Fill),
                switch.on_press_maybe(message.map(Message::Medal))
            ];
            let line = line.spacing(11).align_y(Center).into();
            if award.is_some() { has.push(line) } else { others.push(line) }
        }
        let none = has.is_empty() && others.is_empty();
        let none = none.then(|| super::widgets::quiet(self.t.prefs.find_none));
        let part = |label, rows: Vec<_>| {
            let count = rows.len();
            (count > 0).then(|| column![counted(label, count), ruled(rows, 12.0)].spacing(12))
        };
        let seek = |text| Message::Medal(MedalMessage::Seek(text));
        let content =
            column![super::medal::tiles(self.t, medals, badge), find(t.seek, wanted, seek)];
        let is_first = super::medal::FIRSTS.contains(&badge.kind);
        let auto = self
            .holders
            .filter(|_| is_first && !is_full)
            .map(|it| option(t.auto, "", it.is_auto, |on| Message::Medal(MedalMessage::Auto(on))));
        let content =
            content.push(auto).push(none).push(part(t.has, has)).push(part(t.others, others));
        sheet(content.spacing(18)).into()
    }

    /// A quem dá para dar uma: eu, quem conheço, quem já recebeu e o ID escrito.
    fn candidates(self, typed: Option<&str>) -> Vec<Holder> {
        let Some(known) = self.holders else { return Vec::new() };
        let friends = self.home.friends.friends.iter();
        let friends = friends.filter(|friend| friend.bond == Bond::Friends);
        let friends = friends.map(|friend| (friend.key.as_str(), friend.name.as_str()));
        let people = known.people.iter().filter(|person| !person.blocked);
        let people = people.map(|person| (person.key.as_str(), person.name.as_str()));
        let people =
            friends.chain(people).filter_map(|(key, name)| Some((key.parse().ok()?, name)));
        let members = self.hubs.lives.iter().flat_map(|live| &live.state.members);
        let members = members.filter(|member| !member.bot);
        let members = members.map(|member| (member.key, member.name.as_str()));
        let hold = |(key, name): (PublicKey, &str)| Holder {
            id: code(key),
            key: Some(key),
            name: name.to_owned(),
        };
        let mut others: Vec<_> = people.chain(members).map(hold).collect();
        others.sort_by_cached_key(|it| crate::emoji::flat(&it.name));
        let bare = known.decorated.iter().map(String::as_str).chain(typed);
        let bare =
            bare.map(|id| Holder { id: id.to_owned(), key: None, name: shown_code(id).to_owned() });
        let me = self.home.me.map(|key| hold((key, self.nickname)));
        let mut seen = HashSet::new();
        let all = me.into_iter().chain(others).chain(bare);
        all.filter(|it| seen.insert(it.id.clone())).collect()
    }

    /// Pôr, trocar ou tirar o PIN deste perfil.
    fn pin(self) -> Element<'a, Message> {
        let (p, s, send) = (&self.t.profiles, &self.t.prefs, Message::Pin);
        let head = head(Icon::Lock, s.pin);
        let Some(form) = self.pin_form else {
            let who = shorten(self.nickname, 24);
            let (words, hint) =
                if self.has_pin { (s.pin_on, s.pin_hint) } else { (s.pin_off, s.pin_none) };
            let color: Pick = if self.has_pin { |c| c.success } else { |c| c.secondary };
            let icon = if self.has_pin { Icon::Check } else { Icon::Info };
            let words = text(words).size(14).font(fonts::SEMIBOLD).style(theme::tinted(color));
            let state = row![super::icons::icon(icon, 16.0, color), words].spacing(8);
            let state = column![state.align_y(Center), caption(hint(&who))].spacing(6);
            let label = if self.has_pin { p.pin_change } else { p.pin_put };
            let put = action(label, Kind::Primary, theme::LARGE - 30.0);
            let put = put.on_press(send(PinMessage::Open));
            let drop = self.has_pin.then(|| {
                let drop = action(p.pin_drop, Kind::Quiet, theme::MEDIUM);
                drop.on_press(send(PinMessage::AskRemove))
            });
            let buttons = row![put].push(drop).spacing(10);
            return sheet(column![head, state, buttons].spacing(16)).into();
        };
        let trouble = form.trouble.map(|trouble| {
            caption(super::gate::trouble(self.t, trouble)).style(theme::tinted(|c| c.danger))
        });
        let cancel = action(self.t.actions.cancel, Kind::Quiet, theme::MEDIUM)
            .on_press(send(PinMessage::Close));
        if form.drops {
            let ready = (!form.old.is_empty()).then(|| send(PinMessage::Remove));
            let old = input(p.pin_old, &form.old, move |old| send(PinMessage::Old(old)));
            let old = old.secure(true).on_submit_maybe(ready.clone());
            let drop = action(p.pin_drop, Kind::Primary, theme::LARGE).on_press_maybe(ready);
            let content = column![head, old].push(trouble).push(footer(cancel, drop));
            return sheet(content.spacing(14)).into();
        }
        let is_ready = !form.new.is_empty()
            && form.new == form.again
            && (!self.has_pin || !form.old.is_empty());
        let save = is_ready.then(|| send(PinMessage::Save));
        let old = self.has_pin.then(|| {
            input(p.pin_old, &form.old, move |old| send(PinMessage::Old(old))).secure(true)
        });
        let new = input(p.pin_new, &form.new, move |new| send(PinMessage::New(new))).secure(true);
        let again = input(p.pin_again, &form.again, move |new| send(PinMessage::Again(new)));
        let again = again.secure(true).on_submit_maybe(save.clone());
        let save = action(self.t.hub.save, Kind::Primary, theme::MEDIUM).on_press_maybe(save);
        let note = caption(p.pin_note).style(theme::tinted(|c| c.warning));
        let content = column![head].push(old).push(new).push(again).push(trouble).push(note);
        sheet(content.push(footer(cancel, save)).spacing(14)).into()
    }

    /// Um dos computadores que podem usar a conta.
    fn computer(self, (key, it, is_here): &'a (PublicKey, Computer, bool)) -> Element<'a, Message> {
        let t = &self.t.settings;
        let detail = match (is_here, self.computers.is_main) {
            (true, true) => t.link_here.to_owned(),
            (true, false) => self
                .computers
                .from
                .map_or_else(|| t.link_guest.to_owned(), |from| (t.link_from)(&day(from))),
            _ => (t.link_since)(&day(it.since)),
        };
        let icon = super::icons::icon(Icon::Screen, 18.0, |c| c.secondary);
        let words = column![text(shorten(&it.name, 28)).size(14), caption(detail)].spacing(1);
        let unlink = (self.computers.is_main && !is_here).then(|| {
            let ask = Message::Recovery(RecoveryMessage::Ask(Some(Out::One(*key))));
            small(t.unlink, Kind::Secondary, theme::SMALL).on_press(ask)
        });
        let line = row![icon, words.width(Fill)].push(unlink).spacing(12).align_y(Center);
        container(line).padding([8, 12]).width(Fill).style(theme::note).into()
    }

    fn connection(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.settings, &self.t.prefs);
        let tinted = |words: &'a str, color: Pick| -> Element<'a, Message> {
            caption(words).style(theme::tinted(color)).into()
        };
        let servers: Element<'a, Message> = match self.servers_test {
            None => caption(p.both).into(),
            Some(ServersTest::Running) => caption(t.testing).into(),
            Some(ServersTest::Done(works)) => {
                let names = [t.server_main, t.server_backup];
                let lines = names.iter().zip(works).map(|(name, works)| {
                    let status = if *works {
                        tinted(t.server_ok, |c| c.success)
                    } else {
                        tinted(t.server_bad, |c| c.warning)
                    };
                    row![caption(format!("{name}:")), status].spacing(6).into()
                });
                column(lines).spacing(3).into()
            }
        };
        let is_free = !matches!(self.servers_test, Some(ServersTest::Running));
        let test = action(t.meeting_test, Kind::Secondary, theme::MEDIUM)
            .on_press_maybe(is_free.then_some(Message::TestServers));
        let servers = entry(t.servers, Some(servers), test);
        let (words, color): (&str, Pick) = match self.nat {
            None => (t.nat_unknown, |c| c.secondary),
            Some(NatTest::Running) => (t.testing, |c| c.secondary),
            Some(NatTest::Done(Nat::Open)) => (t.nat_open, |c| c.success),
            Some(NatTest::Done(Nat::Moderate)) => (t.nat_moderate, |c| c.success),
            Some(NatTest::Done(Nat::Unsure)) => (t.nat_unsure, |c| c.warning),
            Some(NatTest::Done(Nat::Strict)) => (t.nat_strict, |c| c.warning),
            Some(NatTest::Done(Nat::Blocked)) => (t.nat_blocked, |c| c.danger),
        };
        let check = action(t.check, Kind::Secondary, theme::MEDIUM)
            .on_press_maybe((self.nat != Some(NatTest::Running)).then_some(Message::CheckNat));
        let nat = entry(t.nat, Some(tinted(words, color)), check);
        // Nos outros sistemas não há o que perguntar.
        let firewall = cfg!(windows).then(|| {
            let (words, color, label): (&str, Pick, _) = match self.devices.firewall {
                Firewall::Open => (t.firewall_ok, |c| c.success, t.check),
                Firewall::Unasked => (t.firewall_no, |c| c.warning, t.firewall_allow),
                Firewall::Blocked => (t.firewall_blocked, |c| c.warning, t.firewall_open),
            };
            let button = action(label, Kind::Secondary, theme::MEDIUM);
            entry(t.firewall, Some(tinted(words, color)), button.on_press(Message::AllowFirewall))
        });
        let network = ruled([servers, nat].into_iter().chain(firewall), 16.0);
        let network = column![head(Icon::Pulse, p.network), network].spacing(16);
        let previews = option(t.previews, t.previews_hint, self.previews, Message::Previews);
        let note = row![
            super::icons::icon(Icon::Info, 17.0, |c| c.accent),
            caption(p.links_note).width(Fill)
        ];
        let note = container(note.spacing(11)).padding([13, 14]).width(Fill).style(theme::note);
        let links = column![head(Icon::Window, p.talk_links), previews, note].spacing(16);
        let open = action(t.show_log, Kind::Secondary, theme::MEDIUM);
        let open = open.on_press(Message::ConnectionLog);
        let log = entry(p.log, Some(caption(p.log_hint).into()), open);
        let log = column![head(Icon::Document, t.connection_log), log].spacing(16);
        let right = vec![sheet(links).into(), sheet(log).into()];
        columns(is_wide, (1, 1), [vec![sheet(network).into()], right])
    }

    /// À esquerda, a versão e o que fazer com ela. À direita, o que há de novo. Os dois da mesma altura,
    /// e maiores em uma janela grande.
    fn updates(self, is_wide: bool, room: f32) -> Element<'a, Message> {
        let (t, p) = (&self.t.update, &self.t.prefs);
        let is_grand = is_wide && room >= 1250.0;
        let (cat, times, tall) = if is_grand { (150.0, 1.5, 300.0) } else { (104.0, 1.1, 236.0) };
        let is_busy = matches!(self.update, Status::Checking | Status::Downloading(..));
        let words = column![
            super::icons::named(self.home.dark, times),
            text((t.version)(version())).size(if is_grand { 16 } else { 13 }).font(fonts::MEDIUM),
            self.update_status(),
        ];
        let cat = super::loader::mascot(cat, is_busy);
        let top = row![cat, words.spacing(if is_grand { 10 } else { 7 }).width(Fill)];
        let top = top.push(self.update_button()).spacing(if is_grand { 26 } else { 12 });
        let top = container(top.align_y(Center)).center_y(Fill);
        let auto = option(t.auto, "", self.auto_update, Message::AutoUpdate);
        let below = |content| container(content).center_y(58).width(Fill);
        let edge = super::shell::line;
        let main = column![top, edge(), below(auto)].padding(Padding::from([0.0, INSIDE]).top(6));
        let art = iced::widget::svg(iced::widget::svg::Handle::from_memory(include_bytes!(
            "../../../../assets/art/riscos.svg"
        )));
        let art = art.width(190).height(140).style(theme::icon(|c| c.accent.scale_alpha(0.3)));
        let main = iced::widget::stack![container(art).width(Fill).height(Fill).clip(true), main];
        let main = container(main).padding(1).width(Fill).style(theme::branded);
        // Em uma coluna só, cada um tem a altura do que há nele.
        let main = main.height(if is_wide { tall } else { 214.0 });

        let see = row![
            text(t.see_news).size(14).font(fonts::SEMIBOLD),
            super::icons::icon(Icon::Outside, 14.0, |c| c.accent)
        ];
        let see = button(see.spacing(8).align_y(Center)).kind(Kind::Link).padding(0);
        let see = see.on_press(Message::OpenPage(NEWS));
        let news = column![head_with(Icon::Megaphone, t.news, t.news_hint), see].spacing(12);
        let clear = action(p.cache_clear, Kind::Secondary, theme::MEDIUM);
        let clear = row![
            super::icons::icon(Icon::Files, 18.0, |c| c.accent),
            text(p.cache).size(14).font(fonts::SEMIBOLD).width(Fill),
            clear.on_press(Message::AskCache(true)),
        ];
        let news = container(news).center_y(Fill);
        let side = column![news, edge(), below(clear.spacing(10).align_y(Center).into())];
        let side = side.padding(Padding::from([0.0, INSIDE]).top(6));
        let side = container(side).width(Fill).style(theme::sheet);
        let side = side.height(if is_wide { tall } else { 190.0 });
        columns(is_wide, (3, 2), [vec![main.into()], vec![side.into()]])
    }

    /// O que se sabe das versões novas. Enquanto procura ou baixa, uma barra no mesmo lugar.
    fn update_status(self) -> Element<'a, Message> {
        let t = &self.t.update;
        let (status, icon, color): (String, _, Pick) = match self.update {
            Status::Unknown => return space().height(18).into(),
            Status::Checking => {
                return container(super::loader::sweep()).center_y(18).max_width(260).into();
            }
            Status::Downloading(version, percent) => {
                let bar = progress_bar(0.0..=100.0, f32::from(*percent)).girth(4);
                let words = caption((t.downloading)(version, &percent.to_string()));
                return column![words, bar.style(theme::meter)].spacing(7).max_width(300).into();
            }
            Status::Unavailable => (t.unavailable.to_owned(), Icon::Info, |c| c.secondary),
            Status::Latest => (t.latest.to_owned(), Icon::Check, |c| c.success),
            Status::Failed => (t.failed.to_owned(), Icon::Info, |c| c.warning),
            Status::Found(version) => ((t.found)(version), Icon::Download, |c| c.fresh),
            Status::Ready(version) => ((t.ready)(version), Icon::Check, |c| c.fresh),
            Status::NotInstalled => (t.not_installed.to_owned(), Icon::Info, |c| c.danger),
        };
        let words = text(status).size(12).font(fonts::SEMIBOLD).style(theme::tinted(color));
        let line = row![super::icons::icon(icon, 16.0, color), words.width(Fill)].spacing(6);
        let is_ready = matches!(self.update, Status::Ready(_));
        let comes_back = (is_ready && self.in_call).then(|| caption(t.comes_back));
        column![line.align_y(Center)].push(comes_back).spacing(4).into()
    }

    /// O mesmo botão, no mesmo lugar e do mesmo tamanho.
    fn update_button(self) -> Element<'a, Message> {
        let t = &self.t.update;
        let (icon, label, message) = match self.update {
            Status::Ready(_) => (Icon::Refresh, t.install, Some(Message::InstallUpdate)),
            Status::Found(_) => (Icon::Download, t.get, Some(Message::DownloadUpdate)),
            Status::Downloading(..) => return action(t.getting, Kind::Primary, UPDATE).into(),
            Status::Checking => return action(t.checking, Kind::Primary, UPDATE).into(),
            _ => (Icon::Refresh, t.check, Some(Message::LookForUpdate)),
        };
        let size = (UPDATE, theme::CONTROL);
        with_icon(icon, label, (14.0, 9.0), Kind::Primary, size).on_press_maybe(message).into()
    }

    fn about(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.about, &self.t.prefs);
        let words = column![
            super::icons::name(true),
            text((self.t.update.version)(version())).size(13).font(fonts::MEDIUM),
        ];
        // A arte é escura nos dois temas.
        let over = container(words.spacing(6)).padding(INSIDE).width(Fill).height(Fill);
        let brand = iced::widget::stack![super::sheet::night(), over.style(theme::dusk)];
        let brand = container(brand).padding(1).width(Fill).height(240);
        let brand = brand.style(theme::picture_edge).into();
        let link = |icon, label: &'a str, page| {
            let line = row![
                super::icons::icon(icon, 18.0, |c| c.accent),
                text(label).size(14).font(fonts::SEMIBOLD).width(Fill),
                super::icons::icon(Icon::Outside, 15.0, |c| c.secondary),
            ];
            let line = container(line.spacing(11).align_y(Center)).center_y(Fill);
            let line = button(line).kind(Kind::Quiet).padding([0, 6]).width(Fill).height(44);
            line.on_press(Message::OpenPage(page)).into()
        };
        let links = ruled(
            [
                link(Icon::Globe, t.site, SITE),
                link(Icon::Code, t.source, SOURCE),
                link(Icon::Flag, p.report, TROUBLE),
            ],
            2.0,
        );
        let support = column![head(Icon::Outside, p.support), links].spacing(12);
        // O texto fica em um lugar só, sempre em dia: a política, no repositório.
        let license = text(t.license).size(14).font(fonts::SEMIBOLD);
        let license = column![license, caption(t.license_text)].spacing(4);
        let law = column![
            head(Icon::Document, p.law),
            link(Icon::Shield, self.t.safety.policy, POLICY),
            super::shell::line(),
            license,
        ];
        let radio = button(caption(self.t.hub.radio_credit)).kind(Kind::Quiet).padding(0);
        let radio = radio.on_press(Message::OpenPage(crate::ui::RADIO));
        let law = law.push(cfg!(feature = "aeri").then_some(radio));
        let right = vec![sheet(support).into(), sheet(law.spacing(12)).into()];
        columns(is_wide, (1, 1), [vec![brand], right])
    }

    fn look(self, is_wide: bool) -> Element<'a, Message> {
        let (t, p) = (&self.t.settings, &self.t.prefs);
        let languages = select(Language::ALL.to_vec(), Some(self.language), Message::Language);
        let themes = [
            (ThemeChoice::Dark, t.dark),
            (ThemeChoice::Light, t.light),
            (ThemeChoice::Oled, t.oled),
            (ThemeChoice::Contrast, t.contrast),
            (ThemeChoice::System, t.system),
        ];
        let themes = themes.map(|(choice, name)| {
            let tone = tone_of(choice);
            let left = if choice == ThemeChoice::System { Tone::Light } else { tone };
            let is_chosen = Some(choice) == self.theme;
            swatch((left, tone), name, is_chosen, Message::Theme(choice))
        });
        let themes = iced::widget::grid(themes)
            .columns(3)
            .spacing(10)
            .height(iced::widget::grid::Sizing::EvenlyDistribute(iced::Shrink));
        let looks = column![
            head(Icon::Palette, p.personal),
            field(t.language, languages),
            column![caption(t.theme), themes].spacing(10),
            self.palettes(),
            field(p.font, self.fonts()),
        ];
        let tray = &self.t.tray;
        let starts = option(tray.starts, tray.starts_hint, self.starts, Message::StartWithSystem);
        let to_tray =
            self.to_tray.map(|on| option(tray.option, tray.option_hint, on, Message::CloseToTray));
        let starting = ruled(std::iter::once(starts).chain(to_tray), 16.0);
        let starting = column![head(Icon::Window, p.starting), starting].spacing(16);
        let friends =
            option(t.only_friends, t.only_friends_hint, self.only_friends, Message::OnlyFriends);
        let home = column![head(Icon::Home, p.home), friends].spacing(16);
        let right = vec![sheet(starting).into(), sheet(home).into()];
        columns(is_wide, (1, 1), [vec![sheet(looks.spacing(18)).into()], right])
    }
}

impl<'a> Preferences<'a> {
    /// O Catppuccin, e as cores de um arquivo.
    fn palettes(self) -> Element<'a, Message> {
        let p = &self.t.prefs;
        let wear = |name| Message::Dress(DressMessage::Palette(name));
        let grid = |all: Vec<Element<'a, Message>>| {
            let grid = iced::widget::grid(all).columns(4).spacing(10);
            grid.height(iced::widget::grid::Sizing::EvenlyDistribute(iced::Shrink))
        };
        let flavors = FLAVORS.map(|(tone, id, name)| {
            swatch((tone, tone), name, self.palette == Some(tone), wear(id))
        });
        let own = self.scheme.map(|scheme| {
            let name = if scheme.name.is_empty() { p.own_colors } else { &scheme.name };
            let is_chosen = self.palette == Some(Tone::Own);
            container(swatch((Tone::Own, Tone::Own), name, is_chosen, wear(OWN))).width(130)
        });
        let file = |label, message| {
            let file = small(label, Kind::Secondary, 0.0).width(Fill);
            file.on_press(Message::Dress(message))
        };
        let files =
            column![file(p.scheme_in, DressMessage::Bring), file(p.scheme_out, DressMessage::Save)];
        let line = row![].push(own).push(files.spacing(8).width(Fill)).spacing(10);
        column![
            caption("Catppuccin"),
            grid(flavors.into()),
            caption(p.own_colors),
            line.align_y(Center)
        ]
        .spacing(10)
        .into()
    }

    fn fonts(self) -> Element<'a, Message> {
        let ours = Letter(String::new(), self.t.prefs.font_ours);
        let mut all = vec![ours];
        all.extend(fonts::installed().iter().map(|name| Letter(name.clone(), "")));
        // A que saiu do computador não aparece: vale a do programa.
        let now = all.iter().find(|it| it.0 == self.font).or(all.first()).cloned();
        super::widgets::long_select(all, now, |Letter(name, _)| {
            Message::Dress(DressMessage::Font(name))
        })
    }
}

/// Uma letra na lista, pelo nome dela. A do programa não tem nome salvo.
#[derive(Debug, Clone, PartialEq)]
struct Letter(String, &'static str);

impl std::fmt::Display for Letter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(if self.0.is_empty() { self.1 } else { &self.0 })
    }
}

const fn tone_of(choice: ThemeChoice) -> Tone {
    match choice {
        ThemeChoice::Dark | ThemeChoice::System => Tone::Dark,
        ThemeChoice::Light => Tone::Light,
        ThemeChoice::Oled => Tone::Oled,
        ThemeChoice::Contrast => Tone::Contrast,
    }
}

/// O que abre uma página, em destaque, com a marca de que ela é de fora.
pub fn jump<'a>(icon: Icon, label: &'a str, page: &'static str) -> Element<'a, Message> {
    let label = text(label).size(13).font(fonts::SEMIBOLD).style(theme::tinted(|c| c.accent));
    let line = row![
        super::icons::icon(icon, 15.0, |c| c.accent),
        label.wrapping(text::Wrapping::None),
        super::icons::icon(Icon::Outside, 13.0, |c| c.secondary),
    ];
    button(line.spacing(6).align_y(Center))
        .kind(Kind::Quiet)
        .padding([6, 4])
        .on_press(Message::OpenPage(page))
        .into()
}

fn chosen(list: &[DeviceChoice], id: Option<&str>) -> Option<DeviceChoice> {
    list.iter().find(|choice| choice.id.as_deref() == id).or(list.first()).cloned()
}

/// O medidor em pedaços, na mesma escala da barra de cima. O que não passa do limite fica amarelo.
#[allow(clippy::cast_precision_loss)]
fn meter<'a>(level: f32, limit: Option<f32>) -> Element<'a, Message> {
    const PARTS: usize = 40;
    let parts = (0..PARTS).map(|at| {
        let at = (at as f32 + 0.5) / PARTS as f32;
        let color: Pick = match (at <= level, limit) {
            (false, _) => |c| c.pressed,
            (true, Some(limit)) if at < limit => |c| c.warning,
            (true, _) => |c| c.success,
        };
        let part = container(space()).width(Fill).height(9);
        part.style(move |theme| container::Style {
            border: iced::border::rounded(2),
            ..theme::plain(color)(theme)
        })
        .into()
    });
    row(parts).spacing(2).into()
}

/// Um tema, em uma miniatura com as cores dele.
fn swatch<'a>(
    (side, tone): (Tone, Tone),
    name: &'a str,
    is_chosen: bool,
    message: Message,
) -> Element<'a, Message> {
    let bar = |width: f32, height: f32, color: iced::Color| {
        let bar = container(space()).width(width).height(height);
        bar.style(move |_: &iced::Theme| container::background(color))
    };
    let half = |tone: Tone, content: Element<'a, Message>, width| {
        let c = theme::colors_of(tone);
        let edge = if tone == Tone::Contrast { c.strong_edge } else { c.edge };
        container(content).padding([8, 7]).width(width).height(Fill).style(
            move |_: &iced::Theme| {
                let border = iced::border::rounded(4).width(1).color(edge);
                container::Style { border, ..container::background(c.elevated) }
            },
        )
    };
    let (left, right) = (theme::colors_of(side), theme::colors_of(tone));
    let menu = half(side, bar(18.0, 5.0, left.accent).into(), iced::Length::FillPortion(1));
    let lines = column![
        bar(30.0, 4.0, right.text),
        bar(46.0, 4.0, right.strong_edge),
        bar(32.0, 8.0, right.accent)
    ];
    let page = half(tone, lines.spacing(6).into(), iced::Length::FillPortion(3));
    let mini = container(row![menu, page].spacing(6)).padding(8).width(Fill).height(68);
    let back = if side != tone { left.edge } else { right.background };
    let mini = mini.style(move |_: &iced::Theme| container::Style {
        border: iced::border::rounded(theme::SMALL_RADIUS),
        ..container::background(back)
    });
    let check = is_chosen.then(|| {
        let check = super::icons::icon(Icon::Check, 11.0, |c| c.on_accent);
        let check = container(check).center(19).style(|theme: &iced::Theme| container::Style {
            border: iced::border::rounded(10),
            ..theme::plain(|c| c.accent)(theme)
        });
        container(check).align_right(Fill)
    });
    let name = text(name).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
    let name = if is_chosen { name.style(theme::tinted(|c| c.accent)) } else { name };
    let content = column![iced::widget::stack![mini].push(check), name].spacing(8).align_x(Center);
    let kind = if is_chosen { Kind::Selected } else { Kind::Secondary };
    let content = container(content).width(Fill).padding(Padding::from([7, 7]).bottom(10));
    button(content).kind(kind).padding(0).width(Fill).on_press(message).into()
}
