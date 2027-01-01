//! Abre o ponto de encontro. Tudo o que ele precisa saber vem de variáveis: ver `docker/LEIA-ME.txt`.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use nekoyobu_encontro::{Server, Setup, Stamper};

const PORT: u16 = 8787;

fn setup() -> Result<Setup, String> {
    let var = |name: &str| std::env::var(name).ok().filter(|it| !it.is_empty());
    let address = match var("NEKO_ENDERECO") {
        Some(text) => {
            text.parse().map_err(|_| format!("NEKO_ENDERECO não é um endereço: {text}"))?
        }
        None => SocketAddr::from((Ipv4Addr::LOCALHOST, PORT)),
    };
    let stamper = match var("NEKO_CARIMBO") {
        Some(file) => {
            let text =
                std::fs::read_to_string(&file).map_err(|error| format!("{file}: {error}"))?;
            Some(Stamper::read(&text).ok_or_else(|| format!("{file} não é uma chave de carimbo"))?)
        }
        None => None,
    };
    let most = match var("NEKO_LIGACOES") {
        Some(text) => text.parse().map_err(|_| format!("NEKO_LIGACOES não é um número: {text}"))?,
        None => 60_000,
    };
    Ok(Setup { address, folder: var("NEKO_DATA").map(PathBuf::from), stamper, most })
}

/// Para o Docker saber se está tudo bem.
fn is_well(setup: &Setup) -> bool {
    let ask = || {
        let to = SocketAddr::from((Ipv4Addr::LOCALHOST, setup.address.port()));
        let mut stream = TcpStream::connect_timeout(&to, Duration::from_secs(3))?;
        stream.set_read_timeout(Some(Duration::from_secs(3)))?;
        stream.write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).map(|_| answer)
    };
    ask().is_ok_and(|answer| answer.starts_with("HTTP/1.1 200"))
}

fn run() -> Result<(), String> {
    let setup = setup()?;
    if std::env::args().nth(1).as_deref() == Some("saude") {
        return if is_well(&setup) { Ok(()) } else { Err("não respondeu".into()) };
    }
    let (has_folder, stamps) = (setup.folder.is_some(), setup.stamper.is_some());
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build();
    runtime.map_err(|error| error.to_string())?.block_on(async {
        let server = Server::open(setup).await.map_err(|error| error.to_string())?;
        println!("Atendendo em {}", server.address().map_err(|error| error.to_string())?);
        if !has_folder {
            println!("Sem NEKO_DATA: pedidos e cópias somem ao reiniciar.");
        }
        if !stamps {
            println!("Sem NEKO_CARIMBO: não carimba horários.");
        }
        server.run().await;
        Ok(())
    })
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
