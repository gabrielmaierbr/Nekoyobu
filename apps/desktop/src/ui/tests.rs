//! Telas desenhadas sem janela: cliques, textos cabendo e fotos para conferir.

use std::collections::HashSet;
use std::sync::{Arc, LazyLock};

use iced::widget::image::Handle;
use iced::{Element, Settings, Size};
use iced_test::Simulator;
use nekoyobu_core::trial::person;
use nekoyobu_hub::{Grade, Sign};
use nekoyobu_i18n::{Language, Texts};
use nekoyobu_network::{
    Each, Feed, FileId, Invite, Keeping, Mood, Nat, Path, PeerId, Pens, Person, Phase, Playing,
    PublicKey, Reach, Snapshot, Stream, Transfer, TransferState, code,
};
use nekoyobu_session::MuteState;
use nekoyobu_storage::{
    Audio, Bond, Folder, Friend, SavedRoom, SavedServer, SharedSound, Shortcuts, Sounds,
    ThemeChoice, Video,
};
use nekoyobu_video::{CameraInfo, Region, Source, SourceId};
use nekoyobu_window::Firewall;

use super::call::{CallView, Fold, Side};
use super::camera::{CameraMessage, CameraPage, CameraView};
use super::float::Float;
use super::frame::FrameMessage;
use super::friends::{FriendsMessage, FriendsView};
use super::home::Home;
use super::hubs::HubView;
use super::lobby::Lobby;
use super::menu::{Item, Menu, Target};
use super::peek::Whom;
use super::preferences::{NatTest, Preferences, ServersTest, Tab};
use super::profile::{Place, Profile};
use super::safety::{self, Safety};
use super::share::{Choosable, Found, Kinds, Page, Share, ShareMessage, SoundChoice};
use super::shell::Mini;
use super::stage::{Heard, Owner, StageMessage, Tile};
use super::theme::{Kind, Tone};
use super::toast::{self, Toast};
use super::{fonts, theme};
use crate::app::alerts::Topic;
use crate::app::{
    CallPlace, Carry, CarryMessage, DeviceChoice, Drawing, HubDialog, HubLive, HubMessage, HubPage,
    Hubs, Message, MoreMessage, ProfileMessage, Question,
};
use crate::chat::{Attachment, Author, Chat, ChatMessage, FileCard, Line, Recipient};
use crate::friends::{Circle, Doubt, Live, Trouble};
use crate::pictures::Picture;
use crate::ping::Pings;
use crate::portraits::Portraits;
use crate::shortcuts::Action;
use crate::update::Status;

mod keyboard;

/// A menor janela.
const SMALLEST: Size = Size::new(840.0, 440.0);
const USUAL: Size = Size::new(1280.0, 800.0);
/// Maximizada em um monitor de 1440p, com a escala em 125%.
const WIDE: Size = Size::new(2048.0, 1104.0);

fn simulate(element: Element<'_, Message>, size: Size) -> Simulator<'_, Message> {
    fonts::begin();
    let settings = Settings {
        fonts: fonts::FILES.iter().map(|file| (*file).into()).collect(),
        default_font: fonts::REGULAR,
        ..Settings::default()
    };
    Simulator::with_size(settings, size, element)
}

/// A tela como sai no monitor, ponto por ponto, com esta escala do Windows. As fotos do `Simulator`
/// saem sempre no dobro do tamanho, e nelas nenhum serrilhado aparece.
fn real_shot(
    element: Element<'_, Message>,
    size: Size,
    tone: Tone,
    scale: f32,
) -> image::RgbaImage {
    later_shot(element, size, tone, scale, std::time::Duration::ZERO)
}

/// O mesmo, depois deste tempo na tela.
fn later_shot(
    element: Element<'_, Message>,
    size: Size,
    tone: Tone,
    scale: f32,
    after: std::time::Duration,
) -> image::RgbaImage {
    use iced::advanced::renderer::{Headless, Style};
    use iced::theme::Base;
    use iced_test::runtime::{UserInterface, user_interface::Cache};

    // Quem abre as letras é o `Simulator`.
    drop(simulate(iced::widget::space().into(), size));
    let new = <iced::Renderer as Headless>::new(fonts::REGULAR, 16.into(), None);
    let mut renderer = iced_test::futures::futures::executor::block_on(new).unwrap();
    let mut screen = UserInterface::build(element, size, Cache::default(), &mut renderer);
    let (theme, away) = (theme::new(tone), iced::mouse::Cursor::Unavailable);
    let redraw = iced::window::Event::RedrawRequested(std::time::Instant::now() + after);
    let clipboard = &mut iced::advanced::clipboard::Null;
    let events = [iced::Event::Window(redraw)];
    let _ = screen.update(&events, away, &mut renderer, clipboard, &mut Vec::new());
    let base = theme.base();
    screen.draw(&mut renderer, &theme, &Style { text_color: base.text_color }, away);
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "tamanho de tela")]
    let points = |length: f32| (length * scale).round() as u32;
    let (width, height) = (points(size.width), points(size.height));
    let whole = Size::new(width, height);
    let all = renderer.screenshot(whole, scale, base.background_color);
    image::RgbaImage::from_raw(width, height, all).unwrap()
}

/// O convite da sala vazia fica no meio da caixa, em qualquer escala do Windows.
#[test]
fn the_invite_sits_in_the_middle_of_its_box() {
    #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "tamanho de tela")]
    let point = |at: f32, scale: f32| (at * scale).round() as u32;
    let alone = room(0);
    for scale in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let view = call(Language::PortugueseBrazil.texts(), &alone, &[]).view();
        let picture = real_shot(view, USUAL, Tone::Oled, scale);
        // As linhas claras em uma faixa de colunas, na altura do convite.
        let bright = |from: f32, to: f32, least: u8| {
            let rows = point(650.0, scale)..point(700.0, scale);
            let is_bright = |y: &u32| {
                let mut columns = point(from, scale)..point(to, scale);
                columns.any(|x| picture.get_pixel(x, *y).0[1] > least)
            };
            let all: Vec<_> = rows.filter(is_bright).collect();
            (all[0] + all[all.len() - 1]) as f32 / 2.0
        };
        let (letters, edges) = (bright(517.0, 524.0, 140), bright(845.0, 850.0, 45));
        assert!((letters - edges).abs() <= 1.0, "{scale}: letras {letters}, caixa {edges}");
    }
}

/// Uma diagonal desenhada em SVG anda sempre o mesmo tanto de uma linha de pontos para a outra. Um ponto
/// a mais no desenho fazia uma linha sumir, e a diagonal ganhava um degrau.
#[test]
fn drawings_have_no_steps_at_any_scale() {
    const LINE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 60 60"><path d="M0 60 60 0" stroke="#fff" stroke-width="6"/></svg>"##;
    let handle = iced::widget::svg::Handle::from_memory(LINE.as_bytes());
    for scale in [1.0, 1.25, 1.5, 1.75] {
        for (side, from) in [(41.0, 10.0), (45.0, 10.3), (58.0, 11.7), (50.6, 12.1)] {
            let line = iced::widget::svg(handle.clone()).width(side).height(side);
            let place = iced::widget::container(line).padding(from);
            let picture = real_shot(place.into(), Size::new(100.0, 100.0), Tone::Oled, scale);
            let middles = picture.rows().filter_map(|row| {
                let weight = |(x, point): (u32, &image::Rgba<u8>)| {
                    (f64::from(x) * f64::from(point.0[1]), f64::from(point.0[1]))
                };
                let sum = |a: (f64, f64), b: (f64, f64)| (a.0 + b.0, a.1 + b.1);
                let (at, all) = (0..).zip(row).map(weight).fold((0.0, 0.0), sum);
                (all > 300.0).then_some(at / all)
            });
            let middles: Vec<_> = middles.collect();
            assert!(middles.len() > 30, "{} linhas", middles.len());
            // As pontas são cortadas na diagonal, e ali o meio anda diferente.
            for pair in middles[10..middles.len() - 10].windows(2) {
                let step = pair[0] - pair[1];
                assert!((step - 1.0).abs() < 0.3, "{step} em {scale}, de {side} e {from}");
            }
        }
    }
}

/// A chamada dos membros com Leo, que é meu amigo, em um jogo de nome comprido, e eu em um curto.
fn playing_circle(name: &str) -> (Circle, Portraits) {
    let (leo, mut circle, mut icons) = (PublicKey([2; 32]), circle(), Portraits::default());
    icons.set_icon(Some(leo), Some(game_points().into()));
    let who = &mut circle.lives.get_mut(&leo).unwrap().snapshot.people[0];
    who.playing = Some(Playing { name: name.into(), ..playing().clone() });
    (circle, icons)
}

/// Nos membros, a frase não aparece mais. À direita fica o ícone do jogo e, ao lado, o de onde se ouve
/// música, que toma o lugar do jogo quando não há um. Só se sabe de mim e dos meus amigos.
#[test]
fn members_show_what_they_play_and_hear() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Member);
    for member in &mut hubs.lives[0].state.members {
        (member.online, member.phrase) = (true, "Só mais uma partida".into());
    }
    let (circle, mut icons) = playing_circle("Hades");
    let mut hearing = playing_circle("Hades").0;
    let leo = &mut hearing.lives.get_mut(&PublicKey([2; 32])).unwrap().snapshot.people[0];
    let player = nekoyobu_network::Player::YouTube;
    leo.playing = None;
    leo.listening = Some(nekoyobu_network::Listening { player, ..tune() });
    icons.set_icon(None, Some(game_points().into()));
    let (none, game, mine) = (Circle::default(), playing(), tune());
    let page = |circle, game, tune| {
        let mut view = hub_view(t, &servers, &hubs);
        view.home.friends = friends(t, circle);
        (view.home.playing, view.home.tune, view.portraits) = (game, tune, &icons);
        view.view(HubPage::Talk(0))
    };
    let mine = Some((&mine, false));
    let before = page(&circle, Some(game), mine);
    assert!(simulate(before, USUAL).find("Só mais uma partida").is_err());
    let shot = |circle, game, tune| real_shot(page(circle, game, tune), USUAL, Tone::Oled, 1.25);
    let nobody = shot(&none, None, None);
    // Onde algo mudou, de fora para dentro: sozinha, a música fica no lugar do jogo.
    let end = |picture: &image::RgbaImage| {
        let changed = picture.enumerate_pixels().zip(nobody.pixels());
        changed.filter(|((.., now), before)| now != before).map(|((x, ..), _)| x).max().unwrap()
    };
    let begin = |picture: &image::RgbaImage| {
        let changed = picture.enumerate_pixels().zip(nobody.pixels());
        changed.filter(|((.., now), before)| now != before).map(|((x, ..), _)| x).min().unwrap()
    };
    let (played, heard) = (shot(&none, Some(game), None), shot(&none, None, mine));
    let both = shot(&none, Some(game), mine);
    assert!(end(&played).abs_diff(end(&heard)) <= 2, "{} {}", end(&played), end(&heard));
    assert!(end(&both) == end(&played) && begin(&both) + 20 < begin(&played));
    assert!(shot(&circle, None, None) != nobody, "e o de um amigo");
    if std::env::var_os("FOTOS").is_some() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
        let picture = shot(&hearing, Some(game), mine);
        picture.save(folder.join("jogo-membros.png")).unwrap();
    }
}

/// Na chamada, quem é dono vê o botão dos sons antes do primeiro, e adiciona ali mesmo, até nove. Os
/// outros só o veem quando há o que tocar. Um clique toca.
#[test]
fn sounds_are_played_and_added_from_the_call() {
    use crate::app::extra::ExtraMessage;
    use nekoyobu_hub::{Role, Sound};
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(4);
    let shown = |role, many: usize, side| {
        let (servers, mut hubs) = lively_hub();
        let state = &mut hubs.lives[0].state;
        (state.role, state.running) = (role, "0.28.2".into());
        let sound =
            |id: usize| Sound { id: id as i64, name: format!("Som {id}"), sha256: String::new() };
        state.sounds = (1..=many).map(sound).collect();
        let open = || {
            let mut view = call(t, &snapshot, &[]);
            view.home = Home { hubs: &hubs, servers: &servers, ..view.home };
            simulate(CallView { side, ..view }.view(), USUAL)
        };
        let find = |label: &str| {
            let mut screen = open();
            screen.click(label).ok()?;
            screen.into_messages().next()
        };
        let mut screen = open();
        let board = screen.click(iced_test::selector::id(super::call::BOARD)).ok();
        let board = board.and_then(|_| screen.into_messages().next());
        (board, find(t.hub.sound_add), find("Som 1"))
    };
    let open = Some(Side::Sounds);
    let is_button = |it: &Option<Message>| matches!(it, Some(Message::ToggleSide(Side::Sounds)));
    assert!(is_button(&shown(Role::Owner, 0, None).0) && shown(Role::Member, 0, None).0.is_none());
    assert!(is_button(&shown(Role::Member, 1, None).0));
    let is_add = |it: &Option<Message>| {
        matches!(it, Some(Message::Hub(HubMessage::Extra(ExtraMessage::AddSoundHere))))
    };
    assert!(is_add(&shown(Role::Owner, 0, open).1) && is_add(&shown(Role::Owner, 8, open).1));
    assert!(shown(Role::Owner, 9, open).1.is_none() && shown(Role::Member, 3, open).1.is_none());
    let played = shown(Role::Member, 9, open).2;
    let is_played =
        matches!(played, Some(Message::Hub(HubMessage::Extra(ExtraMessage::PlaySound(1)))));
    assert!(is_played, "{played:?}");
    // Em qualquer largura, transmitindo com som, “Sair” continua inteiro e dentro da janela.
    let (servers, hubs) = lively_hub();
    let mut widths = (840_u16..1500).step_by(20).map(|width| {
        let size = Size::new(f32::from(width), 700.0);
        let mut view = call(t, &snapshot, &[]);
        view.home = Home { hubs: &hubs, servers: &servers, ..view.home };
        view.server = Some(0);
        let mut screen = simulate(view.view(), size);
        let leave = screen.find(t.room.leave).unwrap();
        let (whole, seen) = (leave.bounds(), leave.visible_bounds().unwrap());
        assert!(whole.x + whole.width < size.width - 20.0, "{whole:?} em {width}");
        assert!((whole.width - seen.width).abs() < 0.5, "{width}");
        whole.width
    });
    let first = widths.next().unwrap();
    assert!(widths.all(|width| (width - first).abs() < 0.5));
}

/// Na lista de amigos, os tempos de jogo terminam todos no mesmo lugar, com nome curto ou comprido, com ou
/// sem algo por ler. Em uma chamada, também com quem já está nela.
#[test]
fn times_played_line_up_on_the_right() {
    let t = Language::PortugueseBrazil.texts();
    let ago = |minutes: u64| {
        let ago = std::time::Duration::from_secs(minutes * 60 + 5);
        std::time::Instant::now().checked_sub(ago).unwrap()
    };
    let (mut circle, _) = playing_circle("League of Legends (TM) Client");
    let mut play = |key: u8, name: &str, minutes| {
        let live = circle.lives.get_mut(&PublicKey([key; 32])).unwrap();
        let game = Playing { name: name.into(), since: ago(minutes), icon: None };
        live.snapshot.people[0].playing = Some(game);
        live.talk.chat.unread
    };
    let unread = [play(1, "Hades", 9), play(2, "League of Legends (TM) Client", 113)];
    assert!(unread[0] == 0 && unread[1] > 0, "só um tem o que ler: {unread:?}");
    let person = |key: u8| nekoyobu_network::Person {
        identity: Some(PublicKey([key; 32])),
        ..person(PeerId(9), "Leo")
    };
    let (alone, together) = (Vec::new(), vec![person(1)]);
    for (can_invite, here) in [(false, &alone), (true, &alone), (true, &together)] {
        let friends = FriendsView { can_invite, here, ..friends(t, &circle) };
        let mut screen = simulate(Home { friends, ..home(t) }.view(), USUAL);
        let mut end = |time: &str| {
            let bounds = screen.find(time).unwrap().visible_bounds().unwrap();
            bounds.x + bounds.width
        };
        let ends = [end("9 min"), end("1 h 53 min")];
        assert!((ends[0] - ends[1]).abs() < 0.5, "{ends:?} {can_invite}");
        if std::env::var_os("FOTOS").is_some() && !can_invite {
            let folder =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
            let shot = screen.snapshot(&theme::new(Tone::Oled)).unwrap();
            assert!(shot.matches_image(folder.join("jogo-alinhado")).unwrap());
        }
    }
}

/// O volume dos sons do servidor é só dele, no painel da chamada e nas Preferências.
#[test]
fn server_sounds_have_their_own_volume() {
    use crate::app::extra::ExtraMessage;
    let (t, cues) = (Language::PortugueseBrazil.texts(), Sounds::default());
    let page = preferences(t, Tab::Sounds, &cues, &[]);
    let page = Preferences { home: Home { group_volume: 35, ..page.home }, ..page };
    // Um clique no número volta ao volume de fábrica, e só o dele.
    let sent = click(page.view(), WIDE, "35%");
    let is_its_own = |it: &Message| {
        let mut it = it;
        while let Message::Settle(inner) = it {
            it = inner;
        }
        matches!(it, Message::Hub(HubMessage::Extra(ExtraMessage::SoundsVolume(100))))
    };
    assert!(sent.len() == 1 && is_its_own(&sent[0]), "{sent:?}");
}

/// O tempo de jogo nunca sai da linha, por mais estreita que ela seja. Com um nome curto, fica logo depois
/// dele.
#[test]
fn the_time_played_stays_inside_the_line() {
    let hours = std::time::Duration::from_secs(47 * 3600 + 59 * 60);
    let since = std::time::Instant::now().checked_sub(hours).unwrap_or_else(|| playing().since);
    let bounds = |name: &str, width: f32| {
        let game = Playing { name: name.into(), since, ..playing().clone() };
        let line = super::friends::playing_line(&game, Some(&game_icon()), true, false);
        let line = iced::widget::container(line).width(width);
        let mut screen = simulate(line.into(), USUAL);
        let time = super::friends::played(&game);
        screen.find(time.as_str()).unwrap().visible_bounds().unwrap()
    };
    let long = "League of Legends (TM) Client";
    for width in [110.0, 150.0, 177.0, 240.0, 400.0] {
        let time = bounds(long, width);
        assert!(time.x + time.width <= width + 0.5, "{time:?} em {width}");
        // Inteiro, e não cortado para caber.
        assert!((time.width - bounds("Hades", 400.0).width).abs() < 0.5, "{time:?}");
    }
    assert!(bounds("Hades", 400.0).x < 80.0);
    if std::env::var_os("FOTOS").is_some() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
        let t = Language::PortugueseBrazil.texts();
        let (circle, icons) = playing_circle(long);
        let friends = FriendsView { portraits: &icons, ..friends(t, &circle) };
        let mut screen = simulate(Home { portraits: &icons, friends, ..home(t) }.view(), USUAL);
        let at = screen.find("Bia Fernandes").unwrap().visible_bounds().unwrap().center();
        screen.point_at(at);
        let moved = iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at });
        let _ = screen.simulate([moved]);
        let shot = screen.snapshot(&theme::new(Tone::Oled)).unwrap();
        assert!(shot.matches_image(folder.join("jogo-dentro")).unwrap());
    }
}

/// O nome do jogo e os da música que não cabem andam até o fim. O que cabe fica parado.
#[test]
#[ignore = "liga a animação no programa inteiro: rodar sozinho"]
fn long_names_roll_to_the_end() {
    super::motion::enable(true);
    let t = Language::PortugueseBrazil.texts();
    let game = |name: &str| Playing { name: name.into(), ..playing().clone() };
    let long = game("Shovel Knight: Treasure Trove, Specter of Torment");
    let short = game("Hades");
    // Sem duração, não há a barra, que anda de verdade.
    let length = std::time::Duration::ZERO;
    let heard = nekoyobu_network::Listening { length, ..tune() };
    let endless = nekoyobu_network::Listening {
        title: "Uma faixa com um nome comprido demais para caber aqui".into(),
        artist: "Os Gatos do Beco e a Orquestra da Meia-Noite de Santa Catarina".into(),
        ..heard.clone()
    };
    let second = std::time::Duration::from_secs(1);
    // O que há no cartão logo que ele abre, e depois de uns segundos.
    let card = |playing, listening, is_still, time| {
        let profile = Profile {
            playing: Some((playing, None)),
            listening: Some((listening, None)),
            is_still,
            ..stranger(t, false)
        };
        later_shot(profile.small(None), Size::new(320.0, 320.0), Tone::Oled, 1.25, second * time)
    };
    assert!(card(&long, &heard, false, 0) != card(&long, &heard, false, 4), "o jogo anda");
    assert!(card(&short, &endless, false, 0) != card(&short, &endless, false, 4), "a faixa anda");
    assert!(card(&short, &heard, false, 0) == card(&short, &heard, false, 4), "o que cabe, não");
    // Com outro programa na frente, nada anda.
    assert!(card(&long, &endless, true, 0) == card(&long, &endless, true, 4));
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    let list = |name: &str, time| {
        let (circle, icons) = playing_circle(name);
        let home = Home { portraits: &icons, ..home(t) };
        let friends = FriendsView { portraits: &icons, ..friends(t, &circle) };
        later_shot(Home { friends, ..home }.view(), USUAL, Tone::Oled, 1.25, second * time)
    };
    let treasure = "Shovel Knight: Treasure Trove";
    assert!(list(treasure, 0) != list(treasure, 4), "na lista de amigos também");
    if std::env::var_os("FOTOS").is_some() {
        for time in [0, 4] {
            let save = |picture: image::RgbaImage, name: &str| {
                picture.save(folder.join(format!("{name}-{time}.png"))).unwrap();
            };
            save(card(&long, &endless, false, time), "jogo-perfil");
            save(list(treasure, time), "jogo-amigos");
        }
    }
    super::motion::enable(false);
}

/// `ESCALA=antes cargo test -p nekoyobu real_size -- --ignored` deixa as fotos em `target/escala`.
#[test]
#[ignore = "tira fotos para comparar"]
fn real_size() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/escala");
    std::fs::create_dir_all(&folder).unwrap();
    let name = std::env::var("ESCALA").unwrap_or_else(|_| "agora".into());
    let (t, sounds) = (Language::PortugueseBrazil.texts(), Sounds::default());
    let (some, speaking) = (room(4), [PeerId(0)]);
    for scale in [1.0, 1.25, 1.5] {
        let update =
            Preferences { update: &Status::Latest, ..preferences(t, Tab::Updates, &sounds, &[]) };
        let all: [(&str, Element<'_, Message>); 3] = [
            ("atualizar", update.view()),
            ("inicio", Home { invite: "", ..home(t) }.view()),
            ("chamada", call(t, &some, &speaking).view()),
        ];
        for (screen, element) in all {
            let picture = real_shot(element, USUAL, Tone::Oled, scale);
            picture.save(folder.join(format!("{screen}-{scale}-{name}.png"))).unwrap();
        }
    }
}

/// O que dá para clicar nesta tela com este texto.
fn click(element: Element<'_, Message>, size: Size, label: &str) -> Vec<Message> {
    let mut screen = simulate(element, size);
    screen.click(label).unwrap_or_else(|error| panic!("“{label}” em {size:?}: {error}"));
    screen.into_messages().collect()
}

fn home(t: &'static Texts) -> Home<'static> {
    Home {
        t,
        dark: true,
        nickname: "Gabriel",
        portraits: portraits(),
        invite: "NEKO-K7QWMRT4XH2PZN8CASWAVABKXLRHTKY",
        bad_invite: false,
        pasted: None,
        rooms: &[],
        now: 1_800_000_000,
        forgetting: None,
        renaming: None,
        me: Some(PublicKey([1; 32])),
        open: nobody(),
        here: None,
        game: None,
        playing: None,
        tune: None,
        radio: None,
        mood: Mood::Online,
        phrase: "",
        mute: MuteState::default(),
        group_volume: 60,
        music_volume: (50, false),
        music: None,
        friends: friends(t, Box::leak(Box::default())),
        only_friends: false,
        blurs: false,
        hides_channels: false,
        servers: &[],
        hubs: no_hubs(),
        mini: None,
        known: &[],
        friends_leave: false,
        online: Some(12),
        peeked: None,
    }
}

/// Um jogo aberto há uma hora e vinte.
fn playing() -> &'static Playing {
    static ONE: LazyLock<Playing> = LazyLock::new(|| Playing {
        name: "Counter-Strike 2".into(),
        since: std::time::Instant::now()
            .checked_sub(std::time::Duration::from_secs(4980))
            .unwrap_or_else(std::time::Instant::now),
        icon: None,
    });
    &ONE
}

/// O ícone de um jogo, com as pontas transparentes.
fn game_points() -> Vec<u8> {
    let side = nekoyobu_network::GAME_ICON;
    let dot = |at: u32| {
        let (x, y) = (f64::from(at % side) - 19.5, f64::from(at / side) - 19.5);
        let alpha = if x.hypot(y) < 19.0 { 255 } else { 0 };
        let is_eye = x.hypot(y) < 7.0;
        if is_eye { [255, 240, 120, alpha] } else { [40, 110, 235, alpha] }
    };
    (0..side * side).flat_map(dot).collect()
}

fn game_icon() -> Handle {
    let side = nekoyobu_network::GAME_ICON;
    Handle::from_rgba(side, side, game_points())
}

/// A tela inicial, com a pergunta sobre uma sala por cima.
fn asked(home: Home<'_>) -> Element<'_, Message> {
    iced::widget::stack![home.view()].push(home.question(None)).into()
}

/// A lista ao lado. Quem estiver em `circle` está online.
fn friends<'a>(t: &'static Texts, circle: &'a Circle) -> FriendsView<'a> {
    static ALL: LazyLock<Vec<Friend>> = LazyLock::new(|| {
        let friend = |index: u8, name: &str, bond| Friend {
            code: code(PublicKey([index; 32])),
            key: PublicKey([index; 32]).to_string(),
            name: name.into(),
            bond,
            ..Friend::default()
        };
        vec![
            friend(1, "Leo", Bond::Friends),
            friend(2, "Bia Fernandes", Bond::Friends),
            friend(3, "Garçom Anônimo", Bond::Friends),
            friend(4, "Um nome comprido demais", Bond::Friends),
            friend(5, "Duda", Bond::Wants),
            friend(6, "", Bond::Asked),
            friend(7, "Recusado", Bond::Refused),
        ]
    });
    let code = Some("9BE7-N63F-9MHS");
    FriendsView {
        t,
        is_on: true,
        code,
        portraits: portraits(),
        friends: &ALL,
        folders: &[],
        people: &[],
        circle,
        can_invite: false,
        here: &[],
        elsewhere: false,
    }
}

fn no_hubs() -> &'static Hubs {
    Box::leak(Box::default())
}

/// A mesma conversa, em um servidor novo e com tudo o que cabe nela.
fn lively_hub() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Named, Poll, Reply, Report, Sound, Tally};
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    let [me, leo, bia] = [1, 2, 3].map(|it| PublicKey([it; 32]));
    let live = &mut hubs.lives[0];
    live.state.running = env!("CARGO_PKG_VERSION").into();
    let pages = live.state.pages.get_mut(&1).unwrap();
    pages.all[0].pinned = true;
    let first = pages.all[0].clone();
    pages.all[1].post.reply = Some(Reply { to: 1, of: String::new(), signature: String::new() });
    pages.all[1].quoted = Some(Box::new(first.clone()));
    let mut gone = pages.all[2].clone();
    gone.post.reply = Some(Reply { to: 99, of: String::new(), signature: String::new() });
    pages.all[2] = gone;
    let options = ["Dust 2", "Mirage", "Nuke"].map(str::to_owned);
    let poll = Poll::draft("Que mapa no sábado?", &options, false).unwrap();
    let mut asked = first.clone();
    (asked.id, asked.pinned, asked.post.files) = (4, false, Vec::new());
    asked.post.text = poll.text();
    asked.post.poll = Some(poll);
    let votes = vec![(me, vec![1]), (leo, vec![1]), (bia, vec![0])];
    asked.tally = Some(Tally { votes, closed: false });
    let reaction = |emoji: &str, who: &[PublicKey]| nekoyobu_hub::Reaction {
        emoji: emoji.into(),
        who: who.to_vec(),
    };
    pages.all[1].reactions = vec![reaction("👍", &[me, leo, bia]), reaction("🔥", &[leo])];
    pages.all.push(asked);
    live.state.pins.insert(1, vec![first]);
    let brief = |id, text: &str| nekoyobu_hub::Brief {
        id,
        at: 1_790_000_000_000,
        by: Named { key: leo, name: "Leo".into() },
        text: text.into(),
    };
    live.state.briefs =
        Some(vec![brief(2, "Ver com a Bia o horário do campeonato."), brief(1, "Olho no spam.")]);
    let sound = |id, name: &str| Sound { id, name: name.into(), sha256: String::new() };
    let names = ["Buzina", "Aplausos", "Vitória", "Grilo", "Ó o cara aí"];
    live.state.sounds = (1..).zip(names).map(|(id, name)| sound(id, name)).collect();
    let named = |key, name: &str| Named { key, name: name.into() };
    live.state.reports = vec![Report {
        id: 1,
        at: 1_790_000_000_000,
        by: named(bia, "Bia Fernandes"),
        about: named(leo, "Leo"),
        place: "geral".into(),
        message: 1,
        text: "Uma mensagem que incomodou alguém.".into(),
        files: 1,
        reason: "Está me ofendendo desde ontem.".into(),
    }];
    live.state.version += 1;
    live.arrange(Some(me));
    live.reply_for_photo(1);
    (servers, hubs)
}

/// Um canal de atendimento com a conversa de duas pessoas, e um de avisos.
fn desk_hub() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Mode, Reaction};
    let (servers, mut hubs) = lively_hub();
    let live = &mut hubs.lives[0];
    let [me, leo, bia] = [1, 2, 3].map(|key| PublicKey([key; 32]));
    live.state.role = nekoyobu_hub::Role::Owner;
    live.state.channels[0].name = "abrir-ticket".into();
    live.state.channels[0].mode = Some(Mode::Tickets);
    live.state.channels[1].name = "novidades".into();
    live.state.channels[1].mode = Some(Mode::Notices);
    let pages = live.state.pages.get_mut(&1).unwrap();
    pages.all.truncate(3);
    for (said, whose) in pages.all.iter_mut().zip([leo, leo, bia]) {
        said.whose = Some(whose);
        said.pinned = false;
    }
    pages.all[0].reactions = vec![
        Reaction { emoji: "👍".into(), who: vec![me, leo] },
        Reaction { emoji: "❤️‍🔥".into(), who: vec![leo] },
    ];
    live.to = Some((1, leo));
    live.replying = None;
    live.state.version += 1;
    live.arrange(Some(me));
    hubs.page = Some(HubPage::Talk(0));
    (servers, hubs)
}

/// Alguns stickers feitos do mesmo desenho.
fn stickers() -> Vec<crate::stickers::Sticker> {
    use crate::stickers::{Form, Look, Sticker, make};
    let draft = draft();
    let cut = crate::portraits::Cut::new(crate::portraits::Shape::Sticker);
    let looks = [(Form::Whole, false), (Form::Rounded, true), (Form::Circle, true)];
    let all = looks.map(|(form, outline)| {
        let made = make(&draft, cut, Look { form, outline }, 160);
        let handle = Handle::from_rgba(160, 160, made.into_raw());
        Sticker { path: "sticker-1.png".into(), picture: Picture::Ready(handle, (160, 160)) }
    });
    all.iter().cycle().take(6).cloned().collect()
}

/// Quem cuida vem primeiro, depois cada cargo que pediu o seu lugar, e no fim quem está fora.
#[test]
fn members_are_grouped_by_grade() {
    use nekoyobu_hub::{Grade, Role};
    let (servers, mut hubs) = hub(Role::Owner);
    let state = &mut hubs.lives[0].state;
    let named = |key: u8, name: &str, grades: &[i64], online| {
        let mut member = state.members[2].clone();
        (member.key, member.name) = (PublicKey([key; 32]), name.into());
        (member.grades, member.online) = (grades.to_vec(), online);
        member
    };
    let new = [
        named(10, "Robô", &[1, 2], true),
        named(11, "Duda", &[2], true),
        named(12, "Caio", &[2], false),
        named(13, "Zeca", &[], true),
    ];
    state.members.extend(new);
    let grade = |id, name: &str, apart| Grade {
        id,
        name: name.into(),
        color: 0,
        powers: Vec::new(),
        apart: Some(apart),
    };
    state.grades = vec![grade(1, "BOTs", true), grade(2, "Moderadores", true)];
    let t = Language::PortugueseBrazil.texts();
    let names = |hubs: &Hubs| {
        let state = &hubs.lives[0].state;
        let groups = super::hubs::grouped(t, &state.members, &state.grades);
        let names = |all: Vec<(usize, &nekoyobu_hub::Member)>| {
            all.into_iter().map(|(_, it)| it.name.clone()).collect::<Vec<_>>().join(" ")
        };
        groups.into_iter().map(|(name, all)| format!("{name}: {}", names(all))).collect::<Vec<_>>()
    };
    assert_eq!(
        names(&hubs),
        [
            "Administração: Gabriel Leo",
            "BOTs: Robô",
            "Moderadores: Duda",
            "Online: Zeca",
            "Offline: Bia Fernandes Caio"
        ]
    );
    hubs.lives[0].state.grades[1].apart = Some(false);
    assert_eq!(names(&hubs)[2], "Online: Duda Zeca");
    // O cargo não muda a ordem, nem os acentos.
    let state = &mut hubs.lives[0].state;
    state.members[0].name = "Élio".into();
    assert_eq!(names(&hubs)[0], "Administração: Élio Leo");
    hubs.lives[0].state.members[0].name = "Ótimo".into();
    assert_eq!(names(&hubs)[0], "Administração: Leo Ótimo");
    hubs.page = Some(HubPage::Talk(0));
    let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
    assert!(simulate(page, USUAL).find("BOTS · 1").is_ok());
}

/// Quem atende vê só a conversa com quem escolheu, e quem não cuida não escreve nos avisos.
#[test]
fn a_desk_shows_one_talk_at_a_time() {
    use crate::app::extra::ExtraMessage;
    let (servers, mut hubs) = desk_hub();
    let leo = PublicKey([2; 32]);
    for language in Language::ALL {
        let t = language.texts();
        let staff = hub_view(t, &servers, &hubs);
        let page = |view: HubView<'_>, words: &str| {
            simulate(view.view(HubPage::Talk(0)), USUAL).find(words).is_ok()
        };
        assert!(page(staff, &(t.hub.only_them)("Leo")));
        assert!(!page(staff, &(t.hub.only_them)("Bia Fernandes")), "a outra conversa espera");
        let sent = click(staff.view(HubPage::Talk(0)), USUAL, t.hub.ticket_all);
        let is_all =
            |it: &Message| matches!(it, Message::Hub(HubMessage::Extra(ExtraMessage::To(None))));
        assert!(sent.iter().any(is_all), "{sent:?}");
        let sent = click(staff.view(HubPage::Talk(0)), USUAL, "2");
        let is_mine =
            |it: &Message| matches!(it, Message::Hub(HubMessage::React(1, emoji)) if emoji == "👍");
        assert!(sent.iter().any(is_mine), "{sent:?}");
    }
    let t = Language::PortugueseBrazil.texts();
    hubs.lives[0].state.role = nekoyobu_hub::Role::Member;
    let member = |hubs: &Hubs, words: &str| {
        let view = HubView { me: Some(leo), ..hub_view(t, &servers, hubs) };
        simulate(view.view(HubPage::Talk(0)), USUAL).find(words).is_ok()
    };
    assert!(member(&hubs, t.hub.ticket_note) && !member(&hubs, t.hub.ticket_all));
    assert!(member(&hubs, t.hub.only_you));
    hubs.lives[0].channel = Some(2);
    assert!(member(&hubs, t.hub.notices_note));
}

/// A lista com três categorias: uma aberta, uma fechada com alguém falando e uma vazia.
fn sorted_hub() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Category, Sign};
    let (mut servers, mut hubs) = lively_hub();
    let state = &mut hubs.lives[0].state;
    let mut extra = state.channels[2].clone();
    (extra.id, extra.name) = (4, "clipes".into());
    state.channels.push(extra);
    let mut second = state.voices[1].clone();
    (second.id, second.name) = (3, "time dois".into());
    state.voices.push(second);
    let category =
        |id, name: &str, rooms: &[Sign]| Category { id, name: name.into(), rooms: rooms.to_vec() };
    state.categories = vec![
        category(
            1,
            "Counter-Strike",
            &[Sign::Text(3), Sign::Text(4), Sign::Voice(2), Sign::Voice(3)],
        ),
        category(2, "Conversa fiada", &[Sign::Text(2), Sign::Voice(1)]),
        category(3, "Música", &[]),
    ];
    servers[0].folded = vec![2];
    hubs.lives[0].replying = None;
    (servers, hubs)
}

/// Voz recolhe os canais de voz como uma categoria, com imagem de fundo ou não: só sobra onde há gente. O
/// título continua ali, com quantos são, para abrir de novo.
#[test]
fn voice_channels_fold_under_their_title() {
    let t = Language::PortugueseBrazil.texts();
    let (mut servers, mut hubs) = hub(nekoyobu_hub::Role::Member);
    hubs.page = Some(HubPage::Talk(0));
    let title = format!("{} · 2", t.hub.voices.to_uppercase());
    let has = |servers: &[SavedServer], hubs: &Hubs, name: &str| {
        let page = hub_view(t, servers, hubs).view(HubPage::Talk(0));
        simulate(page, USUAL).find(name).is_ok()
    };
    assert!(has(&servers, &hubs, "voz") && has(&servers, &hubs, "jogos"));
    servers[0].folded = vec![SavedServer::VOICES];
    assert!(has(&servers, &hubs, "voz") && !has(&servers, &hubs, "jogos"), "só onde há gente");
    assert!(has(&servers, &hubs, "# memes"), "os de texto não mudam");
    for voice in &mut hubs.lives[0].state.voices {
        voice.people.clear();
    }
    assert!(!has(&servers, &hubs, "voz") && has(&servers, &hubs, &title));
    let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
    let sent = click(page, USUAL, &title);
    assert!(matches!(sent[..], [Message::Hub(HubMessage::Fold(0, SavedServer::VOICES))]));
}

/// O título abre e fecha, uma fechada ainda mostra onde há gente, e cada canal muda pelo menu.
#[test]
fn categories_fold_and_channels_move_between_them() {
    use nekoyobu_hub::Sign;
    let (servers, mut hubs) = sorted_hub();
    hubs.page = Some(HubPage::Talk(0));
    for language in Language::ALL {
        let t = language.texts();
        let view = || hub_view(t, &servers, &hubs);
        let page = || view().view(HubPage::Talk(0));
        let sent = click(page(), USUAL, "COUNTER-STRIKE · 4");
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Fold(0, 1))]), "{sent:?}");
        let has = |words: &str| simulate(page(), USUAL).find(words).is_ok();
        assert!(has("# clipes") && has("time dois"), "aberta");
        // A segunda está fechada: a voz tem gente e o texto tem algo por ler.
        assert!(has("voz") && has("# jogos"));
        let mut quiet = servers.clone();
        quiet[0].quiet.insert("2".into(), u64::MAX);
        let page = hub_view(t, &quiet, &hubs).view(HubPage::Talk(0));
        assert!(simulate(page, USUAL).find("# jogos").is_err(), "sem novidade, some");
        let (_, items) = view().category_list(0, Sign::Text(4)).unwrap();
        assert_eq!(items.len(), 3, "as outras duas, e fora");
        assert_eq!(view().category_list(0, Sign::Text(1)).unwrap().1.len(), 3);
        let tall = Size::new(1264.0, 2200.0);
        let sent = keyboard::sent_by(view().dialog(HubDialog::Category(1), None), tall);
        for (room, to) in [(Sign::Text(3), None), (Sign::Text(2), Some(1))] {
            let is_it = |it: &Message| {
                matches!(it, Message::Hub(HubMessage::Place(0, of, into))
                    if (*of, *into) == (room, to))
            };
            assert!(sent.iter().any(is_it), "{room:?}: {sent:?}");
        }
    }
}

/// No botão direito sobre um servidor: silenciar, o meu apelido nele e sair.
#[test]
fn a_server_has_its_own_menu() {
    for language in Language::ALL {
        let t = language.texts();
        for (role, leaves) in
            [(nekoyobu_hub::Role::Member, true), (nekoyobu_hub::Role::Owner, false)]
        {
            let (mut servers, mut hubs) = hub(role);
            hubs.lives[0].state.is_newest = true;
            let label = if leaves { t.hub.leave } else { t.hub.remove };
            let view = hub_view(t, &servers, &hubs);
            let (_, items) = view.server_menu(0).unwrap();
            assert!(matches!(items[0], Item::More(_, Target::QuietServer(0))));
            assert!(matches!(items[1], Item::Action(name, _) if name == t.hub.nick_edit));
            assert!(matches!(items[2], Item::Danger(name, _) if name == label));
            let sent = click(view.dialog(HubDialog::Leave(0), None), SMALLEST, label);
            assert!(matches!(sent[..], [Message::Hub(HubMessage::LeaveFrom(0))]), "{sent:?}");
            drop(items);
            // O que fica neste computador primeiro para de funcionar aqui.
            servers[0].here = true;
            servers[0].quiet.insert(SavedServer::WHOLE.into(), u64::MAX);
            let (_, items) = hub_view(t, &servers, &hubs).server_menu(0).unwrap();
            assert_eq!(items.len(), if leaves { 3 } else { 2 });
            assert!(matches!(items[0], Item::Action(name, _) if name == t.hub.unquiet_server));
        }
    }
}

/// Em Privacidade, três conversas. As outras, no quadro que as mostra todas.
#[test]
fn only_a_few_conversations_are_listed() {
    use super::safety::SafetyMessage as Said;
    let (log, _) = threat();
    let named = |at: usize| crate::journal::CallLog { room: format!("Sala {at}"), ..log.clone() };
    let logs: Vec<_> = (1..=5).map(named).collect();
    let (sounds, devices) = (Sounds::default(), choices());
    let tall = Size::new(1280.0, 1600.0);
    for language in Language::ALL {
        let t = language.texts();
        let page = |calls| {
            let safety = Safety { calls: Some(calls), blocked: &[], friends: true, approval: true };
            Preferences { safety, ..preferences(t, Tab::Privacy, &sounds, &devices) }.view()
        };
        assert!(simulate(page(&logs), tall).find("Sala 3").is_ok());
        assert!(simulate(page(&logs), tall).find("Sala 4").is_err());
        assert!(simulate(page(&logs[..3]), tall).find(t.safety.record_all).is_err());
        let sent = click(page(&logs), tall, t.safety.record_all);
        assert!(matches!(sent[..], [Message::Safety(Said::All(true))]), "{sent:?}");
        assert!(simulate(safety::all_calls(t, &logs, None), tall).find("Sala 5").is_ok());
        let sent = click(safety::all_calls(t, &logs, None), SMALLEST, t.actions.close);
        assert!(matches!(sent[..], [Message::Safety(Said::All(false))]), "{sent:?}");
    }
}

/// Recolhido, um canal de voz não diz quem está nele, nem que há alguém. Entrar continua no nome.
#[test]
fn a_voice_channel_hides_who_is_in_it() {
    use nekoyobu_hub::Sign;
    let (mut servers, mut hubs) = lively_hub();
    hubs.page = Some(HubPage::Talk(0));
    let voice = hubs.lives[0].state.voices[0].id;
    for language in Language::ALL {
        let t = language.texts();
        for is_shut in [false, true] {
            servers[0].shut = if is_shut { vec![voice] } else { Vec::new() };
            // Do lado da lista, sem contar os membros à direita.
            let list = || {
                let view = hub_view(t, &servers, &hubs);
                iced::widget::container(view.rooms(0, &servers[0], &hubs.lives[0], false))
                    .width(260)
                    .into()
            };
            assert_eq!(simulate(list(), USUAL).find("Leo").is_err(), is_shut);
            let sent = click(list(), USUAL, "voz");
            assert!(
                matches!(sent[..], [Message::Hub(HubMessage::JoinVoice(0, id))] if id == voice)
            );
            let sent = click(list(), USUAL, &format!("{} · 2", t.hub.voices.to_uppercase()));
            assert!(
                matches!(sent[..], [Message::Hub(HubMessage::Fold(0, SavedServer::VOICES))]),
                "{sent:?}"
            );
            let by_key = keyboard::sent_by(list(), USUAL);
            let is_arrow =
                |it: &Message| matches!(it, Message::Hub(HubMessage::Shut(0, id)) if *id == voice);
            assert!(by_key.iter().any(is_arrow));
            let label = if is_shut { t.hub.voice_open } else { t.hub.voice_shut };
            let view = hub_view(t, &servers, &hubs);
            let (_, items) = view.sign_options(0, Sign::Voice(voice)).unwrap();
            assert!(items.iter().any(|it| matches!(it, Item::Action(name, _) if *name == label)));
            // Na tela inicial, o canal continua ali, com a seta que o abre de novo.
            let side = || Home { servers: &servers, hubs: &hubs, ..home(t) }.list();
            assert!(simulate(side(), USUAL).find("voz").is_ok());
            assert_eq!(simulate(side(), USUAL).find("Leo").is_err(), is_shut);
            assert!(keyboard::sent_by(side(), USUAL).iter().any(is_arrow));
        }
    }
}

/// Uma conversa em um servidor, com quem manda e quem espera.
fn hub(role: nekoyobu_hub::Role) -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{
        Attached, Channel, Doing, Limits, Member, Pages, Phase, Post, Role, Said, State,
        VoiceChannel,
    };
    let member = |key: u8, name: &str, role, online| Member {
        key: PublicKey([key; 32]),
        name: name.into(),
        role,
        online,
        mood: Mood::default(),
        phrase: String::new(),
        face: None,
        banner: None,
        effect: None,
        grades: Vec::new(),
        hushed: Vec::new(),
        guarded: false,
        bot: false,
        made: false,
        real: None,
        color: None,
        muted: None,
        whispers: false,
        on_phone: online && key == 2,
    };
    let said = |id, key: u8, name: &str, text: &str, files| Said {
        id,
        author: PublicKey([key; 32]),
        name: name.into(),
        post: Post {
            channel: 1,
            at: 1_790_000_000_000 + id.unsigned_abs() * 90_000,
            text: text.into(),
            files,
            signature: String::new(),
            reply: None,
            poll: None,
            to: None,
            small: None,
        },
        whose: None,
        reactions: Vec::new(),
        preview: None,
        edit: None,
        quoted: None,
        pinned: false,
        tally: None,
    };
    let file = |name: &str, size| Attached { sha256: name.into(), name: name.into(), size };
    let all = vec![
        said(
            1,
            2,
            "Leo",
            "Subi o mapa novo aqui, fica guardado para todo mundo.",
            vec![file("mapa-da-toca.zip", 48_300_000)],
        ),
        said(2, 1, "Gabriel", "Boa! Sábado às nove, então?", Vec::new()),
        said(
            3,
            3,
            "Bia Fernandes",
            "Eu vou. Levo a Duda, que entrou ontem e ainda não leu nada do que a gente combinou por aqui na semana passada.",
            Vec::new(),
        ),
    ];
    let channel = |id, name: &str, last, keep_days| Channel {
        circle: None,
        locked: None,
        id,
        name: name.into(),
        keep_days,
        last,
        access: None,
        slow: None,
        mode: Some(nekoyobu_hub::Mode::Open),
    };
    let voice = |id, name: &str, people: &[u8]| VoiceChannel {
        circle: None,
        locked: None,
        id,
        name: name.into(),
        secret: String::new(),
        pass: String::new(),
        access: None,
        allowed: Vec::new(),
        talk: None,
        host: None,
        people: people.iter().map(|key| PublicKey([*key; 32])).collect(),
        doing: people
            .iter()
            .enumerate()
            .map(|(at, key)| {
                let doing =
                    Doing { screen: at == 0, muted: at == 1, reduced: 40, ..Doing::default() };
                (PublicKey([*key; 32]), doing)
            })
            .collect(),
    };
    let mut state = State {
        phase: Phase::Open,
        server: "Toca dos gatos".into(),
        running: "0.11.0".into(),
        role,
        limits: Some(Limits { file: 100 << 20, total: 20 << 30, used: 34 << 27 }),
        channels: vec![
            channel(1, "geral", 3, None),
            channel(2, "jogos", 9, None),
            channel(3, "memes", 0, Some(30)),
        ],
        members: vec![
            member(1, "Gabriel", Role::Owner, true),
            member(2, "Leo", Role::Admin, true),
            member(3, "Bia Fernandes", Role::Member, false),
        ],
        voices: vec![voice(1, "voz", &[1, 2]), voice(2, "jogos", &[])],
        relay: true,
        waiting: vec![member(7, "Duda", Role::Member, true)],
        ..State::default()
    };
    if role == Role::Member {
        state.waiting.clear();
    }
    state.pages.insert(1, Pages { all, more: true, ready: true });
    let mut live = HubLive::default();
    (live.state, live.channel) = (state, Some(1));
    live.state.key = Some(PublicKey([9; 32]));
    live.arrange(Some(PublicKey([1; 32])));
    let saved = |name: &str, address: &str| SavedServer {
        name: name.into(),
        address: address.into(),
        setup: "x".into(),
        seen: [("1".into(), 3)].into(),
        ..SavedServer::default()
    };
    let servers = vec![saved("Toca dos gatos", "turma.exemplo.com"), saved("Só ideias", "")];
    let hubs = Hubs {
        lives: vec![live, HubLive::default()],
        name: "Toca dos gatos".into(),
        address: "turma.exemplo.com".into(),
        ..Hubs::default()
    };
    (servers, hubs)
}

/// A mesma conversa, com imagens, um vídeo e um link.
fn hub_with_pictures() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Attached, Role};
    let (servers, mut hubs) = hub(Role::Owner);
    let live = &mut hubs.lives[0];
    let file = |name: &str, size| Attached { sha256: name.into(), name: name.into(), size };
    let all = &mut live.state.pages.get_mut(&1).unwrap().all;
    all[0].post.text.clear();
    all[0].post.files = vec![file("toca.png", 900_000)];
    all[1].post.files = ["um.png", "dois.gif", "tres.jpg"].map(|name| file(name, 400_000)).to_vec();
    all[2].post.text = "olha esse https://youtu.be/abc".into();
    all[2].post.files = vec![file("jogada.mp4", 38_000_000)];
    live.state.version += 1;
    live.arrange(Some(PublicKey([1; 32])));
    let ids: Vec<_> =
        live.talk.chat.lines.iter().flat_map(|line| &line.files).map(|file| file.id).collect();
    for (at, id) in ids.iter().take(3).enumerate() {
        let shade = u8::try_from(60 * at).unwrap();
        let pixels = [250 - shade, 60 + shade, 150, 255].repeat(320 * 200);
        let handle = iced::widget::image::Handle::from_rgba(320, 200, pixels);
        live.talk.chat.draw(*id, Some(&Picture::Ready(handle, (320, 200))));
    }
    live.talk.chat.lines[2].preview = Some(crate::preview::LinkCard {
        link: "https://youtu.be/abc".into(),
        title: "Que gol foi esse? Melhores momentos".into(),
        site: "youtu.be".into(),
        picture: None,
    });
    (servers, hubs)
}

fn hub_view<'a>(t: &'static Texts, servers: &'a [SavedServer], hubs: &'a Hubs) -> HubView<'a> {
    Home { servers, hubs, ..home(t) }.hub()
}

/// Uma foto qualquer, como arquivo.
fn picture_file() -> Vec<u8> {
    let picture = image::RgbImage::from_fn(224, 224, |x, y| {
        image::Rgb([80 + (x / 2) as u8, 40, 100 + (y / 2) as u8])
    });
    let mut file = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
    file.into_inner()
}

/// Gerenciar, com esta parte aberta em todos os servidores.
fn opened(hubs: &mut Hubs, servers: &[SavedServer], section: crate::app::Section) {
    for saved in servers {
        hubs.managing.open(&saved.key, section);
    }
}

fn nobody() -> &'static HashSet<String> {
    static NONE: LazyLock<HashSet<String>> = LazyLock::new(HashSet::new);
    &NONE
}

/// Leo online, com quem se conversa, e uma mensagem de Bia por ler.
fn circle() -> Circle {
    let mut circle = Circle::default();
    for index in 1..=4 {
        let mut live = Live::default();
        if index < 3 {
            live.peer = Some(PeerId(u32::from(index)));
            live.snapshot.people = vec![person(PeerId(u32::from(index)), "Leo")];
        }
        circle.lives.insert(PublicKey([index; 32]), live);
    }
    circle.lives.get_mut(&PublicKey([2; 32])).unwrap().talk.chat.unread = 3;
    circle
}

fn saved_rooms() -> Vec<SavedRoom> {
    let room = |name: &str, people: &[&str], hours: u64| SavedRoom {
        pin: (hours == 5).then(String::new),
        keys: Vec::new(),
        name: name.to_owned(),
        people: people.iter().map(|name| (*name).to_owned()).collect(),
        last: 1_800_000_000 - hours * 3600,
        // A mais antiga só abre com quem a criou.
        key: if hours > 24 { "NEKO -".to_owned() } else { String::new() },
        favorite: hours == 0,
        // Só a primeira é minha.
        owner: (hours == 0).then(|| PublicKey([1; 32]).to_string()),
        only_owner: hours > 24,
        passing: false,
        changed: 0,
    };
    vec![
        room("Sala de Gabriel", &["Leo", "Bia"], 0),
        room("Sala de Ana Clara", &["Ana Clara", "Leo", "Mateus", "Duda", "Zé"], 5),
        room("Sala de Bia", &[], 24 * 3),
    ]
}

fn choices() -> Vec<DeviceChoice> {
    ["Padrão do sistema", "Microfone (HyperX SoloCast)"]
        .iter()
        .map(|name| DeviceChoice { id: None, name: (*name).to_owned() })
        .collect()
}

fn lobby<'a>(t: &'static Texts, devices: &'a [DeviceChoice]) -> Lobby<'a> {
    Lobby {
        t,
        nickname: "Gabriel",
        creating: true,
        owns: true,
        keep: true,
        guests: false,
        room_name: "",
        pin: "",
        inputs: devices,
        outputs: devices,
        input: None,
        output: None,
        level: 0.6,
        has_microphone: true,
        muted: true,
        mic_volume: 100,
        auto_gain: true,
        even_voices: true,
        cancel_echo: true,
        reduce_noise: false,
        threshold: None,
        skips: false,
        output_volume: 85,
        limit: Audio::USUAL_LIMIT,
        firewall: Firewall::Open,
        video: video(),
        cameras: cameras(),
        camera_on: false,
        preview: None,
    }
}

fn cameras() -> &'static CameraPage {
    static ALL: LazyLock<CameraPage> = LazyLock::new(|| {
        let camera = |name: &str| CameraInfo { id: name.into(), name: name.into() };
        CameraPage { cameras: Some(vec![camera("Logitech C920"), camera("OBS")]) }
    });
    &ALL
}

/// Quanto o gato se afasta do caminho dele, em pontos da tela, a cada passo da volta. Um olho
/// fechado muda o centro, então só vale até piscar.
#[test]
#[ignore = "mede o movimento do Loader"]
fn the_cat_moves_without_shaking() {
    const SIZE: f32 = 128.0;
    let mut worst = 0.0_f32;
    let mut before: Option<(f32, f32)> = None;
    let mut steps = Vec::new();
    for step in 0_u8..44 {
        let now = f32::from(step) / 80.0;
        let cat = iced::widget::container(super::loader::still(SIZE, now)).center(iced::Fill);
        let picture = pixels(cat.into(), Size::new(200.0, 200.0));
        let (mut x, mut y, mut all) = (0.0, 0.0, 0.0);
        for (column, row, point) in picture.enumerate_pixels() {
            // As partes brancas: a cor mais clara conta mais.
            let white = f32::from(point[0].min(point[1]).min(point[2])) / 255.0;
            if white > 0.1 {
                x += white * column as f32;
                y += white * row as f32;
                all += white;
            }
        }
        let here = (x / all, y / all);
        if let Some(before) = before {
            steps.push((here.0 - before.0, here.1 - before.1));
        }
        before = Some(here);
    }
    // O passo muda aos poucos. Um tremor aparece como um passo muito diferente dos vizinhos.
    for near in steps.windows(3) {
        let middle = |part: fn(&(f32, f32)) -> f32| {
            (part(&near[1]) - (part(&near[0]) + part(&near[2])) / 2.0).abs()
        };
        worst = worst.max(middle(|it| it.0)).max(middle(|it| it.1));
    }
    println!("maior salto: {worst:.3} ponto");
    assert!(worst < 0.15, "{worst}");
}

fn pixels(screen: Element<'_, Message>, size: Size) -> image::RgbaImage {
    shot(&mut simulate(screen, size))
}

fn shot(screen: &mut Simulator<'_, Message>) -> image::RgbaImage {
    let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
    static NEXT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let next = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let place = std::env::temp_dir().join(format!("turma-pontos-{}-{next}-", std::process::id()));
    let _ = shot.matches_image(&place);
    let start = place.file_name().unwrap().to_string_lossy().into_owned();
    let files = std::fs::read_dir(place.parent().unwrap()).unwrap().flatten();
    let mut files = files.filter(|it| it.file_name().to_string_lossy().starts_with(&start));
    let file = files.next().unwrap().path();
    let picture = image::open(&file).unwrap().to_rgba8();
    std::fs::remove_file(file).unwrap();
    picture
}

/// Uma tela pronta, como ela fica atrás de um quadro.
fn blurred(screen: Element<'_, Message>) -> Handle {
    let picture = pixels(screen, USUAL);
    crate::pictures::frosted(&picture, picture.dimensions()).unwrap()
}

/// Uma música no meio.
fn tune() -> nekoyobu_network::Listening {
    let length = std::time::Duration::from_secs(222);
    nekoyobu_network::Listening {
        player: nekoyobu_network::Player::default(),
        title: "Chuva no Telhado".into(),
        artist: "Os Gatos do Beco".into(),
        album: "Sete Vidas".into(),
        began: std::time::Instant::now()
            .checked_sub(length / 3)
            .unwrap_or_else(std::time::Instant::now),
        length,
        cover: None,
    }
}

fn room(people: usize) -> Snapshot {
    let names = [
        "Leo",
        "Bia",
        "Ana Clara",
        "Mateus",
        "Zé",
        "Rafa",
        "Duda",
        "Nina",
        "Caio",
        "Lia",
        "Téo",
        "Bruno",
        "Isa",
        "Max",
    ];
    let person = |(index, name): (usize, &&str)| Person {
        connected: index != 1,
        returning: index == 1,
        path: Some(if index == 2 { Path::Internet } else { Path::Local }),
        mic_muted: index >= 2,
        deafened: index == 3,
        identity: (index != 2).then_some(PublicKey([index as u8; 32])),
        unproven: false,
        ..person(PeerId(u32::try_from(index).unwrap()), name)
    };
    Snapshot {
        pin: Some(String::new()),
        phase: Phase::InRoom,
        room: "Sala de Gabriel".to_owned(),
        owner: Some(PublicKey([0; 32])),
        keeping: Keeping::Everyone,
        is_host: true,
        invite: Some(Invite {
            addresses: vec!["192.168.0.10:47800".parse().unwrap()],
            secret: "K7QWMRT4XH2PZN8C".to_owned(),
            server: None,
            lent: None,
        }),
        reach: Reach::Meeting,
        approval: true,
        arrivals: Vec::new(),
        people: names.iter().enumerate().take(people).map(person).collect(),
        video_limit: Each::default(),
        light_limit: None,
        key: None,
        undelivered: Vec::new(),
        transfers: Vec::new(),
        together: None,
    }
}

/// A chamada, ocupando a tela ou no canto.
fn mini(is_large: bool) -> Mini<'static> {
    static OTHERS: LazyLock<Vec<Person>> = LazyLock::new(|| room(2).people);
    Mini {
        others: &OTHERS,
        room: "voz",
        people: 3,
        lasted: std::time::Duration::from_secs(1452),
        is_sharing: false,
        place: Some((0, 1)),
        is_large,
        heard: Heard::default(),
        am_speaking: false,
    }
}

fn call<'a>(t: &'static Texts, snapshot: &'a Snapshot, speaking: &'a [PeerId]) -> CallView<'a> {
    let shown = mini(true);
    CallView {
        t,
        home: Home { mini: Some(shown), ..home(t) },
        lasted: shown.lasted,
        dark: true,
        nickname: "Gabriel",
        snapshot,
        server: None,
        mute: MuteState::default(),
        shortcuts: shortcuts(),
        known: &[],
        floating: false,
        doubted: doubted(),
        pings: pings(),
        code: Some("K7QW-MRT4-XH2P"),
        is_owner: true,
        room_name: "Toca dos gatos",
        new_pin: "",
        heard: Heard { speaking, silenced: &[] },
        am_speaking: true,
        has_microphone: true,
        copied: false,
        question: None,
        frost: None,
        leaving: None,
        leave_menu: false,
        audio_menu: false,
        share_menu: false,
        share_fold: None,
        drawing_stays: 3,
        side: None,
        friends: friends(t, Box::leak(Box::default())),
        chat: silent_chat(),
        showing: None,
        portraits: portraits(),
        dropping: false,
        audio: audio(),
        menu: None,
        tiles: &[],
        focus: None,
        zoom: Default::default(),
        camera_on: false,
        camera: None,
        video: video(),
        camera_preview: None,
        sharing: None,
        absent: 0,
        music: None,
        cinema: None,
        drawing: Box::leak(Box::default()),
        full_screen: None,
    }
}

/// Eu e a segunda pessoa com foto, para os dois casos aparecerem.
fn portraits() -> &'static Portraits {
    static ALL: std::sync::OnceLock<Portraits> = std::sync::OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = Portraits::default();
        for (id, from, to) in
            [(None, [255, 60, 150], [40, 20, 90]), (Some(PeerId(1)), [250, 200, 60], [20, 90, 120])]
        {
            let mix = |x: u32, part: usize| {
                u8::try_from((from[part] * (223 - x) + to[part] * x) / 223).unwrap()
            };
            let photo = image::RgbImage::from_fn(224, 224, |x, y| {
                let x = (x + y) / 2;
                image::Rgb([mix(x, 0), mix(x, 1), mix(x, 2)])
            });
            let mut file = std::io::Cursor::new(Vec::new());
            photo.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
            all.set(id, Some(file.into_inner().into()), None);
        }
        let mint = nekoyobu_network::Mint::random().unwrap();
        all.medals = nekoyobu_network::Medals::trusting(&mint);
        assert!(all.medals.assign(&mint, &code(PublicKey([0; 32])), 0, 1));
        for key in [1, 3] {
            assert!(all.medals.give(&mint, &code(PublicKey([key; 32])), (1, 1..=50), 1).is_some());
        }
        all
    })
}

/// A conta em um computador só, com o código já salvo.
fn one_computer() -> crate::app::Computers {
    let one =
        nekoyobu_storage::Computer { name: "Computador da sala".into(), ..Default::default() };
    crate::app::Computers {
        all: vec![(PublicKey([1; 32]), one, true)],
        is_main: true,
        from: None,
        is_locked: true,
        waiting: None,
    }
}

/// A minha foto é um GIF.
fn moving_portraits() -> Portraits {
    let path = std::env::temp_dir().join(format!("turma-gif-{}.gif", std::process::id()));
    let frame = |shade| {
        let picture = image::RgbaImage::from_pixel(64, 64, image::Rgba([shade, 60, 150, 255]));
        image::Frame::from_parts(picture, 0, 0, image::Delay::from_numer_denom_ms(100, 1))
    };
    let file = std::fs::File::create(&path).unwrap();
    image::codecs::gif::GifEncoder::new(file).encode_frames([frame(255), frame(90)]).unwrap();
    let draft = crate::portraits::open(&path).unwrap();
    let made = crate::portraits::make(&draft, crate::portraits::Cut::default()).unwrap();
    std::fs::remove_file(path).unwrap();
    let mut all = Portraits::default();
    all.set(None, Some(made.photo.into()), made.motion.map(Into::into));
    assert_eq!(all.only_talking(), Some(false));
    all
}

/// Uma foto deitada, com um círculo claro fora do meio.
fn draft() -> crate::portraits::Draft {
    let path = std::env::temp_dir().join(format!("turma-recorte-{}.png", std::process::id()));
    image::RgbImage::from_fn(900, 600, |x, y| {
        let away = (f64::from(x) - 560.0).hypot(f64::from(y) - 240.0);
        let shade = u8::try_from(y / 4).unwrap();
        if away < 110.0 { image::Rgb([250, 220, 120]) } else { image::Rgb([30, 60 + shade, 140]) }
    })
    .save(&path)
    .unwrap();
    let draft = crate::portraits::open(&path).unwrap();
    std::fs::remove_file(path).unwrap();
    draft
}

fn silent_chat() -> &'static Chat {
    Box::leak(Box::default())
}

/// Com mensagens de todo tipo. A terceira não chegou a Bia.
fn busy_chat() -> Chat {
    let mut chat = Chat::default();
    let long_ago = std::time::Instant::now().checked_sub(std::time::Duration::from_secs(60));
    let mut say = |author, name: &str, private, text: &str| {
        let (name, text) = (name.to_owned(), text.to_owned());
        let time = Some((21, 4));
        chat.add(Line {
            author,
            name,
            private,
            text,
            time,
            since: None,
            at: long_ago.unwrap(),
            files: Vec::new(),
            number: 0,
            preview: None,
            waits_for: None,
            letter: None,
            seems_late: None,
            calls_all: false,
        });
    };
    say(Author::Peer(PeerId(0)), "Leo", false, "Olha o FPS liso, zero travamento! 🐱🔥");
    say(Author::Peer(PeerId(2)), "Ana Clara", true, "Já volto pro microfone.");
    say(
        Author::Me(1),
        "",
        false,
        "https://exemplo.com.br/um-endereco-comprido/que-nao-cabe-em-uma-linha",
    );
    say(Author::Me(2), "Leo", true, "Bora depois?");
    chat
}

/// Uma mensagem com um link que tem prévia, e outra com um que não tem.
fn linked_chat() -> Chat {
    let mut chat = busy_chat();
    chat.lines.drain(..2);
    chat.lines.truncate(1);
    let mut line = chat.lines[0].clone();
    line.text = "olha esse gol: https://youtu.be/abc123 kkkk".into();
    (line.author, line.name) = (Author::Peer(PeerId(0)), "Leo".into());
    line.preview = Some(crate::preview::LinkCard {
        link: "https://youtu.be/abc123".into(),
        title: "O gol mais bonito do ano, narrado por quem estava no estádio".into(),
        site: "youtu.be".into(),
        picture: Some((picture((520, 292)), (520, 292))),
    });
    chat.lines.insert(0, line);
    chat
}

/// Arquivos em todos os estados. Os três primeiros são de Leo, e o último é meu.
fn files_chat() -> (Chat, Vec<Transfer>) {
    let mut chat = Chat::default();
    let mut transfers = Vec::new();
    let mut add =
        |owner: Option<PeerId>, number, name: &str, size, states: &[(u32, u64, TransferState)]| {
            let id = FileId { owner, number };
            let from = "Leo".to_owned();
            let card = FileCard {
                id,
                name: name.to_owned(),
                size,
                from: from.clone(),
                picture: None,
                mine: owner.is_none().then(|| "C:/x".into()),
                passing: false,
            };
            let author = owner.map_or(Author::Me(number), Author::Peer);
            let (time, at) = (Some((21, 4)), std::time::Instant::now());
            let name = if owner.is_some() { from } else { String::new() };
            chat.add(Line {
                author,
                name,
                private: false,
                text: String::new(),
                time,
                since: None,
                at,
                files: vec![card],
                number: 0,
                preview: None,
                waits_for: None,
                letter: None,
                seems_late: None,
                calls_all: false,
            });
            transfers.extend(states.iter().map(|(peer, done, state)| Transfer {
                id,
                peer: PeerId(*peer),
                done: *done,
                state: state.clone(),
                partial: None,
                path: (*state == TransferState::Kept).then(|| "C:/x".into()),
            }));
        };
    let leo = Some(PeerId(0));
    add(leo, 1, "instalador.exe", 9_000_000, &[(0, 0, TransferState::Offered)]);
    add(leo, 2, "mapa-coop-v3.zip", 50_541_363, &[(0, 22_000_000, TransferState::Running)]);
    add(leo, 3, "foto.png", 2_400_000, &[(0, 2_400_000, TransferState::Kept)]);
    let mine = [
        (0, 1_000_000, TransferState::Running),
        (2, 3_000_000, TransferState::Kept),
        (3, 0, TransferState::Refused),
    ];
    add(None, 4, "gravação da partida de ontem à noite.mp4", 3_000_000, &mine);
    (chat, transfers)
}

/// Uma imagem que já chegou, um vídeo de Leo que falta pedir, um que está vindo e um meu.
fn films_chat() -> (Chat, Vec<Transfer>) {
    let (mut chat, mut transfers) = files_chat();
    chat.lines.swap(0, 2);
    transfers.swap(0, 2);
    let names = ["foto.png", "jogada incrível.mp4", "gravação.mkv", "minha partida.mp4"];
    for (line, name) in chat.lines.iter_mut().zip(names) {
        let file = &mut line.files[0];
        name.clone_into(&mut file.name);
        file.passing = name != "jogada incrível.mp4" && file.id.owner.is_some();
        if name == "foto.png" {
            let size = (480, 270);
            file.picture = Some(Picture::Ready(picture(size), size));
        }
    }
    for transfer in &mut transfers {
        transfer.state = match transfer.id.number {
            1 => TransferState::Running,
            2 => TransferState::Offered,
            _ => TransferState::Kept,
        };
        transfer.done = 4_000_000;
    }
    (chat, transfers)
}

/// Uma conversa guardada em que Leo ameaça.
fn threat() -> (crate::journal::CallLog, crate::journal::Who) {
    use crate::journal::{CallLog, Entry, What, Who};
    let leo = Who {
        name: "Leo".into(),
        key: Some(PublicKey([5; 32])),
        address: Some("200.1.2.3:50123".into()),
        mine: false,
    };
    let said = What::Said { who: leo.clone(), to: None, text: "…".into(), proof: None };
    let bia = Who { name: "Bia".into(), key: Some(PublicKey([6; 32])), ..leo.clone() };
    let entry = |what| Entry {
        at: 1_790_000_000_000,
        call: 1,
        room: "Sala de Gabriel".into(),
        what,
        came: None,
    };
    let entries = [What::Here(leo.clone()), What::Here(bia), said.clone(), said];
    let entries = entries.into_iter().map(entry).collect();
    let call = 1_790_000_000_000;
    (CallLog { call, room: "Sala de Gabriel".into(), entries, lines: Vec::new() }, leo)
}

fn with_friends<'a>(t: &'static Texts, circle: &'a Circle) -> Element<'a, Message> {
    Home { friends: friends(t, circle), ..home(t) }.view()
}

/// Gerenciar os perfis nunca prende ninguém, nem com um perfil só e com PIN.
#[test]
fn managing_profiles_always_has_a_way_out() {
    use crate::app::{Gate, GateMessage, Shown};
    let shown = |id: &str, name: &str| Shown {
        profile: nekoyobu_storage::profiles::Profile {
            id: id.into(),
            name: name.into(),
            photo: None,
            motion: None,
            has_pin: true,
        },
        photo: None,
        film: None,
    };
    for language in Language::ALL {
        let t = language.texts();
        for all in [vec![shown("", "Ana")], vec![shown("", "Ana"), shown("2", "Leo")]] {
            let gate = Gate { all, managing: true, ..Gate::default() };
            let view = || super::gate::view(t, true, &gate);
            let sent = click(view(), SMALLEST, t.profiles.done);
            assert!(matches!(sent[..], [Message::Gate(GateMessage::Manage)]), "{sent:?}");
            let sent = click(view(), SMALLEST, "Ana");
            assert!(matches!(&sent[..], [Message::Gate(GateMessage::Pick(_))]), "{sent:?}");
        }
    }
}

/// A lista de amigos inteira se usa na menor janela, nos três idiomas.
#[test]
fn friends_are_reachable() {
    use FriendsMessage as Said;
    let (leo, bia) = (PublicKey([1; 32]), PublicKey([2; 32]));
    for language in Language::ALL {
        let t = language.texts();
        let f = &t.friends;
        for size in [SMALLEST, USUAL] {
            let tall = Size::new(size.width, 900.0);
            let mut all = circle();
            // O caminho do teclado, mais lento, basta uma vez.
            if (language, size) == (Language::Spanish, SMALLEST) {
                let sent = keyboard::sent_by(with_friends(t, &all), size);
                let copies = |it: &Message| matches!(it, Message::Friends(Said::CopyId));
                assert!(sent.iter().any(copies), "{sent:?}");
            }
            let nameless = Home { nickname: "", ..home(t) }.view();
            let sent = click(nameless, size, t.settings.configure);
            assert!(matches!(sent[..], [Message::OpenProfile]), "{sent:?}");
            // O campo abre pelo botão. Sem um ID escrito, não há o que adicionar.
            assert!(simulate(with_friends(t, &all), size).find(f.add).is_err());
            all.adding = true;
            assert!(click(with_friends(t, &all), size, f.add).is_empty());
            all.draft = "9be7".into();
            let sent = click(with_friends(t, &all), size, f.add);
            assert!(matches!(sent[..], [Message::Friends(Said::Add)]), "{sent:?}");
            all.adding = false;
            for (label, yes) in [(f.accept, true), (f.refuse, false)] {
                let sent = click(with_friends(t, &all), tall, label);
                let is_it = |it: &Message| matches!(it, Message::Friends(Said::Answer(_, on)) if *on == yes);
                assert!(sent.iter().any(is_it), "{sent:?}");
            }
            for (name, key) in [("Leo", leo), ("Bia Fernandes", bia)] {
                let sent = click(with_friends(t, &all), tall, name);
                let is_it = |it: &Message| matches!(it, Message::Friends(Said::Expand(open)) if *open == key);
                assert!(sent.iter().any(is_it), "{sent:?}");
            }
            for (doubt, label) in [
                (Doubt::Remove, f.yes_remove),
                (Doubt::Block, t.safety.block),
                (Doubt::Erase, f.yes_erase),
            ] {
                all.asking = Some((code(leo), doubt));
                let sent = click(with_friends(t, &all), tall, label);
                assert!(
                    matches!(&sent[..], [Message::Friends(Said::Remove(it) | Said::Block(it) | Said::Erase(it))] if *it == code(leo)),
                    "{sent:?}"
                );
            }
            all.asking = None;
            // A conversa: escrever vai para ela, e não para a sala.
            all.open = Some(leo);
            all.is_large = true;
            let chat = &mut all.lives.get_mut(&leo).unwrap().talk.chat;
            chat.choose(Recipient { id: Some(PeerId(1)), name: "Leo".into() });
            chat.write("bora?");
            let mut screen = simulate(with_friends(t, &all), size);
            screen.click(iced_test::selector::id(super::chat::TO_FRIEND)).unwrap();
            let _ = screen.tap_key(iced::keyboard::key::Named::Enter);
            let sent: Vec<_> = screen.into_messages().collect();
            let is_it =
                |it: &Message| matches!(it, Message::Friend(key, ChatMessage::Send) if *key == leo);
            assert!(sent.iter().any(is_it), "{sent:?}");
            // Com ele fora também se envia, e a conversa não fala disso: o status já mostra.
            let live = all.lives.get_mut(&leo).unwrap();
            live.snapshot.people.clear();
            live.peer = None;
            let mut screen = simulate(with_friends(t, &all), size);
            screen.click(iced_test::selector::id(super::chat::TO_FRIEND)).unwrap();
            let _ = screen.tap_key(iced::keyboard::key::Named::Enter);
            assert!(screen.find((f.talk_stranger)("Leo")).is_err());
            let sent: Vec<_> = screen.into_messages().collect();
            assert!(sent.iter().any(is_it), "fora: {sent:?}");
        }
    }
}

/// O que dá para fazer com cada sala: só quem criou troca o nome, e só enquanto ninguém está lá.
#[test]
fn only_my_rooms_can_be_renamed() {
    let mut saved = saved_rooms();
    saved[0].key = "aberta".into();
    let open = HashSet::from(["aberta".to_owned()]);
    for language in Language::ALL {
        let t = language.texts();
        let options = |index, open| {
            let view = Home { rooms: &saved, open, ..home(t) };
            let (_, items) = view.room_options(index).unwrap();
            let all = items.into_iter().filter_map(|item| match item {
                Item::Action(label, message) | Item::Danger(label, message) => {
                    Some((label.to_owned(), message))
                }
                Item::Slider(_)
                | Item::Volume(..)
                | Item::Profile(_)
                | Item::Named(..)
                | Item::Call(..)
                | Item::Check(..)
                | Item::Choice(..)
                | Item::More(..) => None,
            });
            all.collect::<Vec<_>>()
        };
        let labels = |all: &[(String, Message)]| -> Vec<_> {
            all.iter().map(|(label, _)| label.clone()).collect()
        };
        let mine = options(0, nobody());
        let h = &t.home;
        assert_eq!(labels(&mine), [h.reopen, h.unfavorite, h.rename, h.forget]);
        assert!(matches!(mine[0].1, Message::Reopen(0)));
        assert!(matches!(mine[1].1, Message::Favorite(0)));
        assert!(matches!(mine[2].1, Message::AskRename(Some(0))));
        assert!(matches!(mine[3].1, Message::AskForget(Some(0))));
        assert_eq!(labels(&options(0, &open)), [h.join, h.unfavorite, h.forget], "com gente lá");
        let theirs = labels(&options(2, nobody()));
        assert_eq!(theirs, [h.join, h.favorite, h.forget], "só quem criou reabre");
        for size in [SMALLEST, USUAL] {
            let view = |name| asked(Home { rooms: &saved, renaming: Some((0, name)), ..home(t) });
            let sent = click(view("Toca"), size, t.hub.save);
            assert!(matches!(sent[..], [Message::RenameSaved]), "{sent:?}");
            assert!(click(view("  "), size, t.hub.save).is_empty());
        }
    }
}

/// Cada um só vê os botões do que pode fazer no servidor.
#[test]
fn a_server_shows_what_each_one_may_do() {
    use nekoyobu_hub::Role;
    let tall = Size::new(1280.0, 1400.0);
    let duda = PublicKey([7; 32]);
    for language in Language::ALL {
        let t = language.texts();
        let (servers, hubs) = hub(Role::Owner);
        let press = |page, label: &str| {
            let sent = click(hub_view(t, &servers, &hubs).view(page), tall, label);
            sent.into_iter().map(|message| match message {
                Message::Hub(message) => message,
                message => panic!("{message:?}"),
            })
        };
        let mut sent = press(HubPage::Talk(0), "# jogos");
        assert!(matches!(sent.next(), Some(HubMessage::OpenChannel(0, 2))));
        let mut sent = press(HubPage::Talk(0), t.hub.older);
        assert!(matches!(sent.next(), Some(HubMessage::Older)));
        let mut sent = press(HubPage::Talk(0), t.friends.accept);
        assert!(matches!(sent.next(), Some(HubMessage::Admit(key, true)) if key == duda));
        // Em Gerenciar, o que muda o que cada um é fica nas opções dele.
        let (servers, mut hubs) = hub(Role::Owner);
        hubs.lives[0].state.running = "0.12.1".into();
        let [ana, leo, bia] = [1, 2, 3].map(|it| PublicKey([it; 32]));
        let options = |key| hub_view(t, &servers, &hubs).staff_options(0, key);
        let sends = |key, label: &str| {
            options(key).into_iter().find_map(|item| match item {
                Item::Action(name, Message::Hub(it)) | Item::Danger(name, Message::Hub(it)) => {
                    (name == label).then_some(it)
                }
                _ => None,
            })
        };
        let admin = hubs.lives[0].state.members.iter().find(|it| it.role == Role::Admin).unwrap();
        let (admin, other) = (admin.key, if admin.key == leo { bia } else { leo });
        assert!(matches!(sends(admin, t.hub.demote), Some(HubMessage::SetRole(_, Role::Member))));
        assert!(matches!(sends(other, t.hub.promote), Some(HubMessage::SetRole(_, Role::Admin))));
        for key in [leo, bia] {
            let give = sends(key, t.hub.give);
            assert!(
                matches!(give, Some(HubMessage::Open(Some(HubDialog::Give(to)))) if to == key),
                "a posse vai para qualquer um dos outros"
            );
        }
        assert!(sends(ana, t.hub.give).is_none(), "menos para mim");
        let sent = click(
            hub_view(t, &servers, &hubs).dialog(HubDialog::Give(leo), None),
            tall,
            t.hub.give_sure,
        );
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Give(key))] if key == leo));
        opened(&mut hubs, &servers, crate::app::Section::Overview);
        let view = hub_view(t, &servers, &hubs).view(HubPage::Manage(0));
        let sent = click(view, tall, t.hub.export);
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Export)]));
        // Só com um endereço dá para entrar. Fora do quadro, um clique desiste.
        let (servers, hubs) = (Vec::new(), Hubs { address: "turma.com".into(), ..Hubs::default() });
        let view = |dialog| hub_view(t, &servers, &hubs).dialog(dialog, None);
        for size in [SMALLEST, USUAL] {
            let enters = |view| {
                let sent = keyboard::sent_by(view, size).into_iter();
                sent.filter(|it| matches!(it, Message::Hub(HubMessage::Enter))).count()
            };
            assert!(enters(view(HubDialog::Enter)) > 0);
            let empty = Hubs::default();
            assert_eq!(enters(hub_view(t, &servers, &empty).dialog(HubDialog::Enter, None)), 0);
            let sent = click(view(HubDialog::Enter), size, t.actions.cancel);
            assert!(matches!(sent[..], [Message::Hub(HubMessage::Open(None))]), "{sent:?}");
            let (_, items) = Home { servers: &servers, hubs: &hubs, ..home(t) }.server_options();
            assert!(matches!(
                items[..],
                [
                    Item::Action(_, Message::Hub(HubMessage::Open(Some(HubDialog::Enter)))),
                    Item::Action(_, Message::Hub(HubMessage::Open(Some(HubDialog::Create))))
                ]
            ));
        }
        let (servers, hubs) = hub(Role::Owner);
        // Da tela inicial: abrir e entrar na voz.
        for size in [SMALLEST, tall] {
            let view = || Home { servers: &servers, hubs: &hubs, ..home(t) }.view();
            let mut sent = keyboard::sent_by(view(), Size::new(size.width, 1400.0));
            sent.retain(|it| matches!(it, Message::Hub(_)));
            let is_it = |wanted: &dyn Fn(&HubMessage) -> bool| {
                sent.iter().any(|it| matches!(it, Message::Hub(it) if wanted(it)))
            };
            assert!(is_it(&|it| matches!(it, HubMessage::Go(Some(HubPage::Talk(0))))), "{sent:?}");
            assert!(is_it(&|it| matches!(it, HubMessage::Go(Some(HubPage::Manage(1))))));
            assert!(is_it(&|it| matches!(it, HubMessage::JoinVoice(0, 1))));
            // Os canais ficam na página do servidor: nas conversas recentes, só as particulares.
            assert!(!is_it(&|it| matches!(it, HubMessage::OpenChannel(..))));
        }

        // Quem só participa conversa, e sai quando quiser.
        let (mut servers, mut hubs) = hub(Role::Member);
        servers[0].setup.clear();
        hubs.lives[0].state.members[0].role = Role::Member;
        let view = |page| hub_view(t, &servers, &hubs).view(page);
        for hidden in [t.hub.grades, t.hub.bots, t.hub.entry, t.hub.invite_new, t.hub.remove] {
            assert!(simulate(view(HubPage::Manage(0)), tall).find(hidden).is_err(), "{hidden}");
        }
        assert!(
            hub_view(t, &servers, &hubs)
                .staff_options(0, leo)
                .iter()
                .all(|it| { matches!(it, Item::Action(label, _) if *label == t.friends.befriend) })
        );
        assert!(simulate(view(HubPage::Talk(0)), tall).find(t.friends.accept).is_err());
        let sent = click(view(HubPage::Manage(0)), tall, t.hub.leave);
        let asks = [Message::Hub(HubMessage::Open(Some(HubDialog::Quit(false))))];
        assert_eq!(format!("{sent:?}"), format!("{asks:?}"));
        // Apagar o que escrevi pergunta outra vez.
        for (again, label, wanted) in [
            (false, t.hub.leave_keep, HubMessage::Leave { erase: false }),
            (false, t.hub.erase, HubMessage::Open(Some(HubDialog::Quit(true)))),
            (true, t.hub.erase, HubMessage::Leave { erase: true }),
        ] {
            let dialog = hub_view(t, &servers, &hubs).dialog(HubDialog::Quit(again), None);
            let sent = click(dialog, SMALLEST, label);
            assert_eq!(format!("{sent:?}"), format!("{:?}", [Message::Hub(wanted)]));
        }
    }
}

/// O botão direito destrava os canais, e aí arrastar um muda o lugar dele.
#[test]
fn channels_are_dragged_to_a_new_place() {
    use iced::mouse::{Button, Event::*};
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    let place = |hubs: &Hubs, name: &str| {
        let mut screen = simulate(hub_view(t, &servers, hubs).view(HubPage::Talk(0)), USUAL);
        let bounds = screen.find(name).unwrap().visible_bounds().unwrap();
        (bounds.center_x(), bounds.center_y())
    };
    let play = |hubs: &Hubs, steps: &[(f32, f32, Option<iced::mouse::Event>)]| {
        play(hub_view(t, &servers, hubs).view(HubPage::Talk(0)), steps)
    };
    let right = Some(ButtonPressed(Button::Right));
    let (down, up) = (Some(ButtonPressed(Button::Left)), Some(ButtonReleased(Button::Left)));
    let first = place(&hubs, "# geral");
    // Um servidor de antes não sabe guardar a ordem, e as opções dizem isso.
    let (_, old) = hub_view(t, &servers, &hubs).channel_options(0).unwrap();
    assert!(matches!(old[..], [Item::Action(_, Message::Hub(HubMessage::TooOld))]));
    drop(old);
    hubs.lives[0].state.approval = Some(true);
    let sent = play(&hubs, &[(first.0, first.1, right)]);
    assert!(
        matches!(
            sent[..],
            [Message::Menu(Some(Menu { target: Target::Channel(0, Sign::Text(1)), .. }))]
        ),
        "{sent:?}"
    );
    let (_, items) = hub_view(t, &servers, &hubs).channel_options(0).unwrap();
    assert!(matches!(items[..], [Item::Action(_, Message::Hub(HubMessage::Arrange(Some(0))))]));
    drop(items);

    hubs.arranging = Some(0);
    let (first, last) = (place(&hubs, "# geral"), place(&hubs, "# memes"));
    // Um clique não abre o canal.
    assert!(play(&hubs, &[(first.0, first.1, down), (first.0, first.1, up)]).is_empty());
    let drag = |from: (f32, f32), to: (f32, f32)| {
        let steps = [(from.0, from.1, down), (to.0, to.1, None), (to.0, to.1, up)];
        play(&hubs, &steps)
    };
    let sent = drag(first, (last.0, last.1 + 40.0));
    let moved = |sent: &[Message]| match sent {
        [Message::Hub(HubMessage::MoveRoom(room, before))] => Some((*room, *before)),
        _ => None,
    };
    let (text, voz) = (Sign::Text, Sign::Voice(1));
    // Logo acima do canal de voz, que está na mesma lista.
    assert_eq!(moved(&sent), Some((text(1), Some(voz))));
    let sent = drag(last, (first.0, first.1 - 6.0));
    assert_eq!(moved(&sent), Some((text(3), Some(text(1)))));
    // Mesmo com o mouse já fora da lista.
    let sent = drag(last, (900.0, first.1 - 6.0));
    assert_eq!(moved(&sent), Some((text(3), Some(text(1)))));
    assert!(drag(first, (first.0, first.1 + 12.0)).is_empty(), "no mesmo lugar");
    let voice = place(&hubs, "voz");
    let sent = drag(voice, (voice.0, voice.1 + 300.0));
    assert!(sent.is_empty() || moved(&sent) == Some((voz, None)), "{sent:?}");
    let sent = drag(voice, (voice.0, first.1 + 30.0));
    assert_eq!(moved(&sent).map(|it| it.0), Some(voz), "entre os de texto: {sent:?}");
    assert!(matches!(moved(&sent), Some((_, Some(Sign::Text(_))))), "{sent:?}");
    let view = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
    let sent = click(view, USUAL, t.hub.lock_places);
    assert!(matches!(sent[..], [Message::Hub(HubMessage::Arrange(None))]), "{sent:?}");

    // Quem só participa não mexe, mesmo que a lista fique destravada por engano.
    hubs.lives[0].state.role = nekoyobu_hub::Role::Member;
    let sent = play(&hubs, &[(first.0, first.1, right)]);
    assert!(matches!(sent[..], [Message::Menu(Some(_))]), "{sent:?}");
    let (_, items) = hub_view(t, &servers, &hubs).sign_options(0, Sign::Text(1)).unwrap();
    assert!(matches!(items[..], [Item::More(_, Target::QuietChannel(0, 1))]));
    drop(items);
    assert!(hub_view(t, &servers, &hubs).channel_options(0).is_none());
}

/// Avisa que a tela mudou, como o programa faz depois de uma mensagem.
struct Nudge<'a>(Element<'a, Message>, &'a std::cell::Cell<bool>);

impl iced::advanced::Widget<Message, iced::Theme, iced::Renderer> for Nudge<'_> {
    fn children(&self) -> Vec<iced::advanced::widget::Tree> {
        vec![iced::advanced::widget::Tree::new(&self.0)]
    }

    fn diff(&self, tree: &mut iced::advanced::widget::Tree) {
        tree.diff_children(std::slice::from_ref(&self.0));
    }

    fn size(&self) -> Size<iced::Length> {
        Size::new(iced::Fill, iced::Fill)
    }

    fn layout(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        renderer: &iced::Renderer,
        limits: &iced::advanced::layout::Limits,
    ) -> iced::advanced::layout::Node {
        self.0.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        layout: iced::advanced::Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn iced::advanced::widget::Operation,
    ) {
        self.0.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut iced::advanced::widget::Tree,
        event: &iced::Event,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn iced::advanced::Clipboard,
        shell: &mut iced::advanced::Shell<'_, Message>,
        viewport: &iced::Rectangle,
    ) {
        if self.1.take() {
            shell.invalidate_layout();
        }
        let (child, tree) = (self.0.as_widget_mut(), &mut tree.children[0]);
        child.update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &iced::advanced::widget::Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &iced::advanced::renderer::Style,
        layout: iced::advanced::Layout<'_>,
        cursor: iced::mouse::Cursor,
        viewport: &iced::Rectangle,
    ) {
        let child = self.0.as_widget();
        child.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }
}

/// Recolher um canal de voz esconde quem está nele aos poucos, e o que vem embaixo sobe junto. Nos dois
/// lugares em que ele aparece.
#[test]
#[ignore = "liga a animação no programa inteiro: rodar sozinho"]
fn a_voice_channel_folds_little_by_little() {
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    super::motion::enable(true);
    let t = Language::PortugueseBrazil.texts();
    let (open, mut hubs) = lively_hub();
    hubs.page = Some(HubPage::Talk(0));
    let mut shut = open.clone();
    shut[0].shut = hubs.lives[0].state.voices.iter().map(|voice| voice.id).collect();
    let (is_shut, changed) = (Cell::new(false), Cell::new(false));
    let servers = |is_shut| if is_shut { &shut } else { &open };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    for (name, below) in [("inicio", "Só ideias"), ("servidor", "voz dois")] {
        hubs.lives[0].state.voices.truncate(1);
        let mut second = hubs.lives[0].state.voices[0].clone();
        (second.id, second.name) = (99, "voz dois".into());
        second.people.clear();
        hubs.lives[0].state.voices.push(second);
        is_shut.set(false);
        let view = iced::widget::responsive(|_| {
            let home = Home { servers: servers(is_shut.get()), hubs: &hubs, ..home(t) };
            if name == "inicio" { home.list() } else { home.hub().view(HubPage::Talk(0)) }
        });
        let mut screen = simulate(Element::new(Nudge(view.into(), &changed)), USUAL);
        let draw = |screen: &mut Simulator<'_, Message>| {
            let now = iced::window::Event::RedrawRequested(Instant::now());
            let _ = screen.simulate([iced::Event::Window(now)]);
        };
        let low = |screen: &mut Simulator<'_, Message>| {
            screen.find(below).unwrap().visible_bounds().unwrap().y
        };
        std::thread::sleep(Duration::from_millis(250));
        draw(&mut screen);
        let mut ends = vec![low(&mut screen)];
        for (word, next) in [("recolhe", true), ("abre", false)] {
            is_shut.set(next);
            changed.set(true);
            draw(&mut screen);
            let (start, mut path) = (Instant::now(), vec![low(&mut screen)]);
            let mut is_shot = false;
            while start.elapsed() < Duration::from_millis(280) {
                std::thread::sleep(Duration::from_millis(12));
                draw(&mut screen);
                path.push(low(&mut screen));
                if !std::mem::replace(&mut is_shot, true) {
                    let place = folder.join(format!("voz-{name}-{word}"));
                    let _ =
                        std::fs::remove_file(folder.join(format!("voz-{name}-{word}-wgpu.png")));
                    let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
                    assert!(shot.matches_image(place).unwrap());
                }
            }
            println!("{name} {word}: {path:?}");
            let goes_one_way = |pair: &[f32]| {
                if next { pair[1] <= pair[0] + 0.01 } else { pair[1] >= pair[0] - 0.01 }
            };
            assert!(path.windows(2).all(goes_one_way), "{name}: {path:?}");
            assert!(path.iter().any(|y| *y != path[0] && *y != path[path.len() - 1]), "saltou");
            ends.push(path[path.len() - 1]);
            assert_eq!(screen.find("Leo").is_err(), next && name == "inicio");
        }
        assert!(ends[1] < ends[0] - 40.0 && (ends[2] - ends[0]).abs() < 0.01, "{ends:?}");
    }
    super::motion::enable(false);
}

/// A transmissão cresce do lugar dela até ocupar o palco, e volta pelo mesmo caminho. Sozinho,
/// porque liga as animações, que valem para todos os testes.
#[test]
#[ignore = "liga as animações, e grava imagens em target/telas"]
fn a_screen_grows_into_the_whole_stage() {
    use std::cell::Cell;
    use std::time::{Duration, Instant};
    super::motion::enable(true);
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(1);
    let tiles = &tiles()[..1];
    let owner = tiles[0].owner;
    let (focus, changed) = (Cell::new(None), Cell::new(false));
    let view = iced::widget::responsive(|_| {
        CallView { tiles, focus: focus.get(), ..call(t, &snapshot, &[]) }.view()
    });
    let mut screen = simulate(Element::new(Nudge(view.into(), &changed)), USUAL);
    let name = (t.share.their_screen)("Leo");
    let draw = |screen: &mut Simulator<'_, Message>| {
        let now = iced::window::Event::RedrawRequested(Instant::now());
        let _ = screen.simulate([iced::Event::Window(now)]);
    };
    let low = |screen: &mut Simulator<'_, Message>| {
        screen.find(name.as_str()).unwrap().visible_bounds().unwrap().y
    };
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    std::thread::sleep(Duration::from_millis(300));
    draw(&mut screen);
    let small = low(&mut screen);
    let mut ends = Vec::new();
    for (word, next) in [("cresce", Some(owner)), ("volta", None)] {
        focus.set(next);
        changed.set(true);
        draw(&mut screen);
        let start = Instant::now();
        let (mut path, mut slowest) = (vec![low(&mut screen)], Duration::ZERO);
        let mut shots = 0;
        while start.elapsed() < Duration::from_millis(260) {
            std::thread::sleep(Duration::from_millis(12));
            let since = Instant::now();
            draw(&mut screen);
            slowest = slowest.max(since.elapsed());
            path.push(low(&mut screen));
            if shots == 0 {
                shots += 1;
                let place = folder.join(format!("palco-{word}"));
                let _ = std::fs::remove_file(folder.join(format!("palco-{word}-wgpu.png")));
                let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
                assert!(shot.matches_image(place).unwrap());
            }
        }
        println!("{word}: {path:?}, quadro mais lento {slowest:?}");
        let is_smooth = |pair: &[f32]| (pair[1] - pair[0]) * next.map_or(-1.0, |_| 1.0) >= -0.01;
        assert!(path.windows(2).all(is_smooth), "foi e voltou: {path:?}");
        ends.push(*path.last().unwrap());
    }
    assert!(ends[0] > small + 20.0 && (ends[1] - small).abs() < 0.01, "{small} {ends:?}");
}

/// Minimizar fica no canto da chamada, e só aparece com o mouse nela. A janela flutuante fica na barra
/// de baixo, com o nome.
#[test]
fn minimizing_waits_for_the_mouse_and_floating_has_a_name() {
    use super::float::FloatMessage;
    for language in Language::ALL {
        let t = language.texts();
        let snapshot = room(2);
        let view = || CallView { sharing: Some(Some(false)), ..call(t, &snapshot, &[]) }.view();
        let sent = click(view(), USUAL, t.room.float);
        assert!(matches!(sent[..], [Message::Float(FloatMessage::Toggle)]), "{sent:?}");
        // Pelo teclado, sempre dá para chegar aos dois.
        for size in [SMALLEST, USUAL] {
            let sent = keyboard::sent_by(view(), size);
            let has = |is_it: &dyn Fn(&Message) -> bool| sent.iter().filter(|it| is_it(it)).count();
            assert_eq!(has(&|it| matches!(it, Message::PlaceCall(CallPlace::Small))), 1);
            assert_eq!(has(&|it| matches!(it, Message::Float(FloatMessage::Toggle))), 1);
        }
    }
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(2);
    let view = || call(t, &snapshot, &[]).view();
    let (down, up) = (
        Some(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)),
        Some(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)),
    );
    let corner = (1242.0, 94.0);
    let sent = play(view(), &[(corner.0, corner.1, down), (corner.0, corner.1, up)]);
    assert!(matches!(sent[..], [Message::PlaceCall(CallPlace::Small)]), "{sent:?}");
}

/// Parar de compartilhar fica ao lado de Compartilhando, só enquanto se transmite. Onde o nome não cabe,
/// fica o ícone.
#[test]
fn sharing_stops_with_one_click() {
    let snapshot = room(2);
    let stops = |sent: &[Message]| {
        sent.iter().filter(|it| matches!(it, Message::Share(ShareMessage::Stop))).count()
    };
    for language in Language::ALL {
        let t = language.texts();
        let view =
            |sharing| CallView { sharing, server: Some(0), ..call(t, &snapshot, &[]) }.view();
        for size in [SMALLEST, USUAL, WIDE] {
            assert_eq!(stops(&keyboard::sent_by(view(None), size)), 0, "{size:?}");
            assert_eq!(stops(&keyboard::sent_by(view(Some(Some(false))), size)), 1, "{size:?}");
        }
        // Em toda largura, tudo o que há na barra cabe na janela, transmitindo com som ou não.
        for width in (840..1700).step_by(37) {
            let size = Size::new(width as f32, 700.0);
            for (server, sharing) in [(None, Some(Some(false))), (Some(0), Some(Some(false)))] {
                let view = CallView { server, sharing, ..call(t, &snapshot, &[]) }.view();
                let mut screen = simulate(view, size);
                let leave = screen.find(t.room.leave).unwrap().visible_bounds().unwrap();
                assert!(leave.x + leave.width <= size.width - 20.0, "{width}: {leave:?}");
            }
        }
        assert_eq!(stops(&click(view(Some(None)), WIDE, t.share.stop)), 1);
        assert!(simulate(view(None), WIDE).find(t.share.stop).is_err());
    }
}

/// Como `photos`, no meio do sumiço da dica: o que há nela some junto.
#[test]
#[ignore = "grava imagens em target/telas, e liga as animações"]
fn photo_of_a_note_going_away() {
    use super::hint::{Side, rich};
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    super::motion::enable(true);
    let photo = iced::widget::image::Handle::from_bytes(picture_file());
    let faces = vec![
        ("Ana".into(), 1, Some(photo.clone())),
        ("Leo".into(), 2, None),
        ("Bia".into(), 3, Some(photo)),
    ];
    let inside =
        iced::widget::column![iced::widget::text("Toca dos gatos"), super::crowd::crowd(faces)];
    let what =
        iced::widget::container(iced::widget::space()).width(48).height(48).style(theme::panel);
    let below = iced::widget::container(rich(what, inside.spacing(6), Side::Beside)).padding(20);
    let mut screen = simulate(below.into(), Size::new(320.0, 90.0));
    let go = |screen: &mut Simulator<'_, Message>, x: f32| {
        let position = iced::Point::new(x, 40.0);
        screen.point_at(position);
        let moved = iced::mouse::Event::CursorMoved { position };
        let _ = screen.simulate([iced::Event::Mouse(moved)]);
    };
    go(&mut screen, 40.0);
    std::thread::sleep(std::time::Duration::from_millis(400));
    for (name, wait) in [("dica-inteira", 0), ("dica-sumindo", 25), ("dica-fora", 400)] {
        if wait > 0 {
            go(&mut screen, 310.0);
        }
        std::thread::sleep(std::time::Duration::from_millis(wait));
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    }
}

/// Como `photos`, com o mouse em um servidor da coluna.
#[test]
#[ignore = "grava imagens em target/telas"]
fn photo_of_who_is_talking_in_a_server() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    let pt = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    for (name, count) in [("coluna-voz", 2), ("coluna-voz-cheia", 7), ("coluna-sem-voz", 0)] {
        let state = &mut hubs.lives[0].state;
        while state.members.len() < 7 {
            let mut one = state.members[1].clone();
            one.key = PublicKey([90 + u8::try_from(state.members.len()).unwrap(); 32]);
            one.name = ["Ana", "Rui", "Zé", "Lia"][state.members.len() % 4].into();
            state.members.push(one);
        }
        let all: Vec<_> = state.members.iter().map(|it| it.key).take(count).collect();
        state.voices.iter_mut().for_each(|voice| voice.people.clear());
        state.voices[0].people = all;
        // Com o Utaneko tocando no primeiro.
        let by = state.members[1].key;
        let music = nekoyobu_hub::Music {
            voice: state.voices[0].id,
            by,
            title: "Uma música comprida demais para caber".into(),
            sha256: String::new(),
            size: 0,
            lasts: 200_000,
            at: 0,
            live: true,
            next: Vec::new(),
            skips: false,
            sleeve: None,
        };
        state.musics =
            if count == 7 { Vec::new() } else { vec![(music, std::time::Instant::now())] };
        let view = hub_view(pt, &servers, &hubs).view(HubPage::Talk(0));
        let mut screen = simulate(view, USUAL);
        let at = iced::Point::new(48.0, 105.0);
        screen.point_at(at);
        let _ =
            screen.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at })]);
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    }
}

/// Como `photos`, com o mouse na chamada e fora dela.
#[test]
#[ignore = "grava imagens em target/telas"]
fn photo_of_the_call_with_the_mouse_over_it() {
    let snapshot = room(2);
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    let (pt, es) = (Language::PortugueseBrazil.texts(), Language::Spanish.texts());
    for (name, t, size, at) in [
        ("chamada-com-mouse", pt, USUAL, (700.0, 300.0)),
        ("chamada-sem-mouse", pt, USUAL, (700.0, 780.0)),
        ("chamada-com-mouse-min-es", es, SMALLEST, (400.0, 200.0)),
        ("chamada-com-mouse-larga", pt, Size::new(1600.0, 900.0), (900.0, 300.0)),
    ] {
        let view = CallView { sharing: Some(Some(false)), ..call(t, &snapshot, &[]) }.view();
        let mut screen = simulate(view, size);
        let at = iced::Point::new(at.0, at.1);
        screen.point_at(at);
        let _ =
            screen.simulate([iced::Event::Mouse(iced::mouse::Event::CursorMoved { position: at })]);
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    }
}

/// Com a janela inteira na tela, o mouse encostado no canto fica no ponto zero, e a tela começa um
/// tiquinho depois. O `iced_winit` daqui põe o mouse para dentro do ponto, e o canto fecha.
#[test]
fn the_very_corner_closes_the_window() {
    use super::frame::{FrameMessage, around, settled};
    let press = |y: f32| {
        let below = iced::widget::space().width(iced::Fill).height(iced::Fill);
        let view = settled(iced::widget::stack![below, around(true)]);
        let mut screen = simulate(view, USUAL);
        screen.point_at((USUAL.width - 0.8, y));
        let _ = screen.simulate(iced_test::simulator::click());
        screen.into_messages().collect::<Vec<_>>()
    };
    assert!(press(0.0).is_empty(), "sem o ajuste, a primeira linha não é de ninguém");
    assert!(matches!(press(0.01)[..], [Message::Frame(FrameMessage::Close)]));
}

/// Mesmo quando tudo cai em meio ponto, o ícone fica no meio do botão, e o fundo o ocupa inteiro.
#[test]
fn icons_sit_in_the_middle_of_their_buttons() {
    use super::hubs::tool;
    for (size, offset) in [(40.0_f32, 10.25_f32), (40.0, 10.0), (40.0, 10.5), (40.0, 10.75)] {
        let add = tool(super::icons::Icon::Plus, theme::Kind::Quiet).width(size).height(size);
        let add = add.on_press(Message::Never);
        let view = super::frame::settled(iced::widget::container(add).padding(offset));
        let mut screen = simulate(view, Size::new(100.0, 100.0));
        screen.point_at((30.0, 30.0));
        let at = iced::mouse::Event::CursorMoved { position: (30.0, 30.0).into() };
        let _ = screen.simulate([iced::Event::Mouse(at)]);
        let picture = shot(&mut screen);
        let row = picture.height() * 30 / 100;
        let line: Vec<u8> = (0..picture.width()).map(|x| picture.get_pixel(x, row).0[0]).collect();
        let ends = |above: u8| {
            let first = line.iter().position(|it| *it > above).unwrap();
            (first, line.iter().rposition(|it| *it > above).unwrap() + 1)
        };
        let (fill, icon) = (ends(line[0] + 12), ends(150));
        #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
        let whole = (size * 2.0) as usize;
        assert_eq!(fill.1 - fill.0, whole, "o fundo em {offset}: {fill:?}");
        let (left, right) = (icon.0 - fill.0, fill.1 - icon.1);
        assert!(left.abs_diff(right) <= 1, "em {offset}: {left} à esquerda, {right} à direita");
    }
}

/// O gato do topo não anda nem muda de tamanho entre o início e um servidor.
#[test]
fn the_cat_on_top_never_moves() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, hubs) = hub(nekoyobu_hub::Role::Owner);
    let start = pixels(Home { servers: &servers, hubs: &hubs, ..home(t) }.view(), USUAL);
    let inside = pixels(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), USUAL);
    let scale = start.width() / 1280;
    let cat = |x: u32, y: u32| (x, y, start.get_pixel(x, y), inside.get_pixel(x, y));
    let area = (16 * scale..51 * scale).flat_map(|x| (4 * scale..48 * scale).map(move |y| (x, y)));
    let mut drawn = 0;
    for (x, y, one, other) in area.map(|(x, y)| cat(x, y)) {
        let away = one.0.iter().zip(other.0).map(|(a, b)| a.abs_diff(b)).max();
        assert!(away.unwrap() <= 2, "em {x}, {y}: {one:?} e {other:?}");
        drawn += u32::from(one.0[0] > 200);
    }
    assert!(drawn > 200, "o gato sumiu");
    // Ao lado dele, no início, o nome inteiro, que já ficou espremido até virar um traço.
    let bright = |x: u32| (10 * scale..44 * scale).any(|y| start.get_pixel(x, y).0[1] > 120);
    let name = (54 * scale..150 * scale).filter(|x| bright(*x)).count() as u32;
    assert!(name > 50 * scale, "{name}");
}

/// O total de pessoas online fica no alto do início, e some quando não se sabe.
#[test]
fn the_start_shows_how_many_are_online() {
    for language in Language::ALL {
        let t = language.texts();
        let words = (t.hub.online)("12");
        for size in [SMALLEST, USUAL] {
            let mut screen = simulate(home(t).view(), size);
            let at = screen.find(words.as_str()).unwrap().visible_bounds().unwrap();
            assert!(at.y < 50.0 && at.x < 340.0, "{at:?}");
            let mut screen = simulate(Home { online: None, ..home(t) }.view(), size);
            assert!(screen.find(words.as_str()).is_err());
        }
    }
}

/// Segurar alguém de um canal de voz e soltar em outro o leva, só para quem pode.
#[test]
fn people_are_dragged_between_voice_channels() {
    use iced::mouse::{Button, Event::*};
    let t = Language::PortugueseBrazil.texts();
    let (down, up) = (Some(ButtonPressed(Button::Left)), Some(ButtonReleased(Button::Left)));
    let right = Some(ButtonPressed(Button::Right));
    let leo = PublicKey([2; 32]);
    for (role, running, moves) in [
        (nekoyobu_hub::Role::Owner, "0.15.2", true),
        (nekoyobu_hub::Role::Owner, "0.14.2", false),
        (nekoyobu_hub::Role::Member, "0.15.2", false),
    ] {
        let (servers, mut hubs) = hub(role);
        hubs.lives[0].state.running = running.into();
        for voice in &mut hubs.lives[0].state.voices {
            voice.allowed = vec![leo, PublicKey([1; 32])];
        }
        let view = || hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
        let mut screen = simulate(view(), USUAL);
        let mut place = |name: &str| {
            let bounds = screen.find(name).unwrap().visible_bounds().unwrap();
            (bounds.center_x(), bounds.center_y())
        };
        // “voz” com Gabriel e Leo, e “jogos”, vazio, embaixo.
        let from = (place("voz").0 + 20.0, place("voz").1 + 62.0);
        let to = (from.0, from.1 + 36.0);
        let sent = play(view(), &[(from.0, from.1, down), (to.0, to.1, None), (to.0, to.1, up)]);
        let is_carried =
            matches!(sent[..], [Message::Hub(HubMessage::Carry(0, who, 2))] if who == leo);
        assert_eq!(is_carried, moves, "{role:?} {running} {sent:?}");
        // Sem arrastar, mostra o cartão.
        let sent = play(view(), &[(from.0, from.1, down), (from.0, from.1, up)]);
        assert!(
            matches!(sent[..], [Message::Peek(Some(it))] if it.is_kept && it.whom == Whom::Key(leo)),
            "{sent:?}"
        );
        // Solto no mesmo canal, nada muda.
        let near = (from.0 + 20.0, from.1 - 20.0);
        let sent =
            play(view(), &[(from.0, from.1, down), (near.0, near.1, None), (near.0, near.1, up)]);
        assert!(sent.is_empty(), "{sent:?}");
        let sent = play(view(), &[(from.0, from.1, right)]);
        assert!(
            matches!(sent[..], [Message::Menu(Some(Menu { target: Target::Member(0, who), .. }))]
                if who == leo),
            "{sent:?}"
        );
        // Quem pode, mas está em um servidor antigo, fica sabendo o que falta.
        let options = hub_view(t, &servers, &hubs).member_options(0, leo);
        let is_there = |it: &&Item<'_>| matches!(it, Item::More(_, Target::Carry(0, _)));
        assert_eq!(options.iter().any(|it| is_there(&it)), moves);
        let is_old =
            |it: &Item<'_>| matches!(it, Item::Action(_, Message::Hub(HubMessage::TooOld)));
        let can = role == nekoyobu_hub::Role::Owner;
        assert_eq!(options.iter().any(is_old), can && !moves);
    }
}

/// No botão direito sobre um membro, só quem cuida do servidor pode calar e banir, e nunca a quem
/// manda tanto quanto ele.
#[test]
fn members_have_options_for_who_runs_the_server() {
    use nekoyobu_hub::Role;
    let t = Language::PortugueseBrazil.texts();
    let [gabriel, leo, bia] = [1, 2, 3].map(|key| PublicKey([key; 32]));
    let labels = |role, who| -> Vec<String> {
        let (servers, mut hubs) = hub(role);
        hubs.lives[0].state.running = "0.15.2".into();
        let items = hub_view(t, &servers, &hubs).member_options(0, who);
        let name = |item| match item {
            Item::Action(label, _) | Item::Danger(label, _) => Some(label.to_owned()),
            _ => None,
        };
        items.into_iter().filter_map(name).collect()
    };
    // Leo está em um canal de voz, e Bia não.
    assert_eq!(labels(Role::Owner, leo), [t.hub.hush_here, t.hub.hush_all, t.hub.ban_here]);
    assert_eq!(labels(Role::Owner, bia), [t.hub.hush_all, t.hub.ban_here]);
    assert_eq!(labels(Role::Admin, bia), [t.hub.hush_all, t.hub.ban_here]);
    assert!(labels(Role::Admin, leo).is_empty(), "outro administrador");
    assert!(labels(Role::Owner, gabriel).is_empty(), "eu mesmo");
    assert!(labels(Role::Member, bia).is_empty());
    let (servers, hubs) = hub(Role::Owner);
    let view = || hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
    let mut screen = simulate(view(), USUAL);
    let at = screen.find(t.hub.admin).unwrap().visible_bounds().unwrap().center();
    let right = Some(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Right));
    let sent = play(view(), &[(at.x, at.y, right)]);
    assert!(
        matches!(sent[..], [Message::Menu(Some(Menu { target: Target::Member(0, who), .. }))]
            if who == leo),
        "{sent:?}"
    );
    let dialog = hub_view(t, &servers, &hubs).dialog(HubDialog::Ban(0, leo), None);
    let sent = click(dialog, USUAL, t.hub.ban_here);
    assert!(matches!(sent[..], [Message::Hub(HubMessage::BanFrom(0, who))] if who == leo));
}

/// Na lista de um canal de voz, quem não ouve nada mostra os dois símbolos, e o botão de minimizar
/// não fica em cima de ninguém.
#[test]
fn minimizing_never_covers_anyone() {
    let t = Language::PortugueseBrazil.texts();
    for count in [2, 4, 9] {
        let people = room(count);
        for size in [USUAL, SMALLEST, Size::new(1000.0, 900.0)] {
            let view = || CallView { ..call(t, &people, &[]) }.view();
            let mut screen = simulate(view(), size);
            let names = people.people.iter().map(|person| person.name.clone());
            // O cartão vai além do nome: a margem dele até a borda cobre isso.
            for name in names {
                let Ok(found) = screen.find(name.as_str()) else { continue };
                assert!(found.bounds().x < size.width - 44.0, "{count} {size:?} {name}");
            }
            // No canto de cima da direita do palco, e só com o mouse na chamada.
            let at = (size.width - 16.0 - 6.0 - 16.0, 56.0 + 16.0 + 6.0 + 16.0);
            let press = Some(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left));
            let lift = Some(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left));
            let mut screen = simulate(view(), size);
            screen.point_at(iced::Point::new(at.0, at.1));
            let _ = screen.simulate([press, lift].into_iter().flatten().map(iced::Event::Mouse));
            let sent: Vec<_> = screen.into_messages().collect();
            assert!(
                matches!(sent[..], [Message::PlaceCall(CallPlace::Small)]),
                "{size:?} {sent:?}"
            );
        }
    }
}

/// Só quem escreveu muda, e apagar pergunta antes.
#[test]
fn messages_can_be_changed_and_deleted_with_care() {
    use nekoyobu_hub::{Edit, Role};
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(Role::Owner);
    hubs.page = Some(HubPage::Talk(0));
    hubs.lives[0].state.running = "0.15.3".into();
    let edit = |text: &str| Edit { at: 1_790_000_400_000, text: text.into(), signature: "".into() };
    let mine = |hubs: &mut Hubs| {
        let pages = &mut hubs.lives[0].state.pages;
        pages.values_mut().find_map(|it| it.all.iter_mut().find(|it| it.id == 2)).unwrap().edit =
            Some(edit("Domingo às nove"));
        hubs.lives[0].state.version += 1;
        hubs.lives[0].arrange(Some(PublicKey([1; 32])));
    };
    mine(&mut hubs);
    hubs.lives[0].state.edits = Some((2, vec![edit("Domingo às nove")]));
    let view = || hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
    let mut screen = simulate(view(), USUAL);
    assert!(
        screen.find("Domingo às nove").is_ok()
            && screen.find("Boa! Sábado às nove, então?").is_err()
    );
    let edited = format!("({})", t.hub.edited);
    let sent = click(view(), USUAL, &edited);
    assert!(matches!(sent[..], [Message::Hub(HubMessage::ShowEdits(2))]), "{sent:?}");
    let dialog = || hub_view(t, &servers, &hubs).dialog(HubDialog::Edits(2), None);
    let mut screen = simulate(dialog(), USUAL);
    for words in ["Boa! Sábado às nove, então?", "Domingo às nove"] {
        assert!(screen.find(words).is_ok(), "{words}");
    }
    let dialog = hub_view(t, &servers, &hubs).dialog(HubDialog::Delete(2), None);
    let sent = click(dialog, USUAL, t.hub.delete);
    assert!(matches!(sent[..], [Message::Hub(HubMessage::Delete(2))]), "{sent:?}");
}

/// Quem pode desenhar fica em uma lista ao lado. O primeiro botão muda quando todos já podem.
#[test]
fn the_pens_open_beside_the_sharing_menu() {
    use crate::app::DrawingMessage;
    let snapshot = room(2);
    let everyone: Vec<_> = snapshot.people.iter().map(|person| person.id).collect();
    for t in Language::ALL.map(Language::texts) {
        for size in [SMALLEST, USUAL] {
            let shown = |pens: Pens, share_fold, label: &str| {
                let mut drawing = Drawing::default();
                drawing.pens = pens;
                let (sharing, share_menu) = (Some(Some(false)), true);
                let call = call(t, &snapshot, &[]);
                let view = CallView { sharing, share_menu, share_fold, drawing: &drawing, ..call };
                click(view.view(), size, label)
            };
            let sent = shown(Pens::Nobody, None, t.share.draw_who);
            assert!(matches!(sent[..], [Message::ShareFold(Fold::Pens)]), "{sent:?}");
            let sent = shown(Pens::Nobody, None, t.share.draw_time);
            assert!(matches!(sent[..], [Message::ShareFold(Fold::Time)]), "{sent:?}");
            // Uma desmarcada basta para voltar a oferecer a todos.
            for pens in [Pens::Nobody, Pens::Some(vec![everyone[0]])] {
                let sent = shown(pens, Some(Fold::Pens), t.share.draw_all);
                assert!(
                    matches!(sent[..], [Message::Drawing(DrawingMessage::AllowAll(true))]),
                    "{sent:?}"
                );
            }
            for pens in [Pens::All, Pens::Some(everyone.clone())] {
                let sent = shown(pens, Some(Fold::Pens), t.share.draw_none);
                assert!(
                    matches!(sent[..], [Message::Drawing(DrawingMessage::AllowAll(false))]),
                    "{sent:?}"
                );
            }
            let sent = shown(Pens::Nobody, Some(Fold::Time), t.share.draw_stays);
            assert!(matches!(sent[..], [Message::Drawing(DrawingMessage::Stays(0))]), "{sent:?}");
        }
    }
}

/// Compartilhando, o botão abre as opções acima dele. Sem compartilhar, vai direto à tela.
#[test]
fn sharing_opens_its_options_above_the_button() {
    let snapshot = room(2);
    for t in Language::ALL.map(Language::texts) {
        let live = |share_menu| {
            CallView { sharing: Some(Some(false)), share_menu, ..call(t, &snapshot, &[]) }.view()
        };
        let sent = click(live(false), USUAL, t.share.sharing);
        assert!(matches!(sent[..], [Message::ShareMenu]), "{sent:?}");
        let sent = click(call(t, &snapshot, &[]).view(), USUAL, t.share.button);
        assert!(matches!(sent[..], [Message::Share(ShareMessage::Open)]), "{sent:?}");
        for size in [SMALLEST, USUAL] {
            let sent = click(live(true), size, t.share.change);
            assert!(matches!(sent[..], [Message::Share(ShareMessage::Open)]), "{sent:?}");
            let sent = click(live(true), size, t.share.stop);
            assert!(matches!(sent[..], [Message::Share(ShareMessage::Stop)]), "{sent:?}");
        }
        let mut screen = simulate(live(true), USUAL);
        let mut place = |label: &str| screen.find(label).unwrap().visible_bounds().unwrap();
        let (button, stop) = (place(t.share.sharing), place(t.share.stop));
        assert!(stop.y + stop.height < button.y - 10.0 && (stop.x - button.x).abs() < 60.0);
    }
}

/// Quem eu silenciei fica com o contorno laranja, falando ou mudo, e na lista do servidor também.
#[test]
fn whom_i_silenced_looks_different() {
    use super::stage::{Status, voice_of};
    use super::theme::Voice;
    let (speaking, silenced) = ([PeerId(1)], [PeerId(1)]);
    let leo = person(PeerId(1), "Leo");
    let muted = Person { mic_muted: true, ..leo.clone() };
    let mine = Heard { speaking: &speaking, silenced: &silenced };
    let others = Heard { speaking: &speaking, silenced: &[] };
    assert_eq!([voice_of(&leo, mine), voice_of(&muted, mine)], [Voice::Silenced; 2]);
    assert_eq!([voice_of(&leo, others), voice_of(&muted, others)], [Voice::Speaking, Voice::Muted]);
    assert!(Status::of(&leo, mine).mic().is_some() && Status::of(&leo, others).mic().is_none());
    // Só sem microfone, e sem ouvir também: cores diferentes. O áudio reduzido, outra.
    let deaf = Person { deafened: true, reduced: 40, ..muted.clone() };
    let low = Person { reduced: 40, ..leo.clone() };
    let quiet = Heard { speaking: &[], silenced: &[] };
    assert_eq!([voice_of(&deaf, others), voice_of(&low, quiet)], [Voice::Deaf, Voice::Reduced]);
    assert!(Status::of(&low, quiet).cut().is_some() && Status::of(&deaf, quiet).cut().is_none());
    assert!(Status::of(&muted, quiet).mic().is_some() && Status::of(&deaf, quiet).mic().is_none());
}

/// A lista de amigos abre na tela do servidor, no lugar da de membros, em qualquer tamanho.
#[test]
fn friends_open_beside_a_server() {
    for t in Language::ALL.map(Language::texts) {
        let (servers, mut hubs) = hub(nekoyobu_hub::Role::Member);
        for size in [SMALLEST, USUAL] {
            hubs.friends = false;
            let view = |hubs: &Hubs| {
                let mut screen = simulate(hub_view(t, &servers, hubs).view(HubPage::Talk(0)), size);
                let id = t.friends.your_id.to_owned();
                let staff = format!("{} · 2", t.hub.staff.to_uppercase());
                [id, staff].map(|it| screen.find(it.as_str()).is_ok())
            };
            assert_eq!(view(&hubs), [false, size == USUAL]);
            let sent = keyboard::sent_by(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), size);
            assert!(sent.iter().any(|it| matches!(it, Message::Hub(HubMessage::Friends))));
            hubs.friends = true;
            assert_eq!(view(&hubs), [true, false]);
        }
    }
}

fn shout() -> nekoyobu_hub::Shout {
    nekoyobu_hub::Shout {
        id: 9,
        by: nekoyobu_hub::Named { key: PublicKey([1; 32]), name: "Ana".into() },
        text: "Hoje o servidor para às 20h para atualizar. Volta em dez minutos.".into(),
        until: None,
    }
}

/// O nome de quem se ajusta cabe inteiro, sem passar por baixo do número, e o menu nunca sai da janela.
#[test]
fn the_menu_makes_room_for_a_long_name() {
    use super::menu::roomy;
    assert_eq!(roomy("Volume de Garçom Anônimo"), "Volume de Garçom Anônimo");
    let long = roomy(&format!("Volume de {}", "Maximiliano ".repeat(9)));
    assert!(long.ends_with('…') && long.chars().count() > 30, "{long}");
}

/// Passeia com o mouse pela janela, quadro a quadro, na placa de verdade: minimizar, maximizar e fechar continuam
/// pintados onde quer que ele esteja.
#[test]
#[ignore = "usa a placa de vídeo"]
fn the_window_buttons_are_always_painted() {
    use iced::advanced::renderer::Headless;
    use iced::{Event, mouse, window};
    use iced_test::runtime::{UserInterface, user_interface};
    let t = Language::PortugueseBrazil.texts();
    let (snapshot, screens) = (room(4), tiles());
    let mut lost = Vec::new();
    super::motion::enable(std::env::var_os("NEKO_ANIMA").is_some());
    let backend = std::env::var("NEKO_DESENHO").ok();
    let scales = std::env::var("NEKO_ESCALA")
        .map_or(vec![1.0_f32, 1.25, 1.5, 1.75], |scale| vec![scale.parse().unwrap()]);
    for scale in scales {
        // Como a pessoa a deixou, ponto a ponto.
        let wide: u32 = std::env::var("NEKO_LARGURA").map_or(1280, |wide| wide.parse().unwrap());
        let size = Size::new(wide, wide * 5 / 8 + 1);
        let window_size = Size::new(size.width as f32 / scale, size.height as f32 / scale);
        let away = window_size.width - 1280.0;
        for tone in [Tone::Oled, Tone::Light] {
            for has_tiles in [false, true] {
                let mut renderer = iced_test::futures::futures::executor::block_on(
                    <iced::Renderer as Headless>::new(
                        super::fonts::REGULAR,
                        16.0.into(),
                        backend.as_deref(),
                    ),
                )
                .unwrap();
                let theme = theme::new(tone);
                let mut cache = user_interface::Cache::new();
                let mut spots = vec![(600.0, 400.0), (900.0, 30.0), (1200.0, 30.0)];
                spots.extend((0..16).map(|step| (1115.0 + step as f32 * 10.0, 24.0)));
                spots.extend([
                    (1160.0, 80.0),
                    (1160.0, 120.0),
                    (640.0, 3.0),
                    (1277.0, 2.0),
                    (1240.0, 1.0),
                ]);
                for (x, y) in spots {
                    let x = x + away;
                    for _ in 0..if super::motion::is_on() { 9 } else { 4 } {
                        if super::motion::is_on() {
                            std::thread::sleep(std::time::Duration::from_millis(9));
                        }
                        let base = call(t, &snapshot, &[]);
                        let view =
                            if has_tiles { CallView { tiles: &screens, ..base } } else { base };
                        let whole = iced::widget::stack![view.view(), super::frame::around(false)];
                        let whole = super::fonts::fresh(super::frame::settled(whole));
                        let mut ui = UserInterface::build(whole, window_size, cache, &mut renderer);
                        let at = iced::Point::new(x, y);
                        let cursor = mouse::Cursor::Available(at);
                        let events = [
                            Event::Mouse(mouse::Event::CursorMoved { position: at }),
                            Event::Window(
                                window::Event::RedrawRequested(std::time::Instant::now()),
                            ),
                        ];
                        let mut messages = Vec::new();
                        let clipboard = &mut iced::advanced::clipboard::Null;
                        let _ = ui.update(&events, cursor, &mut renderer, clipboard, &mut messages);
                        let style =
                            iced::advanced::renderer::Style { text_color: iced::Color::WHITE };
                        ui.draw(&mut renderer, &theme, &style, cursor);
                        cache = ui.into_cache();

                        let back = theme::colors(&theme).background;
                        let picture = renderer.screenshot(size, scale, back);
                        let light = |px: u32, py: u32| {
                            let at = ((py * size.width + px) * 4) as usize;
                            [0, 1, 2].map(|part| i32::from(picture[at + part]))
                        };
                        for index in 0..3 {
                            let middle = window_size.width - 46.0 * (2.5 - index as f32);
                            let (left, top) =
                                (((middle - 7.0) * scale) as u32, (21.0 * scale) as u32);
                            let side = (14.0 * scale) as u32;
                            let all =
                                (0..side * side).map(|it| light(left + it % side, top + it / side));
                            let all: Vec<_> = all.collect();
                            let spread = |part: usize| {
                                let values = all.iter().map(|it: &[i32; 3]| it[part]);
                                values.clone().max().unwrap() - values.min().unwrap()
                            };
                            if (0..3).map(spread).max().unwrap() < 40 {
                                lost.push((scale, tone, has_tiles, (x, y), index));
                            }
                        }
                    }
                }
            }
        }
    }
    println!(
        "{}",
        iced::advanced::renderer::Headless::name(
            &iced_test::futures::futures::executor::block_on(<iced::Renderer as Headless>::new(
                super::fonts::REGULAR,
                16.0.into(),
                backend.as_deref()
            ))
            .unwrap()
        )
    );
    println!("{} sumiços: {:?}", lost.len(), &lost[..lost.len().min(20)]);
    assert!(lost.is_empty());
}

/// O que se vê quando o Windows não abre o vídeo de “Assistir junto”: `NEKO_FILMES=<pasta>`, com
/// `NEKO_FAULT=hevc` para fingir que falta a extensão.
#[cfg(windows)]
#[test]
#[ignore = "precisa de vídeos, e abre a saída de som"]
fn photos_of_films_that_do_not_play() {
    use nekoyobu_network::{FileId, Reel, Together};
    let folder = std::path::PathBuf::from(std::env::var("NEKO_FILMES").unwrap());
    let t = Language::PortugueseBrazil.texts();
    for (name, part) in [("hevc-10", "falta"), ("h264-10", "dez"), ("h264-ac3", "mudo")] {
        let path = folder.join(format!("{name}.mkv"));
        let size = std::fs::metadata(&path).unwrap().len();
        let film = nekoyobu_video::Film::open(&path, size).unwrap();
        let showing = crate::film::Showing::start(
            FileId { owner: None, number: 1 },
            film,
            None,
            0,
            nekoyobu_video::Manner::default(),
        );
        let title = "Um episódio de anime qualquer - S03E10 [PT-BR Subs].mkv".to_owned();
        let reel = Reel {
            by: PeerId(0),
            title,
            size,
            file: 1,
            at: 0,
            paused: false,
            turn: 1,
            shared: false,
        };
        let together = Together { reel, since: std::time::Instant::now(), is_mine: true };
        let (showing, volume) = (Some(&showing), 0);
        let view = || super::cinema::CinemaView {
            t,
            together: &together,
            by: "Ana",
            is_in: true,
            showing,
            volume,
            is_full: false,
        };
        // O vídeo só abre depois de a janela dizer em que placa é desenhada.
        drop(real_shot(view().film(), Size::new(520.0, 380.0), Tone::Oled, 1.0));
        std::thread::sleep(std::time::Duration::from_secs(2));
        for width in [520.0, 1000.0] {
            let screen = iced::widget::column![view().film(), view().strip()].spacing(8);
            let shot = real_shot(screen.into(), Size::new(width, 380.0), Tone::Oled, 1.0);
            let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/telas");
            shot.save(format!("{to}/filme-{part}-{width}.png")).unwrap();
        }
    }
}

/// Uma imagem de verdade, inteira e aproximada no canto de baixo, como a placa a desenha: `NEKO_FILME=<vídeo>` e
/// `WGPU_BACKEND=dx12`, que é o que o programa usa.
#[cfg(windows)]
#[test]
#[ignore = "precisa de um vídeo e da placa de vídeo"]
fn photos_of_a_closer_screen() {
    use nekoyobu_network::FileId;
    let path = std::path::PathBuf::from(std::env::var("NEKO_FILME").unwrap());
    let size = std::fs::metadata(&path).unwrap().len();
    let film = nekoyobu_video::Film::open(&path, size).unwrap();
    let manner = nekoyobu_video::Manner::default();
    let file = FileId { owner: None, number: 1 };
    let showing = crate::film::Showing::start(file, film, None, 0, manner);
    let area = Size::new(800.0, 600.0);
    let view =
        |zoom| super::screen::View::new(showing.screen().unwrap().clone()).zoomed(zoom).view();
    // O vídeo só abre depois de a janela dizer em que placa é desenhada.
    drop(real_shot(view(Default::default()), area, Tone::Oled, 1.0));
    std::thread::sleep(std::time::Duration::from_secs(2));
    let screen = showing.screen().unwrap();
    assert!(screen.latest().is_some(), "{:?}", screen.failure());
    for (name, near) in [("inteira", 1.0), ("perto", 3.0)] {
        let zoom = super::zoom::Zoom::default().near(near, iced::Point::new(800.0, 525.0), area);
        let shot = real_shot(view(zoom), area, Tone::Oled, 1.0);
        let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/telas");
        shot.save(format!("{to}/zoom-{name}.png")).unwrap();
    }
}

/// Em nenhum tamanho de janela um quadro entra na barra do topo, onde ficam minimizar, maximizar e
/// fechar, nem sai por baixo.
#[test]
fn nothing_covers_the_window_buttons() {
    use iced::advanced::{Layout, layout::Limits, widget::Tree};
    let t = Language::PortugueseBrazil.texts();
    // Sem a moldura do programa, como no Linux, vale só a margem de cada um. A menor é a do cartão.
    let first = super::frame::below(8.0);
    let mut renderer =
        iced::Renderer::Secondary(iced_tiny_skia::Renderer::new(fonts::REGULAR, 16.0.into()));
    drop(simulate(iced::widget::space().into(), USUAL));
    // O quadro é a primeira peça que não ocupa a janela inteira.
    fn card(layout: Layout<'_>, window: Size) -> Option<iced::Rectangle> {
        let all = layout.bounds();
        if all.width < window.width - 1.0 && all.height < window.height - 1.0 {
            return Some(all);
        }
        layout.children().find_map(|it| card(it, window))
    }
    for window in
        [SMALLEST, Size::new(1000.0, 600.0), Size::new(1428.0, 753.0), Size::new(1920.0, 1080.0)]
    {
        let tall = || iced::widget::space().width(600).height(5000);
        let tight = || iced::widget::space().width(620).height(400);
        let low = || iced::widget::space().width(400).height(120);
        let views: [Element<'_, Message>; 5] = [
            super::dialog::over(None, tall(), Some(Message::Never)),
            super::dialog::over(None, low(), Some(Message::Never)),
            super::safety::terms(t, None),
            super::peek::float(tall(), super::peek::Spot::At(Some(iced::Point::new(900.0, 5.0)))),
            super::dialog::over(None, tight(), Some(Message::Never)),
        ];
        for (index, mut view) in views.into_iter().enumerate() {
            let mut tree = Tree::new(&view);
            let node =
                view.as_widget_mut().layout(&mut tree, &renderer, &Limits::new(Size::ZERO, window));
            let is =
                card(Layout::new(&node), window).unwrap_or_else(|| panic!("{index} em {window:?}"));
            let controls = window.width - super::frame::CONTROLS;
            let is_beside = is.y >= 15.0 && is.x + is.width <= controls;
            let ends = is.y + is.height <= window.height - 7.0;
            assert!((is.y >= first || is_beside) && ends, "{index} em {window:?}: {is:?}");
            // Nada do que cabe justo se perde.
            assert!(index != 4 || (is.height - 400.0).abs() < 1.0, "{is:?}");
            // O que é baixo continua no meio da janela.
            if index == 1 {
                assert!((is.center_y() - window.height / 2.0).abs() < 1.0);
            }
        }
    }
    let _ = &mut renderer;
}

/// Em um vídeo estreito, a barra do volume sobe do alto-falante, e fica enquanto o mouse estiver nela.
#[test]
fn the_volume_rises_from_the_speaker() {
    use iced::{Event, mouse};
    #[derive(Debug, Clone, PartialEq)]
    enum Did {
        Pressed,
        Seek,
        Volume(f32),
    }
    let size = Size::new(250.0, 340.0);
    let bar = super::cover::Bar {
        part: 0.4,
        label: "0:14 / 0:19".into(),
        on_seek: Box::new(|_| Did::Seek),
        volume: 0.5,
        on_volume: Box::new(Did::Volume),
        has_volume: true,
    };
    let film = iced::widget::space().width(250).height(340);
    let cover = super::cover::cover(film, Did::Pressed).bar(Some(bar));
    let mut ui = iced_test::Simulator::with_size(iced::Settings::default(), size, cover);
    let speaker = iced::Point::new(232.0, 325.0);
    let mut go = |to: iced::Point, press: Option<bool>| {
        ui.point_at(to);
        let _ = ui.simulate([Event::Mouse(mouse::Event::CursorMoved { position: to })]);
        let button = mouse::Button::Left;
        let _ = ui.simulate(press.map(|on| {
            Event::Mouse(if on {
                mouse::Event::ButtonPressed(button)
            } else {
                mouse::Event::ButtonReleased(button)
            })
        }));
    };
    let high = iced::Point::new(232.0, 222.0);
    // Sem passar pelo alto-falante, ali em cima ainda é o vídeo.
    go(high, Some(true));
    go(high, Some(false));
    go(speaker, None);
    go(high, Some(true));
    // Arrastar para baixo, mesmo saindo dela, abaixa até calar.
    go(iced::Point::new(120.0, 339.0), None);
    go(iced::Point::new(120.0, 339.0), Some(false));
    // Longe, ela já fechou.
    go(high, Some(true));
    go(speaker, None);
    std::thread::sleep(std::time::Duration::from_millis(30));
    if std::env::var_os("FOTOS").is_some() {
        let shot = ui.snapshot(&theme::new(Tone::Dark)).unwrap();
        let to = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/telas/volume-sobe");
        let _ = std::fs::remove_file(format!("{to}-wgpu.png"));
        shot.matches_image(to).unwrap();
    }
    let mut did: Vec<_> = ui.into_messages().collect();
    did.dedup();
    assert_eq!(did, [Did::Pressed, Did::Volume(1.0), Did::Volume(0.0), Did::Pressed]);
}

/// O menu das legendas e do áudio de Assistir junto diz o nome de cada faixa, e marca a que vale.
#[test]
fn a_film_offers_its_words_and_voices() {
    use nekoyobu_video::Track;
    let t = Language::PortugueseBrazil.texts();
    let track = |stream, language: &str, title: &str| Track {
        stream,
        language: language.into(),
        title: title.into(),
    };
    let words = [
        track(3, "eng", ""),
        track(4, "por", "Português (Brasil)"),
        track(5, "por", "Placas"),
        track(6, "und", ""),
        track(7, "por", "Placas"),
    ];
    let sounds = [track(1, "jpn", ""), track(2, "por", "Dublado")];
    let state = nekoyobu_video::Playback {
        words: words.to_vec(),
        word: Some(4),
        sounds: sounds.to_vec(),
        sound: Some(1),
        ..Default::default()
    };
    let names = |target| {
        let (title, items) = super::cinema::choices(t, "Episódio", &state, target).unwrap();
        let names = items.into_iter().map(|item| match item {
            Item::Check(name, on, _) => (name.to_owned(), on),
            Item::Choice(name, on, _) => (name, on),
            Item::More(name, _) => (name.to_owned(), false),
            _ => unreachable!(),
        });
        (title, names.collect::<Vec<_>>())
    };
    let is = |(name, on): (&str, bool)| (name.to_owned(), on);
    let (title, all) = names(super::menu::Target::FilmWords);
    assert_eq!(title, "Legendas");
    let wanted = [
        ("Nenhuma", false),
        ("Inglês", false),
        ("Português (Brasil)", true),
        ("Português, Placas 1", false),
        ("Faixa 4", false),
        ("Português, Placas 2", false),
    ];
    assert_eq!(all, wanted.map(is));
    let (_, all) = names(super::menu::Target::FilmVoice);
    assert_eq!(all, [("Japonês", true), ("Português, Dublado", false)].map(is));
    assert_eq!(names(super::menu::Target::Film).1.len(), 2);
}

/// Sem a placa de vídeo, só o que mudou é pintado de novo. Quadro a quadro, com o mouse passeando, a janela tem de
/// ficar igual a uma pintada inteira.
#[test]
#[ignore = "demora"]
fn painting_only_what_changed_gives_the_same_window() {
    use iced::{Event, mouse, window};
    use iced_test::runtime::{UserInterface, user_interface};
    use iced_tiny_skia::graphics::{Viewport, damage};
    use resvg::tiny_skia::{Mask, Pixmap};
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(4);
    drop(simulate(iced::widget::space().into(), USUAL));
    super::motion::enable(true);
    let scale: f32 = std::env::var("NEKO_ESCALA").map_or(1.0, |scale| scale.parse().unwrap());
    let theme = theme::new(Tone::Oled);
    let back = theme::colors(&theme).background;
    let new = || iced_tiny_skia::Renderer::new(super::fonts::REGULAR, 16.0.into());
    let mut renderer = iced::Renderer::Secondary(new());
    let (width, height) = ((USUAL.width * scale) as u32, (USUAL.height * scale) as u32);
    let viewport = Viewport::with_physical_size(Size::new(width, height), scale);
    let (mut kept, mut whole) =
        (Pixmap::new(width, height).unwrap(), Pixmap::new(width, height).unwrap());
    let mut mask = Mask::new(width, height).unwrap();
    let mut last: Option<Vec<iced_tiny_skia::Layer>> = None;
    let mut cache = user_interface::Cache::new();
    let mut spots = vec![(600.0, 400.0), (900.0, 30.0), (1200.0, 30.0), (600.0, 400.0)];
    spots.extend((0..16).map(|step| (1115.0 + step as f32 * 10.0, 24.0)));
    spots.extend([(1160.0, 80.0), (1160.0, 120.0), (1190.0, 30.0), (900.0, 300.0), (1150.0, 10.0)]);
    let mut wrong = Vec::new();
    for (index, (x, y)) in spots.into_iter().enumerate() {
        for step in 0..5 {
            std::thread::sleep(std::time::Duration::from_millis(30));
            let view = super::frame::settled(call(t, &snapshot, &[]).view());
            let view = iced::widget::stack![view, super::frame::around(false)];
            let mut ui = UserInterface::build(view, USUAL, cache, &mut renderer);
            let at = iced::Point::new(x, y);
            let cursor = mouse::Cursor::Available(at);
            let events = [
                Event::Mouse(mouse::Event::CursorMoved { position: at }),
                Event::Window(window::Event::RedrawRequested(std::time::Instant::now())),
            ];
            let clipboard = &mut iced::advanced::clipboard::Null;
            let _ = ui.update(&events, cursor, &mut renderer, clipboard, &mut Vec::new());
            let style = iced::advanced::renderer::Style { text_color: iced::Color::WHITE };
            ui.draw(&mut renderer, &theme, &style, cursor);
            cache = ui.into_cache();
            let iced::Renderer::Secondary(painter) = &mut renderer else { unreachable!() };
            let all = iced::Rectangle::with_size(viewport.logical_size());
            let layers = painter.layers().to_vec();
            let changed = last.as_ref().map_or(vec![all], |last| {
                damage::diff(
                    last,
                    &layers,
                    |layer| vec![layer.bounds],
                    iced_tiny_skia::Layer::damage,
                )
            });
            last = Some(layers);
            let changed = damage::group(changed, all);
            painter.draw(&mut kept.as_mut(), &mut mask, &viewport, &changed, back);
            painter.draw(&mut whole.as_mut(), &mut mask, &viewport, &[all], back);
            let differs = |(a, b): (&[u8], &[u8])| (0..3).any(|it| a[it].abs_diff(b[it]) > 24);
            let spots: Vec<_> = kept
                .data()
                .chunks(4)
                .zip(whole.data().chunks(4))
                .enumerate()
                .filter(|(_, pair)| differs(*pair))
                .map(|(at, _)| (at as u32 % width, at as u32 / width))
                .collect();
            if !spots.is_empty() {
                let (left, right) =
                    (spots.iter().map(|it| it.0).min(), spots.iter().map(|it| it.0).max());
                let (top, low) =
                    (spots.iter().map(|it| it.1).min(), spots.iter().map(|it| it.1).max());
                wrong.push((index, step, (x, y), spots.len(), (left, right, top, low)));
            }
        }
    }
    println!("{} quadros errados: {:#?}", wrong.len(), &wrong[..wrong.len().min(12)]);
    assert!(wrong.is_empty());
}

/// Só se oferece menos do que a pessoa transmite, e quem está em uma versão antiga não tem a opção.
#[test]
fn the_quality_i_watch_is_offered_only_below_theirs() {
    let t = Language::PortugueseBrazil.texts();
    let screens = tiles();
    let id = screens.iter().find_map(|it| match it.owner {
        Owner::Peer(id) => Some(id),
        _ => None,
    });
    let id = id.unwrap();
    let options = |size, fps, has_tastes, target| {
        let mut shown = room(4);
        for person in &mut shown.people {
            person.stream.screen = Some(nekoyobu_network::Stream { size, fps, has_sound: false });
            person.has_tastes = has_tastes;
        }
        let video = nekoyobu_storage::Video { watch_height: Some(1080), ..Default::default() };
        let view = CallView { tiles: &screens, video: &video, ..call(t, &shown, &[]) };
        let (_, items) = view.option_list(target).unwrap();
        items
            .iter()
            .filter_map(|item| match item {
                Item::Check(label, on, _) => Some(((*label).to_owned(), *on)),
                Item::More(label, _) => Some(((*label).to_owned(), false)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let named = |list: &[(String, bool)], wanted: &[(&str, bool)]| {
        assert!(
            list.iter().map(|(label, on)| (label.as_str(), *on)).eq(wanted.iter().copied()),
            "{list:?}"
        );
    };
    let whole = t.share.watch_whole;
    let list = options((2560, 1440), 60, true, Target::Lines(id));
    named(&list, &[(whole, false), ("1080p", true), ("720p", false), ("480p", false)]);
    let list = options((2560, 1440), 60, true, Target::Rate(id));
    named(&list, &[(whole, true), ("30 FPS", false)]);
    // Uma menor do que a que escolhi vem como é.
    let list = options((1280, 720), 30, true, Target::Lines(id));
    named(&list, &[(whole, true), ("480p", false)]);
    let offers = |fps, has_tastes| {
        let all = options((1280, 720), fps, has_tastes, Target::Tile(Owner::Peer(id)));
        [t.share.watch_lines, "FPS"].map(|name| all.iter().any(|(label, _)| label == name))
    };
    assert_eq!([offers(60, true), offers(30, true)], [[true, true], [true, false]]);
    assert_eq!(offers(60, false), [false, false]);
}

/// Logo abaixo do nome de alguém da chamada, escrever a ele, ao lado dela. A quem bloqueei, não.
#[test]
fn a_message_is_one_click_away_in_a_call() {
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(4);
    let person = snapshot.people.iter().find(|it| it.identity.is_some()).unwrap();
    let (id, key) = (person.id, person.identity.unwrap());
    let view = call(t, &snapshot, &[]);
    let (_, items) = view.option_list(Target::Person(id)).unwrap();
    assert!(matches!(
        &items[..2],
        [Item::Profile(_), Item::Action(label, Message::Friends(FriendsMessage::Aside(to)))]
            if *label == t.friends.talk && *to == key
    ));
}

/// A barra de volume segue o mouse, e a porcentagem volta a 100% com um clique.
#[test]
fn the_volume_bar_follows_the_mouse_and_resets() {
    use iced::mouse::{Button, Event::*};
    let (down, up) = (Some(ButtonPressed(Button::Left)), Some(ButtonReleased(Button::Left)));
    let bar = || {
        let bar = super::widgets::volume("Volume de Leo", 150, 200, |now| {
            Message::PersonVolume(PeerId(1), now)
        });
        iced::widget::container(bar).width(260).into()
    };
    let volumes = |sent: &[Message]| -> Vec<u16> {
        let read = |it: &Message| match it {
            Message::PersonVolume(_, now) => Some(*now),
            Message::Settle(it) => match &**it {
                Message::PersonVolume(_, now) => Some(*now),
                _ => None,
            },
            _ => None,
        };
        sent.iter().filter_map(read).collect()
    };
    let sent = play(bar(), &[(65.0, 40.0, down), (195.0, 40.0, None), (260.0, 90.0, up)]);
    assert_eq!(volumes(&sent)[0], 50, "{sent:?}");
    assert!(volumes(&sent).contains(&150) || volumes(&sent).last() == Some(&200), "{sent:?}");
    assert!(matches!(sent.last(), Some(Message::Persist)), "{sent:?}");
    let sent = play(bar(), &[(230.0, 12.0, down), (230.0, 12.0, up)]);
    assert!(matches!(sent[..], [Message::Settle(_)]) && volumes(&sent) == [100], "{sent:?}");
}

/// Muita gente assistindo, na menor janela, não empurra o nome da transmissão para fora.
#[test]
fn who_watches_leaves_room_for_the_name() {
    let t = Language::PortugueseBrazil.texts();
    let some = room(9);
    let mut shown = tiles();
    shown[0].watchers = (1..9).map(|id| Some(PeerId(id))).chain([None]).collect();
    let quality = "1440p · 60 FPS";
    for size in [USUAL, SMALLEST] {
        let view = CallView { tiles: &shown, sharing: Some(Some(false)), ..call(t, &some, &[]) };
        let mut screen = simulate(view.view(), size);
        let title = screen.find((t.share.their_screen)("Leo").as_str()).unwrap();
        let seen = title.visible_bounds().unwrap();
        assert!(seen.width >= title.bounds().width - 0.5, "{size:?}: {seen:?}");
        let more = if size == USUAL { "+5" } else { "+7" };
        assert!(screen.find(more).is_ok(), "{size:?}");
        assert!(screen.find(quality).is_ok(), "a dos outros continua");
    }
}

/// Clicar em alguém da chamada, ou no nome em cima das opções, abre o perfil.
#[test]
fn a_click_on_someone_opens_the_profile() {
    let t = Language::PortugueseBrazil.texts();
    let snapshot = room(2);
    let tiles = &everyone_and(&tiles()[..1]);
    let who =
        |sent: &[Message]| matches!(sent, [Message::Stage(StageMessage::Who(Some(PeerId(0))))]);
    let sent = click(call(t, &snapshot, &[]).view(), USUAL, "Leo");
    assert!(who(&sent), "{sent:?}");
    // Ao lado de uma transmissão também.
    let sent = click(CallView { tiles, ..call(t, &snapshot, &[]) }.view(), USUAL, "Leo");
    assert!(who(&sent), "{sent:?}");
    let mut snapshot = room(2);
    snapshot.people[0].identity = Some(PublicKey([8; 32]));
    let menu = Some(Menu { target: Target::Person(PeerId(0)), at: Some((600.0, 300.0).into()) });
    let view = || CallView { menu: menu.map(|it| (it, false)), ..call(t, &snapshot, &[]) }.view();
    let mut sent = keyboard::sent_by(view(), USUAL);
    let mut chosen = sent.drain(..).filter_map(|it| match it {
        Message::Chosen(message) => Some(*message),
        _ => None,
    });
    assert!(chosen.any(|it| matches!(it, Message::Profile(ProfileMessage::Open(_)))));
    let sent = click(view(), USUAL, t.room.silence);
    let [Message::Chosen(message)] = &sent[..] else { panic!("{sent:?}") };
    assert!(matches!(**message, Message::Silence(PeerId(0), true)));
}

/// Quem entra em um servidor vê um campo só. O código de dono aparece para quem hospeda.
#[test]
fn joining_a_server_asks_for_one_thing() {
    for language in Language::ALL {
        let t = language.texts();
        let servers = Vec::new();
        let mut hubs = Hubs::default();
        let view = |hubs: &Hubs, label: &str| {
            let dialog = hub_view(t, &servers, hubs).dialog(HubDialog::Enter, None);
            simulate(dialog, SMALLEST).find(label).is_ok()
        };
        assert!(view(&hubs, t.hub.i_host) && !view(&hubs, t.hub.code));
        hubs.asks_code = true;
        assert!(view(&hubs, t.hub.code));
    }
}

/// Como `photos`, com um canal na mão.
#[test]
#[ignore = "grava imagens em target/telas"]
fn photo_of_a_channel_in_hand() {
    use iced::mouse::{Button, Event::*};
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    hubs.lives[0].state.approval = Some(true);
    hubs.arranging = Some(0);
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    for (name, from, down) in [("canal-na-mao", "# geral", 62.0), ("voz-na-mao", "voz", 120.0)] {
        let mut screen = simulate(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), USUAL);
        let mut at = screen.find(from).unwrap().visible_bounds().unwrap().center();
        screen.point_at(at);
        let _ = screen.simulate([iced::Event::Mouse(ButtonPressed(Button::Left))]);
        at.y += down;
        screen.point_at(at);
        let _ = screen.simulate([iced::Event::Mouse(CursorMoved { position: at })]);
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    }
}

/// A chave de aprovar sozinho só aparece para a administração.
#[test]
fn only_who_runs_the_server_opens_the_door() {
    let t = Language::PortugueseBrazil.texts();
    for (role, shows) in [(nekoyobu_hub::Role::Owner, true), (nekoyobu_hub::Role::Member, false)] {
        let (servers, mut hubs) = hub(role);
        hubs.lives[0].state.approval = Some(true);
        opened(&mut hubs, &servers, crate::app::Section::Entry);
        let view = || hub_view(t, &servers, &hubs).view(HubPage::Manage(0));
        let size = Size::new(1280.0, 1400.0);
        assert_eq!(simulate(view(), size).find(t.hub.open_door).is_ok(), shows);
        if shows {
            let sent = keyboard::sent_by(view(), size);
            let is_it = |it: &Message| matches!(it, Message::Hub(HubMessage::Approval(false)));
            assert!(sent.iter().any(is_it), "{sent:?}");
        }
    }
}

/// Na tela inicial, canal vazio não aparece, e a pessoa pode ver só os amigos.
#[test]
fn voices_show_only_who_the_person_wants() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    let has = |hubs: &Hubs, only_friends, me, name: &str| {
        let view = Home { servers: &servers, hubs, only_friends, me, ..home(t) }.list();
        simulate(view, USUAL).find(name).is_ok()
    };
    let (ana, me) = (Some(PublicKey([9; 32])), Some(PublicKey([1; 32])));
    assert!(has(&hubs, false, me, "Leo") && has(&hubs, true, me, "Leo"), "é amigo");
    assert!(!has(&hubs, false, me, "jogos"), "vazio");
    // Com um amigo no canal, quem está com ele também aparece.
    let state = &mut hubs.lives[0].state;
    state.members[2].online = true;
    state.members[2].key.0[31] = 77;
    let bia = state.members[2].key;
    state.voices[0].people.push(bia);
    assert!(has(&hubs, true, ana, "Leo") && has(&hubs, true, ana, "Bia Fernandes"));
    // Uma lista em que ninguém é amigo.
    for member in &mut hubs.lives[0].state.members {
        member.key.0[31] = 77;
    }
    for voice in &mut hubs.lives[0].state.voices {
        voice.people.iter_mut().for_each(|key| key.0[31] = 77);
    }
    assert!(has(&hubs, false, ana, "Leo") && has(&hubs, false, ana, "voz"));
    assert!(!has(&hubs, true, ana, "Leo") && !has(&hubs, true, ana, "voz"));
}

/// Clicar em um amigo abre a conversa no meio da tela. O ícone ao lado, que a abre no lugar da lista,
/// só existe fora da tela inicial. Com o teclado também.
#[test]
fn friends_open_a_talk_in_the_middle_or_beside() {
    let t = Language::PortugueseBrazil.texts();
    let circle = circle();
    let leo = PublicKey([1; 32]);
    let view = || Home { friends: friends(t, &circle), ..home(t) }.view();
    let sent = keyboard::sent_by(view(), USUAL);
    let opens =
        |it: &Message| matches!(it, Message::Friends(FriendsMessage::Expand(key)) if *key == leo);
    let talks =
        |it: &Message| matches!(it, Message::Friends(FriendsMessage::Open(key)) if *key == leo);
    assert!(sent.iter().any(opens) && !sent.iter().any(talks), "{sent:?}");
    let sent = keyboard::sent_by(friends(t, &circle).view(), Size::new(300.0, 800.0));
    assert!(sent.iter().any(opens) && sent.iter().any(talks), "{sent:?}");
    let sent = click(view(), USUAL, "Leo");
    assert!(matches!(&sent[..], [one] if opens(one)), "{sent:?}");
}

/// A busca ignora acentos e abre o que estava recolhido. Sem ela, tudo volta a ser como era.
#[test]
fn friends_channels_and_members_can_be_found() {
    let t = Language::PortugueseBrazil.texts();
    let mut circle = circle();
    let has = |circle: &Circle, name: &str| {
        let list = friends(t, circle).view();
        simulate(list, Size::new(300.0, 1400.0)).find(name).is_ok()
    };
    circle.shut.insert(crate::friends::Part::Offline);
    assert!(has(&circle, "Leo") && !has(&circle, "Garçom Anônimo"));
    circle.seek = "anoni".into();
    assert!(has(&circle, "Garçom Anônimo") && !has(&circle, "Leo"));
    circle.seek = "ninguém assim".into();
    assert!(has(&circle, t.friends.nobody));

    let (mut servers, mut hubs) = hub(nekoyobu_hub::Role::Member);
    hubs.page = Some(HubPage::Talk(0));
    let open = |servers: &[SavedServer], hubs: &Hubs, name: &str| {
        let page = hub_view(t, servers, hubs).view(HubPage::Talk(0));
        simulate(page, USUAL).find(name).is_ok()
    };
    assert!(open(&servers, &hubs, "# geral") && open(&servers, &hubs, "# memes"));
    servers[0].folded = vec![SavedServer::TEXTS];
    let has = |hubs: &Hubs, name: &str| open(&servers, hubs, name);
    assert!(!has(&hubs, "# memes"), "recolhido, sem nada por ler");
    hubs.seek_room = Some("MÊM".into());
    assert!(has(&hubs, "# memes") && !has(&hubs, "# geral"));
    let staff = format!("{} · 2", t.hub.staff.to_uppercase());
    assert!(has(&hubs, &staff));
    hubs.seek_member = Some("bia".into());
    assert!(!has(&hubs, &staff));
    (hubs.seek_member, hubs.hides_members) = (None, true);
    assert!(!has(&hubs, &staff));
}

/// No servidor, o nome mostra o cartão: na conversa, entre os membros e no canal de voz.
#[test]
fn names_in_a_server_show_the_card() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, hubs) = hub(nekoyobu_hub::Role::Member);
    let mut screen = simulate(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), USUAL);
    screen.click("Bia Fernandes").unwrap();
    let sent: Vec<_> = screen.into_messages().collect();
    let bia = PublicKey([3; 32]);
    assert!(
        matches!(sent[..], [Message::Peek(Some(it))] if it.is_kept && it.whom == Whom::Key(bia)),
        "{sent:?}"
    );
}

/// Do perfil dá para escrever a qualquer pessoa, menos a quem bloqueei.
/// Alguém que não conheço.
fn stranger(t: &'static Texts, is_bot: bool) -> Profile<'static> {
    Profile {
        t,
        key: PublicKey([2; 32]),
        name: "Bia".into(),
        index: 2,
        photo: None,
        banner: None,
        effect: None,
        is_me: false,
        is_bot,
        is_radio: false,
        is_live: false,
        glimpse: None,
        screen: None,
        mood: None,
        on_phone: false,
        phrase: None,
        playing: None,
        listening: None,
        places: Vec::new(),
        medals: Vec::new(),
        bond: None,
        has_friends: true,
        is_blocked: false,
        copied: None,
        is_still: false,
    }
}

/// No perfil ficam só os desenhos, juntos. Com o mouse em um, aparece a prévia dele, com o nome.
#[test]
fn medals_are_small_marks_with_a_preview() {
    let award = |kind, number| nekoyobu_network::Award { kind, number };
    let all = [award(0, 0), award(1, 7), award(5, 0)];
    for language in Language::ALL {
        let t = language.texts();
        let told = (t.medals.numbered)(t.medals.first, "7");
        for has in [Profile::view, |it: Profile<'static>| it.small(None)] {
            let card = has(Profile { medals: all.to_vec(), ..stranger(t, false) });
            let mut screen = simulate(card, USUAL);
            assert!(screen.find(told.as_str()).is_err() && screen.find(t.medals.creator).is_err());
        }
        let seen = |x: Option<f32>| {
            let tray = super::medal::tray(t, &all).unwrap();
            let view =
                iced::widget::container(tray).padding(iced::Padding::ZERO.top(110).left(130));
            let mut screen = simulate(view.into(), Size::new(320.0, 180.0));
            if let Some(x) = x {
                let position = iced::Point::new(x, 124.0);
                screen.point_at(position);
                let moved = iced::mouse::Event::CursorMoved { position };
                let _ = screen.simulate([iced::Event::Mouse(moved)]);
            }
            shot(&mut screen)
        };
        // Um depois do outro, cada um com a sua.
        let (none, first, second) = (seen(None), seen(Some(147.0)), seen(Some(173.0)));
        assert!(none != first && first != second && none != second);
        assert!(none == seen(Some(300.0)), "sem nada embaixo do mouse, nada aparece");
    }
    assert!(super::medal::tray(Language::English.texts(), &[award(250, 0)]).is_none());
    // Dentro do cartão, a prévia também passa por cima dele.
    let t = Language::PortugueseBrazil.texts();
    let card = |x: f32| {
        let me = Profile { medals: all.to_vec(), ..stranger(t, false) };
        let mut screen = simulate(me.small(None), Size::new(400.0, 320.0));
        let seen = |screen: &mut Simulator<'_, Message>, y: f32| {
            let position = iced::Point::new(x, y);
            screen.point_at(position);
            let moved = iced::mouse::Event::CursorMoved { position };
            let _ = screen.simulate([iced::Event::Mouse(moved)]);
            shot(screen)
        };
        let none = seen(&mut screen, 318.0);
        (0..30).any(|step| seen(&mut screen, 90.0 + 6.0 * step as f32) != none)
    };
    assert!(card(30.0), "a prévia não apareceu no cartão");
}

/// Como `photos`, com o mouse em uma insígnia do meu cartão.
#[test]
#[ignore = "grava imagens em target/telas"]
fn photo_of_my_medals() {
    use super::profile::Mine;
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    let t = Language::PortugueseBrazil.texts();
    let award = |kind, number| nekoyobu_network::Award { kind, number };
    for (name, tone, kinds) in [
        ("insignias", Tone::Oled, 3),
        ("insignias-claro", Tone::Light, 3),
        ("insignias-todas", Tone::Dark, 11),
    ] {
        let all = [0, 1, 5, 9, 10, 2, 3, 4, 8, 6, 7].map(|kind| award(kind, 1));
        let me = Profile {
            is_me: true,
            mood: Some(Mood::Online),
            medals: all[..kinds].to_vec(),
            ..stranger(t, false)
        };
        let card = me.small(Some(Mine { chosen: Mood::Online, is_open: false, at: None }));
        let mut screen =
            simulate(iced::widget::container(card).padding(40).into(), Size::new(400.0, 320.0));
        let none = shot(&mut screen);
        let is_shown = |y: &u16| {
            let position = iced::Point::new(96.0, f32::from(*y));
            screen.point_at(position);
            let moved = iced::mouse::Event::CursorMoved { position };
            let _ = screen.simulate([iced::Event::Mouse(moved)]);
            none != shot(&mut screen)
        };
        let bottom = (0..320_u16).rev().step_by(8).find(is_shown);
        assert!(bottom.is_some());
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let picture = screen.snapshot(&theme::new(tone)).unwrap();
        assert!(picture.matches_image(folder.join(name)).unwrap());
    }
}

/// No meu cartão, o status se abre por cima e leva a outro, ou a por quanto tempo. Mesmo sem nada embaixo.
#[test]
fn my_status_opens_over_the_card() {
    use super::profile::Mine;
    for language in Language::ALL {
        let t = language.texts();
        let card = |is_open| {
            let me = Profile { is_me: true, mood: Some(Mood::Busy), ..stranger(t, false) };
            me.small(Some(Mine { chosen: Mood::Busy, is_open, at: None }))
        };
        let name = |mood| crate::app::mood_name(t, mood);
        let sent = click(card(false), USUAL, name(Mood::Busy));
        assert!(matches!(sent[..], [Message::ShowMoods(true)]), "{sent:?}");
        assert!(simulate(card(false), USUAL).find(name(Mood::Away)).is_err());
        let sent = click(card(true), USUAL, name(Mood::Away));
        assert!(matches!(sent[..], [Message::Mood(Mood::Away)]), "{sent:?}");
        let sent = click(card(true), USUAL, t.moods.how_long);
        assert!(matches!(sent[..], [Message::Menu(Some(_))]), "{sent:?}");
        // Aberto ou não, o cartão é do mesmo tamanho: a linha de baixo dele não sai do lugar.
        let lower = |is_open| {
            let foot = iced::widget::column![card(is_open), iced::widget::text("pé")];
            let mut screen = simulate(foot.into(), USUAL);
            screen.find("pé").unwrap().visible_bounds().unwrap().y
        };
        assert!((lower(true) - lower(false)).abs() < 0.1);
        // Um clique fora só fecha as opções.
        let mut screen = simulate(card(true), USUAL);
        screen.point_at(iced::Point::new(900.0, 600.0));
        let _ = screen.simulate(iced_test::simulator::click());
        let sent: Vec<_> = screen.into_messages().collect();
        assert!(matches!(sent[..], [Message::ShowMoods(false)]), "{sent:?}");
    }
}

/// Na coluna, larga ou só de ícones, um clique abre o servidor, e segurar e arrastar muda o lugar dele.
#[test]
fn servers_are_moved_with_the_mouse() {
    use iced::mouse::{Button, Event::*};
    let t = Language::PortugueseBrazil.texts();
    let (mut servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
    servers.push(SavedServer { name: "Zona Leste".into(), ..servers[1].clone() });
    hubs.lives.push(HubLive::default());
    let event = |event| [iced::Event::Mouse(event)];
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    for (size, first, last) in [(USUAL, "Toca dos gatos", "Zona Leste"), (SMALLEST, "TG", "ZL")] {
        // Solto aqui, contado a partir do último servidor.
        let drag = |to: Option<f32>| {
            let home = Home { servers: &servers, hubs: &hubs, ..home(t) };
            let mut screen = simulate(home.view(), size);
            let from = screen.find(first).unwrap().visible_bounds().unwrap().center();
            let end = screen.find(last).unwrap().visible_bounds().unwrap().center();
            screen.point_at(from);
            let _ = screen.simulate(event(ButtonPressed(Button::Left)));
            if let Some(to) = to {
                for at in [(from.y + end.y) / 2.0, end.y + to] {
                    let position = iced::Point::new(from.x + 3.0, at);
                    screen.point_at(position);
                    let _ = screen.simulate(event(CursorMoved { position }));
                }
                if std::env::var_os("FOTOS").is_some() {
                    let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
                    let name = format!("mover-{}-{to}", size.width);
                    assert!(shot.matches_image(folder.join(name)).unwrap());
                }
            }
            let _ = screen.simulate(event(ButtonReleased(Button::Left)));
            screen.into_messages().collect::<Vec<_>>()
        };
        let sent = drag(None);
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Go(Some(_)))]), "{sent:?}");
        let sent = drag(Some(20.0));
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Shuffle(0, None))]), "{sent:?}");
        let sent = drag(Some(-20.0));
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Shuffle(0, Some(2)))]), "{sent:?}");
        // Devolvido ao lugar de onde saiu, nada muda, e também não abre.
        assert!(drag(Some(-400.0)).is_empty());
    }
}

/// Em Meu perfil, cada insígnia minha se esconde ou volta com um clique. Sem nenhuma, a parte não existe.
#[test]
fn my_medals_are_chosen_in_my_profile() {
    use crate::app::MedalMessage;
    let sounds = Sounds::default();
    let mint = nekoyobu_network::Mint::random().unwrap();
    let me = nekoyobu_network::Identity::from_seed(&[7; 32]).unwrap();
    let mut mine = crate::portraits::Portraits::default();
    mine.medals = nekoyobu_network::Medals::trusting(&mint);
    let t = Language::PortugueseBrazil.texts();
    let page = |portraits: &'static crate::portraits::Portraits| Preferences {
        home: Home { me: Some(me.key()), ..home(t) },
        portraits,
        ..preferences(t, Tab::Profile, &sounds, &[])
    };
    let none = Box::leak(Box::new(crate::portraits::Portraits::default()));
    assert!(simulate(page(none).view(), USUAL).find(t.medals.mine).is_err());
    let id = code(me.key());
    assert!(mine.medals.give(&mint, &id, (1, 1..=50), 1).is_some());
    let first = (t.medals.numbered)(t.medals.first, "1");
    let click_first = |portraits| {
        let sent = click(page(portraits).view(), WIDE, first.as_str());
        let [Message::Medal(MedalMessage::Show(1, on))] = sent[..] else { panic!("{sent:?}") };
        on
    };
    let mut hidden = crate::portraits::Portraits::default();
    hidden.medals = mine.medals.clone();
    assert!(me.hide_medals(&mut hidden.medals, vec![1], 2));
    assert!(!click_first(Box::leak(Box::new(mine))) && click_first(Box::leak(Box::new(hidden))));
}

/// O que toca aparece com o artista na coluna, e some com a música.
#[test]
fn the_song_is_told_beside_the_servers() {
    let t = Language::PortugueseBrazil.texts();
    let song = tune();
    let told = format!("{} - {}", song.artist, song.title);
    let mut screen = simulate(Home { tune: Some((&song, false)), ..home(t) }.view(), USUAL);
    assert!(screen.find(told.as_str()).is_ok());
    assert!(simulate(home(t).view(), USUAL).find(told.as_str()).is_err());
}

/// Os botões do cartão mandam no tocador. Na rádio dos outros, só dá para pedir a próxima.
#[test]
fn the_song_card_has_its_buttons() {
    use nekoyobu_window::music::Press;
    let t = Language::PortugueseBrazil.texts();
    let song = tune();
    // Os três ficam na ponta direita da linha.
    let pressed = |home: Home<'_>, words: &str| {
        let mut all = Vec::new();
        for step in 0..3 {
            let mut screen = simulate(home.view(), USUAL);
            let line = screen.find(words).unwrap().bounds().center_y();
            let right = 16.0 + super::shell::side(USUAL.width) - 9.0;
            let at = iced::Point::new(right - 26.0 * (2.5 - step as f32), line);
            screen.point_at(at);
            let _ = screen.simulate(iced_test::simulator::click());
            all.extend(screen.into_messages());
        }
        all
    };
    let told = format!("{} - {}", song.artist, song.title);
    let all = pressed(Home { tune: Some((&song, true)), ..home(t) }, &told);
    let wanted = [Press::Back, Press::Toggle, Press::Next];
    assert!(
        all.len() == 3
            && all
                .iter()
                .zip(wanted)
                .all(|(it, wanted)| matches!(it, Message::Press(it) if *it == wanted)),
        "{all:?}"
    );
    let card =
        |skips| crate::app::RadioCard { title: "Samba · Ana", face: None, is_muted: false, skips };
    let all = pressed(Home { radio: Some(card(true)), ..home(t) }, "Ana - Samba");
    let does = |it: &Message, wanted: &MoreMessage| {
        matches!(it, Message::Hub(HubMessage::More(it))
            if std::mem::discriminant(it) == std::mem::discriminant(wanted))
    };
    let wanted = [MoreMessage::MuteMusic, MoreMessage::SkipMusic];
    assert!(all.len() == 2 && all.iter().zip(&wanted).all(|(it, wanted)| does(it, wanted)));
    let all = pressed(Home { radio: Some(card(false)), ..home(t) }, "Ana - Samba");
    assert!(all.len() == 1 && does(&all[0], &MoreMessage::MuteMusic), "{all:?}");
}

/// Cada estado das atualizações tem um botão só, no mesmo lugar.
#[test]
fn the_update_button_never_moves() {
    let sounds = Sounds::default();
    for size in [SMALLEST, USUAL, WIDE] {
        let t = Language::PortugueseBrazil.texts();
        let place = |update: Status, label: &str| {
            let page =
                Preferences { update: &update, ..preferences(t, Tab::Updates, &sounds, &[]) };
            let mut screen = simulate(page.view(), size);
            let at = screen.find(label).unwrap().visible_bounds().unwrap();
            // O nome fica no meio do botão, com um ícone ou sem ele.
            at.center_y()
        };
        let usual = place(Status::Latest, t.update.check);
        for (update, label) in [
            (Status::Checking, t.update.checking),
            (Status::Downloading("9.9.9".into(), 50), t.update.getting),
            (Status::Ready("9.9.9".into()), t.update.install),
            (Status::Failed, t.update.check),
        ] {
            let at = place(update.clone(), label);
            assert!((at - usual).abs() < 1.5, "{update:?} {size:?}: {at} em vez de {usual}");
        }
    }
}

/// Na página delas, escolhe-se a insígnia e a pessoa, pelo nome ou por um ID que nunca se viu. E ela só
/// aparece para quem tem a chave.
#[test]
fn medals_are_given_by_id() {
    use super::preferences::{Holders, Seeking};
    use crate::app::MedalMessage;
    let sounds = Sounds::default();
    for (language, size) in Language::ALL.into_iter().zip([USUAL, SMALLEST].into_iter().cycle()) {
        let t = language.texts();
        let seek =
            |holder: &str, badge| Seeking { holder: holder.into(), badge, ..Seeking::default() };
        let page = |seeking| Preferences {
            holders: Some(Holders { people: &[], decorated: &[], is_auto: true }),
            seeking,
            ..preferences(t, Tab::Medals, &sounds, &[])
        };
        let stranger = seek(" 7k2m pq9d-w4xh", 3);
        // Na janela menor, a lista fica mais para baixo, e a página rola até ela.
        let tall = Size::new(size.width, 800.0);
        let sent = click(page(&stranger).view(), tall, t.medals.give);
        assert!(
            matches!(&sent[..], [Message::Medal(MedalMessage::Give(id, 3))] if id == "7K2M-PQ9D-W4XH"),
            "{sent:?}"
        );
        // Quem já a tem, a primeira das provas, só pode perdê-la.
        let owner = seek(&code(PublicKey([1; 32])), 1);
        let sent = click(page(&owner).view(), tall, t.medals.take);
        assert!(matches!(sent[..], [Message::Medal(MedalMessage::Take(_, it))] if it.kind == 1));
        assert!(simulate(page(&owner).view(), tall).find(t.medals.give).is_err());
        let nobody = seek("zzz", 1);
        assert!(simulate(page(&nobody).view(), tall).find(t.prefs.find_none).is_ok());
        let sent = click(page(&nobody).view(), size, t.medals.beta_tester);
        assert!(matches!(sent[..], [Message::Medal(MedalMessage::Choose(2))]), "{sent:?}");
        let common = preferences(t, Tab::About, &sounds, &[]).view();
        assert!(simulate(common, USUAL).find(t.medals.title).is_err());
    }
}

#[test]
fn anyone_can_be_written_to_from_the_profile() {
    for language in Language::ALL {
        let t = language.texts();
        let profile = |bond, is_blocked| Profile { bond, is_blocked, ..stranger(t, false) };
        for bond in [None, Some(Bond::Friends), Some(Bond::Asked), Some(Bond::Wants)] {
            let sent = click(profile(bond, false).view(), USUAL, t.hub.open_chat);
            assert!(matches!(sent[..], [Message::Profile(ProfileMessage::Talk)]), "{sent:?}");
        }
        let mut screen = simulate(profile(None, true).view(), USUAL);
        assert!(screen.find(t.hub.open_chat).is_err());
    }
}

/// No cartão aberto com um clique, o botão leva ao perfil inteiro, e a foto não o repete. O que só
/// apareceu com o mouse não tem botões.
#[test]
fn the_card_leads_to_the_whole_profile() {
    use iced::mouse::{Button, Event};
    for language in Language::ALL {
        let t = language.texts();
        let key = stranger(t, false).key;
        let press = |is_kept: bool, x: f32, y: f32| {
            let profile = stranger(t, false);
            let card = if is_kept { profile.kept() } else { profile.small(None) };
            let mut screen = simulate(card, USUAL);
            screen.point_at(iced::Point::new(x, y));
            let _ = screen.simulate([
                iced::Event::Mouse(Event::ButtonPressed(Button::Left)),
                iced::Event::Mouse(Event::ButtonReleased(Button::Left)),
            ]);
            screen.into_messages().collect::<Vec<_>>()
        };
        let opens = |sent: &[Message]| matches!(sent, [Message::Profile(ProfileMessage::Open(it))] if *it == key);
        assert!(opens(&press(true, 266.0, 76.0)), "o botão");
        assert!(press(true, 50.0, 60.0).is_empty(), "a foto não repete o botão");
        assert!(press(false, 266.0, 76.0).is_empty());
        let card = || stranger(t, false).kept();
        let sent = click(card(), USUAL, t.hub.open_chat);
        assert!(matches!(sent[..], [Message::Profile(ProfileMessage::Talk)]), "{sent:?}");
        let sent = click(card(), USUAL, t.friends.add_short);
        assert!(
            matches!(sent[..], [Message::Friends(FriendsMessage::AddKey(it))] if it == key),
            "{sent:?}"
        );
        let asked = Profile { bond: Some(Bond::Asked), ..stranger(t, false) };
        assert!(click(asked.kept(), USUAL, t.friends.asked_short).is_empty(), "não repete");
    }
}

/// O quadro toma os cliques: dentro dele nada fecha, e fora dele, só ele.
#[test]
fn a_dialog_closes_only_from_outside() {
    use iced::mouse::{Button, Event};
    let press = |at: (f32, f32)| {
        let card = super::widgets::card(iced::widget::text("oi")).width(300);
        let dialog = super::dialog::over(None, card, Some(Message::Never));
        let mut screen = simulate(iced::widget::stack![home_now(), dialog].into(), USUAL);
        screen.point_at(iced::Point::new(at.0, at.1));
        let _ = screen.simulate([
            iced::Event::Mouse(Event::ButtonPressed(Button::Left)),
            iced::Event::Mouse(Event::ButtonReleased(Button::Left)),
        ]);
        screen.into_messages().collect::<Vec<_>>()
    };
    assert!(press((640.0, 400.0)).is_empty());
    // Por cima do botão de criar uma sala, que fica atrás.
    assert!(matches!(press((841.0, 141.0))[..], [Message::Never]));
}

/// Com animação, quem fecha vê o quadro sumir, e só então o programa fica sabendo.
#[test]
#[ignore = "liga a animação no programa inteiro: rodar sozinho"]
fn a_dialog_goes_away_before_it_closes() {
    use iced::keyboard::{self, Key, key};
    use iced::mouse::{Button, Event};
    super::motion::enable(true);
    let t = Language::PortugueseBrazil.texts();
    let press = |button| iced::Event::Mouse(Event::ButtonPressed(button));
    let release = |button| iced::Event::Mouse(Event::ButtonReleased(button));
    let escape = iced::Event::Keyboard(keyboard::Event::KeyPressed {
        key: Key::Named(key::Named::Escape),
        modified_key: Key::Named(key::Named::Escape),
        physical_key: key::Physical::Code(key::Code::Escape),
        location: keyboard::Location::Standard,
        modifiers: keyboard::Modifiers::default(),
        text: None,
        repeat: false,
    });
    let inside = iced::Point::new(620.0, 400.0);
    for (at, events) in [
        (iced::Point::new(5.0, 5.0), vec![press(Button::Left), release(Button::Left)]),
        (inside, vec![escape]),
        (inside, vec![press(Button::Left), release(Button::Left)]),
    ] {
        let cancel = super::widgets::action(t.actions.cancel, Kind::Secondary, 400.0).height(200);
        let dialog =
            super::dialog::over(None, cancel.on_press(Message::Never), Some(Message::Never));
        let mut screen = simulate(dialog, USUAL);
        let draw = |screen: &mut iced_test::Simulator<'_, Message>| {
            let now = iced::window::Event::RedrawRequested(std::time::Instant::now());
            let _ = screen.simulate([iced::Event::Window(now)]);
        };
        std::thread::sleep(std::time::Duration::from_millis(220));
        draw(&mut screen);
        screen.point_at(at);
        let _ = screen.simulate(events);
        let start = std::time::Instant::now();
        // Um segundo clique, enquanto some, não vale nada.
        let _ = screen.simulate([press(Button::Left), release(Button::Left)]);
        while start.elapsed() < std::time::Duration::from_millis(260) {
            draw(&mut screen);
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        let sent: Vec<_> = screen.into_messages().collect();
        assert!(matches!(sent[..], [Message::Never]), "{sent:?}");
    }
    super::motion::enable(false);
}

fn home_now() -> Element<'static, Message> {
    home(Language::PortugueseBrazil.texts()).view()
}

/// Dois amigos com quem se falou, um deles com uma mensagem por ler.
fn talked() -> Circle {
    let mut all = circle();
    let words = [(1, "Bora jogar hoje?", 1), (2, "Vi o seu perfil novo, ficou ótimo", 0)];
    for (key, text, unread) in words {
        let live = all.lives.entry(PublicKey([key; 32])).or_default();
        live.talk.chat.lines.push(Line {
            author: Author::Peer(PeerId(1)),
            name: "Leo".into(),
            private: false,
            text: text.into(),
            time: None,
            since: Some(1_790_000_000 - u64::from(key) * 60),
            at: std::time::Instant::now(),
            files: Vec::new(),
            number: 1,
            preview: None,
            waits_for: None,
            letter: None,
            seems_late: None,
            calls_all: false,
        });
        live.talk.chat.unread = unread;
    }
    all
}

/// Só as conversas particulares, e a última mensagem de cada uma. Desfocadas, dá para abrir igual.
#[test]
fn recent_chats_are_only_the_private_ones() {
    let all = talked();
    for language in Language::ALL {
        let t = language.texts();
        let (servers, hubs) = hub(nekoyobu_hub::Role::Member);
        let now = 1_790_000_400;
        let view = |blurs| {
            let friends = friends(t, &all);
            Home { servers: &servers, hubs: &hubs, now, blurs, friends, ..home(t) }.view()
        };
        for words in [t.home.talks, "Leo: Bora jogar hoje?"] {
            assert!(simulate(view(false), USUAL).find(words).is_ok(), "{words}");
        }
        assert!(simulate(view(false), USUAL).find("Toca dos gatos · # geral").is_err());
        for blurs in [false, true] {
            let sent = click(view(blurs), USUAL, "Leo: Bora jogar hoje?");
            let opens = matches!(sent[..], [Message::Friends(FriendsMessage::Expand(_))]);
            assert!(opens, "{sent:?}");
        }
        assert!(simulate(home(t).view(), USUAL).find(t.home.talks).is_err(), "sem nada, some");
    }
}

/// A sala em que já estou não é novidade.
#[test]
fn my_own_room_is_not_news() {
    let t = Language::PortugueseBrazil.texts();
    let rooms = saved_rooms();
    let key = rooms[0].key.clone();
    let open: HashSet<String> = [key.clone()].into();
    let is_news = |here| {
        let view = Home { rooms: &rooms, open: &open, here, ..home(t) }.view();
        simulate(view, USUAL).find(t.home.room_open).is_ok()
    };
    assert!(is_news(None) && !is_news(Some(key.as_str())));
}

/// A chamada em que estou vem primeiro, com quem está nela, e um clique volta a ela.
#[test]
fn my_call_comes_first_among_what_is_happening() {
    let (servers, hubs) = hub(nekoyobu_hub::Role::Member);
    for language in Language::ALL {
        let t = language.texts();
        let view = |place| {
            let mini = Some(Mini { place, ..mini(false) });
            Home { mini, servers: &servers, hubs: &hubs, ..home(t) }.view()
        };
        let sent = click(view(Some((0, 1))), USUAL, t.hub.show_call);
        assert!(matches!(sent[..], [Message::PlaceCall(CallPlace::Large)]), "{sent:?}");
        // Em uma sala, os canais de voz com gente continuam depois dela. No canal em que estou, só
        // a lista da esquerda o mostra de novo.
        let order = |view| {
            let sent = keyboard::sent_by(view, Size::new(USUAL.width, 1400.0));
            let wanted = |it: &&Message| {
                matches!(it, Message::PlaceCall(_) | Message::Hub(HubMessage::JoinVoice(0, 1)))
            };
            let all: Vec<_> = sent.iter().filter(wanted).collect();
            let joins = all.iter().filter(|it| matches!(it, Message::Hub(_))).count();
            (joins, matches!(all.last(), Some(Message::Hub(_))))
        };
        assert_eq!(order(view(None)), (2, true));
        assert_eq!(order(view(Some((0, 1)))).0, 1);
        assert!(simulate(home(t).view(), USUAL).find(t.hub.show_call).is_err());
        assert!(simulate(view(Some((0, 1))), USUAL).find(t.home.quiet).is_err());
    }
}

/// Os fixados no alto, uma pasta aberta, uma fechada e o resto como sempre.
fn sorted_friends<'a>(t: &'static Texts, circle: &'a Circle) -> FriendsView<'a> {
    static SORTED: LazyLock<(Vec<Friend>, Vec<Folder>)> = LazyLock::new(|| {
        let mut all =
            friends(Language::English.texts(), Box::leak(Box::default())).friends.to_vec();
        all[1].pinned = true;
        all[0].folder = "Time do CS".into();
        all[2].folder = "Trabalho".into();
        let folder = |name: &str, folded| Folder { name: name.into(), folded };
        (all, vec![folder("Time do CS", false), folder("Trabalho", true)])
    });
    FriendsView { friends: &SORTED.0, folders: &SORTED.1, ..friends(t, circle) }
}

#[test]
fn friends_are_kept_in_folders_and_pinned_on_top() {
    let all = circle();
    let size = Size::new(300.0, 1200.0);
    for language in Language::ALL {
        let t = language.texts();
        let view = || sorted_friends(t, &all).view();
        let place = |words: &str| {
            let found = simulate(view(), size).find(words);
            found.map(|it| it.visible_bounds().unwrap().y)
        };
        // Um fixado vem antes das pastas, e uma pasta, antes de quem não está em nenhuma.
        let (pinned, folder) =
            (place("Bia Fernandes").unwrap(), place("TIME DO CS · 1/1").unwrap());
        let (inside, loose) =
            (place("Leo").unwrap(), place(&super::widgets::shorten("Um nome comprido demais", 22)));
        assert!(pinned < folder && folder < inside);
        assert!(loose.is_ok_and(|loose| inside < loose));
        assert!(place("Garçom Anônimo").is_err(), "a pasta dele está fechada");
        let sent = click(view(), size, "TRABALHO · 0/1");
        assert!(matches!(sent[..], [Message::Friends(FriendsMessage::Fold(1))]), "{sent:?}");
    }
}

/// A foto de um amigo é a mesma na lista e em Conversas recentes.
#[test]
fn a_friend_shows_the_same_photo_everywhere() {
    let t = Language::PortugueseBrazil.texts();
    let mut all = circle();
    let leo = PublicKey([1; 32]);
    all.lives.get_mut(&leo).unwrap().peer = Some(PeerId(1));
    let mut file = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_pixel(64, 64, image::Rgb([20, 90, 200]));
    picture.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
    let person = nekoyobu_network::Person {
        photo: Some(file.into_inner().into()),
        ..nekoyobu_network::Person::beyond(PeerId(1), leo)
    };
    // Outra pessoa, na chamada, com o mesmo número: a foto dela não é a dele.
    let mut mine = Portraits::default();
    let mut other = std::io::Cursor::new(Vec::new());
    let picture = image::RgbImage::from_pixel(64, 64, image::Rgb([220, 30, 30]));
    picture.write_to(&mut other, image::ImageFormat::Jpeg).unwrap();
    mine.set(Some(PeerId(1)), Some(other.into_inner().into()), None);
    let shown = |mine: &Portraits, live| {
        let view = FriendsView { portraits: mine, ..friends(t, &all) };
        view.photo(Some(leo), live).map(Handle::id)
    };
    assert!(shown(&mine, all.lives.get(&leo)).is_none());
    mine.follow_near(&[(leo, person)]);
    let theirs = mine.of_near(leo).map(Handle::id);
    assert!(theirs.is_some() && theirs != mine.of(Some(PeerId(1))).map(Handle::id));
    assert_eq!(shown(&mine, all.lives.get(&leo)), theirs);
    assert!(shown(&mine, None).is_none());
}

/// Levar o perfil para outro computador, passo a passo, nos três idiomas.
#[test]
fn a_profile_leaves_and_arrives_by_the_buttons() {
    let (devices, sounds) = (choices(), Sounds::default());
    let tall = Size::new(1280.0, 1400.0);
    let saved = Carry::Saved { code: "K7QW-MRT4-XH2P-ZN8C".into(), copied: None, links: false };
    let opening = |code: &str| {
        let file = std::sync::Arc::default();
        Carry::Opening { file, code: code.into(), is_wrong: false }
    };
    for language in Language::ALL {
        let t = language.texts();
        let press = |carrying: &Carry, in_call, label: &str| {
            let page = preferences(t, Tab::Profile, &sounds, &devices);
            click(Preferences { carrying, in_call, ..page }.view(), tall, label)
        };
        let s = &t.settings;
        let sent = press(&Carry::Idle, false, s.carry_out);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Export)]), "{sent:?}");
        let sent = press(&Carry::Idle, false, s.carry_in);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Import)]), "{sent:?}");
        // Em uma chamada, ninguém troca de identidade.
        assert!(press(&Carry::Idle, true, s.carry_in).is_empty());
        assert!(press(&opening(""), false, s.carry_in).is_empty());
        let sent = press(&opening("K7QW"), false, s.carry_in);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Open)]), "{sent:?}");
        let page =
            Preferences { carrying: &saved, ..preferences(t, Tab::Profile, &sounds, &devices) };
        assert!(simulate(page.view(), tall).find("K7QW-MRT4-XH2P-ZN8C").is_ok());
        // Vincular pede um nome antes. Só o principal vincula, copia a conta e desvincula.
        let sent = press(&Carry::Idle, false, t.prefs.link);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Link)]), "{sent:?}");
        assert!(press(&naming(" "), false, s.link_show).is_empty());
        let sent = press(&naming("Notebook"), false, s.link_show);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Show)]), "{sent:?}");
        let sent = press(&naming("Notebook"), false, s.link_file);
        assert!(matches!(sent[..], [Message::Carry(CarryMessage::Make)]), "{sent:?}");
        for is_main in [true, false] {
            let computers = computers(is_main);
            let page = preferences(t, Tab::Profile, &sounds, &devices);
            let page = Preferences { computers: &computers, ..page };
            for label in [s.unlink, t.prefs.link, s.carry_out] {
                assert_eq!(simulate(page.view(), tall).find(label).is_ok(), is_main, "{label}");
            }
            if is_main {
                let sent = click(page.view(), tall, s.unlink);
                let asks = matches!(
                    sent[..],
                    [Message::Recovery(crate::app::RecoveryMessage::Ask(Some(_)))]
                );
                assert!(asks, "{sent:?}");
            }
        }
    }
}

/// Dois computadores na conta, vistos do principal ou do outro.
fn naming(name: &str) -> Carry {
    Carry::Naming { name: name.into(), key: "AAAA".into(), is_wrong: false, is_busy: false }
}

fn computers(is_main: bool) -> crate::app::Computers {
    let one = |key: u8, name: &str, is_here| {
        let (since, name) = (1_790_000_000, name.to_owned());
        let computer = nekoyobu_storage::Computer { key: String::new(), name, since };
        (PublicKey([key; 32]), computer, is_here)
    };
    let all = vec![one(1, "GABRIEL-PC", is_main), one(2, "Notebook da sala", !is_main)];
    crate::app::Computers { all, is_main, from: None, is_locked: is_main, waiting: None }
}

/// O que a rede precisa está à mão nas preferências, na menor janela.
#[test]
fn network_checks_are_reachable() {
    let devices = choices();
    let sounds = Sounds::default();
    for language in Language::ALL {
        let t = language.texts();
        for (firewall, label) in [
            (Firewall::Blocked, t.settings.firewall_open),
            (Firewall::Unasked, t.settings.firewall_allow),
        ] {
            let page = || Preferences {
                devices: Lobby { firewall, ..lobby(t, &devices) },
                ..preferences(t, Tab::Connection, &sounds, &devices)
            };
            let tall = Size::new(SMALLEST.width, 700.0);
            let sent = click(page().view(), tall, t.settings.check);
            assert!(matches!(sent[..], [Message::CheckNat]), "{sent:?}");
            if cfg!(windows) {
                let sent = click(page().view(), tall, label);
                assert!(matches!(sent[..], [Message::AllowFirewall]), "{sent:?}");
            }
        }
    }
}

/// Uma sala com gente chama para entrar, e quem está em uma chama os amigos.
#[test]
fn open_rooms_and_friends_are_one_click_away() {
    let mut saved = saved_rooms();
    saved[1].key = "aberta".into();
    let open = HashSet::from(["aberta".to_owned()]);
    let all = circle();
    for language in Language::ALL {
        let t = language.texts();
        let tall = Size::new(1280.0, 900.0);
        // Com um convite vazio, o outro “Entrar” está apagado.
        let view = Home { invite: "", rooms: &saved[1..2], open: &open, ..home(t) }.view();
        let mut sent = keyboard::sent_by(view, tall);
        sent.retain(|it| matches!(it, Message::Reopen(0)));
        assert_eq!(sent.len(), 2, "na lista, e no que está acontecendo agora");
        let friends = FriendsView { can_invite: true, ..friends(t, &all) };
        let mut keyboard = keyboard::sent_by(Home { friends, ..home(t) }.view(), tall);
        keyboard.retain(|it| matches!(it, Message::Friends(FriendsMessage::Invite(_))));
        // Os dois que estão online, e só eles.
        assert_eq!(keyboard.len(), 2);
        // Quem já está na sala comigo não precisa de convite, nem na lista nem na conversa aberta.
        let leo = PublicKey([1; 32]);
        let here = [Person { identity: Some(leo), ..person(PeerId(9), "Leo") }];
        for is_open in [false, true] {
            let mut all = circle();
            all.open = is_open.then_some(leo);
            let friends = FriendsView { can_invite: true, here: &here, ..self::friends(t, &all) };
            let mut sent = keyboard::sent_by(Home { friends, ..home(t) }.view(), tall);
            sent.retain(
                |it| matches!(it, Message::Friends(FriendsMessage::Invite(key)) if *key == leo),
            );
            assert!(sent.is_empty(), "{sent:?}");
        }
    }
}

/// Os termos e a denúncia se resolvem na menor janela, nos três idiomas.
#[test]
fn safety_dialogs_are_reachable() {
    use super::safety::SafetyMessage as Said;
    let (log, about) = threat();
    let draft = safety::Draft {
        marked: vec![1],
        reason: String::new(),
        has_crew: true,
        log,
        about,
        blocks: true,
    };
    for language in Language::ALL {
        let t = language.texts();
        for size in [SMALLEST, USUAL] {
            let sent = click(safety::terms(t, None), size, t.safety.accept);
            assert!(matches!(sent[..], [Message::Safety(Said::AcceptTerms)]), "{sent:?}");
            let sent = click(safety::terms(t, None), size, t.safety.leave);
            assert!(matches!(sent[..], [Message::Safety(Said::RefuseTerms)]), "{sent:?}");
            // Na janela menor, rola até lá.
            let tall = Size::new(size.width, 900.0);
            let sent = click(safety::report(t, &draft, None), tall, t.safety.report_save);
            assert!(matches!(sent[..], [Message::Safety(Said::Save)]), "{sent:?}");
            let sent = click(safety::report(t, &draft, None), size, t.staff.send);
            assert!(matches!(sent[..], [Message::Safety(Said::Send)]), "{sent:?}");
            let sent = click(safety::report(t, &draft, None), size, t.actions.cancel);
            assert!(matches!(sent[..], [Message::Safety(Said::Cancel)]), "{sent:?}");
        }
    }
}

/// Uma mensagem de Leo com texto e três imagens, e uma minha com quatro, que Bia ainda recebe.
fn groups_chat() -> (Chat, Vec<Transfer>) {
    let (mut chat, _) = files_chat();
    let model = chat.lines[0].clone();
    let mut transfers = Vec::new();
    let mut message = |owner: Option<PeerId>, first: u32, count: u32, words: &str| {
        let mut line = model.clone();
        line.author = owner.map_or(Author::Me(first), Author::Peer);
        words.clone_into(&mut line.text);
        line.files = (first..first + count)
            .map(|number| {
                let id = FileId { owner, number };
                let size = [(480, 270), (300, 400), (400, 300)][number as usize % 3];
                let is_late = owner.is_some() && number == first + 2;
                let shown = Picture::Ready(picture(size), size);
                let picture = Some(if is_late { Picture::Waiting } else { shown });
                for (peer, done) in owner.map_or(vec![(0, 100), (1, 60)], |it| vec![(it.0, 40)]) {
                    let is_kept = done == 100 || (owner.is_some() && !is_late);
                    let state = if is_kept { TransferState::Kept } else { TransferState::Running };
                    let (peer, partial, path) = (PeerId(peer), None, None);
                    transfers.push(Transfer { id, peer, done, state, partial, path });
                }
                FileCard { id, size: 100, picture, ..model.files[0].clone() }
            })
            .collect();
        line
    };
    let lines = vec![
        message(Some(PeerId(0)), 10, 3, "olha os prints de ontem 😂"),
        message(None, 20, 4, ""),
    ];
    chat.lines = lines;
    (chat, transfers)
}

fn sketches(count: usize) -> Vec<Attachment> {
    let sizes = [(480, 270), (300, 900), (640, 640)];
    let one = |size| Attachment {
        path: "imagem.png".into(),
        name: "imagem.png".into(),
        size: 1_200,
        picture: Some(Picture::Ready(picture(size), size)),
    };
    sizes.into_iter().cycle().take(count).map(one).collect()
}

fn pings() -> &'static Pings {
    static PINGS: std::sync::OnceLock<Pings> = std::sync::OnceLock::new();
    PINGS.get_or_init(|| {
        let mut pings = Pings::default();
        let trips = [14, 0, 96, 231, 45, 8, 120, 33, 61, 1];
        let mut room = room(14);
        for (person, trip) in room.people.iter_mut().zip(trips.iter().cycle()) {
            person.round_trip = std::time::Duration::from_millis(*trip);
        }
        pings.follow(&room.people, std::time::Instant::now());
        pings
    })
}

fn doubted() -> &'static HashSet<PeerId> {
    static DOUBTED: std::sync::OnceLock<HashSet<PeerId>> = std::sync::OnceLock::new();
    DOUBTED.get_or_init(|| HashSet::from([PeerId(1)]))
}

fn shortcuts() -> &'static Shortcuts {
    static SHORTCUTS: std::sync::OnceLock<Shortcuts> = std::sync::OnceLock::new();
    SHORTCUTS.get_or_init(|| Shortcuts {
        push_to_talk: true,
        talk: Some("05".into()),
        toggle_mic: Some("ctrl+shift+4D".into()),
        toggle_deafen: None,
        stop_drawing: None,
    })
}

fn audio() -> &'static Audio {
    static AUDIO: std::sync::OnceLock<Audio> = std::sync::OnceLock::new();
    AUDIO.get_or_init(|| {
        let mut audio = Audio::default();
        audio.set_volume_of("Leo", 160);
        audio
    })
}

fn video() -> &'static Video {
    static VIDEO: std::sync::OnceLock<Video> = std::sync::OnceLock::new();
    VIDEO.get_or_init(Video::default)
}

fn preferences<'a>(
    t: &'static Texts,
    tab: Tab,
    sounds: &'a Sounds,
    devices: &'a [DeviceChoice],
) -> Preferences<'a> {
    Preferences {
        home: home(t),
        system_notices: true,
        servers: &[],
        hubs: no_hubs(),
        pin_form: None,
        has_pin: false,
        t,
        tab,
        language: Language::Spanish,
        theme: Some(ThemeChoice::Dark),
        palette: None,
        scheme: None,
        font: "",
        nickname: "Gabriel",
        portraits: portraits(),
        bad_photo: false,
        sounds,
        shortcuts: shortcuts(),
        recording: None,
        robbed: None,
        nat: None,
        carrying: &Carry::Idle,
        vault: crate::app::VaultState::Off,
        devices: lobby(t, devices),
        video: video(),
        show_game: true,
        show_music: true,
        phrase: "",
        computers: Box::leak(Box::default()),
        overlay: None,
        cards: &[],
        tallest: None,
        auto_update: true,
        update: &Status::Latest,
        in_call: false,
        to_tray: Some(true),
        previews: true,
        only_friends: false,
        starts: false,
        code: Some("9BE7-N63F-9MHS"),
        code_copied: None,
        servers_test: None,
        safety: Safety { calls: Some(&[]), blocked: &[], friends: true, approval: true },
        show_level: true,
        holders: None,
        desk: None,
        seeking: Box::leak(Box::default()),
    }
}

/// Listras, para ver se a imagem cabe inteira.
fn picture((width, height): (u32, u32)) -> Handle {
    let pixels = (0..width * height).flat_map(|index| {
        let (x, y) = (index % width, index / width);
        let edge = x < 6 || y < 6 || x + 6 > width || y + 6 > height;
        if edge { [255, 56, 157, 255] } else { [30, (y * 200 / height) as u8 + 30, 140, 255] }
    });
    Handle::from_rgba(width, height, pixels.collect::<Vec<u8>>())
}

fn share_page(kinds: Kinds, selected: Option<SourceId>) -> Page {
    let source = |id, name: &str, size, process| Choosable {
        source: Source {
            id,
            name: name.to_owned(),
            size,
            hertz: 179,
            process,
            is_primary: id == SourceId::Monitor(1),
        },
        picture: (name != "Bloco de notas").then(|| picture((480, 480 * size.1 / size.0))),
    };
    let window = |id: isize, name: &str, size| {
        source(SourceId::Window(id), name, size, u32::try_from(id).ok())
    };
    let mut page = Page::new(SharedSound::Window, None);
    page.update(ShareMessage::Found(Found {
        sources: vec![
            source(SourceId::Monitor(1), "", (2560, 1440), None),
            source(SourceId::Monitor(2), "", (1920, 1080), None),
            window(3, "main.rs · Nekoyobu · Editor de código com nome comprido", (1920, 1040)),
            window(4, "Jogo de plataforma", (2560, 1440)),
            window(5, "Bloco de notas", (600, 900)),
            window(6, "Navegador", (900, 1200)),
        ],
        sound: true,
        programs: vec![(4, "Jogo de plataforma".into()), (6, "Navegador".into())],
        system_picks: false,
    }));
    page.update(ShareMessage::Kinds(kinds));
    if let Some(id) = selected {
        page.update(ShareMessage::Pick(id));
    }
    page
}

/// As mesmas escolhas, com um monitor só.
fn alone_with(page: &Page) -> ShareMessage {
    let mut found = page.found().cloned().unwrap();
    found.sources.retain(|it| it.source.id != SourceId::Monitor(2));
    ShareMessage::Found(found)
}

fn share<'a>(t: &'static Texts, page: &'a Page) -> Share<'a> {
    Share {
        t,
        page,
        video: video(),
        cards: &[],
        tallest: None,
        live: true,
        others: 4,
        glimpse: Some(true),
        frost: None,
    }
}

const STREAM: Stream = Stream { size: (2560, 1440), fps: 60, has_sound: true };

/// As duas primeiras pessoas compartilham, e eu também.
fn screen_volume(owner: Owner) -> Option<u16> {
    (owner == Owner::Peer(PeerId(0))).then_some(80)
}

fn tiles() -> Vec<Tile> {
    let tile = |owner, name: &str, screen| Tile {
        owner,
        name: name.to_owned(),
        stream: STREAM,
        screen,
        picture: (owner == Owner::Me).then(|| picture((480, 270))),
        veil: None,
        viewers: 0,
        watchers: Vec::new(),
        reduced: false,
        volume: screen_volume(owner),
        hushed: false,
        size: 1.0,
    };
    vec![
        tile(Owner::Peer(PeerId(0)), "Leo", Some(Arc::default())),
        tile(Owner::Peer(PeerId(1)), "Bia", None),
        tile(Owner::Me, "", None),
    ]
}

/// O mesmo, como em uma chamada de verdade: cada pessoa também tem o próprio quadro.
fn everyone_and(tiles: &[Tile]) -> Vec<Tile> {
    let who = [(None, "Gabriel"), (Some(0), "Leo"), (Some(1), "Bia"), (Some(2), "Ana Clara")];
    let people = who.into_iter().chain([(Some(3), "Mateus")]).map(|(id, name)| Tile {
        owner: Owner::Person(id.map(PeerId)),
        name: name.into(),
        screen: None,
        picture: None,
        volume: id.map(|_| 100),
        watchers: Vec::new(),
        ..tiles[0].clone()
    });
    people.chain(tiles.iter().cloned()).collect()
}

/// No mosaico, a minha tela só se mostra com o mouse em cima. Ampliada, sempre. O clique segue o mesmo.
#[test]
fn my_own_screen_shows_under_the_mouse() {
    let color = |color: [u8; 4]| Some(Handle::from_rgba(8, 8, color.repeat(64)));
    let (snapshot, mut mine) = (room(4), tiles());
    mine.retain(|tile| tile.owner == Owner::Me);
    (mine[0].picture, mine[0].veil) = (color([255, 0, 0, 255]), color([0, 0, 255, 255]));
    mine[0].viewers = 1;
    let t = Language::PortugueseBrazil.texts();
    let view = |focus| CallView { tiles: &mine, focus, ..call(t, &snapshot, &[]) }.view();
    // Quanto da foto é da cor da de verdade, e quanto da desfocada.
    let seen = |focus, at: iced::Point| {
        let mut screen = simulate(view(focus), USUAL);
        screen.point_at(at);
        let shot = shot(&mut screen);
        let count =
            |on: usize, off: usize| shot.pixels().filter(|it| it[on] > 120 && it[off] < 60).count();
        (count(0, 2) > 20_000, count(2, 0) > 20_000)
    };
    let (over, away) = (iced::Point::new(780.0, 300.0), iced::Point::new(5.0, 300.0));
    assert_eq!((seen(None, away), seen(None, over)), ((false, true), (true, false)));
    assert_eq!(seen(Some(Owner::Me), away), (true, false));
    let sent = click(view(None), USUAL, t.share.my_screen);
    assert!(matches!(sent[..], [Message::Stage(StageMessage::Focus(Some(Owner::Me)))]), "{sent:?}");
}

/// O botão de gerenciar fica no mesmo lugar no servidor, na chamada, a qualquer tempo dela, e na tela dele.
#[test]
fn the_way_in_never_moves() {
    use nekoyobu_hub::Role;
    let (alone, many) = (Snapshot { people: Vec::new(), ..room(1) }, room(4));
    for t in Language::ALL.map(Language::texts) {
        for role in [Role::Owner, Role::Member] {
            let (servers, hubs) = hub(role);
            let label = if role == Role::Owner { t.hub.manage } else { t.hub.about_server };
            let wide = Size::new(1440.0, 900.0);
            let place = |view: Element<'_, Message>| {
                let mut screen = simulate(view, wide);
                screen.find(label).unwrap().visible_bounds().unwrap().position()
            };
            let at = place(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)));
            assert_eq!(at.x, place(hub_view(t, &servers, &hubs).view(HubPage::Manage(0))).x);
            for (snapshot, seconds) in [(&alone, 5), (&many, 5), (&many, 36_000)] {
                let home = Home { servers: &servers, hubs: &hubs, ..home(t) };
                let lasted = std::time::Duration::from_secs(seconds);
                let view = CallView { home, server: Some(0), lasted, ..call(t, snapshot, &[]) };
                assert_eq!(at, place(view.view()), "{seconds} s");
            }
        }
    }
}

/// Com uma tela na chamada, o ping de cada um continua à vista.
#[test]
fn the_ping_stays_beside_a_shared_screen() {
    let (snapshot, tiles) = (room(4), everyone_and(&tiles()));
    let t = Language::PortugueseBrazil.texts();
    let ping = pings().of(PeerId(0)).unwrap();
    let mut screen = simulate(CallView { tiles: &tiles, ..call(t, &snapshot, &[]) }.view(), USUAL);
    assert!(screen.find(format!("{ping} ms").as_str()).is_ok());
}

/// Eventos do mouse no palco, um depois do outro.
fn mouse(tiles: &[Tile], steps: &[(f32, f32, Option<iced::mouse::Event>)]) -> Vec<Message> {
    let snapshot = room(4);
    let t = Language::PortugueseBrazil.texts();
    play(CallView { tiles, ..call(t, &snapshot, &[]) }.view(), steps)
}

fn play(
    view: Element<'_, Message>,
    steps: &[(f32, f32, Option<iced::mouse::Event>)],
) -> Vec<Message> {
    let mut screen = simulate(view, USUAL);
    for (x, y, event) in steps {
        let at = iced::Point::new(*x, *y);
        screen.point_at(at);
        let moved = iced::mouse::Event::CursorMoved { position: at };
        let _ = screen.simulate([iced::Event::Mouse(moved)]);
        let _ = screen.simulate(event.map(iced::Event::Mouse));
    }
    screen.into_messages().collect()
}

/// Na janela de sempre, os botões de entrar aparecem inteiros, com tudo à vista em cima.
#[test]
fn the_buttons_before_joining_are_never_squeezed() {
    let devices = [];
    for language in Language::ALL {
        let t = language.texts();
        for (size, creating) in [(USUAL, true), (USUAL, false), (SMALLEST, true)] {
            let mut screen = simulate(Lobby { creating, ..lobby(t, &devices) }.view(), size);
            let label = screen.find(t.lobby.enter).unwrap().visible_bounds().unwrap();
            // Um clique na altura de um botão inteiro ainda é dele.
            for y in [-16.0, 16.0] {
                let view = Lobby { creating, ..lobby(t, &devices) }.view();
                let at = label.center();
                let (down, up) = (
                    iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left),
                    iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left),
                );
                let mut screen = simulate(view, size);
                screen.point_at(iced::Point::new(at.x, at.y + y));
                let _ = screen.simulate([down, up].map(iced::Event::Mouse));
                let sent: Vec<_> = screen.into_messages().collect();
                assert!(matches!(sent[..], [Message::Enter]), "{size:?} {y}: {sent:?}");
            }
        }
    }
}

/// Só a imagem que está à vista, ou quase, pede para vir.
#[test]
fn pictures_of_a_server_come_as_they_are_seen() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, hubs) = hub_with_pictures();
    let seen = |size| {
        let mut screen = simulate(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), size);
        for _ in 0..3 {
            let now = iced::window::Event::RedrawRequested(std::time::Instant::now());
            let _ = screen.simulate([iced::Event::Window(now)]);
        }
        let ids = screen.into_messages().filter_map(|message| match message {
            Message::Hub(HubMessage::Seen(_, id)) => Some(id),
            _ => None,
        });
        ids.collect::<HashSet<_>>().len()
    };
    assert_eq!(seen(iced::Size::new(1264.0, 1100.0)), 4);
    assert!(seen(SMALLEST) < 4, "as de cima esperam a pessoa chegar nelas");
}

#[test]
fn stage_is_arranged_with_the_mouse() {
    use iced::mouse::{Button, Event::ButtonPressed, Event::ButtonReleased};
    let tiles = tiles();
    let (down, up) = (Some(ButtonPressed(Button::Left)), Some(ButtonReleased(Button::Left)));
    // Leo à esquerda, Bia à direita e a minha embaixo, sem as pessoas.
    let (leo, mine) = ((550.0, 180.0), (780.0, 500.0));
    let sent = mouse(&tiles, &[(leo.0, leo.1, down), (leo.0 + 2.0, leo.1, up)]);
    let first = Owner::Peer(PeerId(0));
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Focus(Some(owner)))] if owner == first),
        "{sent:?}"
    );
    let sent = mouse(&tiles, &[(leo.0, leo.1, down), (650.0, 300.0, None), (mine.0, mine.1, up)]);
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Swap(one, Owner::Me))] if one == first),
        "{sent:?}"
    );
    // Soltar fora de todas não muda nada, e nem conta como clique.
    assert!(mouse(&tiles, &[(leo.0, leo.1, down), (400.0, 600.0, up)]).is_empty());
    // Pelo canto, ela cresce.
    let corner = (775.0, 380.0);
    let sent = mouse(&tiles, &[(corner.0, corner.1, down), (corner.0 + 200.0, corner.1, up)]);
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Size(owner, size))]
            if owner == first && size > 1.3 && size < 1.7),
        "{sent:?}"
    );
    // Sozinha, também muda de tamanho. Aqui, pela borda de baixo.
    let low = (780.0, 649.0);
    let sent = mouse(&tiles[..1], &[(low.0, low.1, down), (low.0, low.1 - 120.0, up)]);
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Size(owner, size))]
            if owner == first && size > 0.4 && size < 0.8),
        "{sent:?}"
    );
    let right = Some(ButtonPressed(Button::Right));
    let sent = mouse(&tiles, &[(leo.0, leo.1, right)]);
    assert!(
        matches!(sent[..], [Message::Menu(Some(Menu { target: Target::Tile(owner), at: Some(_) }))]
            if owner == first),
        "{sent:?}"
    );
    // Clicar em qualquer lugar de uma que não assisto também começa a assistir.
    let sent = mouse(&tiles, &[(900.0, 150.0, down), (900.0, 150.0, up)]);
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Watch(Feed::Screen, PeerId(1), true))]),
        "{sent:?}"
    );
    // “Assistir” não amplia nem arrasta.
    let sent = mouse(&tiles, &[(1003.0, 231.0, down), (1003.0, 231.0, up)]);
    assert!(
        matches!(sent[..], [Message::Stage(StageMessage::Watch(Feed::Screen, PeerId(1), true))]),
        "{sent:?}"
    );
}

/// Um link copia só ele, e a prévia também. O botão no canto dela abre no navegador.
#[test]
fn links_answer_to_the_mouse() {
    use iced::mouse::{Button, Event::ButtonPressed, Event::ButtonReleased, Event::CursorMoved};
    let t = Language::PortugueseBrazil.texts();
    let (chat, snapshot) = (linked_chat(), room(4));
    // O texto procurado diz onde clicar; o clique é de verdade, apertando e soltando.
    let press = |label: Option<&str>, away: (f32, f32)| {
        let view = CallView { side: Some(Side::Chat), chat: &chat, ..call(t, &snapshot, &[]) };
        let mut screen = simulate(view.view(), USUAL);
        let bounds = label.map(|label| screen.find(label).unwrap().visible_bounds().unwrap());
        let from = bounds.map_or(iced::Point::ORIGIN, |bounds| bounds.position());
        let position = iced::Point::new(from.x + away.0, from.y + away.1);
        screen.point_at(position);
        let steps =
            [CursorMoved { position }, ButtonPressed(Button::Left), ButtonReleased(Button::Left)];
        for event in steps {
            let _ = screen.simulate([iced::Event::Mouse(event)]);
        }
        screen.into_messages().collect::<Vec<_>>()
    };
    let gol = "https://youtu.be/abc123";
    let is_link = |sent: &[Message]| matches!(sent, [Message::Chat(ChatMessage::Link(0, link))] if link == gol);
    // No título e na imagem logo acima dele.
    let sent = press(Some("youtu.be"), (10.0, 5.0));
    assert!(is_link(&sent), "{sent:?}");
    let sent = press(Some("youtu.be"), (100.0, -60.0));
    assert!(is_link(&sent), "{sent:?}");
    // No próprio link, dentro do texto. Ao lado dele, copia a mensagem inteira.
    let sent = press(Some("youtu.be"), (120.0, -181.0));
    assert!(is_link(&sent), "{sent:?}");
    let sent = press(Some("youtu.be"), (20.0, -181.0));
    assert!(matches!(sent[..], [Message::Chat(ChatMessage::Copy(0))]), "{sent:?}");
}

/// Arrastar e girar a roda escolhem a parte da foto, e os botões decidem.
#[test]
fn photo_is_cropped_with_the_mouse() {
    use crate::app::PhotoMessage;
    use crate::portraits::Cut;
    use iced::mouse::{Button, Event::ButtonPressed, Event::CursorMoved, Event::WheelScrolled};
    let t = Language::PortugueseBrazil.texts();
    let (draft, cut) = (draft(), Cut { zoom: 200, ..Cut::default() });
    let middle = iced::Point::new(640.0, 340.0);
    let play = |steps: &[(iced::Point, iced::mouse::Event)]| {
        let mut screen = simulate(super::crop::view(t, (&draft, cut), (None, None), None), USUAL);
        for (at, event) in steps {
            screen.point_at(*at);
            let _ = screen.simulate([iced::Event::Mouse(*event)]);
        }
        screen.into_messages().collect::<Vec<_>>()
    };
    let to = iced::Point::new(700.0, 340.0);
    let sent = play(&[(middle, ButtonPressed(Button::Left)), (to, CursorMoved { position: to })]);
    // Para a direita, aparece o que estava à esquerda.
    let [Message::Photo(PhotoMessage::Cut(now))] = sent[..] else { panic!("{sent:?}") };
    assert!(now.x < 0.5 && (now.y - 0.5).abs() < 0.001, "{now:?}");
    let delta = iced::mouse::ScrollDelta::Lines { x: 0.0, y: 1.0 };
    let sent = play(&[(middle, WheelScrolled { delta })]);
    assert!(matches!(sent[..], [Message::Photo(PhotoMessage::Cut(Cut { zoom: 210, .. }))]));
    for size in [USUAL, SMALLEST] {
        let view = || super::crop::view(t, (&draft, cut), (None, None), None);
        let sent = click(view(), size, t.settings.photo_use);
        assert!(matches!(sent[..], [Message::Photo(PhotoMessage::Use)]), "{sent:?}");
        let sent = click(view(), size, t.actions.cancel);
        assert!(matches!(sent[..], [Message::Photo(PhotoMessage::Cancel)]), "{sent:?}");
    }
}

/// Em uma lista rolada, as opções abrem onde a pessoa clicou, e não onde aquilo estaria sem rolar.
#[test]
fn options_open_under_the_mouse_in_a_scrolled_list() {
    use iced::mouse::{Button, Event::ButtonPressed, Event::CursorMoved, Event::WheelScrolled};
    let position = iced::Point::new(60.0, 110.0);
    let opened = |scrolls: usize| {
        let row = |at| {
            super::menu::spot(iced::widget::space().width(iced::Fill).height(40), Target::Room(at))
        };
        let list = iced::widget::scrollable(iced::widget::column((0..60).map(row)));
        let mut screen = simulate(list.height(iced::Fill).into(), Size::new(300.0, 400.0));
        screen.point_at(position);
        let _ = screen.simulate([iced::Event::Mouse(CursorMoved { position })]);
        for _ in 0..scrolls {
            let delta = iced::mouse::ScrollDelta::Pixels { x: 0.0, y: -200.0 };
            let _ = screen.simulate([iced::Event::Mouse(WheelScrolled { delta })]);
        }
        let _ = screen.simulate([iced::Event::Mouse(ButtonPressed(Button::Right))]);
        let sent: Vec<_> = screen.into_messages().collect();
        let [Message::Menu(Some(Menu { target: Target::Room(at), at: Some(place) }))] = sent[..]
        else {
            panic!("{sent:?}")
        };
        (at, place)
    };
    assert_eq!(opened(0), (2, position));
    let (row, place) = opened(3);
    assert!(row > 10 && place == position, "{row} {place:?}");
}

/// Por cima de um vídeo do chat: o meio toca, o canto salva e o botão direito abre as opções.
#[test]
fn films_answer_to_the_mouse() {
    use iced::mouse::{Button, Event::ButtonPressed, Event::CursorMoved};
    let t = Language::PortugueseBrazil.texts();
    let (films, transfers) = films_chat();
    let snapshot = Snapshot { transfers, ..room(4) };
    let view = || CallView { side: Some(Side::Chat), chat: &films, ..call(t, &snapshot, &[]) };
    let press = |x, y, button| {
        let mut screen = simulate(view().view(), USUAL);
        let position = iced::Point::new(x, y);
        screen.point_at(position);
        for event in [CursorMoved { position }, ButtonPressed(button)] {
            let _ = screen.simulate([iced::Event::Mouse(event)]);
        }
        screen.into_messages().collect::<Vec<_>>()
    };
    let mine = films.lines[3].files[0].id;
    let sent = press(1114.0, 490.0, Button::Left);
    assert!(matches!(sent[..], [Message::Chat(ChatMessage::Play(id))] if id == mine), "{sent:?}");
    let sent = press(1233.0, 437.0, Button::Left);
    assert!(matches!(sent[..], [Message::Chat(ChatMessage::Accept(id))] if id == mine), "{sent:?}");
    let sent = press(1114.0, 490.0, Button::Right);
    let is_menu = matches!(sent[..], [Message::Menu(Some(Menu { target: Target::File(id), .. }))]
        if id == mine);
    assert!(is_menu, "{sent:?}");
    // Copiar só aparece no que já está neste computador.
    let options = |line: usize, label| {
        let target = Target::File(films.lines[line].files[0].id);
        let menu = Some((Menu { target, at: None }, false));
        let mut screen = simulate(CallView { menu, ..view() }.view(), USUAL);
        let _ = screen.click(label).ok()?;
        screen.into_messages().next()
    };
    assert!(matches!(options(0, t.files.copy_picture), Some(Message::Chosen(_))));
    assert!(matches!(options(3, t.files.copy_film), Some(Message::Chosen(_))));
    assert!(options(1, t.files.copy_film).is_none() && options(1, t.files.save).is_some());
}

/// De um servidor que ainda não existe, só se escolhe onde ele começa. Parado, ele ainda pode ser levado.
#[test]
fn a_blank_server_only_offers_to_begin() {
    let t = Language::PortugueseBrazil.texts();
    let key = nekoyobu_network::PublicKey([1; 32]).to_string();
    let blank = SavedServer { name: "Toca".into(), setup: "x".into(), key, ..Default::default() };
    let finds = |saved: SavedServer, label: &str| {
        let servers = vec![saved];
        let mut hubs = Hubs { lives: vec![HubLive::default()], ..Hubs::default() };
        opened(&mut hubs, &servers, crate::app::Section::Overview);
        let view = hub_view(t, &servers, &hubs).view(HubPage::Manage(0));
        simulate(view, Size::new(1280.0, 1600.0)).find(label).is_ok()
    };
    assert!(finds(blank.clone(), t.hub.host_here) && !finds(blank.clone(), t.hub.export));
    let stopped = SavedServer { folder: Some("C:/x/Toca".into()), ..blank };
    assert!(finds(stopped.clone(), t.hub.export) && finds(stopped, t.hub.host_here));
}

/// No fim da faixa: o alto-falante cala e devolve o som, e a linha ao lado diz quanto.
#[test]
fn the_volume_is_on_the_film() {
    use super::cover::{Bar, cover};
    use iced::mouse::{Button, Event};
    let press = |width: f32, volume: f32, x: f32| {
        let bar = Bar {
            part: 0.3,
            label: "0:12 / 1:20".into(),
            on_seek: Box::new(|_| Message::Tick),
            volume,
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            on_volume: Box::new(|it| Message::OutputVolume((it * 100.0).round() as u16)),
            has_volume: true,
        };
        let film = iced::widget::space().width(width).height(180);
        let mut screen =
            simulate(cover(film, Message::Tick).bar(Some(bar)).into(), Size::new(width, 180.0));
        let position = iced::Point::new(x, 165.0);
        screen.point_at(position);
        let events = [
            Event::CursorMoved { position },
            Event::ButtonPressed(Button::Left),
            Event::ButtonReleased(Button::Left),
        ];
        for event in events {
            let _ = screen.simulate([iced::Event::Mouse(event)]);
        }
        screen.into_messages().collect::<Vec<_>>()
    };
    assert!(matches!(press(320.0, 0.8, 242.0)[..], [Message::OutputVolume(0)]));
    assert!(matches!(press(320.0, 0.0, 242.0)[..], [Message::OutputVolume(100)]));
    assert!(matches!(press(320.0, 1.0, 284.0)[..], [Message::OutputVolume(50)]));
    // Em um vídeo estreito, só o alto-falante. O resto da faixa continua a ser o tempo.
    assert!(matches!(press(200.0, 1.0, 182.0)[..], [Message::OutputVolume(0)]));
    assert!(matches!(press(320.0, 1.0, 60.0)[..], [Message::Tick]));
}

/// O nome do vídeo e os controles só aparecem com o mouse andando em cima dele.
#[test]
fn a_still_mouse_hides_what_covers_a_film() {
    use super::cover::{Bar, cover};
    use iced::mouse::Event::CursorMoved;
    let film = || {
        let on_seek = Box::new(|_| Message::Tick);
        let on_volume = Box::new(|_| Message::Tick);
        let label = "0:12 / 1:20".into();
        let bar = Bar { part: 0.3, label, on_seek, volume: 1.0, on_volume, has_volume: true };
        let film = cover(iced::widget::space().width(320).height(180), Message::Tick);
        film.title("gol do meio de campo.mp4")
            .bar(Some(bar))
            .middle(super::icons::Icon::Play, false)
            .into()
    };
    let shot = |screen: &mut iced_test::Simulator<'_, Message>, name: &str| {
        let folder = std::env::temp_dir().join(format!("neko-filme-{}", std::process::id()));
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        let _ = std::fs::create_dir_all(&folder);
        let is_same = shot.matches_image(folder.join(name)).unwrap();
        (is_same, folder)
    };
    let mut screen = simulate(film(), Size::new(320.0, 180.0));
    // Sem o mouse, é a referência: nada por cima.
    assert!(shot(&mut screen, "nada").0);
    let mut go = |x| {
        let position = iced::Point::new(x, 60.0);
        screen.point_at(position);
        let _ = screen.simulate([iced::Event::Mouse(CursorMoved { position })]);
    };
    go(80.0);
    std::thread::sleep(std::time::Duration::from_millis(250));
    go(90.0);
    let (is_bare, folder) = shot(&mut screen, "nada");
    assert!(!is_bare, "com o mouse, aparecem");
    std::thread::sleep(std::time::Duration::from_millis(2700));
    let redraw = iced::window::Event::RedrawRequested(std::time::Instant::now());
    let _ = screen.simulate([iced::Event::Window(redraw)]);
    std::thread::sleep(std::time::Duration::from_millis(250));
    assert!(shot(&mut screen, "nada").0, "parado, somem");
    std::fs::remove_dir_all(folder).unwrap();
}

/// Em um monitor 1440p, 4K não aparece, e quem o tinha escolhido vê o que vale.
#[test]
fn only_what_the_monitor_has_is_offered() {
    use super::share::within;
    assert_eq!([2160, 1440, 1080, 0].map(|it| within(it, Some(1440))), [1440, 1440, 1080, 0]);
    assert_eq!([within(2160, None), within(2160, Some(2160))], [2160, 2160]);
    assert_eq!([within(1440, Some(1600)), within(2160, Some(1600))], [1440, 1440]);
    // Menor que todos: só a própria tela.
    assert_eq!(within(1080, Some(600)), 0);
}

/// Dois cliques na barra maximizam, e só. Mover depende de o mouse andar com o botão apertado.
#[test]
#[cfg_attr(not(windows), ignore = "no Linux a barra da janela é a do sistema")]
fn double_click_never_starts_a_move() {
    use iced::mouse::{Button, Event::ButtonPressed, Event::ButtonReleased};
    let (down, up) = (Some(ButtonPressed(Button::Left)), Some(ButtonReleased(Button::Left)));
    // Só a barra, para dois cliques seguidos valerem como duplo também em um computador lento.
    let bar = |steps: &[(f32, f32, Option<iced::mouse::Event>)]| {
        play(super::frame::bar(iced::widget::space()), steps)
    };
    let sent = bar(&[(400.0, 20.0, down), (400.0, 20.0, up), (400.0, 20.0, down)]);
    assert!(matches!(sent[..], [Message::Frame(FrameMessage::ToggleMaximize)]), "{sent:?}");
    // A mão treme no segundo clique, e continua sendo só isso.
    let steps = [(400.0, 20.0, down), (400.0, 20.0, up), (401.0, 20.0, down), (420.0, 9.0, None)];
    let sent = bar(&steps);
    assert!(matches!(sent[..], [Message::Frame(FrameMessage::ToggleMaximize)]), "{sent:?}");
    let sent = bar(&[(400.0, 20.0, down), (402.0, 20.0, None), (420.0, 24.0, None)]);
    assert!(matches!(sent[..], [Message::Frame(FrameMessage::Drag)]), "{sent:?}");
    // Em cima de um botão da barra, só o botão.
    let sent = mouse(&[], &[(1000.0, 26.0, down), (1000.0, 26.0, up)]);
    assert!(!sent.iter().any(|sent| matches!(sent, Message::Frame(_))), "{sent:?}");
}

/// As bordas da janela ficam nas bordas dela, e não embaixo da barra do topo.
#[test]
fn window_edges_are_at_the_window_edges() {
    use iced::window::Direction;
    let press = |x, y| {
        let mut screen = simulate(super::frame::around(false), USUAL);
        screen.point_at(iced::Point::new(x, y));
        let down = iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left);
        let _ = screen.simulate([iced::Event::Mouse(down)]);
        screen.into_messages().collect::<Vec<_>>()
    };
    let resizes = |sent: &[Message], to: Direction| {
        matches!(sent, [Message::Frame(FrameMessage::Resize(way))]
            if std::mem::discriminant(way) == std::mem::discriminant(&to))
    };
    // Embaixo de minimizar, e no resto da barra.
    for (x, y) in [(1165.0, 50.0), (640.0, 50.0), (640.0, 56.0), (640.0, 400.0)] {
        assert!(
            press(x, y).iter().all(|sent| !matches!(sent, Message::Frame(FrameMessage::Resize(_))))
        );
    }
    assert!(resizes(&press(640.0, 798.0), Direction::South));
    assert!(resizes(&press(640.0, 2.0), Direction::North));
    assert!(resizes(&press(2.0, 400.0), Direction::West));
    assert!(resizes(&press(1278.0, 798.0), Direction::SouthEast));
}

/// O som de quem acabou de se silenciar pode ainda estar chegando.
#[test]
fn muted_people_never_light_up() {
    use super::stage::is_talking;
    let (speaking, leo) = ([PeerId(1)], person(PeerId(1), "Leo"));
    assert!(is_talking(&leo, &speaking));
    assert!(!is_talking(&Person { mic_muted: true, ..leo.clone() }, &speaking));
    assert!(!is_talking(&Person { deafened: true, ..leo.clone() }, &speaking));
    assert!(!is_talking(&Person { connected: false, ..leo }, &speaking));
}

#[test]
fn a_camera_offers_only_what_it_can_do() {
    let t = Language::English.texts();
    let video = |height| nekoyobu_storage::Video { camera_height: height, ..video().clone() };
    let press = |height, modes: &[(u32, u32)], label: &str| {
        let video = video(height);
        let view = CameraView {
            t,
            page: cameras(),
            video: &video,
            preview: None,
            modes: modes.to_vec(),
            trouble: None,
            frost: None,
        };
        let mut screen = simulate(view.view(), SMALLEST);
        let is_there = screen.click(label).is_ok();
        (is_there, screen.into_messages().count())
    };
    let good = [(2160, 30), (1080, 60)];
    assert_eq!(press(1080, &good, "4K"), (true, 1));
    assert_eq!(press(2160, &good, "60 FPS"), (true, 0), "em 4K ela só vai a 30");
    assert_eq!(press(1080, &good, "60 FPS"), (true, 1));
    assert_eq!(press(720, &[(1080, 30), (720, 60)], "4K"), (false, 0), "ela não tem 4K");
    // Só 1440p: nem 1080p aparece.
    assert_eq!(press(1080, &[(1440, 30)], "1080p"), (false, 0));
    assert_eq!(press(1080, &[(1440, 30)], "1440p"), (true, 1));
    // Só até 1080p30, e uma de 25.
    assert_eq!(press(1080, &[(1080, 30)], "60 FPS"), (true, 0));
    assert!(press(1080, &[(1080, 25)], "25 FPS").0 && !press(1080, &[(1080, 25)], "30 FPS").0);
}

#[test]
fn sharing_and_watching_are_reachable_in_every_language_and_size() {
    let (snapshot, tiles) = (room(4), tiles());
    let leo = Owner::Peer(PeerId(0));
    for t in Language::ALL.map(Language::texts) {
        for size in [SMALLEST, USUAL] {
            let page = share_page(Kinds::Windows, Some(SourceId::Window(4)));
            let press = |label| click(share(t, &page).view(), size, label);
            assert!(matches!(press(t.share.update)[..], [Message::Share(ShareMessage::Start)]));
            // Parar fica nas opções do botão, na chamada.
            assert!(simulate(share(t, &page).view(), size).find(t.share.stop).is_err());
            assert!(matches!(press(t.actions.cancel)[..], [Message::Share(ShareMessage::Close)]));
            let sent = press(t.share.region);
            assert!(matches!(sent[..], [Message::Share(ShareMessage::Kinds(Kinds::Region))]));
            // Sem nada escolhido, não começa.
            let empty = share_page(Kinds::Windows, None);
            assert!(click(share(t, &empty).view(), size, t.share.update).is_empty());

            let view = |focus| {
                let sharing = Some(Some(false));
                CallView { tiles: &tiles, focus, sharing, ..call(t, &snapshot, &[]) }.view()
            };
            for label in [t.room.mic, t.room.leave] {
                assert_eq!(click(view(None), size, label).len(), 1, "{label}");
            }
            // Na menor janela, compartilhar fica só com o ícone.
            assert_eq!(simulate(view(None), size).find(t.share.sharing).is_ok(), size != SMALLEST);
            let shares = |it: &Message| matches!(it, Message::ShareMenu);
            assert!(keyboard::sent_by(view(None), size).iter().any(shares));
            // Em um quadro estreito, só o ícone.
            let sent = if simulate(view(None), size).find(t.share.watch).is_ok() {
                click(view(None), size, t.share.watch)
            } else {
                let watch = |it: &Message| {
                    matches!(it, Message::Stage(StageMessage::Watch(Feed::Screen, _, true)))
                };
                keyboard::sent_by(view(None), size).into_iter().filter(watch).collect()
            };
            assert!(
                matches!(
                    sent[..],
                    [Message::Stage(StageMessage::Watch(Feed::Screen, PeerId(1), true)), ..]
                ),
                "{sent:?}"
            );
            let name = (t.share.their_screen)("Leo");
            let sent = click(view(None), size, &name);
            assert!(matches!(sent[..], [Message::Stage(StageMessage::Focus(Some(_)))]));
            // Em destaque, clicar volta. O resto fica no botão direito.
            let sent = click(view(Some(leo)), size, &name);
            assert!(matches!(sent[..], [Message::Stage(StageMessage::Focus(None))]), "{sent:?}");
            let options = |target, focus, label| {
                let menu = Some(Menu { target, at: Some(iced::Point::new(size.width, 9.0)) });
                let sharing = Some(Some(false));
                let view = CallView {
                    tiles: &tiles,
                    focus,
                    menu: menu.map(|it| (it, false)),
                    sharing,
                    ..call(t, &snapshot, &[])
                };
                let mut sent = click(view.view(), size, label);
                match (sent.pop(), sent.pop()) {
                    (Some(Message::Chosen(message)), None) => *message,
                    other => panic!("“{label}”: {other:?}"),
                }
            };
            let on = Target::Tile(leo);
            let sent = options(on, None, t.share.full);
            assert!(matches!(sent, Message::Stage(StageMessage::Fill(owner)) if owner == leo));
            let sent = options(on, Some(leo), t.share.mosaic);
            assert!(matches!(sent, Message::Stage(StageMessage::Focus(None))));
            let sent = options(on, None, t.share.unwatch);
            assert!(matches!(
                sent,
                Message::Stage(StageMessage::Watch(Feed::Screen, PeerId(0), false))
            ));
            let sent = options(Target::Tile(Owner::Me), None, t.share.stop);
            assert!(matches!(sent, Message::Share(ShareMessage::Stop)));
            let sent = options(Target::Person(PeerId(0)), None, t.room.remove);
            assert!(matches!(sent, Message::Ask(Question::Remove(PeerId(0)))));
        }
        let full = CallView {
            tiles: &tiles,
            focus: Some(leo),
            full_screen: Some(true),
            ..call(t, &snapshot, &[])
        };
        let sent = click(full.view(), USUAL, t.share.leave_full);
        assert!(matches!(sent[..], [Message::Stage(StageMessage::FullScreen(false)), ..]));
        // Só no canto de baixo à direita, sem tapar a largura da tela.
        for size in [SMALLEST, USUAL, Size::new(2560.0, 1440.0)] {
            let mut screen = simulate(full.view(), size);
            for words in [(t.share.their_screen)("Leo").as_str(), t.share.leave_full] {
                let at = screen.find(words).unwrap().visible_bounds().unwrap();
                assert!(at.x > size.width - 270.0 && at.x + at.width < size.width - 16.0);
                assert!(at.y > size.height - 190.0 && at.y + at.height < size.height - 16.0);
            }
        }
    }
}

/// Um teste por idioma, para rodarem ao mesmo tempo.
fn main_buttons_are_reachable(language: Language) {
    let devices = choices();
    let (alone, full) = (room(0), room(14));
    let t = language.texts();
    for size in [SMALLEST, USUAL] {
        // Com um convite no campo, dá para entrar, e criar continua onde estava.
        assert!(matches!(click(home(t).view(), size, t.home.create)[..], [Message::PrepareRoom]));
        let sent = click(home(t).view(), size, t.home.join);
        assert!(matches!(sent[..], [Message::PrepareJoin]), "{sent:?}");
        let saved = saved_rooms();
        let view = |forgetting| asked(Home { rooms: &saved, forgetting, ..home(t) });
        // Cada sala da lista abre a sua, com o teclado também.
        let sent = keyboard::sent_by(view(None), Size::new(size.width, 900.0));
        for index in 0..saved.len() {
            let is_it = |it: &Message| matches!(it, Message::Reopen(at) if *at == index);
            assert!(sent.iter().any(is_it), "{index}: {sent:?}");
        }
        if size == USUAL {
            let mut both = simulate(view(None), size);
            assert!(both.find(t.home.fixed).is_ok() && both.find(t.home.recent).is_ok());
            let sent = click(view(None), size, saved[0].name.as_str());
            assert!(matches!(sent[..], [Message::Reopen(0)]), "{sent:?}");
        }
        let sent = click(view(Some(0)), size, t.home.forget);
        assert!(matches!(sent[..], [Message::Forget(0)]), "{sent:?}");
        // Sem convite, só dá para criar.
        let uninvited = || Home { invite: "", ..home(t) }.view();
        assert!(click(uninvited(), size, t.home.join).is_empty());
        assert!(matches!(click(uninvited(), size, t.home.create)[..], [Message::PrepareRoom]));
        for snapshot in [&alone, &full] {
            let view = || call(t, snapshot, &[]).view();
            let sent = click(view(), size, t.room.leave);
            assert!(matches!(sent[..], [Message::Leave]), "{sent:?}");
            let mut labels = vec![t.room.mic, t.room.all, t.room.invite];
            if size == USUAL {
                labels.extend([t.camera.button]);
            }
            for label in labels {
                assert_eq!(click(view(), size, label).len(), 1, "{label}");
            }
        }
        let lower = CallView { audio_menu: true, ..call(t, &full, &[]) };
        let sent = click(lower.view(), size, &(t.room.reduce)("50"));
        assert!(matches!(sent[..], [Message::Reduce(50)]), "{sent:?}");
        let menu = CallView { leave_menu: true, ..call(t, &full, &[]) };
        let sent = click(menu.view(), size, t.room.end);
        assert!(matches!(sent[..], [Message::Ask(Question::EndRoom), ..]), "{sent:?}");
        let asking = CallView { question: Some(Question::EndRoom), ..call(t, &full, &[]) };
        assert!(matches!(click(asking.view(), size, t.room.end)[..], [Message::Confirm]));
        assert!(matches!(click(asking.view(), size, t.actions.cancel)[..], [Message::Never, ..]));
        let page = CameraPage { cameras: Some(Vec::new()) };
        let choosing = || CallView { camera: Some(&page), ..call(t, &full, &[]) }.view();
        let sent = click(choosing(), size, t.camera.search);
        assert!(matches!(sent[..], [Message::Camera(CameraMessage::Search)]), "{sent:?}");
        let sent = click(choosing(), size, t.actions.cancel);
        assert!(matches!(sent[..], [Message::Camera(CameraMessage::Cancel)]), "{sent:?}");
        // Sem imagem na prévia, não dá para mostrar aos outros.
        assert!(click(choosing(), size, t.camera.start).is_empty());
        let (mut files, transfers) = files_chat();
        files.lines.truncate(1);
        let sharing = Snapshot { transfers, ..room(1) };
        let side = Some(Side::Chat);
        let open = || CallView { side, chat: &files, ..call(t, &sharing, &[]) }.view();
        let sent = click(open(), USUAL, t.files.accept);
        assert!(matches!(sent[..], [Message::Chat(ChatMessage::Accept(_))]), "{sent:?}");
        let sent = click(open(), USUAL, t.room.refuse);
        assert!(matches!(sent[..], [Message::Chat(ChatMessage::Stop(_))]), "{sent:?}");
        let mut chat = busy_chat();
        chat.write("oi");
        let open = |chat| CallView { side: Some(Side::Chat), chat, ..call(t, &full, &[]) };
        let sent = click(open(&chat).view(), USUAL, "Bora depois?");
        assert!(matches!(sent[..], [Message::Chat(ChatMessage::Copy(3))]), "{sent:?}");
        let sent = click(call(t, &full, &[]).view(), size, t.chat.button);
        assert!(matches!(sent[..], [Message::ToggleSide(Side::Chat)]), "{sent:?}");
        let sent = click(call(t, &full, &[]).view(), USUAL, t.friends.title);
        assert!(matches!(sent[..], [Message::ToggleSide(Side::Friends)]), "{sent:?}");
        let one = room(1);
        let open = || CallView { side: Some(Side::People), ..call(t, &one, &[]) }.view();
        let sent = click(open(), size, t.room.remove);
        assert!(matches!(sent[..], [Message::Ask(Question::Remove(_))]), "{sent:?}");
        // O volume aparece, e só muda pelas opções.
        let sent = click(call(t, &one, &[]).view(), USUAL, "160%");
        assert!(matches!(sent[..], [Message::Stage(StageMessage::Who(Some(_)))]), "{sent:?}");
        let sent = click(open(), size, t.room.make_host);
        assert!(matches!(sent[..], [Message::MakeHost(_)]), "{sent:?}");
        for tab in Tab::ALL {
            let sounds = Sounds::default();
            let view = preferences(t, tab, &sounds, &devices).view();
            assert!(matches!(click(view, size, t.settings.back)[..], [Message::CloseSettings]));
        }
    }
    for size in [SMALLEST, USUAL] {
        let sent = click(lobby(t, &devices).view(), size, t.lobby.enter);
        assert!(matches!(sent[..], [Message::Enter]), "{sent:?}");
    }
}

#[test]
fn main_buttons_are_reachable_in_portuguese() {
    main_buttons_are_reachable(Language::PortugueseBrazil);
}

#[test]
fn main_buttons_are_reachable_in_english() {
    main_buttons_are_reachable(Language::English);
}

#[test]
fn main_buttons_are_reachable_in_spanish() {
    main_buttons_are_reachable(Language::Spanish);
}

#[test]
fn without_a_nickname_the_program_asks_and_locked_is_locked() {
    let t = Language::PortugueseBrazil.texts();
    let nameless = Home { nickname: "  ", invite: "", ..home(t) };
    // Os botões atendem, e o programa pergunta o nome antes: ver `app::guide`.
    let sent = click(nameless.view(), USUAL, t.home.create);
    assert!(matches!(sent[..], [Message::PrepareRoom]), "{sent:?}");
    let snapshot = room(2);
    let mut mute = MuteState::default();
    mute.toggle_deafen();
    let locked = CallView { mute, ..call(t, &snapshot, &[]) };
    assert!(click(locked.view(), USUAL, t.room.mic).is_empty());
}

/// Largura do texto desenhado com um dos arquivos da Figtree.
fn width(text: &str, size: f32, file: usize) -> f32 {
    let face = ttf_parser::Face::parse(fonts::FILES[file], 0).unwrap();
    let advance = |letter| {
        let glyph = face.glyph_index(letter).unwrap_or_else(|| panic!("sem {letter:?}"));
        u32::from(face.glyph_hor_advance(glyph).unwrap())
    };
    #[allow(clippy::cast_precision_loss)]
    let units = text.chars().map(advance).sum::<u32>() as f32;
    units * size / f32::from(face.units_per_em())
}

#[test]
fn every_label_fits_its_fixed_button() {
    const SEMIBOLD: usize = 2;
    const BOLD: usize = 3;
    for language in Language::ALL {
        let t = language.texts();
        let (h, r, s, a) = (&t.home, &t.room, &t.settings, &t.actions);
        let x = &t.share;
        let large = [r.remove, h.join, h.create, t.lobby.enter, r.end, r.copy, r.copied, r.renew];
        let small = [h.paste, r.leave];
        let mut labels = Vec::new();
        labels.extend([x.start, x.update, x.stop].map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.extend([x.mosaic, x.leave_full].map(|l| (l, theme::LARGE, 12.0, BOLD, 0.0)));
        labels.extend([x.unwatch, x.full, x.refresh].map(|l| (l, theme::MEDIUM, 12.0, BOLD, 0.0)));
        labels.push((x.watch, theme::LARGE, 14.0, BOLD, 0.0));
        labels
            .extend([x.button, x.sharing].map(|l| (l, theme::SHARE_NARROW, 13.0, SEMIBOLD, 25.0)));
        labels.push((x.settings, 206.0, 13.0, SEMIBOLD, 25.0));
        labels.push((t.update.tab, 206.0, 13.0, SEMIBOLD, 25.0));
        labels.push((t.about.tab, 206.0, 13.0, SEMIBOLD, 25.0));
        let y = &t.safety;
        labels.push((y.tab, 206.0, 13.0, SEMIBOLD, 25.0));
        labels
            .extend([y.accept, y.report_save, y.block].map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.push((y.leave, theme::MEDIUM, 14.0, BOLD, 0.0));
        let f = &t.friends;
        labels.push((f.add, theme::SMALL, 14.0, BOLD, 0.0));
        let unread = format!("{} (9+)", f.title);
        labels.push((&unread, theme::SMALL, 12.0, SEMIBOLD, 22.0));
        labels.push((f.switch_on, theme::MEDIUM, 14.0, BOLD, 0.0));
        labels.extend([f.copy, f.copied].map(|l| (l, theme::SMALL, 12.0, BOLD, 0.0)));
        let answers = [f.accept, f.refuse, f.yes_remove, y.block, a.cancel];
        labels.extend(answers.map(|l| (l, super::friends::ANSWER, 12.0, BOLD, 0.0)));
        labels.push((s.configure, theme::LARGE, 14.0, BOLD, 0.0));
        labels.push((s.photo_choose, theme::LARGE, 12.0, BOLD, 0.0));
        labels.push((s.photo_remove, theme::MEDIUM, 12.0, BOLD, 0.0));
        labels.push((s.profile, 206.0, 13.0, SEMIBOLD, 25.0));
        labels.push((t.about.see_policy, theme::LARGE, 14.0, BOLD, 0.0));
        labels.push((s.firewall_allow, theme::LARGE, 14.0, BOLD, 0.0));
        let g = &t.hub;
        labels.extend(
            [g.export, g.leave, g.erase, g.remove, g.create, g.enter]
                .map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)),
        );
        labels.extend(
            [g.create, g.older, g.promote, g.demote, g.give_sure, g.drop_sure]
                .map(|l| (l, theme::MEDIUM, 12.0, BOLD, 0.0)),
        );
        labels.push((g.manage, theme::MEDIUM, 12.0, SEMIBOLD, 22.0));
        labels.extend([g.manage, g.open].map(|l| (l, theme::SMALL, 12.0, BOLD, 0.0)));
        labels.push((g.save, theme::SMALL, 14.0, BOLD, 0.0));
        labels.extend([s.carry_in, s.carry_out].map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.extend([s.firewall_open, s.check].map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.extend(
            [t.update.install, t.update.get, r.accept, r.refuse]
                .map(|l| (l, theme::MEDIUM, 12.0, BOLD, 0.0)),
        );
        labels.push((s.firewall_open, theme::MEDIUM, 12.0, BOLD, 0.0));
        let safe = [y.report, y.unblock, y.open_folder];
        labels.extend(safe.map(|l| (l, theme::MEDIUM, 12.0, BOLD, 0.0)));
        labels
            .extend([t.update.check, t.update.install].map(|l| (l, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.extend(large.map(|label| (label, theme::LARGE, 14.0, BOLD, 0.0)));
        labels.extend(small.map(|label| (label, theme::SMALL, 14.0, BOLD, 0.0)));
        labels.push((a.cancel, theme::MEDIUM, 14.0, BOLD, 0.0));
        labels.push((r.choose_other, theme::MEDIUM, 12.0, BOLD, 0.0));
        labels.push((s.meeting_test, theme::LARGE, 14.0, BOLD, 0.0));
        labels.push((r.renew, theme::LARGE, 12.0, BOLD, 0.0));
        labels.push((r.remove, 96.0, 12.0, BOLD, 0.0));
        labels.push((r.make_host, 132.0, 12.0, BOLD, 0.0));
        labels.extend(
            [a.dismiss, a.cancel, s.listen, r.accept, r.refuse, h.reopen, h.forget]
                .map(|label| (label, theme::SMALL, 12.0, BOLD, 0.0)),
        );
        // Com ícone: tamanho do texto mais 4, e o espaço entre os dois.
        labels.push((h.settings, theme::MEDIUM, 12.0, SEMIBOLD, 22.0));
        labels.extend(
            [r.invite, r.copied, s.back, f.title]
                .map(|label| (label, theme::SMALL, 12.0, SEMIBOLD, 22.0)),
        );
        let k = &t.keys;
        labels.push((k.press, theme::LARGE, 13.0, SEMIBOLD, 0.0));
        labels.push((k.choose, theme::LARGE, 13.0, SEMIBOLD, 0.0));
        let media = [k.waiting, k.talking, r.mic, r.mic_missing, r.all];
        labels.extend(media.map(|label| (label, theme::MEDIA_NARROW, 13.0, SEMIBOLD, 25.0)));
        let cam = &t.camera;
        labels.extend(
            [cam.button, cam.button_on]
                .map(|label| (label, theme::MEDIA_NARROW, 13.0, SEMIBOLD, 25.0)),
        );
        labels.push((r.settings, theme::MEDIA, 13.0, SEMIBOLD, 25.0));
        labels.push((r.leave, super::call::LEAVE_NARROW, 13.0, SEMIBOLD, 25.0));
        labels.push((r.float, super::call::FLOAT_NARROW, 13.0, SEMIBOLD, 25.0));
        labels.push((cam.start, theme::LARGE, 14.0, BOLD, 0.0));
        let f = &t.files;
        labels.push((f.accept, 141.0, 12.0, BOLD, 0.0));
        labels.push((f.show, theme::MEDIUM, 12.0, BOLD, 0.0));
        labels.extend([f.pause, f.resume].map(|label| (label, theme::SMALL, 12.0, BOLD, 0.0)));
        labels.push((cam.search, theme::LARGE, 12.0, BOLD, 0.0));
        labels.extend([cam.hide, cam.show].map(|l| (l, theme::MEDIUM, 12.0, BOLD, 0.0)));
        labels.extend(
            [s.voice, s.sounds, s.look, s.connection, t.keys.tab]
                .map(|label| (label, 206.0, 13.0, SEMIBOLD, 25.0)),
        );
        for (label, space, size, file, icon) in labels {
            let space = space - f32::from(theme::BUTTON_PADDING) * 2.0 - icon;
            let needed = width(label, size, file);
            assert!(needed <= space, "{language}: “{label}” precisa de {needed:.0}, há {space}");
        }
    }
}

/// `cargo test -p nekoyobu photos -- --ignored` grava as telas em `target/telas`.
#[test]
#[ignore = "grava imagens para conferir a olho"]
fn photos() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    // `FOTOS=voz,conversa` tira só as que começam assim, e deixa as outras como estão.
    let only = std::env::var("FOTOS").unwrap_or_default();
    let only: Vec<_> = only.split(',').filter(|name| !name.is_empty()).collect();
    if only.is_empty() {
        let _ = std::fs::remove_dir_all(&folder);
    } else {
        for file in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            if only.iter().any(|it| name.starts_with(it)) {
                std::fs::remove_file(file.path()).unwrap();
            }
        }
    }
    let devices = choices();
    let sounds = Sounds::default();
    let (alone, some, full) = (room(0), room(4), room(14));
    let speaking = [PeerId(0)];
    let (pt, en, es) =
        (Language::PortugueseBrazil.texts(), Language::English.texts(), Language::Spanish.texts());
    let wanted = |name: &str| only.is_empty() || only.iter().any(|it| name.starts_with(it));
    let photo = |name: &str, dark: bool, size: Size, element: Element<'_, Message>| {
        if !wanted(name) {
            return;
        }
        let shot = simulate(element, size)
            .snapshot(&theme::new(if dark { Tone::Dark } else { Tone::Light }))
            .unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    };
    photo("inicio-sem-convite", true, USUAL, Home { invite: "", ..home(pt) }.view());
    let saved = saved_rooms();
    let renaming = Some((0, "Toca dos gatos"));
    let view = Home { invite: "", rooms: &saved, renaming, ..home(pt) };
    photo("inicio-nome-da-sala", true, USUAL, asked(view));
    let returning = Home { invite: "", rooms: &saved, forgetting: Some(2), ..home(pt) };
    photo("inicio-salas", true, USUAL, asked(returning));
    let recent = Home { invite: "", rooms: &saved[1..], ..home(es) };
    photo("inicio-sem-fixadas", false, USUAL, recent.view());
    let back = Lobby { creating: false, ..lobby(es, &devices) };
    photo("lobby-volta", false, USUAL, back.view());
    for tab in Tab::ALL {
        let page = preferences(pt, tab, &sounds, &devices);
        photo(&format!("larga-{tab:?}").to_lowercase(), true, WIDE, page.view());
    }
    {
        use crate::app::{VaultForm, VaultState, VaultTrouble};
        let trouble = Some(VaultTrouble::Nothing);
        let typed = VaultForm {
            is_rescue: true,
            code: "K7QW-MRT4-XH2P-ZN8C".into(),
            trouble,
            ..VaultForm::default()
        };
        let empty = VaultForm::default();
        for (name, t, dark, size, form) in [
            ("cofre-recuperar", pt, true, USUAL, &typed),
            ("cofre-recuperar-min-es", es, false, SMALLEST, &typed),
            ("cofre-ativar", pt, true, USUAL, &empty),
        ] {
            let below = preferences(t, Tab::Profile, &sounds, &[]).view();
            photo(
                name,
                dark,
                size,
                iced::widget::stack![below, super::vault::form(t, form, None)].into(),
            );
        }
        {
            use crate::app::{Danger, DangerStep};
            use nekoyobu_core::farewell::Leaving;
            let now = 1_800_000_000;
            let about = super::danger::About {
                leaving: None,
                now,
                has_others: true,
                can_unlink: true,
                is_locked: true,
                owns: true,
                in_call: false,
            };
            let soon = Leaving { due: now + 40 * 24 * 3600, erases: false };
            let waits = super::danger::About { leaving: Some(soon), ..about };
            for (name, t, dark, size, step, about) in [
                ("perigo", pt, true, USUAL, DangerStep::Menu, about),
                ("perigo-espera", pt, true, USUAL, DangerStep::Menu, waits),
                ("perigo-aqui", pt, true, USUAL, DangerStep::Here, about),
                ("perigo-excluir", pt, true, USUAL, DangerStep::Delete, about),
                ("perigo-min-es", es, false, SMALLEST, DangerStep::Menu, waits),
                ("perigo-excluir-min-es", es, false, SMALLEST, DangerStep::Delete, about),
            ] {
                let danger = Danger { step, ..Danger::default() };
                let below = preferences(t, Tab::Profile, &sounds, &[]).view();
                let ask = super::danger::view(t, &danger, about, None);
                photo(name, dark, size, iced::widget::stack![below, ask].into());
            }
        }
        let computers = one_computer();
        for (name, t, dark, size, vault) in [
            ("cofre-ligado", pt, true, WIDE, VaultState::Kept(1_800_000_000 - 7300)),
            ("cofre-desligado", pt, true, USUAL, VaultState::Off),
        ] {
            let page = preferences(t, Tab::Profile, &sounds, &[]);
            photo(name, dark, size, Preferences { vault, computers: &computers, ..page }.view());
        }
    }
    let moving = moving_portraits();
    for (name, t, dark, size) in
        [("gif-perfil", pt, true, WIDE), ("gif-min-es", es, false, SMALLEST)]
    {
        let page = Preferences { portraits: &moving, ..preferences(t, Tab::Profile, &sounds, &[]) };
        photo(name, dark, size, page.view());
    }
    for (name, t, size, update) in [
        ("atualizar", pt, USUAL, Status::Latest),
        ("atualizar-larga", pt, WIDE, Status::Latest),
        ("atualizar-procurando", pt, USUAL, Status::Checking),
        ("atualizar-baixando", pt, USUAL, Status::Downloading("0.29.0".into(), 42)),
        ("atualizar-pronta", pt, USUAL, Status::Ready("0.29.0".into())),
        ("atualizar-falha", pt, USUAL, Status::Failed),
        ("atualizar-min-es", es, SMALLEST, Status::NotInstalled),
    ] {
        let page = Preferences {
            update: &update,
            in_call: true,
            ..preferences(t, Tab::Updates, &sounds, &devices)
        };
        photo(name, true, size, page.view());
    }
    let clear = Preferences {
        home: Home { dark: false, ..home(pt) },
        ..preferences(pt, Tab::Updates, &sounds, &devices)
    };
    photo("atualizar-clara", false, USUAL, clear.view());
    let decorated = [code(PublicKey([9; 32]))];
    for (name, t, size, holder) in [
        ("insignias", pt, USUAL, ""),
        ("insignias-larga", pt, WIDE, ""),
        ("insignias-min-es", es, SMALLEST, ""),
        ("insignias-id", pt, USUAL, "7k2m pq9d w4xh"),
    ] {
        let seeking =
            super::preferences::Seeking { holder: holder.into(), badge: 1, ..Default::default() };
        let page = Preferences {
            holders: Some(super::preferences::Holders {
                people: &[],
                decorated: &decorated,
                is_auto: true,
            }),
            seeking: &seeking,
            ..preferences(t, Tab::Medals, &sounds, &devices)
        };
        photo(name, true, size, page.view());
    }
    let returning = Home { invite: "", rooms: &saved, ..home(pt) };
    photo("larga-inicio", true, WIDE, returning.view());
    photo("larga-lobby", true, WIDE, lobby(pt, &devices).view());
    photo("larga-chamada", true, WIDE, call(pt, &some, &speaking).view());
    let page = share_page(Kinds::Windows, Some(SourceId::Window(3)));
    photo("larga-tela", true, WIDE, share(pt, &page).view());
    photo("inicio", true, USUAL, home(pt).view());
    let ready = Status::Ready("0.3.0".into());
    // Avisos por cima da tela, e uma sala com gente.
    let toasts = || {
        vec![
            Topic::Room
                .toast((pt.room.wants_in)("Leo"))
                .action(pt.room.refuse, Kind::Secondary, Message::DismissNotice)
                .action(pt.room.accept, Kind::Primary, Message::DismissNotice),
            Topic::Trouble.toast(pt.end.no_path).close(Message::DismissNotice),
            Topic::Update
                .toast((pt.update.ready_note)("0.11.0"))
                .action(pt.update.install, Kind::Primary, Message::InstallUpdate)
                .close(Message::DismissNotice),
        ]
    };
    // Cada assunto, com a sua cor.
    let h = &pt.hub;
    for (name, dark, topics) in [
        (
            "avisos-pessoas",
            true,
            [
                Topic::Friend.toast((pt.friends.asked_you)("Marina")).press(Message::Tick),
                Topic::Room.toast((pt.room.wants_in)("Leo")),
                Topic::Server.toast((h.knocked)("Duda", "Toca dos gatos")),
            ],
        ),
        (
            "avisos-conversa",
            false,
            [
                Topic::Call.toast((pt.friends.missed)("Bia")),
                Topic::Message
                    .toast((h.marked)("Ana", "#jogos") + " · Somente os de verdade")
                    .press(Message::Tick)
                    .lasting(std::time::Instant::now(), std::time::Duration::from_secs(8)),
                Topic::Reminder.toast((pt.chat.reminded)("Ana · Sábado às nove")),
            ],
        ),
        (
            "avisos-programa",
            true,
            [
                Topic::Update.toast((pt.update.ready_note)("0.33.0")).action(
                    pt.update.install,
                    Kind::Primary,
                    Message::InstallUpdate,
                ),
                Topic::Done.toast(h.invite_copied),
                Topic::Fault
                    .toast(format!("{}\n{}", pt.room.missing_title, pt.room.missing_text))
                    .icon(super::icons::Icon::MicOff)
                    .action(pt.room.choose_other, Kind::Secondary, Message::OpenVoice),
            ],
        ),
    ] {
        let topics = topics.map(|toast| toast.close(Message::DismissNotice)).into();
        let back = Home { dark, ..home(pt) }.view();
        photo(name, dark, USUAL, iced::widget::stack![back].push(toast::view(topics, &[])).into());
    }
    let mut rooms = saved.clone();
    rooms[1].key = "aberta".into();
    let open_too = HashSet::from(["aberta".to_owned()]);
    let base = Home { invite: "", rooms: &rooms, open: &open_too, ..home(pt) };
    let view = iced::widget::stack![base.view()].push(toast::view(toasts(), &[]));
    photo("toasts", true, USUAL, view.into());
    let small = Home { dark: false, ..home(es) }.view();
    let view = iced::widget::stack![small].push(toast::view(toasts(), &[]));
    photo("toasts-min", false, SMALLEST, view.into());
    // Um servidor novo, o que fica neste computador, e um endereço em que ninguém atende.
    let (mut mine, mut at_home) = hub(nekoyobu_hub::Role::Owner);
    let view = |t, servers: &[SavedServer], hubs: &Hubs, page, name: &str, size| {
        photo(name, size != SMALLEST, size, hub_view(t, servers, hubs).view(page));
    };
    let address = std::mem::take(&mut at_home.address);
    view(pt, &mine, &at_home, HubPage::Manage(1), "hospedar-novo", USUAL);
    view(es, &mine, &at_home, HubPage::Manage(1), "hospedar-novo-min-es", SMALLEST);
    (mine[0].here, mine[0].address) = (true, "K7QW-MRT4-XH2P".into());
    at_home.address = mine[0].address.clone();
    let place = r"C:\Users\Leo\Documents\Nekoyobu\Somente os de verdade";
    at_home.lives[0].folder = Some(place.into());
    at_home.folder = Some(place.into());
    for (name, t, size) in [("hospedar-pasta", pt, USUAL), ("hospedar-pasta-min-es", es, SMALLEST)]
    {
        let hub = hub_view(t, &mine, &at_home);
        let ask = hub.dialog(HubDialog::Host, None);
        photo(
            name,
            size != SMALLEST,
            size,
            iced::widget::stack![hub.view(HubPage::Manage(0)), ask].into(),
        );
    }
    at_home.lives[0].state.approval = Some(false);
    at_home.arranging = Some(0);
    view(pt, &mine, &at_home, HubPage::Talk(0), "canais-soltos", USUAL);
    view(es, &mine, &at_home, HubPage::Manage(0), "porta-aberta-min-es", Size::new(840.0, 2400.0));
    view(pt, &mine, &at_home, HubPage::Manage(0), "hospedar-aqui", Size::new(1280.0, 1000.0));
    (mine[1].address, mine[1].seen) = (address, Default::default());
    at_home.lives[1].state.is_silent = true;
    view(pt, &mine, &at_home, HubPage::Talk(1), "hospedar-ninguem", USUAL);
    view(es, &mine, &at_home, HubPage::Talk(1), "hospedar-ninguem-min-es", SMALLEST);
    // Quem chega sem ser conhecido, e uma sala salva que outra pessoa abriu.
    let doubts = |t: &'static Texts| {
        let id = "K7QW-MRT4-XH2P";
        let (who, code) = ((t.room.wants_in)("Leo"), (t.room.their_code)(id));
        let words = format!("{who}\n{}\n{code}", t.room.namesake);
        vec![
            Toast::new(|c| c.warning, words)
                .icon(super::icons::Icon::Enter)
                .action(t.room.refuse, Kind::Secondary, Message::DismissNotice)
                .action(t.room.accept, Kind::Primary, Message::DismissNotice),
            Toast::new(|c| c.warning, (t.room.strange_host)("Leo", id))
                .icon(super::icons::Icon::Shield)
                .action(t.room.stay_out, Kind::Secondary, Message::DismissNotice)
                .action(t.room.enter_anyway, Kind::Primary, Message::DismissNotice),
        ]
    };
    let view = iced::widget::stack![home(pt).view()].push(toast::view(doubts(pt), &[]));
    photo("desconhecidos", true, USUAL, view.into());
    let small = Home { dark: false, ..home(es) }.view();
    let view = iced::widget::stack![small].push(toast::view(doubts(es), &[]));
    photo("desconhecidos-min-es", false, SMALLEST, view.into());
    let mut some_people = room(3);
    some_people.people[2].unproven = true;
    let checked = [nekoyobu_storage::KnownPerson {
        key: PublicKey([0; 32]).to_string(),
        checked: true,
        ..Default::default()
    }];
    let list =
        CallView { side: Some(Side::People), known: &checked, ..call(pt, &some_people, &[]) };
    photo("participantes-codigo", true, Size::new(1280.0, 1000.0), list.view());
    let (mut held, mut offered) = files_chat();
    held.lines.truncate(1);
    held.lines[0].files[0].name = "print.png".into();
    held.lines[0].files[0].size = 2_400_000;
    offered.truncate(1);
    offered[0].state = TransferState::Offered;
    let sharing = Snapshot { transfers: offered, ..room(2) };
    let view = CallView { side: Some(Side::Chat), chat: &held, ..call(pt, &sharing, &[]) };
    photo("imagem-de-desconhecido", true, USUAL, view.view());
    // Respostas, fixadas, enquete, denúncias e sons.
    let (servers, mut lively) = lively_hub();
    lively.page = Some(HubPage::Talk(0));
    lively.reason = "Está me ofendendo desde ontem.".into();
    let options = ["Dust 2", "Mirage", "Nuke", ""].map(str::to_owned).to_vec();
    lively.poll = crate::app::extra::Draft { question: "Que mapa?".into(), options, many: false };
    // Uma denúncia, em um servidor que junta o contexto.
    let mut accusing = lively_hub().1;
    accusing.lives[0].state.rules =
        Some(nekoyobu_hub::Rules { justice: Some(String::new()), ..Default::default() });
    (accusing.page, accusing.marked) = (lively.page, vec![1]);
    let shown = |t, dark, hubs| {
        let view = hub_view(t, &servers, hubs);
        HubView { home: Home { dark, ..view.home }, ..view }
    };
    photo("conversa", true, USUAL, shown(pt, true, &lively).view(HubPage::Talk(0)));
    photo("conversa-min-es", false, SMALLEST, shown(es, false, &lively).view(HubPage::Talk(0)));
    for (name, all) in
        [("conversa-voz-recolhida", vec![1]), ("conversa-vozes-recolhidas", vec![1, 2])]
    {
        let mut some = servers.clone();
        some[0].shut = all;
        let view = hub_view(pt, &some, &lively);
        let view = HubView { home: Home { dark: true, ..view.home }, ..view };
        photo(name, true, USUAL, view.view(HubPage::Talk(0)));
    }
    // Um robô e as pessoas: os comandos em azul, a música com o desenho dela, e os meus à direita.
    let (_, mut radio) = lively_hub();
    radio.page = Some(HubPage::Talk(0));
    let live = &mut radio.lives[0];
    for member in live.state.members.iter_mut().filter(|it| it.key == PublicKey([2; 32])) {
        (member.name, member.bot) = ("Utaneko".into(), true);
    }
    let all = &mut live.state.pages.get_mut(&1).unwrap().all;
    let first = nekoyobu_hub::Said { reactions: Vec::new(), quoted: None, ..all[1].clone() };
    all.clear();
    let on = pt.radio.on;
    for (id, (key, text)) in (20..).zip([
        (2, on),
        (1, "!joingroup"),
        (1, "!tocar whistle flo rida"),
        (2, "♪ **Whistle** · Flo Rida"),
        (3, "!tocar californication"),
        (2, "Na fila, em 1º: **Californication · Red Hot Chili Peppers**"),
        (2, "Pular esta música? 1 de 2 votos. Escreva **!pular** para votar."),
        (2, "Música pulada."),
        (2, "♪ **Californication** · Red Hot Chili Peppers"),
        (1, "!radio"),
        (1, "oi"),
    ]) {
        let mut next = first.clone();
        (next.id, next.author, next.post.reply) = (id, PublicKey([key; 32]), None);
        next.post.text = text.into();
        next.post.at += id.unsigned_abs() * 1000;
        all.push(next);
    }
    live.state.version += 1;
    live.arrange(Some(PublicKey([1; 32])));
    let tall = Size::new(1100.0, 860.0);
    photo("conversa-radio", true, tall, shown(pt, true, &radio).view(HubPage::Talk(0)));
    photo("conversa-radio-clara", false, tall, shown(es, false, &radio).view(HubPage::Talk(0)));
    let mut beside = simulate(shown(pt, true, &radio).view(HubPage::Talk(0)), tall);
    beside.point_at(iced::Point::new(700.0, 640.0));
    let shot = beside.snapshot(&theme::new(Tone::Dark)).unwrap();
    assert!(
        !wanted("conversa-radio-mouse")
            || shot.matches_image(folder.join("conversa-radio-mouse")).unwrap()
    );
    drop(beside);
    // O que alguém diz de uma vez fica junto: o nome só no começo, e as marcas ao lado.
    let (_, mut quick) = lively_hub();
    quick.page = Some(HubPage::Talk(0));
    let live = &mut quick.lives[0];
    let all = &mut live.state.pages.get_mut(&1).unwrap().all;
    all.drain(..2);
    let first = all[0].clone();
    for (id, text) in (10..).zip(["Um", "Dois, com **força**", "Três", "Outra, bem depois"]) {
        let mut next = first.clone();
        (next.id, next.post.reply, next.quoted) = (id, None, None);
        next.post.text = text.into();
        next.post.at += if id == 13 { 600_000 } else { 1000 };
        next.pinned = id == 11;
        all.insert(usize::try_from(id - 9).unwrap(), next);
    }
    live.state.version += 1;
    live.arrange(Some(PublicKey([1; 32])));
    photo("conversa-seguidas", true, USUAL, shown(pt, true, &quick).view(HubPage::Talk(0)));
    let mut hovered = simulate(shown(pt, true, &lively).view(HubPage::Talk(0)), USUAL);
    hovered.point_at(iced::Point::new(500.0, 520.0));
    let shot = hovered.snapshot(&theme::new(Tone::Dark)).unwrap();
    assert!(
        !wanted("conversa-mouse") || shot.matches_image(folder.join("conversa-mouse")).unwrap()
    );
    drop(hovered);
    let (title, items) = shown(pt, true, &lively).said_options(2).unwrap();
    let at = Some(iced::Point::new(620.0, 300.0));
    let menu = super::menu::view(title, items, at, USUAL);
    let below = shown(pt, true, &lively).view(HubPage::Talk(0));
    photo("conversa-menu", true, USUAL, iced::widget::stack![below, menu].into());
    for (name, dialog) in [
        ("conversa-fixadas", HubDialog::Pins),
        ("conversa-sala-nova", HubDialog::OpenRoom),
        ("conversa-enquete-nova", HubDialog::Poll),
        ("conversa-denunciar", HubDialog::Report(1)),
    ] {
        for (name, t, dark, size) in
            [(name.to_owned(), pt, true, USUAL), (format!("{name}-min-es"), es, false, SMALLEST)]
        {
            let is_report = matches!(dialog, HubDialog::Report(_));
            let view = shown(t, dark, if is_report { &accusing } else { &lively });
            let layers =
                iced::widget::stack![view.view(HubPage::Talk(0)), view.dialog(dialog, None)];
            photo(&name, dark, size, layers.into());
        }
    }
    let (deskers, desk) = desk_hub();
    for (name, me) in [("atendimento", 1), ("atendimento-membro", 2)] {
        let view = hub_view(pt, &deskers, &desk);
        let view = HubView { me: Some(PublicKey([me; 32])), ..view };
        photo(name, true, USUAL, view.view(HubPage::Talk(0)));
    }
    let view = hub_view(es, &deskers, &desk);
    photo("atendimento-min-es", false, SMALLEST, view.view(HubPage::Talk(0)));
    let mut kinds = desk_hub().1;
    opened(&mut kinds, &deskers, crate::app::Section::Channels);
    let view = hub_view(pt, &deskers, &kinds).view(HubPage::Manage(0));
    photo("atendimento-tipo", true, USUAL, view);
    use crate::app::picker;
    let recent = ["🔥", "💀", "🫡"].map(str::to_owned);
    let all = stickers();
    for (name, page, group, typed) in [
        ("emojis", picker::Page::Emojis, None, ""),
        ("emojis-gestos", picker::Page::Emojis, Some(1), ""),
        ("emojis-busca", picker::Page::Emojis, None, "coraç"),
        ("stickers", picker::Page::Stickers, None, ""),
    ] {
        for (name, t, dark, size) in
            [(name.to_owned(), pt, true, USUAL), (format!("{name}-min-es"), es, false, SMALLEST)]
        {
            let (wish, typed) = (super::menu::Wish::Room, typed.to_owned());
            let at = Some(iced::Point::new(size.width - 90.0, size.height - 30.0));
            let picker = picker::Picker { wish, at, page, typed, group };
            let view = super::picker::view(t, &picker, &recent, Some(&all), size);
            let below = shown(t, dark, &lively).view(HubPage::Talk(0));
            photo(&name, dark, size, iced::widget::stack![below, view].into());
        }
    }
    let tall = Size::new(1264.0, 1500.0);
    photo("conversa-gerenciar", true, tall, shown(pt, true, &lively).view(HubPage::Manage(0)));
    let (sorted, mut grouped) = sorted_hub();
    grouped.page = Some(HubPage::Talk(0));
    photo("categorias", true, USUAL, hub_view(pt, &sorted, &grouped).view(HubPage::Talk(0)));
    grouped.category_name = "Counter-Strike".into();
    opened(&mut grouped, &sorted, crate::app::Section::Channels);
    grouped.managing.rooms = crate::app::Rooms::Categories;
    grouped.page = Some(HubPage::Manage(0));
    let page = hub_view(pt, &sorted, &grouped);
    photo("categorias-gerenciar", true, USUAL, page.view(HubPage::Manage(0)));
    let dialog = page.dialog(HubDialog::Category(1), None);
    let layers = iced::widget::stack![page.view(HubPage::Manage(0)), dialog];
    photo("categorias-editar", true, USUAL, layers.into());
    let page = hub_view(es, &sorted, &grouped);
    let dialog = page.dialog(HubDialog::Category(1), None);
    let layers = iced::widget::stack![page.view(HubPage::Manage(0)), dialog];
    photo("categorias-editar-min-es", false, SMALLEST, layers.into());
    grouped.page = Some(HubPage::Talk(0));
    grouped.arranging = Some(0);
    photo("categorias-ordem", true, USUAL, hub_view(pt, &sorted, &grouped).view(HubPage::Talk(0)));
    // Texto e voz misturados, com e sem os canais soltos.
    let (plain, mut mixed) = hub(nekoyobu_hub::Role::Owner);
    mixed.page = Some(HubPage::Talk(0));
    let state = &mut mixed.lives[0].state;
    let mut order = state.line_up();
    let voice = order.pop().unwrap();
    order.insert(1, voice);
    state.rooms = Some(order);
    state.approval = Some(true);
    photo("canais-misturados", true, USUAL, hub_view(pt, &plain, &mixed).view(HubPage::Talk(0)));
    mixed.arranging = Some(0);
    let page = hub_view(es, &plain, &mixed).view(HubPage::Talk(0));
    photo("canais-misturados-soltos-min-es", false, SMALLEST, page);
    // Backup, já ligado, e trazer um de volta.
    let (mut hosted, mut keeping) = hub(nekoyobu_hub::Role::Owner);
    hosted[0].here = true;
    keeping.page = Some(HubPage::Manage(0));
    keeping.backup = nekoyobu_storage::SavedBackup {
        folder: "C:/Users/Gabriel/OneDrive/Backup Toca dos gatos".into(),
        code: "K7QWM-RT4XH-2PZN8-CWE3R-TY5UJ".into(),
        locked: true,
        ..Default::default()
    };
    keeping.backup_status = Some(nekoyobu_server::backup::Status {
        last: Some(1_790_000_000),
        is_busy: false,
        trouble: None,
    });
    keeping.restoring = crate::app::backup::Restoring {
        folder: Some("D:/Backup Toca dos gatos".into()),
        copies: vec![1_790_000_000, 1_789_900_000],
        picked: Some(1_790_000_000),
        ..Default::default()
    };
    for (name, dialog) in [("backup", HubDialog::Backup), ("backup-volta", HubDialog::Restore)] {
        for (name, t, dark, size) in
            [(name.to_owned(), pt, true, USUAL), (format!("{name}-min-es"), es, false, SMALLEST)]
        {
            let view = hub_view(t, &hosted, &keeping);
            let layers =
                iced::widget::stack![view.view(HubPage::Manage(0)), view.dialog(dialog, None)];
            photo(&name, dark, size, layers.into());
        }
    }
    let create = hub_view(pt, &hosted, &keeping).dialog(HubDialog::Create, None);
    photo("backup-criar", true, USUAL, create);
    // Os sons do grupo, ao lado da chamada.
    let mut sounding = call(pt, &full, &speaking);
    sounding.home = Home { hubs: &lively, servers: &servers, ..sounding.home };
    photo("voz-sons", true, USUAL, CallView { side: Some(Side::Sounds), ..sounding }.view());
    let (_, mut silent) = lively_hub();
    silent.lives[0].state.sounds.clear();
    let mut empty = call(es, &some, &speaking);
    empty.home = Home { hubs: &silent, servers: &servers, ..empty.home };
    photo(
        "voz-sons-min-es",
        false,
        SMALLEST,
        CallView { side: Some(Side::Sounds), ..empty }.view(),
    );
    // Mensagens de voz: a de outra pessoa, a minha e uma sendo gravada.
    let (mut spoken, mut kept) = files_chat();
    spoken.lines.truncate(3);
    let names = ["audio-20261225-130512-12s.ogg", "musica da turma.ogg", "print.png"];
    for (line, name) in spoken.lines.iter_mut().zip(names) {
        line.files[0].name = name.into();
        line.files[0].size = 96_000;
        line.files[0].id.owner = Some(PeerId(9));
    }
    kept.truncate(3);
    for it in &mut kept {
        (it.state, it.id.owner) = (TransferState::Kept, Some(PeerId(9)));
    }
    let tone = nekoyobu_audio::note::pack(&vec![0.1; 48_000 * 12]).unwrap();
    let tone = nekoyobu_audio::note::Sound::read(&tone).unwrap();
    let heard = crate::film::Showing::start_audio(spoken.lines[1].files[0].id, tone, None, 0);
    heard.go_to(0.4);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let talking = Snapshot { transfers: kept, ..room(2) };
    let showing = Some(&heard);
    let view = call(pt, &talking, &[]);
    let view = CallView { side: Some(Side::Chat), chat: &spoken, showing, ..view };
    photo("voz-no-chat", true, USUAL, view.view());
    let mut glued = Chat::default();
    glued.lines.clone_from(&spoken.lines);
    glued.lines[0].files.clear();
    glued.lines[0].text = "bora hoje 🔥 às nove 😂".into();
    glued.lines[1].files.clear();
    glued.lines[1].text = "💀🫡".into();
    glued.lines[2].text.clear();
    glued.lines[2].files[0].name = "sticker-1.png".into();
    glued.lines[2].files[0].picture = Some(stickers()[1].picture.clone());
    let view = call(pt, &talking, &[]);
    let view = CallView { side: Some(Side::Chat), chat: &glued, showing: None, ..view };
    photo("figura-no-chat", true, USUAL, view.view());
    let recorder = nekoyobu_audio::note::Recorder::start(None, |_| {}).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    spoken.recorder = Some(recorder);
    let view = CallView { side: Some(Side::Chat), chat: &spoken, ..call(es, &talking, &[]) };
    photo("voz-gravando-min-es", false, SMALLEST, view.view());
    drop(spoken);
    lively.lives[0].talk.chat.recorder = nekoyobu_audio::note::Recorder::start(None, |_| {}).ok();
    std::thread::sleep(std::time::Duration::from_millis(1200));
    photo(
        "voz-gravando-servidor",
        true,
        USUAL,
        hub_view(pt, &servers, &lively).view(HubPage::Talk(0)),
    );
    lively.lives[0].talk.chat.recorder = None;
    let (servers, hubs) = hub(nekoyobu_hub::Role::Owner);
    let view = |t, page| hub_view(t, &servers, &hubs).view(page);
    photo("servidor", true, USUAL, view(pt, HubPage::Talk(0)));
    photo("grande-servidor", true, Size::new(2048.0, 1100.0), view(pt, HubPage::Talk(0)));
    // Alguém me marcou aqui e em outro canal, e um terceiro está silenciado.
    let (mut listed, mut marked) = hub(nekoyobu_hub::Role::Member);
    {
        let live = &mut marked.lives[0];
        let pages = live.state.pages.get_mut(&1).unwrap();
        pages.all[2].post.text =
            "@Gabriel, leva a @Leo também? O mapa é https://exemplo.com".into();
        let mut other = pages.clone();
        other.all.iter_mut().for_each(|said| said.post.channel = 2);
        live.state.pages.insert(2, other);
        live.state.channels[2].last = 5;
        live.state.version += 1;
        live.arrange(Some(PublicKey([1; 32])));
        live.talk.chat.draft.set("bora @");
        listed[0].quiet.insert("3".into(), u64::MAX);
    }
    photo("servidor-marcas", true, USUAL, hub_view(pt, &listed, &marked).view(HubPage::Talk(0)));
    let light = hub_view(es, &listed, &marked);
    let light = HubView { home: Home { dark: false, ..light.home }, ..light };
    photo("servidor-marcas-min-es", false, SMALLEST, light.view(HubPage::Talk(0)));
    let (title, items) = light.sign_options(0, nekoyobu_hub::Sign::Text(2)).unwrap();
    assert!(matches!(items[..], [Item::More(_, Target::QuietChannel(0, 2))]), "só o silenciar");
    let at = Some(iced::Point::new(420.0, 260.0));
    let menu = super::menu::view(title, items, at, SMALLEST);
    let below = light.view(HubPage::Talk(0));
    let (_, mut moods) = hub(nekoyobu_hub::Role::Member);
    let state = &mut moods.lives[0].state;
    state.grades = vec![nekoyobu_hub::Grade {
        id: 1,
        name: "Moderador".into(),
        color: 3,
        powers: Vec::new(),
        apart: None,
    }];
    let looks = [(Mood::Online, ""), (Mood::Away, "volto às nove"), (Mood::Busy, "")];
    for (member, (mood, phrase)) in state.members.iter_mut().zip(looks) {
        (member.mood, member.phrase, member.online) = (mood, phrase.into(), true);
        member.grades = vec![1];
    }
    let robot = nekoyobu_hub::Member {
        key: PublicKey([8; 32]),
        name: "Robô da toca".into(),
        bot: true,
        grades: Vec::new(),
        ..state.members[0].clone()
    };
    state.members.push(nekoyobu_hub::Member { role: nekoyobu_hub::Role::Member, ..robot });
    for (name, t, dark, size) in
        [("membros-status", pt, true, USUAL), ("membros-status-min-es", es, false, SMALLEST)]
    {
        moods.friends = false;
        photo(name, dark, size, hub_view(t, &servers, &moods).view(HubPage::Talk(0)));
    }
    {
        let (_, mut newest) = newest_hub();
        newest.page = Some(HubPage::Manage(0));
        newest.more.bot = "DJ da toca".into();
        photo(
            "novo-gerenciar",
            true,
            Size::new(1500.0, 1700.0),
            hub_view(pt, &servers, &newest).view(HubPage::Manage(0)),
        );
        for (name, dialog) in [
            ("novo-convite", HubDialog::Invite),
            ("novo-bot", HubDialog::Bot),
            ("novo-apelido", HubDialog::Nick(0, PublicKey([2; 32]))),
        ] {
            for (t, dark, size, end) in [(pt, true, USUAL, ""), (es, false, SMALLEST, "-min-es")] {
                let view = hub_view(t, &servers, &newest).dialog(dialog, None);
                let layers = iced::widget::stack![
                    hub_view(t, &servers, &newest).view(HubPage::Manage(0)),
                    view
                ];
                photo(&format!("{name}{end}"), dark, size, layers.into());
            }
        }
        newest.more.made = Some(nekoyobu_hub::BotKey {
            address: "turma.exemplo.com".into(),
            server: PublicKey([9; 32]),
            seed: [7; 32],
        });
        let view = hub_view(pt, &servers, &newest).dialog(HubDialog::Bot, None);
        photo(
            "novo-bot-chave",
            true,
            USUAL,
            iced::widget::stack![hub_view(pt, &servers, &newest).view(HubPage::Manage(0)), view]
                .into(),
        );
        let texts = [
            "**Sábado às nove**, e *sem atraso*! O mapa é `de_nuke`.",
            "O final do filme: ||o mordomo **era** o vilão|| quem diria",
            "Rode assim:\n```\nnekoyobu-servidor bot chave -- python dj.py\nsegunda linha\n```\ne pronto, @Leozinho",
        ];
        let live = &mut newest.lives[0];
        let all = &mut live.state.pages.get_mut(&1).unwrap().all;
        all.truncate(3);
        for (said, text) in all.iter_mut().zip(texts) {
            (said.post.text, said.post.files) = (text.into(), Vec::new());
            (said.edit, said.reactions) = (None, Vec::new());
        }
        live.state.version += 1;
        live.arrange(Some(PublicKey([1; 32])));
        newest.page = Some(HubPage::Talk(0));
        let chat = |t, hubs| hub_view(t, &servers, hubs).view(HubPage::Talk(0));
        photo("novo-estilos", true, USUAL, chat(pt, &newest));
        photo("novo-estilos-min-es", false, SMALLEST, chat(es, &newest));
    }
    photo("servidor-canal-menu", false, SMALLEST, iced::widget::stack![below, menu].into());
    photo("servidor-min-es", false, SMALLEST, view(es, HubPage::Talk(0)));
    let mut graded = hub(nekoyobu_hub::Role::Owner).1;
    {
        use nekoyobu_hub::{Access, Grade, Power};
        let state = &mut graded.lives[0].state;
        state.running = env!("CARGO_PKG_VERSION").into();
        let grade = |id, name: &str, color, powers| {
            let apart = Some(id == 1);
            Grade { id, name: name.into(), color, powers, apart }
        };
        state.grades = vec![
            grade(1, "Mesa de RPG", 0, Vec::new()),
            grade(2, "Moderação", 5, vec![Power::Messages, Power::People]),
        ];
        state.members[1].grades = vec![1, 2];
        state.members[2].grades = vec![1];
        state.channels[1].access = Some(Access::Only(vec![1]));
        state.voices[1].access = Some(Access::Only(Vec::new()));
        state.banned = vec![state.waiting[0].clone()];
        state.version += 1;
    }
    let beside = Home { servers: &servers, hubs: &graded, rooms: &saved, ..home(pt) };
    photo("inicio-faixa-min", false, SMALLEST, Home { dark: false, ..beside }.view());
    photo("servidor-cargos", true, USUAL, hub_view(pt, &servers, &graded).view(HubPage::Talk(0)));
    graded.page = Some(HubPage::Manage(0));
    graded.grade_name = "Moderação".into();
    for (name, section, dialog) in [
        ("servidor-quem-ve", crate::app::Section::Channels, HubDialog::Room(Sign::Text(2))),
        ("servidor-cargo", crate::app::Section::Grades, HubDialog::Grade(2)),
    ] {
        opened(&mut graded, &servers, section);
        graded.managing.plan = graded.lives[0].plan(Sign::Text(2));
        for (small, t, dark, size) in [("", pt, true, USUAL), ("-min-es", es, false, SMALLEST)] {
            let view = || hub_view(t, &servers, &graded);
            photo(&format!("{name}-lista{small}"), dark, size, view().view(HubPage::Manage(0)));
            let layers =
                iced::widget::stack![view().view(HubPage::Manage(0)), view().dialog(dialog, None)];
            photo(&format!("{name}{small}"), dark, size, layers.into());
        }
    }
    let there = |t| Home { servers: &servers, hubs: &hubs, mini: Some(mini(false)), ..home(t) };
    let in_call = there(pt).hub();
    photo("servidor-chamada", true, USUAL, in_call.view(HubPage::Talk(0)));
    photo("servidor-chamada-min", false, SMALLEST, in_call.view(HubPage::Talk(0)));
    let channel = room(4);
    photo("inicio-chamada", true, USUAL, there(pt).view());
    let mut shut = servers.clone();
    shut[0].shut = vec![hubs.lives[0].state.voices[0].id];
    shut[0].quiet.insert(SavedServer::WHOLE.into(), u64::MAX);
    let calm = Home { servers: &shut, hubs: &hubs, ..home(pt) };
    let (title, items) = calm.hub().server_menu(0).unwrap();
    let at = Some(iced::Point::new(120.0, 130.0));
    let menu = super::menu::view(title, items, at, USUAL);
    photo("servidor-recolhido", true, USUAL, calm.view());
    photo("servidor-menu", true, USUAL, iced::widget::stack![calm.view(), menu].into());
    let ask = there(es).hub().dialog(HubDialog::Leave(0), None);
    photo(
        "servidor-sair-min-es",
        false,
        SMALLEST,
        iced::widget::stack![there(es).view(), ask].into(),
    );
    photo("inicio-chamada-min-es", false, SMALLEST, there(es).view());
    // Três por linha, com quem não cabe contado no fim.
    let mut crowd = hub(nekoyobu_hub::Role::Member);
    let state = &mut crowd.1.lives[0].state;
    let one = state.members[1].clone();
    for number in 10..18 {
        let member = nekoyobu_hub::Member { key: PublicKey([number; 32]), ..one.clone() };
        state.members.push(member);
    }
    state.voices[1].people = state.members.iter().map(|it| it.key).collect();
    let mut third = state.voices[1].clone();
    (third.id, third.name) = (3, "uma conversa de nome comprido".into());
    third.people = vec![PublicKey([2; 32]), PublicKey([3; 32])];
    state.voices.push(third);
    let many = Home { servers: &crowd.0, hubs: &crowd.1, ..there(pt) };
    photo("inicio-grade", true, USUAL, many.view());
    // A conversa de um canal de voz ao lado da chamada, com o menu de alguém.
    let mut voiced = hub(nekoyobu_hub::Role::Owner);
    let live = &mut voiced.1.lives[0];
    live.state.running = "0.15.2".into();
    live.state.approval = Some(true);
    live.state.members[1].hushed = vec![1];
    let talk = nekoyobu_hub::Channel {
        circle: None,
        locked: None,
        id: 50,
        name: "voz".into(),
        keep_days: None,
        last: 9,
        access: None,
        slow: None,
        mode: None,
    };
    live.state.voices[0].talk = Some(talk.clone());
    live.state.voices[1].talk =
        Some(nekoyobu_hub::Channel { id: 51, name: "jogos".into(), last: 4, ..talk });
    let pages = live.state.pages.remove(&1).unwrap();
    live.state.pages.insert(50, pages);
    live.channel = Some(50);
    live.arrange(Some(PublicKey([1; 32])));
    let people = Snapshot {
        people: room(2)
            .people
            .into_iter()
            .zip([2, 3])
            .map(|(person, key)| Person { identity: Some(PublicKey([key; 32])), ..person })
            .collect(),
        ..room(2)
    };
    for (name, t, size, target) in [
        ("voz-com-chat", pt, USUAL, None),
        ("voz-com-chat-menu", pt, USUAL, Some(Target::Person(PeerId(0)))),
        ("voz-com-chat-min-es", es, SMALLEST, None),
    ] {
        let place = Some((0, 1));
        let mini = Mini { place, am_speaking: true, others: &people.people, ..mini(true) };
        let home = Home { servers: &voiced.0, hubs: &voiced.1, mini: Some(mini), ..home(t) };
        let at = Some((420.0, 180.0).into());
        let menu = target.map(|target| (Menu { target, at }, false));
        let view = CallView {
            home,
            server: Some(0),
            side: Some(crate::ui::call::Side::Chat),
            menu,
            ..call(t, &people, &[])
        };
        photo(name, size != SMALLEST, size, view.view());
    }
    // Um bot tocando ao vivo, sem ninguém compartilhar a tela.
    let song = |live, lasts| nekoyobu_hub::Music {
        voice: 1,
        by: PublicKey([2; 32]),
        title: if live { "Whistle · Flo Rida" } else { "Rádio Toca" }.into(),
        sha256: String::new(),
        size: 0,
        lasts,
        at: 0,
        live,
        next: vec!["Garota de Ipanema".into(), "Aquarela".into()],
        skips: true,
        sleeve: None,
    };
    let (mut radio, samba) = (song(true, 0), song(false, 214_000));
    let verse = |at: u64, words: &[&str]| {
        let pieces = words.iter().zip((at..).step_by(500)).map(|(it, at)| (at, (*it).to_owned()));
        nekoyobu_hub::Verse(at, at + 500 * words.len() as u64, pieces.collect())
    };
    let verses = vec![
        verse(1000, &["Uma ", "linha ", "de ", "exemplo"]),
        verse(4000, &["E ", "a ", "seguinte ", "logo ", "depois"]),
        verse(
            9000,
            &[
                "Uma ", "linha ", "que ", "não ", "caberia ", "de ", "jeito ", "nenhum ", "em ",
                "uma ", "janela ", "deste ", "tamanho ", "sem ", "andar",
            ],
        ),
    ];
    radio.sleeve = Some(Box::new(nekoyobu_hub::Sleeve { verses, ..Default::default() }));
    let cover = image::RgbaImage::from_fn(112, 112, |x, y| {
        let near = (x as f32 - 60.0).hypot(y as f32 - 50.0) < 34.0;
        if near { image::Rgba([225, 40, 90, 255]) } else { image::Rgba([235, 232, 228, 255]) }
    });
    let art = crate::app::Art {
        picture: Handle::from_rgba(112, 112, cover.into_raw()),
        tint: iced::Color::from_rgb8(225, 40, 90),
    };
    let bands = std::sync::Arc::new(nekoyobu_audio::Bands::of(std::array::from_fn(|at| {
        let at = at as f32;
        ((at * 0.9).sin().abs() * 0.8 + 0.15) * (1.0 - at / 40.0)
    })));
    let tuned = |music, at, has_verses| crate::app::Tuned {
        music,
        by: "Utaneko",
        at,
        can_stop: true,
        art: None,
        bands: None,
        has_verses,
    };
    let on_air = |at, has_verses| crate::app::Tuned {
        art: Some(&art),
        bands: Some(&bands),
        ..tuned(&radio, at, has_verses)
    };
    for (name, t, size, music) in [
        ("voz-radio", pt, USUAL, on_air(5300, true)),
        ("voz-radio-espectro", pt, USUAL, on_air(5300, false)),
        ("voz-radio-comprida", pt, Size::new(1130.0, 700.0), on_air(14_800, true)),
        ("voz-musica", pt, USUAL, tuned(&samba, 61_000, true)),
        ("voz-radio-min-es", es, SMALLEST, on_air(5300, true)),
    ] {
        let music_volume = (35, size == SMALLEST);
        let home = Home { servers: &voiced.0, hubs: &voiced.1, music_volume, ..home(t) };
        let view = CallView {
            home,
            server: Some(0),
            music: Some(music),
            dark: size != SMALLEST,
            ..call(t, &people, &[])
        };
        photo(name, size != SMALLEST, size, view.view());
    }
    // A rádio com várias pessoas: a barra embaixo, e a conversa da chamada ao lado.
    {
        let (mut mine, mut full) = hub(nekoyobu_hub::Role::Owner);
        mine[0].seen.insert("50".into(), 99);
        let live = &mut full.lives[0];
        live.state.running = env!("CARGO_PKG_VERSION").into();
        let keys = [2, 3, 4, 5].map(|it| PublicKey([it; 32]));
        let bot = PublicKey([90; 32]);
        let one = live.state.members[1].clone();
        live.state.members.retain(|it| it.key == PublicKey([1; 32]));
        for (key, name) in keys.into_iter().zip(["Leo", "Bia", "Ana Clara", "Mateus"]) {
            let member =
                nekoyobu_hub::Member { key, name: name.into(), online: true, ..one.clone() };
            live.state.members.push(member);
        }
        live.state.members.push(nekoyobu_hub::Member {
            key: bot,
            name: "Utaneko".into(),
            role: nekoyobu_hub::Role::Member,
            bot: true,
            made: true,
            online: true,
            ..one
        });
        let voice = &mut live.state.voices[0];
        voice.people = std::iter::once(PublicKey([1; 32])).chain(keys).collect();
        voice.doing.clear();
        voice.talk = Some(nekoyobu_hub::Channel {
            id: 50,
            name: "voz".into(),
            last: 40,
            ..live.state.channels[0].clone()
        });
        let mut page = live.state.pages.remove(&1).unwrap();
        let first = page.all[0].clone();
        page.all.clear();
        for (id, (key, text)) in (30..).zip([
            (PublicKey([1; 32]), "!radio"),
            (bot, pt.radio.on),
            (PublicKey([1; 32]), "!joingroup"),
            (PublicKey([1; 32]), "!tocar whistle"),
            (bot, "♪ **Whistle** · Flo Rida"),
            (keys[0], "!tocar californication"),
            (bot, "Na fila, em 1º: **Californication · Red Hot Chili Peppers**"),
            (keys[1], "boa"),
        ]) {
            let mut next = first.clone();
            (next.id, next.author, next.pinned) = (id, key, false);
            (next.post.channel, next.post.text) = (50, text.into());
            next.post.files.clear();
            next.post.at += id.unsigned_abs() * 1000;
            page.all.push(next);
        }
        live.state.pages.insert(50, page);
        live.channel = Some(50);
        live.arrange(Some(PublicKey([1; 32])));
        let people = Snapshot {
            people: room(4)
                .people
                .into_iter()
                .zip(keys)
                .map(|(person, key)| Person {
                    identity: Some(key),
                    connected: true,
                    returning: false,
                    mic_muted: false,
                    deafened: false,
                    ..person
                })
                .collect(),
            ..room(4)
        };
        let next = vec!["Californication · Red Hot Chili Peppers".into()];
        let radio = nekoyobu_hub::Music { by: bot, next, ..radio.clone() };
        let plain = nekoyobu_hub::Music { sleeve: None, ..radio.clone() };
        let only_me = Snapshot { people: Vec::new(), ..people.clone() };
        for (name, small, dark) in
            [("radio-sozinho", false, true), ("radio-sozinho-min", true, false)]
        {
            let mini = Mini { place: Some((0, 1)), others: &[], people: 1, ..mini(true) };
            let home = Home { servers: &mine, hubs: &full, mini: Some(mini), ..home(pt) };
            let music = Some(on_air(5300, true));
            let view = CallView { home, dark, server: Some(0), music, ..call(pt, &only_me, &[]) };
            let size = if small { SMALLEST } else { Size::new(1440.0, 900.0) };
            photo(name, dark, size, view.view());
        }
        for (name, dark, side) in [
            ("radio-na-chamada", true, Some(Side::Chat)),
            ("radio-na-chamada-clara", false, Some(Side::Chat)),
            ("radio-na-chamada-sem-chat", true, None),
        ] {
            let mini =
                Mini { place: Some((0, 1)), others: &people.people, people: 5, ..mini(true) };
            let home = Home {
                servers: &mine,
                hubs: &full,
                mini: Some(mini),
                music_volume: (35, false),
                ..home(pt)
            };
            let view = CallView {
                home,
                dark,
                server: Some(0),
                side,
                music: Some(crate::app::Tuned {
                    music: if side.is_some() { &radio } else { &plain },
                    by: "Utaneko",
                    ..on_air(5300, true)
                }),
                ..call(pt, &people, &[PeerId(0)])
            };
            photo(name, dark, Size::new(1440.0, 900.0), view.view());
        }
    }
    // O que cada um vê: dono, administração, quem tem um cargo que cuida de algo, e membro.
    {
        use nekoyobu_hub::{Grade, Power, Role};
        for (name, role, has_grade) in [
            ("papel-dono", Role::Owner, false),
            ("papel-administracao", Role::Admin, false),
            ("papel-cargo", Role::Member, true),
            ("papel-membro", Role::Member, false),
        ] {
            let (mine, mut all) = hub(role);
            let state = &mut all.lives[0].state;
            (state.running, state.is_newest) = (env!("CARGO_PKG_VERSION").into(), true);
            state.rules = Some(nekoyobu_hub::Rules { radio: Some(0), ..Default::default() });
            if has_grade {
                state.grades = vec![Grade {
                    id: 1,
                    name: "Moderação".into(),
                    color: 3,
                    powers: vec![Power::Messages, Power::Channels],
                    apart: None,
                }];
                state.members.iter_mut().find(|it| it.key == PublicKey([1; 32])).unwrap().grades =
                    vec![1];
            }
            all.page = Some(HubPage::Manage(0));
            opened(&mut all, &mine, crate::app::Section::Overview);
            photo(name, true, USUAL, hub_view(pt, &mine, &all).view(HubPage::Manage(0)));
            photo(
                &format!("{name}-conversa"),
                true,
                USUAL,
                hub_view(pt, &mine, &all).view(HubPage::Talk(0)),
            );
            let home = Home { servers: &mine, hubs: &all, ..home(es) };
            let view = CallView { home, server: Some(0), dark: false, ..call(es, &people, &[]) };
            photo(&format!("{name}-chamada-min-es"), false, SMALLEST, view.view());
        }
    }
    voiced.1.page = Some(HubPage::Talk(0));
    let members = hub_view(pt, &voiced.0, &voiced.1);
    let items = members.member_options(0, PublicKey([2; 32]));
    let items = std::iter::once(Item::Profile(PublicKey([2; 32]))).chain(items).collect();
    let menu = crate::ui::menu::view("Leo".into(), items, Some((1000.0, 200.0).into()), USUAL);
    let page = members.view(HubPage::Talk(0));
    photo("servidor-membro-menu", true, USUAL, iced::widget::stack![page, menu].into());
    let ban = members.dialog(HubDialog::Ban(0, PublicKey([2; 32])), None);
    let page = members.view(HubPage::Talk(0));
    photo("servidor-banir", true, USUAL, iced::widget::stack![page, ban].into());
    let (title, items) = members.carry_list(0, PublicKey([2; 32])).unwrap();
    let menu = crate::ui::menu::view(title, items, Some((160.0, 290.0).into()), USUAL);
    let page = members.view(HubPage::Talk(0));
    photo("servidor-mover-para", true, USUAL, iced::widget::stack![page, menu].into());
    let live = members.dialog(HubDialog::CarryLive(0, PublicKey([2; 32]), 2), None);
    let page = members.view(HubPage::Talk(0));
    photo("servidor-mover-transmitindo", true, USUAL, iced::widget::stack![page, live].into());
    // Em uma chamada, entrar em outra pergunta antes.
    for (name, t, dark, size) in
        [("trocar-chamada", pt, true, USUAL), ("trocar-chamada-min-es", es, false, SMALLEST)]
    {
        let (servers, mut hubs) = hub(nekoyobu_hub::Role::Member);
        hubs.going = Some(crate::app::Going::named("Counter-Strike"));
        let home =
            Home { servers: &servers, hubs: &hubs, mini: Some(mini(false)), dark, ..home(t) };
        let ask = home.hub().dialog(HubDialog::Switch, None);
        photo(name, dark, size, iced::widget::stack![home.view(), ask].into());
    }
    // Segurança: o que se liga, o código, as senhas de reserva e o registro.
    let mut staff = hub(nekoyobu_hub::Role::Owner);
    staff.1.page = Some(HubPage::Manage(0));
    let state = &mut staff.1.lives[0].state;
    let rules = nekoyobu_hub::Rules {
        relay: true,
        hidden: true,
        strict: false,
        guarded: false,
        radio: Some(0),
        adult_for: Some(vec![1]),
        arrivals: Some(1),
        age: Some(7),
        share: Some(50),
        previews: Some(true),
        screens: Some(nekoyobu_hub::Ceiling { height: 2160, fps: 90 }),
        offered: nekoyobu_hub::Ceiling::ALL.to_vec(),
        ..Default::default()
    };
    (state.running, state.rules) = (env!("CARGO_PKG_VERSION").into(), Some(rules));
    state.members[1].guarded = true;
    state.members[2].bot = true;
    for (channel, slow) in state.channels.iter_mut().zip([0, 30, 300]) {
        channel.slow = Some(slow);
    }
    let named =
        |key: u8, name: &str| nekoyobu_hub::Named { key: PublicKey([key; 32]), name: name.into() };
    let deeds = {
        use nekoyobu_hub::Deed;
        let (leo, duda) = (named(2, "Leo"), named(4, "Duda"));
        [
            Deed::Approval { on: true },
            Deed::Slowed { place: "# jogos".into(), seconds: 30 },
            Deed::Deleted { who: leo.clone(), place: "# geral".into() },
            Deed::Hushed { who: duda.clone(), place: None, on: true },
            Deed::Granted { who: leo.clone(), grades: vec!["Moderação".into(), "Jogos".into()] },
            Deed::ChannelRenamed { from: "# bagunça".into(), to: "# memes".into() },
            Deed::Admitted { who: duda },
            Deed::Role { who: leo, role: nekoyobu_hub::Role::Admin },
            Deed::NewDevice,
        ]
    };
    let log = deeds.into_iter().enumerate().map(|(at, deed)| nekoyobu_hub::Record {
        id: 100 - at as i64,
        at: 1_790_000_000_000 - at as u64 * 3_700_000,
        by: if at % 3 == 2 { named(2, "Leo") } else { named(1, "Gabriel") },
        deed,
    });
    state.log = Some((log.collect(), true));
    opened(&mut staff.1, &staff.0, crate::app::Section::Safety);
    photo(
        "seguranca-gerenciar",
        true,
        USUAL,
        hub_view(pt, &staff.0, &staff.1).view(HubPage::Manage(0)),
    );
    photo(
        "seguranca-gerenciar-min-es",
        false,
        SMALLEST,
        hub_view(es, &staff.0, &staff.1).view(HubPage::Manage(0)),
    );
    let tall = Size::new(840.0, 1400.0);
    let page = hub_view(es, &staff.0, &staff.1).view(HubPage::Manage(0));
    photo("seguranca-gerenciar-alta-es", false, tall, page);
    let above = |name: &str, dark, size, t, hubs: &Hubs, dialog| {
        let view = hub_view(t, &staff.0, hubs);
        let layers = iced::widget::stack![view.view(HubPage::Manage(0)), view.dialog(dialog, None)];
        photo(name, dark, size, layers.into());
    };
    above("seguranca-registro", true, USUAL, pt, &staff.1, HubDialog::Log);
    above("seguranca-registro-min-es", false, SMALLEST, es, &staff.1, HubDialog::Log);
    let guard: nekoyobu_hub::Guard = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".parse().unwrap();
    let drawn = iced::widget::qr_code::Data::new(guard.link("Toca dos gatos")).unwrap();
    staff.1.guarding = Some(crate::app::Guarding { guard, picture: drawn });
    above("seguranca-ligar", true, USUAL, pt, &staff.1, HubDialog::Guard);
    above("seguranca-ligar-min-es", false, SMALLEST, es, &staff.1, HubDialog::Guard);
    staff.1.lives[0].state.spare = (1..=8).map(|at| format!("K{at}QW-MR{at}T")).collect();
    above("seguranca-reserva", true, USUAL, pt, &staff.1, HubDialog::Guard);
    staff.1.lives[0].state.phase = nekoyobu_hub::Phase::Guarded;
    staff.1.lives[0].state.channels.clear();
    photo("seguranca-codigo", true, USUAL, hub_view(pt, &staff.0, &staff.1).view(HubPage::Talk(0)));
    let delete = members.dialog(HubDialog::Delete(2), None);
    let page = members.view(HubPage::Talk(0));
    photo("servidor-apagar", true, USUAL, iced::widget::stack![page, delete].into());
    let edit = |text: &str| nekoyobu_hub::Edit {
        at: 1_790_000_900_000,
        text: text.into(),
        signature: String::new(),
    };
    let mut changed = hub(nekoyobu_hub::Role::Admin);
    changed.1.page = Some(HubPage::Talk(0));
    let live = &mut changed.1.lives[0];
    live.state.running = "0.15.3".into();
    let said = live.state.pages.get_mut(&1).unwrap().all.iter_mut().find(|it| it.id == 2);
    said.unwrap().edit = Some(edit("Boa! Domingo às nove, então?"));
    live.state.edits = Some((2, vec![edit("Boa! Domingo às nove, então?")]));
    live.state.version += 1;
    live.arrange(Some(PublicKey([1; 32])));
    live.rewrite_for_photo(2);
    let old = hub_view(pt, &changed.0, &changed.1);
    let edits = old.dialog(HubDialog::Edits(2), None);
    let page = old.view(HubPage::Talk(0));
    photo("servidor-versoes", true, USUAL, iced::widget::stack![page, edits].into());
    photo("servidor-editando", true, USUAL, old.view(HubPage::Talk(0)));
    photo("ligacao-direta", true, USUAL, super::safety::direct(pt, true, None));
    photo("confiar", true, USUAL, super::safety::trust(pt, "Bia Nunes", None));
    photo("confiar-min-es", false, SMALLEST, super::safety::trust(es, "Bia Nunes", None));
    photo("ligacao-direta-min-es", false, SMALLEST, super::safety::direct(es, false, None));
    {
        let (servers, mut hubs) = lively_hub();
        hubs.page = Some(HubPage::Talk(0));
        let all: Vec<_> = hubs.lives[0].state.pages[&1].all.iter().map(|it| it.id).collect();
        hubs.lives[0].picked = Some(all.iter().rev().skip(1).step_by(2).copied().collect());
        let view = hub_view(pt, &servers, &hubs);
        photo("conversa-escolher", true, USUAL, view.view(HubPage::Talk(0)));
        // Com o mouse em uma que ainda não foi escolhida.
        if wanted("conversa-escolher-mouse") {
            let mut screen = simulate(view.view(HubPage::Talk(0)), USUAL);
            let position = iced::Point::new(620.0, 290.0);
            screen.point_at(position);
            let moved = iced::mouse::Event::CursorMoved { position };
            let _ = screen.simulate([iced::Event::Mouse(moved)]);
            let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
            assert!(shot.matches_image(folder.join("conversa-escolher-mouse")).unwrap());
        }
        photo(
            "conversa-escolher-larga",
            false,
            Size::new(1900.0, 980.0),
            view.view(HubPage::Talk(0)),
        );
        let layers = iced::widget::stack![
            view.view(HubPage::Talk(0)),
            view.dialog(HubDialog::DeletePicked, None)
        ];
        photo("conversa-escolher-apagar", true, USUAL, layers.into());
        hubs.lives[0].picked = None;
        if wanted("adultos") || wanted("espaco") {
            use nekoyobu_hub::{Limits, Sign, Space};
            let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
            let state = &mut hubs.lives[0].state;
            let (text, voice) = (state.channels[0].id, state.voices[0].id);
            let limits = Limits { file: 100 << 20, total: 20 << 30, used: 3 << 30 };
            let most = Limits { file: 243 << 30, total: 243 << 30, used: 0 };
            state.limits = Some(limits);
            state.running = env!("CARGO_PKG_VERSION").into();
            state.rules = Some(nekoyobu_hub::Rules {
                adult: Some(vec![Sign::Text(text), Sign::Voice(voice)]),
                space: Some(Space { limits, most: Some(most), free: Some(240 << 30) }),
                ..Default::default()
            });
            let page = HubPage::Talk(0);
            photo("adultos", true, USUAL, hub_view(pt, &servers, &hubs).view(page));
            photo("adultos-min-es", false, SMALLEST, hub_view(es, &servers, &hubs).view(page));
            hubs.dialog = Some(HubDialog::Adult(0, Sign::Voice(voice), voice));
            let view = hub_view(pt, &servers, &hubs);
            let ask = view.dialog(HubDialog::Adult(0, Sign::Voice(voice), voice), None);
            photo("adultos-voz", true, USUAL, iced::widget::stack![view.view(page), ask].into());
            hubs.dialog = None;
            {
                fn one<'a>(
                    view: super::hubs::HubView<'a>,
                    of: Sign,
                    voice: Option<i64>,
                    width: f32,
                    is_low: bool,
                ) -> iced::Element<'a, Message> {
                    view.age_card((0, of), voice, width, is_low)
                }
                let view = |t| hub_view(t, &servers, &hubs);
                let text = Sign::Text(text);
                let all = iced::widget::column![
                    iced::widget::row![
                        one(view(pt), text, None, 514.0, false),
                        one(view(pt), Sign::Voice(voice), Some(voice), 514.0, false),
                        one(view(pt), text, None, 338.0, false),
                    ]
                    .spacing(20),
                    iced::widget::row![
                        one(view(es), Sign::Server, None, 514.0, false),
                        one(view(pt), Sign::Server, Some(voice), 514.0, false),
                        one(view(pt), text, None, 514.0, true),
                    ]
                    .spacing(20),
                ];
                let all = iced::widget::container(all.spacing(20)).padding(20);
                photo("adultos-cartoes", true, iced::Size::new(1640.0, 780.0), all.into());
            }
            hubs.page = Some(HubPage::Manage(0));
            let manage = HubPage::Manage(0);
            hubs.managing.open(&servers[0].key, crate::app::Section::Overview);
            photo("espaco", true, USUAL, hub_view(pt, &servers, &hubs).view(manage));
            photo("espaco-min-es", false, SMALLEST, hub_view(es, &servers, &hubs).view(manage));
            hubs.folder = Some(std::path::PathBuf::from("D:\\Servidores\\Toca dos gatos"));
            let view = hub_view(pt, &servers, &hubs);
            let ask = view.dialog(HubDialog::Host, None);
            photo("espaco-criar", true, USUAL, iced::widget::stack![view.view(manage), ask].into());
            hubs.managing.plan = hubs.lives[0].plan(Sign::Text(text));
            let view = hub_view(pt, &servers, &hubs);
            let ask = view.dialog(HubDialog::Room(Sign::Text(text)), None);
            photo(
                "adultos-canal",
                true,
                USUAL,
                iced::widget::stack![view.view(manage), ask].into(),
            );
        }
        if wanted("aviso-brilha") {
            use super::glow::Place;
            let mut circle = Circle::default();
            let key = hubs.lives[0].state.key.unwrap();
            circle.lights.shine(Place::Hub(key, Some(2)));
            circle.lights.shine(Place::Friends);
            let view = hub_view(pt, &servers, &hubs);
            let friends = FriendsView { circle: &circle, ..view.home.friends };
            let view = super::hubs::HubView { home: Home { friends, ..view.home }, ..view };
            let words = "Bia marcou você em # jogos".to_owned();
            let toast = super::toast::Toast::new(|c| c.info, words).icon(super::icons::Icon::Chat);
            let toast = toast.close(Message::Never).shining(std::time::Instant::now());
            let toast = super::toast::view(vec![toast], &[]);
            let page = iced::widget::stack![view.view(HubPage::Talk(0))].push(toast);
            photo("aviso-brilha", true, USUAL, page.into());
        }
        for at in [1, 2] {
            hubs.lives[0].talk.chat.copy(at);
            let view = hub_view(pt, &servers, &hubs);
            photo(&format!("conversa-copiada-{at}"), true, USUAL, view.view(HubPage::Talk(0)));
        }
        hubs.lives[0].talk.chat.write("primeira linha\nsegunda linha\nterceira linha");
        let view = hub_view(es, &servers, &hubs);
        photo("conversa-linhas", true, USUAL, view.view(HubPage::Talk(0)));
        photo("conversa-linhas-min", false, SMALLEST, view.view(HubPage::Talk(0)));
    }
    let small = hub_view(es, &changed.0, &changed.1);
    photo("servidor-editando-min-es", false, SMALLEST, small.view(HubPage::Talk(0)));
    // O jogo aberto, em cima da chamada e do meu perfil. No cartão da sala, quem chamar de novo.
    let game: &'static nekoyobu_video::Game = Box::leak(Box::new(nekoyobu_video::Game {
        source: Source {
            id: SourceId::Window(7),
            name: "Counter-Strike 2".into(),
            size: (1920, 1080),
            hertz: 0,
            process: None,
            is_primary: false,
        },
        program: "cs2".into(),
        running: std::time::Duration::from_secs(4980),
        icon: None,
    }));
    photo("jogo-inicio", true, USUAL, Home { game: Some(game), ..home(pt) }.view());
    let with_game = |t, mini| Home { game: Some(game), mini, ..home(t) };
    // A música, junto do jogo ou sozinha, com um nome que cabe e um que não.
    let long = nekoyobu_network::Listening { artist: "Within Temptation".into(), ..tune() };
    let short = nekoyobu_network::Listening {
        player: nekoyobu_network::Player::YouTube,
        title: "Faster".into(),
        artist: "Ana".into(),
        ..tune()
    };
    photo(
        "musica",
        true,
        USUAL,
        Home { tune: Some((&long, false)), ..with_game(pt, Some(mini(false))) }.view(),
    );
    photo(
        "musica-clara",
        false,
        USUAL,
        Home { tune: Some((&short, false)), dark: false, ..home(pt) }.view(),
    );
    let card = |is_muted| crate::app::RadioCard {
        title: "Faster · Within Temptation",
        face: None,
        is_muted,
        skips: true,
    };
    let radio = |is_muted| Some(card(is_muted));
    let quiet = Some((&short, true));
    let (first, second) = (radio(false), radio(true));
    let both = Home { radio: first, tune: quiet, ..with_game(pt, Some(mini(false))) };
    photo("radio-cartao", true, USUAL, both.view());
    photo(
        "radio-cartao-outro",
        false,
        USUAL,
        Home { radio: second, dark: false, ..home(pt) }.view(),
    );
    photo(
        "radio-cartao-min",
        true,
        SMALLEST,
        Home { radio: first, tune: quiet, ..home(es) }.view(),
    );
    photo(
        "musica-min-es",
        true,
        SMALLEST,
        Home { tune: Some((&short, false)), ..with_game(es, None) }.view(),
    );
    photo("jogo-chamada", true, USUAL, with_game(pt, Some(mini(false))).view());
    photo("jogo-min-es", false, SMALLEST, with_game(es, None).view());
    let again =
        CallView { absent: 3, home: with_game(pt, Some(mini(true))), ..call(pt, &alone, &[]) };
    photo("chamar-todos", true, USUAL, again.view());
    let again = CallView { absent: 3, ..call(es, &alone, &[]) };
    photo("chamar-todos-min-es", false, SMALLEST, again.view());
    // A tela que assisto, com a chamada minimizada, e as opções dela.
    let mut shown = tiles();
    shown[0].hushed = true;
    let people = room(4);
    let spot = super::pip::Spot::default();
    let layers = iced::widget::stack![with_game(pt, Some(mini(false))).view()];
    let small = super::pip::view(pt, &shown[0], true, true, spot).unwrap();
    photo("miniatura", true, USUAL, layers.push(small).into());
    let layers = iced::widget::stack![Home { mini: Some(mini(false)), ..home(es) }.view()];
    let small = super::pip::view(es, &shown[0], true, true, spot).unwrap();
    photo("miniatura-min-es", false, SMALLEST, layers.push(small).into());
    let target = super::menu::Target::Tile(Owner::Peer(PeerId(0)));
    let at = Some(iced::Point::new(520.0, 260.0));
    let menu = Some((super::menu::Menu { target, at }, false));
    let options = CallView { tiles: &shown, menu, ..call(pt, &people, &[]) };
    photo("transmissao-opcoes", true, USUAL, options.view());
    let focus = Some(Owner::Peer(PeerId(0)));
    let large = CallView { tiles: &shown, focus, ..call(pt, &people, &[]) };
    photo("transmissao-ampliada", true, USUAL, large.view());
    // Um amigo chamando.
    let called = crate::app::Called {
        key: PublicKey([1; 32]),
        name: "Leo".into(),
        room: "Leo e Gabriel".into(),
        invite: Invite::new(Vec::new()).unwrap(),
        at: std::time::Instant::now(),
    };
    let ring = |t| super::ring::Ring { t, called: &called, index: 1, photo: None };
    let layers = |t| iced::widget::stack![home(t).view()];
    photo("chamando", true, USUAL, layers(pt).push(ring(pt).over()).into());
    photo("chamando-min-es", false, SMALLEST, layers(es).push(ring(es).over()).into());
    photo("chamando-janela", true, super::ring::SIZE, ring(pt).alone());
    // Quem está usando, e o PIN.
    let shown = |id: &str, name: &str, has_pin| crate::app::Shown {
        profile: nekoyobu_storage::profiles::Profile {
            id: id.into(),
            name: name.into(),
            photo: None,
            motion: None,
            has_pin,
        },
        photo: None,
        film: None,
    };
    let mut gate = crate::app::Gate {
        all: vec![shown("", "Gabriel", true), shown("2", "Bia Fernandes", false)],
        ..Default::default()
    };
    photo("perfis", true, USUAL, super::gate::view(pt, true, &gate));
    for (name, t, size) in [("perfis-versao", pt, USUAL), ("perfis-versao-min-es", es, SMALLEST)] {
        let toast = Topic::Update.toast((t.update.ready_note)("0.21.0"));
        let toast = toast.icon(super::icons::Icon::Refresh).close(Message::DismissNotice);
        let toast =
            toast.action(t.update.install, super::theme::Kind::Primary, Message::InstallUpdate);
        let toast = super::toast::view(vec![toast], &[]);
        photo(
            name,
            true,
            size,
            iced::widget::stack![super::gate::view(t, true, &gate)].push(toast).into(),
        );
    }
    gate.all.push(shown("3", "Trabalho", false));
    gate.managing = true;
    photo("perfis-min-es", false, SMALLEST, super::gate::view(es, false, &gate));
    gate.step = crate::app::Step::Elsewhere;
    photo("perfis-outro-computador", true, USUAL, super::gate::view(pt, true, &gate));
    photo("perfis-outro-computador-min-es", false, SMALLEST, super::gate::view(es, false, &gate));
    gate.typed = "4321".into();
    gate.trouble = Some(nekoyobu_storage::pin::Trouble::Wrong);
    gate.step = crate::app::Step::Pin { id: String::new(), removes: false };
    photo("perfis-pin", true, USUAL, super::gate::view(pt, true, &gate));
    let form = crate::app::PinForm { new: "4321".into(), ..Default::default() };
    let quiet = nekoyobu_storage::Sounds::default();
    let usual = || preferences(pt, Tab::Profile, &quiet, &[]);
    let (listed, guards) = lively_hub();
    let mut guards = guards;
    guards.lives[0].state.rules = Some(nekoyobu_hub::Rules {
        relay: true,
        hidden: true,
        strict: false,
        guarded: true,
        radio: None,
        ..Default::default()
    });
    let safe = |t| {
        let base = preferences(t, Tab::Security, &quiet, &[]);
        Preferences { servers: &listed, hubs: &guards, ..base }
    };
    photo("pref-seguranca", true, USUAL, safe(pt).view());
    photo("pref-seguranca-min-es", false, SMALLEST, safe(es).view());
    let asking = Preferences { pin_form: Some(&form), has_pin: true, ..safe(pt) };
    photo("perfis-trocar-pin", true, USUAL, asking.view());
    let form = crate::app::PinForm { old: "4321".into(), drops: true, ..Default::default() };
    let asking = Preferences { pin_form: Some(&form), has_pin: true, ..safe(pt) };
    photo("perfis-tirar-pin", true, USUAL, asking.view());
    photo("pref-seguranca-pin", true, USUAL, Preferences { has_pin: true, ..safe(pt) }.view());
    let smallest = Preferences { has_pin: true, ..safe(es) };
    photo("pref-seguranca-pin-min-es", false, SMALLEST, smallest.view());
    photo("perfis-meu-perfil", true, USUAL, usual().view());
    // Canais com PIN, e os só de alguns.
    let (closed, mut doors) = door_hub();
    let free = doors.lives[0].channel;
    let door = |t, doors: &'static Hubs| {
        let closed: &'static [SavedServer] = Box::leak(closed.clone().into_boxed_slice());
        hub_view(t, closed, doors)
    };
    let fixed = |doors: &Hubs, room: Option<i64>| -> &'static Hubs {
        let (_, mut new) = door_hub();
        new.lives[0].channel = doors.lives[0].channel;
        if let Some(id) = room {
            new.managing.plan = new.lives[0].plan(Sign::Text(id));
        }
        opened(&mut new, &closed, crate::app::Section::Channels);
        new.some.clone_from(&doors.some);
        new.pin.clone_from(&doors.pin);
        new.page = doors.page;
        Box::leak(Box::new(new))
    };
    doors.lives[0].channel = Some(doors.lives[0].state.channels[1].id);
    doors.pin = "1234".into();
    let now = fixed(&doors, None);
    photo("porta-pin", true, USUAL, door(pt, now).view(HubPage::Talk(0)));
    photo("porta-pin-min-es", false, SMALLEST, door(es, now).view(HubPage::Talk(0)));
    let dialog = HubDialog::Pin(0, Sign::Voice(now.lives[0].state.voices[1].id));
    let below = door(pt, now).view(HubPage::Talk(0));
    photo(
        "porta-voz",
        true,
        USUAL,
        iced::widget::stack![below, door(pt, now).dialog(dialog, None)].into(),
    );
    doors.lives[0].channel = free;
    doors.pin.clear();
    doors.page = Some(HubPage::Manage(0));
    doors.some = vec![PublicKey([1; 32]), PublicKey([2; 32])];
    for (name, channel) in [("porta-gerenciar", 1), ("porta-gerenciar-alguns", 2)] {
        let id = doors.lives[0].state.channels[channel].id;
        let now = fixed(&doors, Some(id));
        for (small, t, dark, size) in [("", pt, true, USUAL), ("-min-es", es, false, SMALLEST)] {
            let dialog = door(t, now).dialog(HubDialog::Room(Sign::Text(id)), None);
            let layers = iced::widget::stack![door(t, now).view(HubPage::Manage(0)), dialog];
            photo(&format!("{name}{small}"), dark, size, layers.into());
        }
    }
    let now = fixed(&doors, None);
    let below = door(pt, now).view(HubPage::Manage(0));
    let dialog = door(pt, now).dialog(HubDialog::Circle(Sign::Text(1)), None);
    photo("porta-escolher", true, USUAL, iced::widget::stack![below, dialog].into());
    let below = door(es, now).view(HubPage::Manage(0));
    let dialog = door(es, now).dialog(HubDialog::Circle(Sign::Text(1)), None);
    photo("porta-escolher-min-es", false, SMALLEST, iced::widget::stack![below, dialog].into());
    let guide = crate::app::Guide::default();
    let layers = iced::widget::stack![home(pt).view(), guide.view(pt, true, None)];
    photo("guia-nome", true, USUAL, layers.into());
    let named = crate::app::Guide::named();
    let layers = iced::widget::stack![home(pt).view(), named.view(pt, true, None)];
    photo("guia-comeco", true, USUAL, layers.into());
    let layers = iced::widget::stack![home(es).view(), named.view(es, false, None)];
    photo("guia-comeco-min-es", false, SMALLEST, layers.into());
    let wants = Friend {
        name: "Marina Prado".into(),
        code: "9be7-20c4-7f1a-5d33".into(),
        bond: Bond::Wants,
        ..Friend::default()
    };
    let layers =
        iced::widget::stack![home(pt).view(), super::friends::request(pt, (1, &wants), None)];
    photo("pedido-amizade", true, USUAL, layers.into());
    let told = Toast::new(|c| c.accent, (pt.friends.asked_you)("Marina Prado"))
        .icon(super::icons::Icon::Friend)
        .press(Message::DismissNotice)
        .close(Message::DismissNotice);
    let layers = iced::widget::stack![home(pt).view()].push(toast::view(vec![told], &[]));
    photo("pedido-aviso", true, USUAL, layers.into());
    // Banners, amigos ao lado e quem eu silenciei.
    let wide = |shape: crate::portraits::Shape, from: [u8; 3], to: [u8; 3]| {
        #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
        let tall = (480.0 / shape.ratio()) as u32;
        let picture = image::RgbImage::from_fn(480, tall, |x, y| {
            let part = (x + y) as f32 / (480 + tall) as f32;
            image::Rgb(std::array::from_fn(|at| {
                let (one, two) = (f32::from(from[at]), f32::from(to[at]));
                (one + (two - one) * part) as u8
            }))
        });
        let mut file = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        nekoyobu_network::Look { still: Some(file.into_inner().into()), motion: None }
    };
    let mut signed = hub(nekoyobu_hub::Role::Admin);
    signed.1.page = Some(HubPage::Talk(0));
    signed.1.lives[0].state.running = "0.15.4".into();
    let key = signed.1.lives[0].state.key.unwrap();
    let mut faces = Portraits::default();
    let colors = [([90, 20, 160], [250, 90, 60]), ([20, 60, 120], [240, 180, 40])];
    let places = [
        (Sign::Server, colors[0]),
        (Sign::Voice(1), colors[1]),
        (Sign::Voice(2), ([10, 90, 60], [160, 230, 90])),
        (Sign::Text(2), ([200, 200, 220], [250, 250, 255])),
        // O escolhido: a capa e o nome continuam à vista, com o contorno.
        (Sign::Text(1), ([20, 10, 40], [150, 30, 120])),
    ];
    for (of, (from, to)) in places {
        faces.set_sign((key, of), wide(crate::portraits::shape_of(of), from, to));
        let face = nekoyobu_hub::Face { still: String::new(), motion: None };
        signed.1.lives[0].state.signs.push((of, face));
    }
    let silenced = [nekoyobu_storage::KnownPerson {
        key: PublicKey([1; 32]).to_string(),
        silenced: true,
        ..Default::default()
    }];
    let banners = HubView {
        portraits: &faces,
        me: Some(PublicKey([3; 32])),
        home: Home {
            portraits: &faces,
            known: &silenced,
            servers: &signed.0,
            hubs: &signed.1,
            ..home(pt)
        },
        ..hub_view(pt, &signed.0, &signed.1)
    };
    photo("servidor-banners", true, USUAL, banners.view(HubPage::Talk(0)));
    let low = Size::new(1000.0, 416.0);
    photo("servidor-banners-cortados", true, low, banners.view(HubPage::Talk(0)));
    photo("servidor-banners-gerenciar", true, USUAL, banners.view(HubPage::Manage(0)));
    let tall = Size::new(1280.0, 1700.0);
    photo("servidor-banners-gerenciar-alta", true, tall, banners.view(HubPage::Manage(0)));
    let tall = Size::new(SMALLEST.width, 2200.0);
    photo("servidor-banners-gerenciar-min", false, tall, banners.view(HubPage::Manage(0)));
    photo("cache-pergunta", true, USUAL, crate::ui::preferences::clearing(es, None));
    signed.1.friends = true;
    let beside = hub_view(pt, &signed.0, &signed.1);
    photo("servidor-amigos", true, USUAL, beside.view(HubPage::Talk(0)));
    let beside = hub_view(es, &signed.0, &signed.1);
    photo("servidor-amigos-min-es", false, SMALLEST, beside.view(HubPage::Talk(0)));
    let heard = Heard { speaking: &speaking, silenced: &[PeerId(0)] };
    let shown = CallView { heard, tiles: &tiles(), ..call(pt, &some, &speaking) };
    photo("palco-silenciado", true, USUAL, shown.view());
    let shown = CallView { heard, ..call(pt, &some, &speaking) };
    photo("chamada-silenciado", true, USUAL, shown.view());
    let mut asking = Hubs { asks_code: true, ..Hubs::default() };
    for (name, asks) in [("servidor-entrar-simples", false), ("servidor-entrar-dono", true)] {
        asking.asks_code = asks;
        let dialog = hub_view(pt, &voiced.0, &asking).dialog(HubDialog::Enter, None);
        photo(name, true, USUAL, iced::widget::stack![home(pt).view(), dialog].into());
    }
    photo("inicio-grade-min-es", false, SMALLEST, Home { t: es, ..many }.view());
    let base = |snapshot| {
        let home = Home { mini: Some(mini(true)), ..there(pt) };
        CallView { server: Some(0), home, ..call(pt, snapshot, &[]) }
    };
    photo("canal-voz-larga", true, WIDE, base(&channel).view());
    let voices = CallView { side: Some(Side::People), ..base(&channel) };
    photo("canal-voz", true, USUAL, voices.view());
    photo("canal-voz-so", true, USUAL, base(&alone).view());
    // O megafone, na chamada e na conversa.
    let (told_servers, mut told) = hub(nekoyobu_hub::Role::Member);
    (told.lives[0].state.shout, told.lives[0].state.has_megaphone) = (Some(shout()), true);
    for (name, dark, size, t) in
        [("megafone", true, USUAL, pt), ("megafone-min-es", false, SMALLEST, es)]
    {
        let view = hub_view(t, &told_servers, &told).view(HubPage::Talk(0));
        photo(&format!("{name}-conversa"), dark, size, view);
        let home =
            Home { servers: &told_servers, hubs: &told, mini: Some(mini(true)), dark, ..home(t) };
        let view = CallView { server: Some(0), home, dark, ..call(t, &channel, &[]) };
        photo(&format!("{name}-chamada"), dark, size, view.view());
    }
    let telas = everyone_and(&tiles());
    photo("canal-voz-telas", true, USUAL, CallView { tiles: &telas, ..base(&channel) }.view());
    let (with_pictures, pictures) = hub_with_pictures();
    let pictures = |t| hub_view(t, &with_pictures, &pictures).view(HubPage::Talk(0));
    photo("servidor-imagens", true, iced::Size::new(1264.0, 1100.0), pictures(pt));
    photo("servidor-imagens-min-en", false, SMALLEST, pictures(en));
    photo("servidor-gerenciar", true, USUAL, view(pt, HubPage::Manage(0)));
    let mut giving = hub(nekoyobu_hub::Role::Owner).1;
    giving.lives[0].state.running = "0.12.1".into();
    giving.page = Some(HubPage::Manage(0));
    let view_giving = hub_view(pt, &servers, &giving);
    let dialog = view_giving.dialog(HubDialog::Give(PublicKey([2; 32])), None);
    let layers = iced::widget::stack![view_giving.view(HubPage::Manage(0)), dialog];
    photo("servidor-posse", true, USUAL, layers.into());
    // Cada parte de Gerenciar, na janela de sempre, na menor e na de um monitor grande.
    {
        use crate::app::Section::*;
        let (theirs, mut all) = sorted_hub();
        let state = &mut all.lives[0].state;
        (state.is_newest, state.approval) = (true, Some(false));
        state.order = Some(nekoyobu_hub::Order {
            text: "Respeite todo mundo.\nSem spam nem links suspeitos.".into(),
            ..nekoyobu_hub::Order::default()
        });
        let radio = Some(state.channels[0].id);
        let radio_rules = Some(nekoyobu_hub::RadioRules::default());
        state.rules = Some(nekoyobu_hub::Rules { radio, radio_rules, ..Default::default() });
        state.banned = vec![state.members[1].clone()];
        state.waiting = vec![state.members[2].clone()];
        (state.members[1].mood, state.members[1].online) = (Mood::Away, true);
        let bot = nekoyobu_hub::Member {
            key: PublicKey([90; 32]),
            name: "Bando DJ".into(),
            role: nekoyobu_hub::Role::Member,
            bot: true,
            made: true,
            online: true,
            ..state.members[1].clone()
        };
        state.members.push(bot);
        for at in 0..9_u8 {
            let mut more = state.members[2].clone();
            (more.key, more.name) = (PublicKey([100 + at; 32]), format!("Convidado {at}"));
            (more.online, more.role) = (at % 3 == 0, nekoyobu_hub::Role::Member);
            state.members.push(more);
        }
        state.has_megaphone = true;
        state.shout = Some(shout());
        all.page = Some(HubPage::Manage(0));
        for (name, section) in [
            ("geral", Overview),
            ("megafone", Megaphone),
            ("canais", Channels),
            ("bots", Bots),
            ("sons", Sounds),
            ("membros", Members),
            ("cargos", Grades),
            ("entrada", Entry),
            ("regras", Rules),
            ("denuncias", Reports),
            ("bloqueados", Banned),
            ("seguranca", Safety),
        ] {
            opened(&mut all, &theirs, section);
            for (kind, t, dark, size) in [
                ("", pt, true, USUAL),
                ("-min-es", es, false, SMALLEST),
                ("-grande", pt, true, Size::new(2048.0, 1104.0)),
                ("-enorme", en, true, Size::new(3440.0, 1400.0)),
            ] {
                let view = hub_view(t, &theirs, &all).view(HubPage::Manage(0));
                photo(&format!("gerenciar-{name}{kind}"), dark, size, view);
            }
        }
        let view = hub_view(pt, &theirs, &all);
        for (name, dialog) in [
            ("novo", HubDialog::NewRoom),
            ("sair", HubDialog::Quit(false)),
            ("sair-apagar", HubDialog::Quit(true)),
        ] {
            let layers =
                iced::widget::stack![view.view(HubPage::Manage(0)), view.dialog(dialog, None)];
            photo(&format!("gerenciar-quadro-{name}"), true, USUAL, layers.into());
        }
    }
    let (_, mut guest) = hub(nekoyobu_hub::Role::Member);
    guest.address = "turma.exemplo.com".into();
    let state = &mut guest.lives[0].state;
    state.members[0].role = nekoyobu_hub::Role::Member;
    (state.waiting, state.banned) = Default::default();
    let mut joined = servers.clone();
    joined[0].setup.clear();
    photo("servidor-membro", true, USUAL, hub_view(pt, &joined, &guest).view(HubPage::Manage(0)));
    let view_small = hub_view(es, &joined, &guest).view(HubPage::Manage(0));
    photo("servidor-membro-min-es", false, SMALLEST, view_small);
    photo("servidor-gerenciar-min-en", false, SMALLEST, view(en, HubPage::Manage(0)));
    let above = |screen: Element<'static, Message>, dialog| {
        Element::from(iced::widget::stack![screen, dialog])
    };
    let frost = Box::leak(Box::new(blurred(home(pt).view())));
    let (list, mut waiting) = hub(nekoyobu_hub::Role::Member);
    waiting.lives[0].state = nekoyobu_hub::State::default();
    let waiting = hub_view(pt, &list, &waiting).view(HubPage::Talk(0));
    photo("servidor-ligando", true, USUAL, waiting);
    for (name, dialog) in [("entrar", HubDialog::Enter), ("criar", HubDialog::Create)] {
        let dialog = hub_view(pt, &servers, &hubs).dialog(dialog, Some(&*frost));
        photo(&format!("servidor-{name}"), true, USUAL, above(home(pt).view(), dialog));
    }
    let wide = picture((480, 192));
    let (tune, sleeve) = (tune(), picture((112, 112)));
    let shown = |t: &'static Texts, banner, bond| Profile {
        t,
        key: PublicKey([2; 32]),
        name: "Bia Fernandes".into(),
        index: 2,
        photo: portraits().of(None),
        banner,
        effect: None,
        is_me: false,
        is_bot: false,
        is_radio: false,
        is_live: false,
        glimpse: None,
        screen: None,
        mood: Some(Mood::Busy),
        on_phone: true,
        phrase: None,
        playing: Some((playing(), None)),
        listening: Some((&tune, Some(&sleeve))),
        places: vec![Place {
            server: "Toca dos gatos",
            picture: None,
            index: 1,
            role: Some(t.hub.admin),
            grades: vec![("guarda", 2), ("mesa", 4)],
        }],
        medals: vec![nekoyobu_network::Award { kind: 1, number: 7 }],
        bond,
        has_friends: true,
        is_blocked: false,
        copied: None,
        is_still: false,
    };
    for (name, t, dark, size, profile) in [
        ("perfil-amigo", pt, true, USUAL, shown(pt, Some(&wide), Some(Bond::Friends))),
        ("perfil-novo", pt, true, USUAL, shown(pt, None, None)),
        (
            "perfil-bot",
            pt,
            true,
            USUAL,
            Profile { is_bot: true, is_radio: true, ..shown(pt, None, None) },
        ),
        (
            "perfil-frase",
            pt,
            true,
            USUAL,
            Profile { phrase: Some("Só mais uma partida"), ..shown(pt, Some(&wide), None) },
        ),
        (
            "perfil-frase-longa-min-es",
            es,
            false,
            SMALLEST,
            Profile {
                phrase: Some("Vuelvo a las diez, si el jefe final me deja vivir hoy, amigos"),
                ..shown(es, None, None)
            },
        ),
        (
            "perfil-transmitindo",
            pt,
            true,
            USUAL,
            Profile { screen: Some((PeerId(1), false)), ..shown(pt, None, Some(Bond::Friends)) },
        ),
        (
            "perfil-criador",
            pt,
            true,
            USUAL,
            Profile {
                medals: vec![
                    nekoyobu_network::Award::only(0),
                    nekoyobu_network::Award { kind: 1, number: 7 },
                ],
                ..shown(pt, Some(&wide), None)
            },
        ),
        ("perfil-min-es", es, false, SMALLEST, shown(es, Some(&wide), None)),
    ] {
        let dialog = super::dialog::over(Some(&*frost), profile.view(), None);
        photo(name, dark, size, above(home(t).view(), dialog));
    }
    // O cartão ao lado de quem se clicou, na lista de voz e na de membros.
    let seat = |x: f32, y: f32, width: f32| iced::Rectangle { x, y, width, height: 34.0 };
    let still = picture((640, 360));
    let quiet =
        |t, banner, bond| Profile { playing: None, listening: None, ..shown(t, banner, bond) };
    for (name, t, dark, size, profile, place) in [
        ("cartao-aberto-novo", pt, true, USUAL, quiet(pt, None, None), seat(970.0, 460.0, 290.0)),
        (
            "cartao-aberto-amigo",
            pt,
            true,
            USUAL,
            Profile { phrase: Some("Baianor"), ..quiet(pt, Some(&wide), Some(Bond::Friends)) },
            seat(100.0, 330.0, 180.0),
        ),
        (
            "cartao-aberto-pedido",
            es,
            false,
            USUAL,
            quiet(es, None, Some(Bond::Asked)),
            seat(970.0, 460.0, 290.0),
        ),
        (
            "cartao-aberto-ao-vivo",
            pt,
            true,
            USUAL,
            Profile {
                is_live: true,
                glimpse: Some(&still),
                listening: None,
                phrase: Some("Baianor"),
                ..shown(pt, Some(&wide), None)
            },
            seat(100.0, 330.0, 180.0),
        ),
        (
            "cartao-aberto-min",
            es,
            false,
            SMALLEST,
            Profile { is_live: true, glimpse: Some(&still), ..shown(es, Some(&wide), None) },
            seat(20.0, 330.0, 180.0),
        ),
    ] {
        let card = super::peek::float(profile.kept(), super::peek::Spot::Kept(place));
        let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
        photo(name, dark, size, iced::widget::stack![page, card].into());
    }
    let with_servers = Home { servers: &servers, hubs: &hubs, rooms: &saved, ..home(pt) };
    let (now, only) = (1_790_000_400, saved_rooms());
    let spoken = talked();
    let one =
        Home { servers: &joined, hubs: &guest, now, friends: friends(pt, &spoken), ..with_servers };
    let filed = Home { friends: sorted_friends(pt, &spoken), invite: "", ..one };
    photo("inicio-pastas", true, USUAL, filed.view());
    let filed = Home { dark: false, t: es, friends: sorted_friends(es, &spoken), ..filed };
    photo("inicio-pastas-min-es", false, Size::new(1280.0, 720.0), filed.view());
    photo("inicio-desfoque", true, Size::new(1280.0, 1000.0), Home { blurs: true, ..one }.view());
    // No tema todo preto, a tela inicial, um servidor, a chamada e as Preferências.
    for (name, view) in [
        ("oled-inicio", one.view()),
        ("oled-servidor", hub_view(pt, &servers, &hubs).view(HubPage::Talk(0))),
        ("oled-chamada", call(pt, &some, &speaking).view()),
        ("oled-aparencia", preferences(pt, Tab::Look, &sounds, &devices).view()),
    ] {
        let shot = simulate(view, USUAL).snapshot(&theme::new(Tone::Oled)).unwrap();
        assert!(!wanted(name) || shot.matches_image(folder.join(name)).unwrap());
    }
    photo("inicio-conversas", true, USUAL, one.view());
    photo(
        "inicio-conversas-min-es",
        false,
        SMALLEST,
        Home { rooms: &only[..1], t: es, ..one }.view(),
    );
    photo("inicio-servidores", true, USUAL, with_servers.view());
    let (watched, mut showing) = lively_hub();
    let server = showing.lives[0].state.key.unwrap_or(PublicKey([9; 32]));
    showing.lives[0].state.key = Some(server);
    let still = picture((384, 216));
    showing.glimpses.put(server, PublicKey([1; 32]), still.clone());
    let shows = Home { servers: &watched, hubs: &showing, ..with_servers };
    photo("parada-inicio", true, USUAL, shows.view());
    photo("parada-inicio-min-es", false, SMALLEST, Home { t: es, dark: false, ..shows }.view());
    let who = Profile { glimpse: Some(&still), ..shown(pt, Some(&wide), Some(Bond::Friends)) };
    let corner = super::peek::Spot::At(Some((20.0, 20.0).into()));
    photo("parada-perfil", true, USUAL, super::peek::float(who.small(None), corner));
    // O cartão que o clique deixa aberto, ao lado de quem transmite em um canal de voz.
    let beside = iced::Rectangle { x: 34.0, y: 190.0, width: 225.0, height: 28.0 };
    let kept = |t| {
        let who = Profile { is_live: true, glimpse: Some(&still), ..shown(t, Some(&wide), None) };
        super::peek::float(who.kept(), super::peek::Spot::Kept(beside))
    };
    let over = iced::widget::stack![shows.view(), kept(pt)];
    photo("cartao-transmite", true, USUAL, over.into());
    let over = iced::widget::stack![Home { t: es, dark: false, ..shows }.view(), kept(es)];
    photo("cartao-transmite-min-es", false, SMALLEST, over.into());
    let (just, mut court) = lively_hub();
    let rules = "Respeite todo mundo.\nSem spam nem links suspeitos.\nBrigas ficam fora da voz.";
    let order =
        nekoyobu_hub::Order { text: rules.into(), fresh: 3, ..nekoyobu_hub::Order::default() };
    court.lives[0].state.order = Some(order.clone());
    court.lives[0].state.approval = Some(false);
    court.justice.penalty = nekoyobu_hub::Penalty::Mute;
    court.justice.reason = "Gritou no microfone a noite toda".into();
    court.justice.text = iced::widget::text_editor::Content::with_text(rules);
    let mine = nekoyobu_hub::Sentence {
        penalty: nekoyobu_hub::Penalty::Mute,
        until: Some(1_790_086_400_000),
        reason: "Gritou no microfone a noite toda".into(),
        by: "Ana Clara".into(),
    };
    for (name, t, dark, size) in [("", pt, true, USUAL), ("-min-es", es, false, SMALLEST)] {
        let hub = || hub_view(t, &just, &court);
        let over = |name: &str, page, dialog| {
            let all = iced::widget::stack![hub().view(page), dialog];
            photo(name, dark, size, all.into());
        };
        let (talk, manage) = (HubPage::Talk(0), HubPage::Manage(0));
        let punish = HubDialog::Punish(0, PublicKey([2; 32]));
        over(&format!("justica-punir{name}"), talk, hub().dialog(punish, None));
        over(&format!("justica-regras{name}"), manage, hub().dialog(HubDialog::Order, None));
        let read = super::justice::sentence(t, ("Toca dos gatos", &mine), None);
        over(&format!("justica-recebida{name}"), talk, read);
        let agree = super::justice::agree(t, (0, "Toca dos gatos"), &order, None);
        over(&format!("justica-aceitar{name}"), talk, agree);
        photo(&format!("justica-gerenciar{name}"), dark, size, hub().view(manage));
    }
    let grand = Size::new(2048.0, 1100.0);
    photo("grande-inicio", true, grand, with_servers.view());
    photo("grande-pref", true, grand, preferences(pt, Tab::Profile, &sounds, &devices).view());
    photo("pref-perfil", true, USUAL, preferences(pt, Tab::Profile, &sounds, &devices).view());
    let own = [("mic_on", "gato miando.mp3"), ("deafen_off", "porta.wav")];
    let own = own.map(|(cue, file)| (cue.to_owned(), file.to_owned())).into();
    let changed = Sounds { own, ..Sounds::default() };
    let audio = super::preferences::Seeking {
        cues: super::preferences::CueGroup::Audio,
        ..Default::default()
    };
    for (name, t, dark, size) in [
        ("pref-sons-meus", pt, true, USUAL),
        ("pref-sons-meus-min-es", es, false, Size::new(SMALLEST.width, 1000.0)),
        ("pref-sons-meus-grande", pt, true, grand),
    ] {
        let page =
            Preferences { seeking: &audio, ..preferences(t, Tab::Sounds, &changed, &devices) };
        photo(name, dark, size, page.view());
    }
    let mut animated = Portraits::default();
    let still = picture_file();
    animated.set(None, Some(still.into()), Some(b"NEKOFALA".to_vec().into()));
    for (name, t, dark, size) in [
        ("pref-perfil-gif", pt, true, USUAL),
        ("pref-perfil-gif-min-es", es, false, Size::new(SMALLEST.width, 900.0)),
    ] {
        let page =
            Preferences { portraits: &animated, ..preferences(t, Tab::Profile, &sounds, &devices) };
        photo(name, dark, size, page.view());
    }
    let mine = Preferences {
        in_call: true,
        bad_photo: true,
        ..preferences(es, Tab::Profile, &sounds, &devices)
    };
    photo("pref-perfil-min-es", false, SMALLEST, mine.view());
    let carried = Carry::Saved { code: "K7QW-MRT4-XH2P-ZN8C".into(), copied: None, links: false };
    let file = std::sync::Arc::default();
    let opening = Carry::Opening { file, code: "K7QW".into(), is_wrong: true };
    let page =
        |t, carrying| Preferences { carrying, ..preferences(t, Tab::Profile, &sounds, &devices) };
    photo("pref-perfil-salvo", true, USUAL, page(pt, &carried).view());
    photo("pref-perfil-abrindo-en", false, USUAL, page(en, &opening).view());
    const TALL: Size = Size::new(1280.0, 1400.0);
    let (main, guest) = (computers(true), computers(false));
    let of = |t, computers| Preferences { computers, ..page(t, &Carry::Idle) };
    photo("computadores", true, TALL, of(pt, &main).view());
    let waiting = crate::app::NewCode { days: 6, is_mine: true, is_doubtful: false };
    let asked = crate::app::Computers { waiting: Some(waiting), ..main.clone() };
    photo("computadores-codigo-novo", true, TALL, of(pt, &asked).view());
    photo("computadores-outro-es", false, TALL, of(es, &guest).view());
    let over = Some((nekoyobu_window::Corner::TopRight, 70, true, true));
    for (name, t, size) in [
        ("pref-overlay", pt, USUAL),
        ("pref-overlay-larga-en", en, WIDE),
        ("pref-overlay-min-es", es, SMALLEST),
    ] {
        let page = Preferences { overlay: over, ..preferences(t, Tab::Games, &sounds, &devices) };
        photo(name, true, size, page.view());
    }
    let talking = [
        (0, None, "Gabriel", false),
        (1, None, "Leo", true),
        (2, None, "Um nome comprido demais", false),
    ];
    for (name, dark, people) in [("overlay", true, 3), ("overlay-clara", false, 1)] {
        let some = talking.iter().take(people).copied().collect();
        photo(name, dark, super::overlay::size(people), super::overlay::view(some, portraits()));
    }
    let naming = naming("Notebook");
    photo("computadores-nome", true, TALL, page(pt, &naming).view());
    let showing = {
        let (code, since) = ("K7QW-MRT4-XH2P-ZN8C", std::time::Instant::now());
        let picture = crate::app::Code::of(code).unwrap();
        Carry::Showing { code: code.into(), picture, since }
    };
    photo("computadores-qr", true, TALL, page(pt, &showing).view());
    photo("computadores-qr-min-es", false, SMALLEST, page(es, &showing).view());
    let linked = Carry::Saved { code: "K7QW-MRT4-XH2P-ZN8C".into(), copied: None, links: true };
    photo("computadores-codigo", true, TALL, page(pt, &linked).view());
    let mut recovery = crate::app::Recovery::sample("K7QW-MRT4-XH2P-ZN8C");
    for (name, repeated, is_wrong) in
        [("codigo", None, false), ("codigo-repete", Some("K7QW".to_owned()), true)]
    {
        (recovery.repeated, recovery.is_wrong) = (repeated, is_wrong);
        let shown = super::recovery::code(pt, &recovery, None);
        photo(name, true, USUAL, iced::widget::stack![of(pt, &main).view(), shown].into());
        let shown = super::recovery::code(es, &recovery, None);
        let layers = iced::widget::stack![of(es, &main).view(), shown];
        photo(&format!("{name}-min-es"), false, SMALLEST, layers.into());
    }
    let asking = crate::app::Asking {
        out: crate::app::Out::One(PublicKey([2; 32])),
        typed: String::new(),
        is_wrong: false,
    };
    let ask = super::recovery::remove(pt, &asking, "Notebook da sala", true, None);
    let layers = iced::widget::stack![of(pt, &main).view(), ask];
    photo("computadores-desvincular", true, USUAL, layers.into());
    let out = crate::app::Gate { step: crate::app::Step::Unlinked, ..Default::default() };
    photo("computadores-fora", true, USUAL, super::gate::view(pt, true, &out));
    let now = crate::journal::now() / 1000;
    for (name, until, words, sent) in [
        ("banido", None, None, false),
        ("banido-recurso", Some(now + 7 * 24 * 3600), Some("Foi um engano."), false),
        ("banido-enviado", Some(now + 5 * 3600), None, true),
    ] {
        let it = crate::app::outcast(until, words, sent);
        let step = crate::app::Step::Banned(Box::new(it));
        let out = crate::app::Gate { step, ..Default::default() };
        photo(name, true, USUAL, super::gate::view(pt, true, &out));
        photo(&format!("{name}-min-es"), false, SMALLEST, super::gate::view(es, false, &out));
    }
    photo("computadores-fora-min-es", false, SMALLEST, super::gate::view(es, false, &out));
    photo("inicio-sem-nome", true, USUAL, Home { nickname: "", ..home(pt) }.view());
    let about = preferences(pt, Tab::Updates, &sounds, &devices);
    let about = Preferences { update: &ready, in_call: true, ..about };
    photo("pref-sobre", true, USUAL, about.view());
    for (name, status) in [
        ("versao-achada", Status::Found("0.9.0".into())),
        ("versao-vindo", Status::Downloading("0.9.0".into(), 42)),
    ] {
        let page = preferences(pt, Tab::Updates, &sounds, &devices);
        photo(name, true, USUAL, Preferences { update: &status, ..page }.view());
    }
    let draft = draft();
    let cut = crate::portraits::Cut { x: 0.62, y: 0.4, zoom: 160, ..Default::default() };
    photo("recorte", true, USUAL, super::crop::view(pt, (&draft, cut), (None, None), None));
    let wide = crate::portraits::Cut::new(crate::portraits::Shape::Wide);
    photo("recorte-banner", true, USUAL, super::crop::view(pt, (&draft, wide), (None, None), None));
    let channel = |is_voice| Some(super::crop::Channel { name: "Counter-Strike".into(), is_voice });
    let strip = crate::portraits::Cut::new(crate::portraits::Shape::Strip);
    photo(
        "recorte-canal",
        true,
        USUAL,
        super::crop::view(pt, (&draft, strip), (channel(true), None), None),
    );
    let glued = crate::portraits::Cut::new(crate::portraits::Shape::Sticker);
    let look = crate::stickers::Look { form: crate::stickers::Form::Rounded, outline: true };
    let sample = crate::stickers::make(&draft, glued, look, 180);
    let sample = Some(Handle::from_rgba(180, 180, sample.into_raw()));
    let mut making = picker::Making::default();
    (making.look, making.sample) = (look, sample);
    for (name, t, dark, size) in
        [("sticker", pt, true, USUAL), ("sticker-min-es", es, false, SMALLEST)]
    {
        let view = super::crop::view(t, (&draft, glued), (None, Some(&making)), None);
        photo(name, dark, size, view);
    }
    let away = crate::portraits::Cut { zoom: 30, x: 0.0, ..strip }.inside(draft.size);
    photo(
        "recorte-canal-longe-min-es",
        false,
        SMALLEST,
        super::crop::view(es, (&draft, away), (channel(false), None), None),
    );
    photo(
        "recorte-min-es",
        false,
        SMALLEST,
        super::crop::view(es, (&draft, cut), (None, None), None),
    );
    photo(
        "inicio-min-es",
        false,
        SMALLEST,
        Home { dark: false, bad_invite: true, ..home(es) }.view(),
    );
    photo("lobby", true, USUAL, lobby(pt, &devices).view());
    let usual = lobby(pt, &devices);
    photo("lobby-guardar", true, USUAL, usual.view());
    let usual = lobby(es, &devices);
    photo("lobby-guardar-min-es", false, SMALLEST, usual.view());
    let joining = Lobby { creating: false, owns: false, ..lobby(pt, &devices) };
    photo("lobby-entrar", true, USUAL, joining.view());
    photo("lobby-camera", true, USUAL, Lobby { camera_on: true, ..joining }.view());
    let silent = Lobby { has_microphone: false, ..lobby(en, &devices) };
    photo("lobby-min-en", false, SMALLEST, silent.view());
    photo("vazia", true, USUAL, call(pt, &alone, &[]).view());
    let light = CallView { dark: false, copied: true, ..call(es, &alone, &[]) };
    photo("vazia-min-es", false, SMALLEST, light.view());
    photo("chamada", true, USUAL, call(pt, &some, &speaking).view());
    let menu = |target, x, y| Some((Menu { target, at: Some(iced::Point::new(x, y)) }, false));
    let louder = CallView {
        menu: menu(Target::Person(PeerId(0)), 700.0, 330.0),
        ..call(pt, &some, &speaking)
    };
    photo("chamada-volume", true, USUAL, louder.view());
    // Com que qualidade quero a tela de alguém.
    let screens = tiles();
    let sharer = screens.iter().find_map(|it| match it.owner {
        Owner::Peer(id) => Some(id),
        _ => None,
    });
    let mut shown = room(4);
    for person in &mut shown.people {
        let stream = nekoyobu_network::Stream { size: (2560, 1440), fps: 90, has_sound: true };
        person.stream.screen = Some(stream);
    }
    let small = nekoyobu_storage::Video {
        watch_height: Some(720),
        watch_fps: Some(30),
        ..Default::default()
    };
    for (kind, target, video) in [
        ("opcoes", Target::Tile(Owner::Peer(sharer.unwrap())), video()),
        ("resolucao", Target::Lines(sharer.unwrap()), &small),
        ("fps", Target::Rate(sharer.unwrap()), &small),
    ] {
        let view = CallView {
            tiles: &screens,
            video,
            menu: menu(target, 700.0, 330.0),
            ..call(pt, &shown, &speaking)
        };
        photo(&format!("tela-{kind}"), true, USUAL, view.view());
    }
    for (kind, name) in
        [("nome", "Garçom Anônimo"), ("comprido", "Maximiliano da Silva Sauro Filho")]
    {
        let mut named = room(4);
        named.people[0].name = name.into();
        let named = CallView {
            menu: menu(Target::Person(named.people[0].id), 700.0, 330.0),
            ..call(pt, &named, &speaking)
        };
        photo(&format!("chamada-volume-{kind}"), true, USUAL, named.view());
    }
    // Eu e a segunda pessoa com o áudio reduzido, e o menu que faz isso.
    let mut lower = room(4);
    lower.people[1].reduced = 75;
    lower.people[1].returning = false;
    lower.people[1].connected = true;
    let mut mute = MuteState::default();
    mute.reduce(50);
    let sharing = Some(Some(false));
    let tiles_now = tiles();
    let view = CallView { sharing, share_menu: true, ..call(pt, &lower, &[]) };
    photo("compartilhar-opcoes", true, USUAL, view.view());
    let view = CallView { sharing, share_menu: true, ..call(es, &lower, &[]) };
    photo("compartilhar-opcoes-min-es", true, SMALLEST, view.view());
    for (name, fold) in [("pessoas", Fold::Pens), ("tempo", Fold::Time)] {
        let some = room(8);
        let open = |t| {
            let (share_menu, share_fold) = (true, Some(fold));
            CallView { sharing, share_menu, share_fold, ..call(t, &some, &[]) }
        };
        photo(&format!("compartilhar-{name}"), true, USUAL, open(pt).view());
        photo(&format!("compartilhar-{name}-min-es"), true, SMALLEST, open(es).view());
    }
    let view = CallView { mute, sharing, audio_menu: true, ..call(pt, &lower, &[]) };
    photo("audio-reduzido", true, USUAL, view.view());
    let view = CallView { mute, sharing, tiles: &tiles_now, ..call(pt, &lower, &[]) };
    photo("audio-reduzido-palco", true, USUAL, view.view());
    let view = CallView { dark: false, mute, sharing, audio_menu: true, ..call(es, &lower, &[]) };
    photo("audio-reduzido-min-es", false, SMALLEST, view.view());
    let mut chat = busy_chat();
    chat.write("Mensagem que estou escrevendo");
    let late = Snapshot { undelivered: vec![(1, PeerId(1))], ..room(4) };
    let talking = CallView { side: Some(Side::Chat), chat: &chat, ..call(pt, &late, &speaking) };
    photo("chat", true, USUAL, talking.view());
    let linked = linked_chat();
    let view = || CallView { side: Some(Side::Chat), chat: &linked, ..call(pt, &late, &speaking) };
    let mut screen = simulate(view().view(), USUAL);
    let at = iced::Point::new(1130.0, 330.0);
    screen.point_at(at);
    let moved = iced::mouse::Event::CursorMoved { position: at };
    let _ = screen.simulate([iced::Event::Mouse(moved)]);
    let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
    assert!(!wanted("chat-link") || shot.matches_image(folder.join("chat-link")).unwrap());
    let mut linked = linked_chat();
    linked.lines[0].preview.as_mut().unwrap().picture = None;
    let view =
        CallView { dark: false, side: Some(Side::Chat), chat: &linked, ..call(es, &late, &[]) };
    photo("chat-link-min-es", false, SMALLEST, view.view());
    let (mut files, transfers) = files_chat();
    let sharing = Snapshot { transfers, ..room(4) };
    let view = CallView { side: Some(Side::Chat), chat: &files, ..call(pt, &sharing, &[]) };
    photo("arquivos", true, Size::new(1280.0, 1000.0), view.view());
    // Imagens aparecem na conversa, sem precisar aceitar.
    let mut album = files_chat().0;
    album.lines.drain(..2);
    for (line, size) in album.lines.iter_mut().zip([(480, 270), (300, 900)]) {
        let file = &mut line.files[0];
        file.picture = Some(Picture::Ready(picture(size), size));
    }
    let view = CallView { side: Some(Side::Chat), chat: &album, ..call(pt, &sharing, &[]) };
    photo("imagens", true, USUAL, view.view());
    let (films, transfers) = films_chat();
    let coming = Snapshot { transfers, ..room(4) };
    let view = || CallView { side: Some(Side::Chat), chat: &films, ..call(pt, &coming, &[]) };
    photo("videos", true, USUAL, view().view());
    // Com o mouse em cima, aparecem os botões, e a dica do que está embaixo dele.
    for (name, x, y) in [("mouse-video", 1180.0, 450.0), ("mouse-dica", 756.0, 26.0)] {
        let mut screen = simulate(view().view(), USUAL);
        let at = iced::Point::new(x, y);
        screen.point_at(at);
        let moved = iced::mouse::Event::CursorMoved { position: at };
        let _ = screen.simulate([iced::Event::Mouse(moved)]);
        let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(!wanted(name) || shot.matches_image(folder.join(name)).unwrap());
    }
    let film = films.lines[1].files[0].id;
    let view = CallView { menu: menu(Target::File(film), 1100.0, 500.0), ..view() };
    photo("videos-opcoes", true, USUAL, view.view());
    album.enlarged = Some(album.lines[1].files[0].id);
    let view = CallView { side: Some(Side::Chat), chat: &album, ..call(pt, &sharing, &[]) };
    photo("imagens-ampliada", true, USUAL, view.view());
    files.lines.drain(..3);
    for (name, size) in [("mapa.zip", 50_541_363), ("anotações da campanha.txt", 1_200)] {
        files.files.push(Attachment { path: name.into(), name: name.into(), size, picture: None });
    }
    let view =
        CallView { dark: false, side: Some(Side::Chat), chat: &files, ..call(es, &sharing, &[]) };
    photo("arquivos-min-es", false, SMALLEST, view.view());
    // Amigos: a lista, a conversa e a chamada com ela ao lado.
    fn amid<'a>(rooms: &'a [SavedRoom], all: &'a Circle) -> Home<'a> {
        let t = Language::PortugueseBrazil.texts();
        Home { invite: "", rooms, friends: friends(t, all), ..home(t) }
    }
    fn amid_es(all: &Circle) -> Home<'_> {
        let t = Language::Spanish.texts();
        Home { friends: friends(t, all), ..home(t) }
    }
    let mut all = circle();
    // Um joga, outro está ocupado e o terceiro, ausente.
    let moods = [Mood::Online, Mood::Busy, Mood::Away];
    for (index, mood) in (1..=3_u8).zip(moods) {
        if let Some(live) = all.lives.get_mut(&PublicKey([index; 32])) {
            live.snapshot.people = vec![person(PeerId(index.into()), "Leo")];
            let person = &mut live.snapshot.people[0];
            person.mood = mood;
            person.on_phone = mood == Mood::Away || mood == Mood::Busy;
            person.playing = (index == 1).then(|| playing().clone());
            person.phrase =
                if index == 2 { "Só mais uma partida e já vou".into() } else { String::new() };
        }
    }
    photo("amigos", true, USUAL, amid(&saved, &all).view());
    for (name, t, dark, size) in [
        ("amigos-em-outro", Language::PortugueseBrazil.texts(), true, USUAL),
        ("amigos-em-outro-min-es", Language::Spanish.texts(), false, SMALLEST),
    ] {
        let friends = FriendsView { elsewhere: true, ..friends(t, &all) };
        photo(name, dark, size, Home { friends, dark, ..home(t) }.view());
    }
    // Os status, no meu cartão.
    let t = Language::PortugueseBrazil.texts();
    let (wide, game) = (picture((480, 192)), game_icon());
    let mine = |t: &'static Texts, at, banner| {
        let me = Profile {
            name: "Gabriel".into(),
            index: 0,
            is_me: true,
            photo: portraits().of(None),
            banner,
            mood: Some(Mood::Busy),
            on_phone: false,
            phrase: Some("Só mais uma partida"),
            playing: Some((playing(), None)),
            listening: Some((&tune, Some(&sleeve))),
            ..stranger(t, false)
        };
        super::menu::card(
            me.small(Some(super::profile::Mine {
                chosen: Mood::Busy,
                is_open: banner.is_some(),
                at,
            })),
            at,
        )
    };
    let mut quiet = MuteState::new(true);
    let me = Home { mood: Mood::Busy, mute: quiet, ..amid(&saved, &all) };
    let at = Some(iced::Point::new(60.0, 740.0));
    let list = mine(t, at, Some(&wide));
    // A miniatura de um amigo, ao lado dele na lista.
    let target =
        iced::Rectangle::new(iced::Point::new(1000.0, 200.0), iced::Size::new(270.0, 52.0));
    for (name, dark, tune) in [
        ("cartao", true, Some((&tune, Some(&sleeve)))),
        ("cartao-clara", false, Some((&tune, None))),
        ("cartao-sem-musica", true, None),
    ] {
        let card = Profile {
            banner: Some(&wide),
            mood: Some(Mood::Online),
            on_phone: false,
            playing: tune.is_none().then(|| (playing(), Some(&game))),
            listening: tune,
            ..stranger(t, false)
        };
        let card = super::peek::float(card.small(None), super::peek::Spot::Beside(target));
        let back = Home { dark, ..amid(&saved, &all) };
        photo(name, dark, USUAL, iced::widget::stack![back.view(), card].into());
    }
    photo("status", true, USUAL, iced::widget::stack![me.view(), list].into());
    quiet.toggle_deafen();
    let phrase = "Vuelvo a las diez, espérame";
    let small = Home { mood: Mood::Away, phrase, mute: quiet, dark: false, ..amid_es(&all) };
    let list = mine(Language::Spanish.texts(), at, None);
    photo("status-min-es", false, SMALLEST, iced::widget::stack![small.view(), list].into());
    photo("larga-amigos", true, WIDE, amid(&saved, &all).view());
    all.trouble = Some(Trouble::BadId);
    photo("amigos-min-es", false, SMALLEST, Home { dark: false, ..amid_es(&all) }.view());
    all.trouble = None;
    let leo = PublicKey([1; 32]);
    all.asking = Some((code(leo), Doubt::Block));
    photo("amigos-bloquear", true, USUAL, amid(&saved, &all).view());
    all.asking = Some((code(leo), Doubt::Erase));
    photo("amigos-apagar", true, USUAL, amid(&saved, &all).view());
    photo("amigos-apagar-min-es", false, SMALLEST, Home { dark: false, ..amid_es(&all) }.view());
    all.asking = None;
    all.open = Some(leo);
    let talk = &mut all.lives.get_mut(&leo).unwrap().talk;
    talk.chat.choose(Recipient { id: Some(PeerId(1)), name: "Leo".into() });
    let said = |author, name: &str, text: &str| Line {
        author,
        name: name.into(),
        private: true,
        text: text.into(),
        time: Some((21, 7)),
        since: None,
        at: std::time::Instant::now(),
        files: Vec::new(),
        number: 0,
        preview: None,
        waits_for: None,
        letter: None,
        seems_late: None,
        calls_all: false,
    };
    talk.chat.add(said(Author::Peer(PeerId(1)), "Leo", "Bora jogar hoje?"));
    talk.chat.add(said(Author::Me(1), "Leo", "Bora! Abro a sala às nove."));
    let old = Line {
        since: Some(1_790_000_000),
        time: None,
        files: vec![FileCard {
            id: FileId { owner: Some(crate::past::OLD), number: 1 },
            name: "mapa.png".into(),
            size: 2_400_000,
            from: "Leo".into(),
            picture: None,
            mine: None,
            passing: false,
        }],
        ..said(Author::Peer(PeerId(1)), "Leo", "Olha onde eu parei")
    };
    talk.chat.precede(&[old]);
    let late = said(Author::Me(0), "Leo", "Você está aí?");
    talk.chat.add(Line { waits_for: Some("Leo".into()), ..late });
    for words in ["1", "2", "**3** e pronto"] {
        talk.chat.add(said(Author::Me(0), "Leo", words));
    }
    photo("amigos-conversa", true, USUAL, amid(&saved, &all).view());
    all.is_large = true;
    photo("amigos-chat", true, USUAL, amid(&saved, &all).view());
    // Os efeitos em volta da foto: na chamada, no perfil e onde se escolhe.
    let mut around = Portraits::default();
    for (index, ready) in (0..).zip(crate::effect::Ready::ALL) {
        let made = ready.made().unwrap();
        let look = nekoyobu_network::Look {
            still: Some(made.photo.into()),
            motion: made.motion.map(Into::into),
        };
        around.set_effect((index > 0).then(|| PeerId(index - 1)), look);
    }
    let around: &Portraits = Box::leak(Box::new(around));
    let there = room(4);
    let usual = tiles().remove(1);
    let names = [None, Some(0), Some(1), Some(2), Some(3)];
    let present: Vec<_> = names
        .map(|id| Tile {
            owner: Owner::Person(id.map(PeerId)),
            name: "Leo".into(),
            ..usual.clone()
        })
        .into();
    let worn = CallView { portraits: around, tiles: &present, ..call(pt, &there, &[]) };
    photo("efeitos-chamada", true, USUAL, worn.view());
    for (index, name) in (0..).zip(["fogo", "neve", "petalas"]) {
        let effect = around.effect((index > 0).then(|| PeerId(index - 1)));
        let who = || Profile { effect, banner: Some(&wide), ..stranger(pt, false) };
        let corner = super::peek::Spot::At(Some((20.0, 20.0).into()));
        let small = super::peek::float(who().small(None), corner);
        let card = super::dialog::over(None, who().view(), Some(Message::Never));
        let both = iced::widget::stack![card, small];
        photo(&format!("efeitos-perfil-{name}"), true, USUAL, both.into());
    }
    for (name, t, dark, size) in
        [("efeitos-escolher", pt, true, USUAL), ("efeitos-escolher-min-es", es, false, SMALLEST)]
    {
        let page = preferences(t, Tab::Profile, &sounds, &devices);
        let page = Preferences { portraits: around, ..page };
        photo(name, dark, size, page.view());
    }
    photo("amigos-chat-largo", true, WIDE, amid(&saved, &all).view());
    photo("amigos-chat-min-es", false, SMALLEST, Home { dark: false, ..amid_es(&all) }.view());
    all.is_large = false;
    let side = Some(Side::Friends);
    let beside = CallView { side, friends: friends(pt, &all), ..call(pt, &some, &speaking) };
    photo("chamada-amigos", true, USUAL, beside.view());
    all.open = Some(PublicKey([3; 32]));
    photo("amigos-conversa-min-es", false, SMALLEST, Home { dark: false, ..amid_es(&all) }.view());
    let off = FriendsView { is_on: false, ..friends(pt, &all) };
    photo("amigos-desligada", true, USUAL, Home { friends: off, ..home(pt) }.view());
    // O firewall bloqueando, e uma rede restrita.
    let page = Preferences {
        devices: Lobby { firewall: Firewall::Blocked, ..lobby(pt, &devices) },
        nat: Some(NatTest::Done(Nat::Strict)),
        ..preferences(pt, Tab::Connection, &sounds, &devices)
    };
    photo("firewall-pref", true, USUAL, page.view());
    // O menu do ícone ao lado do relógio, na janela dele.
    {
        use super::tray::{Call, Menu, Page};
        let mut deaf = MuteState::new(false);
        deaf.toggle_deafen();
        let call = |mute, is_sharing| {
            let lasted = std::time::Duration::from_secs(1452);
            Some(Call { room: "Sala de Gabriel", lasted, mute, is_sharing })
        };
        let quiet = MuteState::new(false);
        for (name, call, dark, page) in [
            ("bandeja", None, true, Page::Main),
            ("bandeja-status", None, true, Page::Moods),
            ("bandeja-chamada", call(quiet, false), true, Page::Main),
            ("bandeja-chamada-es", call(MuteState::new(true), true), false, Page::Main),
            ("bandeja-surda", call(deaf, false), true, Page::Main),
            ("bandeja-encerrar", call(quiet, false), true, Page::Quit),
        ] {
            let t = if dark { pt } else { es };
            let menu = Menu { t, dark, call, has_profile: true, mood: Mood::Online, page };
            photo(name, dark, menu.size(), menu.view());
        }
    }
    // Privacidade, denúncia e termos.
    let (log, about) = threat();
    let logs = [log.clone(), crate::journal::CallLog { room: "Toca".into(), ..log.clone() }];
    let blocked = [(PublicKey([9; 32]), "Eva".to_owned())];
    let filled = Safety { calls: Some(&logs), blocked: &blocked, friends: true, approval: true };
    let page =
        |t, safety| Preferences { safety, ..preferences(t, Tab::Privacy, &sounds, &devices) };
    photo("privacidade", true, Size::new(1280.0, 1000.0), page(pt, filled).view());
    photo("privacidade-larga", true, WIDE, page(pt, filled).view());
    let many = vec![log.clone(); 9];
    let lots = Safety { calls: Some(&many), ..filled };
    photo("privacidade-muitas", true, Size::new(1280.0, 1000.0), page(pt, lots).view());
    photo("privacidade-todas", true, USUAL, safety::all_calls(pt, &many, None));
    photo("privacidade-todas-min-es", false, SMALLEST, safety::all_calls(es, &many, None));
    photo("sobre", true, USUAL, preferences(pt, Tab::About, &sounds, &devices).view());
    let nothing = Safety { calls: Some(&[]), blocked: &[], friends: true, approval: true };
    photo("privacidade-min-es", false, SMALLEST, page(es, nothing).view());
    let draft = safety::Draft {
        marked: vec![1],
        reason: String::new(),
        has_crew: true,
        log,
        about,
        blocks: true,
    };
    photo("denuncia", true, USUAL, safety::report(pt, &draft, None));
    let bureau = crate::app::bureau_for_photos();
    for (name, showing, asks) in [
        ("equipe", None, false),
        ("equipe-caso", Some("A"), false),
        ("equipe-banir", Some("A"), true),
        ("equipe-recurso", Some("R"), false),
    ] {
        let (me, crew, mut bureau) = bureau.clone();
        bureau.show(showing);
        bureau.asks_ban = asks;
        let desk = Some(super::bureau::Desk { bureau: &bureau, me, crew: &crew });
        for (name, t, size) in
            [(name.to_owned(), pt, USUAL), (format!("{name}-min-es"), es, SMALLEST)]
        {
            let page = Preferences { desk, ..preferences(t, Tab::Staff, &sounds, &devices) };
            let ask = asks.then(|| super::bureau::banning(t, &bureau, None));
            let layers = iced::widget::stack![page.view()].push(ask);
            photo(&name, true, size, layers.into());
        }
    }
    photo("denuncia-min-es", false, SMALLEST, safety::report(es, &draft, None));
    photo("termos", true, USUAL, safety::terms(pt, None));
    photo("termos-clara", false, USUAL, safety::terms(pt, None));
    photo("termos-estreita", true, Size::new(860.0, 700.0), safety::terms(pt, None));
    photo("termos-min-es", false, SMALLEST, safety::terms(es, None));
    // Texto e imagens em uma mensagem só, e as que ainda não foram, à vista antes de enviar.
    let (mut group, transfers) = groups_chat();
    let grouped = Snapshot { transfers, ..room(4) };
    let tall = Size::new(1280.0, 1000.0);
    for (name, count, size) in
        [("anexos-uma", 1, tall), ("anexos-dez", 10, tall), ("anexos-min", 10, SMALLEST)]
    {
        group.files = sketches(count);
        let view = CallView { side: Some(Side::Chat), chat: &group, ..call(pt, &grouped, &[]) };
        photo(name, true, size, view.view());
    }
    let view = CallView { dropping: true, ..call(pt, &some, &[]) };
    photo("arquivos-soltar", true, USUAL, view.view());
    let mut unread = Chat::default();
    for _ in 0..12 {
        unread.announce("Privada de Ana Clara".into(), "Já volto pro microfone.");
    }

    let closed = CallView { chat: &unread, ..call(pt, &some, &speaking) };
    photo("chat-aviso", true, USUAL, closed.view());
    unread.read();
    unread.choose(Recipient { id: Some(PeerId(9)), name: "Duda".into() });
    let lost = CallView {
        dark: false,
        side: Some(Side::Chat),
        chat: &unread,
        ..call(es, &some, &speaking)
    };
    photo("chat-min-es", false, SMALLEST, lost.view());
    let (searching, none) = (CameraPage::default(), CameraPage { cameras: Some(Vec::new()) });
    let choosing = CallView { camera: Some(&none), ..call(pt, &some, &speaking) };
    photo("camera-nenhuma", true, USUAL, choosing.view());
    let choosing = CallView { dark: false, camera: Some(&searching), ..call(es, &some, &[]) };
    photo("camera-min-es", false, SMALLEST, choosing.view());
    // O caso mais apertado: tudo ligado na menor janela.
    let crowded =
        CallView { camera_on: true, sharing: Some(Some(false)), ..call(en, &some, &speaking) };
    photo("barra-min-en", true, SMALLEST, crowded.view());
    photo("barra", true, USUAL, CallView { camera_on: true, ..call(pt, &some, &[]) }.view());
    let mut mute = MuteState::default();
    mute.toggle_deafen();
    let missing =
        CallView { mute, am_speaking: false, has_microphone: false, ..call(en, &full, &speaking) };
    photo("chamada-min-en", true, SMALLEST, missing.view());
    let asking = CallView {
        dark: false,
        question: Some(Question::Remove(PeerId(0))),
        ..call(pt, &some, &speaking)
    };
    photo("encerrar", false, USUAL, asking.view());
    let entering = Snapshot { phase: Phase::Entering, ..room(0) };
    photo("entrando", true, USUAL, call(pt, &entering, &[]).view());
    photo("pref-voz", true, USUAL, preferences(pt, Tab::Voice, &sounds, &devices).view());
    let keys = preferences(pt, Tab::Keys, &sounds, &devices);
    photo("pref-atalhos", true, USUAL, keys.view());
    let keys = Preferences {
        shortcuts: Box::leak(Box::new(Shortcuts { push_to_talk: true, ..Shortcuts::default() })),
        recording: Some(Action::Talk),
        robbed: Some(Action::ToggleMic),
        ..preferences(es, Tab::Keys, &sounds, &devices)
    };
    photo("pref-atalhos-min-es", false, SMALLEST, keys.view());
    let mut push = MuteState::default();
    push.set_push_to_talk(true);
    push.hold_to_talk(true);
    photo("barra-falando", true, USUAL, CallView { mute: push, ..call(pt, &some, &[]) }.view());
    photo("pref-sons", false, USUAL, preferences(es, Tab::Sounds, &sounds, &devices).view());
    let look = preferences(en, Tab::Look, &sounds, &devices);
    photo("pref-visual", true, SMALLEST, look.view());
    let answer = ServersTest::Done(vec![true, false]);
    let tested = Preferences {
        servers_test: Some(&answer),
        ..preferences(pt, Tab::Connection, &sounds, &devices)
    };
    photo("pref-conexao", true, USUAL, tested.view());
    photo(
        "pref-conexao-min",
        false,
        SMALLEST,
        preferences(es, Tab::Connection, &sounds, &devices).view(),
    );

    let page = share_page(Kinds::Windows, Some(SourceId::Window(3)));
    photo("tela-janelas", true, Size::new(1264.0, 1000.0), share(pt, &page).view());
    photo("tela-janelas-min-es", false, SMALLEST, share(es, &page).view());
    let small = Size::new(1428.0, 753.0);
    let whole = iced::widget::stack![share(pt, &page).view(), super::frame::around(false)];
    // Um nome sem espaços, mais comprido que o cartão.
    let mut long = linked_chat();
    if let Some(card) = &mut long.lines[0].preview {
        card.title =
            "Tem Um Moleque Que É Autista Todo Dia (@tem.um.moleque.que.e.autista.todo.dia) \
                      • Instagram reel"
                .into();
    }
    let open = CallView { side: Some(Side::Chat), chat: &long, ..call(pt, &some, &[]) };
    photo("link-comprido", true, Size::new(840.0, 1100.0), open.view());
    photo("tela-janelas-baixa", true, small, whole.into());
    let mut page = share_page(Kinds::Region, Some(SourceId::Monitor(1)));
    page.update(ShareMessage::Region(Region { x: 0.2, y: 0.3, width: 0.5, height: 0.4 }));
    page.update(ShareMessage::Sound(SoundChoice::Programs));
    page.update(ShareMessage::Program(4, true));
    let mut linux = Page::new(SharedSound::Window, None);
    let picked = |sources| {
        let programs = vec![(4, "Firefox".into())];
        ShareMessage::Found(Found { sources, sound: true, programs, system_picks: true })
    };
    linux.update(picked(Vec::new()));
    linux.update(ShareMessage::Refused("org.freedesktop.portal.ScreenCast".into()));
    photo("tela-linux-vazia", false, SMALLEST, share(es, &linux).view());
    let source = |id| Choosable {
        source: Source {
            id,
            name: String::new(),
            size: (1920, 1080),
            hertz: 0,
            process: None,
            is_primary: false,
        },
        picture: Some(picture((480, 270))),
    };
    linux.update(picked(vec![source(SourceId::Window(2)), source(SourceId::Monitor(1))]));
    linux.update(ShareMessage::Sound(SoundChoice::Programs));
    photo("tela-linux", true, USUAL, share(pt, &linux).view());
    photo("tela-regiao", true, Size::new(1264.0, 1500.0), share(pt, &page).view());
    // Com um monitor só, a imagem dele ocupa o lugar da lista.
    let mut alone = share_page(Kinds::Monitors, None);
    let found = alone_with(&alone);
    alone.update(found);
    let frost = Box::leak(Box::new(blurred(call(pt, &some, &speaking).view())));
    photo("tela-monitor", true, USUAL, Share { frost: Some(frost), ..share(pt, &alone) }.view());
    photo("tela-monitor-min-es", false, SMALLEST, share(es, &alone).view());
    alone.update(ShareMessage::Kinds(Kinds::Region));
    alone.update(ShareMessage::Region(Region { x: 0.2, y: 0.3, width: 0.5, height: 0.4 }));
    photo("tela-uma-regiao", true, USUAL, Share { frost: Some(frost), ..share(pt, &alone) }.view());
    let none = share_page(Kinds::Windows, None);
    photo("tela-nada", true, WIDE, Share { frost: Some(frost), ..share(pt, &none) }.view());
    let asking = crate::app::Locked::shown("Toca dos gatos".into(), true);
    photo("sala-pin", true, USUAL, super::doors::room_pin(pt, &asking, Some(frost)));
    // Uma câmera que em 4K só vai a 30.
    let video = nekoyobu_storage::Video { camera_height: 2160, ..video().clone() };
    let choosing = |t| CameraView {
        t,
        page: cameras(),
        video: &video,
        preview: None,
        modes: vec![(2160, 30), (1440, 30), (1080, 60)],
        trouble: None,
        frost: Some(frost),
    };
    photo("camera-4k", true, USUAL, choosing(pt).view());
    photo("camera-4k-min-es", false, SMALLEST, choosing(es).view());
    let mut shown = tiles();
    shown[0].watchers = vec![None, Some(PeerId(1))];
    let mut watched = tiles();
    watched[2].viewers = 2;
    watched[2].watchers = vec![Some(PeerId(0)), Some(PeerId(1))];
    let staged = |focus, shown| CallView {
        tiles: shown,
        focus,
        sharing: Some(Some(false)),
        ..call(pt, &some, &speaking)
    };
    let everyone = everyone_and(&shown);
    photo("palco", true, USUAL, staged(None, &everyone).view());
    photo("palco-min", true, SMALLEST, staged(None, &everyone).view());
    let leo = Some(Owner::Peer(PeerId(0)));
    photo("palco-destaque", true, USUAL, staged(leo, &shown).view());
    photo("palco-destaque-min", true, SMALLEST, staged(leo, &shown).view());
    let options =
        CallView { menu: menu(Target::Tile(Owner::Me), 1270.0, 700.0), ..staged(None, &watched) };
    photo("palco-opcoes", true, USUAL, options.view());
    let options = CallView {
        menu: menu(Target::Tile(Owner::Peer(PeerId(0))), 400.0, 200.0),
        ..staged(leo, &shown)
    };
    photo("palco-opcoes-min", true, SMALLEST, options.view());
    let mut loud = shown.clone();
    loud[0].volume = Some(150);
    let options = |dark, size: Size| {
        let options = CallView {
            menu: menu(Target::Tile(Owner::Peer(PeerId(0))), 400.0, 160.0),
            ..staged(None, &loud)
        };
        photo(if dark { "volume" } else { "volume-claro" }, dark, size, options.view());
    };
    options(true, USUAL);
    options(false, USUAL);
    let mut sized = tiles();
    sized[0].size = 2.4;
    let camera = |owner, name: &str| Tile {
        owner,
        name: name.into(),
        volume: Some(100),
        ..tiles().remove(1)
    };
    let extra = [
        camera(Owner::Camera(None), "Gabriel"),
        camera(Owner::Camera(Some(PeerId(2))), "Ana Clara"),
    ];
    sized.extend(extra.clone());
    let three = tiles();
    photo("palco-tres", true, USUAL, staged(None, &three).view());
    photo("palco-uma", true, USUAL, staged(None, &three[..1]).view());
    photo("palco-tamanhos", true, USUAL, staged(None, &sized).view());
    let mut faces = extra.to_vec();
    faces.extend(
        [(0, "Leo"), (1, "Bia"), (3, "Mateus")].map(|(id, name)| Tile {
            screen: None,
            ..camera(Owner::Person(Some(PeerId(id))), name)
        }),
    );
    let only = CallView { sharing: None, camera_on: true, ..staged(None, &faces) };
    photo("palco-cameras", true, USUAL, only.view());
    let alone_on_air = everyone_and(&watched[2..]);
    let mine = CallView { dark: false, sharing: Some(Some(true)), ..staged(None, &alone_on_air) };
    photo("palco-minha", false, USUAL, mine.view());
    let mut veiled = everyone_and(&watched);
    let hide =
        |tile: &mut Tile| tile.veil = tile.picture.as_ref().and_then(crate::pictures::veiled);
    veiled.iter_mut().filter(|tile| tile.owner == Owner::Me).for_each(hide);
    photo("palco-desfocada", true, USUAL, staged(None, &veiled).view());
    photo("palco-desfocada-min", true, SMALLEST, staged(None, &veiled).view());
    let alone: Vec<_> = veiled.iter().filter(|it| it.owner == Owner::Me).cloned().collect();
    let alone = everyone_and(&alone);
    photo("palco-desfocada-so", true, USUAL, staged(None, &alone).view());
    let full = CallView { full_screen: Some(true), ..staged(leo, &shown) };
    photo("palco-cheia", true, USUAL, full.view());
    photo("palco-cheia-min", true, SMALLEST, CallView { t: es, ..full }.view());
    photo("pref-transmissao", true, USUAL, preferences(pt, Tab::Stream, &sounds, &devices).view());

    let mut busy = room(4);
    let panel =
        CallView { side: Some(Side::People), leave_menu: true, ..call(pt, &busy, &speaking) };
    photo("painel", true, Size::new(1280.0, 1300.0), panel.view());
    let mut quiet = MuteState::default();
    quiet.toggle_mic();
    let small = |hovered| Float {
        nickname: "Gabriel",
        snapshot: &some,
        tiles: &[],
        faces: &[],
        shows: None,
        heard: Heard { speaking: &speaking, silenced: &[] },
        am_speaking: false,
        mute: quiet,
        portraits: portraits(),
        hovered,
    };
    photo("flutuante", true, super::float::USUAL, small(false).view());
    let crowd = Float { snapshot: &room(14), ..small(false) };
    photo("flutuante-cheia", true, super::float::SMALLEST, crowd.view());
    photo("flutuante-mouse", true, super::float::SMALLEST, small(true).view());
    let owner = Snapshot { is_host: false, ..room(2) };
    let tall = CallView { side: Some(Side::People), ..call(pt, &owner, &speaking) };
    photo("painel-dono", true, Size::new(1000.0, 1000.0), tall.view());
    busy.phase = Phase::Reconnecting;
    busy.is_host = false;
    let small = CallView { dark: false, side: Some(Side::People), ..call(es, &busy, &speaking) };
    photo("painel-min-es", false, SMALLEST, small.view());
    let mut wide = room(0);
    wide.reach = Reach::MeetingDown;
    photo("vazia-bloqueada-min", true, SMALLEST, call(pt, &wide, &[]).view());
    wide.reach = Reach::Meeting;
    let met = wide.invite.as_mut().unwrap();
    met.server = Some("turma.exemplo.workers.dev".into());
    photo("vazia-encontro", true, USUAL, call(pt, &wide, &[]).view());
    wide.invite = None;
    wide.reach = Reach::Checking;
    photo("vazia-preparando", true, USUAL, call(pt, &wide, &[]).view());
}

/// Quem está ausente ou ocupado se lê na lista de membros. Quem está online tem só a bolinha.
#[test]
fn members_tell_how_they_are() {
    let (servers, mut hubs) = lively_hub();
    let leo = |hubs: &mut Hubs, mood, online| {
        (hubs.lives[0].state.members[1].mood, hubs.lives[0].state.members[1].online) =
            (mood, online);
    };
    for language in Language::ALL {
        let t = language.texts();
        let has = |hubs: &Hubs, words: &str| {
            let page = hub_view(t, &servers, hubs).view(HubPage::Talk(0));
            simulate(page, USUAL).find(words).is_ok()
        };
        for (mood, words) in [(Mood::Away, t.moods.away), (Mood::Busy, t.moods.busy)] {
            leo(&mut hubs, Mood::Online, true);
            assert!(!has(&hubs, words), "{words}");
            leo(&mut hubs, mood, true);
            assert!(has(&hubs, words), "{words}");
            // Fora do ar, o que havia antes não vale mais.
            leo(&mut hubs, mood, false);
            assert!(!has(&hubs, words), "{words}");
        }
    }
}

/// Um bot aparece na lista, e não conta como uma pessoa online.
#[test]
fn bots_are_not_counted_as_people() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = lively_hub();
    let has = |hubs: &Hubs, words: &str| {
        let page = hub_view(t, &servers, hubs).view(HubPage::Talk(0));
        simulate(page, USUAL).find(words).is_ok()
    };
    let staff = |count: usize| format!("{} · {count}", t.hub.staff.to_uppercase());
    let bots = |count: usize| format!("{} · {count}", t.hub.bots.to_uppercase());
    hubs.lives[0].state.members[2].online = true;
    assert_eq!(hubs.lives[0].state.online(), 3);
    assert!(has(&hubs, &staff(2)) && has(&hubs, &format!("{} · 1", t.moods.online.to_uppercase())));
    hubs.lives[0].state.members[1].bot = true;
    hubs.lives[0].state.members[2].bot = true;
    assert_eq!(hubs.lives[0].state.online(), 1);
    // Quem cuida do servidor continua com quem cuida. Os outros bots têm um grupo só deles.
    assert!(has(&hubs, &(t.hub.online)("1")) && has(&hubs, &staff(2)));
    assert!(has(&hubs, &bots(1)) && has(&hubs, "Bia Fernandes"));
}

/// Um bot tem a marca ao lado do nome, e ninguém lhe pede amizade por ali. A de antes da 0.20.0 dá
/// para tirar, e não para pôr: agora um bot é criado como um.
#[test]
fn nobody_befriends_a_bot() {
    let (servers, mut hubs) = lively_hub();
    let bia = PublicKey([3; 32]);
    hubs.lives[0].state.keeps = true;
    hubs.page = Some(HubPage::Talk(0));
    for language in Language::ALL {
        let t = language.texts();
        for (is_bot, made) in [(false, false), (true, false), (true, true)] {
            let member = &mut hubs.lives[0].state.members[2];
            (member.bot, member.made) = (is_bot, made);
            let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
            assert_eq!(simulate(page, USUAL).find(t.hub.bot).is_ok(), is_bot);
            let items = hub_view(t, &servers, &hubs).member_options(0, bia);
            let unmarks = items.iter().any(|item| {
                matches!(item, Item::Action(label, Message::Hub(HubMessage::Bot(0, key, false)))
                    if *label == t.hub.bot_unmark && *key == bia)
            });
            assert_eq!(unmarks, is_bot && !made);
            let profile = stranger(t, is_bot);
            assert_eq!(simulate(profile.view(), USUAL).find(t.friends.add_short).is_ok(), !is_bot);
        }
    }
}

/// A opção do GIF só aparece em quem tem um, e manda o contrário do que está.
#[test]
fn only_a_moving_photo_waits_for_the_voice() {
    let (sounds, devices) = (Sounds::default(), choices());
    for language in Language::ALL {
        let t = language.texts();
        for (motion, is_on) in
            [(None, None), (Some(b"BANDOGIF"), Some(false)), (Some(b"NEKOFALA"), Some(true))]
        {
            let mut portraits = Portraits::default();
            portraits.set(None, Some(picture_file().into()), motion.map(|it| it.to_vec().into()));
            let view = || {
                Preferences {
                    portraits: &portraits,
                    ..preferences(t, Tab::Profile, &sounds, &devices)
                }
                .view()
            };
            let has =
                simulate(view(), Size::new(1264.0, 1500.0)).find(t.prefs.photo_talking).is_ok();
            assert_eq!(has, is_on.is_some());
            if let Some(is_on) = is_on {
                let sent = keyboard::sent_by(view(), Size::new(1264.0, 1500.0));
                let is_it = |it: &Message| matches!(it, Message::Photo(crate::app::PhotoMessage::OnlyTalking(on)) if *on != is_on);
                assert!(sent.iter().any(is_it), "{sent:?}");
            }
        }
    }
}

/// Cada aviso aceita um som da pessoa, e só os trocados têm como voltar.
#[test]
fn every_sound_can_be_changed_and_restored() {
    use crate::app::OwnSound;
    use nekoyobu_audio::Cue;
    let devices = choices();
    let own = std::collections::BTreeMap::from([("mic_on".to_owned(), "gato.mp3".to_owned())]);
    let (usual, changed) = (Sounds::default(), Sounds { own, ..Sounds::default() });
    for language in Language::ALL {
        let t = language.texts();
        for size in [Size::new(1264.0, 1500.0), Size::new(SMALLEST.width, 1500.0)] {
            let page = |sounds| {
                let seeking = Box::leak(Box::new(super::preferences::Seeking {
                    cues: super::preferences::CueGroup::Audio,
                    ..Default::default()
                }));
                Preferences { seeking, ..preferences(t, Tab::Sounds, sounds, &devices) }.view()
            };
            assert!(simulate(page(&usual), size).find(t.prefs.sounds_back).is_err());
            assert!(simulate(page(&changed), size).find("gato.mp3").is_ok());
            let sent = click(page(&changed), size, t.prefs.sounds_back);
            assert!(matches!(sent[..], [Message::OwnSound(OwnSound::RestoreAll)]), "{sent:?}");
            if language == Language::PortugueseBrazil {
                let sent = keyboard::sent_by(page(&changed), size);
                let count = |is_it: fn(&OwnSound) -> bool| {
                    let all = sent.iter().filter_map(|it| match it {
                        Message::OwnSound(it) => Some(it),
                        _ => None,
                    });
                    all.filter(|it| is_it(it)).count()
                };
                assert!(count(|it| matches!(it, OwnSound::Choose(Cue::MicOff))) > 0);
                assert!(count(|it| matches!(it, OwnSound::Restore(Cue::MicOn))) > 0);
                assert_eq!(count(|it| matches!(it, OwnSound::Restore(Cue::MicOff))), 0);
            }
        }
    }
}

/// Convites, bots, apelido, música, quem escreve e o canal de quem está ausente: o que se clica manda
/// o que se espera, nos três idiomas e na menor janela.
#[test]
fn what_is_new_in_a_server_works_with_a_click() {
    let (servers, mut hubs) = newest_hub();
    let send = |t, hubs: &Hubs, page, words: &str| {
        click(hub_view(t, &servers, hubs).view(page), TALL, words)
    };
    const TALL: Size = Size::new(1500.0, 3200.0);
    let page = HubPage::Manage(0);
    hubs.page = Some(page);
    for language in Language::ALL {
        let t = language.texts();
        opened(&mut hubs, &servers, crate::app::Section::Members);
        let sent = send(t, &hubs, page, t.hub.invite_new);
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Open(Some(HubDialog::Invite)))]));
        opened(&mut hubs, &servers, crate::app::Section::Bots);
        let sent = send(t, &hubs, page, t.hub.bot_new);
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Open(Some(HubDialog::Bot)))]));
        // O canal da rádio só se escolhe em um servidor que o guarda.
        for radio in [None, Some(0)] {
            let mut hubs = newest_hub().1;
            hubs.page = Some(page);
            opened(&mut hubs, &servers, crate::app::Section::Bots);
            hubs.lives[0].state.rules =
                Some(nekoyobu_hub::Rules { radio, ..nekoyobu_hub::Rules::default() });
            let mut screen = simulate(hub_view(t, &servers, &hubs).view(page), USUAL);
            assert_eq!(screen.find(t.hub.radio_room).is_ok(), radio.is_some());
        }
        for (dialog, words) in [
            (HubDialog::Invite, t.hub.invite_new),
            (HubDialog::Nick(0, PublicKey([2; 32])), t.hub.save),
        ] {
            for size in [USUAL, SMALLEST] {
                let view = hub_view(t, &servers, &hubs).dialog(dialog, None);
                let sent = keyboard::sent_by(view, size);
                let is_it = |it: &Message| {
                    matches!(
                        (it, dialog),
                        (Message::Hub(HubMessage::More(MoreMessage::Invite)), HubDialog::Invite)
                            | (Message::Hub(HubMessage::More(MoreMessage::SaveNick)), _)
                    )
                };
                assert!(sent.iter().any(is_it), "{words}: {sent:?}");
            }
        }
        // Sem nome, o bot não se cria. Criado, a chave aparece inteira e se copia.
        let view = |hubs: &Hubs| {
            let sent =
                keyboard::sent_by(hub_view(t, &servers, hubs).dialog(HubDialog::Bot, None), USUAL);
            sent.iter().any(|it| matches!(it, Message::Hub(HubMessage::More(MoreMessage::MakeBot))))
        };
        hubs.more.bot.clear();
        assert!(!view(&hubs));
        hubs.more.bot = "DJ".into();
        assert!(view(&hubs));
        let bot = nekoyobu_hub::BotKey {
            address: "a.com".into(),
            server: PublicKey([9; 32]),
            seed: [1; 32],
        };
        hubs.more.made = Some(bot.clone());
        let mut screen =
            simulate(hub_view(t, &servers, &hubs).dialog(HubDialog::Bot, None), SMALLEST);
        assert!(screen.find(bot.to_string()).is_ok());
        drop(screen);
        hubs.more.made = None;
        // Quem escreve aparece em cima do campo, no canal dele.
        hubs.lives[0].state.typing[0].2 = std::time::Instant::now();
        let mut talk = simulate(hub_view(t, &servers, &hubs).view(HubPage::Talk(0)), USUAL);
        assert!(talk.find((t.hub.typing_one)("Leozinho")).is_ok());
    }
}

/// Um servidor de nível 5, com tudo o que a 0.20.0 trouxe.
fn newest_hub() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Invitation, Named, Rest};
    let (servers, mut hubs) = lively_hub();
    let state = &mut hubs.lives[0].state;
    (state.is_newest, state.keeps) = (true, true);
    let by = Named { key: PublicKey([1; 32]), name: "Gabriel".into() };
    let soon = crate::journal::now() + 3 * 3600 * 1000 + 5_000;
    let invite = |code: &str, until, left, grade| Invitation {
        code: code.into(),
        by: by.clone(),
        until,
        left,
        grade,
    };
    state.grades =
        vec![Grade { id: 1, name: "Visita".into(), color: 2, powers: Vec::new(), apart: None }];
    state.invites = vec![
        invite("K7QW-2MRT-XH4P-ZN8C", Some(soon), Some(5), Some(1)),
        invite("CASW-AVAB-KXLR-HTKY", None, None, None),
    ];
    state.rest = Some(Rest { voice: 1, minutes: 15 });
    let leo = &mut state.members[1];
    (leo.real, leo.name, leo.color) = (Some("Leo".into()), "Leozinho".into(), Some(3));
    let robot = nekoyobu_hub::Member {
        key: PublicKey([8; 32]),
        name: "DJ da toca".into(),
        role: nekoyobu_hub::Role::Member,
        bot: true,
        made: true,
        real: None,
        color: None,
        grades: Vec::new(),
        ..state.members[0].clone()
    };
    state.members.push(robot);
    state.typing = vec![(1, PublicKey([2; 32]), std::time::Instant::now())];
    hubs.more.nick = "Leozinho".into();
    hubs.more.color = Some(3);
    hubs.more.hours = Some(24);
    (servers, hubs)
}

/// Um canal trancado, um só de Leo e Bia, um pedido à espera e um que não vejo.
fn door_hub() -> (Vec<SavedServer>, Hubs) {
    use nekoyobu_hub::{Apart, Named, Proposal};
    let (servers, mut hubs) = lively_hub();
    let named = |number: u8, name: &str| Named { key: PublicKey([number; 32]), name: name.into() };
    let some = vec![named(2, "Leo"), named(3, "Bia Fernandes")];
    let state = &mut hubs.lives[0].state;
    state.keeps = true;
    state.channels[1].locked = Some(true);
    state.voices[1].locked = Some(true);
    state.channels[2].circle = Some(some.iter().map(|it| it.key).collect());
    state.circles.apart =
        vec![Apart { of: Sign::Text(90), place: "# surpresa".into(), people: some.clone() }];
    state.circles.proposals = vec![Proposal {
        id: 7,
        of: Sign::Text(1),
        place: "# geral".into(),
        by: some[0].clone(),
        people: some,
        waiting: vec![named(1, "Gabriel")],
    }];
    hubs.page = Some(HubPage::Talk(0));
    (servers, hubs)
}

/// Sem o PIN não há conversa nem onde escrever, e quem administra responde aos pedidos.
#[test]
fn a_closed_channel_asks_for_its_pin() {
    use crate::app::DoorMessage;
    let (servers, mut hubs) = door_hub();
    let (voice, locked) = (hubs.lives[0].state.voices[1].id, hubs.lives[0].state.channels[1].id);
    for language in Language::ALL {
        let t = language.texts();
        for size in [USUAL, SMALLEST] {
            hubs.lives[0].channel = Some(locked);
            hubs.pin = "1234".into();
            let page = || hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
            let mut seen = simulate(page(), size);
            assert!(seen.find((t.hub.pin_ask)("# jogos").as_str()).is_ok());
            assert!(seen.find(t.chat.hint).is_err(), "não há onde escrever");
            let sent = click(page(), size, t.hub.enter);
            let is_it = |it: &Message| {
                matches!(it, Message::Hub(HubMessage::Door(DoorMessage::Unlock(0, Sign::Text(id))))
                    if *id == locked)
            };
            assert!(sent.iter().any(is_it), "{sent:?}");
            drop(seen);
            let dialog = HubDialog::Pin(0, Sign::Voice(voice));
            let dialog = hub_view(t, &servers, &hubs).dialog(dialog, None);
            let sent = click(dialog, size, t.hub.enter);
            assert!(matches!(
                sent[..],
                [Message::Hub(HubMessage::Door(DoorMessage::Unlock(0, Sign::Voice(_))))]
            ));
            let manage = hub_view(t, &servers, &hubs).view(HubPage::Manage(0));
            let sent = click(manage, size, t.hub.some_agree);
            assert!(matches!(
                sent[..],
                [Message::Hub(HubMessage::Door(DoorMessage::Answer(7, true)))]
            ));
            hubs.pin.clear();
            let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
            assert!(click(page, size, t.hub.enter).is_empty(), "sem PIN, nada");
        }
        hubs.some = vec![PublicKey([2; 32])];
        let dialog = hub_view(t, &servers, &hubs).dialog(HubDialog::Circle(Sign::Text(1)), None);
        let sent = click(dialog, USUAL, t.hub.some_ask);
        assert!(matches!(sent[..], [Message::Hub(HubMessage::Door(DoorMessage::Ask(_)))]));
    }
}

/// Com a barra, a lista mostra só os comandos que a pessoa pode dar, e um clique o deixa escrito.
#[test]
fn commands_are_offered_while_writing() {
    for language in Language::ALL {
        let t = language.texts();
        for size in [SMALLEST, USUAL] {
            for (role, sees) in
                [(nekoyobu_hub::Role::Owner, true), (nekoyobu_hub::Role::Member, false)]
            {
                let (servers, mut hubs) = hub(role);
                let channel = hubs.lives[0].state.channels[0].id;
                hubs.lives[0].channel = Some(channel);
                hubs.lives[0].talk.chat.write("/ban");
                let view = || hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
                let found = simulate(view(), size).find("/ban").is_ok();
                assert_eq!(found && sees, sees, "{language:?} {size:?}");
                if sees {
                    let sent = click(view(), size, t.orders.ban);
                    assert!(
                        matches!(&sent[..], [Message::Hub(HubMessage::Order(_, it))] if it == "/ban"),
                        "{sent:?}"
                    );
                } else {
                    assert!(simulate(view(), size).find(t.orders.ban).is_err());
                }
            }
        }
    }
}

/// Como `photos`, com os comandos e a ficha de alguém.
#[test]
#[ignore = "grava imagens em target/telas"]
fn photo_of_the_commands() {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    for (name, language, size) in [
        ("comandos", Language::PortugueseBrazil, USUAL),
        ("comandos-min", Language::Spanish, SMALLEST),
        ("comandos-info", Language::PortugueseBrazil, USUAL),
        ("comandos-dban", Language::PortugueseBrazil, USUAL),
    ] {
        let t = language.texts();
        let (servers, mut hubs) = hub(nekoyobu_hub::Role::Owner);
        let live = &mut hubs.lives[0];
        live.channel = Some(live.state.channels[0].id);
        live.talk.chat.write("/");
        let who = live.state.members[1].clone();
        let named = nekoyobu_hub::Named { key: who.key, name: who.name };
        let by = nekoyobu_hub::Named { name: "Ana".into(), ..named.clone() };
        let punished = |penalty, hours, reason: &str| nekoyobu_hub::Record {
            id: 1,
            at: 1_790_000_000_000,
            by: by.clone(),
            deed: nekoyobu_hub::Deed::Punished {
                who: named.clone(),
                penalty,
                hours,
                reason: reason.into(),
            },
        };
        let all = vec![
            punished(nekoyobu_hub::Penalty::Mute, Some(2), "barulho"),
            punished(nekoyobu_hub::Penalty::Warn, None, "sem gritar"),
        ];
        live.state.about = Some((who.key, Some(1_780_000_000_000), all));
        hubs.dialog = match name {
            "comandos-info" => Some(HubDialog::About(0, who.key, false)),
            "comandos-dban" => Some(HubDialog::Wipe(0, who.key)),
            _ => None,
        };
        let home = hub_view(t, &servers, &hubs);
        let page = home.view(HubPage::Talk(0));
        let view = match hubs.dialog {
            Some(dialog) => iced::widget::stack![page, home.dialog(dialog, None)].into(),
            None => page,
        };
        let _ = std::fs::remove_file(folder.join(format!("{name}-wgpu.png")));
        let shot = simulate(view, size).snapshot(&theme::new(Tone::Dark)).unwrap();
        assert!(shot.matches_image(folder.join(name)).unwrap());
    }
}

/// Algo que aparece em cima do campo, como a lista de quem marcar, não tira o cursor dele.
#[test]
fn what_shows_above_the_field_keeps_the_cursor_in_it() {
    use iced::advanced::text::highlighter::PlainText;
    use iced::advanced::widget::operation::Focusable;
    use iced::advanced::widget::tree::{Tag, Tree};
    type Field = iced::widget::text_editor::State<PlainText>;
    fn field(tree: &mut Tree) -> Option<&mut Field> {
        if tree.tag == Tag::of::<Field>() {
            return Some(tree.state.downcast_mut());
        }
        tree.children.iter_mut().find_map(field)
    }
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = lively_hub();
    let mut tree = Tree::new(hub_view(t, &servers, &hubs).compose(&hubs.lives[0]));
    field(&mut tree).unwrap().focus();
    for (draft, offers) in [("oi ", false), ("oi @", true), ("oi @b", true), ("oi ", false)] {
        hubs.lives[0].talk.chat.write(draft);
        let view = hub_view(t, &servers, &hubs).compose(&hubs.lives[0]);
        tree.diff(&view);
        assert!(field(&mut tree).unwrap().is_focused(), "{draft}");
        drop(view);
        let page = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
        assert_eq!(simulate(page, USUAL).find("Leo").is_ok() && draft.contains('@'), offers);
    }
}

/// O nome no alto das opções de uma mensagem abre o perfil de quem escreveu, mesmo que seja eu.
#[test]
fn a_message_leads_to_its_author() {
    let t = Language::PortugueseBrazil.texts();
    let (servers, mut hubs) = lively_hub();
    hubs.page = Some(HubPage::Talk(0));
    let all = hubs.lives[0].state.pages[&1].all.clone();
    let me = hub_view(t, &servers, &hubs).me.unwrap();
    assert!(all.iter().any(|it| it.author == me) && all.iter().any(|it| it.author != me));
    for running in [env!("CARGO_PKG_VERSION"), "0.17.0"] {
        hubs.lives[0].state.running = running.into();
        for said in &all {
            let (_, items) = hub_view(t, &servers, &hubs).said_options(said.id).unwrap();
            assert!(matches!(items[0], Item::Profile(key) if key == said.author));
            // Reagir está sempre ali. Em um servidor antigo, diz o que falta.
            let reacts = items.iter().any(|item| match item {
                Item::More(label, _) => *label == t.hub.react && running != "0.17.0",
                Item::Action(label, Message::Hub(HubMessage::TooOld)) => *label == t.hub.react,
                _ => false,
            });
            assert!(reacts, "{running}");
        }
    }
}

/// O que fecha some aos poucos, e enquanto some não segura nem o mouse nem a tela.
#[test]
#[ignore = "liga a animação no programa inteiro: rodar sozinho"]
fn what_closes_leaves_softly_and_out_of_the_way() {
    use super::motion::{enable, grow, passing, slide, unfold};
    enable(true);
    let folder = std::path::Path::new("../../target/telas");
    let wait = |time| std::thread::sleep(std::time::Duration::from_millis(time));
    let t = Language::PortugueseBrazil.texts();
    let size = Size::new(400.0, 300.0);
    let below = || {
        let go = super::widgets::action("Embaixo", Kind::Secondary, 400.0).height(300);
        Element::from(go.on_press(Message::Never))
    };
    let card = || {
        let go = super::widgets::action(t.actions.cancel, Kind::Primary, 200.0).height(150);
        iced::widget::container(go.on_press(Message::Back)).center(iced::Fill)
    };
    type Way = fn(Element<'static, Message>) -> Element<'static, Message>;
    let ways: [(&str, Way); 3] =
        [("dobra", |it| unfold(0.0, it)), ("lado", |it| slide(it)), ("meio", |it| grow(it))];
    for (name, way) in ways {
        let over =
            |leaving| iced::widget::stack![below(), passing(leaving, way(card().into()))].into();
        let mut screen = simulate(over(true), size);
        // Já não responde: o clique é de quem está embaixo.
        screen.point_at(iced::Point::new(200.0, 150.0));
        let button = iced::mouse::Button::Left;
        let _ = screen.simulate([
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(button)),
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(button)),
        ]);
        for (moment, time) in [("meio", 20), ("fim", 200)] {
            wait(time);
            let shot = screen.snapshot(&theme::new(Tone::Dark)).unwrap();
            let _ = shot.matches_image(folder.join(format!("saindo-{name}-{moment}"))).unwrap();
        }
        let sent: Vec<_> = screen.into_messages().collect();
        assert!(matches!(sent[..], [Message::Never]), "{name}: {sent:?}");
        let mut open = simulate(over(false), size);
        wait(200);
        let _ = open.click(t.actions.cancel).unwrap();
        assert!(matches!(open.into_messages().collect::<Vec<_>>()[..], [Message::Back]));
    }
    enable(false);
}

/// A tela de aparência, a inicial e uma conversa em cada tema novo, e com outra letra.
#[test]
#[ignore = "muda a letra do programa inteiro: rodar sozinho"]
fn photos_of_other_looks() {
    let t = Language::PortugueseBrazil.texts();
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    std::fs::create_dir_all(&folder).unwrap();
    let (servers, hubs) = lively_hub();
    let keep = |name: &str, element: Element<'_, Message>, tone, size| {
        real_shot(element, size, tone, 1.25).save(folder.join(format!("{name}.png"))).unwrap();
    };
    let (sounds, devices) = (Sounds::default(), Vec::new());
    let scheme = super::scheme::read(r##"{"name":"Meu tema","colors":{}}"##).unwrap();
    for (tone, name) in super::scheme::NAMES.into_iter().skip(4) {
        theme::wear(tone);
        let dark = tone.is_dark();
        keep(&format!("cores-{name}"), Home { dark, ..home(t) }.view(), tone, USUAL);
        let talk = hub_view(t, &servers, &hubs).view(HubPage::Talk(0));
        keep(&format!("cores-conversa-{name}"), talk, tone, USUAL);
        let look = Preferences {
            theme: None,
            palette: Some(tone),
            scheme: Some(&scheme),
            ..preferences(t, Tab::Look, &sounds, &devices)
        };
        keep(&format!("cores-pref-{name}"), look.view(), tone, Size::new(1280.0, 900.0));
    }
    let other = fonts::installed().iter().find(|it| ["Segoe UI", "DejaVu Sans"].contains(&&***it));
    if let Some(other) = other {
        fonts::wear(other);
        keep("letra-outra", home(t).view(), Tone::Dark, USUAL);
        fonts::wear("");
    }
    keep("letra-nossa", home(t).view(), Tone::Dark, USUAL);
}

/// Amplia as letras como elas ficam em uma tela a 125%. O teste desenha a 200%.
#[test]
#[ignore = "tira uma foto das letras"]
fn photo_of_the_letters() {
    let line = |size: f32, font| {
        iced::widget::text("Preferências · Conversas recentes · gab 0123")
            .size(size * 0.625)
            .font(font)
    };
    let lines = [12.0, 13.0, 14.0, 16.0]
        .into_iter()
        .flat_map(|size| [line(size, fonts::REGULAR).into(), line(size, fonts::BOLD).into()]);
    let view = iced::widget::container(iced::widget::column(lines).spacing(3)).padding(6);
    let mut screen = simulate(view.into(), Size::new(190.0, 130.0));
    let small = shot(&mut screen);
    let (width, height) = small.dimensions();
    let kind = image::imageops::FilterType::Nearest;
    let large = image::imageops::resize(&small, width * 5, height * 5, kind);
    let name = std::env::var("LETRAS").unwrap_or_else(|_| "letras".into());
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/telas");
    large.save(folder.join(format!("{name}.png"))).unwrap();
}
