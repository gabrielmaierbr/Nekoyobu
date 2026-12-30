//! Deixa um perfil inventado à espera de um celular, como o computador faz ao mostrar o QR, e diz o código.
//! Com um endereço, o perfil já está naquele servidor. Só para as provas do GitHub. Ele some de lá quando o celular o lê.
//!
//! Com `mesa <endereço> <segundos>`, o computador dessa conta também está lá, no canal de voz.

use std::sync::Arc;
use std::time::{Duration, Instant};

use nekoyobu_core::devices::{hex, linked};
use nekoyobu_core::luggage::Luggage;
use nekoyobu_hub::{Address, Ask, Client, Doing, Key};
use nekoyobu_network::{
    Invite, Key as RoomKey, Linked, MEETING_POINTS, Pair, Roster, Vault, code as code_of, new_code,
};
use nekoyobu_storage::{Bond, Computer, Friend, Links, SavedRoom, SavedServer, Settings, Store};

fn main() {
    let folder = std::env::temp_dir().join(format!("nekoyobu-perfil-{}", std::process::id()));
    let store = Store::at(&folder);
    let [account, keeper, here, phone] = [(); 4].map(|()| Pair::random().expect("sorteio"));
    store.adopt(&hex(account.seed())).expect("a pasta de testes");
    let mut settings = Settings::default();
    settings.interface.nickname = "Ana".into();
    let mut words: Vec<_> = std::env::args().skip(1).collect();
    let is_open = words.first().is_some_and(|it| it == "mesa");
    let seconds = if is_open { words.pop().and_then(|it| it.parse().ok()) } else { None };
    words.retain(|it| it != "mesa");
    let servers = words.iter().cloned();
    let servers = servers.map(|address| SavedServer { address, ..SavedServer::default() });
    settings.servers = servers.collect();
    // Uma sala salva, uma recente e um amigo, para a tela ter o que mostrar.
    let room = |name: &str, favorite| {
        let mut invite = Invite::new(Vec::new()).expect("sorteio");
        invite.server = Some(MEETING_POINTS[0].to_owned());
        let key = RoomKey { invite, pass: "senha".into() }.to_string();
        let people = vec!["Leo".to_owned(), "Bia".to_owned()];
        SavedRoom {
            name: name.into(),
            people,
            last: 1_790_000_000,
            key,
            favorite,
            ..SavedRoom::default()
        }
    };
    settings.rooms = vec![room("Toca-da-Ana", true), room("Jogatina", false)];
    let leo = Pair::random().expect("sorteio").public();
    settings.friends = vec![Friend {
        code: code_of(leo),
        key: leo.to_string(),
        name: "Leo".into(),
        bond: Bond::Friends,
        ..Friend::default()
    }];
    let both = [(&here, "Mesa"), (&phone, "Celular")];
    let roster = both.map(|(pair, _)| pair.public()).to_vec();
    let links = Links {
        device: hex(phone.seed()),
        roster: serde_json::to_string(&Roster::new(&account, &keeper, 1, roster)).expect("lista"),
        computers: both
            .map(|(pair, name)| Computer {
                key: pair.public().to_string(),
                name: name.into(),
                since: 0,
            })
            .to_vec(),
        ..Links::default()
    };
    let mine = Links { device: hex(here.seed()), ..links.clone() };
    let luggage = Luggage::of(&store, &settings, Some(links), false, Vec::new()).expect("perfil");
    let code = new_code().expect("código");
    let vault = Vault::of(&code).expect("código");
    let sealed = vault.pack(luggage.light().expect("perfil"), 1).expect("cabe");
    let _ = std::fs::remove_dir_all(folder);
    assert!(vault.keep(&MEETING_POINTS.map(str::to_owned), &sealed), "ninguém ficou com ele");
    println!("{code}");
    if let Some(seconds) = seconds {
        // O simulado alcança esta máquina por outro endereço.
        let address = words[0].replace("10.0.2.2", "127.0.0.1");
        sit(&address, &account, linked(&mine, account.public()), seconds);
    }
}

fn sit(address: &str, account: &Pair, linked: Option<Arc<Linked>>, seconds: u64) {
    let me = Key::from_seed(account.seed()).expect("chave").on_device("mesa").linked_by(linked);
    let address = address.parse::<Address>().expect("o endereço");
    let client = Client::open(address, me, "Ana".into(), None, None);
    let until = Instant::now() + Duration::from_secs(seconds);
    let mut has_asked = false;
    while Instant::now() < until {
        let voice = client.with(|it| it.voices.first().map(|voice| voice.id));
        if let Some(channel) = voice.filter(|_| !has_asked) {
            let doing = Doing::default();
            client.ask(Ask::Voice { channel: Some(channel), ticket: "mesa".into(), doing });
            has_asked = true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
