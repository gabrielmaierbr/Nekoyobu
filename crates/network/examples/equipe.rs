//! Mostra onde, nos pontos de encontro, fica o aviso de quem é da equipe: só o lugar, que é público.
//! `cargo run -p nekoyobu-network --example equipe -- <chave das insígnias>`

fn main() {
    let path = std::env::args().nth(1).expect("o arquivo da chave");
    let file = std::fs::read(path).expect("a chave");
    let mint = nekoyobu_network::Mint::read(&file).expect("não é uma chave");
    println!("{}", nekoyobu_network::head_of(&mint).expect("lugar"));
}
