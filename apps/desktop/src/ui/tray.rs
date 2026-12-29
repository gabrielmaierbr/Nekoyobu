//! O menu do ícone ao lado do relógio, em uma janela pequena do próprio programa. A primeira linha sempre abre
//! o programa, e a última o encerra. O que há entre elas depende do que se está fazendo.

use std::time::Duration;

use iced::widget::{Space, column, container, row, space, text};
use iced::{Center, Element, Fill, Size};
use nekoyobu_i18n::Texts;
use nekoyobu_network::Mood;
use nekoyobu_session::MuteState;
use nekoyobu_window::TrayEvent;

use super::button::button;
use super::fonts;
use super::icons::{self, Icon};
use super::theme::{self, Kind, Pick};
use super::widgets::{action, caption, shorten};
use crate::app::{Message, mood_name};

const WIDTH: f32 = 236.0;
const HEAD: f32 = 46.0;
const ITEM: f32 = 34.0;
const PADDING: f32 = 7.0;
/// Uma linha que separa, com o espaço em volta dela.
const LINE: f32 = 11.0;

/// O que o menu mostra. As outras páginas tomam o lugar da primeira, na mesma janela.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Main,
    /// Os status, para escolher.
    Moods,
    /// Encerrar no meio de uma chamada pede confirmação.
    Quit,
}

/// A chamada em andamento.
#[derive(Debug, Clone, Copy)]
pub struct Call<'a> {
    pub room: &'a str,
    pub lasted: Duration,
    pub mute: MuteState,
    pub is_sharing: bool,
}

#[derive(Clone, Copy)]
pub struct Menu<'a> {
    pub t: &'a Texts,
    pub dark: bool,
    pub call: Option<Call<'a>>,
    /// Há um perfil aberto. Dele só se sai fora de uma chamada.
    pub has_profile: bool,
    pub mood: Mood,
    pub page: Page,
}

/// Uma linha do menu.
enum Row<'a> {
    Line,
    Item(Element<'a, Message>),
}

/// O ícone, o que está escrito, e a cor. Sem `press`, não responde.
fn item<'a>(
    icon: Icon,
    label: &'a str,
    color: Pick,
    end: Option<Element<'a, Message>>,
    press: Option<Message>,
) -> Row<'a> {
    let label = text(label).size(13).font(fonts::SEMIBOLD).wrapping(text::Wrapping::None);
    let label = container(label.style(theme::tinted(color))).width(Fill).clip(true);
    let icon = container(icons::icon(icon, 16.0, color)).center_x(18);
    let line = container(row![icon, label].push(end).spacing(11).align_y(Center)).center_y(Fill);
    let kind = Kind::Quiet;
    let line = button(line).kind(kind).padding([0, 9]).width(Fill).height(ITEM);
    Row::Item(line.on_press_maybe(press).into())
}

const fn tray(event: TrayEvent) -> Option<Message> {
    Some(Message::Tray(event))
}

impl<'a> Menu<'a> {
    fn rows(&self) -> Vec<Row<'a>> {
        let t = &self.t.tray;
        let plain: Pick = |c| c.text;
        let faint: Pick = |c| c.secondary;
        let open = tray(TrayEvent::Open);
        let settings = || item(Icon::Gear, t.settings, plain, None, tray(TrayEvent::Settings));
        let quit = |press| item(Icon::Power, t.quit, faint, None, press);
        let mut rows = vec![self.head(open), Row::Line];
        let Some(call) = self.call else {
            if self.has_profile {
                rows.push(self.status());
                rows.push(settings());
                rows.push(Row::Line);
                let leave = tray(TrayEvent::LeaveProfile);
                rows.push(item(Icon::Exit, t.leave_profile, plain, None, leave));
            }
            rows.push(quit(tray(TrayEvent::Quit)));
            return rows;
        };
        let time = text(super::shell::clock(call.lasted)).size(11).font(fonts::BOLD);
        let time = container(time.style(theme::tinted(|c| c.success))).padding([2, 7]);
        let time: Element<'a, Message> = time.style(theme::badge(|c| c.success)).into();
        let room = shorten(call.room, 20);
        let name = text(room).size(13).font(fonts::BOLD).wrapping(text::Wrapping::None);
        let wave = container(icons::icon(Icon::Wave, 16.0, |c| c.success)).center_x(18);
        let line = row![wave, container(name).width(Fill).clip(true), time];
        let line = container(line.spacing(11).align_y(Center)).padding([0, 9]).center_y(ITEM);
        rows.push(Row::Item(line.width(Fill).into()));
        let is_deaf = call.mute.is_deafened();
        rows.push(match (is_deaf, call.mute.is_mic_muted()) {
            // Com o áudio total silenciado, quem o reativa traz o microfone de volta como estava.
            (true, _) => item(Icon::MicOff, t.mic_locked, |c| c.muted, None, None),
            (_, true) => {
                item(Icon::MicOff, t.mic_on, |c| c.hushed, None, tray(TrayEvent::ToggleMic))
            }
            _ => item(Icon::Mic, t.mic_off, plain, None, tray(TrayEvent::ToggleMic)),
        });
        let all = tray(TrayEvent::ToggleAll);
        rows.push(if is_deaf {
            item(Icon::HeadphonesOff, t.all_on, |c| c.hushed, None, all)
        } else {
            item(Icon::Headphones, t.all_off, plain, None, all)
        });
        if call.is_sharing {
            let stop = tray(TrayEvent::StopSharing);
            rows.push(item(Icon::Screen, t.stop_sharing, |c| c.accent, None, stop));
        }
        rows.push(item(Icon::HangUp, t.leave, |c| c.danger, None, tray(TrayEvent::Leave)));
        rows.push(Row::Line);
        rows.push(settings());
        rows.push(quit(Some(Message::TrayPage(Page::Quit))));
        rows
    }

    fn head(&self, press: Option<Message>) -> Row<'a> {
        let name = text(self.t.tray.open).size(14).font(fonts::BOLD);
        let name = name.wrapping(text::Wrapping::None).width(Fill);
        let name = name.style(theme::tinted(|c| c.text));
        let cat = icons::symbol(self.dark, 22.0);
        let arrow = icons::icon(Icon::Leap, 15.0, |c| c.secondary);
        let line = row![cat, name, arrow].spacing(10).align_y(Center);
        let line = button(container(line).center_y(Fill)).kind(Kind::Quiet).padding([0, 8]);
        Row::Item(line.width(Fill).height(HEAD).on_press_maybe(press).into())
    }

    fn status(&self) -> Row<'a> {
        let dot = container(space()).width(8).height(8).style(theme::dot_alone(Some(self.mood)));
        let name = caption(mood_name(self.t, self.mood)).wrapping(text::Wrapping::None);
        let more = icons::icon(Icon::Forward, 12.0, |c| c.secondary);
        let end = row![dot, name, more].spacing(6).align_y(Center);
        let press = Some(Message::TrayPage(Page::Moods));
        item(Icon::Smile, self.t.tray.status, |c| c.text, Some(end.into()), press)
    }

    /// Quanto a janela precisa ter. Não muda de uma página para a outra.
    pub fn size(&self) -> Size {
        let mut height = 2.0 * PADDING + HEAD - ITEM;
        for row in self.rows() {
            height += if matches!(row, Row::Line) { LINE } else { ITEM };
        }
        Size::new(WIDTH, height)
    }

    pub fn view(self) -> Element<'a, Message> {
        let content = match self.page {
            Page::Moods => self.moods(),
            Page::Quit if self.call.is_some() => self.ask_quit(),
            _ => stacked(self.rows()),
        };
        let content = container(content).padding(PADDING).width(Fill).height(Fill);
        content.style(theme::plain(|c| c.surface)).into()
    }

    fn moods(self) -> Element<'a, Message> {
        let back = Some(Message::TrayPage(Page::Main));
        let title = text(self.t.tray.status).size(14).font(fonts::BOLD);
        let line = row![icons::icon(Icon::Back, 15.0, |c| c.secondary), title];
        let line = container(line.spacing(11).align_y(Center)).center_y(Fill);
        let head = button(line).kind(Kind::Quiet).padding([0, 9]).width(Fill).height(ITEM);
        let mut list = column![head.on_press_maybe(back)].spacing(1);
        for mood in Mood::ALL {
            let is_now = mood == self.mood;
            let color = theme::mood_color(Some(mood));
            let dot = container(space()).width(9).height(9).style(theme::dot_alone(Some(mood)));
            let name = text(mood_name(self.t, mood)).size(13).font(fonts::SEMIBOLD).width(Fill);
            let name = name.style(theme::tinted(if is_now { color } else { |c| c.text }));
            let tick = is_now.then(|| icons::icon(Icon::Check, 13.0, color));
            let line = row![container(dot).center_x(18), name].push(tick);
            let line = container(line.spacing(11).align_y(Center)).center_y(Fill);
            let kind = if is_now { Kind::Selected } else { Kind::Quiet };
            let line = button(line).kind(kind).padding([0, 9]).width(Fill).height(ITEM);
            list = list.push(line.on_press(Message::TrayMood(mood)));
        }
        list.into()
    }

    fn ask_quit(self) -> Element<'a, Message> {
        let t = &self.t.tray;
        let ask = text(t.quit_ask).size(15).font(fonts::BOLD).center();
        let stay = action(self.t.actions.cancel, Kind::Secondary, 0.0).width(Fill);
        let stay = stay.on_press(Message::TrayPage(Page::Main));
        let quit = action(t.quit_go, Kind::Danger, 0.0).width(Fill);
        let quit = quit.on_press(Message::Tray(TrayEvent::Quit));
        let content = column![ask, column![quit, stay].spacing(8)].spacing(18).align_x(Center);
        container(content).padding(10).center(Fill).into()
    }
}

fn stacked(rows: Vec<Row<'_>>) -> Element<'_, Message> {
    let rows = rows.into_iter().map(|row| match row {
        Row::Line => {
            let line =
                container(Space::new()).width(Fill).height(1).style(theme::plain(|c| c.edge));
            container(line).padding([0, 6]).center_y(LINE).into()
        }
        Row::Item(item) => item,
    });
    column(rows).into()
}

#[cfg(test)]
mod tests {
    use nekoyobu_i18n::Language;

    use super::*;

    fn menu(call: Option<Call<'static>>, has_profile: bool) -> Menu<'static> {
        let t = Language::PortugueseBrazil.texts();
        let (mood, page) = (Mood::Online, Page::Main);
        Menu { t, dark: true, call, has_profile, mood, page }
    }

    fn call(mute: MuteState, is_sharing: bool) -> Call<'static> {
        Call { room: "Sala de Ana", lasted: Duration::from_secs(1452), mute, is_sharing }
    }

    #[test]
    fn the_window_is_as_tall_as_its_items() {
        let height = |items: f32, lines: f32| HEAD + items * ITEM + lines * LINE + 2.0 * PADDING;
        // Sem perfil, só abrir e encerrar.
        assert_eq!(menu(None, false).size().height, height(1.0, 1.0));
        assert_eq!(menu(None, true).size().height, height(4.0, 2.0));
        let quiet = MuteState::new(false);
        assert_eq!(menu(Some(call(quiet, false)), true).size().height, height(6.0, 2.0));
        assert_eq!(menu(Some(call(quiet, true)), true).size().height, height(7.0, 2.0));
        // Os quatro status e a volta cabem na mesma janela.
        assert!(5.0 * ITEM + 4.0 + 2.0 * PADDING <= menu(None, true).size().height);
    }

    #[test]
    fn each_line_does_what_it_says() {
        let press = |menu: Menu<'static>, label: &str| {
            let mut screen = iced_test::simulator(menu.view());
            let _ = screen.click(label);
            screen.into_messages().collect::<Vec<_>>()
        };
        let t = &Language::PortugueseBrazil.texts().tray;
        let mut deaf = MuteState::new(false);
        deaf.toggle_deafen();
        let live = |mute| menu(Some(call(mute, true)), true);
        let is = |sent: &[Message], event| matches!(sent, [Message::Tray(it)] if *it == event);
        assert!(is(&press(live(MuteState::new(true)), t.mic_on), TrayEvent::ToggleMic));
        assert!(is(&press(live(deaf), t.all_on), TrayEvent::ToggleAll));
        assert!(press(live(deaf), t.mic_locked).is_empty(), "preso ao áudio total");
        assert!(is(&press(live(deaf), t.stop_sharing), TrayEvent::StopSharing));
        assert!(is(&press(menu(None, true), t.quit), TrayEvent::Quit));
        // Na chamada, encerrar pergunta antes.
        let sent = press(live(deaf), t.quit);
        assert!(matches!(sent[..], [Message::TrayPage(Page::Quit)]));
        let asking = Menu { page: Page::Quit, ..live(deaf) };
        assert!(is(&press(asking, t.quit_go), TrayEvent::Quit));
        let sent = press(menu(None, true), t.status);
        assert!(matches!(sent[..], [Message::TrayPage(Page::Moods)]));
        let choosing = Menu { page: Page::Moods, ..menu(None, true) };
        let busy = Language::PortugueseBrazil.texts().moods.busy;
        assert!(matches!(press(choosing, busy)[..], [Message::TrayMood(Mood::Busy)]));
    }
}
