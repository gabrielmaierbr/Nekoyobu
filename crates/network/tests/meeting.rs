//! O ponto de encontro diante de gente mal-intencionada. Vale para o dos testes e para o de verdade,
//! que precisam se comportar igual:
//!
//! ```text
//! cd meeting-point && npx wrangler dev --port 8787
//! NEKO_MEETING=127.0.0.1:8787 cargo test -p nekoyobu-network
//! ```

use std::net::TcpStream;
use std::sync::LazyLock;
use std::time::Duration;

use nekoyobu_meeting_point::Server;
use nekoyobu_network::{Online, check_meeting};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Error, Message, WebSocket, connect};

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

fn server() -> String {
    static SERVER: LazyLock<Server> = LazyLock::new(Server::start);
    std::env::var("NEKO_MEETING").unwrap_or_else(|_| SERVER.address.clone())
}

/// Uma sala por teste, para um não atrapalhar o outro.
fn room() -> String {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    format!("{:064x}", nanos.as_nanos())
}

/// O código HTTP, quando o servidor recusa.
fn join(room: &str, host: Option<(&str, u64)>) -> Result<Socket, u16> {
    let address = format!("ws://{}/v1/room/{room}", server());
    let mut request = address.into_client_request().unwrap();
    if let Some((owner, epoch)) = host {
        // Com um nome e com o outro, na mesma sala.
        let names = [["X-Bando-Owner", "X-Bando-Epoch"], ["X-Neko-Owner", "X-Neko-Epoch"]];
        let [first, second] = names[usize::from(epoch % 2 == 0)];
        request.headers_mut().insert(first, owner.repeat(64).parse().unwrap());
        request.headers_mut().insert(second, epoch.into());
    }
    match connect(request) {
        Ok((socket, _)) => {
            if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            }
            Ok(socket)
        }
        Err(Error::Http(answer)) => Err(answer.status().as_u16()),
        Err(error) => panic!("{error}"),
    }
}

fn binary(socket: &mut Socket) -> Vec<u8> {
    match socket.read().unwrap() {
        Message::Binary(data) => data.to_vec(),
        other => panic!("{other:?}"),
    }
}

fn close_code(socket: &mut Socket) -> u16 {
    match socket.read().unwrap() {
        Message::Close(Some(frame)) => frame.code.into(),
        other => panic!("{other:?}"),
    }
}

#[test]
fn only_the_owner_hosts_and_the_newest_wins() {
    let room = room();
    assert_eq!(join(&room, None).unwrap_err(), 404);
    let mut first = join(&room, Some(("a", 1))).unwrap();
    // Quem só conhece a sala não toma o lugar do anfitrião.
    assert_eq!(join(&room, Some(("b", 9))).unwrap_err(), 409);
    // O mesmo dono, em geração mais nova, assume. O antigo não volta.
    let mut second = join(&room, Some(("a", 2))).unwrap();
    assert_eq!(close_code(&mut first), 4001);
    assert_eq!(join(&room, Some(("a", 1))).unwrap_err(), 409);
    second.send(Message::text("ping")).unwrap();
    assert_eq!(second.read().unwrap(), Message::text("pong"));
}

#[test]
fn guests_talk_only_to_the_host_and_within_limits() {
    let room = room();
    let mut host = join(&room, Some(("a", 0))).unwrap();
    let (mut leo, mut bia) = (join(&room, None).unwrap(), join(&room, None).unwrap());
    leo.send(Message::binary(&b"oi"[..])).unwrap();
    let from_leo = binary(&mut host);
    assert_eq!(&from_leo[4..], b"oi");
    let answer = [&from_leo[..4], b"entra"].concat();
    host.send(Message::binary(answer)).unwrap();
    assert_eq!(binary(&mut leo), b"entra");

    // Bia não recebe a resposta do Leo, e insistir demais a desliga.
    for _ in 0..5 {
        bia.send(Message::binary(&b"x"[..])).unwrap();
    }
    assert_eq!(close_code(&mut bia), 4002);
    let mut heard = 0;
    while binary(&mut host).len() > 4 {
        heard += 1;
    }
    assert_eq!(heard, 4, "o quinto não passa, e o vazio avisa que ela saiu");

    // Não cabe gente sem fim.
    let crowd: Vec<_> = (0..20).map(|_| join(&room, None)).collect();
    assert_eq!(crowd.iter().filter(|guest| guest.is_ok()).count(), 15);
    // Sem anfitrião, quem esperava é avisado.
    host.close(None).unwrap();
    assert_eq!(close_code(&mut leo), 4004);
}

#[test]
fn preferences_test_tells_right_from_wrong_servers() {
    assert!(check_meeting(&server()));
    assert!(!check_meeting("127.0.0.1:9"));
    assert!(!check_meeting("não é um servidor"));
}

/// O de verdade junta as mudanças de 30 segundos em um aviso.
#[test]
fn everyone_online_is_counted_and_nobody_is_named() {
    let wait = |online: &Online, wanted| {
        let start = std::time::Instant::now();
        while online.count() != Some(wanted) {
            assert!(
                start.elapsed() < Duration::from_secs(45),
                "{:?} e não {wanted}",
                online.count()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let ana = Online::open(server());
    wait(&ana, 1);
    let leo = Online::open(server());
    // Quem chega sabe na hora.
    wait(&leo, 2);
    wait(&ana, 2);
    drop(leo);
    wait(&ana, 1);
    // Quem fala qualquer coisa ali é desligado.
    let (mut odd, _) = connect(format!("ws://{}/v1/online", server())).unwrap();
    assert!(odd.read().unwrap().is_text());
    odd.send(Message::text("oi")).unwrap();
    let is_over = (0..3).any(|_| !matches!(odd.read(), Ok(Message::Text(_))));
    assert!(is_over, "continuou ligado");
    assert_eq!(Online::open("127.0.0.1:9".into()).count(), None);
}

fn write(room: &str, letter: &str, data: &[u8]) -> u16 {
    let address = format!("ws://{}/v1/room/{room}", server());
    let mut request = address.into_client_request().unwrap();
    let name = if letter == "b" { "X-Neko-Letter" } else { "X-Bando-Letter" };
    request.headers_mut().insert(name, letter.repeat(64).parse().unwrap());
    let (mut socket, _) = connect(request).unwrap();
    socket.send(Message::binary(data.to_vec())).unwrap();
    close_code(&mut socket)
}

#[test]
fn letters_wait_once_and_have_limits() {
    let room = room();
    assert_eq!(write(&room, "a", b"primeira"), 4005);
    assert_eq!(write(&room, "a", b"segunda"), 4005);
    assert_eq!(write(&room, "b", b"outra"), 4005);
    assert_eq!(write(&room, "b", b""), 4005);
    assert_eq!(write(&room, "c", &[0; 5000]), 4002);
    // Quem deixa um pedido não abre a sala para os outros.
    assert_eq!(join(&room, None).err(), Some(404));
    let mut host = join(&room, Some(("d", 1))).unwrap();
    let letter = binary(&mut host);
    assert_eq!(&letter[4..], b"segunda");
    // Sem resposta, continua lá para a próxima vez.
    drop(host);
    let mut host = join(&room, Some(("d", 2))).unwrap();
    assert_eq!(binary(&mut host), letter);
    host.send(Message::binary([&letter[..4], b"recebido"].concat())).unwrap();
    host.send(Message::text("ping")).unwrap();
    assert!(host.read().unwrap().is_text());
    drop(host);
    let mut host = join(&room, Some(("d", 3))).unwrap();
    host.send(Message::text("ping")).unwrap();
    assert!(host.read().unwrap().is_text(), "o pedido lido voltou");
}

/// A cópia de um perfil volta inteira com o código, e só com ele. Quem a deixou a troca e a apaga.
#[test]
fn a_lost_profile_comes_back_with_the_code() {
    use nekoyobu_network::{Found, Vault};
    let server = server();
    let here = std::slice::from_ref(&server);
    let vault = Vault::of(&nekoyobu_network::pack(b"x").unwrap().1).unwrap();
    assert_eq!(vault.find(here), Found::Nothing);
    let first = vault.pack([b"primeiro".to_vec()], 10).unwrap();
    assert!(vault.keep(here, &first));
    assert_eq!(vault.find(here), Found::Here(b"primeiro".to_vec()));
    // Uma grande, mais nova, no lugar da outra.
    let mut noise = vec![0_u8; 200 * 1024];
    let mut seed = 7_u32;
    for byte in &mut noise {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = seed.to_be_bytes()[0];
    }
    assert!(vault.keep(here, &vault.pack([noise.clone()], 11).unwrap()));
    assert_eq!(vault.find(here), Found::Here(noise.clone()));
    // Um servidor fora do ar não esconde a que há em outro. Sem nenhuma, não se diz que não existe.
    let both = ["127.0.0.1:1".to_owned(), server.clone()];
    assert_eq!(vault.find(&both), Found::Here(noise));
    let other = Vault::of(&nekoyobu_network::pack(b"x").unwrap().1).unwrap();
    assert_eq!(other.find(&both), Found::Unreachable);
    assert_eq!(other.find(here), Found::Nothing);
    assert!(!vault.forget(&both) && vault.forget(here));
    assert_eq!(vault.find(here), Found::Nothing);
}

/// Quem descobrisse o lugar de uma cópia não conseguiria trocá-la, nem apagá-la, nem enchê-lo.
#[test]
fn a_copy_belongs_to_whoever_left_it() {
    let place = room();
    let go = |owner: Option<&str>| {
        let address = format!("ws://{}/v1/vault/{place}", server());
        let mut request = address.into_client_request().unwrap();
        if let Some(owner) = owner {
            request.headers_mut().insert("X-Bando-Owner", owner.repeat(64).parse().unwrap());
        }
        match connect(request) {
            Ok((socket, _)) => Ok(socket),
            Err(Error::Http(answer)) => Err(answer.status().as_u16()),
            Err(error) => panic!("{error}"),
        }
    };
    let end = |mut socket: Socket, data: Vec<u8>| {
        socket.send(Message::binary(data)).unwrap();
        loop {
            match socket.read() {
                Ok(Message::Close(frame)) => return frame.map(|it| u16::from(it.code)),
                Ok(_) => {}
                Err(error) => panic!("{error}"),
            }
        }
    };
    assert_eq!(go(None).err(), Some(404));
    assert_eq!(end(go(Some("a")).unwrap(), vec![1; 9]), Some(4005));
    assert_eq!(go(Some("b")).err(), Some(409));
    assert_eq!(end(go(Some("a")).unwrap(), vec![1; 256 * 1024 + 1]), Some(4002));
    // Quem só lê não muda nada.
    let mut reader = go(None).unwrap();
    assert_eq!(binary(&mut reader), [1; 9]);
    assert_eq!(end(reader, Vec::new()), Some(4002));
    assert_eq!(binary(&mut go(None).unwrap()), [1; 9]);
    assert_eq!(end(go(Some("a")).unwrap(), Vec::new()), Some(4005));
    assert_eq!(go(None).err(), Some(404));
}

/// Como se viesse desta rede. Só o servidor dos testes acredita nisto.
fn leave_from(network: &str, path: &str, header: &'static str, name: &str, data: &[u8]) -> u16 {
    let address = format!("ws://{}/v1/{path}", server());
    let mut request = address.into_client_request().unwrap();
    request.headers_mut().insert(header, name.parse().unwrap());
    request.headers_mut().insert("X-Test-Network", network.parse().unwrap());
    // Quem tenta dizer a própria marca não escapa da conta.
    let forged = name[56..].parse().unwrap();
    request.headers_mut().insert("X-Network-Mark", forged);
    let (mut socket, _) = connect(request).unwrap();
    socket.send(Message::binary(data.to_vec())).unwrap();
    close_code(&mut socket)
}

/// Quem tem o ID de alguém não consegue encher a fila dela e deixar os outros de fora.
#[test]
fn one_network_does_not_fill_the_queue_of_someone() {
    let (room, net) = (room(), room());
    let path = format!("room/{room}");
    let name = |who: u32| format!("{who:08x}{}", "0".repeat(56));
    let write = |network: &str, who: u32| {
        let network = format!("{net} {network}");
        leave_from(&network, &path, "X-Bando-Letter", &name(who), &who.to_be_bytes())
    };
    assert!((1..=32).all(|who| write("a", who) == 4005));
    assert_eq!(write("a", 33), 4002);
    // Trocar um que já está lá continua valendo.
    assert_eq!(write("a", 1), 4005);
    // Cheia. Quem chega de outra rede entra, no lugar do mais antigo de quem ocupa mais.
    assert!((101..=103).all(|who| write("b", who) == 4005));
    assert_eq!(write("c", 201), 4005);
    assert_eq!(write("a", 33), 4002);
    let mut host = join(&room, Some(("d", 1))).unwrap();
    let mut from: Vec<u32> =
        (0..32).map(|_| u32::from_be_bytes(*binary(&mut host).first_chunk().unwrap())).collect();
    from.sort_unstable();
    assert_eq!(from.iter().filter(|who| **who < 100).count(), 28);
    assert!([1, 101, 102, 103, 201].iter().all(|who| from.contains(who)));
}

/// Uma rede não enche o espaço de todos com cópias de perfis inventados. Renovar continua valendo.
#[test]
fn one_network_leaves_few_new_copies_a_day() {
    let net = room();
    let places: Vec<_> = (0..21).map(|at| format!("vault/{at:02x}{}", &room()[2..])).collect();
    let owner = "a".repeat(64);
    let keep =
        |network: &str, place: &str| leave_from(network, place, "X-Bando-Owner", &owner, b"copia");
    assert!(places[..20].iter().all(|place| keep(&net, place) == 4005));
    assert_eq!(keep(&net, &places[20]), 4002);
    assert_eq!(keep(&net, &places[0]), 4005);
    assert_eq!(keep(&format!("{net} outra"), &places[20]), 4005);
}

/// Como [`join`], com o que o dono mostra. `X-Test-Network` só vale nos testes.
fn claim(path: &str, headers: &[(&'static str, String)]) -> Result<Socket, u16> {
    let address = format!("ws://{}/v1/{path}", server());
    let mut request = address.into_client_request().unwrap();
    for (name, value) in headers {
        request.headers_mut().insert(*name, value.parse().unwrap());
    }
    match connect(request) {
        Ok((socket, _)) => {
            if let MaybeTlsStream::Plain(stream) = socket.get_ref() {
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
            }
            Ok(socket)
        }
        Err(Error::Http(answer)) => Err(answer.status().as_u16()),
        Err(error) => panic!("{error}"),
    }
}

/// Uma porta que sai de uma chave é de quem a tem, mesmo que outra pessoa tenha chegado antes.
#[test]
fn the_real_owner_takes_the_door_back() {
    use nekoyobu_deed::{board_of, claim as deed, crew_door, room_of, statement};
    use nekoyobu_network::{Pair, code};
    let (ana, eva) = (Pair::random().unwrap(), Pair::random().unwrap());
    let (hers, others) = ("a".repeat(64), "b".repeat(64));
    let signed = |pair: &Pair, place: &str, owner: &str| {
        deed(pair.public(), &pair.sign(&statement(place, owner)))
    };
    for secret in [code(ana.public()), crew_door(ana.public())] {
        let room = room_of(&secret).unwrap();
        let path = format!("room/{room}");
        let come = |owner: &str, epoch: u64, claim: Option<String>| {
            let mut all =
                vec![("X-Bando-Owner", owner.to_owned()), ("X-Bando-Epoch", epoch.to_string())];
            all.push(("X-Bando-Keep", "1".to_owned()));
            all.extend(claim.map(|it| ("X-Neko-Claim", it)));
            self::claim(&path, &all)
        };
        // Eva chega antes, em uma geração mais nova, e quer ficar.
        let mut first = come(&others, 90, None).unwrap();
        assert_eq!(come(&hers, 1, None).unwrap_err(), 409);
        // Nem com a assinatura de outra chave, nem com a de Ana para outra prova de dono.
        for bad in [signed(&eva, &room, &hers), signed(&ana, &room, &others), "x".repeat(192)] {
            assert_eq!(come(&hers, 1, Some(bad)).unwrap_err(), 409);
        }
        let mut old = come(&hers, 1, Some(signed(&ana, &room, &hers))).unwrap();
        assert_eq!(close_code(&mut first), 4001);
        // Entre os aparelhos dela, vale o mais novo: a assinatura, que os dois têm, não derruba ninguém.
        let second = come(&hers, 5, None).unwrap();
        assert_eq!(close_code(&mut old), 4001);
        assert_eq!(come(&hers, 1, None).unwrap_err(), 409);
        assert_eq!(come(&hers, 1, Some(signed(&ana, &room, &hers))).unwrap_err(), 409);
        drop(second);
        std::thread::sleep(Duration::from_millis(300));
        // Com Ana fora, a porta continua dela, e quem escreve deixa o recado.
        assert_eq!(come(&others, 99, None).unwrap_err(), 409);
        assert_eq!(write(&room, "c", b"oi"), 4005);
        let mut back = come(&hers, 2, None).unwrap();
        assert_eq!(&binary(&mut back)[4..], b"oi");
    }
    // E o mural, do mesmo jeito.
    let place = board_of(ana.public());
    let put = |owner: &str, claim: Option<String>, data: &[u8]| {
        let mut all = vec![("X-Bando-Owner", owner.to_owned())];
        all.extend(claim.map(|it| ("X-Bando-Claim", it)));
        let mut socket = self::claim(&format!("vault/{place}"), &all)?;
        socket.send(Message::binary(data.to_vec())).unwrap();
        Ok(close_code(&mut socket))
    };
    let read = || binary(&mut self::claim(&format!("vault/{place}"), &[]).unwrap());
    assert_eq!(put(&others, None, b"lixo"), Ok(4005));
    assert_eq!(put(&hers, None, b"certo"), Err(409));
    assert_eq!(put(&hers, Some(signed(&eva, &place, &hers)), b"certo"), Err(409));
    assert_eq!(put(&hers, Some(signed(&ana, &place, &hers)), b"certo"), Ok(4005));
    assert_eq!((read(), put(&others, None, b"lixo")), (b"certo".to_vec(), Err(409)));
}

/// A idade de uma conta vem assinada, e uma rede não cria muitas contas por dia.
#[test]
fn an_account_proves_its_age() {
    use nekoyobu_network::{Pair, PublicKey, ask_birth};
    let stamps =
        std::env::var("NEKO_STAMPS").map_or_else(|_| Server::stamps(), |it| it.parse().unwrap());
    let key = Pair::random().unwrap().public();
    let birth = ask_birth(&[server()], key, stamps).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap();
    assert!(now.as_millis().abs_diff(birth.at.into()) < 60_000);
    assert!(birth.is_of(key, stamps) && !birth.is_of(PublicKey([1; 32]), stamps));
    let ask = || {
        let network = vec![("X-Test-Network", format!("casa {}", room()))];
        move || claim(&format!("birth/{}", "a".repeat(64)), &network).unwrap_err()
    };
    let (one, other) = (ask(), ask());
    assert!((0..5).all(|_| one() == 404));
    assert_eq!((one(), other()), (429, 404));
}
