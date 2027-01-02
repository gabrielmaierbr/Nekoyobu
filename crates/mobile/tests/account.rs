//! A conta que nasce no celular. Um teste só: a camada do PIN vale para o programa inteiro.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use nekoyobu_meeting_point::Server;
use nekoyobu_mobile::{App, Ask, PaperKind, Shown, Trouble};
use nekoyobu_network::{Found, Vault};
use nekoyobu_storage::{Store, pin};

fn until(app: &mut App, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
    let start = Instant::now();
    loop {
        let shown = app.answer(Ask::Look);
        if done(&shown) {
            return shown;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "não aconteceu: {what} {shown:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn place(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("neko-conta-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).unwrap();
    folder.join("Data")
}

fn open(folder: &Path) -> Ask {
    let folder = folder.to_str().unwrap().to_owned();
    Ask::Open { folder, plays: Vec::new(), key: String::new(), language: String::new() }
}

fn bring(code: &str, recovers: bool) -> Ask {
    Ask::Bring { code: code.to_owned(), recovers }
}

#[test]
fn an_account_is_born_on_the_phone_and_comes_back_to_it() {
    let server = Server::start();
    let servers = [server.address.clone()];
    let phone = || App::at(server.address.clone());
    let [first, second, third, fourth] = ["um", "dois", "tres", "quatro"].map(place);

    // Nasce já com o código de recuperação na tela, e só o próprio código o confirma.
    let mut ana = phone();
    assert!(ana.answer(open(&first)).me.is_none());
    let create = |name: &str| Ask::Create { name: name.into(), device: "Moto".into() };
    assert_eq!(ana.answer(create("  ")).trouble, Some(Trouble::NotSaved));
    let shown = ana.answer(create("Ana"));
    let (me, paper) = (shown.me.unwrap(), shown.paper.unwrap());
    assert!(me.name == "Ana" && me.is_main && me.needs_code && !me.has_pin);
    assert!(me.devices.len() == 1 && me.devices[0].name == "Moto" && me.devices[0].is_here);
    assert!(paper.kind == PaperKind::Recovery && paper.squares.is_none());
    // Outra por cima, nunca.
    assert_eq!(ana.answer(create("Bia")).me.unwrap().id, me.id);
    let protect = |code: &str| Ask::Protect { code: code.to_owned() };
    let wrong = ana.answer(protect("AAAA-AAAA-AAAA-AAAA"));
    assert!(wrong.trouble == Some(Trouble::WrongRecovery) && wrong.paper.is_some());
    let recovery = paper.code;
    let shown = ana.answer(protect(&recovery.to_lowercase()));
    assert!(shown.paper.is_none() && shown.trouble.is_none() && !shown.me.unwrap().needs_code);
    // A cópia vai sozinha para a internet.
    let kept = || matches!(Vault::of(&recovery).unwrap().find(&servers), Found::Here(_));
    until(&mut ana, "a cópia", |_| kept());

    // Outro celular entra na conta com o código que este mostra.
    let lend = |code: &str| Ask::Lend { name: "Tablet".into(), code: code.to_owned() };
    assert_eq!(ana.answer(lend("AAAA-AAAA-AAAA-AAAA")).trouble, Some(Trouble::WrongRecovery));
    // Com o ponto de encontro neste computador, o código às vezes já está na tela.
    let shown = ana.answer(lend(&recovery));
    assert!(shown.is_lending || shown.paper.is_some());
    let shown = until(&mut ana, "o código", |it| it.paper.is_some());
    let paper = shown.paper.unwrap();
    assert!(paper.kind == PaperKind::Link && shown.me.unwrap().devices.len() == 2);
    let mut tablet = phone();
    tablet.answer(open(&second));
    tablet.answer(bring(&paper.squares.unwrap(), false));
    let other = until(&mut tablet, "chegar", |it| !it.is_bringing).me.unwrap();
    assert!(other.id == me.id && !other.is_main && other.devices[1].is_here);
    ana.answer(Ask::Fold);
    // Quem não começou a lista não a muda.
    let key = other.devices[0].key.clone();
    let shown = tablet.answer(Ask::Unlink { key, code: recovery.clone() });
    assert_eq!(shown.me.unwrap().devices.len(), 2);
    // Sem ninguém ler, fechar o quadro apaga o perfil de lá.
    ana.answer(lend(&recovery));
    let paper = until(&mut ana, "outro código", |it| it.paper.is_some()).paper.unwrap();
    let there = || Vault::of(&paper.code).unwrap().find(&servers) != Found::Nothing;
    assert!(there());
    ana.answer(Ask::Fold);
    until(&mut ana, "apagar", |_| !there());
    for left in [2, 1] {
        let devices = ana.answer(Ask::Look).me.unwrap().devices;
        let unlink = |code: &str| Ask::Unlink {
            key: devices.last().unwrap().key.clone(),
            code: code.to_owned(),
        };
        assert_eq!(ana.answer(unlink("nada")).trouble, Some(Trouble::WrongRecovery));
        assert_eq!(ana.answer(unlink(&recovery)).me.unwrap().devices.len(), left);
    }

    // O arquivo só abre com o código dele, e traz a mesma conta.
    let file = first.with_extension("neko");
    let path = file.to_str().unwrap().to_owned();
    let paper = ana.answer(Ask::Export { path: path.clone() }).paper.unwrap();
    assert_eq!(paper.kind, PaperKind::File);
    let mut new = phone();
    new.answer(open(&third));
    let unpack = |code: &str| Ask::Unpack { path: path.clone(), code: code.to_owned() };
    let shown = new.answer(unpack(&recovery));
    assert!(shown.trouble == Some(Trouble::BadFile) && shown.me.is_none());
    assert_eq!(new.answer(unpack(&paper.code)).me.unwrap().id, me.id);
    drop(new);

    // Perdeu o celular: o código de recuperação basta, mas só para quem diz que é para recuperar.
    let mut new = phone();
    new.answer(open(&fourth));
    new.answer(bring(&recovery, false));
    let shown = until(&mut new, "recusar", |it| !it.is_bringing);
    assert!(shown.trouble == Some(Trouble::NotForLinking) && shown.me.is_none());
    new.answer(bring(&recovery, true));
    let shown = until(&mut new, "recuperar", |it| !it.is_bringing);
    assert!(shown.me.is_some_and(|it| it.id == me.id && it.is_main));
    assert!(kept(), "a cópia continua lá");
    drop((new, tablet));

    // O PIN fecha a conta ao sair da tela, e tudo o que está salvo ao fechar o app.
    ana.answer(Ask::Fold);
    let set = |old: &str, new: &str| Ask::Pin { old: old.into(), new: new.into() };
    assert_eq!(ana.answer(set("", "12")).trouble, Some(Trouble::PinSize));
    let shown = ana.answer(set("", "1234"));
    assert!(shown.me.unwrap().has_pin && !shown.is_locked);
    let away = |on| Ask::Away { on, listens: true };
    ana.answer(away(true));
    assert!(!ana.answer(away(false)).is_locked, "voltou logo");
    ana.is_hasty = true;
    ana.answer(away(true));
    let shown = ana.answer(away(false));
    assert!(shown.is_locked && shown.me.is_some(), "os avisos continuam");
    let unseal = |pin: &str| Ask::Unseal { pin: pin.into() };
    assert_eq!(ana.answer(unseal("9999")).trouble, Some(Trouble::WrongPin));
    assert!(ana.answer(Ask::Look).is_locked);
    assert!(!ana.answer(unseal("1234")).is_locked);
    drop(ana);
    pin::lock();
    assert!(Store::at(&first).secret().is_none());
    let mut ana = phone();
    let shown = ana.answer(open(&first));
    assert!(shown.is_locked && shown.me.is_none());
    assert!(ana.answer(create("Bia")).me.is_none(), "nada por cima da que está fechada");
    for _ in 0..4 {
        assert_eq!(ana.answer(unseal("0000")).trouble, Some(Trouble::WrongPin));
    }
    let shown = ana.answer(unseal("0000"));
    assert!(shown.trouble == Some(Trouble::PinWait) && shown.pin_wait.is_some_and(|it| it <= 30));
    assert_eq!(ana.answer(unseal("1234")).trouble, Some(Trouble::PinWait), "nem com o certo");
    // Quem o esqueceu tira a conta daqui.
    let shown = ana.answer(Ask::Forget);
    assert!(!shown.is_locked && shown.me.is_none() && shown.trouble.is_none() && !first.exists());
    // Outra nova, só no dia seguinte.
    let shown = ana.answer(create("Bia"));
    assert!(shown.me.is_none() && shown.trouble == Some(Trouble::OneADay));
    std::fs::write(first.parent().unwrap().join("born.txt"), "1000").unwrap();
    assert!(ana.answer(create("Bia")).me.unwrap().id != me.id);
    ana.answer(set("", "1234"));
    assert!(ana.answer(set("0000", "")).me.unwrap().has_pin);
    assert!(!ana.answer(set("1234", "")).me.unwrap().has_pin);
    assert!(!pin::is_set(&first));

    // Excluir a conta pede o código, espera, e dá para desistir. Passado o prazo, não sobra nada aqui nem lá.
    ana.answer(Ask::Code);
    let recovery = ana.answer(Ask::Look).paper.unwrap().code;
    ana.answer(protect(&recovery));
    let kept = || matches!(Vault::of(&recovery).unwrap().find(&servers), Found::Here(_));
    until(&mut ana, "a cópia da nova", |_| kept());
    let depart = |code: &str| Ask::Depart { code: code.to_owned(), erases: false };
    let shown = ana.answer(depart("AAAA-AAAA-AAAA-AAAA"));
    assert!(shown.trouble == Some(Trouble::WrongRecovery) && shown.me.unwrap().leaves_at.is_none());
    let due = ana.answer(depart(&recovery)).me.unwrap().leaves_at.unwrap();
    let now = nekoyobu_core::journal::seconds();
    assert!((due - now).abs_diff(45 * 24 * 60 * 60) < 60);
    assert!(ana.answer(Ask::Look).me.is_some());
    assert!(ana.answer(Ask::Stay).me.unwrap().leaves_at.is_none());
    drop(ana);
    let store = Store::at(&first);
    let links = store.links().unwrap();
    let keeper = nekoyobu_core::devices::unlock(&links, &recovery).unwrap();
    let pair = |hex: &str| nekoyobu_core::devices::pair(hex).unwrap();
    let account = pair(&store.secret().unwrap());
    let old = now - nekoyobu_network::FAREWELL_WAIT - 60;
    let asked = nekoyobu_network::Farewell::ask(&account, &pair(&keeper), old, true);
    let farewell = Some(serde_json::to_string(&asked).unwrap());
    store.save_links(Some(&nekoyobu_storage::Links { farewell, ..links })).unwrap();
    let mut ana = phone();
    ana.is_hasty = true;
    assert!(ana.answer(open(&first)).me.is_some());
    let shown = until(&mut ana, "sumir", |it| it.me.is_none());
    assert!(shown.trouble == Some(Trouble::Departed) && !first.exists() && !kept());
    drop(ana);
    let _ = std::fs::remove_file(file);
    for folder in [first, second, third, fourth] {
        let _ = std::fs::remove_dir_all(folder);
    }
}
