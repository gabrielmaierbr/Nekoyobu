//! Tela e som da tela entre três pessoas, com quadros de mentira.

use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_clock as clock;
use nekoyobu_meeting_point::Server;
use nekoyobu_network::{
    Codec, Each, Event, Feed, Lane, Network, PeerId, Person, Picture, Room, Sink, Sinks, Stream,
    Taste,
};

#[derive(Default)]
struct Received {
    pictures: Vec<Picture>,
    faces: Vec<Picture>,
    sounds: usize,
    voices: usize,
    /// Quando cada imagem chegou, quanto demorou, em milésimos, e se nenhuma se perdeu antes dela.
    came: Vec<(Instant, f64, bool)>,
}

type Shared = Arc<Mutex<Received>>;

struct Eye(Shared);

impl Sink for Eye {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        self.0.lock().unwrap().voices += 1;
        0
    }

    fn sound(&mut self, _: u64, packet: &[u8], _: u64) {
        assert_eq!(packet, [9; 80]);
        self.0.lock().unwrap().sounds += 1;
    }

    fn picture(&mut self, feed: Feed, picture: Picture) {
        let mut received = self.0.lock().unwrap();
        match feed {
            Feed::Screen => {
                #[allow(clippy::cast_precision_loss)]
                let age = clock::now().saturating_sub(picture.captured_at) as f64 / 1e6;
                received.came.push((Instant::now(), age, picture.contiguous));
                received.pictures.push(picture);
            }
            Feed::Camera => received.faces.push(picture),
        }
    }
}

fn network() -> Network {
    static SERVER: LazyLock<Server> = LazyLock::new(Server::start);
    Network { meeting: vec![SERVER.address.clone()], ..Network::default() }
}

fn sinks(received: &Shared) -> Sinks {
    let received = received.clone();
    Box::new(move |_| Box::new(Eye(received.clone())))
}

fn until<T>(what: &str, mut check: impl FnMut() -> Option<T>) -> T {
    let limit = Instant::now() + Duration::from_secs(12);
    loop {
        if let Some(value) = check() {
            return value;
        }
        assert!(Instant::now() < limit, "não aconteceu: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

fn person(room: &Room, id: PeerId) -> Option<Person> {
    room.snapshot().people.into_iter().find(|person| person.id == id)
}

/// H.264 com cabeçalhos quando é completo. O conteúdo não importa para a rede.
fn picture(is_keyframe: bool, len: usize) -> Arc<[u8]> {
    let mut data = Vec::new();
    if is_keyframe {
        data.extend([0, 0, 0, 1, 0x67, 0x64, 0, 0x28, 1, 2, 3]);
        data.extend([0, 0, 0, 1, 0x68, 0xEE, 1, 2]);
    }
    data.extend([0, 0, 0, 1, if is_keyframe { 0x65 } else { 0x41 }]);
    data.extend(std::iter::repeat_n(0xAB, len));
    data.into()
}

const STREAM: Stream = Stream { size: (1920, 1080), fps: 60, has_sound: true };
const BITRATE: u32 = 6_000_000;

#[test]
fn screen_goes_only_to_who_is_watching() {
    let boxes: [Shared; 3] = Default::default();
    let host = Room::host("Ana", "Sala", (false, false), network(), sinks(&boxes[0])).unwrap();
    let invite = until("convite", || host.snapshot().invite);
    let join = |name, index: usize| {
        Room::join(invite.clone(), name, (false, false), network(), sinks(&boxes[index]))
    };
    let (bia, leo) = (join("Bia", 1), join("Leo", 2));
    let rooms = [&host, &bia, &leo];
    until("todos conectados", || {
        rooms
            .iter()
            .all(|room| {
                let people = room.snapshot().people;
                people.len() == 2 && people.iter().all(|person| person.connected)
            })
            .then_some(())
    });
    let id = |room: &Room, name: &str| {
        room.snapshot().people.iter().find(|person| person.name == name).unwrap().id
    };
    let (ana_id, bia_id) = (id(&bia, "Ana"), id(&host, "Bia"));

    // Bia, uma convidada, compartilha. Todos ficam sabendo, mas ninguém recebe sem pedir.
    host.set_plays(vec![Codec::H264]);
    bia.share(Feed::Screen, Some(STREAM), BITRATE);
    until("aviso", || person(&leo, bia_id)?.stream.screen.filter(|stream| *stream == STREAM));
    until("formatos", || (person(&bia, ana_id)?.plays == [Codec::H264]).then_some(()));
    assert_eq!(bia.snapshot().video_limit, Each::default());
    host.watch(Feed::Screen, bia_id, true);
    until("espectadora", || person(&bia, ana_id)?.watches_me.screen.then_some(()));
    // Leo, que não assiste, sabe quem assiste. Ana sabe que é ela.
    until("quem assiste", || (person(&leo, bia_id)?.watchers == [Some(ana_id)]).then_some(()));
    until("sou eu", || (person(&host, bia_id)?.watchers == [None]).then_some(()));
    until("pedido de imagem", || {
        std::iter::from_fn(|| bia.poll())
            .any(|e| e == Event::KeyframeWanted(Feed::Screen))
            .then_some(())
    });

    let media = bia.media();
    let started = clock::now();
    for index in 0..120 {
        media.picture(Feed::Screen, clock::now(), Codec::H264, picture(index == 0, 9_000));
        media.sound(clock::now(), &[9; 80]);
        media.voice(clock::now(), &[7; 40]);
        thread::sleep(Duration::from_millis(16));
    }
    until("quadros", || (boxes[0].lock().unwrap().pictures.len() >= 118).then_some(()));
    {
        let ana = boxes[0].lock().unwrap();
        assert!(ana.pictures[0].is_keyframe && !ana.pictures[1].is_keyframe);
        assert!(ana.pictures.iter().all(|picture| picture.contiguous));
        assert!(ana.pictures.iter().all(|picture| picture.captured_at + 50_000_000 > started));
        assert!(ana.pictures[1].data.len() >= 9_000 && ana.sounds >= 118);
        let leo = boxes[2].lock().unwrap();
        assert!(leo.pictures.is_empty() && leo.sounds == 0 && leo.voices >= 118);
    }
    let limit = until("banda", || bia.snapshot().video_limit.screen);
    assert!((300_000..=BITRATE).contains(&limit), "{limit}");

    // Quem perdeu um quadro pede uma imagem completa.
    host.media().ask_keyframe(Feed::Screen, bia_id);
    until("novo pedido", || {
        std::iter::from_fn(|| bia.poll())
            .any(|e| e == Event::KeyframeWanted(Feed::Screen))
            .then_some(())
    });

    // Parar e recomeçar não traz ninguém de volta: nem a imagem, nem só o som.
    bia.share(Feed::Screen, None, 0);
    until("parou", || person(&host, bia_id)?.stream.screen.is_none().then_some(()));
    bia.share(Feed::Screen, Some(STREAM), BITRATE);
    until("recomeçou", || person(&host, bia_id)?.stream.screen);
    let count = || {
        let ana = boxes[0].lock().unwrap();
        (ana.sounds, ana.pictures.len(), ana.voices)
    };
    // O que já estava a caminho ainda conta, em uma máquina lenta: espera parar de chegar.
    let before = until("silêncio", || {
        let old = count();
        thread::sleep(Duration::from_millis(400));
        (old == count()).then_some(old)
    });
    for _ in 0..30 {
        media.sound(clock::now(), &[9; 80]);
        media.picture(Feed::Screen, clock::now(), Codec::H264, picture(true, 900));
        media.voice(clock::now(), &[7; 40]);
        thread::sleep(Duration::from_millis(10));
    }
    until("a voz", || (boxes[0].lock().unwrap().voices >= before.2 + 28).then_some(()));
    {
        let ana = boxes[0].lock().unwrap();
        assert_eq!((ana.sounds, ana.pictures.len()), (before.0, before.1));
    }
    assert!(!person(&bia, ana_id).unwrap().watches_me.screen);
    host.watch(Feed::Screen, bia_id, true);
    until("de novo", || person(&bia, ana_id)?.watches_me.screen.then_some(()));
    media.sound(clock::now(), &[9; 80]);
    until("o som", || (boxes[0].lock().unwrap().sounds > before.0).then_some(()));

    // Sem espectadores, nada mais é enviado. No fim, todos são avisados.
    host.watch(Feed::Screen, bia_id, false);
    until("sem espectadores", || {
        let is_known = person(&leo, bia_id)?.watchers.is_empty();
        (bia.snapshot().video_limit.screen.is_none()
            && is_known
            && !person(&bia, ana_id)?.watches_me.screen)
            .then_some(())
    });
    bia.share(Feed::Screen, None, 0);
    until("fim", || person(&leo, bia_id)?.stream.screen.is_none().then_some(()));
    until("aviso do fim", || {
        std::iter::from_fn(|| host.poll())
            .any(|e| e == Event::ShareEnded(Feed::Screen, bia_id))
            .then_some(())
    });
}

#[test]
fn camera_and_screen_travel_side_by_side() {
    let boxes: [Shared; 2] = Default::default();
    let host = Room::host("Ana", "Sala", (false, false), network(), sinks(&boxes[0])).unwrap();
    let invite = until("convite", || host.snapshot().invite);
    let bia = Room::join(invite, "Bia", (false, false), network(), sinks(&boxes[1]));
    let met = |room: &Room| room.snapshot().people.first().filter(|p| p.connected).map(|p| p.id);
    let (bia_id, ana_id) = (until("Bia", || met(&host)), until("Ana", || met(&bia)));
    // Nos dois sentidos: quem propôs a conexão e quem respondeu reconhecem cada imagem.
    const FACE: Stream = Stream { size: (1280, 720), fps: 30, has_sound: false };
    for (from, to, id, me, seen) in
        [(&host, &bia, ana_id, bia_id, &boxes[1]), (&bia, &host, bia_id, ana_id, &boxes[0])]
    {
        for (feed, stream) in [(Feed::Screen, STREAM), (Feed::Camera, FACE)] {
            from.share(feed, Some(stream), 1_000_000);
            until("aviso", || person(to, id)?.stream[feed].filter(|seen| *seen == stream));
            to.watch(feed, id, true);
        }
        until("assistindo", || {
            let watches = person(from, me)?.watches_me;
            (watches.screen && watches.camera).then_some(())
        });
        let media = from.media();
        for index in 0..30 {
            media.picture(Feed::Screen, clock::now(), Codec::H264, picture(index == 0, 5_000));
            media.picture(Feed::Camera, clock::now(), Codec::H264, picture(index == 0, 900));
            thread::sleep(Duration::from_millis(16));
        }
        until("quadros", || {
            let seen = seen.lock().unwrap();
            (seen.pictures.len() == 30 && seen.faces.len() == 30).then_some(())
        });
        let seen = seen.lock().unwrap();
        assert!(seen.pictures[1].data.len() >= 5_000 && seen.faces[1].data.len() < 2_000);
        // O pedido de imagem completa chega para a imagem certa.
        while from.poll().is_some() {}
        to.media().ask_keyframe(Feed::Camera, id);
        until("pedido", || {
            let asked = std::iter::from_fn(|| from.poll())
                .find(|event| matches!(event, Event::KeyframeWanted(_)));
            asked.map(|event| assert_eq!(event, Event::KeyframeWanted(Feed::Camera)))
        });
        to.watch(Feed::Camera, id, false);
        until("só a tela", || {
            let watches = person(from, me)?.watches_me;
            (watches.screen && !watches.camera).then_some(())
        });
    }
}

/// Uma tela a 1440p e 90 FPS, e uma segunda pessoa que passa a assistir no meio.
///
/// `cargo test --release -p nekoyobu-network --test screen second_viewer -- --ignored --nocapture`
#[test]
#[ignore = "leva vinte segundos e mede este computador"]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
fn a_second_viewer_does_not_disturb_the_first() {
    const WANTED: u32 = 24_000_000;
    const WHOLE: usize = 280_000;
    let boxes: [Shared; 3] = Default::default();
    let host = Room::host("Ana", "Sala", (false, false), network(), sinks(&boxes[0])).unwrap();
    let invite = until("convite", || host.snapshot().invite);
    let join = |name, index: usize| {
        Room::join(invite.clone(), name, (false, false), network(), sinks(&boxes[index]))
    };
    let (bia, leo) = (join("Bia", 1), join("Leo", 2));
    let ana_id = |room: &Room| {
        until("Ana", || {
            let people = room.snapshot().people;
            people.iter().find(|it| it.name == "Ana" && it.connected).map(|it| it.id)
        })
    };
    let (for_bia, for_leo) = (ana_id(&bia), ana_id(&leo));
    let stream = Stream { size: (2560, 1440), fps: 90, has_sound: false };
    host.share(Feed::Screen, Some(stream), WANTED);
    until("aviso", || person(&bia, for_bia)?.stream.screen);
    bia.watch(Feed::Screen, for_bia, true);
    let (media, start) = (host.media(), Instant::now());
    let (mut index, mut has_two, mut limits) = (0_u32, false, Vec::new());
    let mut wanted = Instant::now();
    let mut is_wanted = true;
    while start.elapsed() < Duration::from_secs(20) {
        if !has_two && start.elapsed() > Duration::from_secs(10) {
            leo.watch(Feed::Screen, for_leo, true);
            has_two = true;
        }
        while let Some(event) = host.poll() {
            is_wanted |= event == Event::KeyframeWanted(Feed::Screen);
        }
        let limit = host.snapshot().video_limit.screen.unwrap_or(WANTED);
        let is_whole = is_wanted && wanted.elapsed() > Duration::from_secs(1) || index == 0;
        if is_whole {
            (is_wanted, wanted) = (false, Instant::now());
        }
        // Metade dos quadros pesa mais que a outra, como em um jogo.
        let usual = f64::from(limit) / 720.0 * if index % 2 == 0 { 1.4 } else { 0.6 };
        let len = if is_whole { WHOLE } else { usual as usize };
        media.picture(Feed::Screen, clock::now(), Codec::H264, picture(is_whole, len));
        limits.push((start.elapsed().as_secs_f64(), limit));
        index += 1;
        let next = start + Duration::from_secs_f64(f64::from(index) / 90.0);
        thread::sleep(next.saturating_duration_since(Instant::now()));
    }
    for second in 0..20 {
        let is_in = |at: f64| (f64::from(second)..f64::from(second + 1)).contains(&at);
        let least = limits.iter().filter(|it| is_in(it.0)).map(|it| it.1).min();
        let seen = [1, 2].map(|who: usize| {
            let seen = boxes[who].lock().unwrap();
            let at = |it: &&(Instant, f64, bool)| is_in(it.0.duration_since(start).as_secs_f64());
            let mut ages: Vec<_> = seen.came.iter().filter(at).map(|it| it.1).collect();
            ages.sort_by(f64::total_cmp);
            let broken = seen.came.iter().filter(at).filter(|it| !it.2).count();
            let slowest = ages.last().copied().unwrap_or_default();
            format!("{} quadros, {broken} falhas, pior {slowest:.0} ms", ages.len())
        });
        println!("{second:2} s: {:?} Mb/s; {}; {}", least.map(|it| it / 100_000), seen[0], seen[1]);
    }
}

/// Leo pede uma tela menor, e Bia não. Cada um recebe uma versão só, e Leo só muda em uma imagem completa: antes
/// dela, continua com a de todos.
#[test]
fn a_lighter_screen_goes_only_to_who_asked() {
    let boxes: [Shared; 3] = Default::default();
    let host = Room::host("Ana", "Sala", (false, false), network(), sinks(&boxes[0])).unwrap();
    let invite = until("convite", || host.snapshot().invite);
    let join = |name, index: usize| {
        Room::join(invite.clone(), name, (false, false), network(), sinks(&boxes[index]))
    };
    let (bia, leo) = (join("Bia", 1), join("Leo", 2));
    let taste = Taste { height: Some(720), fps: Some(30) };
    leo.set_taste(taste);
    let id = |name: &str| {
        let people = host.snapshot().people;
        people.iter().find(|it| it.name == name && it.connected).map(|it| it.id)
    };
    let (bia_id, leo_id) = until("todos", || Some((id("Bia")?, id("Leo")?)));
    until("o gosto de Leo", || (person(&host, leo_id)?.taste == taste).then_some(()));
    assert_eq!(person(&host, bia_id).unwrap().taste, Taste::default());
    let ana_id =
        until("Ana", || leo.snapshot().people.iter().find(|it| it.is_host).map(|it| it.id));
    until("Ana sabe mandar", || person(&leo, ana_id)?.has_tastes.then_some(()));
    host.share(Feed::Screen, Some(STREAM), BITRATE);
    for room in [&bia, &leo] {
        until("a tela", || person(room, ana_id)?.stream.screen);
        room.watch(Feed::Screen, ana_id, true);
    }
    for who in [bia_id, leo_id] {
        until("assistir", || person(&host, who)?.watches_me.screen.then_some(()));
    }
    host.lighten(vec![leo_id], 1_000_000);
    let media = host.media();
    // Os tamanhos dizem de que versão é cada quadro.
    let send = |is_light: bool, is_whole: bool| {
        let len = if is_light { 1_000 } else { 5_000 };
        let lane = Lane { is_light, is_whole };
        media.picture_in(Feed::Screen, lane, clock::now(), Codec::H264, picture(is_whole, len));
        thread::sleep(Duration::from_millis(5));
    };
    let big = |index: usize| -> Vec<bool> {
        let there = boxes[index].lock().unwrap();
        there.pictures.iter().map(|it| it.data.len() > 3_000).collect()
    };
    send(false, true);
    for _ in 0..10 {
        send(true, false);
        send(false, false);
    }
    until("a de todos", || (big(2).len() >= 11).then_some(()));
    assert!(big(2).iter().all(|it| *it) && !person(&host, leo_id).unwrap().is_on_light);
    send(true, true);
    for _ in 0..10 {
        send(false, false);
        send(true, false);
    }
    until("a mais leve", || (big(2).len() >= 22).then_some(()));
    let leo_saw = big(2);
    assert!(
        leo_saw[..11].iter().all(|it| *it) && leo_saw[11..].iter().all(|it| !*it),
        "{leo_saw:?}"
    );
    assert!(boxes[2].lock().unwrap().pictures.iter().all(|it| it.contiguous));
    until("as de Bia", || (big(1).len() >= 21).then_some(()));
    assert!(big(1).iter().all(|it| *it));
    until("os limites", || {
        let now = host.snapshot();
        Some((now.light_limit? <= 1_000_000 && now.video_limit.screen? > 0).then_some(()))?
    });
    // O que Leo pede é da dele.
    while host.poll().is_some() {}
    leo.media().ask_keyframe(Feed::Screen, ana_id);
    until("o pedido", || match host.poll()? {
        Event::LightKeyframeWanted => Some(()),
        Event::KeyframeWanted(_) => panic!("a de todos"),
        _ => None,
    });
    // De volta à de todos, também só em uma completa.
    host.lighten(Vec::new(), 0);
    send(false, false);
    send(false, true);
    send(true, false);
    until("de volta", || (big(2).len() >= 23).then_some(()));
    assert!(*big(2).last().unwrap() && !person(&host, leo_id).unwrap().is_on_light);
}
