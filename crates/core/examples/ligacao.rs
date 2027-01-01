//! Um amigo que liga para o celular das provas. Deixa um perfil à espera do celular, como `perfil`, já com Leo na
//! lista, e diz o código. Depois, a cada arquivo `ligar` que aparecer nesta pasta, Leo chama. Conta o que acontece.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use nekoyobu_core::devices::hex;
use nekoyobu_core::luggage::Luggage;
use nekoyobu_network::{
    Book, Event, FriendEvent, Friends, Identity, MEETING_POINTS, Network, Pair, Room, Roster, STUN,
    STUN_TOO, Sink, Vault, code as code_of, new_code,
};
use nekoyobu_storage::{Bond, Computer, Friend, Links, Settings, Store};

/// Leo só conta que o ouviram: não toca nada.
struct Silent;

impl Sink for Silent {
    fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
        0
    }
}

fn network(seed: [u8; 32]) -> Network {
    Network {
        identity: Some(Arc::new(Identity::from_seed(&seed).expect("chave"))),
        meeting: MEETING_POINTS.map(str::to_owned).to_vec(),
        stun: [STUN, STUN_TOO].map(str::to_owned).to_vec(),
        ..Network::default()
    }
}

fn main() {
    let seconds = std::env::args().nth(1).and_then(|it| it.parse().ok()).unwrap_or(600);
    let [ana, leo, keeper, phone] = [(); 4].map(|()| Pair::random().expect("sorteio"));
    let callee = ana.public();
    // Leo pede a amizade, para se saber como falar com ele.
    let asked = vec![code_of(ana.public())];
    let asked = Book { vouched: asked.clone(), asked, ..Book::default() };
    let door = Friends::open("Leo", network(leo.seed()), asked).expect("Leo");
    let hall = Friends::open("Ana", network(ana.seed()), Book::default()).expect("Ana");
    let start = Instant::now();
    let contact = loop {
        if let Some(FriendEvent::Wants(contact)) = hall.poll() {
            break contact;
        }
        assert!(start.elapsed() < Duration::from_secs(60), "o pedido não chegou");
        std::thread::sleep(Duration::from_millis(50));
    };
    drop(hall);

    let folder = std::env::temp_dir().join(format!("nekoyobu-ligacao-{}", std::process::id()));
    let store = Store::at(&folder);
    store.adopt(&hex(ana.seed())).expect("a pasta de testes");
    let mut settings = Settings::default();
    settings.interface.nickname = "Ana".into();
    settings.friends = vec![Friend {
        code: code_of(contact.key),
        key: contact.key.to_string(),
        mailbox: contact.mailbox.to_string(),
        name: "Leo".into(),
        bond: Bond::Friends,
        ..Friend::default()
    }];
    let roster = Roster::new(&ana, &keeper, 1, vec![phone.public()]);
    let links = Links {
        device: hex(phone.seed()),
        roster: serde_json::to_string(&roster).expect("lista"),
        computers: vec![Computer {
            key: phone.public().to_string(),
            name: "Celular".into(),
            since: 0,
        }],
        ..Links::default()
    };
    let luggage = Luggage::of(&store, &settings, Some(links), false, Vec::new()).expect("perfil");
    let code = new_code().expect("código");
    let sealed = Vault::of(&code).expect("código").pack(luggage.light().expect("perfil"), 1);
    let _ = std::fs::remove_dir_all(folder);
    let servers = MEETING_POINTS.map(str::to_owned);
    assert!(Vault::of(&code).expect("código").keep(&servers, &sealed.expect("cabe")));
    println!("{code}");

    let mut link: Option<(_, u64, Room)> = None;
    let mut call: Option<Room> = None;
    let (mut was_here, mut was_with) = (false, false);
    let mut roused = Instant::now();
    while start.elapsed() < Duration::from_secs(seconds) {
        std::thread::sleep(Duration::from_millis(50));
        while let Some(event) = door.poll() {
            match event {
                FriendEvent::Accepted(contact) => {
                    let friends = vec![(contact.key, contact.mailbox)];
                    door.set_book(Book { friends, ..Book::default() });
                }
                FriendEvent::Linked { key, link: number, room } => link = Some((key, number, room)),
                _ => {}
            }
        }
        let mut is_over = false;
        if let Some((key, number, room)) = &link {
            let is_here = room.snapshot().people.iter().any(|it| it.connected);
            if is_here != was_here {
                println!("{}", if is_here { "online" } else { "offline" });
                was_here = is_here;
            }
            while let Some(event) = room.poll() {
                match event {
                    Event::Ringing => println!("tocando"),
                    Event::Declined => println!("recusada"),
                    Event::Dozing => door.slept(*key),
                    Event::Over(end) => {
                        door.ended(*key, *number, true, end == nekoyobu_network::End::Closed);
                        is_over = true;
                    }
                    _ => {}
                }
            }
        }
        if is_over {
            link = None;
            was_here = false;
        }
        if Path::new("ligar").exists() && call.is_none() {
            let _ = std::fs::remove_file("ligar");
            let sinks = Box::new(|_| Box::new(Silent) as Box<dyn Sink>);
            let room = Room::host("Leo", "Leo", (false, false), network(leo.seed()), sinks);
            call = Some(room.expect("a sala"));
            println!("abrindo");
        }
        // O celular cochila: acorda-o, como o programa faz.
        if call.is_some() && link.is_none() && roused.elapsed() > Duration::from_secs(3) {
            roused = Instant::now();
            door.rouse(callee);
        }
        if let Some(room) = &call {
            let snapshot = room.snapshot();
            if let (Some(invite), Some((_, _, friend))) = (&snapshot.invite, &link)
                && !Path::new("chamou").exists()
            {
                friend.call(invite, "Leo");
                let _ = std::fs::write("chamou", "");
                println!("chamando");
            }
            let other = snapshot.people.iter().find(|it| it.connected);
            if other.is_some() != was_with {
                was_with = other.is_some();
                println!("{}", if was_with { "atendida" } else { "desligada" });
            }
        }
        if Path::new("encerrar").exists() {
            let _ = std::fs::remove_file("encerrar");
            let _ = std::fs::remove_file("chamou");
            if let Some((_, _, friend)) = &link {
                friend.call_off();
            }
            call.take().into_iter().for_each(Room::close);
            was_with = false;
            println!("encerrada");
        }
    }
}
