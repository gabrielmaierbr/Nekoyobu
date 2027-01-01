//! Lista de amigos, à direita, e a conversa com cada um no mesmo lugar.

use std::collections::HashMap;

use iced::widget::image::{Handle, Image};
use iced::widget::{column, container, row, space, stack, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_i18n::Texts;
use nekoyobu_network::{Listening, Mood, Player, Playing, PublicKey};
use nekoyobu_storage::{Bond, Folder, Friend, KnownPerson};

use super::button::{button, mark};
use super::call::hinted;
use super::chat::ChatView;
use super::fonts;
use super::glow::{Place, glow};
use super::icons::Icon;
use super::marquee::marquee;
use super::menu::{Item, Target, spot, with_menu};
use super::peek::{Whom, peek};
use super::theme::{self, Kind, Pick, Voice};
use super::widgets::{
    action, avatar, caption, card, footer, input, quiet, scroll, shorten, small, title, with_count,
};
use crate::app::{Message, ProfileMessage, mood_name, to_friend};
use crate::friends::{Circle, Doubt, Live, Naming, Part, Trouble};
use crate::past::Past;
use crate::people::is_checked;
use crate::portraits::Portraits;

/// O mesmo dos painéis da chamada.
pub const PANEL: f32 = 300.0;
const FACE: f32 = 36.0;
/// O máximo de uma imagem na conversa do meio da tela.
const LARGE: f32 = 400.0;
pub const FOLDER_FIELD: &str = "pasta";
pub const NEW_FRIEND: &str = "amigo-novo";
/// Aceitar e Recusar, lado a lado.
pub const ANSWER: f32 = 126.0;

/// Silenciar as mensagens de alguém, ou trazê-las de volta.
pub fn quiet_item<'a>(t: &'a Texts, circle: &Circle, key: PublicKey) -> Item<'a> {
    if circle.quiet.contains(&key) {
        Item::Action(t.friends.unquiet, send(FriendsMessage::Quiet(key, None)))
    } else {
        Item::More(t.friends.quiet, Target::Quiet(key))
    }
}

/// Escrever a esta pessoa, logo abaixo do nome dela. `in_call`: ao lado da chamada, sem sair dela.
pub fn talk_item<'a>(t: &'a Texts, key: PublicKey, in_call: bool) -> Item<'a> {
    let open = if in_call { FriendsMessage::Aside(key) } else { FriendsMessage::Expand(key) };
    Item::Action(t.friends.talk, send(open))
}

/// Dizer que o ID desta pessoa é mesmo o dela, ou voltar atrás.
pub fn check_item<'a>(t: &'a Texts, people: &[KnownPerson], key: PublicKey) -> Item<'a> {
    let is_checked = is_checked(people, key);
    let label = if is_checked { t.room.uncheck } else { t.room.check };
    Item::Action(label, Message::Checked(key, !is_checked))
}

/// O pedido de amizade no meio da tela. Um clique fora deixa para depois.
pub fn request<'a>(
    t: &'a Texts,
    (index, friend): (usize, &'a Friend),
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let f = &t.friends;
    let answer = |yes| send(FriendsMessage::Answer(friend.code.clone(), yes));
    let words = column![
        text(shorten(&friend.name, 26)).size(18).font(fonts::BOLD),
        quiet(f.wants),
        caption(nekoyobu_network::shown_code(&friend.code))
    ]
    .spacing(3);
    let who = row![avatar(&friend.name, index + 1, 64.0, Voice::Quiet, None), words.width(Fill)];
    let buttons = footer(
        action(f.refuse, Kind::Secondary, theme::MEDIUM).on_press(answer(false)),
        action(f.accept, Kind::Primary, theme::MEDIUM).on_press(answer(true)),
    );
    let content = column![who.spacing(14).align_y(Center), buttons].spacing(20);
    let later = send(FriendsMessage::Later(friend.code.clone()));
    super::dialog::over(frost, card(content).max_width(400), Some(later))
}

#[derive(Debug, Clone)]
pub enum FriendsMessage {
    /// O ID que a pessoa está escrevendo.
    Draft(String),
    Add,
    /// Abre ou fecha o campo do ID.
    Adding(bool),
    /// Procura alguém na lista.
    Seek(String),
    /// Recolhe ou abre uma parte dela.
    Shut(Part, bool),
    /// Leva a conversa para o lado da chamada.
    Aside(PublicKey),
    /// Atende os amigos neste computador, no lugar do outro.
    UseHere,
    /// Alguém de um servidor.
    AddKey(PublicKey),
    CopyId,
    /// Aceita ou recusa o pedido de quem tem este ID.
    Answer(String, bool),
    /// Mostra o pedido de quem tem este ID, para responder.
    Consider(String),
    /// Responde depois, pela lista.
    Later(String),
    /// Abre a conversa, no lugar da lista.
    Open(PublicKey),
    /// Abre a conversa no meio da tela inicial.
    Expand(PublicKey),
    Close,
    /// Pergunta antes de algo sem volta, ou desiste.
    Ask(Option<(String, Doubt)>),
    Remove(String),
    Block(String),
    Report(PublicKey),
    /// Apaga a conversa deste computador.
    Erase(String),
    Erased(bool),
    /// As conversas de antes, da conta com esta chave.
    Recalled(PublicKey, HashMap<PublicKey, Past>),
    /// Chama para a sala em que estou.
    Invite(PublicKey),
    /// Chama para falar agora, em uma sala nova se eu não estiver em uma.
    Call(PublicKey),
    /// Silencia as mensagens por tantos segundos, ou as traz de volta.
    Quiet(PublicKey, Option<u64>),
    /// Prende no alto da lista, ou solta.
    Pin(PublicKey, bool),
    /// Avisar quando ele ficar online.
    Tell(PublicKey, bool),
    /// Põe em uma pasta, pelo nome dela, ou tira.
    File(PublicKey, Option<String>),
    /// Pergunta o nome de uma pasta, nova ou não, ou desiste.
    Name(Option<Naming>),
    FolderName(String),
    SaveFolder,
    /// Abre ou fecha esta pasta.
    Fold(usize),
    /// Quem está nela continua na lista.
    DropFolder(usize),
    /// Liga ou desliga a lista.
    Enable(bool),
}

fn send(message: FriendsMessage) -> Message {
    Message::Friends(message)
}

#[derive(Clone, Copy)]
pub struct FriendsView<'a> {
    pub t: &'a Texts,
    pub is_on: bool,
    /// O meu ID.
    pub code: Option<&'a str>,
    pub portraits: &'a Portraits,
    pub friends: &'a [Friend],
    pub folders: &'a [Folder],
    pub people: &'a [KnownPerson],
    pub circle: &'a Circle,
    /// Estou em uma sala, e dá para chamar alguém.
    pub can_invite: bool,
    /// Quem está nela comigo: não há por que chamar.
    pub here: &'a [nekoyobu_network::Person],
    /// Outro computador meu atende os amigos.
    pub elsewhere: bool,
}

/// O meu ID em destaque, e o botão que o copia.
pub fn id_line<'a>(
    t: &'a Texts,
    code: &'a str,
    copied: Option<std::time::Instant>,
    side: f32,
) -> Element<'a, Message> {
    let f = &t.friends;
    let code = text(code).size(14).font(fonts::BOLD).style(theme::tinted(|c| c.accent));
    let words = column![caption(f.your_id), code.wrapping(text::Wrapping::None)].spacing(2);
    let copy = super::done::done(Icon::Copy, copied, f.copy, side, send(FriendsMessage::CopyId));
    row![words.width(Fill), copy].spacing(8).align_y(Center).into()
}

/// O nome de uma pasta, no meio da tela.
pub fn naming<'a>(
    t: &'a Texts,
    naming: &'a Naming,
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let f = &t.friends;
    let name = naming.name.trim();
    let is_new = !name.is_empty() && naming.old.as_deref() != Some(name);
    let ready = is_new.then(|| send(FriendsMessage::SaveFolder));
    let field = input(f.folder_name, &naming.name, |name| send(FriendsMessage::FolderName(name)))
        .id(FOLDER_FIELD)
        .on_submit_maybe(ready.clone());
    let head = if naming.old.is_some() { f.folder_rename } else { f.folder_new };
    let close = send(FriendsMessage::Name(None));
    let buttons = footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(close.clone()),
        action(t.hub.save, Kind::Primary, theme::MEDIUM).on_press_maybe(ready),
    );
    let content = column![title(head), field, buttons].spacing(18);
    super::dialog::over(frost, card(content).max_width(400), Some(close))
}

/// Para o movimento saber quando a conversa é outra.
fn number(key: PublicKey) -> u64 {
    key.0.iter().fold(2, |all, it| all * 31 % 1_000_003 + u64::from(*it))
}

impl<'a> FriendsView<'a> {
    /// Mensagens por ler e pedidos de amizade à espera.
    pub fn waiting(self) -> usize {
        self.circle.unread() + wants(self.friends)
    }

    /// Já somos amigos.
    pub fn knows(self, key: PublicKey) -> bool {
        let key = key.to_string();
        self.friends.iter().any(|friend| friend.bond == Bond::Friends && friend.key == key)
    }

    /// Já está na lista, aceito ou não.
    pub fn has(self, key: PublicKey) -> bool {
        let code = nekoyobu_network::code(key);
        self.friends.iter().any(|friend| friend.code == code)
    }

    pub fn view(self) -> Element<'a, Message> {
        let open = self.circle.open.and_then(|key| Some((key, self.circle.lives.get(&key)?)));
        // Abrir e fechar uma conversa troca o que há no painel.
        let (number, content) = match open {
            _ if !self.is_on => (0, self.off()),
            Some((key, live)) => (number(key), self.talk(key, live, false)),
            None => (1, self.list(true)),
        };
        let content = super::motion::enter(number, content);
        container(content).width(PANEL).height(Fill).clip(true).style(theme::block).into()
    }

    /// A conversa no meio da tela, se houver uma.
    pub fn large(self) -> Option<PublicKey> {
        let open = self.circle.open.filter(|_| self.circle.is_large && self.is_on);
        open.filter(|key| self.circle.lives.contains_key(key))
    }

    /// Na tela inicial, ao lado das salas ou da conversa que ocupa o meio. Clicar em alguém troca o
    /// que está lá, e por isso não há outro botão para escrever.
    pub fn beside(self) -> Element<'a, Message> {
        let list = if self.is_on { self.list(false) } else { self.off() };
        let content = super::motion::enter(1_u64, list);
        container(content).width(PANEL).height(Fill).clip(true).style(theme::block).into()
    }

    /// A conversa aberta, ocupando o meio da tela.
    pub fn middle(self) -> Option<Element<'a, Message>> {
        let key = self.circle.open.filter(|_| self.is_on)?;
        let live = self.circle.lives.get(&key)?;
        let talk = super::motion::enter(number(key), self.talk(key, live, true));
        Some(container(talk).width(Fill).height(Fill).clip(true).style(theme::block).into())
    }

    fn off(self) -> Element<'a, Message> {
        let t = &self.t.friends;
        let on = action(t.switch_on, Kind::Secondary, theme::MEDIUM)
            .on_press(send(FriendsMessage::Enable(true)));
        column![title(t.title), quiet(t.off), on].spacing(16).padding(16).into()
    }

    fn live(self, friend: &Friend) -> Option<(PublicKey, &'a Live)> {
        let key = friend.key.parse().ok()?;
        Some((key, self.circle.lives.get(&key)?))
    }

    /// A foto que veio dele ou, sem ligação agora, a de um servidor em que estamos os dois, ou a última
    /// que se viu.
    pub fn photo(self, key: Option<PublicKey>, live: Option<&Live>) -> Option<&'a Handle> {
        let photo = live.and_then(|_| self.portraits.of_near(key?));
        let saved = || self.portraits.of_member(key?).or_else(|| self.portraits.of_friend(key?));
        photo.or_else(saved)
    }

    fn face(
        self,
        name: &str,
        index: usize,
        key: Option<PublicKey>,
        live: Option<&Live>,
        mood: Option<Mood>,
    ) -> Element<'a, Message> {
        let photo = self.photo(key, live);
        let face = avatar(name, index, FACE, Voice::Quiet, photo);
        let on_phone = live.is_some_and(|live| live.on_phone());
        let dot = super::widgets::mood_mark(mood, on_phone, 12.0);
        let dot = container(dot).align_right(Fill).align_bottom(Fill);
        container(stack![face, dot]).width(FACE).height(FACE).into()
    }

    /// O nome da lista, a busca e, aberto, o campo do ID de alguém novo.
    fn above(self) -> Element<'a, Message> {
        let (t, circle) = (&self.t.friends, self.circle);
        let folder = super::hubs::tool(Icon::Folder, Kind::Quiet)
            .on_press(send(FriendsMessage::Name(Some(Naming::default()))));
        // Aceso só enquanto o campo do ID está à mostra.
        let kind = if circle.adding { Kind::Selected } else { Kind::Secondary };
        let add = super::hubs::tool(Icon::Friend, kind)
            .on_press(send(FriendsMessage::Adding(!circle.adding)));
        let name = text(t.title).size(17).font(fonts::BOLD).width(Fill);
        let head = row![name, hinted(folder, t.folder_new), hinted(add, t.add_title)].spacing(6);
        let elsewhere = self.elsewhere.then(|| {
            let here = small(t.use_here, Kind::Primary, theme::SMALL);
            let here = here.on_press(send(FriendsMessage::UseHere));
            let words = text(t.elsewhere).size(13).width(Fill);
            let content = row![words, here].spacing(8).align_y(Center);
            container(content).padding(10).width(Fill).style(theme::panel)
        });
        let trouble = circle.trouble.map(|trouble| {
            caption(match trouble {
                Trouble::BadId => t.bad_id,
                Trouble::OwnId => t.own_id,
                Trouble::Already => t.already,
                Trouble::Full => t.full,
            })
            .style(theme::tinted(|c| c.warning))
        });
        // Recolhido, continua ali: a busca desce e sobe aos poucos.
        let form = {
            let ready = (!circle.draft.trim().is_empty()).then(|| send(FriendsMessage::Add));
            let field = input(t.add_hint, &circle.draft, |text| send(FriendsMessage::Draft(text)));
            let field = field.id(NEW_FRIEND).on_submit_maybe(ready.clone());
            let add = action(t.add, Kind::Primary, theme::SMALL).on_press_maybe(ready);
            let form = column![row![field, add].spacing(8)].push(trouble).spacing(6);
            let form = container(form).padding(Padding::ZERO.bottom(14));
            super::motion::fold(!circle.adding, form)
        };
        let seek =
            super::sheet::find(t.seek, &circle.seek, |text| send(FriendsMessage::Seek(text)));
        column![head.align_y(Center)]
            .push(elsewhere)
            .push(column![form, seek])
            .spacing(14)
            .padding(Padding::new(16.0).bottom(10))
            .into()
    }

    /// `has_talk`: ao lado de cada um, o botão que abre a conversa aqui mesmo.
    fn list(self, has_talk: bool) -> Element<'a, Message> {
        let t = &self.t.friends;
        let circle = self.circle;
        let edge = || container(space()).width(Fill).height(1).style(theme::plain(|c| c.edge));

        // Com um nome procurado, só quem o tem, e tudo aberto.
        let wanted = crate::emoji::flat(circle.seek.trim());
        let is_seeking = !wanted.is_empty();
        let fits = |friend: &Friend| {
            !is_seeking
                || crate::emoji::flat(&friend.name).contains(&wanted)
                || crate::emoji::flat(nekoyobu_network::shown_code(&friend.code)).contains(&wanted)
        };
        let all = || self.friends.iter().enumerate().filter(|(_, friend)| fits(friend));
        let with = |bond| all().filter(move |(_, friend)| friend.bond == bond);
        let wants: Vec<_> =
            with(Bond::Wants).map(|(index, friend)| self.wants(index, friend)).collect();
        let asked: Vec<_> =
            with(Bond::Asked).map(|(_, friend)| self.asked(friend, has_talk)).collect();
        let is_online =
            |friend: &Friend| self.live(friend).is_some_and(|(_, live)| live.is_online());
        // Os de cada parte, quem está aberto primeiro e, entre iguais, pelo nome.
        let sorted = |wants: &dyn Fn(&Friend) -> bool| {
            let mut some: Vec<_> = with(Bond::Friends).filter(|(_, it)| wants(it)).collect();
            some.sort_by_key(|(_, it)| (!is_online(it), crate::emoji::flat(&it.name)));
            some
        };
        let shown = |some: Vec<(usize, &'a Friend)>| -> Vec<_> {
            some.into_iter().map(|(index, friend)| self.friend(index, friend, has_talk)).collect()
        };
        // Um fixado aparece uma vez só, no alto, mesmo que esteja em uma pasta.
        let is_loose =
            |it: &Friend| !it.pinned && self.folders.iter().all(|folder| folder.name != it.folder);
        let requests: Vec<_> = wants.into_iter().chain(asked).collect();
        let pinned = shown(sorted(&|it| it.pinned));
        let online = shown(sorted(&|it| is_loose(it) && is_online(it)));
        let offline = shown(sorted(&|it| is_loose(it) && !is_online(it)));
        let is_empty = |rows: &[Element<'a, Message>]| rows.is_empty();
        let mut found = !is_empty(&requests) || !is_empty(&pinned);
        found |= !is_empty(&online) || !is_empty(&offline);
        let below = |is_shut: bool, rows: Vec<Element<'a, Message>>| {
            let rows = container(column(rows).spacing(2)).padding(Padding::ZERO.top(4));
            super::motion::fold(is_shut, rows)
        };
        let part = |name: &'a str, part: Part, rows: Vec<Element<'a, Message>>| {
            (!rows.is_empty()).then(|| {
                let is_shut = !is_seeking && circle.shut.contains(&part);
                let press = send(FriendsMessage::Shut(part, !is_shut));
                let head = format!("{name} · {}", rows.len());
                column![super::sheet::folding(head, is_shut, press), below(is_shut, rows)]
            })
        };
        let mut folders = Vec::new();
        for (index, folder) in self.folders.iter().enumerate() {
            let inside = sorted(&|it| !it.pinned && it.folder == folder.name);
            if is_seeking && inside.is_empty() {
                continue;
            }
            found |= !inside.is_empty();
            let open = inside.iter().filter(|(_, it)| is_online(it)).count();
            let head = format!("{} · {open}/{}", folder.name, inside.len());
            let is_shut = !is_seeking && folder.folded;
            let line = super::sheet::folding(head, is_shut, send(FriendsMessage::Fold(index)));
            let line = spot(line, Target::Folder(index));
            folders.push(column![line, below(is_shut, shown(inside))].into());
        }
        let list = column![].push(part(t.requests, Part::Requests, requests));
        let list = list.push(part(t.pinned, Part::Pinned, pinned)).extend(folders);
        let list = list.push(part(t.online, Part::Online, online));
        let list = list.push(part(t.offline, Part::Offline, offline)).spacing(12);
        let has_none = self.friends.iter().all(|friend| friend.bond == Bond::Refused);
        let none = if has_none { Some(t.none) } else { (!found).then_some(t.nobody) };
        let list = list.push(none.map(|words| container(quiet(words)).padding([0, 8])));
        let id = self.code.map(|code| {
            let id = id_line(self.t, code, circle.copied, theme::CONTROL_SMALL);
            column![edge(), container(id).padding([12, 16])]
        });
        let list = container(scroll(container(list).padding([4, 8]))).height(Fill);
        column![self.above(), list].push(id).into()
    }

    /// Alguém quer entrar na lista.
    fn wants(self, index: usize, friend: &'a Friend) -> Element<'a, Message> {
        let t = &self.t.friends;
        let answer = |yes| send(FriendsMessage::Answer(friend.code.clone(), yes));
        let words = column![
            self.name(&friend.name),
            caption(t.wants),
            caption(nekoyobu_network::shown_code(&friend.code))
        ];
        let who = row![
            avatar(&friend.name, index + 1, FACE, Voice::Quiet, None),
            words.spacing(2).width(Fill)
        ]
        .push(self.live(friend).map(|(key, live)| {
            let count = super::widgets::count(live.talk.chat.unread);
            row![self.talk_with(key)].push(count).spacing(4).align_y(Center)
        }));
        let buttons = footer(
            small(t.refuse, Kind::Secondary, ANSWER).on_press(answer(false)),
            small(t.accept, Kind::Primary, ANSWER).on_press(answer(true)),
        );
        let content = column![who.spacing(10).align_y(Center), buttons].spacing(10);
        container(content).padding(8).width(Fill).style(theme::panel).into()
    }

    /// Pedi, e falta a pessoa aceitar.
    fn asked(self, friend: &'a Friend, has_talk: bool) -> Element<'a, Message> {
        let t = &self.t.friends;
        let has_arrived = self.circle.delivered.contains(&friend.code);
        let status = if has_arrived { t.waiting_answer } else { t.waiting_open };
        let give_up = button(iced::widget::center(mark(Icon::Close, 11.0)))
            .kind(Kind::Quiet)
            .padding(0)
            .width(theme::CONTROL_SMALL)
            .height(theme::CONTROL_SMALL)
            .on_press(send(FriendsMessage::Remove(friend.code.clone())));
        // De quem só se tem o ID, não há nome nem como escrever antes de ela aceitar.
        let name = if friend.name.is_empty() {
            nekoyobu_network::shown_code(&friend.code)
        } else {
            &friend.name
        };
        let words = column![self.name(name), caption(status)].spacing(2);
        let talk = self.live(friend).filter(|_| has_talk).map(|(key, _)| self.talk_with(key));
        row![words.width(Fill)]
            .push(talk)
            .push(hinted(give_up, self.t.actions.cancel))
            .spacing(8)
            .padding(8)
            .align_y(Center)
            .into()
    }

    fn name(self, name: &str) -> Element<'a, Message> {
        let name = text(shorten(name, 22)).size(14).font(fonts::BOLD);
        name.wrapping(text::Wrapping::None).into()
    }

    fn friend(self, index: usize, friend: &'a Friend, has_talk: bool) -> Element<'a, Message> {
        if let Some((_, doubt)) =
            self.circle.asking.as_ref().filter(|(code, _)| *code == friend.code)
        {
            return self.doubt(friend, *doubt);
        }
        let key = friend.key.parse::<PublicKey>().ok();
        let live = self.live(friend);
        let is_online = live.is_some_and(|(_, live)| live.is_online());
        let mood = live.and_then(|(_, live)| live.mood()).filter(|mood| mood.is_visible());
        let icon = live.and_then(|(key, _)| self.portraits.icon(Some(key)));
        let status = match live.and_then(|(_, live)| live.playing()) {
            Some(playing) => Some(playing_line(playing, icon, self.portraits.is_still, true)),
            None => match live.and_then(|(_, live)| live.listening()) {
                Some(tune) => Some(tune_line(tune, self.portraits.is_still)),
                None => {
                    let phrase = live.and_then(|(_, live)| live.phrase());
                    // Estar online ou fora já diz o nome do grupo, e a cor ao lado da foto.
                    let mood = mood.filter(|mood| *mood != Mood::Online);
                    let mood = || mood.map(|mood| mood_line(self.t, Some(mood), ""));
                    phrase.map(|it| phrase_line(it, 28)).or_else(mood)
                }
            },
        };
        let unread = live.map_or(0, |(_, live)| live.talk.chat.unread);
        let unread = super::widgets::count(unread);
        let name = text(shorten(&friend.name, 22)).size(14).font(fonts::BOLD);
        let is_open = key.is_some() && key == self.large();
        let color: Pick = match (is_open, is_online) {
            (true, _) => |c| c.accent,
            (_, true) => |c| c.text,
            _ => |c| c.secondary,
        };
        let name = name.wrapping(text::Wrapping::None).style(theme::tinted(color));
        let quiet = key.filter(|key| self.circle.quiet.contains(key));
        let quiet = quiet.map(|_| super::icons::icon(Icon::BellOff, 14.0, |c| c.secondary));
        // O que há por ler fica na linha do nome: ao lado das duas, empurraria o tempo de jogo só de alguns.
        let head = row![container(name).width(Fill).clip(true)].push(quiet).push(unread);
        let words = column![head.spacing(6).align_y(Center)].push(status).spacing(1).width(Fill);
        let face = self.face(&friend.name, index + 1, key, live.map(|(_, live)| live), mood);
        let content = row![face, words].spacing(10).align_y(Center);
        // O perfil fica no botão direito. De quem ainda não há conversa, só há o perfil.
        let open = key.map(|key| match live {
            Some(_) => send(FriendsMessage::Expand(key)),
            None => Message::Profile(ProfileMessage::Open(key)),
        });
        let talk = live.filter(|_| has_talk).map(|(key, _)| self.talk_with(key));
        let invite = live.filter(|(key, _)| is_online && self.is_missing(*key));
        let invite = invite.map(|(key, _)| self.invite(key));
        // Os botões ficam sobre a linha, que tem sempre a mesma largura, escolhida ou não.
        // De quem já está na sala não há o que chamar, mas o lugar do botão continua: o que há dentro alinha.
        let is_kept = invite.is_some() || (self.can_invite && is_online);
        let over = u8::from(talk.is_some()) + u8::from(is_kept);
        let taken = f32::from(over) * (theme::CONTROL_SMALL + 4.0);
        let entry = button(container(content).center_y(Fill))
            .kind(if is_open { Kind::Selected } else { Kind::Quiet })
            .padding(Padding::from([0, 8]).right(8.0 + taken))
            .width(Fill)
            .height(52)
            .on_press_maybe(open);
        let light = key.and_then(|key| self.circle.lights.of(Place::Friend(key)));
        let entry = glow(entry, light);
        let entry = match live {
            Some((key, _)) => spot(entry, Target::Friend(key)),
            None => entry,
        };
        let entry = match key {
            Some(key) => peek(entry, Whom::Key(key)),
            None => entry,
        };
        let buttons = (over > 0).then(|| {
            let buttons = row![].push(talk).push(invite).spacing(4).align_y(Center);
            container(buttons).padding([0, 8]).align_right(Fill).center_y(Fill)
        });
        iced::widget::stack![entry].push(buttons).into()
    }

    fn talk_with(self, key: PublicKey) -> Element<'a, Message> {
        let talk = button(iced::widget::center(mark(Icon::Chat, 16.0)))
            .kind(Kind::Quiet)
            .padding(0)
            .width(theme::CONTROL_SMALL)
            .height(theme::CONTROL_SMALL)
            .on_press(send(FriendsMessage::Open(key)));
        hinted(talk, self.t.friends.message)
    }

    /// Dá para chamar esta pessoa para a sala em que estou, e ela ainda não está lá.
    fn is_missing(self, key: PublicKey) -> bool {
        self.can_invite && self.here.iter().all(|person| person.identity != Some(key))
    }

    fn invite(self, key: PublicKey) -> Element<'a, Message> {
        let invite = button(iced::widget::center(mark(Icon::Friend, 16.0)))
            .kind(Kind::Open)
            .padding(0)
            .width(theme::CONTROL_SMALL)
            .height(theme::CONTROL_SMALL)
            .on_press(send(FriendsMessage::Invite(key)));
        hinted(invite, self.t.friends.invite)
    }

    /// Remover ou bloquear, no lugar de quem é.
    fn doubt(self, friend: &'a Friend, doubt: Doubt) -> Element<'a, Message> {
        let t = &self.t.friends;
        let (name, code) = (shorten(&friend.name, 22), friend.code.clone());
        let (words, yes, message) = match doubt {
            Doubt::Remove => ((t.remove_text)(&name), t.yes_remove, FriendsMessage::Remove(code)),
            Doubt::Erase => ((t.erase_text)(&name), t.yes_erase, FriendsMessage::Erase(code)),
            Doubt::Block => {
                ((t.block_text)(&name), self.t.safety.block, FriendsMessage::Block(code))
            }
        };
        let buttons = footer(
            small(self.t.actions.cancel, Kind::Secondary, ANSWER)
                .on_press(send(FriendsMessage::Ask(None))),
            small(yes, Kind::Danger, ANSWER).on_press(send(message)),
        );
        let content = column![text(words).size(14), buttons].spacing(10);
        container(content).padding(8).width(Fill).style(theme::panel).into()
    }

    /// `is_large`: no meio da tela, com espaço para a foto de cada um.
    fn talk(self, key: PublicKey, live: &'a Live, is_large: bool) -> Element<'a, Message> {
        let t = &self.t.friends;
        let hex = key.to_string();
        let index = self.friends.iter().position(|friend| friend.key == hex).unwrap_or(0);
        let friend = self.friends.iter().find(|friend| friend.key == hex);
        let stranger = self.circle.stranger.as_ref().map_or("", |(_, name)| name.as_str());
        let name = friend.map_or(stranger, |friend| friend.name.as_str());
        let is_online = live.is_online();
        // Quem está fora se vê pelo status. Só se diz o que enviar faz além de enviar.
        let (away, besides) = match friend.map(|friend| friend.bond) {
            Some(Bond::Friends) => (t.offline, None),
            Some(Bond::Asked) => (t.waiting_answer, None),
            Some(Bond::Wants) => (t.wants, None),
            _ => (t.stranger, Some(t.talk_stranger)),
        };
        let mood = live.mood().filter(|mood| mood.is_visible());
        let status = match live.playing() {
            Some(playing) => playing_line(
                playing,
                self.portraits.icon(Some(key)),
                self.portraits.is_still,
                false,
            ),
            None => {
                let phrase = live.phrase().map(|it| phrase_line(it, 28));
                phrase.unwrap_or_else(|| mood_line(self.t, mood, away))
            }
        };
        let back = button(iced::widget::center(mark(Icon::Back, 16.0)))
            .kind(Kind::Quiet)
            .padding(0)
            .width(theme::CONTROL_SMALL)
            .height(theme::CONTROL_SMALL)
            .on_press(send(FriendsMessage::Close));
        let who = row![
            self.face(name, index + 1, Some(key), Some(live), mood),
            column![self.name(name), status].spacing(1).width(Fill),
        ];
        let who = with_menu(who.spacing(10).align_y(Center), Target::Friend(key));
        let who = peek(who, Whom::Key(key));
        let invite = (is_online && self.is_missing(key)).then(|| self.invite(key));
        let expand = (!is_large).then(|| {
            let expand = button(iced::widget::center(mark(Icon::Expand, 15.0)))
                .kind(Kind::Quiet)
                .padding(0)
                .width(theme::CONTROL_SMALL)
                .height(theme::CONTROL_SMALL)
                .on_press(send(FriendsMessage::Expand(key)));
            hinted(expand, self.t.hub.open_chat)
        });
        // De volta ao lado da chamada, quando há uma.
        let aside = (is_large && self.can_invite).then(|| {
            let size = (theme::MEDIUM, theme::CONTROL_SMALL);
            super::widgets::with_icon(Icon::Aside, t.aside, (13.0, 8.0), Kind::Secondary, size)
                .on_press(send(FriendsMessage::Aside(key)))
        });
        let head = row![back, who].push(invite).push(aside).push(expand).spacing(6);
        let head = head.padding([10, 6]).align_y(Center);
        let edge = container(space()).width(Fill).height(1).style(theme::plain(|c| c.edge));
        let chat = ChatView {
            t: self.t,
            chat: &live.talk.chat,
            snapshot: &live.snapshot,
            showing: live.talk.showing.as_ref(),
            wish: super::menu::Wish::Friend(key),
            friend: Some(name),
            can_wait: true,
            besides,
            width: if is_large { LARGE } else { super::files::WIDTH },
            members: &[],
            dark: true,
            is_large,
            friend_face: Some((name, index + 1, self.photo(Some(key), Some(live)))),
            portraits: None,
        };
        let chat = chat.view().map(move |message| to_friend(key, message));
        // Falta só isto para conversar.
        let trust = (live.is_apart && !is_checked(self.people, key)).then(|| {
            let trust = action(self.t.room.check, Kind::Open, theme::LARGE);
            container(trust.on_press(Message::Checked(key, true))).center_x(Fill).padding([8, 10])
        });
        column![head, edge].push(trust).push(chat).into()
    }
}

/// Como alguém aparece, com a cor de cada status. `away` quando está fora.
pub fn mood_line<'a>(t: &'a Texts, mood: Option<Mood>, away: &'a str) -> Element<'a, Message> {
    match mood {
        Some(mood) => {
            let color = theme::mood_color(Some(mood));
            caption(mood_name(t, mood)).style(theme::tinted(color)).into()
        }
        None => caption(away).into(),
    }
}

/// A frase do perfil, no lugar do status: a cor dele já está ao lado da foto.
pub fn phrase_line<'a>(phrase: &str, letters: usize) -> Element<'a, Message> {
    caption(shorten(phrase, letters)).wrapping(text::Wrapping::None).into()
}

/// A faixa que ele ouve, em uma linha.
pub fn tune_line<'a>(tune: &Listening, is_still: bool) -> Element<'a, Message> {
    let name = marquee(tune.title.clone(), active, is_still);
    row![player_mark(tune.player, 12.0), name].spacing(6).align_y(Center).into()
}

/// O programa em que se ouve, na cor dele.
pub fn player_mark<'a>(player: Player, size: f32) -> Element<'a, Message> {
    let (icon, color): (_, Pick) = match player {
        Player::Spotify => (Icon::Spotify, |c| c.success),
        Player::YouTube => (Icon::YtMusic, |c| c.danger),
    };
    super::icons::icon(icon, size, color).into()
}

/// Há quanto tempo se joga, sem contar os segundos.
pub fn played(playing: &Playing) -> String {
    let minutes = playing.since.elapsed().as_secs() / 60;
    match (minutes / 60, minutes % 60) {
        (0, minutes) => format!("{} min", minutes.max(1)),
        (hours, 0) => format!("{hours} h"),
        (hours, minutes) => format!("{hours} h {minutes} min"),
    }
}

/// O ícone do jogo. De quem está em uma versão antiga, ou em um jogo sem um, o controle.
pub fn game_mark<'a>(icon: Option<&Handle>, size: f32, usual: Pick) -> Element<'a, Message> {
    match icon {
        Some(icon) => Image::new(icon.clone()).width(size).height(size).into(),
        None => super::icons::icon(Icon::Game, size, usual).into(),
    }
}

/// O nome do que se joga ou se ouve, em uma linha pequena.
fn active<'a>(words: iced::widget::Text<'a, iced::Theme>) -> iced::widget::Text<'a, iced::Theme> {
    words.size(12).font(fonts::MEDIUM).style(theme::tinted(|c| c.success))
}

/// O jogo aberto e o tempo, que aparece sempre inteiro. O nome fica com o resto da linha, e anda até o fim
/// se não couber nele. `is_listed`: em uma lista, os tempos ficam um embaixo do outro, encostados na direita.
pub fn playing_line<'a>(
    playing: &Playing,
    icon: Option<&Handle>,
    is_still: bool,
    is_listed: bool,
) -> Element<'a, Message> {
    let name = marquee(playing.name.clone(), active, is_still);
    let name = if is_listed { container(name).width(Fill).into() } else { name };
    let time = caption(played(playing)).wrapping(text::Wrapping::None);
    let size = if icon.is_some() { 16.0 } else { 13.0 };
    row![game_mark(icon, size, |c| c.success), name, time].spacing(6).align_y(Center).into()
}

/// Quantos pedidos de amizade esperam a minha resposta.
pub fn wants(friends: &[Friend]) -> usize {
    friends.iter().filter(|friend| friend.bond == Bond::Wants).count()
}

/// O botão que abre a lista durante uma chamada. Fica rosa quando há algo por ler ou responder, e
/// diz quanto.
pub fn toggle<'a>(
    t: &'a Texts,
    waiting: usize,
    is_open: bool,
    is_named: bool,
    open: Message,
) -> Element<'a, Message> {
    let title = t.friends.title;
    let kind = match (is_open, waiting) {
        (true, _) => Kind::Selected,
        (false, 0) => Kind::Secondary,
        (false, _) => Kind::Primary,
    };
    if is_named {
        let count = super::widgets::count(waiting);
        let size = (theme::SMALL, theme::CONTROL_SMALL);
        return with_count(Icon::Friend, title, count, kind, size).on_press(open).into();
    }
    let button = button(iced::widget::center(mark(Icon::Friend, 16.0)))
        .kind(kind)
        .padding(0)
        .width(theme::CONTROL_SMALL)
        .height(theme::CONTROL_SMALL)
        .on_press(open);
    // Sem lugar para o nome, o número fica no canto, quase todo para fora.
    let button: Element<'a, Message> = if waiting == 0 {
        button.into()
    } else {
        let words = if waiting > 99 { "99+".to_owned() } else { waiting.to_string() };
        #[allow(clippy::cast_precision_loss)]
        let wide = words.len() as f32 * 6.0 + 14.0;
        let words = text(words).size(11).font(fonts::BOLD).wrapping(text::Wrapping::None);
        let count = container(words).center_x(wide).center_y(20).style(theme::outside);
        super::pin::pin(button, count, -9.0, true)
    };
    super::hint::hint(button, title, super::hint::Side::Below)
}
