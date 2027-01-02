//! Amigos que se acham pelo ID, com um ponto de encontro neste computador.

use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_meeting_point::Server;
use nekoyobu_network::{
    Book, Contact, End, Event, FileId, FriendEvent, Friends, Identity, Invite, Linked, Network,
    Pair, PublicKey, Room, Roster, Rosters, TransferState, code,
};

struct Friend {
    identity: Arc<Identity>,
    linked: Option<Arc<Linked>>,
    rosters: Rosters,
    unlinked: Option<Roster>,
    /// O que escrevi por outro dispositivo.
    echoed: Vec<String>,
    answered: bool,
    /// Os arquivos que apareceram, e se fui eu que mandei por outro dispositivo.
    files: Vec<(FileId, String, u64, bool)>,
    /// Onde outro dispositivo meu fala.
    speaks: Option<String>,
    elsewhere: bool,
    name: &'static str,
    servers: Vec<String>,
    desk: Option<Friends>,
    book: Book,
    wants: Vec<Contact>,
    delivered: Vec<String>,
    room: Option<(PublicKey, u64, Room)>,
    links: usize,
    said: Vec<String>,
    ends: Vec<End>,
    called: Option<(Invite, String)>,
    ringing: bool,
    /// O que um servidor de grupo levaria.
    mail: Vec<(PublicKey, Vec<u8>)>,
    is_full: bool,
    nap: nekoyobu_network::Nap,
    is_phone: bool,
    /// O servidor de grupo por onde os meus dispositivos podem se ligar, e a senha que ele precisa conhecer.
    bridge: Option<nekoyobu_network::Lent>,
    /// O amigo cochila, em um celular.
    asleep: bool,
    /// O amigo é um celular: sumir pode ser só dormir.
    trusts: bool,
}

impl Friend {
    fn new(name: &'static str, servers: &[&Server]) -> Self {
        let identity = Identity::from_seed(&Identity::new_seed().unwrap()).unwrap();
        let mut friend = Self {
            identity: Arc::new(identity),
            linked: None,
            rosters: Rosters::default(),
            unlinked: None,
            echoed: Vec::new(),
            answered: false,
            files: Vec::new(),
            speaks: None,
            elsewhere: false,
            name,
            servers: match std::env::var("NEKO_MEETING") {
                // O de verdade, rodando neste computador.
                Ok(real) => vec![real],
                Err(_) => servers.iter().map(|server| server.address.clone()).collect(),
            },
            desk: None,
            book: Book::default(),
            wants: Vec::new(),
            delivered: Vec::new(),
            room: None,
            links: 0,
            said: Vec::new(),
            ends: Vec::new(),
            called: None,
            ringing: false,
            mail: Vec::new(),
            is_full: false,
            nap: nekoyobu_network::Nap::default(),
            is_phone: false,
            bridge: None,
            asleep: false,
            trusts: false,
        };
        friend.open();
        friend
    }

    fn open(&mut self) {
        let network = Network {
            identity: Some(self.identity.clone()),
            linked: self.linked.clone(),
            rosters: self.rosters.clone(),
            meeting: self.servers.clone(),
            nap: self.nap.clone(),
            is_phone: self.is_phone,
            presence: nekoyobu_network::Standing { on_phone: self.is_phone, ..Default::default() },
            ..Network::default()
        };
        self.desk = Friends::open(self.name, network, self.book.clone());
    }

    /// Fecha o programa. `crash` sem se despedir.
    fn quit(&mut self, crash: bool) {
        self.desk = None;
        if let Some((.., room)) = self.room.take() {
            if crash { room.crash() } else { room.leave() }
        }
    }

    fn code(&self) -> String {
        code(self.identity.key())
    }

    fn ask(&mut self, other: &Self) {
        self.book.asked.push(other.code());
        self.desk.as_ref().unwrap().set_book(self.book.clone());
    }

    fn befriend(&mut self, contact: &Contact) {
        self.book.asked.retain(|asked| *asked != code(contact.key));
        self.book.friends.push((contact.key, contact.mailbox));
        self.desk.as_ref().unwrap().set_book(self.book.clone());
    }

    fn follow(&mut self) {
        while let Some(event) = self.desk.as_ref().and_then(Friends::poll) {
            match event {
                FriendEvent::Wants(contact) => self.wants.push(contact),
                FriendEvent::Accepted(contact) => self.befriend(&contact),
                FriendEvent::Delivered(code) => self.delivered.push(code),
                FriendEvent::Elsewhere(on) => self.elsewhere = on,
                FriendEvent::Carry { to, data } => self.mail.push((to, data)),
                FriendEvent::Full(on) => self.is_full = on,
                FriendEvent::Vanished(_) => self.asleep = false,
                FriendEvent::Medals(_)
                | FriendEvent::Changing(_)
                | FriendEvent::Note(_)
                | FriendEvent::Met
                | FriendEvent::Moving
                | FriendEvent::Apart(_)
                | FriendEvent::Near(_)
                | FriendEvent::Talks { .. }
                | FriendEvent::Beside(_) => {}
                FriendEvent::Bridge(lent) => self.bridge = Some(lent),
                FriendEvent::Speaks(room) => self.speaks = room,
                FriendEvent::Unlinked(roster) => self.unlinked = Some(*roster),
                FriendEvent::Linked { key, link, room } => {
                    self.links += 1;
                    self.asleep = false;
                    self.room = Some((key, link, room));
                }
            }
        }
        while let Some((key, link, room)) = &self.room {
            match room.poll() {
                Some(Event::Said { text, proof, .. }) => {
                    assert!(proof.unwrap().is_valid());
                    self.said.push(text);
                }
                Some(Event::Called { invite, room }) => self.called = Some((invite, room)),
                Some(Event::Ringing) => self.ringing = true,
                Some(Event::Dozing) => {
                    self.asleep = true;
                    self.desk.as_ref().unwrap().slept(*key);
                }
                Some(Event::Echoed { text, .. }) => self.echoed.push(text),
                Some(Event::Answered) => self.answered = true,
                Some(Event::FileOffered { id, name, size, .. }) => {
                    self.files.push((id, name, size, false));
                }
                Some(Event::EchoedFile { id, name, size, .. }) => {
                    self.files.push((id, name, size, true));
                }
                Some(Event::Listed(key, roster)) => {
                    self.rosters.insert(key, *roster);
                    let desk = self.desk.as_ref().unwrap();
                    desk.set_links(self.linked.clone(), self.rosters.clone());
                }
                Some(Event::Unlinked(roster)) => self.unlinked = Some(*roster),
                Some(Event::Over(end)) => {
                    let farewell = end == End::Closed;
                    if self.trusts && end == End::Lost {
                        self.asleep = true;
                        self.desk.as_ref().unwrap().slept(*key);
                    }
                    self.desk.as_ref().unwrap().ended(*key, *link, true, farewell);
                    self.ends.push(end);
                    self.room = None;
                }
                Some(_) => {}
                None => return,
            }
        }
    }

    /// Ligado a `other`, que provou quem é.
    fn sees(&self, other: &Self) -> bool {
        self.room.as_ref().is_some_and(|(.., room)| {
            let people = room.snapshot().people;
            people.iter().any(|it| it.connected && it.identity == Some(other.identity.key()))
        })
    }

    /// Vai cochilar, como o celular com o app fora da tela.
    fn doze(&mut self) {
        if let Some((key, link, room)) = self.room.take() {
            // Nesta ordem, como no app: o que chegar daqui em diante já não conta como ouvido.
            self.desk.as_ref().unwrap().ended(key, link, true, true);
            room.doze();
        }
        self.nap.set(true);
        self.desk.as_ref().unwrap().doze(true);
    }

    fn wake(&mut self) {
        self.nap.set(false);
        self.desk.as_ref().unwrap().doze(false);
    }

    fn say(&self, text: &str) {
        self.room.as_ref().unwrap().2.say(None, text.into());
    }
}

fn until(all: &mut [&mut Friend], what: &str, done: impl Fn(&[&mut Friend]) -> bool) {
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        all.iter_mut().for_each(|friend| friend.follow());
        if done(all) {
            return;
        }
        let state: Vec<_> = all.iter().map(|it| (it.name, it.links, &it.ends, &it.said)).collect();
        assert!(Instant::now() < limit, "não aconteceu: {what} {state:?}");
        thread::sleep(Duration::from_millis(10));
    }
}

fn together(all: &[&mut Friend]) -> bool {
    all[0].sees(all[1]) && all[1].sees(all[0])
}

/// Amigos, os dois com o programa aberto.
fn pair(servers: &[&Server]) -> (Friend, Friend) {
    let (mut ana, mut leo) = (Friend::new("Ana", servers), Friend::new("Leo", servers));
    ana.ask(&leo);
    until(&mut [&mut ana, &mut leo], "pedido", |it| !it[1].wants.is_empty());
    let contact = leo.wants.remove(0);
    assert_eq!((contact.key, contact.name.as_str()), (ana.identity.key(), "Ana"));
    until(&mut [&mut ana, &mut leo], "entregue", |it| it[0].delivered == [it[1].code()]);
    leo.befriend(&contact);
    until(&mut [&mut ana, &mut leo], "ligados", together);
    assert_eq!(ana.book.friends[0].0, leo.identity.key());
    (ana, leo)
}

#[test]
fn friends_meet_by_code_and_talk() {
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    ana.say("oi, Leo");
    leo.say("oi, Ana");
    until(&mut [&mut ana, &mut leo], "conversa", |it| {
        it[0].said == ["oi, Ana"] && it[1].said == ["oi, Leo"]
    });
    // Leo sai e volta: Ana percebe na hora, e os dois se ligam de novo sozinhos.
    leo.quit(false);
    until(&mut [&mut ana], "despedida", |it| it[0].ends == [End::Closed]);
    leo.open();
    until(&mut [&mut ana, &mut leo], "de volta", together);
    // O programa de um some sem avisar, e abre outra vez na mesma hora. Vale para os dois lados: só
    // um deles começa a ligação.
    leo.quit(true);
    leo.open();
    until(&mut [&mut ana, &mut leo], "depois da queda de Leo", together);
    ana.quit(true);
    ana.open();
    until(&mut [&mut ana, &mut leo], "depois da queda", together);
    ana.say("voltei");
    until(&mut [&mut ana, &mut leo], "conversa nova", |it| {
        it[1].said.last().is_some_and(|it| it == "voltei")
    });
}

/// Ana usa a conta em dois computadores. Leo a reconhece nos dois, até ela desvincular um.
#[test]
fn an_unlinked_computer_is_nobody_to_the_friends() {
    let server = Server::start();
    let seed = Identity::new_seed().unwrap();
    let account = Pair::from_seed(seed).unwrap();
    let [keeper, desktop, laptop] = [(); 3].map(|()| Pair::random().unwrap());
    let roster = |version, all: &[&Pair]| {
        Roster::new(&account, &keeper, version, all.iter().map(|it| it.public()).collect())
    };
    let (both, one) = (roster(1, &[&desktop, &laptop]), roster(2, &[&desktop]));
    let desktop_seed = desktop.seed();
    let on = |device, roster: &Roster| {
        Some(Arc::new(Linked { device, roster: roster.clone(), change: None }))
    };

    let mut leo = Friend::new("Leo", &[&server]);
    let mut main = Friend::new("Ana", &[&server]);
    main.quit(false);
    main.identity = Arc::new(Identity::from_seed(&seed).unwrap());
    main.linked = on(desktop, &both);
    main.open();
    main.ask(&leo);
    until(&mut [&mut main, &mut leo], "pedido", |it| !it[1].wants.is_empty());
    let contact = leo.wants.remove(0);
    leo.befriend(&contact);
    until(&mut [&mut main, &mut leo], "ligados", together);
    assert_eq!(leo.rosters.get(&account.public()), Some(&both));

    // Abre o outro: os dois ficam com Leo, e nenhum incomoda o outro.
    let mut other = Friend::new("Ana", &[&server]);
    other.quit(false);
    (other.identity, other.linked) = (main.identity.clone(), on(laptop, &both));
    other.book.clone_from(&main.book);
    other.open();
    until(&mut [&mut other, &mut leo, &mut main], "no outro", |it| {
        together(it) && it[2].sees(it[1])
    });
    assert!(!main.elsewhere && !other.elsewhere && main.links == 1);

    // Desvincula o outro, com Leo por perto.
    main.linked = on(Pair::from_seed(desktop_seed).unwrap(), &one);
    let (linked, rosters) = (main.linked.clone(), Rosters::default());
    main.desk.as_ref().unwrap().set_links(linked.clone(), rosters.clone());
    main.room.as_ref().unwrap().2.set_links(linked, rosters);
    until(&mut [&mut main, &mut leo], "a lista nova", |it| {
        it[1].rosters.get(&account.public()) == Some(&one)
    });
    assert!(together(&[&mut main, &mut leo]) && main.unlinked.is_none());
    // O que ficou de fora fica sabendo na hora, e não ouve mais nada dos amigos.
    until(&mut [&mut other], "saber que saiu", |it| it[0].unlinked.as_ref() == Some(&one));
    other.quit(false);
    other.unlinked = None;
    let said = other.said.len();
    leo.say("só para a principal");
    until(&mut [&mut main, &mut leo], "ler", |it| !it[0].said.is_empty());
    assert_eq!(other.said.len(), said);
    main.quit(false);
    until(&mut [&mut leo], "despedida", |it| it[0].room.is_none());
    // O que ficou de fora ainda tem a chave da conta, mas Leo não o aceita, e ele fica sabendo.
    other.open();
    until(&mut [&mut other, &mut leo], "recusado", |it| {
        assert!(!it[1].sees(it[0]), "aceitou quem ficou de fora");
        it[0].unlinked.as_ref() == Some(&one)
    });
    // Nem fingindo ser de uma versão que não conhece a lista, e nem abrindo de novo.
    other.quit(false);
    (other.linked, other.unlinked) = (None, None);
    other.open();
    until(&mut [&mut other, &mut leo], "recusado sem lista", |it| {
        assert!(!it[1].sees(it[0]), "aceitou quem calou");
        it[0].unlinked.is_some()
    });
    other.quit(false);
    main.open();
    until(&mut [&mut main, &mut leo], "o principal continua", together);
}

/// Ana na mesa, que atende, e no celular. E Leo, amigo dela.
fn two_of_ana(server: &Server) -> (Friend, Friend, Friend) {
    let seed = Identity::new_seed().unwrap();
    let account = Pair::from_seed(seed).unwrap();
    let [keeper, desk, phone] = [(); 3].map(|()| Pair::random().unwrap());
    let roster = Roster::new(&account, &keeper, 1, vec![desk.public(), phone.public()]);
    let ana = |device, book: &Book| {
        let mut ana = Friend::new("Ana", &[server]);
        ana.quit(false);
        ana.identity = Arc::new(Identity::from_seed(&seed).unwrap());
        ana.linked = Some(Arc::new(Linked { device, roster: roster.clone(), change: None }));
        ana.book.clone_from(book);
        ana.open();
        ana
    };
    let mut leo = Friend::new("Leo", &[server]);
    let mut desk = ana(desk, &Book::default());
    desk.ask(&leo);
    until(&mut [&mut desk, &mut leo], "pedido", |it| !it[1].wants.is_empty());
    let contact = leo.wants.remove(0);
    leo.befriend(&contact);
    until(&mut [&mut desk, &mut leo], "ligados", together);
    let mut phone = ana(phone, &desk.book);
    until(&mut [&mut phone, &mut leo, &mut desk], "no celular", |it| {
        together(it) && it[2].sees(it[1])
    });
    assert_eq!((leo.links, desk.links, phone.links), (1, 1, 1));
    (desk, phone, leo)
}

/// Dois dispositivos da mesma conta: um atende os amigos, e o outro vê e faz o mesmo. Leo não percebe.
#[test]
fn two_devices_share_the_friends() {
    let server = Server::start();
    let (mut desk, mut phone, mut leo) = two_of_ana(&server);
    // O que Leo escreve chega aos dois. O que Ana escreve em um aparece no outro, e a Leo em ordem.
    leo.say("oi");
    until(&mut [&mut phone, &mut leo, &mut desk], "ler nos dois", |it| {
        it[0].said == ["oi"] && it[2].said == ["oi"]
    });
    desk.say("da mesa");
    until(&mut [&mut phone, &mut leo, &mut desk], "da mesa", |it| it[0].echoed == ["da mesa"]);
    phone.say("do celular");
    until(&mut [&mut phone, &mut leo, &mut desk], "do celular", |it| {
        it[2].echoed == ["do celular"] && it[1].said.len() == 2
    });
    desk.say("da mesa de novo");
    until(&mut [&mut phone, &mut leo, &mut desk], "de novo", |it| it[1].said.len() == 3);
    assert_eq!(leo.said, ["da mesa", "do celular", "da mesa de novo"]);
    assert!(phone.room.as_ref().unwrap().2.snapshot().undelivered.is_empty());

    // A chamada toca nos dois, e atendida em um, para no outro.
    let invite = Invite { server: Some("x".into()), ..Invite::new(Vec::new()).unwrap() };
    leo.room.as_ref().unwrap().2.call(&invite, "Jogo");
    until(&mut [&mut phone, &mut leo, &mut desk], "tocar nos dois", |it| {
        it[0].called.is_some() && it[2].called.is_some() && it[1].ringing
    });
    assert_eq!(phone.called, Some((invite, "Jogo".to_owned())));
    phone.room.as_ref().unwrap().2.answered();
    until(&mut [&mut phone, &mut leo, &mut desk], "parar no outro", |it| it[2].answered);

    // Um entra em uma chamada, e o outro sabe. O segundo que entra fica com a voz.
    let speak = |of: &Friend, room: Option<&str>| {
        of.desk.as_ref().unwrap().speak(room.map(str::to_owned));
    };
    speak(&desk, Some("Jogo"));
    until(&mut [&mut phone, &mut desk], "saber da mesa", |it| it[0].speaks.is_some());
    speak(&phone, Some("Filme"));
    until(&mut [&mut phone, &mut desk], "passar ao celular", |it| {
        it[0].speaks.is_none() && it[1].speaks.as_deref() == Some("Filme")
    });
    speak(&desk, None);
    thread::sleep(Duration::from_millis(100));
    speak(&phone, None);
    until(&mut [&mut phone, &mut desk], "ninguém", |it| it[1].speaks.is_none());

    // O que atendia fecha: o outro assume, e Leo continua com Ana.
    desk.quit(false);
    until(&mut [&mut phone, &mut leo], "assumir", together);
    phone.say("sozinho");
    until(&mut [&mut phone, &mut leo], "do que ficou", |it| {
        it[1].said.last().is_some_and(|it| it == "sozinho")
    });
    // E o primeiro, ao voltar, é quem ouve por ele.
    desk.open();
    until(&mut [&mut desk, &mut leo, &mut phone], "voltar", |it| together(it) && it[2].sees(it[1]));
    desk.say("voltei");
    until(&mut [&mut desk, &mut leo, &mut phone], "ao voltar", |it| {
        it[1].said.last().is_some_and(|it| it == "voltei")
            && it[2].echoed.last().is_some_and(|it| it == "voltei")
    });
}

/// O celular cochila sem ligação nenhuma com o amigo, que continua a vê-lo. Quem escreve o acorda, e quem some
/// de vez é notado.
#[test]
fn a_phone_that_naps_is_woken_by_a_friend() {
    let server = Server::start();
    let (mut phone, mut leo) = pair(&[&server]);
    for turn in 1..=2 {
        phone.doze();
        until(&mut [&mut phone, &mut leo], "cochilar", |it| it[1].asleep && it[1].room.is_none());
        // Ninguém o procura à toa.
        let links = leo.links;
        let quiet = Instant::now();
        while quiet.elapsed() < Duration::from_secs(3) {
            phone.follow();
            leo.follow();
            thread::sleep(Duration::from_millis(20));
        }
        assert!(leo.asleep && leo.links == links && phone.room.is_none());
        let start = Instant::now();
        leo.desk.as_ref().unwrap().rouse(phone.identity.key());
        until(&mut [&mut phone, &mut leo], "acordar", together);
        println!("acordou em {:?}", start.elapsed());
        leo.say("oi");
        until(&mut [&mut phone, &mut leo], "ler", |it| it[0].said.len() == turn);
    }
    // A porta dele cai e se refaz, com ele ainda dormindo: isso não o liga a ninguém.
    phone.doze();
    until(&mut [&mut phone, &mut leo], "dormir", |it| it[1].asleep && it[1].room.is_none());
    let links = (phone.links, leo.links);
    server.cut();
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_secs(9) {
        phone.follow();
        leo.follow();
        thread::sleep(Duration::from_millis(20));
    }
    assert_eq!((phone.links, leo.links), links, "a porta refeita procurou os amigos");
    // E por ela ele ainda é acordado.
    leo.desk.as_ref().unwrap().rouse(phone.identity.key());
    until(&mut [&mut phone, &mut leo], "acordar pela porta nova", together);
    // Acordado pela pessoa, também procura quem não cochila.
    phone.doze();
    until(&mut [&mut phone, &mut leo], "de novo", |it| it[1].asleep && it[1].room.is_none());
    phone.wake();
    until(&mut [&mut phone, &mut leo], "voltar sozinho", together);
    // Desligado enquanto cochilava: a próxima vez que alguém bate, isso aparece.
    phone.doze();
    until(&mut [&mut phone, &mut leo], "a última", |it| it[1].asleep && it[1].room.is_none());
    phone.desk = None;
    thread::sleep(Duration::from_millis(4000));
    leo.desk.as_ref().unwrap().rouse(phone.identity.key());
    until(&mut [&mut phone, &mut leo], "sumir", |it| !it[1].asleep);
}

/// Um recado qualquer acorda o celular por um instante, depois de mais de um minuto em silêncio. A porta dele não
/// pode achar que caiu, nem procurar os amigos: cada um abriria uma ligação, e ele não dormiria mais.
#[test]
fn a_nap_that_is_disturbed_goes_on() {
    let server = Server::start();
    let (mut phone, mut leo) = pair(&[&server]);
    phone.doze();
    until(&mut [&mut phone, &mut leo], "cochilar", |it| it[1].asleep && it[1].room.is_none());
    let links = (phone.links, leo.links);
    let nap = phone.nap.clone();
    let mut pass = |seconds| {
        let quiet = Instant::now();
        while quiet.elapsed() < Duration::from_secs(seconds) {
            phone.follow();
            leo.follow();
            thread::sleep(Duration::from_millis(20));
        }
        assert_eq!((phone.links, leo.links), links, "o celular procurou os amigos");
    };
    pass(62);
    nap.set(false);
    pass(6);
    nap.set(true);
    pass(3);
}

/// O Android faz o celular dormir antes de ele se despedir. Com a porta dele ainda aberta, continua aqui.
#[test]
fn a_phone_that_goes_silent_is_only_asleep() {
    let server = Server::start();
    let (mut phone, mut leo) = pair(&[&server]);
    let (key, link, room) = phone.room.take().unwrap();
    room.crash();
    phone.desk.as_ref().unwrap().ended(key, link, true, false);
    phone.nap.set(true);
    phone.desk.as_ref().unwrap().doze(true);
    leo.trusts = true;
    // Por um tempo, a ligação ainda espera que ele volte.
    let start = Instant::now();
    while leo.room.is_some() {
        phone.follow();
        leo.follow();
        assert!(start.elapsed() < Duration::from_secs(120), "a ligação não acabou");
        thread::sleep(Duration::from_millis(20));
    }
    println!("esperou {:?}", start.elapsed());
    assert_eq!(leo.ends, [End::Lost]);
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_secs(12) {
        phone.follow();
        leo.follow();
        assert!(leo.asleep && phone.room.is_none() && leo.room.is_none());
        thread::sleep(Duration::from_millis(20));
    }
    // Sem a porta, ele se foi mesmo.
    phone.desk = None;
    thread::sleep(Duration::from_millis(4000));
    leo.desk.as_ref().unwrap().rouse(phone.identity.key());
    until(&mut [&mut phone, &mut leo], "ir embora", |it| !it[1].asleep);
}

/// Com o computador aberto, é ele que atende enquanto o celular cochila. O que ninguém lê lá acorda o celular, que
/// recebe tudo o que perdeu.
#[test]
fn a_napping_phone_hears_what_nobody_read_on_the_computer() {
    let server = Server::start();
    let (mut desk, mut phone, mut leo) = two_of_ana(&server);
    phone.doze();
    until(&mut [&mut phone, &mut leo, &mut desk], "cochilar", |it| it[0].room.is_none());
    leo.say("lido na mesa");
    until(&mut [&mut phone, &mut leo, &mut desk], "na mesa", |it| it[2].said.len() == 1);
    desk.desk.as_ref().unwrap().read(leo.identity.key());
    let quiet = Instant::now();
    while quiet.elapsed() < Duration::from_secs(11) {
        [&mut phone, &mut leo, &mut desk].into_iter().for_each(Friend::follow);
        thread::sleep(Duration::from_millis(20));
    }
    assert!(phone.room.is_none() && phone.said.is_empty(), "acordou por algo já lido");
    leo.say("ninguém leu");
    until(&mut [&mut phone, &mut leo, &mut desk], "acordar o celular", |it| {
        it[0].said == ["lido na mesa", "ninguém leu"]
    });
    assert_eq!(leo.links, 1, "para Leo, nada mudou");
    // O computador fecha, e o celular volta a atender.
    phone.doze();
    until(&mut [&mut phone, &mut leo, &mut desk], "de novo", |it| it[0].room.is_none());
    desk.quit(false);
    phone.wake();
    until(&mut [&mut phone, &mut leo], "assumir", together);
}

/// A mensagem sai enquanto o celular se despede para cochilar: quem atende ainda não sabia que ele ia.
#[test]
fn a_message_that_crosses_the_farewell_still_reaches_the_phone() {
    let server = Server::start();
    let (mut desk, mut phone, mut leo) = two_of_ana(&server);
    let mut all: Vec<String> = Vec::new();
    for turn in 0..8 {
        let text = format!("cruzada {turn}");
        leo.say(&text);
        all.push(text);
        // Cada vez um pouco mais tarde: a despedida passa antes, junto e depois da mensagem.
        thread::sleep(Duration::from_micros(400 * turn));
        phone.follow();
        phone.doze();
        until(&mut [&mut phone, &mut leo, &mut desk], "na mesa", |it| it[2].said == all);
        phone.wake();
        until(&mut [&mut phone, &mut leo, &mut desk], "no celular", |it| it[0].said == all);
    }
}

/// O celular atendia, e o computador abre: quem passa a atender é ele, e os amigos não dependem do celular.
#[test]
fn a_computer_takes_over_from_a_phone() {
    let server = Server::start();
    let (mut desk, mut phone, mut leo) = two_of_ana(&server);
    desk.quit(false);
    phone.quit(false);
    phone.is_phone = true;
    phone.open();
    until(&mut [&mut phone, &mut leo], "só o celular", together);
    let before = desk.links;
    desk.open();
    until(&mut [&mut phone, &mut leo, &mut desk], "os dois", |it| {
        together(it) && it[2].sees(it[1])
    });
    thread::sleep(Duration::from_secs(2));
    until(&mut [&mut phone, &mut leo, &mut desk], "assentar", |it| {
        together(it) && it[2].sees(it[1])
    });
    assert_eq!(desk.links - before, 1, "a lista do computador piscou");
    // O celular some de uma vez, sem se despedir: no computador, nada muda.
    phone.desk.as_ref().unwrap().freeze();
    leo.say("ainda aí?");
    desk.say("sim");
    until(&mut [&mut leo, &mut desk], "seguir sem ele", |it| {
        it[0].said.last().is_some_and(|it| it == "sim")
            && it[1].said.last().is_some_and(|it| it == "ainda aí?")
    });
    assert_eq!(desk.links - before, 1);
}

/// Um celular que atendia e dois computadores que chegam juntos: os dois querem o lugar dele. Em instantes, um só
/// atende, e os três se ouvem.
#[test]
fn three_devices_settle_on_one() {
    let server = Server::start();
    let seed = Identity::new_seed().unwrap();
    let account = Pair::from_seed(seed).unwrap();
    let [keeper, one, two, phone] = [(); 4].map(|()| Pair::random().unwrap());
    let all = vec![one.public(), two.public(), phone.public()];
    let roster = Roster::new(&account, &keeper, 1, all);
    for turn in 0..4 {
        let devices = [&phone, &one, &two].map(|device| {
            let mut ana = Friend::new("Ana", &[&server]);
            ana.quit(false);
            ana.identity = Arc::new(Identity::from_seed(&seed).unwrap());
            let device = Pair::from_seed(device.seed()).unwrap();
            ana.linked = Some(Arc::new(Linked { device, roster: roster.clone(), change: None }));
            ana
        });
        let [mut phone, mut one, mut two] = devices;
        phone.is_phone = true;
        phone.open();
        thread::sleep(Duration::from_millis(300 * turn));
        one.open();
        two.open();
        for (at, room) in ["Jogo", "Filme", "Aula"].into_iter().enumerate() {
            let (start, mut told) = (Instant::now(), None);
            loop {
                [&mut phone, &mut one, &mut two].into_iter().for_each(Friend::follow);
                // No primeiro segundo ainda se acertam, e quem falava antes o repete ao se ligar.
                if told.is_none_or(|at: Instant| at.elapsed() > Duration::from_secs(3)) {
                    told = Some(Instant::now());
                    let speaker = [&phone, &one, &two][at].desk.as_ref().unwrap();
                    speaker.speak(Some(room.to_owned()));
                }
                let heard = [&phone, &one, &two].map(|it| it.speaks.clone());
                let others = heard.iter().enumerate().filter(|(it, _)| *it != at);
                if others.clone().all(|(_, it)| it.as_deref() == Some(room)) {
                    break;
                }
                let waited = start.elapsed();
                assert!(waited < Duration::from_secs(20), "volta {turn}, {room}: {heard:?}");
                thread::sleep(Duration::from_millis(10));
            }
        }
    }
}

/// O computador é suspenso com a porta aberta. O celular não espera por ele, e os dois se acertam quando ele volta.
#[test]
fn a_suspended_computer_does_not_hold_the_friends() {
    let server = Server::start();
    let (desk, mut phone, mut leo) = two_of_ana(&server);
    desk.desk.as_ref().unwrap().freeze();
    desk.room.as_ref().unwrap().2.crash();
    leo.room.as_ref().unwrap().2.crash();
    let start = Instant::now();
    let links = phone.links;
    until(&mut [&mut phone, &mut leo], "assumir", |it| it[0].links > links && together(it));
    println!("assumiu em {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(45), "{:?}", start.elapsed());
    phone.say("do celular");
    until(&mut [&mut phone, &mut leo], "falar", |it| {
        it[1].said.last().is_some_and(|it| it == "do celular")
    });
}

/// Arquivos com um amigo, nos dois dispositivos: o que ele manda, o que mando de um e o que mando do outro.
#[test]
fn files_reach_both_devices() {
    let folder = std::env::temp_dir().join(format!("neko-dois-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let make = |name: &str, len: usize| {
        let data: Vec<u8> = (0..len).map(|at| (at * 7 % 251) as u8).collect();
        let path = folder.join(name);
        std::fs::write(&path, &data).unwrap();
        (path, data)
    };
    let server = Server::start();
    let (mut desk, mut phone, mut leo) = two_of_ana(&server);
    let room = |of: &Friend| -> FileRoom { FileRoom(of.room.as_ref().unwrap().2.snapshot()) };
    let save = |of: &Friend, id: FileId, name: &str| {
        let place = folder.join(name);
        of.room.as_ref().unwrap().2.take_file(id, place.clone(), false);
        place
    };

    // Leo manda. O celular o vê e o guarda, sem ninguém tocar na mesa.
    let (path, data) = make("de leo.png", 700_000);
    leo.room.as_ref().unwrap().2.offer_file(None, path, 700_000, 0);
    until(&mut [&mut phone, &mut leo, &mut desk], "aparecer nos dois", |it| {
        it[0].files.len() == 1 && it[2].files.len() == 1
    });
    let (id, name, size, mine) = phone.files[0].clone();
    assert_eq!((name.as_str(), size, mine), ("de leo.png", 700_000, false));
    let place = save(&phone, id, "no celular.png");
    until(&mut [&mut phone, &mut leo, &mut desk], "chegar ao celular", |it| room(it[0]).has(id));
    assert!(std::fs::read(place).unwrap() == data);
    // E a mesa ainda pode guardar o dela depois: já está lá.
    let theirs = desk.files[0].0;
    assert!(room(&desk).has(theirs));

    // O celular manda. Leo recebe com o nome certo, e a mesa vê que fui eu.
    let (path, data) = make("do celular.jpg", 900_000);
    let phones = &phone.room.as_ref().unwrap().2;
    let number = phones.say(None, "olha".into());
    let sent = phones.offer_file(None, path, 900_000, number);
    until(&mut [&mut phone, &mut leo, &mut desk], "Leo ver", |it| it[1].files.len() == 1);
    let (id, name, ..) = leo.files[0].clone();
    assert_eq!(
        (name.as_str(), leo.said.last().map(String::as_str)),
        ("do celular.jpg", Some("olha"))
    );
    let place = save(&leo, id, "com leo.jpg");
    until(&mut [&mut phone, &mut leo, &mut desk], "Leo ter, e o celular saber", |it| {
        room(it[1]).has(id) && room(it[0]).state(sent) == Some(TransferState::Kept)
    });
    assert!(std::fs::read(place).unwrap() == data);
    assert_eq!(desk.files[1].1, "do celular.jpg");
    assert!(desk.files[1].3 && phone.files.len() == 1, "o celular viu o próprio como de outro");

    // A mesa manda, e o celular pode abrir.
    let (path, data) = make("da mesa.txt", 1234);
    desk.room.as_ref().unwrap().2.offer_file(None, path, 1234, 0);
    until(&mut [&mut phone, &mut leo, &mut desk], "o celular ver", |it| it[0].files.len() == 2);
    let (id, _, _, mine) = phone.files[1].clone();
    assert!(mine);
    let place = save(&phone, id, "da mesa, no celular.txt");
    until(&mut [&mut phone, &mut leo, &mut desk], "vir da mesa", |it| room(it[0]).has(id));
    assert!(std::fs::read(place).unwrap() == data);
    std::fs::remove_dir_all(folder).unwrap();
}

struct FileRoom(nekoyobu_network::Snapshot);

impl FileRoom {
    fn state(&self, id: FileId) -> Option<TransferState> {
        self.0.transfers.iter().find(|it| it.id == id).map(|it| it.state.clone())
    }

    fn has(&self, id: FileId) -> bool {
        self.state(id) == Some(TransferState::Kept)
    }
}

/// Retomar a conta antes de saber que a conversa antiga acabou: o amigo é procurado assim que ela cai.
#[test]
fn taking_back_the_account_right_away_finds_the_friends() {
    let server = Server::start();
    let (mut main, mut leo) = pair(&[&server]);
    let mut other = Friend::new("Ana", &[&server]);
    other.quit(false);
    other.identity = main.identity.clone();
    other.book.clone_from(&main.book);
    other.open();
    until(&mut [&mut other, &mut leo], "no outro", together);
    // O fim da conversa já chegou, mas este computador ainda não o leu.
    main.desk.as_ref().unwrap().claim();
    let limit = Instant::now() + Duration::from_secs(20);
    while !other.elsewhere {
        assert!(Instant::now() < limit, "o outro não soube");
        other.follow();
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    thread::sleep(Duration::from_secs(1));
    until(&mut [&mut main, &mut leo, &mut other], "de volta", together);
}

/// O pedido espera por quem está fora, chega uma vez só, e a resposta também.
#[test]
fn a_request_waits_for_whoever_is_away() {
    let (first, second) = (Server::start(), Server::start());
    let (mut ana, mut leo) =
        (Friend::new("Ana", &[&first, &second]), Friend::new("Leo", &[&first, &second]));
    leo.quit(false);
    thread::sleep(Duration::from_millis(500));
    ana.ask(&leo);
    until(&mut [&mut ana], "à espera", |it| it[0].delivered.len() == 1);
    // Insistir, abrindo de novo, não faz chegar dois.
    ana.quit(false);
    ana.open();
    until(&mut [&mut ana], "de novo", |it| it[0].delivered.len() == 2);
    ana.quit(false);
    // Os dois nunca estiveram abertos juntos.
    leo.open();
    until(&mut [&mut leo], "chegou", |it| !it[0].wants.is_empty());
    for _ in 0..100 {
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(leo.wants.len(), 1);
    let contact = leo.wants.remove(0);
    assert_eq!((contact.key, contact.name.as_str()), (ana.identity.key(), "Ana"));
    // Já entregue, não volta a cada vez que ele abre.
    leo.quit(false);
    leo.open();
    for _ in 0..150 {
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(leo.wants.is_empty());
    leo.befriend(&contact);
    ana.open();
    until(&mut [&mut ana, &mut leo], "ligados", together);
}

/// A lista que o programa mandou antes de saber do aceite chega depois dele. Quem aceitou continua amigo.
#[test]
fn a_late_list_does_not_undo_a_new_friend() {
    let server = Server::start();
    let [mut ana, mut leo] = ["Ana", "Leo"].map(|name| Friend::new(name, &[&server]));
    leo.ask(&ana);
    until(&mut [&mut ana, &mut leo], "pedido", |all| !all[0].wants.is_empty());
    let contact = ana.wants.remove(0);
    ana.befriend(&contact);
    let limit = Instant::now() + Duration::from_secs(60);
    let contact = loop {
        assert!(Instant::now() < limit, "ninguém aceitou");
        ana.follow();
        if let Some(FriendEvent::Accepted(contact)) = leo.desk.as_ref().unwrap().poll() {
            break contact;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    // Duas vezes, com a ligação já a caminho.
    for _ in 0..2 {
        leo.desk.as_ref().unwrap().set_book(leo.book.clone());
        std::thread::sleep(Duration::from_millis(60));
    }
    leo.befriend(&contact);
    until(&mut [&mut ana, &mut leo], "ligar", together);
}

#[test]
fn a_request_given_up_never_arrives() {
    let server = Server::start();
    let (mut ana, mut leo) = (Friend::new("Ana", &[&server]), Friend::new("Leo", &[&server]));
    leo.quit(false);
    thread::sleep(Duration::from_millis(500));
    ana.ask(&leo);
    until(&mut [&mut ana], "à espera", |it| it[0].delivered.len() == 1);
    ana.book.asked.clear();
    ana.desk.as_ref().unwrap().set_book(ana.book.clone());
    thread::sleep(Duration::from_secs(1));
    leo.open();
    for _ in 0..200 {
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(leo.wants.is_empty());
}

#[test]
fn a_friend_is_called_to_a_room() {
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    let invite = Invite { server: Some("x".into()), ..Invite::new(Vec::new()).unwrap() };
    ana.room.as_ref().unwrap().2.call(&invite, "Toca");
    until(&mut [&mut ana, &mut leo], "chamado", |it| {
        it[1].called.as_ref().is_some_and(|(got, room)| *got == invite && room == "Toca")
            && it[0].ringing
    });
}

#[test]
fn a_short_cut_does_not_end_the_talk() {
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    let links = (ana.links, leo.links);
    let gone = |it: &[&mut Friend]| !it[0].sees(it[1]) && !it[1].sees(it[0]);
    leo.room.as_ref().unwrap().2.unplug(true);
    until(&mut [&mut ana, &mut leo], "sem rede", gone);
    ana.say("chegou?");
    leo.room.as_ref().unwrap().2.unplug(false);
    until(&mut [&mut ana, &mut leo], "rede de volta", together);
    until(&mut [&mut ana, &mut leo], "guardada", |it| it[1].said == ["chegou?"]);
    assert_eq!((ana.links, leo.links), links, "trocou de conversa");
}

/// O de reserva só trabalha quando o principal cai, e para quando ele volta a responder.
#[test]
fn the_spare_meeting_point_only_works_when_the_main_one_is_down() {
    let (main, spare) = (Server::start(), Server::start());
    let (address, other) = (main.address.clone(), spare.address.clone());
    let (mut ana, mut leo) = pair(&[&main, &spare]);
    let is_at = |server: &str, who: &Friend| {
        nekoyobu_network::is_open(&[server.to_owned()], &who.code()) == Some(true)
    };
    assert!(is_at(&address, &ana) && !is_at(&other, &ana) && !is_at(&other, &leo));
    // Cai com os dois ligados: a conversa continua, e a porta aparece na reserva.
    drop(main);
    until(&mut [&mut ana, &mut leo], "a reserva", |it| {
        is_at(&other, it[0]) && is_at(&other, it[1])
    });
    assert!(together(&[&mut ana, &mut leo]));
    // Quem abre agora também se acha por ela.
    leo.quit(false);
    thread::sleep(Duration::from_millis(500));
    leo.open();
    until(&mut [&mut ana, &mut leo], "juntos pela reserva", together);
    // O principal volta. Quem abre logo depois acha quem ainda estava na reserva.
    let main = Server::at(&address);
    leo.quit(false);
    thread::sleep(Duration::from_millis(500));
    leo.open();
    until(&mut [&mut ana, &mut leo], "juntos de novo", together);
    until(&mut [&mut ana, &mut leo], "de volta ao principal", |it| {
        is_at(&address, it[0]) && is_at(&address, it[1])
    });
    assert!(!is_at(&other, &leo), "quem abriu com ele no ar nem usa a reserva");
    drop(main);
}

#[test]
fn whoever_opens_later_finds_the_other() {
    let (first, second) = (Server::start(), Server::start());
    let (mut ana, mut leo) = pair(&[&first, &second]);
    // Os dois fecham. Quem abre primeiro espera, seja quem for.
    for ana_first in [true, false] {
        ana.quit(false);
        leo.quit(false);
        let (early, late) = if ana_first { (&mut ana, &mut leo) } else { (&mut leo, &mut ana) };
        early.open();
        thread::sleep(Duration::from_millis(700));
        early.follow();
        late.open();
        until(&mut [early, late], "acharam-se", together);
    }
    // Os dois ao mesmo tempo também, sem ficar trocando de conversa.
    ana.quit(false);
    leo.quit(false);
    (ana.links, leo.links) = (0, 0);
    ana.open();
    leo.open();
    until(&mut [&mut ana, &mut leo], "juntos", together);
    for _ in 0..100 {
        ana.follow();
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(together(&[&mut ana, &mut leo]) && ana.links <= 2 && leo.links <= 2);
}

#[test]
fn strangers_and_blocked_people_get_nothing() {
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    let mut eve = Friend::new("Ana", &[&server]);
    // Eva se diz amiga de Leo sem ele saber. Ninguém atende.
    let leo_mailbox = ana.book.friends[0].1;
    eve.befriend(&Contact { key: leo.identity.key(), mailbox: leo_mailbox, name: "Leo".into() });
    // Bloqueada, nem o pedido dela aparece.
    leo.book.blocked.push(eve.identity.key());
    leo.desk.as_ref().unwrap().set_book(leo.book.clone());
    let mut fan = Friend::new("Fã", &[&server]);
    fan.ask(&leo);
    until(&mut [&mut leo, &mut fan], "pedido de fã", |it| it[0].wants.len() == 1);
    eve.book.friends.clear();
    eve.ask(&leo);
    until(&mut [&mut eve, &mut leo], "a resposta é a mesma", |it| it[0].delivered.len() == 1);
    leo.follow();
    assert!(leo.wants.len() == 1 && leo.wants[0].name == "Fã");
    assert!(!eve.sees(&leo) && ana.sees(&leo) && leo.sees(&ana));
    // Leo tira Ana da lista: a conversa acaba, e ela não consegue outra.
    leo.book.friends.clear();
    leo.desk.as_ref().unwrap().set_book(leo.book.clone());
    leo.room = None;
    until(&mut [&mut ana, &mut leo], "acabou", |it| it[0].ends == [End::Closed]);
    ana.quit(false);
    ana.open();
    for _ in 0..150 {
        ana.follow();
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(ana.room.is_none() && leo.room.is_none());
}

/// Banido do programa, um amigo perde a ligação, e ela não volta enquanto durar. Perdoado, volta sozinha.
#[test]
fn a_banned_friend_is_cut_off_until_forgiven() {
    use nekoyobu_network::{BanReason, CrewKey, Medals, Mint};
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    let mint = Mint::random().unwrap();
    let (crew, key) = CrewKey::form(&mint, &ana.identity, &[], 10).unwrap();
    let mut medals = Medals::trusting(&mint);
    assert!(medals.form(crew, &key.pair().crew, &mint));
    assert!(medals.judge(key.pair(), &leo.code(), Some((None, BanReason::Scam)), 20));
    let desk = |it: &Friend, medals: &Medals| it.desk.as_ref().unwrap().set_medals(medals);
    desk(&ana, &medals);
    ana.room = None;
    until(&mut [&mut ana, &mut leo], "cair", |it| it[1].room.is_none());
    for _ in 0..200 {
        ana.follow();
        leo.follow();
        thread::sleep(Duration::from_millis(10));
    }
    assert!(ana.room.is_none() && leo.room.is_none(), "a lista de Ana continua com ele");
    assert!(ana.book.friends.len() == 1);
    assert!(medals.judge(key.pair(), &leo.code(), None, 30));
    desk(&ana, &medals);
    until(&mut [&mut ana, &mut leo], "voltar", |it| it[0].room.is_some() && it[1].room.is_some());
}

/// Dois amigos no mesmo servidor de grupo se acham por ele, mesmo sem nenhum ponto de encontro.
#[test]
fn friends_on_the_same_server_meet_without_a_meeting_point() {
    let server = Server::start();
    let (mut ana, mut leo) = pair(&[&server]);
    ana.quit(false);
    leo.quit(false);
    for friend in [&mut ana, &mut leo] {
        friend.servers.clear();
        friend.open();
    }
    let keys = [ana.identity.key(), leo.identity.key()];
    let mut carried = 0;
    // O servidor leva de um ao outro, e não abre nada.
    let mut carry = |ana: &mut Friend, leo: &mut Friend| {
        for (to, data) in std::mem::take(&mut ana.mail) {
            assert_eq!(to, leo.identity.key());
            carried += 1;
            leo.desk.as_ref().unwrap().carried(ana.identity.key(), data);
        }
    };
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        ana.follow();
        leo.follow();
        assert!(ana.mail.is_empty() && leo.mail.is_empty(), "ninguém disse que o outro está lá");
        thread::sleep(Duration::from_millis(20));
    }
    ana.desk.as_ref().unwrap().set_reach([keys[1]].into(), false);
    leo.desk.as_ref().unwrap().set_reach([keys[0]].into(), false);
    let limit = Instant::now() + Duration::from_secs(30);
    while !(ana.sees(&leo) && leo.sees(&ana)) {
        assert!(Instant::now() < limit, "não se acharam");
        ana.follow();
        leo.follow();
        carry(&mut ana, &mut leo);
        carry(&mut leo, &mut ana);
        thread::sleep(Duration::from_millis(10));
    }
    assert!(carried > 0);
    ana.say("oi");
    until(&mut [&mut ana, &mut leo], "a mensagem", |all| all[1].said == ["oi"]);
}
