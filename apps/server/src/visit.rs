//! Uma ligação, do aperto de mão até ela cair.

use std::collections::HashMap;
use std::io::Read;
use std::net::{IpAddr, TcpListener, UdpSocket};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{TryRecvError, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

use nekoyobu_hub::{
    Ask, Bell, Doing, Hello, Line, Packet, Purpose, Refusal, Result, Tell, Trouble, VERSION,
    accept, sha256,
};
use nekoyobu_protocol::{Mood, clean_phrase};
use rustls::ServerConfig;

use crate::files::is_hash;
use crate::hub::{Hub, Seat, lock, now};
use crate::store::Standing;

/// Intervalo entre as olhadas em quem chega. Parado, o servidor quase não usa processador.
const TURN: Duration = Duration::from_millis(100);
const IDLE: Duration = Duration::from_secs(10);
const GREETING: Duration = Duration::from_secs(10);
/// O programa dá sinal a cada vinte segundos.
const SILENCE: Duration = Duration::from_secs(60);
/// O mesmo, de um celular que cochila: ele dá sinal a cada poucos minutos.
const NAPS: Duration = Duration::from_secs(20 * 60);
const MOST_HUSHED: usize = 1000;
/// Ligações de um mesmo endereço. Ao todo, quantas quem hospeda quiser.
const MOST_EACH: usize = 20;
/// Avisos à espera de quem está com a rede lenta.
const QUEUE: usize = 500;
/// Pedidos: uma rajada, e depois tantos por segundo.
const BURST: f64 = 40.0;
const EACH_SECOND: f64 = 8.0;
const PIECE: usize = 256 * 1024;

/// Quantas ligações há de cada endereço.
fn crowd() -> &'static Mutex<HashMap<IpAddr, usize>> {
    static CROWD: OnceLock<Mutex<HashMap<IpAddr, usize>>> = OnceLock::new();
    CROWD.get_or_init(Mutex::default)
}

struct Place(IpAddr);

impl Place {
    fn take(ip: IpAddr, most: usize) -> Option<Self> {
        let mut crowd = lock(crowd());
        let total: usize = crowd.values().sum();
        let mine = crowd.entry(ip).or_default();
        // Do próprio computador vêm todos os que chegam pelo túnel, e ele tem os limites dele.
        if total >= most || (*mine >= MOST_EACH && !ip.is_loopback()) {
            return None;
        }
        *mine += 1;
        Some(Self(ip))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut crowd = lock(crowd());
        if let Some(mine) = crowd.get_mut(&self.0) {
            *mine -= 1;
            if *mine == 0 {
                crowd.remove(&self.0);
            }
        }
    }
}

pub fn receive(listener: &TcpListener, hub: &Arc<Hub>, config: &Arc<ServerConfig>) {
    while !hub.closing() {
        let Ok((socket, from)) = listener.accept() else {
            thread::sleep(TURN);
            continue;
        };
        // Sem lugar, desliga sem gastar nada com quem chegou.
        let Some(place) = Place::take(from.ip(), hub.most_people()) else { continue };
        let (hub, config) = (hub.clone(), config.clone());
        thread::spawn(move || {
            let _place = place;
            // Uma ligação que falha não interessa a mais ninguém.
            if let Ok(mut line) = accept(socket, &config) {
                let _ = visit(&mut line, &hub, from.ip());
                line.close();
            }
        });
    }
}

/// Leva os pacotes de voz de quem não se liga direto. `at` é qual das portas esta thread atende.
pub fn relay(sockets: &[UdpSocket], at: usize, hub: &Hub) {
    let Some(switch) = &hub.switch else { return };
    let mut buffer = [0; 2048];
    while !hub.closing() {
        // Um erro é a pausa para ver se acabou, ou um aviso de que alguém não estava mais lá.
        let Ok((len, from)) = sockets[at].recv_from(&mut buffer) else { continue };
        let passed = lock(switch).pass((at, from), &buffer[..len], Instant::now());
        if let Some(((to, address), data)) = passed {
            let _ = sockets[to].send_to(&data, address);
        }
    }
}

fn visit(line: &mut Line, hub: &Hub, from: IpAddr) -> Result<()> {
    let Packet::Message(hello) = line.wait::<Hello>(GREETING)? else {
        return Err("não se apresentou".into());
    };
    if hello.version != VERSION {
        line.send(&Tell::Refused(Refusal::Version))?;
        return Ok(());
    }
    // Banida do programa inteiro: nem para conversar, nem para baixar.
    if hub.is_outlaw(line.other) {
        line.send(&Tell::Refused(Refusal::Banned))?;
        return Ok(());
    }
    // A conta tem uma lista de computadores, e este não está nela.
    if let Some(roster) = hub.recognizes(line.other, hello.badge.as_ref()) {
        let is_new = hello.level > 1;
        let out = if is_new { Tell::Unlinked(roster) } else { Tell::Refused(Refusal::No) };
        line.send(&out)?;
        return Ok(());
    }
    // A chave é da pessoa, mas o computador é novo: alguém pode tê-la copiado.
    if !hub.trusts(line.other, &hello.device) {
        let is_talk = matches!(hello.purpose, Purpose::Talk { .. });
        if !is_talk {
            line.send(&Tell::Sorry { why: Trouble::NotAllowed, ticket: None })?;
            return Ok(());
        }
        if hello.level == 0 {
            line.send(&Tell::Refused(Refusal::Version))?;
            return Ok(());
        }
        if !prove(line, hub, &hello.device)? {
            return Ok(());
        }
    }
    match hello.purpose {
        Purpose::Talk { ref code } => talk(line, hub, &hello, code.as_deref(), from),
        ref purpose => serve(line, hub, &hello, purpose.clone()),
    }
}

/// Uma ligação de arquivos, enquanto dura.
struct Guest<'a>(&'a Hub, u64);

impl<'a> Guest<'a> {
    fn new(hub: &'a Hub, bell: Bell) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        lock(&hub.guests).insert(id, bell);
        Self(hub, id)
    }
}

impl Drop for Guest<'_> {
    fn drop(&mut self) {
        lock(&self.0.guests).remove(&self.1);
    }
}

/// Um arquivo depois do outro na mesma ligação: abrir uma para cada custaria várias idas e voltas.
fn serve(line: &mut Line, hub: &Hub, hello: &Hello, mut purpose: Purpose) -> Result<()> {
    // O servidor que fecha acorda quem espera aqui: enquanto a ligação durar, os dados dele seguem abertos.
    let _guest = Guest::new(hub, line.bell());
    loop {
        match purpose {
            Purpose::Talk { .. } => return Ok(()),
            Purpose::Upload { sha256, size } => upload(line, hub, hello.level, &sha256, size)?,
            Purpose::Download { sha256, from } => download(line, hub, &sha256, from)?,
        }
        // Quem não quer mais nada desliga.
        let until = Instant::now() + SILENCE;
        let next = loop {
            if hub.closing() || Instant::now() > until {
                return Ok(());
            }
            match line.receive::<Ask>(IDLE)? {
                None => {}
                Some(Packet::Message(Ask::Next(next))) => break next,
                Some(_) => return Ok(()),
            }
        };
        // Entre um e outro, este computador pode ter sido tirado da conta.
        if !hub.trusts(line.other, &hello.device) {
            return Ok(());
        }
        purpose = next;
    }
}

/// Espera o código da segunda verificação. Devolve se veio o certo.
fn prove(line: &mut Line, hub: &Hub, device: &str) -> Result<bool> {
    line.send(&Tell::Guarded { server: hub.name() })?;
    let mut heard = Instant::now();
    while !hub.closing() {
        let Some(packet) = line.receive::<Ask>(IDLE)? else {
            if heard.elapsed() > SILENCE {
                return Err("sumiu".into());
            }
            continue;
        };
        heard = Instant::now();
        match packet {
            Packet::Message(Ask::Ping) => line.send(&Tell::Pong)?,
            Packet::Message(Ask::Code(code)) => match hub.open_guard(line.other, &code, device) {
                Ok(()) => return Ok(true),
                Err(why) => line.send(&Tell::Sorry { why, ticket: None })?,
            },
            _ => {}
        }
    }
    Ok(false)
}

fn talk(line: &mut Line, hub: &Hub, hello: &Hello, code: Option<&str>, from: IpAddr) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let me = line.other;
    if !hub.takes_over(me, hello) {
        return Ok(line.send(&Tell::Elsewhere)?);
    }
    let knows_new = hello.level > 3;
    let kept = hub.likeness(me).filter(|_| knows_new);
    // O perfil mudou em outro computador: o nome, a frase e o status que este traz são os antigos.
    // Até ele se acertar, em um instante, não aparece: a pessoa pode ter escolhido ficar invisível.
    let is_behind = kept.as_ref().is_some_and(|kept| kept.at > hello.look);
    let name = if is_behind { "" } else { &hello.name };
    let standing = hub.greet_born(me, name, code, from, hello.born.as_ref());
    if knows_new && !matches!(standing, Ok(Standing::Banned) | Err(_)) {
        line.send(&Tell::Kept(kept.clone()))?;
    }
    match standing {
        Ok(Standing::Banned) => {
            // Até quando, e por quê.
            if let Some(sentence) = hub.sentence(me).filter(|_| hello.level > 8) {
                line.send(&Tell::Punished(sentence))?;
            }
            return Ok(line.send(&Tell::Refused(Refusal::Banned))?);
        }
        Ok(Standing::Waiting) => line.send(&Tell::Waiting { server: hub.name() })?,
        Ok(Standing::In(_)) => match hub.welcome(me, knows_new) {
            Ok(welcome) => line.send(&welcome)?,
            Err(why) => return Ok(line.send(&Tell::Sorry { why, ticket: None })?),
        },
        Err(_) => return Ok(line.send(&Tell::Refused(Refusal::No))?),
    }
    hub.learn(me, hello.badge.as_ref());
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let (out, waiting) = sync_channel(QUEUE);
    let (bell, knows_voice, moves) = (line.bell(), hello.voice, hello.moves);
    hub.sit(
        id,
        Seat {
            key: me,
            out,
            bell,
            knows_voice,
            moves,
            level: hello.level,
            session: hello.session.clone(),
            mood: if is_behind { Mood::Invisible } else { hello.mood },
            phrase: if is_behind { String::new() } else { clean_phrase(&hello.phrase) },
            device: Some(&hello.device)
                .filter(|it| !it.is_empty())
                .map(|it| sha256(it.as_bytes()))
                .unwrap_or_default(),
            badge: hello.badge.clone(),
            is_phone: hello.is_phone,
            voice: None,
            gave_way: false,
            doing: Doing::default(),
        },
    );
    // Pode ter mudado entre a apresentação e agora.
    let newer = hub.likeness(me).filter(|_| knows_new);
    if newer != kept {
        line.send(&Tell::Kept(newer))?;
    }
    let result = (|| {
        let (mut heard, mut left, mut counted) = (Instant::now(), BURST, Instant::now());
        // Os canais que não avisam um celular que cochila. `None`: acordado.
        let mut nap: Option<Vec<i64>> = None;
        while !hub.closing() {
            loop {
                match waiting.try_recv() {
                    Ok(tell) if nap.as_ref().is_some_and(|it| !tell.wakes(it)) => {}
                    Ok(tell) => line.send(&tell)?,
                    Err(TryRecvError::Empty) => break,
                    // Tiraram o lugar desta pessoa.
                    Err(TryRecvError::Disconnected) => return Ok(()),
                }
            }
            let Some(packet) = line.receive::<Ask>(IDLE)? else {
                if heard.elapsed() > if nap.is_some() { NAPS } else { SILENCE } {
                    return Err("sumiu".into());
                }
                continue;
            };
            heard = Instant::now();
            let Packet::Message(ask) = packet else { continue };
            if let Ask::Nap { hushed } = ask {
                nap = Some(hushed.into_iter().take(MOST_HUSHED).collect());
                continue;
            }
            left = (left + counted.elapsed().as_secs_f64() * EACH_SECOND).min(BURST) - 1.0;
            counted = Instant::now();
            let ticket = if let Ask::Say { ticket, .. } = ask { Some(ticket) } else { None };
            let mut replies = Vec::new();
            let answer = if left < 0.0 {
                Err(Trouble::TooFast)
            } else {
                hub.answer((id, me), ask, &mut |tell| replies.push(tell))
            };
            for tell in replies {
                line.send(&tell)?;
            }
            if let Err(why) = answer {
                // Um programa de antes não conhece os motivos novos, e desligaria.
                let why = match why {
                    Trouble::Slow(_) if hello.level == 0 => Trouble::TooFast,
                    Trouble::NeedsGuard | Trouble::WrongCode if hello.level == 0 => {
                        Trouble::NotAllowed
                    }
                    Trouble::Muted | Trouble::Unagreed | Trouble::Fresh if hello.level < 9 => {
                        Trouble::NotAllowed
                    }
                    Trouble::OwnFull if hello.level < 18 => Trouble::Full,
                    why => why,
                };
                line.send(&Tell::Sorry { why, ticket })?;
            }
        }
        Ok(())
    })();
    hub.stand(id);
    result
}

/// Enquanto existir, conta no espaço usado.
struct Booked<'a>(&'a Hub, u64);

impl<'a> Booked<'a> {
    fn new(hub: &'a Hub, size: u64) -> Option<Self> {
        let limits = hub.limits();
        let mut arriving = lock(&hub.arriving);
        let total = limits.used.checked_add(*arriving)?.checked_add(size)?;
        (total <= limits.total).then(|| {
            *arriving += size;
            Self(hub, size)
        })
    }
}

impl Drop for Booked<'_> {
    fn drop(&mut self) {
        *lock(&self.0.arriving) -= self.1;
    }
}

fn upload(line: &mut Line, hub: &Hub, level: u32, sha256: &str, size: u64) -> Result<()> {
    let sorry = |line: &mut Line, why| Ok(line.send(&Tell::Sorry { why, ticket: None })?);
    if hub.role(line.other).is_none() || !is_hash(sha256) || size == 0 {
        return sorry(line, Trouble::NotAllowed);
    }
    if size > hub.limits().file {
        return sorry(line, Trouble::TooBig);
    }
    let has = lock(&hub.store).has_file(sha256)?;
    if has == Some(size) {
        // Já está aqui. Renova a espera por quem vai citá-lo.
        lock(&hub.store).add_file(sha256, size, now())?;
        line.send(&Tell::Ready { from: size, more: true })?;
        return Ok(());
    }
    if !hub.has_room(line.other, size) {
        return sorry(line, if level < 18 { Trouble::Full } else { Trouble::OwnFull });
    }
    let Some(_booked) = Booked::new(hub, size) else { return sorry(line, Trouble::Full) };
    let mut arriving = hub.files.receive(sha256, &line.other.to_string()[..16], size)?;
    // No tamanho certo, ainda falta conferir: pede pelo menos o fim de novo.
    line.send(&Tell::Ready { from: arriving.at, more: true })?;
    while arriving.at < size {
        let Packet::Data(data) = line.wait::<Ask>(SILENCE)? else {
            return Err("esperava um pedaço".into());
        };
        if arriving.at + data.len() as u64 > size {
            return Err("veio mais do que o combinado".into());
        }
        arriving.write(&data)?;
    }
    if !hub.files.keep(arriving, sha256)? {
        return sorry(line, Trouble::Broken);
    }
    let store = lock(&hub.store);
    store.add_file(sha256, size, now())?;
    store.bring(sha256, line.other)?;
    drop(store);
    line.send(&Tell::Done)?;
    Ok(())
}

fn download(line: &mut Line, hub: &Hub, sha256: &str, from: u64) -> Result<()> {
    let sorry = |line: &mut Line, why| Ok(line.send(&Tell::Sorry { why, ticket: None })?);
    if hub.role(line.other).is_none() || !is_hash(sha256) {
        return sorry(line, Trouble::NotAllowed);
    }
    if !hub.can_read(line.other, sha256) {
        return sorry(line, Trouble::Gone);
    }
    let size = lock(&hub.store).has_file(sha256)?;
    let Some(size) = size.filter(|size| from < *size) else { return sorry(line, Trouble::Gone) };
    let mut file = hub.files.read(sha256, from)?;
    line.send(&Tell::Ready { from, more: true })?;
    let (mut at, mut piece) = (from, vec![0; PIECE]);
    while at < size {
        let len = file.read(&mut piece)?;
        if len == 0 {
            return Err("o arquivo encolheu".into());
        }
        line.send_data(&piece[..len])?;
        at += len as u64;
    }
    Ok(())
}
