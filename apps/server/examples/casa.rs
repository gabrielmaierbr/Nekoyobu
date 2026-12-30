//! Um servidor só deste computador, para as provas do celular simulado: `casa <porta> <segundos>`.

use std::net::Ipv4Addr;
use std::time::Duration;

use nekoyobu_hub::Setup;
use nekoyobu_server::Server;

fn main() {
    let mut words = std::env::args().skip(1);
    let port = words.next().and_then(|it| it.parse().ok()).expect("a porta");
    let seconds = words.next().and_then(|it| it.parse().ok()).unwrap_or(60);
    let folder = std::env::temp_dir().join(format!("nekoyobu-casa-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a pasta de testes");
    let setup = Setup::new("Toca", None).expect("a configuração");
    let setup = Setup { port, approval: false, ..setup };
    let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).expect("o servidor");
    println!("aberto em {}", server.address);
    std::thread::sleep(Duration::from_secs(seconds));
    drop(server);
    let _ = std::fs::remove_dir_all(folder);
}
