//! Duas pessoas atrás de roteadores de mentira, neste computador.

use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use nekoyobu_hub::Switch;
use nekoyobu_meeting_point as meeting_point;
use nekoyobu_network::{
    Book, Bypass, End, Event, FriendEvent, Friends, Identity, Lent, Linked, Network, Pair, Path,
    PublicKey, RelayPass, Room, Roster, Sink, Ticket, Why,
};

/// Nos Macs emprestados do GitHub, uma espera de 10 ms dura 35: o relógio do computador virtual é
/// grosso, e o ritmo destes testes vem de esperas curtas.
const SLACK: u32 = if cfg!(target_os = "macos") {
    3
} else if cfg!(target_os = "android") {
    // Um celular simulado, dentro de um computador emprestado.
    2
} else {
    1
};

/// Os dois servidores que contam como somos vistos.
const OUTSIDE: [&str; 2] = ["203.0.113.1:3478", "203.0.113.2:3478"];

/// O servidor de um grupo, com o repasse.
const RELAY: &str = "203.0.113.9:47800";
/// A senha de uma sala que passa por ele.
const LENT: [u8; 12] = [5; 12];

/// Como o roteador escolhe a porta de fora.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A mesma para todos os destinos.
    Steady,
    /// Uma sorteada para cada destino, entre tantas.
    Shifty(u16),
    /// A mesma para os servidores que a verificam, e uma sorteada para cada pessoa.
    Sly(u16),
    /// Como a que troca, mas só um dos servidores consegue responder.
    HalfSeen(u16),
}

struct Home {
    kind: Kind,
    ip: IpAddr,
    /// Por onde os programas desta casa falam.
    door: UdpSocket,
    /// De quem é cada porta de fora, e com quem ela fala.
    ports: HashMap<u16, (SocketAddr, HashSet<SocketAddr>)>,
    /// A porta já escolhida. Quem repete a porta não olha o destino.
    chosen: HashMap<(SocketAddr, Option<SocketAddr>), u16>,
    seed: u64,
}

impl Home {
    fn new(kind: Kind, number: u8, seed: u64) -> Self {
        let door = UdpSocket::bind("127.0.0.1:0").unwrap();
        door.set_nonblocking(true).unwrap();
        let ip = Ipv4Addr::new(198, 51, 100, number).into();
        Self { kind, ip, door, ports: HashMap::new(), chosen: HashMap::new(), seed }
    }

    fn random(&mut self, most: u16) -> u16 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 20) as u16 % most
    }

    /// O endereço de fora com que `from` fala com `to`.
    fn leave(&mut self, from: SocketAddr, to: SocketAddr) -> SocketAddr {
        let is_server = OUTSIDE.iter().any(|server| *server == to.to_string());
        let is_steady = match self.kind {
            Kind::Steady => true,
            Kind::Sly(_) => is_server,
            Kind::Shifty(_) | Kind::HalfSeen(_) => false,
        };
        let key = (from, (!is_steady).then_some(to));
        let port = self.chosen.get(&key).copied().unwrap_or_else(|| {
            loop {
                let most = match self.kind {
                    Kind::Steady => 20_000,
                    Kind::Shifty(most) | Kind::Sly(most) | Kind::HalfSeen(most) => most,
                };
                let port = 1024 + self.random(most);
                if !self.ports.contains_key(&port) {
                    self.chosen.insert(key, port);
                    self.ports.insert(port, (from, HashSet::new()));
                    break port;
                }
            }
        });
        self.ports.get_mut(&port).unwrap().1.insert(to);
        SocketAddr::new(self.ip, port)
    }

    /// Só entra quem esta casa já chamou, por aquela porta.
    fn arrive(&self, port: u16, from: SocketAddr, data: &[u8]) {
        if let Some((inside, _)) = self.ports.get(&port).filter(|(_, known)| known.contains(&from))
        {
            let _ = self.door.send_to(&[&head(from), data].concat(), inside);
        }
    }
}

fn head(address: SocketAddr) -> Vec<u8> {
    let IpAddr::V4(ip) = address.ip() else { panic!("só IPv4") };
    [&ip.octets()[..], &address.port().to_be_bytes()].concat()
}

/// A resposta de um servidor STUN: “eu vejo você como `seen`”.
fn answer(question: &[u8], seen: SocketAddr) -> Vec<u8> {
    let cookie = &question[4..8];
    let plain = head(seen);
    let port = [plain[4] ^ cookie[0], plain[5] ^ cookie[1]];
    let ip: Vec<_> = plain[..4].iter().zip(cookie).map(|(a, b)| a ^ b).collect();
    let body = [&[0, 0x20, 0, 8, 0, 1][..], &port, &ip].concat();
    [&[1, 1, 0, 12][..], &question[4..20], &body].concat()
}

/// A internet entre as duas casas.
struct World {
    /// Pacotes que foram de uma casa direto à outra, ou perguntaram de fora como são vistas.
    strays: Arc<AtomicU32>,
    /// Só os que foram de uma casa direto à outra.
    crossed: Arc<AtomicU32>,
    doors: [SocketAddr; 2],
    /// A senha de um caminho que o servidor passa a conhecer.
    lent: Arc<Mutex<Option<[u8; 12]>>>,
    running: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl World {
    fn start(kinds: [Kind; 2], seed: u64, tickets: [Ticket; 2]) -> Self {
        let mut switch = Switch::default();
        for (at, ticket) in tickets.into_iter().enumerate() {
            switch.admit(ticket, PublicKey([at as u8; 32]), 1, Instant::now());
        }
        switch.lend([(LENT, 1)]);
        let relay: SocketAddr = RELAY.parse().unwrap();
        let mut homes = [Home::new(kinds[0], 1, seed), Home::new(kinds[1], 2, seed ^ 0xBAD0)];
        let doors = [0, 1].map(|at: usize| homes[at].door.local_addr().unwrap());
        let running = Arc::new(AtomicBool::new(true));
        let is_running = running.clone();
        let strays = Arc::<AtomicU32>::default();
        let stray = strays.clone();
        let crossed = Arc::<AtomicU32>::default();
        let cross = crossed.clone();
        let lent = Arc::<Mutex<Option<[u8; 12]>>>::default();
        let new = lent.clone();
        let thread = thread::spawn(move || {
            let servers = OUTSIDE.map(|server| server.parse::<SocketAddr>().unwrap());
            let mut buffer = [0; 4096];
            while is_running.load(Ordering::Relaxed) {
                if let Some(pass) = new.lock().unwrap().take() {
                    switch.lend([(pass, 2)]);
                }
                let mut is_idle = true;
                for at in 0..2 {
                    let Ok((len, inside)) = homes[at].door.recv_from(&mut buffer) else { continue };
                    is_idle = false;
                    let (to, data) = buffer[..len].split_at(6);
                    let ip = Ipv4Addr::new(to[0], to[1], to[2], to[3]);
                    let to = SocketAddr::new(ip.into(), u16::from_be_bytes([to[4], to[5]]));
                    let from = homes[at].leave(inside, to);
                    let is_mute = matches!(homes[at].kind, Kind::HalfSeen(_)) && to == servers[1];
                    if is_mute {
                        continue;
                    }
                    if to != relay {
                        stray.fetch_add(1, Ordering::Relaxed);
                    }
                    if servers.contains(&to) {
                        homes[at].arrive(from.port(), to, &answer(data, from));
                    } else if to == relay {
                        if let Some((to, data)) = switch.pass(from, data, Instant::now())
                            && let Some(home) = homes.iter().find(|home| home.ip == to.ip())
                        {
                            home.arrive(to.port(), relay, &data);
                        }
                    } else if let Some(home) = homes.iter().find(|home| home.ip == to.ip()) {
                        cross.fetch_add(1, Ordering::Relaxed);
                        home.arrive(to.port(), from, data);
                    }
                }
                if is_idle {
                    thread::sleep(Duration::from_millis(1));
                }
            }
        });
        Self { strays, crossed, doors, lent, running, thread: Some(thread) }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        self.running.store(false, Ordering::Relaxed);
        let _ = self.thread.take().unwrap().join();
    }
}

struct Counter(Arc<AtomicU32>);

impl Sink for Counter {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        self.0.fetch_add(1, Ordering::Relaxed);
        0
    }
}

fn talk(kinds: [Kind; 2], seed: u64) -> Result<Duration, End> {
    talk_until(kinds, seed, None).map(|(time, _)| time)
}

/// Quanto demorou até a voz chegar, ou por que não chegou. Com um caminho, há o repasse, e espera
/// também a conversa passar por ele.
fn talk_until(
    kinds: [Kind; 2],
    seed: u64,
    path: Option<Path>,
) -> Result<(Duration, Duration), End> {
    let tickets = [Ticket::random().unwrap(), Ticket::random().unwrap()];
    let world = World::start(kinds, seed, tickets);
    let meeting = meeting_point::Server::start();
    let network = |at: usize| Network {
        meeting: vec![meeting.address.clone()],
        stun: OUTSIDE.map(str::to_owned).to_vec(),
        gateway: Some(world.doors[at]),
        relay: path.map(|_| RelayPass {
            server: RELAY.into(),
            ticket: tickets[at],
            lent: None,
            is_ample: false,
        }),
        ..Network::default()
    };
    let heard = Arc::new(AtomicU32::new(0));
    let sinks = || {
        let heard = heard.clone();
        Box::new(move |_| Box::new(Counter(heard.clone())) as Box<dyn Sink>)
    };
    let host = Room::host("Ana", "Sala", (false, false), network(0), sinks()).unwrap();
    let limit = Instant::now() + Duration::from_secs(50);
    let invite = loop {
        assert!(limit - Instant::now() > Duration::from_secs(40), "sem convite");
        match host.snapshot().invite {
            Some(invite) => break invite,
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    let started = Instant::now();
    let guest = Room::join(invite, "Leo", (false, false), network(1), sinks());
    let (mut over, mut first) = (None, None);
    let result = loop {
        assert!(Instant::now() < limit, "{:?}", guest.snapshot());
        while let Some(event) = guest.poll() {
            if let Event::Over(end) = event {
                over = Some(end);
            }
        }
        if let Some(end) = over {
            break Err(end);
        }
        if heard.load(Ordering::Relaxed) >= 20 {
            let first = *first.get_or_insert_with(|| started.elapsed());
            let paths = [&host, &guest].map(|it| it.snapshot().people[0].path);
            if paths == [Some(path.unwrap_or(Path::Internet)); 2] {
                break Ok((first, started.elapsed()));
            }
            assert!(path.is_some(), "{paths:?}");
        }
        guest.media().voice(nekoyobu_clock::now(), &[1; 40]);
        thread::sleep(Duration::from_millis(20));
    };
    guest.leave();
    host.close();
    result
}

#[test]
fn common_routers_connect_at_once() {
    let time = talk([Kind::Steady; 2], 7).unwrap();
    assert!(time < Duration::from_secs(3) * SLACK, "{time:?}");
}

/// Poucas portas para sortear: o teste não depende da sorte.
#[test]
fn a_shifty_router_meets_a_steady_one() {
    let shifty = Kind::Shifty(6000);
    let guest = thread::spawn(move || talk([Kind::Steady, shifty], 11));
    let host = talk([shifty, Kind::Steady], 13);
    println!("{:?} {host:?}", guest.join().unwrap().unwrap());
    host.unwrap();
}

/// As duas redes parecem comuns, e uma delas não é. Antes, ninguém procurava outra porta.
#[test]
fn a_router_that_only_looks_steady_still_connects() {
    let runs = [
        ([Kind::Steady, Kind::Sly(6000)], 31),
        ([Kind::Sly(6000), Kind::Steady], 37),
        ([Kind::Steady, Kind::HalfSeen(6000)], 41),
        ([Kind::HalfSeen(6000), Kind::Steady], 43),
    ];
    let runs = runs.map(|(kinds, seed)| thread::spawn(move || (kinds, talk(kinds, seed))));
    for run in runs {
        let (kinds, result) = run.join().unwrap();
        println!("{kinds:?}: {result:?}");
        result.unwrap();
    }
}

#[test]
fn two_shifty_routers_say_why() {
    assert_eq!(talk([Kind::Shifty(60_000); 2], 17), Err(End::NoDirectPath(Why::BothStrict)));
}

/// O servidor do grupo liga na hora quem não se ligaria nunca.
#[test]
fn the_group_server_joins_two_shifty_routers() {
    let (first, _) = talk_until([Kind::Shifty(60_000); 2], 19, Some(Path::Relayed)).unwrap();
    assert!(first < Duration::from_secs(4) * SLACK, "{first:?}");
}

/// Dois dispositivos da mesma conta em redes que nunca se ligam: o segundo pede o caminho ao servidor de grupo, e
/// os dois passam a se ouvir por ele.
#[test]
fn two_devices_that_cannot_reach_each_other_use_the_group_server() {
    let tickets = [Ticket::random().unwrap(), Ticket::random().unwrap()];
    let world = World::start([Kind::Shifty(60_000); 2], 23, tickets);
    let meeting = meeting_point::Server::start();
    let seed = Identity::new_seed().unwrap();
    let account = Pair::from_seed(seed).unwrap();
    let [keeper, desk, phone] = [(); 3].map(|()| Pair::random().unwrap());
    let roster = Roster::new(&account, &keeper, 1, vec![desk.public(), phone.public()]);
    let open = |at: usize, device| {
        let network = Network {
            identity: Some(Arc::new(Identity::from_seed(&seed).unwrap())),
            linked: Some(Arc::new(Linked { device, roster: roster.clone(), change: None })),
            meeting: vec![meeting.address.clone()],
            stun: OUTSIDE.map(str::to_owned).to_vec(),
            gateway: Some(world.doors[at]),
            is_phone: at == 1,
            ..Network::default()
        };
        let friends = Friends::open("Ana", network, Book::default()).unwrap();
        friends.set_bridge(Some(RELAY.into()));
        friends
    };
    let desk = open(0, desk);
    // A porta dele abre primeiro.
    thread::sleep(Duration::from_secs(1));
    let phone = open(1, phone);
    desk.speak(Some("Jogo".into()));
    let (start, mut asked, mut heard) = (Instant::now(), None, None);
    while heard.is_none() {
        assert!(start.elapsed() < Duration::from_secs(60) * SLACK, "não se ligaram: {asked:?}");
        while let Some(event) = phone.poll() {
            match event {
                FriendEvent::Bridge(lent) => {
                    assert_eq!(lent.server, RELAY);
                    *world.lent.lock().unwrap() = Some(lent.pass);
                    asked = Some(start.elapsed());
                }
                FriendEvent::Speaks(Some(room)) => heard = Some(room),
                _ => {}
            }
        }
        while desk.poll().is_some() {}
        thread::sleep(Duration::from_millis(20));
    }
    println!("pediu em {asked:?}, ouviu em {:?}", start.elapsed());
    assert_eq!(heard.as_deref(), Some("Jogo"));
    assert!(asked.is_some(), "ligou-se direto, e não devia");
}

/// Dois amigos que ainda não confiam um no outro conversam pelo servidor em que estão, e nenhum pacote vai de uma
/// casa à outra. Com a confiança dos dois, a mesma conversa passa a ir direto. Sem servidor, não há conversa.
#[test]
fn friends_go_direct_only_when_both_trust() {
    let tickets = [Ticket::random().unwrap(), Ticket::random().unwrap()];
    let world = World::start([Kind::Steady; 2], 29, tickets);
    let meeting = meeting_point::Server::start();
    let who =
        [(); 2].map(|()| Arc::new(Identity::from_seed(&Identity::new_seed().unwrap()).unwrap()));
    let open = |at: usize| {
        let network = Network {
            identity: Some(who[at].clone()),
            meeting: vec![meeting.address.clone()],
            stun: OUTSIDE.map(str::to_owned).to_vec(),
            gateway: Some(world.doors[at]),
            ..Network::default()
        };
        Friends::open(["Ana", "Leo"][at], network, Book::default()).unwrap()
    };
    let desks = [open(0), open(1)];
    // Leo pede, e Ana aceita. Nenhum dos dois confia ainda.
    let [ana, leo] = [who[0].key(), who[1].key()];
    let asked =
        Book { asked: vec![nekoyobu_network::code(ana)], wary: vec![ana], ..Book::default() };
    desks[1].set_book(asked);
    let start = Instant::now();
    let (mut books, mut rooms) = ([Book::default(), Book::default()], [None, None]);
    let mut apart = [false; 2];
    let limit = Duration::from_secs(50) * SLACK;
    let path = |rooms: &[Option<(u64, Room)>; 2], at: usize| {
        let (_, room) = rooms[at].as_ref()?;
        room.snapshot().people.iter().find(|it| it.connected && it.identity.is_some())?.path
    };
    let mut stage = 0;
    let mut settled = Instant::now();
    while stage < 4 {
        assert!(start.elapsed() < limit, "parou na etapa {stage}: {apart:?}");
        for at in 0..2 {
            while let Some(event) = desks[at].poll() {
                match event {
                    FriendEvent::Wants(contact) | FriendEvent::Accepted(contact) => {
                        let friends = vec![(contact.key, contact.mailbox)];
                        books[at] = Book { friends, wary: vec![contact.key], ..Book::default() };
                        desks[at].set_book(books[at].clone());
                    }
                    FriendEvent::Apart(_) => apart[at] = true,
                    FriendEvent::Bridge(lent) => *world.lent.lock().unwrap() = Some(lent.pass),
                    FriendEvent::Linked { link, room, .. } => rooms[at] = Some((link, room)),
                    _ => {}
                }
            }
            let over = rooms[at].as_ref().and_then(|(link, room)| {
                let ended =
                    std::iter::from_fn(|| room.poll()).any(|event| matches!(event, Event::Over(_)));
                ended.then_some(*link)
            });
            if let Some(link) = over {
                desks[at].ended([leo, ana][at], link, true, false);
                rooms[at] = None;
            }
        }
        let paths = [path(&rooms, 0), path(&rooms, 1)];
        match stage {
            // Sem servidor em comum, sabem um do outro e não se ligam.
            0 if apart == [true; 2] => {
                assert!(rooms.iter().all(Option::is_none), "ligaram-se sem confiança");
                for (at, other) in [leo, ana].into_iter().enumerate() {
                    // Cada um escreveu o endereço de um jeito: quem diz qual é, é a chave.
                    let way = Bypass { server: "toca".into(), address: RELAY.into() };
                    desks[at].set_ways([(other, vec![way])].into());
                }
                stage = 1;
            }
            1 if paths == [Some(Path::Relayed); 2] => {
                (stage, settled) = (2, Instant::now());
                // Só Ana confia: nada muda.
                books[0].wary.clear();
                desks[0].set_book(books[0].clone());
            }
            2 if settled.elapsed() > Duration::from_secs(4) => {
                assert_eq!(paths, [Some(Path::Relayed); 2], "bastou um confiar");
                assert_eq!(world.crossed.load(Ordering::Relaxed), 0, "um soube onde o outro está");
                books[1].wary.clear();
                desks[1].set_book(books[1].clone());
                stage = 3;
            }
            3 if paths == [Some(Path::Internet); 2] => stage = 4,
            _ => {}
        }
        thread::sleep(Duration::from_millis(20));
    }
    println!("tudo em {:?}", start.elapsed());
}

/// Escondidos, tudo passa pelo servidor, mesmo que desse para ir direto. Ninguém conta o próprio
/// endereço nem tenta o do outro, nem quando o outro, em uma versão antiga, conta o dele.
#[test]
fn hidden_people_never_touch_each_other() {
    let run = |hidden: [bool; 2], is_lent: bool| {
        let tickets = [Ticket::random().unwrap(), Ticket::random().unwrap()];
        let world = World::start([Kind::Steady; 2], 31, tickets);
        let meeting = meeting_point::Server::start();
        let network = |at: usize| Network {
            meeting: vec![meeting.address.clone()],
            stun: OUTSIDE.map(str::to_owned).to_vec(),
            gateway: Some(world.doors[at]),
            // Em uma sala emprestada, só quem a abre sabe do servidor: aos outros, conta o convite.
            relay: (!is_lent).then(|| RelayPass {
                server: RELAY.into(),
                ticket: tickets[at],
                lent: None,
                is_ample: true,
            }),
            hidden: hidden[at],
            lent: (is_lent && at == 0).then(|| Lent { server: RELAY.into(), pass: LENT }),
            ..Network::default()
        };
        let heard = Arc::new(AtomicU32::new(0));
        let sinks = || {
            let heard = heard.clone();
            Box::new(move |_| Box::new(Counter(heard.clone())) as Box<dyn Sink>)
        };
        let host = Room::host("Ana", "Sala", (false, false), network(0), sinks()).unwrap();
        let limit = Instant::now() + Duration::from_secs(20) * SLACK;
        let invite = loop {
            assert!(Instant::now() < limit, "sem convite");
            match host.snapshot().invite {
                Some(invite) => break invite,
                None => thread::sleep(Duration::from_millis(20)),
            }
        };
        let guest = Room::join(invite, "Leo", (false, false), network(1), sinks());
        // Tempo de sobra para tentarem ir direto.
        while heard.load(Ordering::Relaxed) < 250 {
            assert!(Instant::now() < limit, "{:?}", guest.snapshot());
            guest.media().voice(nekoyobu_clock::now(), &[1; 40]);
            thread::sleep(Duration::from_millis(15));
        }
        let paths = [&host, &guest].map(|it| it.snapshot().people[0].path);
        assert_eq!(paths, [Some(Path::Relayed); 2]);
        let strays = world.strays.load(Ordering::Relaxed);
        guest.leave();
        host.close();
        strays
    };
    assert_eq!(run([true; 2], false), 0, "alguém falou direto");
    assert_eq!(run([false; 2], true), 0, "na sala pelo servidor de quem a criou");
    // Só quem está na versão antiga pergunta de fora como é visto. Nada chega à outra casa.
    assert!(run([true, false], false) < 40);
}

/// Dois em um lugar em que ninguém vê o endereço de ninguém. Devolve quantos pacotes foram de uma casa
/// para a outra. `late`: só se escolhem no meio da conversa, o segundo este tempo depois do primeiro, e
/// entraram sem ter ninguém próximo.
fn close_ones(close: [bool; 2], kinds: [Kind; 2], seed: u64, late: Option<Duration>) -> u32 {
    let tickets = [Ticket::random().unwrap(), Ticket::random().unwrap()];
    let world = World::start(kinds, seed, tickets);
    let meeting = meeting_point::Server::start();
    let who = [1, 2].map(|seed| Arc::new(Identity::from_seed(&[seed; 32]).unwrap()));
    let network = |at: usize| Network {
        identity: Some(who[at].clone()),
        close: if close[at] && late.is_none() { vec![who[1 - at].key()] } else { Vec::new() },
        meeting: vec![meeting.address.clone()],
        stun: OUTSIDE.map(str::to_owned).to_vec(),
        gateway: Some(world.doors[at]),
        relay: Some(RelayPass {
            server: RELAY.into(),
            ticket: tickets[at],
            lent: None,
            is_ample: true,
        }),
        hidden: true,
        ..Network::default()
    };
    let heard = Arc::new(AtomicU32::new(0));
    let sinks = || {
        let heard = heard.clone();
        Box::new(move |_| Box::new(Counter(heard.clone())) as Box<dyn Sink>)
    };
    let host = Room::host("Ana", "Sala", (false, false), network(0), sinks()).unwrap();
    let limit = Instant::now() + Duration::from_secs(40);
    let invite = loop {
        assert!(Instant::now() < limit, "sem convite");
        match host.snapshot().invite {
            Some(invite) => break invite,
            None => thread::sleep(Duration::from_millis(20)),
        }
    };
    let started = Instant::now();
    let guest = Room::join(invite, "Leo", (false, false), network(1), sinks());
    let (mut first, mut sent) = (None, 0);
    let is_mutual = close == [true; 2];
    let mut has_chosen = late.is_none();
    let direct = loop {
        assert!(Instant::now() < limit, "{:?}", guest.snapshot());
        guest.media().voice(nekoyobu_clock::now(), &[1; 40]);
        sent += 1;
        thread::sleep(Duration::from_millis(15));
        if first.is_none() && heard.load(Ordering::Relaxed) > 0 {
            first = Some(started.elapsed());
        }
        if !has_chosen && heard.load(Ordering::Relaxed) > 60 {
            has_chosen = true;
            assert_eq!(world.crossed.load(Ordering::Relaxed), 0, "antes de se escolherem");
            for (at, room) in [&host, &guest].into_iter().enumerate() {
                if at == 1 {
                    thread::sleep(late.unwrap_or_default());
                }
                if close[at] {
                    room.set_close(vec![who[1 - at].key()]);
                }
            }
        }
        let paths =
            [&host, &guest].map(|it| it.snapshot().people.first().and_then(|person| person.path));
        // Em um computador ocupado, o caminho direto pode ser visto antes da primeira voz.
        if paths == [Some(Path::Internet); 2] && first.is_some() {
            break Some(started.elapsed());
        }
        // Tempo de sobra para irem direto, se fossem.
        if !is_mutual && heard.load(Ordering::Relaxed) > 300 {
            assert_eq!(paths, [Some(Path::Relayed); 2]);
            break None;
        }
    };
    let crossed = world.crossed.load(Ordering::Relaxed);
    let lost = sent - heard.load(Ordering::Relaxed).min(sent);
    println!("{close:?} {kinds:?}: voz em {first:?}, direto em {direct:?}, {lost} sem chegar");
    guest.leave();
    host.close();
    assert!(first.unwrap() < Duration::from_secs(4) * SLACK);
    assert_eq!(direct.is_some(), is_mutual);
    crossed
}

/// Onde ninguém vê o endereço de ninguém, só vão direto dois que se escolheram. Com um só querendo,
/// nenhum pacote sai de uma casa para a outra: nem para dizer que queria.
#[test]
fn only_two_who_chose_each_other_go_direct() {
    let steady = [Kind::Steady; 2];
    for close in [[true, false], [false, true], [false; 2]] {
        assert_eq!(close_ones(close, steady, 31, None), 0, "{close:?}: um endereço escapou");
    }
    assert!(close_ones([true; 2], steady, 31, None) > 0);
    // Uma das redes troca de porta a cada destino: a procura também funciona aqui.
    assert!(close_ones([true; 2], [Kind::Steady, Kind::Shifty(6000)], 29, None) > 0);
}

/// Marcar um ao outro no meio da conversa vale na hora, mesmo para quem entrou nela sem conhecer
/// ninguém e nem tinha perguntado como é visto de fora.
#[test]
fn choosing_each_other_in_the_middle_goes_direct() {
    assert!(close_ones([true; 2], [Kind::Steady; 2], 33, Some(Duration::ZERO)) > 0);
    // Só um escolhe: nada sai de uma casa para a outra.
    assert_eq!(close_ones([true, false], [Kind::Steady; 2], 35, Some(Duration::ZERO)), 0);
}

#[test]
fn choosing_each_other_works_behind_a_shifty_router() {
    // O segundo ainda não sabe como é visto de fora quando o primeiro já lhe conta o endereço.
    let runs = [[Kind::Steady, Kind::Shifty(6000)], [Kind::Shifty(6000), Kind::Steady]];
    let runs = runs.map(|kinds| {
        let gap = Some(Duration::from_secs(2));
        thread::spawn(move || close_ones([true; 2], kinds, 29, gap))
    });
    runs.into_iter().for_each(|run| assert!(run.join().unwrap() > 0));
}

/// Com ele a voz começa logo, e passa a ir direto quando dá.
#[test]
fn a_direct_path_is_taken_as_soon_as_there_is_one() {
    let runs = [([Kind::Steady; 2], 23, 6), ([Kind::Steady, Kind::Shifty(6000)], 29, 30)];
    let runs = runs.map(|(kinds, seed, most)| {
        thread::spawn(move || {
            let (first, direct) = talk_until(kinds, seed, Some(Path::Internet)).unwrap();
            println!("voz em {first:?}, direto em {direct:?}");
            assert!(first < Duration::from_secs(4) * SLACK);
            assert!(direct < Duration::from_secs(most) * SLACK);
        })
    });
    runs.into_iter().for_each(|run| run.join().unwrap());
}

/// Com todas as portas em jogo. Conta quantas vezes dá certo, e em quanto tempo.
#[test]
#[ignore = "mede"]
fn how_often_a_port_is_found() {
    let shifty = Kind::Shifty(64_000);
    let run = move |at: u64| {
        let kinds =
            if at.is_multiple_of(2) { [Kind::Steady, shifty] } else { [shifty, Kind::Steady] };
        talk(kinds, 1000 + at * 7919)
    };
    let mut times = Vec::new();
    let mut failed = 0;
    for batch in 0..5 {
        let runs: Vec<_> = (0..8).map(|at| thread::spawn(move || run(batch * 8 + at))).collect();
        for result in runs {
            match result.join().unwrap() {
                Ok(time) => times.push(time),
                Err(_) => failed += 1,
            }
        }
    }
    times.sort_unstable();
    println!("deram certo {}, falharam {failed}", times.len());
    println!("meio {:?}, a mais demorada {:?}", times[times.len() / 2], times.last().unwrap());
}
