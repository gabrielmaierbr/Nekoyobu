//! A parte pública de quem recolhe os pedidos de insígnia, para `CLERK`, em `src/claim.rs`.
//!
//! `cargo run -p nekoyobu-network --example balconista -- <chave que assina as insígnias>`

fn main() {
    let file = std::env::args().nth(1).and_then(|path| std::fs::read(path).ok());
    let clerk =
        file.and_then(|file| nekoyobu_network::Clerk::new(&nekoyobu_network::Mint::read(&file)?));
    match clerk {
        Some(clerk) => println!("{}", clerk.public()),
        None => eprintln!("uso: balconista <chave que assina as insígnias>"),
    }
}
