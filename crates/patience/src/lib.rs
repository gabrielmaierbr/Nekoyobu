//! Ler de uma ligação sem esperar mais que o combinado.
//!
//! No Windows, o limite de leitura do próprio sistema (`set_read_timeout`) não serve para isto. Quando
//! ele estoura, de vez em quando a resposta é “operação em andamento” (997), e a ligação já não vale:
//! a Microsoft diz que o estado dela fica indefinido. Quem entrava em uma sala nesse instante recebia
//! que ela não foi alcançada.
#![allow(unsafe_code)] // A espera do Windows.

use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use tungstenite::{Error, Message, Result, WebSocket};

/// A próxima mensagem, ou `None` se nada chegou até `limit`. `tcp` diz por qual ligação ela passa.
pub fn read<S: Read + Write>(
    socket: &mut WebSocket<S>,
    tcp: impl Fn(&S) -> &TcpStream,
    limit: Duration,
) -> Result<Option<Message>> {
    #[cfg(windows)]
    {
        tcp(socket.get_ref()).set_nonblocking(true)?;
        // Primeiro o que já veio: pode estar na memória, e não na ligação.
        let mut message = now(socket);
        if matches!(message, Ok(None)) && has_news(tcp(socket.get_ref()), limit)? {
            message = now(socket);
        }
        // Mandar continua esperando a vez.
        tcp(socket.get_ref()).set_nonblocking(false)?;
        message
    }
    #[cfg(not(windows))]
    {
        tcp(socket.get_ref()).set_read_timeout(Some(limit))?;
        now(socket)
    }
}

fn now<S: Read + Write>(socket: &mut WebSocket<S>) -> Result<Option<Message>> {
    match socket.read() {
        Ok(message) => Ok(Some(message)),
        Err(Error::Io(error))
            if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) =>
        {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}

/// Espera chegar algo, ou a ligação cair, sem ler nada.
#[cfg(windows)]
fn has_news(stream: &TcpStream, limit: Duration) -> std::io::Result<bool> {
    use std::os::windows::io::AsRawSocket;

    use windows::Win32::Networking::WinSock::{POLLRDNORM, SOCKET, WSAPOLLFD, WSAPoll};

    let socket = SOCKET(usize::try_from(stream.as_raw_socket()).unwrap_or(usize::MAX));
    let mut asked = WSAPOLLFD { fd: socket, events: POLLRDNORM, ..WSAPOLLFD::default() };
    let limit = i32::try_from(limit.as_millis()).unwrap_or(i32::MAX);
    // SAFETY: uma ligação só, aberta enquanto `stream` existir, e a variável é local.
    match unsafe { WSAPoll(&raw mut asked, 1, limit) } {
        0 => Ok(false),
        found if found > 0 => Ok(true),
        _ => Err(std::io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::thread;
    use std::time::Instant;

    use tungstenite::protocol::Role;

    use super::*;

    fn pair() -> [WebSocket<TcpStream>; 2] {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let one = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (other, _) = listener.accept().unwrap();
        one.set_nodelay(true).unwrap();
        [(one, Role::Client), (other, Role::Server)]
            .map(|(stream, role)| WebSocket::from_raw_socket(stream, role, None))
    }

    #[test]
    fn nothing_waits_only_the_limit_and_something_comes_at_once() {
        let [mut one, mut other] = pair();
        let start = Instant::now();
        assert!(read(&mut other, |it| it, Duration::from_millis(60)).unwrap().is_none());
        let waited = start.elapsed();
        assert!(
            waited > Duration::from_millis(40) && waited < Duration::from_secs(1),
            "{waited:?}"
        );
        // Duas de uma vez: a segunda já está na memória.
        one.write(Message::text("a")).unwrap();
        one.send(Message::text("b")).unwrap();
        for text in ["a", "b"] {
            let start = Instant::now();
            let message = read(&mut other, |it| it, Duration::from_secs(5)).unwrap().unwrap();
            assert_eq!(message.into_text().unwrap().as_str(), text);
            assert!(start.elapsed() < Duration::from_secs(1));
        }
        drop(one);
        assert!(read(&mut other, |it| it, Duration::from_secs(5)).is_err(), "caiu e não viu");
    }

    /// Mensagens que chegam bem na hora em que a espera acaba: nenhuma se perde nem derruba nada.
    #[test]
    fn a_message_on_the_edge_of_the_limit_is_not_lost() {
        const EACH: usize = 400;
        let all: Vec<_> = (0..16)
            .map(|_| {
                thread::spawn(|| {
                    let [mut one, mut other] = pair();
                    let writer = thread::spawn(move || {
                        for number in 0..EACH {
                            thread::sleep(Duration::from_millis(5));
                            one.send(Message::text(number.to_string())).unwrap();
                        }
                        one
                    });
                    let mut next = 0;
                    while next < EACH {
                        if let Some(message) =
                            read(&mut other, |it| it, Duration::from_millis(5)).unwrap()
                        {
                            assert_eq!(message.into_text().unwrap().as_str(), next.to_string());
                            next += 1;
                        }
                    }
                    drop(writer.join().unwrap());
                })
            })
            .collect();
        all.into_iter().for_each(|thread| thread.join().unwrap());
    }
}
