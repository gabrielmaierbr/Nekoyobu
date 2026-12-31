//! Painel do chat, ao lado do palco.

use iced::widget::image::Handle;
use iced::widget::text::Span;
use iced::widget::{
    column, container, image, mouse_area, responsive, rich_text, row, space, span, stack, text,
};
use iced::{Center, ContentFit, Element, Fill, Padding, mouse};
use nekoyobu_hub::Member;
use nekoyobu_i18n::Texts;
use nekoyobu_links::find;
use nekoyobu_network::Snapshot;

use super::button::{button, mark};
use super::call::hinted;
use super::copied::{self, Copied};
use super::cover::cover;
use super::files::Files;
use super::hint::{self, hint};
use super::icons::Icon;
use super::menu::{self, Target, Wish};
use super::theme::{self, Kind, Whose};
use super::widgets::{caption, rolling, select, title};
use super::{files, fonts, widgets};
use crate::app::Message;
use crate::chat::{Author, Chat, ChatMessage, Line, Recipient};
use crate::film::{Showing, clock};
use crate::marks::{self, Look, Piece};
use crate::mention;
use crate::preview::LinkCard;
use nekoyobu_audio::note::Recorder;

/// Para o cursor já estar no campo quando o painel abre.
pub const FIELD: &str = "mensagem";
/// O começo do “link” de um spoiler tapado. Depois vem qual deles é.
pub const HIDDEN: &str = "\0spoiler ";
/// E de um comando, que Ctrl + clique deixa escrito.
pub const COMMAND: &str = "\0comando ";
/// O do “link” de uma marca. Depois vem a chave de quem é.
const WHO: &str = "\0quem ";
/// O da conversa com um amigo, que pode estar à vista ao lado da de um servidor.
/// O começo da mensagem de um bot que diz que música começou.
const SONG: &str = "♪ ";
pub const TO_FRIEND: &str = "mensagem-amigo";

#[derive(Clone, Copy)]
pub struct ChatView<'a> {
    pub t: &'a Texts,
    pub chat: &'a Chat,
    pub snapshot: &'a Snapshot,
    pub showing: Option<&'a Showing>,
    /// De que conversa é, para os emojis e stickers voltarem a ela.
    pub wish: Wish,
    /// Entre dois amigos, o nome do outro: não há a quem mais escrever.
    pub friend: Option<&'a str>,
    /// Com o outro fora, a mensagem espera por ele.
    pub can_wait: bool,
    /// O que enviar faz além de enviar, com o nome da pessoa.
    pub besides: Option<fn(&str) -> String>,
    /// O máximo que uma imagem ou prévia ocupa.
    pub width: f32,
    /// Quem pode ser marcado com @. Vazio fora dos servidores.
    pub members: &'a [Member],
    pub dark: bool,
    /// A conversa com um amigo na página inteira: o campo tem mais botões.
    pub is_large: bool,
    /// Entre dois amigos, o nome, a cor das iniciais e a foto do outro.
    pub friend_face: Option<(&'a str, usize, Option<&'a Handle>)>,
    /// As de quem está na chamada.
    pub portraits: Option<&'a crate::portraits::Portraits>,
}

/// De cada foto ao lado do que se disse.
const FACE: f32 = 34.0;

/// O máximo que conta para o tamanho de uma fala: a conversa usa a largura toda, e a linha não fica
/// comprida demais.
pub const WIDEST: f32 = 960.0;
/// E o de cada fala, em relação a ela.
const PART: f32 = 0.78;
const PART_NARROW: f32 = 0.94;
/// Mais larga que isto, a conversa é a grande.
const BIG: f32 = 620.0;
/// Até que altura o campo cresce. Depois, rola.
const MOST_WRITTEN: f32 = 168.0;
/// O lugar da hora ao lado do que eu disse.
const TIME: f32 = 42.0;
/// Entre os balões de uma pessoa, e entre uma pessoa e outra.
pub const NEAR: f32 = 4.0;
pub const FAR: f32 = 14.0;

/// O máximo de um balão em uma conversa desta largura.
pub fn widest(width: f32) -> f32 {
    width.min(WIDEST) * if width > BIG { PART } else { PART_NARROW }
}

/// Quando foi. As desta abertura do programa só sabem a hora.
fn when(line: &Line) -> String {
    match line.since {
        Some(at) => stamp(at),
        None => {
            line.time.map_or_else(String::new, |(hour, minute)| format!("{hour:02}:{minute:02}"))
        }
    }
}

/// De hoje, só a hora. De antes, a data inteira também: a linha com o dia pode ter ficado para cima. `at` em
/// segundos desde 1970.
pub fn stamp(at: u64) -> String {
    match (day_of(at), nekoyobu_window::local_moment(at)) {
        (None, Some(it)) => format!("{:02}:{:02}", it.hour, it.minute),
        _ => super::hubs::when(at * 1000),
    }
}

/// O dia em que foi, no relógio daqui. `None` quando não se sabe: é de agora.
fn day(line: &Line) -> Option<(i64, i64, i64)> {
    day_of(line.since?)
}

/// O mesmo, de um instante em segundos. `None`: hoje.
pub fn day_of(at: u64) -> Option<(i64, i64, i64)> {
    let it = nekoyobu_window::local_moment(at)?;
    let today = nekoyobu_window::local_moment(crate::journal::now() / 1000);
    let day = (it.year, it.month, it.day);
    let is_today = today.is_some_and(|now| (now.year, now.month, now.day) == day);
    (!is_today).then_some(day)
}

/// “25 de dezembro”, e o ano quando não é o de agora.
pub fn day_name(t: &Texts, day: Option<(i64, i64, i64)>) -> String {
    let Some((year, month, day)) = day else { return t.chat.today.to_owned() };
    let months = t.chat.months.split(',').nth(usize::try_from(month - 1).unwrap_or(0));
    let name = (t.chat.day)(&day.to_string(), months.unwrap_or_default());
    let now = nekoyobu_window::local_moment(crate::journal::now() / 1000);
    if now.is_some_and(|now| now.year == year) { name } else { format!("{name}, {year}") }
}

pub fn day_line<'a>(name: String) -> Element<'a, Message> {
    let edge = || container(super::shell::line()).width(Fill);
    let name = caption(name).wrapping(text::Wrapping::None);
    row![edge(), name, edge()].spacing(16).align_y(Center).into()
}

/// Um balão. `when`: a hora, dentro dele, só no último dos meus.
pub fn bubble<'a>(
    inside: impl Into<Element<'a, Message>>,
    whose: Whose,
    (is_mine, is_last): (bool, bool),
    when: Option<String>,
    widest: f32,
    copied: Copied<'a>,
) -> Element<'a, Message> {
    copied::bubble(inside_of(inside, when, widest), (whose, is_mine, is_last), copied)
}

/// O que há em um balão, com a hora, sem a forma dele.
pub fn inside_of<'a>(
    inside: impl Into<Element<'a, Message>>,
    when: Option<String>,
    widest: f32,
) -> iced::widget::Container<'a, Message> {
    let inside: Element<'a, Message> = match when {
        Some(when) => {
            let when = caption(when).wrapping(text::Wrapping::None);
            let when = when.size(11).style(theme::tinted(|c| c.secondary));
            let inside = container(inside).max_width(widest - TIME - 38.0);
            row![inside, when].spacing(10).align_y(iced::Bottom).into()
        }
        None => inside.into(),
    };
    container(inside).padding(super::choose::INSIDE).max_width(widest)
}

fn send(message: ChatMessage) -> Message {
    Message::Chat(message)
}

impl<'a> ChatView<'a> {
    pub fn view(self) -> Element<'a, Message> {
        responsive(move |size| {
            let head = title(self.t.chat.title);
            // Em uma janela baixa, os anexos cedem lugar ao campo de escrever.
            let room = (size.height - REST).clamp(MANY, LARGEST);
            let head = self.friend.is_none().then(|| container(head).padding(16));
            column![].push(head).push(self.lines()).push(self.compose(room)).into()
        })
        .into()
    }

    pub const fn files(self) -> Files<'a> {
        let Self { t, chat, snapshot, showing, width, .. } = self;
        Files { t, chat, snapshot, showing, width }
    }

    fn lines(self) -> Element<'a, Message> {
        if self.chat.lines.is_empty() {
            let is_ours = self.friend.is_some();
            let words = if is_ours { self.t.friends.talk_empty } else { self.t.chat.empty };
            return super::sheet::nothing(Icon::Chat, None, words);
        }
        responsive(move |size| self.said(size)).into()
    }

    fn said(self, size: iced::Size) -> Element<'a, Message> {
        let all = &self.chat.lines;
        let is_big = size.width > BIG;
        let sides = if is_big { 20.0 } else { 14.0 };
        let widest = widest(size.width - 2.0 * sides - FACE - 10.0);
        let (mut groups, mut at, mut before) = (Vec::new(), 0, None);
        while let Some(first) = all.get(at) {
            let today = day(first);
            // Na chamada, tudo é de agora.
            let is_new = if at == 0 { self.friend.is_some() } else { before != Some(today) };
            groups.extend(is_new.then(|| day_line(day_name(self.t, today))));
            before = Some(today);
            let goes = |line: &&Line| line.goes_with(first) && day(line) == today;
            let rest = all[at + 1..].iter().take_while(goes).count();
            groups.push(self.group(at, &all[at..=at + rest], widest));
            at += rest + 1;
        }
        let lines = container(column(groups).spacing(FAR))
            .width(Fill)
            .padding(Padding::new(sides).top(14).bottom(10));
        // Com pouco escrito, fica embaixo, perto do campo de escrever.
        let lines = row![space().width(1).height(size.height), lines].align_y(iced::Bottom);
        // Presa embaixo: a mensagem nova aparece, a não ser que a pessoa esteja lendo acima.
        let lines = rolling(lines).anchor_bottom();
        super::motion::glide(lines.width(Fill).height(Fill))
    }

    /// O que uma pessoa disse de uma vez. Do outro, a foto, o nome e a hora no começo. Do meu, só a hora,
    /// no fim. `at` é o lugar da primeira.
    fn group(self, at: usize, lines: &'a [Line], widest: f32) -> Element<'a, Message> {
        let first = &lines[0];
        let is_mine = matches!(first.author, Author::Me(_));
        let t = &self.t.chat;
        let name = widgets::shorten(&first.name, 16);
        let is_private = first.private && self.friend.is_none();
        let copied = |line| Copied { at: self.chat.copied(line), words: self.t.room.copied };
        // O meu não precisa dizer de quem é, a não ser que seja só para alguém.
        let who = match (is_mine, is_private) {
            (true, false) => None,
            (true, true) => Some((t.private_to)(&name)),
            (false, false) => Some(name),
            (false, true) => Some((t.private_from)(&name)),
        };
        let head = who.map(|who| {
            let color: theme::Pick = if is_private { |c| c.info } else { |c| c.text };
            let who = text(who).size(13).font(fonts::BOLD).wrapping(text::Wrapping::None);
            let when = (!is_mine).then(|| caption(when(first)));
            row![who.style(theme::tinted(color))].push(when).spacing(8).align_y(Center)
        });
        let side = if is_mine { iced::Alignment::End } else { iced::Alignment::Start };
        let whose = match (is_private, is_mine) {
            (true, _) => Whose::Private,
            (_, true) => Whose::Mine,
            _ => Whose::Theirs,
        };
        let mut parts = column![].spacing(NEAR).align_x(side);
        for ((line, index), left) in lines.iter().zip(at..).zip((0..lines.len()).rev()) {
            let when = (is_mine && left == 0).then(|| when(line));
            if let Some(words) = self.line(index, line) {
                parts = parts.push(bubble(
                    words,
                    whose,
                    (is_mine, left == 0),
                    when,
                    widest,
                    copied(line),
                ));
            }
            // Um arquivo tem o próprio cartão.
            if !line.files.is_empty() {
                let files = container(self.files().cards(&line.files));
                // Os botões de um arquivo precisam da largura toda do painel estreito.
                let most = if widest > BIG * PART { widest } else { widest / PART_NARROW };
                let files = files.max_width(self.width.max(files::WIDTH * 1.1).min(most));
                // Com um texto, quem diz é o balão dele.
                let is_bare = line.text.is_empty();
                let mark = Copied { at: copied(line).at.filter(|_| is_bare), ..copied(line) };
                // Sem balão, nada diria de quem é, nem quando foi.
                let is_told = head.is_some() && index == at;
                parts = parts.push((is_bare && !is_private && !is_told).then(|| {
                    let who =
                        if is_mine { t.you.to_owned() } else { widgets::shorten(&line.name, 16) };
                    let who = text(who).size(13).font(fonts::BOLD);
                    row![who, caption(self::when(line))].spacing(8).align_y(Center)
                }));
                parts = parts.push(copied::beside(files, is_mine, mark));
            }
        }
        let parts = column![].push(head).push(parts).spacing(5).align_x(side);
        if is_mine {
            return container(parts).align_x(side).width(Fill).into();
        }
        let face = self.face(first);
        container(row![].push(face).push(parts).spacing(10)).width(Fill).into()
    }

    /// A foto de quem disse. Na chamada, com pouco lugar, também.
    fn face(self, line: &Line) -> Option<Element<'a, Message>> {
        if let Some((name, index, photo)) = self.friend_face {
            return Some(widgets::avatar(name, index, FACE, theme::Voice::Quiet, photo));
        }
        let Author::Peer(id) = line.author else { return None };
        let place = self.snapshot.people.iter().position(|it| it.id == id)?;
        let name = self.snapshot.people[place].name.as_str();
        let photo = self.portraits.and_then(|it| it.of(Some(id)));
        Some(widgets::avatar(name, place + 1, FACE, theme::Voice::Quiet, photo))
    }

    /// O texto de uma mensagem. Sem ele, só há o que dizer se ela não chegou.
    fn line(self, index: usize, line: &'a Line) -> Option<Element<'a, Message>> {
        let missing = self.chat.missing(line, self.snapshot);
        let late = (!missing.is_empty()).then(|| {
            let words = (self.t.chat.not_delivered)(&missing.join(", "));
            caption(words).style(theme::tinted(|c| c.warning))
        });
        let has_files = !line.files.is_empty();
        let has_words = !line.text.is_empty() || !has_files;
        if !has_words && late.is_none() {
            return None;
        }
        let words = has_words.then(|| self.words(index, line));
        let content = column![].push(words).push(late).spacing(3);
        let copy = send(ChatMessage::Copy(index));
        let content = mouse_area(content).on_press(copy).interaction(mouse::Interaction::Pointer);
        if has_files {
            return Some(content.into());
        }
        if let Wish::Friend(key) = self.wish {
            return Some(menu::spot(content, Target::Line(key, index)));
        }
        Some(match line.author {
            Author::Peer(id) => menu::spot(content, Target::Said(id)),
            Author::Me(_) => content.into(),
        })
    }

    /// O texto, com os links sublinhados, o que tem estilo, e a prévia do primeiro link.
    pub fn words(self, index: usize, line: &'a Line) -> Element<'a, Message> {
        if let Some(all) = crate::emoji::only(&line.text) {
            return super::picker::large(&all);
        }
        // “♪ Nome”: a música que começou, com o desenho no lugar do sinal.
        let lead = if line.text.starts_with(SONG) { SONG.len() } else { 0 };
        let song = |words: Element<'a, Message>| {
            if lead == 0 {
                return words;
            }
            let icon = super::icons::icon(Icon::Music, 15.0, |c| c.info);
            row![icon, words].spacing(8).align_y(Center).into()
        };
        let links = find(&line.text);
        let names = mention::find(&line.text, self.members, line.calls_all);
        let kept: Vec<_> =
            links.iter().cloned().chain(names.iter().map(|it| it.range.clone())).collect();
        let pieces = marks::read(&line.text, &kept);
        let is_plain = kept.is_empty() && pieces.iter().all(|it| it.look == Look::default());
        if is_plain {
            let words = text(&line.text[lead..]).size(13);
            return song(words.wrapping(text::Wrapping::WordOrGlyph).into());
        }
        let press = move |link: String| match link.strip_prefix(WHO).and_then(|it| it.parse().ok())
        {
            Some(key) => super::peek::keep(key),
            None => send(ChatMessage::Link(index, link)),
        };
        // Uma marca de uma pessoa só abre o cartão dela. A de vários com o mesmo nome, não.
        let who = |range: &std::ops::Range<usize>| {
            let mark = names.iter().find(|it| it.range == *range)?;
            <[_; 1]>::try_from(mark.who.clone()).ok().map(|[key]| format!("{WHO}{key}"))
        };
        let mut parts: Vec<Element<'a, Message>> = Vec::new();
        for pieces in pieces.chunk_by(|a, b| !a.block && !b.block) {
            if let [Piece { range, block: true, .. }] = pieces {
                let code = text(&line.text[range.clone()]).size(12).font(fonts::CODE);
                let code = code.wrapping(text::Wrapping::WordOrGlyph);
                let code = container(code).padding([8, 10]).width(Fill).style(theme::inset);
                parts.push(code.into());
                continue;
            }
            let mut spans = Vec::new();
            for piece in pieces {
                // Entre dois blocos, a quebra de linha já é o espaço entre eles.
                let mut from = piece.range.start.max(lead);
                if from >= piece.range.end {
                    continue;
                }
                let inside = |it: &std::ops::Range<usize>| {
                    it.start >= piece.range.start && it.end <= piece.range.end
                };
                let links = links.iter().filter(|it| inside(it)).map(|it| (it.clone(), false));
                let names = names.iter().map(|it| &it.range).filter(|it| inside(it));
                let mut all: Vec<_> = links.chain(names.map(|it| (it.clone(), true))).collect();
                all.sort_by_key(|(range, _)| range.start);
                let is_hidden = |it: usize| !self.chat.revealed.contains(&(line.at, it));
                if let Some(at) = piece.look.spoiler.filter(|it| is_hidden(*it)) {
                    // Do tamanho do que tapa, sem dizer o que é.
                    let len = line.text[piece.range.clone()].chars().count();
                    let cover = span("\u{a0}".repeat(len)).link(format!("{HIDDEN}{at}"));
                    spans.push(cover.background(theme::lid(self.dark)));
                    continue;
                }
                for (range, is_name) in all {
                    spans.push(self.dressed(&line.text[from..range.start], piece.look));
                    let words = &line.text[range.clone()];
                    spans.push(if is_name {
                        let name = span(words).font(fonts::BOLD).color(theme::accent(self.dark));
                        name.link_maybe(who(&range))
                    } else {
                        self.dressed(words, piece.look).underline(true).link(words.to_owned())
                    });
                    from = range.end;
                }
                spans.push(self.dressed(&line.text[from..piece.range.end], piece.look));
            }
            let words = rich_text(spans).size(13).wrapping(text::Wrapping::WordOrGlyph);
            let words = words.on_link_click(press);
            let has_names = pieces.iter().any(|piece| {
                names.iter().any(|it| {
                    it.range.start >= piece.range.start && it.range.end <= piece.range.end
                })
            });
            parts.push(if has_names { super::peek::named(words) } else { words.into() });
        }
        let words = match parts.len() {
            1 => parts.remove(0),
            _ => column(parts).spacing(6).into(),
        };
        if links.is_empty() {
            return song(words);
        }
        let words = hint(words, self.t.chat.link_hint, hint::Side::Above);
        let preview = line.preview.as_ref().map(|card| self.preview(index, card));
        column![words].push(preview).spacing(8).into()
    }

    fn dressed(self, words: &'a str, look: Look) -> Span<'a, String> {
        // “**!tocar**”: um comando que dá para escrever.
        let is_command = look.bold && words.len() > 1 && words.starts_with('!');
        if is_command && !look.code {
            // Um sinal invisível depois do “!”: sem ele, a linha podia se partir ali, e quem desenha as
            // letras dava a uma palavra só o peso da vizinha.
            let link = format!("{COMMAND}{words}");
            let words = format!("!\u{2060}{}", &words[1..]);
            let words = span(words).font(fonts::BOLD).color(theme::command(self.dark));
            return words.link(link);
        }
        if look.code {
            let back = theme::code(self.dark);
            return span(words).font(fonts::CODE).background(back).padding([0, 3]);
        }
        let weight = if look.bold { fonts::BOLD } else { fonts::REGULAR };
        let style = if look.italic { iced::font::Style::Italic } else { weight.style };
        let words = span(words);
        let words = if look.bold || look.italic {
            words.font(iced::Font { style, ..weight })
        } else {
            words
        };
        // Já mostrado, continua com cara de spoiler.
        if look.spoiler.is_some() { words.background(theme::code(self.dark)) } else { words }
    }

    fn preview(self, index: usize, card: &'a LinkCard) -> Element<'a, Message> {
        let press = send(ChatMessage::Link(index, card.link.clone()));
        let picture = card.picture.as_ref().map(|(handle, (width, height))| {
            #[allow(clippy::cast_precision_loss)]
            let tall = self.width * *height as f32 / (*width).max(1) as f32;
            image::Image::new(handle.clone())
                .width(Fill)
                .height(tall.clamp(60.0, self.width * files::TALLEST / files::WIDTH))
                .content_fit(ContentFit::Cover)
                .border_radius(theme::SMALL_RADIUS)
        });
        // Um nome comprido, sem espaços, também quebra: atravessaria a borda do cartão.
        let whole = text::Wrapping::WordOrGlyph;
        let title = text(widgets::shorten(&card.title, 90)).size(13).font(fonts::SEMIBOLD);
        let words = column![caption(&card.site).wrapping(whole), title.wrapping(whole)].spacing(2);
        let card_view = container(column![].push(picture).push(container(words).padding([8, 10])))
            .width(Fill)
            .max_width(self.width.max(files::WIDTH * 1.2))
            .padding(theme::EDGE)
            .style(theme::inset);
        let open = send(ChatMessage::OpenLink(card.link.clone()));
        let view = cover(card_view, press).corner(Icon::Outside, open);
        // Embaixo, para não cobrir a mensagem.
        hint(view, self.t.chat.link_hint, hint::Side::Below)
    }

    /// O que vai junto quando a pessoa enviar: as imagens à vista, e o nome do resto.
    pub fn attachments(self, room: f32) -> Element<'a, Message> {
        let files = || self.chat.files.iter().enumerate();
        let pictures: Vec<_> = files()
            .filter_map(|(index, file)| Some((index, file.picture.as_ref()?.now())))
            .collect();
        let shown = match pictures[..] {
            [] => None,
            [(index, picture)] => Some(sketch(index, picture, ONE, ContentFit::Contain)),
            _ => {
                let rows = pictures.chunks(IN_ROW).map(|chunk| {
                    let cells = chunk
                        .iter()
                        .map(|(index, picture)| sketch(*index, *picture, MANY, ContentFit::Cover));
                    // As que faltam deixam o lugar vazio, para todas terem o mesmo tamanho.
                    let empty = (chunk.len()..IN_ROW).map(|_| space().width(Fill).into());
                    row(cells.chain(empty)).spacing(6).into()
                });
                Some(column(rows).spacing(6).into())
            }
        };
        let rows = files().filter(|(_, file)| file.picture.is_none()).map(|(index, file)| {
            let name = text(widgets::shorten(&file.name, 24)).size(12).font(fonts::SEMIBOLD);
            let size = caption(files::size(file.size, self.t));
            row![name, space::horizontal(), size, detach(index, Kind::Quiet)]
                .spacing(8)
                .align_y(Center)
                .into()
        });
        let list = column![].push(shown).extend(rows).spacing(4);
        let list = container(list).padding(8).style(theme::inset);
        // Muitos anexos rolam, em vez de tomar a conversa.
        container(rolling(list.width(Fill))).max_height(room).into()
    }

    fn compose(self, room: f32) -> Element<'a, Message> {
        let t = &self.t.chat;
        let everyone = Recipient { id: None, name: t.everyone.to_owned() };
        let people = self.snapshot.people.iter();
        let people =
            people.map(|person| Recipient { id: Some(person.id), name: person.name.clone() });
        let options: Vec<_> = std::iter::once(everyone.clone()).chain(people).collect();
        let chosen = self.chat.to.clone().unwrap_or(everyone);
        let to = select(options, Some(chosen), |recipient| send(ChatMessage::To(recipient)));

        let is_alone = self.snapshot.people.is_empty();
        let besides = self.besides.filter(|_| is_alone);
        // Para um amigo que não está, só o que pode esperar por ele. Na sala, sozinho também se escreve.
        let is_waiting = is_alone && self.friend.is_some();
        let ready = match is_waiting {
            true => self.can_wait.then(|| self.chat.for_later()).flatten(),
            false => self.chat.ready(self.snapshot),
        };
        let ready = ready.map(|_| send(ChatMessage::Send));
        let hint = match (self.friend, self.is_large) {
            (Some(name), true) => (t.hint_to)(&widgets::shorten(name, 24)),
            _ => t.hint.to_owned(),
        };
        let id = if self.friend.is_some() { TO_FRIEND } else { FIELD };
        let field = self.field(id, hint, ready.clone(), None);
        let go = self.go(ready, !is_waiting);
        let warning = match self.chat.lost_recipient(self.snapshot) {
            _ if self.friend.is_some() => None,
            Some(name) => Some((t.recipient_left)(name)),
            None if self.snapshot.people.is_empty() => Some(t.alone.to_owned()),
            None => None,
        };
        let color: theme::Pick = if is_alone { |c| c.secondary } else { |c| c.warning };
        let warning = warning.map(|words| caption(words).style(theme::tinted(color)));
        let note = besides.zip(self.friend).map(|(words, name)| caption(words(name)));
        let files = (!self.chat.files.is_empty()).then(|| self.attachments(room));
        let to = row![caption(t.to), to].spacing(8).align_y(Center);
        let to = self.friend.is_none().then(|| to.into());
        let line = match &self.chat.recorder {
            Some(recorder) => self.recording(recorder),
            None => self.writer(self.start(), field, go),
        };
        let below = column![line].push(warning).push(note).spacing(8);
        let content = container(widgets::under([files, to], below)).padding(12);
        let names: Vec<_> = self.chat.writers().collect();
        column![writing(self.t, &names), content].into()
    }
}

impl<'a> ChatView<'a> {
    /// Enviar ou, com o campo vazio, gravar.
    pub fn go(self, ready: Option<Message>, can_record: bool) -> Element<'a, Message> {
        let is_empty = self.chat.draft.trim().is_empty() && self.chat.files.is_empty();
        if is_empty {
            let record = super::hubs::tool(Icon::Mic, Kind::Quiet)
                .on_press_maybe(can_record.then(|| send(ChatMessage::Record)));
            return hinted(record, self.t.files.record);
        }
        super::hubs::tool(Icon::Send, Kind::Primary).on_press_maybe(ready).into()
    }

    /// Anexar ou, onde não há lugar para tudo, um menu com isso e o estilo do texto.
    fn start(self) -> Element<'a, Message> {
        if self.is_large {
            return self.clip();
        }
        let target = Target::Attach(self.wish);
        let more = super::hubs::tool(Icon::Add, Kind::Quiet)
            .on_press(Message::Menu(Some(menu::Menu { target, at: None })));
        hint(menu::opener(more, target), self.t.chat.more, hint::Side::Above)
    }

    pub fn clip(self) -> Element<'a, Message> {
        let clip = super::hubs::tool(Icon::Clip, Kind::Quiet).on_press(send(ChatMessage::Attach));
        hinted(clip, self.t.files.attach)
    }

    /// Onde se escreve. Enter manda, e com Shift pula uma linha. `on_up`: a seta para cima, sem nada
    /// escrito.
    pub fn field(
        self,
        id: &'static str,
        hint: String,
        submit: Option<Message>,
        on_up: Option<Message>,
    ) -> Element<'a, Message> {
        use iced::keyboard::{Key, key::Named};
        use iced::widget::text_editor::{Binding, KeyPress};
        let is_empty = self.chat.draft.is_empty();
        iced::widget::text_editor(self.chat.draft.field())
            .id(id)
            .placeholder(hint)
            .on_action(|action| send(ChatMessage::Write(action)))
            .key_binding(move |press: KeyPress| {
                if !matches!(press.status, iced::widget::text_editor::Status::Focused { .. }) {
                    return None;
                }
                match press.key.as_ref() {
                    Key::Named(Named::Enter) if !press.modifiers.shift() => {
                        Some(submit.clone().map_or(Binding::Sequence(Vec::new()), Binding::Custom))
                    }
                    // Quem cuida do Esc é a janela.
                    Key::Named(Named::Escape) => None,
                    Key::Named(Named::ArrowUp) if is_empty && on_up.is_some() => {
                        on_up.clone().map(Binding::Custom)
                    }
                    _ => Binding::from_key_press(press),
                }
            })
            .size(14)
            .padding([10, 6])
            .height(iced::Shrink)
            .max_height(MOST_WRITTEN)
            .style(theme::bare)
            .into()
    }

    /// O campo de escrever, com tudo dentro: o que vai antes, o texto, os emojis e enviar.
    pub fn writer(
        self,
        start: impl Into<Element<'a, Message>>,
        field: Element<'a, Message>,
        go: Element<'a, Message>,
    ) -> Element<'a, Message> {
        let has_style = self.is_large || matches!(self.wish, Wish::Hub(_));
        let tools = super::picker::tools(self.t, self.wish, has_style);
        // Com várias linhas, os botões ficam embaixo, onde está a última.
        let is_tall = self.chat.draft.lines() > 1;
        let align = if is_tall { iced::Alignment::End } else { Center };
        let all = row![start.into(), field, tools, go].spacing(4).align_y(align);
        container(all).padding([5, 8]).width(Fill).style(theme::writer).into()
    }

    /// No lugar do campo, enquanto grava: descartar, quanto já foi e enviar.
    pub fn recording(self, recorder: &'a Recorder) -> Element<'a, Message> {
        let t = &self.t.files;
        let tool = |icon, kind, size| {
            button(iced::widget::center(mark(icon, size)))
                .kind(kind)
                .padding(0)
                .width(theme::CONTROL)
                .height(theme::CONTROL)
        };
        let drop = tool(Icon::Close, Kind::Secondary, 11.0);
        let drop = hinted(drop.on_press(send(ChatMessage::Recorded(false))), t.record_drop);
        let go = tool(Icon::Send, Kind::Primary, 16.0).on_press(send(ChatMessage::Recorded(true)));
        let length = recorder.length();
        // O aparelho leva um instante para abrir.
        let is_deaf = !recorder.has_microphone() && length.is_zero();
        let words = if is_deaf { t.record_none } else { t.recording };
        let color: theme::Pick = if is_deaf { |c| c.warning } else { |c| c.secondary };
        let icon = super::icons::icon(Icon::Mic, 14.0, |c| c.danger);
        let level = iced::widget::progress_bar(0.0..=1.0, recorder.level().fraction())
            .girth(6)
            .style(theme::meter);
        let inside = row![icon, caption(words).style(theme::tinted(color)), level]
            .push(caption(clock(length)))
            .spacing(10)
            .align_y(Center);
        let inside = container(inside).padding([0, 12]).center_y(theme::CONTROL).width(Fill);
        row![drop, inside.style(theme::inset), go].spacing(8).align_y(Center).into()
    }
}

/// Altura da linha que diz quem está escrevendo. Ela não muda: nada pula quando alguém começa.
const WRITING: f32 = 18.0;

/// Quem está escrevendo agora, em cima do campo.
pub fn writing<'a>(t: &'a Texts, names: &[&str]) -> Element<'a, Message> {
    let short = |name: &str| widgets::shorten(name, 18);
    let words = match names {
        [] => String::new(),
        [one] => (t.hub.typing_one)(&short(one)),
        [one, two] => (t.hub.typing_two)(&short(one), &short(two)),
        _ => t.hub.typing_many.to_owned(),
    };
    let words = caption(words).size(11).wrapping(text::Wrapping::None);
    container(words).padding(Padding::ZERO.left(16).top(4)).height(WRITING).width(Fill).into()
}

/// Altura de uma imagem sozinha, e a de cada uma quando há várias.
const ONE: f32 = 140.0;
const MANY: f32 = 56.0;
const IN_ROW: usize = 4;
/// O máximo que os anexos ocupam, e o que o resto do painel precisa.
const LARGEST: f32 = 208.0;
const REST: f32 = 190.0;

/// Imagem ainda não enviada, com o botão que a tira.
fn sketch(
    index: usize,
    picture: Option<(&Handle, (u32, u32))>,
    height: f32,
    fit: ContentFit,
) -> Element<'_, Message> {
    let picture: Element<'_, Message> = match picture {
        Some((handle, _)) => image::Image::new(handle.clone())
            .width(Fill)
            .height(height)
            .content_fit(fit)
            .border_radius(theme::SMALL_RADIUS)
            .into(),
        // Ainda abrindo.
        None => container(caption("…")).center_x(Fill).center_y(height).into(),
    };
    let remove = container(detach(index, Kind::Secondary)).align_right(Fill).padding(4);
    stack![picture, remove].width(Fill).into()
}

fn detach<'a>(index: usize, kind: Kind) -> Element<'a, Message> {
    button(iced::widget::center(mark(Icon::Close, 10.0)))
        .kind(kind)
        .padding(0)
        .width(24)
        .height(24)
        .on_press(send(ChatMessage::Detach(index)))
        .into()
}
