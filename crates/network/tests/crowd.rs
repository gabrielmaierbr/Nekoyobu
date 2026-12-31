//! Várias pessoas em um canal de voz que passa por um servidor longe, com atraso e perda.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_hub::Switch;
use nekoyobu_meeting_point as meeting_point;
use nekoyobu_network::{
    About, Identity, Invite, Keeping, Key, Network, Path, RelayPass, Room, Sink, Ticket,
};

struct Deaf;

impl Sink for Deaf {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        0
    }
}

/// O servidor, com ida e volta de `delay` e uma parte dos pacotes perdida.
struct Far {
    address: String,
    switch: Arc<Mutex<Switch<std::net::SocketAddr>>>,
    closed: Arc<AtomicBool>,
    pub passed: Arc<AtomicU64>,
}

impl Far {
    fn start(delay: Duration, lost_in: u64) -> Self {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_read_timeout(Some(Duration::from_millis(2))).unwrap();
        let address = socket.local_addr().unwrap().to_string();
        let mut switch = Switch::default();
        switch.set_only_way(true);
        let switch = Arc::new(Mutex::new(switch));
        let (closed, passed) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicU64::new(0)));
        let (it, is_closed, count) = (switch.clone(), closed.clone(), passed.clone());
        thread::spawn(move || {
            let (mut buffer, mut seed) = ([0; 2048], 7_u64);
            let mut queue = std::collections::VecDeque::new();
            while !is_closed.load(Ordering::Relaxed) {
                while let Some((at, _, _)) = queue.front()
                    && *at <= Instant::now()
                {
                    let (_, to, data): (Instant, std::net::SocketAddr, Vec<u8>) =
                        queue.pop_front().unwrap();
                    let _ = socket.send_to(&data, to);
                }
                let Ok((len, from)) = socket.recv_from(&mut buffer) else { continue };
                seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
                count.fetch_add(1, Ordering::Relaxed);
                if lost_in > 0 && (seed >> 33) % lost_in == 0 {
                    continue;
                }
                let now = Instant::now();
                if let Some((to, data)) = it.lock().unwrap().pass(from, &buffer[..len], now) {
                    queue.push_back((now + delay, to, data));
                }
            }
        });
        Self { address, switch, closed, passed }
    }
}

/// Devolve quantos pacotes passam pelo servidor em seis segundos, com todos calados.
fn gather(count: u8, close: bool, delay: u64, lost_in: u64) -> u64 {
    let far = Far::start(Duration::from_millis(delay), lost_in);
    let meeting = meeting_point::Server::start();
    let who: Vec<_> =
        (1..=count).map(|it| Arc::new(Identity::from_seed(&[it; 32]).unwrap())).collect();
    let invite = Invite {
        addresses: Vec::new(),
        secret: "CANALDEVOZDEPROVA".into(),
        server: Some(meeting.address.clone()),
        lent: None,
    };
    let mut rooms: Vec<Room> = Vec::new();
    for (at, me) in who.iter().enumerate() {
        let ticket = Ticket::random().unwrap();
        far.switch.lock().unwrap().admit(ticket, me.key(), 1, Instant::now());
        let others = who.iter().map(|it| it.key()).filter(|it| *it != me.key());
        let network = Network {
            identity: Some(me.clone()),
            close: if close { others.collect() } else { Vec::new() },
            only: Some(who.iter().map(|it| it.key()).collect()),
            meeting: vec![meeting.address.clone()],
            relay: Some(RelayPass {
                server: far.address.clone(),
                ticket,
                lent: None,
                is_ample: true,
            }),
            hidden: true,
            ..Network::default()
        };
        let about = About { owner: None, keeping: Keeping::Nobody, ..About::from("voz") };
        let key = Key { invite: invite.clone(), pass: "senha".into() };
        let started = Instant::now();
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let room = Room::reopen(key, about, &format!("p{at}"), (false, false), network, sinks);
        rooms.push(room);
        let is_with = |room: &Room, all: usize| {
            let people = room.snapshot().people;
            people.len() == all && people.iter().all(|it| it.connected)
        };
        let mut first = None;
        loop {
            let room = &rooms[at];
            let snapshot = room.snapshot();
            if first.is_none() && (at == 0 || snapshot.people.iter().any(|it| it.connected)) {
                first = Some(started.elapsed());
            }
            if is_with(room, at) && (at > 0 || snapshot.invite.is_some()) {
                break;
            }
            assert!(started.elapsed() < Duration::from_secs(60), "{at}: {snapshot:?}");
            for room in &rooms {
                room.media().voice(nekoyobu_clock::now(), &[1; 40]);
            }
            thread::sleep(Duration::from_millis(20));
        }
        println!(
            "{at}: a primeira em {:.1?}, com todos em {:.1?}",
            first.unwrap(),
            started.elapsed()
        );
    }
    // O caminho de cada um, olhado muitas vezes: não pode ficar trocando.
    let (mut flips, mut old) = (0, Vec::new());
    let (before, watch) = (far.passed.load(Ordering::Relaxed), Instant::now());
    while watch.elapsed() < Duration::from_secs(6) {
        let now: Vec<Vec<Option<Path>>> = rooms
            .iter()
            .map(|room| room.snapshot().people.iter().map(|it| it.path).collect())
            .collect();
        flips += usize::from(old != now && !old.is_empty());
        old = now;
        thread::sleep(Duration::from_millis(3));
    }
    let passed = far.passed.load(Ordering::Relaxed) - before;
    println!("trocas: {flips}, pacotes no servidor: {passed}");
    println!("{:?}", old.first());
    far.closed.store(true, Ordering::Relaxed);
    passed
}

/// Um pacote em cada vinte se perde, e todos se ligam a todos mesmo assim.
#[test]
fn everyone_gets_in_through_a_server_that_loses_packets() {
    let passed = gather(4, false, 30, 20);
    // Eram mais de cinco mil: o motor enchia a rede para a medir, sem ninguém mandar imagem.
    assert!(passed < 1500, "{passed} pacotes com todos calados");
}

#[test]
#[ignore = "mede"]
fn measure_30_0() {
    gather(6, false, 30, 0);
}

#[test]
#[ignore = "mede"]
fn measure_30_20() {
    gather(6, false, 30, 20);
}

#[test]
#[ignore = "mede"]
fn measure_90_10() {
    gather(6, false, 90, 10);
}

#[test]
#[ignore = "mede"]
fn measure_close_30_20() {
    gather(6, true, 30, 20);
}
