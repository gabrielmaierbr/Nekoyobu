//! Um servidor só deste computador, para as provas do celular simulado: `casa <porta> <segundos>`. Com `internet`
//! no fim, é como um em VPS: a voz passa por ele. Quem cuida dele se chama Bia, que escreve no canal de texto de tempos em tempos.

use std::net::Ipv4Addr;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nekoyobu_hub::{
    Address, Ask, Attached, Client, Event, Face, Key, Phase, Post, Role, Setup, Sign, upload_bytes,
};
use nekoyobu_server::Server;

const WIDE: &[u8] = include_bytes!("faixa.jpg");

fn main() {
    let mut words = std::env::args().skip(1);
    let port = words.next().and_then(|it| it.parse().ok()).expect("a porta");
    let seconds = words.next().and_then(|it| it.parse().ok()).unwrap_or(60);
    let home = words.next().map(|it| it != "internet");
    let folder = std::env::temp_dir().join(format!("nekoyobu-casa-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a pasta de testes");
    // Sem um dono, todos ficariam esperando por ele.
    let seed = Key::random_seed().expect("sorteio");
    let bia = Key::from_seed(seed).expect("chave");
    let setup = Setup::new("Toca", Some(bia.public())).expect("a configuração");
    let setup = Setup { port, approval: false, home, ..setup };
    let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).expect("o servidor");
    println!("aberto em {}", server.address);

    let until = Instant::now() + Duration::from_secs(seconds);
    let address = Address { host: "127.0.0.1".into(), port: server.address.port() };
    let me = Key::from_seed(seed).expect("chave");
    let client = Client::open(address.clone(), me, "Bia".into(), None, None);
    let is_ready = || client.with(|it| it.phase == Phase::Open && !it.channels.is_empty());
    while !is_ready() {
        assert!(Instant::now() < until, "Bia não entrou");
        std::thread::sleep(Duration::from_millis(100));
    }
    let (known, text, voice) = client.with(|it| (it.key, it.channels[0].id, it.voices[0].id));
    let known = known.expect("a chave do servidor");
    let still = upload_bytes((&address, &bia, known), WIDE).expect("a imagem");
    let face = Face { still: still.clone(), motion: None };
    for of in [Sign::Server, Sign::Text(text), Sign::Voice(voice)] {
        client.ask(Ask::Sign { of, picture: Some(face.clone()) });
    }
    client.ask(Ask::Image(Some(face)));
    client.ask(Ask::Shout { text: Some("Reinicio hoje, 20h".into()), seconds: None });
    let mut ticket = 0;
    let mut say = |words: String, files| {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis();
        let at = u64::try_from(now).unwrap_or_default();
        ticket += 1;
        let post = Post::write(&bia, known, (text, at), words, files);
        client.ask(Ask::Say { ticket, post });
    };
    let size = WIDE.len() as u64;
    let file = Attached { name: "faixa.jpg".into(), size, sha256: still };
    say("olha a **faixa** nova".into(), vec![file]);
    for number in 1.. {
        std::thread::sleep(Duration::from_secs(8));
        if Instant::now() > until {
            break;
        }
        say(format!("@Ana recado {number}"), Vec::new());
        // O que os outros escreveram, para a prova conferir.
        while let Some(event) = client.poll() {
            if let Event::Said(said) = event {
                println!("escrito: {}", said.text());
            }
        }
        // Quem chega vira da administração, para a prova de Gerenciar.
        let new = client.with(|it| {
            let new = it.members.iter().filter(|member| member.role == Role::Member);
            new.map(|member| member.key).collect::<Vec<_>>()
        });
        for key in new {
            client.ask(Ask::SetRole { key, role: Role::Admin });
        }
    }
    drop(client);
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}
