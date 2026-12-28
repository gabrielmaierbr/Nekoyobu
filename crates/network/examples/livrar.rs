//! Deixa livres números de uma insígnia que foram a contas de mentira. O programa do criador, aberto, recebe
//! a notícia na porta de amigos dele e a conta aos outros.
//!
//! `cargo run -p nekoyobu-network --example livrar -- <chave que assina> <ID do criador> <tipo> <números>`

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use nekoyobu_network::{Award, MEETING_POINTS, Medals, Mint, Tidings, send_medal};

/// Tantas por vez: a porta recusa um recado maior que quatro mil bytes.
const AT_ONCE: usize = 5;

fn main() {
    let words: Vec<_> = std::env::args().skip(1).collect();
    let [key, id, kind, numbers @ ..] = &words[..] else {
        eprintln!("uso: livrar <chave> <ID do criador> <tipo> <números>");
        return;
    };
    let mint = std::fs::read(key).ok().and_then(|file| Mint::read(&file)).expect("chave");
    let kind = kind.parse().expect("tipo");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).expect("relógio").as_secs();
    let servers = MEETING_POINTS.map(str::to_owned);
    let mut medals = Medals::default();
    let all: Vec<Tidings> = numbers
        .iter()
        .map(|number| Award { kind, number: number.parse().expect("número") })
        .map(|award| medals.free(&mint, award, now).expect("a chave não pode, ou é para sempre"))
        .collect();
    for some in all.chunks(AT_ONCE) {
        let sent = send_medal(&servers, id, &Tidings::joined(some.to_vec()));
        println!("{} números: {}", some.len(), if sent { "entregues" } else { "não chegaram" });
        std::thread::sleep(Duration::from_secs(3));
    }
}
