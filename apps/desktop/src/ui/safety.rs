//! Registro das conversas, denúncia, bloqueio e termos de uso.

use iced::widget::image::Handle;
use iced::widget::{column, container, mouse_area, opaque, responsive, row, text};
use iced::{Center, Element, Fill, Padding};
use nekoyobu_i18n::Texts;
use nekoyobu_network::PublicKey;

use super::button::button;
use super::dialog;
use super::friends::FriendsMessage;
use super::icons::{self, Icon};
use super::preferences::jump;
use super::reach::toggle;
use super::sheet::{columns, entry, group, head, head_with, ruled, sheet};
use super::theme::{self, Kind};
use super::widgets::{
    action, caption, card, field, footer, option, quiet, rolling, select, shorten, small, title,
};
use super::{fonts, preferences};
use crate::app::Message;
use crate::journal::{CallLog, What, Who};

/// Onde estão os textos completos.
const TERMS: &str = "https://github.com/gabrielmaierbr/Nekoyobu/blob/main/TERMS.md";
pub const POLICY: &str = "https://github.com/gabrielmaierbr/Nekoyobu/blob/main/PRIVACY.md";
/// Conversas à mostra na página. As outras ficam em um quadro por cima.
const MOST: usize = 3;

#[derive(Debug, Clone)]
pub enum SafetyMessage {
    /// O registro foi lido.
    Read(Vec<CallLog>),
    OpenFolder,
    /// Prepara uma denúncia desta chamada, contra esta pessoa se já se sabe quem.
    Report(u64, Option<Who>),
    /// O registro foi lido para a denúncia.
    Prepared(Option<Box<CallLog>>, Option<Who>),
    About(Who),
    AlsoBlock(bool),
    /// Marca, ou desmarca, a linha que está nesta posição.
    Mark(usize),
    Reason(String),
    /// Manda à equipe do Nekoyobu.
    Send,
    Save,
    Saved(Option<bool>),
    Cancel,
    /// Mostra todas as conversas, ou fecha.
    All(bool),
    Unblock(PublicKey),
    AcceptTerms,
    RefuseTerms,
}

const fn send(message: SafetyMessage) -> Message {
    Message::Safety(message)
}

/// Uma denúncia sendo preparada.
#[derive(Debug, Clone)]
pub struct Draft {
    pub log: CallLog,
    pub about: Who,
    pub blocks: bool,
    /// As posições das frases marcadas.
    pub marked: Vec<usize>,
    pub reason: String,
    /// Há uma equipe para receber.
    pub has_crew: bool,
}

/// Pessoa em uma lista de escolha.
#[derive(Debug, Clone)]
struct Choice(Who);

impl PartialEq for Choice {
    fn eq(&self, other: &Self) -> bool {
        self.0.is(&other.0)
    }
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0.name)?;
        match self.0.key {
            Some(key) => write!(f, " ({})", nekoyobu_network::shown_id(key)),
            None => Ok(()),
        }
    }
}

/// O que a aba Privacidade precisa saber.
#[derive(Debug, Clone, Copy)]
pub struct Safety<'a> {
    /// `None` enquanto o registro está sendo lido.
    pub calls: Option<&'a [CallLog]>,
    /// Chave e último nome.
    pub blocked: &'a [(PublicKey, String)],
    /// A lista de amigos está ligada.
    pub friends: bool,
    /// Aprovar desconhecidos nas minhas salas.
    pub approval: bool,
}

impl<'a> Safety<'a> {
    /// `hides_kept`: o que fica registrado está recolhido.
    pub fn view(self, t: &'a Texts, is_wide: bool, hides_kept: bool) -> Element<'a, Message> {
        let p = &t.prefs;
        let enable = |on| Message::Friends(FriendsMessage::Enable(on));
        let options = ruled(
            [
                option(p.list, p.list_hint, self.friends, enable),
                option(p.approve, p.approve_hint, self.approval, Message::Approval),
            ],
            14.0,
        );
        let access = sheet(column![head(Icon::Person, p.access), options].spacing(16));
        let left = vec![access.into(), self.blocked(t), documents(t)];
        columns(is_wide, (47, 53), [left, vec![self.record(t, hides_kept)]])
    }

    fn record(self, t: &'a Texts, hides_kept: bool) -> Element<'a, Message> {
        let (s, p) = (&t.safety, &t.prefs);
        let words =
            column![text(s.record_time).size(14).font(fonts::SEMIBOLD), caption(s.record_text)];
        let copy = row![icons::icon(Icon::Screen, 18.0, |c| c.accent), words.spacing(4)];
        let copy = container(copy.spacing(11)).padding([13, 14]).width(Fill).style(theme::note);
        let arrow = if hides_kept { Icon::Forward } else { Icon::ChevronDown };
        let kept =
            row![super::button::mark(arrow, 12.0), text(p.kept).size(13).font(fonts::SEMIBOLD)];
        let kept = button(kept.spacing(7).align_y(Center)).kind(Kind::Quiet).padding([4, 4]);
        let kept = kept.on_press(Message::ShowKept(hides_kept));
        let points = [s.record_keeps, s.record_skips];
        let points = column(points.map(|words| caption(words).into())).spacing(7);
        let points = container(points).padding(Padding::from([0, 4]).top(6));
        let kept = column![kept, super::motion::fold(hides_kept, points)];
        let content = match self.calls {
            None => column![quiet(s.record_reading)],
            Some([]) => column![quiet(s.record_none)],
            Some(calls) => {
                let rows = calls.iter().take(MOST).map(|log| line(t, log));
                let all = (calls.len() > MOST).then(|| {
                    let all = action(s.record_all, Kind::Secondary, 0.0).width(Fill);
                    all.on_press(send(SafetyMessage::All(true)))
                });
                column![ruled(rows, 11.0)].push(all).spacing(14)
            }
        };
        let open = small(s.open_folder, Kind::Secondary, theme::SMALL)
            .on_press(send(SafetyMessage::OpenFolder));
        let data = entry(s.your_data, Some(caption(s.your_data_text).into()), open);
        let content = column![
            head(Icon::History, s.record),
            copy,
            kept,
            group(p.recent),
            content,
            super::shell::line(),
            data
        ];
        sheet(content.spacing(14)).into()
    }

    fn blocked(self, t: &'a Texts) -> Element<'a, Message> {
        let s = &t.safety;
        let content: Element<'a, Message> = if self.blocked.is_empty() {
            let none = caption(s.blocked_none);
            container(none).padding([13, 14]).width(Fill).style(theme::note).into()
        } else {
            let rows = self.blocked.iter().map(|(key, name)| {
                let who = column![
                    text(shorten(name, 32)).size(14).font(fonts::SEMIBOLD),
                    caption((t.room.their_code)(&nekoyobu_network::shown_id(*key)))
                ];
                let unblock = small(s.unblock, Kind::Secondary, theme::MEDIUM)
                    .on_press(send(SafetyMessage::Unblock(*key)));
                row![who.width(Fill), unblock].spacing(12).align_y(Center).into()
            });
            ruled(rows, 11.0)
        };
        let head = head_with(Icon::Shield, s.blocked, s.blocked_text);
        sheet(column![head, content].spacing(16)).into()
    }
}

/// Uma conversa guardada, com o botão que prepara a denúncia.
fn line<'a>(t: &'a Texts, log: &'a CallLog) -> Element<'a, Message> {
    let s = &t.safety;
    let names: Vec<_> = log.others().iter().map(|who| shorten(&who.name, 16)).collect();
    let when = nekoyobu_window::local_moment(log.call / 1000).map_or_else(String::new, |it| {
        format!("{:02}/{:02}/{} - {:02}:{:02}", it.day, it.month, it.year, it.hour, it.minute)
    });
    let count = (s.messages)(&log.messages().to_string());
    let words = column![
        text(shorten(&log.room, 36)).size(14).font(fonts::SEMIBOLD),
        caption(format!("{when} · {count}")),
        caption(names.join(", ")),
    ];
    let report = small(s.report, Kind::Secondary, theme::SMALL)
        .on_press(send(SafetyMessage::Report(log.call, None)));
    row![words.spacing(2).width(Fill), report].spacing(12).align_y(Center).into()
}

fn documents(t: &Texts) -> Element<'_, Message> {
    let s = &t.safety;
    let links = row![
        jump(Icon::Document, s.terms, TERMS),
        jump(Icon::Shield, s.policy, POLICY),
        jump(Icon::Chat, s.contact, preferences::TROUBLE),
    ];
    let head = head_with(Icon::Document, s.documents, s.documents_text);
    sheet(column![head, links.spacing(8).wrap()].spacing(12)).into()
}

/// O que os botões, o espaço em volta e as margens ocupam de uma janela por cima de tudo.
const REST: f32 = 130.0;

const WIDTH: f32 = 560.0;

/// Janela por cima de tudo. Onde não cabe, o texto rola e os botões continuam à vista.
fn window<'a>(
    frost: Option<&Handle>,
    rest: f32,
    content: impl Fn() -> Element<'a, Message> + 'a,
    buttons: impl Fn() -> Element<'a, Message> + 'a,
) -> Element<'a, Message> {
    let frost = frost.cloned();
    let view = responsive(move |space| {
        // O espaço à direita é da barra de rolagem.
        let content = container(content()).padding(Padding::ZERO.right(14));
        let body = rolling(content);
        let body = container(body).max_height((dialog::room(space).height + 32.0 - rest).max(80.0));
        let card = card(column![body, buttons()].spacing(16)).max_width(WIDTH);
        dialog::over(frost.as_ref(), card, None)
    });
    view.into()
}

/// Antes de uma ligação direta: quem está nela pode ver o IP.
pub fn direct<'a>(t: &'a Texts, never: bool, frost: Option<&'a Handle>) -> Element<'a, Message> {
    let r = &t.room;
    let head = row![dialog::badge(Icon::Globe, 36.0), title(r.direct_title)];
    let mark = row![super::widgets::tick(never), quiet(r.direct_never)].spacing(10);
    let mark = mouse_area(mark.align_y(Center)).interaction(iced::mouse::Interaction::Pointer);
    let mark = toggle(mark.on_press(Message::NeverCaution(!never)), Message::NeverCaution(!never));
    let buttons = footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(Message::Caution(false)),
        action(r.direct_go, Kind::Primary, theme::LARGE).on_press(Message::Caution(true)),
    );
    let content = column![
        head.spacing(12).align_y(Center),
        quiet(r.direct_text),
        quiet(r.direct_advice),
        mark,
        buttons
    ];
    let card = card(content.spacing(16)).width(Fill);
    dialog::over(frost, container(card).width(480), Some(Message::Caution(false)))
}

/// Antes de confiar em alguém: os dois passam a se ligar direto.
pub fn trust<'a>(t: &'a Texts, name: &str, frost: Option<&'a Handle>) -> Element<'a, Message> {
    let r = &t.room;
    let ask = text((r.trust_title)(&super::widgets::shorten(name, 26))).size(18).font(fonts::BOLD);
    let head = row![dialog::badge(Icon::Globe, 36.0), ask];
    let buttons = footer(
        action(t.actions.cancel, Kind::Secondary, theme::MEDIUM).on_press(Message::Caution(false)),
        action(r.trust_go, Kind::Primary, theme::MEDIUM).on_press(Message::Caution(true)),
    );
    let content = column![head.spacing(12).align_y(Center), quiet(r.trust_text), buttons];
    let card = card(content.spacing(16)).width(Fill);
    dialog::over(frost, container(card).width(480), Some(Message::Caution(false)))
}

/// Todas as conversas salvas.
pub fn all_calls<'a>(
    t: &'a Texts,
    calls: &'a [CallLog],
    frost: Option<&Handle>,
) -> Element<'a, Message> {
    let content = move || {
        let rows = calls.iter().map(|log| line(t, log));
        column![title(t.safety.record), column(rows).spacing(10)].spacing(16).into()
    };
    let buttons = move || {
        let close = action(t.actions.close, Kind::Secondary, theme::MEDIUM);
        let close = close.on_press(send(SafetyMessage::All(false)));
        container(close).align_right(Fill).into()
    };
    let view = window(frost, REST, content, buttons);
    opaque(mouse_area(view).on_press(send(SafetyMessage::All(false))))
}

impl Draft {
    /// Sem uma chave, não há conta para a equipe julgar.
    const fn can_send(&self) -> bool {
        self.has_crew && self.about.key.is_some()
    }

    /// O que esta pessoa escreveu, com a posição de cada frase.
    pub fn said(&self) -> impl Iterator<Item = (usize, u64, &str)> {
        self.log.entries.iter().enumerate().filter_map(|(at, entry)| match &entry.what {
            What::Said { who, text, .. } if who.is(&self.about) => {
                Some((at, entry.at, text.as_str()))
            }
            What::File { who, name, .. } if who.is(&self.about) => {
                Some((at, entry.at, name.as_str()))
            }
            _ => None,
        })
    }
}

/// O que marcar, e o motivo.
fn marks<'a>(t: &'a Texts, draft: &'a Draft) -> Element<'a, Message> {
    /// As mais novas: numa conversa longa, todas não caberiam.
    const MOST: usize = 200;
    let all: Vec<_> = draft.said().collect();
    let all = all.iter().rev().take(MOST).rev().map(|(at, when, words)| {
        let mark = send(SafetyMessage::Mark(*at));
        super::bureau::pick(*when, words, draft.marked.contains(at), mark)
    });
    let list = rolling(column(all).padding(Padding::ZERO.right(10)));
    let list = container(list.anchor_bottom().width(Fill)).max_height(170);
    let list = container(list).padding(4).width(Fill).style(theme::inset);
    let reason = super::widgets::input(t.hub.report_reason, &draft.reason, |text| {
        send(SafetyMessage::Reason(text))
    });
    column![field(t.staff.mark, list), reason, caption(t.staff.around_talk)].spacing(10).into()
}

pub fn report<'a>(t: &'a Texts, draft: &'a Draft, frost: Option<&Handle>) -> Element<'a, Message> {
    let s = &t.safety;
    let content = move || {
        let people: Vec<_> = draft.log.others().into_iter().map(Choice).collect();
        let who = select(people, Some(Choice(draft.about.clone())), |choice: Choice| {
            send(SafetyMessage::About(choice.0))
        });
        let block = iced::widget::checkbox(draft.blocks)
            .label(s.report_block)
            .on_toggle_maybe(draft.about.key.map(|_| |on| send(SafetyMessage::AlsoBlock(on))))
            .style(theme::check)
            .text_size(14)
            .spacing(10)
            .size(18);
        let block = toggle(block, send(SafetyMessage::AlsoBlock(!draft.blocks)));
        let save = small(s.report_save, Kind::Secondary, theme::MEDIUM);
        let head = text(t.hub.report_law).size(14).font(fonts::SEMIBOLD).width(Fill);
        let law = column![
            row![head, save.on_press(send(SafetyMessage::Save))].spacing(12).align_y(Center),
            caption(s.report_includes),
            caption(s.report_where_text),
            caption(s.report_careful).style(theme::tinted(|c| c.warning)),
        ]
        .spacing(8);
        column![title(s.report), field(s.report_who, who),]
            .push(draft.can_send().then(|| marks(t, draft)))
            .push(container(law).padding(12).width(Fill).style(theme::inset))
            .push(block)
            .spacing(14)
            .into()
    };
    let buttons = move || {
        footer(
            action(t.actions.cancel, Kind::Secondary, theme::MEDIUM)
                .on_press(send(SafetyMessage::Cancel)),
            action(t.staff.send, Kind::Primary, theme::LARGE).on_press_maybe(
                (draft.can_send() && !draft.marked.is_empty()).then(|| send(SafetyMessage::Send)),
            ),
        )
    };
    let view = window(frost, REST, content, buttons);
    opaque(mouse_area(view).on_press(send(SafetyMessage::Cancel)))
}

/// Mais larga que isto, a janela tem as regras à esquerda e a privacidade à direita.
const TERMS_WIDE: f32 = 880.0;
const TERMS_CARD: f32 = 820.0;
const TERMS_SLIM: f32 = 571.0;
/// Altura do alto, com o desenho, e do que nunca rola.
const TERMS_HEAD: f32 = 110.0;
const TERMS_FOOT: f32 = 68.0;

/// Um texto com partes em destaque, entre dois asteriscos.
fn marked<'a>(words: &'a str, size: f32) -> Element<'a, Message> {
    let parts = words.split("**").enumerate();
    let parts = parts.filter(|(_, part)| !part.is_empty()).map(|(at, part)| {
        let part = iced::widget::span::<(), _>(part);
        if at % 2 == 1 { part.font(fonts::BOLD) } else { part }
    });
    let words = iced::widget::rich_text(parts.collect::<Vec<_>>()).size(size).line_height(1.4);
    words.width(Fill).into()
}

/// Antes de usar pela primeira vez, e quando os termos mudam.
pub fn terms<'a>(t: &'a Texts, frost: Option<&'a Handle>) -> Element<'a, Message> {
    let view = responsive(move |space| {
        let is_wide = space.width >= TERMS_WIDE;
        let width = if is_wide { TERMS_CARD } else { TERMS_SLIM.min(space.width - 32.0) };
        let sides = if is_wide { 26.0 } else { 20.0 };
        let room = dialog::room(space).height + 32.0 - TERMS_HEAD - TERMS_FOOT - 2.0 * GAP_AROUND;
        let body = container(terms_body(t, is_wide)).padding([14.0, sides]);
        let body = container(rolling(body)).max_height(room.max(80.0));
        let edge = super::shell::line;
        let card = column![terms_head(t, sides), edge(), body, edge(), terms_foot(t, sides)];
        let card = container(card).padding(1).width(width).style(theme::sheet);
        dialog::over(frost, card, None)
    });
    opaque(view)
}

const GAP_AROUND: f32 = 14.0;

fn terms_head(t: &Texts, sides: f32) -> Element<'_, Message> {
    let art = include_bytes!("../../../../assets/brand/pergaminho.svg");
    let art = iced::widget::svg::Handle::from_memory(&art[..]);
    let art = iced::widget::Svg::<iced::Theme>::new(art).height(TERMS_HEAD);
    let art = container(art.width(TERMS_HEAD * 600.0 / 140.0)).align_right(Fill).clip(true);
    // Sempre sobre o escuro do desenho, nos dois temas.
    let white = |alpha: f32| {
        move |_: &iced::Theme| text::Style { color: Some(iced::Color::WHITE.scale_alpha(alpha)) }
    };
    let s = &t.safety;
    let name = text(s.terms_title).size(22).font(fonts::BOLD).style(white(1.0));
    let intro = text(s.terms_intro).size(13).font(fonts::MEDIUM).style(white(0.8)).width(230);
    let words = container(column![name, intro].spacing(4)).center_y(Fill).padding([0.0, sides]);
    let head = iced::widget::stack![art, words].width(Fill).height(TERMS_HEAD);
    container(head).style(theme::scroll_head).into()
}

fn terms_body(t: &Texts, is_wide: bool) -> Element<'_, Message> {
    let s = &t.safety;
    let rules = [
        (Icon::Shield, s.terms_yours, s.terms_yours_text),
        (Icon::Servers, s.terms_servers, s.terms_servers_text),
        (Icon::People, s.terms_age, s.terms_age_text),
    ];
    let privacy = [
        (Icon::Log, s.terms_record, s.terms_record_text),
        (Icon::Camera, s.terms_direct, s.terms_direct_text),
        (Icon::Eye, s.terms_seen, s.terms_seen_text),
    ];
    let one = move |(icon, name, words): (Icon, &'static str, &'static str)| {
        let words = marked(words, 13.0);
        let name = text(name).size(14).font(fonts::BOLD);
        let badge = dialog::badge(icon, 30.0);
        Element::from(row![badge, column![name, words].spacing(3)].spacing(12))
    };
    let agree = marked(s.terms_agree, 13.0);
    let line = super::shell::line;
    if !is_wide {
        // Uma embaixo da outra, na ordem de quem lê.
        let all = [rules[0], rules[1], privacy[0], privacy[1], privacy[2], rules[2]];
        let mut list = column![agree].spacing(11);
        for it in all {
            list = list.push(line()).push(one(it));
        }
        return list.into();
    }
    // Linha por linha, para as duas colunas ficarem na mesma altura.
    let mut list = column![agree, line()].spacing(14);
    for (at, (left, right)) in rules.into_iter().zip(privacy).enumerate() {
        if at > 0 {
            list = list.push(row![line(), line()].spacing(44));
        }
        let half = |it| container(one(it)).width(iced::Length::FillPortion(1));
        list = list.push(row![half(left), half(right)].spacing(44));
    }
    list.into()
}

fn terms_foot(t: &Texts, sides: f32) -> Element<'_, Message> {
    let s = &t.safety;
    let link = |label, page| {
        let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
        let label = row![label, super::button::mark(Icon::Outside, 13.0)].spacing(6);
        let link = button(label.align_y(Center)).kind(Kind::Quiet).padding([6, 4]);
        link.on_press(Message::OpenPage(page))
    };
    let links = row![link(s.terms, TERMS), link(s.policy, POLICY)].spacing(10).width(Fill);
    let leave = action(s.leave, Kind::Secondary, 84.0);
    let leave = leave.on_press(send(SafetyMessage::RefuseTerms));
    let accept = action(s.accept, Kind::Primary, 136.0);
    let accept = accept.on_press(send(SafetyMessage::AcceptTerms));
    let foot = row![links, leave, accept].spacing(10).align_y(Center);
    container(foot).padding([0.0, sides - 4.0]).center_y(TERMS_FOOT).into()
}

#[cfg(test)]
mod tests {
    use nekoyobu_i18n::Language;
    use nekoyobu_storage::Record;

    /// Quando os termos mudam, quem usa o celular também os lê de novo.
    #[test]
    fn the_phone_asks_for_the_same_terms() {
        let page = include_str!(
            "../../../android/app/src/main/java/io/github/gabrielmaierbr/nekoyobu/Terms.kt"
        );
        assert!(page.contains(&format!("const val TERMS = {}\n", crate::app::TERMS)));
    }

    /// O prazo aparece nos termos, na política, no LEIA-ME e no programa. Todos precisam dizer o
    /// mesmo que o programa faz.
    #[test]
    fn every_text_tells_the_same_story() {
        assert!((180..=186).contains(&Record::DAYS), "mudou o prazo: rever todos os textos");
        let documents = [
            include_str!("../../../../TERMS.md"),
            include_str!("../../../../PRIVACY.md"),
            include_str!("../../../../README.md"),
            include_str!("../../../../AUTHORITIES.md"),
        ];
        for document in documents {
            assert!(document.contains("6 meses") && !document.contains("30 dias"));
            for gone in ["TURN", "Apagar registro", "Aparência e idioma", "apelido e foto"] {
                assert!(!document.contains(gone), "{gone}");
            }
        }
        // Tudo o que o registro guarda está na política, e onde desligar também.
        for said in
            ["ID permanente", "SHA-256", "Meu perfil", "Preferências, Privacidade", "Record"]
        {
            assert!(documents[1].contains(said), "falta {said}");
        }
        for language in Language::ALL {
            let t = language.texts();
            for text in [t.safety.terms_record_text, t.safety.record_time, t.lobby.kept_note] {
                assert!(text.contains("6 m") && !text.contains("30"), "{text}");
            }
        }
    }
}
