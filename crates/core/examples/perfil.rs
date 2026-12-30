//! Deixa um perfil inventado à espera de um celular, como o computador faz ao mostrar o QR, e diz o código.
//! Com um endereço, o perfil já está naquele servidor. Só para as provas do GitHub. Ele some de lá quando o celular o lê.

use nekoyobu_core::devices::hex;
use nekoyobu_core::luggage::Luggage;
use nekoyobu_network::{MEETING_POINTS, Pair, Roster, Vault, new_code};
use nekoyobu_storage::{Computer, Links, SavedServer, Settings, Store};

fn main() {
    let folder = std::env::temp_dir().join(format!("nekoyobu-perfil-{}", std::process::id()));
    let store = Store::at(&folder);
    let [account, keeper, here, phone] = [(); 4].map(|()| Pair::random().expect("sorteio"));
    store.adopt(&hex(account.seed())).expect("a pasta de testes");
    let mut settings = Settings::default();
    settings.interface.nickname = "Ana".into();
    let servers = std::env::args().skip(1);
    let servers = servers.map(|address| SavedServer { address, ..SavedServer::default() });
    settings.servers = servers.collect();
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
    let luggage = Luggage::of(&store, &settings, Some(links), false, Vec::new()).expect("perfil");
    let code = new_code().expect("código");
    let vault = Vault::of(&code).expect("código");
    let sealed = vault.pack(luggage.light().expect("perfil"), 1).expect("cabe");
    let _ = std::fs::remove_dir_all(folder);
    assert!(vault.keep(&MEETING_POINTS.map(str::to_owned), &sealed), "ninguém ficou com ele");
    println!("{code}");
}
