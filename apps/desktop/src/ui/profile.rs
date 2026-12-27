//! A prévia do perfil de alguém: a imagem larga, a foto, quem é e o que dá para fazer.

use iced::widget::image::{Handle, Image};
use iced::widget::{column, container, row, space, stack, text};
use iced::{Center, ContentFit, Element, Fill, Padding, Shrink, border};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{Award, Listening, Mood, PeerId, Player, Playing, PublicKey, shown_id};
use nekoyobu_storage::Bond;

use super::button::button;
use super::fonts;
use super::friends::{FriendsMessage, game_mark, mood_line, played, player_mark};
use super::icons::{self, Icon};
use super::marquee::marquee;
use super::menu::{Menu, Target};
use super::theme::{self, Kind, Voice};
use super::widgets::{action, avatar, caption, rolling, shorten};
use crate::app::{Message, ProfileMessage, mood_name};
use crate::portraits::Shape;

const WIDTH: f32 = 340.0;
const FACE: f32 = 84.0;
/// O contorno que separa a foto da imagem de trás.
const RING: f32 = 4.0;
/// Quanto da foto fica por cima da imagem larga.
const RAISED: f32 = 48.0;
const PADDING: f32 = 18.0;
/// A mais, embaixo da imagem larga, para a frase caber em duas linhas.
const GAP: f32 = 6.0;

/// Um servidor em que nós dois estamos.
#[derive(Debug, Clone)]
pub struct Place<'a> {
    pub server: &'a str,
    pub role: Option<&'a str>,
    /// Nome e cor.
    pub grades: Vec<(&'a str, u8)>,
}

#[derive(Debug, Clone)]
pub struct Profile<'a> {
    pub t: &'a Texts,
    pub key: PublicKey,
    pub name: String,
    /// A cor das iniciais.
    pub index: usize,
    pub photo: Option<&'a Handle>,
    pub banner: Option<&'a Handle>,
    /// Em volta da foto.
    pub effect: Option<&'a Handle>,
    pub is_me: bool,
    /// Marcado assim no servidor por onde cheguei a ele: não se pede amizade a um bot.
    pub is_bot: bool,
    /// Está transmitindo na chamada em que estou, e se já assisto.
    pub screen: Option<(PeerId, bool)>,
    /// Transmite em um canal de voz em que não estou.
    pub is_live: bool,
    /// A imagem parada do que transmite em um canal de voz.
    pub glimpse: Option<&'a Handle>,
    /// Como aparece. `None` para quem está fora.
    pub mood: Option<Mood>,
    /// O jogo aberto, e o ícone dele.
    pub playing: Option<(&'a Playing, Option<&'a Handle>)>,
    /// O que ouve no Spotify, e a capa.
    pub listening: Option<(&'a Listening, Option<&'a Handle>)>,
    /// O que ela escreveu no perfil.
    pub phrase: Option<&'a str>,
    pub places: Vec<Place<'a>>,
    pub medals: Vec<Award>,
    /// O que há entre nós na lista de amigos.
    pub bond: Option<Bond>,
    /// A lista de amigos está ligada.
    pub has_friends: bool,
    pub is_blocked: bool,
    pub copied: Option<std::time::Instant>,
    /// Com outro programa na frente, nada anda.
    pub is_still: bool,
}

const fn send(message: ProfileMessage) -> Message {
    Message::Profile(message)
}

/// A imagem larga ou, sem ela, a cor das iniciais.
pub fn banner<'a>(
    picture: Option<&Handle>,
    index: usize,
    corners: border::Radius,
) -> Element<'a, Message> {
    match picture {
        Some(picture) => Image::new(picture.clone())
            .width(Fill)
            .height(Fill)
            .content_fit(ContentFit::Cover)
            // Só em cima, o Iced arredonda embaixo.
            .border_radius(corners.top_left)
            .into(),
        None => {
            container(space()).width(Fill).height(Fill).style(theme::cover(index, corners)).into()
        }
    }
}

/// Minutos e segundos.
fn clock(time: std::time::Duration) -> String {
    let seconds = time.as_secs();
    match (seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, minutes, seconds) => format!("{minutes}:{seconds:02}"),
        (hours, minutes, seconds) => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// O que alguém ouve: a capa, a faixa e em que ponto dela está. O que não cabe anda até o fim.
fn tune<'a>(
    t: &'a Texts,
    tune: &'a Listening,
    cover: Option<&'a Handle>,
    is_still: bool,
) -> Element<'a, Message> {
    const COVER: f32 = 52.0;
    let cover: Element<'a, Message> = match cover {
        Some(cover) => Image::new(cover.clone())
            .width(COVER)
            .height(COVER)
            .content_fit(ContentFit::Cover)
            .border_radius(theme::RADIUS - 3.0)
            .into(),
        None => {
            let mark = icons::icon(Icon::Music, 20.0, |c| c.secondary);
            container(mark).center(COVER).style(theme::inset).into()
        }
    };
    let by = [tune.artist.as_str(), tune.album.as_str()];
    let by = by.map(|it| {
        let line = || {
            let style = |it: iced::widget::Text<'a, iced::Theme>| {
                it.size(12).style(theme::tinted(|c| c.secondary))
            };
            marquee(it.to_owned(), style, is_still)
        };
        (!it.is_empty()).then(line)
    });
    let [artist, album] = by;
    let title = |it: iced::widget::Text<'a, iced::Theme>| it.size(13).font(fonts::BOLD);
    let title = marquee(tune.title.clone(), title, is_still);
    let words = column![title].push(artist).push(album);
    let head = row![cover, container(words.spacing(1)).width(Fill)];
    let at = tune.at();
    // Sem saber quanto dura, a barra não diria nada.
    let bar = (!tune.length.is_zero()).then(|| {
        let part = at.as_secs_f32() / tune.length.as_secs_f32();
        let bar = iced::widget::progress_bar(0.0..=1.0, part).girth(4).style(theme::meter);
        let time = |time| caption(clock(time)).size(11);
        row![time(at), bar, time(tune.length)].spacing(8).align_y(Center)
    });
    let name = match tune.player {
        Player::Spotify => t.friends.listening,
        Player::YouTube => t.friends.listening_youtube,
    };
    let label =
        row![player_mark(tune.player, 14.0), caption(name).style(theme::tinted(|c| c.success))];
    let label = label.spacing(6).align_y(Center);
    let all = column![label, head.spacing(10).align_y(Center)].push(bar).spacing(8);
    container(all).padding(10).width(Fill).style(theme::inset).into()
}

/// O jogo aberto, em uma linha: qual é, à esquerda, e há quanto tempo, à direita.
fn game<'a>(playing: &Playing, icon: Option<&Handle>, is_still: bool) -> Element<'a, Message> {
    let style = |it: iced::widget::Text<'a, iced::Theme>| it.size(13).font(fonts::BOLD);
    let name = container(marquee(playing.name.clone(), style, is_still)).width(Fill);
    let time = caption(played(playing)).wrapping(text::Wrapping::None);
    let clock = icons::icon(Icon::Clock, 12.0, |c| c.secondary);
    let time = row![clock, time].spacing(5).align_y(Center);
    row![game_mark(icon, 18.0, |c| c.success), name, time].spacing(9).align_y(Center).into()
}

/// Mudar o meu perfil.
fn pencil<'a>(t: &'a Texts, message: Message) -> Element<'a, Message> {
    let pencil = super::hubs::tool(Icon::Pencil, Kind::Secondary).on_press(message);
    super::call::hinted(pencil, t.settings.configure)
}

/// O que alguém transmite, em uma imagem parada desta largura.
pub fn glimpse<'a>(picture: &Handle, width: f32) -> Element<'a, Message> {
    let picture = iced::widget::image(picture).width(width).height(width * 9.0 / 16.0);
    container(picture.border_radius(theme::SMALL_RADIUS)).style(theme::inset).into()
}

/// A miniatura: largura, foto, altura da imagem larga e quanto a foto sobe nela.
const SMALL: f32 = 300.0;
const SMALL_FACE: f32 = 60.0;
const SMALL_WIDE: f32 = 56.0;
const SMALL_RAISED: f32 = 32.0;
/// A imagem larga cresce para o efeito em volta da foto caber.
const SMALL_AROUND: f32 = 86.0;

/// O que só aparece na minha: o status que escolhi, e onde o menu de por quanto tempo se abre.
#[derive(Debug, Clone, Copy)]
pub struct Mine {
    pub chosen: Mood,
    /// As opções de status estão à mostra.
    pub is_open: bool,
    pub at: Option<iced::Point>,
}

impl<'a> Profile<'a> {
    /// O perfil em pouco espaço: quem é, como está, o que joga e o que ouve.
    pub fn small(self, mine: Option<Mine>) -> Element<'a, Message> {
        self.card(None, mine)
    }

    /// O mesmo, aberto com um clique: dá para assistir ao que ela transmite.
    pub fn kept(self) -> Element<'a, Message> {
        let watch = self.watch();
        iced::widget::opaque(self.card(watch, None))
    }

    /// `watch` fica junto da imagem do que ela transmite.
    fn card(self, watch: Option<Element<'a, Message>>, mine: Option<Mine>) -> Element<'a, Message> {
        let top = border::Radius::default().top(theme::RADIUS - 1.0);
        let tall = if self.effect.is_some() { SMALL_AROUND } else { SMALL_WIDE };
        let wide = container(banner(self.banner, self.index, top)).width(Fill).height(tall);
        let face = avatar(&self.name, self.index, SMALL_FACE, Voice::Quiet, self.photo);
        let face = super::halo::halo(face, self.effect);
        let dot = container(space()).width(16).height(16).style(theme::dot(self.mood));
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        let face = container(stack![face, dot]).width(SMALL_FACE).height(SMALL_FACE);
        let face = container(face).padding(RING).style(theme::ring);
        // Longe da beira, ele também não é cortado de lado.
        let side = if self.effect.is_some() { 32.0 } else { 14.0 };
        let above = tall - SMALL_RAISED;
        let face = container(face).padding(Padding::ZERO.top(above).left(side - RING));
        let letters = if mine.is_some() { 16 } else { 22 };
        let name = text(shorten(&self.name, letters)).size(16).font(fonts::BOLD).line_height(1.2);
        let name = name.wrapping(text::Wrapping::None);
        let name = row![name].push(super::hubs::bot_tag(self.t, self.is_bot));
        let status = match mine {
            Some(mine) => self.status(mine),
            None => mood_line(self.t, self.mood, self.t.friends.offline),
        };
        let who = column![name.spacing(8).align_y(Center), status].spacing(1);
        // As opções abrem por cima de tudo, junto do nome, e o cartão continua do mesmo tamanho.
        let moods = mine.filter(|mine| mine.is_open).map(|mine| self.moods(mine));
        let who = super::drop::drop(who, moods, Message::ShowMoods(false));
        let who = container(who).width(Fill);
        let close = |message| Message::Chosen(Box::new(message));
        let edit = mine.map(|_| pencil(self.t, close(Message::OpenProfile)));
        let who = row![who].push(edit).align_y(Center);
        // Ao lado da foto, embaixo da imagem larga.
        let left = side + SMALL_FACE + RING + 8.0;
        let beside = Padding::ZERO.top(tall + 3.0).left(left).right(14);
        let rest = SMALL_FACE + 2.0 * RING - SMALL_RAISED;
        let wide = column![wide, space().height(rest)];
        let head = stack![wide, face, container(who).padding(beside)];

        let phrase = self.phrase.map(|phrase| text(phrase).size(12).line_height(1.2));
        let game = self.playing.map(|(playing, icon)| game(playing, icon, self.is_still));
        let medal = super::medal::chips(self.t, &self.medals);
        let tune = self.listening.map(|(it, cover)| tune(self.t, it, cover, self.is_still));
        let glimpse = self.glimpse.map(|it| glimpse(it, SMALL - 30.0));
        let has_first = medal.is_some() || phrase.is_some();
        let does = game.is_some() || tune.is_some() || glimpse.is_some() || watch.is_some();
        let edge = (has_first && does).then(super::shell::line);
        let body = column![].push(medal).push(phrase).push(edge);
        let body = body.push(game).push(glimpse).push(watch).push(tune).spacing(12);
        let body = container(body).padding(Padding::new(14.0).top(10));
        let content = rolling(column![head, super::halo::front(body)]).height(Shrink);
        container(content).width(SMALL).padding(1).style(theme::panel).into()
    }

    /// O meu status, que se abre para escolher outro.
    fn status(&self, Mine { chosen, is_open, .. }: Mine) -> Element<'a, Message> {
        let color = theme::mood_color(Some(chosen));
        let icon = if is_open { Icon::ChevronUp } else { Icon::ChevronDown };
        let name = caption(mood_name(self.t, chosen)).style(theme::tinted(color));
        let line = row![name, icons::icon(icon, 11.0, |c| c.secondary)].spacing(6);
        let line = button(line.align_y(Center)).kind(Kind::Quiet).padding(0);
        let line = line.on_press(Message::ShowMoods(!is_open));

        line.into()
    }

    /// Os status, e por quanto tempo ficar com um que não seja o de sempre.
    fn moods(&self, Mine { chosen, at, .. }: Mine) -> Element<'a, Message> {
        let item = |content: Element<'a, Message>, is_chosen| {
            button(container(content).center_y(Fill))
                .kind(if is_chosen { Kind::Selected } else { Kind::Quiet })
                .padding([0, 10])
                .width(Fill)
                .height(theme::CONTROL_SMALL)
        };
        let words = |label| {
            let label = text(label).size(13).font(fonts::SEMIBOLD);
            label.wrapping(text::Wrapping::None).width(Fill)
        };
        let moods = Mood::ALL.map(|mood| {
            let dot = container(space()).width(10).height(10).style(theme::dot(Some(mood)));
            let tick = (mood == chosen).then(|| icons::icon(Icon::Check, 13.0, |c| c.accent));
            let line = row![dot, words(mood_name(self.t, mood))].push(tick).spacing(9);
            item(line.align_y(Center).into(), mood == chosen).on_press(Message::Mood(mood)).into()
        });
        let until = (chosen != Mood::Online).then(|| {
            let menu = Message::Menu(Some(Menu { target: Target::MoodTime, at }));
            let icon = icons::icon(Icon::Clock, 12.0, |c| c.secondary);
            let line = row![icon, words(self.t.moods.how_long)].spacing(8).align_y(Center);
            item(line.into(), false).on_press(menu)
        });
        let edge = until.is_some().then(super::shell::line);
        let all = column(moods).push(edge).push(until).spacing(2);
        super::motion::enter(1_u64, container(all).padding(6).width(184).style(theme::panel))
    }

    pub fn view(self) -> Element<'a, Message> {
        let top = border::Radius::default().top(theme::RADIUS - 1.0);
        let wide = container(banner(self.banner, self.index, top));
        let wide = wide.width(Fill).height(WIDTH / Shape::Wide.ratio());
        let face = avatar(&self.name, self.index, FACE, Voice::Quiet, self.photo);
        let face = super::halo::halo(face, self.effect);
        let dot = container(space()).width(18).height(18).style(theme::dot(self.mood));
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        let face = container(stack![face, dot]).width(FACE).height(FACE);
        let face = container(face).padding(RING).style(theme::ring);
        let above = WIDTH / Shape::Wide.ratio() - RAISED;
        let face = container(face).padding(Padding::ZERO.top(above).left(PADDING - RING));
        let rest = FACE + 2.0 * RING - RAISED;
        // Ao lado da foto, na mesma altura do que sobra dela embaixo da imagem larga.
        let left = PADDING + FACE + RING + 8.0;
        let phrase = self.phrase.map(|phrase| {
            let phrase = container(text(phrase).size(13).line_height(1.2)).padding([6, 10]);
            let phrase = container(phrase.style(theme::panel)).center_y(rest + GAP);
            let place = Padding::ZERO.top(WIDTH / Shape::Wide.ratio() + 2.0).left(left);
            container(phrase).width(Fill).padding(place.right(PADDING))
        });
        let more = if phrase.is_some() { GAP } else { 0.0 };
        let head = stack![column![wide, space().height(rest + more)], face].push(phrase);
        let body = container(self.body()).padding(Padding::new(PADDING).top(10));
        let content = rolling(column![head, super::halo::front(body)]).height(Shrink);
        container(content).width(WIDTH).padding(1).style(theme::panel).into()
    }

    fn body(self) -> Element<'a, Message> {
        let f = &self.t.friends;
        let name = text(shorten(&self.name, 32)).size(20).font(fonts::BOLD);
        let name = row![name].push(super::hubs::bot_tag(self.t, self.is_bot));
        let name = name.spacing(8).align_y(Center);
        let name =
            row![name.width(Fill)].push(self.is_me.then(|| pencil(self.t, Message::OpenProfile)));
        let status = mood_line(self.t, self.mood, f.offline);
        let game = self.playing.map(|(playing, icon)| game(playing, icon, self.is_still));
        let tune = self.listening.map(|(it, cover)| tune(self.t, it, cover, self.is_still));
        let copy = send(ProfileMessage::Copy);
        let copy = super::done::done(Icon::Copy, self.copied, f.copy, theme::CONTROL_SMALL, copy);
        let code = text(shown_id(self.key)).size(14).font(fonts::BOLD);
        let id = row![caption("ID:"), code.style(theme::tinted(|c| c.accent))];
        let id = row![id.spacing(8).align_y(Center).width(Fill), copy].spacing(8).align_y(Center);
        let id = container(id).padding(12).width(Fill).style(theme::inset);
        let places = self.places.iter().map(|place| {
            let role = place.role.map(caption);
            let name = text(shorten(place.server, 28)).size(13).font(fonts::SEMIBOLD);
            let grades: Vec<_> = place
                .grades
                .iter()
                .map(|(name, color)| {
                    let name = text(shorten(name, 20)).size(12).font(fonts::SEMIBOLD);
                    name.style(theme::grade(*color)).into()
                })
                .collect();
            let grades = (!grades.is_empty()).then(|| row(grades).spacing(8).wrap());
            column![name].push(role).push(grades).spacing(1).into()
        });
        let places: Vec<_> = places.collect();
        let places = (!places.is_empty()).then(|| {
            let head = text(self.t.hub.title).size(12).font(fonts::BOLD);
            let head = head.style(theme::tinted(|c| c.secondary));
            column![head].extend(places).spacing(8)
        });
        let medal = super::medal::chips(self.t, &self.medals);
        column![column![name, status].spacing(3)]
            .push(medal)
            .push(game)
            .push(tune)
            .push(id)
            .push(places)
            .push(self.last())
            .spacing(14)
            .into()
    }

    /// Ver o que ela transmite. Em um canal em que não estou, entra nele com a imagem já aberta.
    fn watch(&self) -> Option<Element<'a, Message>> {
        let t = &self.t.share;
        let (label, kind, message) = match self.screen {
            Some((id, true)) => (t.unwatch, Kind::Secondary, ProfileMessage::Unwatch(id)),
            None if !self.is_live => return None,
            _ => (t.watch, Kind::Primary, ProfileMessage::Watch(self.key)),
        };
        Some(action(label, kind, 0.0).width(Fill).on_press(send(message)).into())
    }

    /// O que dá para fazer com esta pessoa. Escrever vale para todos.
    fn last(&self) -> Option<Element<'a, Message>> {
        let f = &self.t.friends;
        let wide = |label, kind, message| action(label, kind, 0.0).width(Fill).on_press(message);
        // O meu se muda pelo lápis.
        if self.is_me {
            return None;
        }
        let watch = self.watch();
        if !self.has_friends {
            return watch;
        }
        let add = |label| {
            let add = Message::Friends(FriendsMessage::AddKey(self.key));
            wide(label, Kind::Secondary, add).into()
        };
        let bond: Option<Element<'a, Message>> = match self.bond {
            Some(Bond::Friends) => None,
            Some(Bond::Asked) => Some(caption(f.waiting_answer).into()),
            Some(Bond::Wants) => Some(add(f.accept)),
            Some(Bond::Refused) | None => (!self.is_bot).then(|| add(f.befriend)),
        };
        // Uma ação principal só.
        let is_live = self.is_live || self.screen.is_some_and(|(_, on)| !on);
        let kind = if is_live { Kind::Secondary } else { Kind::Primary };
        let talk = wide(self.t.hub.open_chat, kind, send(ProfileMessage::Talk));
        let talk = (!self.is_blocked).then_some(talk);
        Some(column![].push(bond).push(talk).push(watch).spacing(8).into())
    }
}
