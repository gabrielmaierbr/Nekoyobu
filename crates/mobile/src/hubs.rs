//! Os servidores da conta no celular: a ligação com cada um, os canais, e a voz de um deles.

mod manage;
mod profile;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use nekoyobu_core::journal::now;
use nekoyobu_core::orders::{self, Act, Scene};
use nekoyobu_core::people::is_silenced;
use nekoyobu_core::same_servers::read_place;
use nekoyobu_core::{adult, marks, mention};
use nekoyobu_hub::{
    Address, Ask, Attached, Channel, Client, Doing, Edit, Event, Face, Invitation, Mode, Phase,
    Post, Power, Role, Said, Shout, Sign, Smalls, Sound, State, Stream, VoiceChannel, is_pin,
    sha256, upload, upload_bytes, version,
};
use nekoyobu_i18n::Language;
use nekoyobu_network::{
    About, Bypass, Friends, Invite, Keeping, Key as RoomKey, Lent, Mood, Network, PublicKey,
    RelayPass, Roster, Ticket, Tunnel, Way, clean_name, clean_phrase, clean_text, code, hex,
    read_code, unhex,
};
use nekoyobu_storage::SavedServer;
use serde::Serialize;

use crate::Trouble;
use crate::account::Account;
use crate::alerts::{About as Matter, Alert, is_hushed, is_quiet};
use crate::files::{File, Outgoing, Sending, is_picture};
use crate::pictures::{Pictures, Source};
use crate::sound::Now;

pub use manage::{Badge, Complaint, Deed, Desk, Human, Pass, Spot, Way as Path};

/// Ligar e desligar o microfone várias vezes seguidas não vira uma mensagem a cada vez.
const TELL_EVERY: Duration = Duration::from_millis(700);
/// Quanto o motivo de uma chamada ter caído pode demorar a chegar pelo servidor.
const LATE: Duration = Duration::from_secs(5);
/// Quanto o que se sabia continua à vista, sem a ligação ter voltado.
const DOUBT: Duration = Duration::from_secs(4);

/// Em que pé está a ligação com um servidor.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    #[default]
    Connecting,
    /// Falta a administração aceitar.
    Waiting,
    /// Falta o código da segunda verificação.
    Guarded,
    Open,
    Lost,
    /// O computador que hospeda está desligado.
    Absent,
    NoPath,
    Offline,
    Refused,
}

/// Alguém em um canal de voz.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Talker {
    pub name: String,
    pub face: Option<String>,
    pub muted: bool,
    pub deafened: bool,
    pub shares: bool,
    /// Sou eu, por este ou por outro dispositivo.
    pub is_me: bool,
    pub on_phone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Text,
    Voice,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Room {
    pub id: i64,
    pub kind: Kind,
    pub name: String,
    /// A imagem larga atrás do nome.
    pub banner: Option<String>,
    /// Na voz.
    pub people: Vec<Talker>,
    /// Quem toca música nele agora.
    pub player: Option<Player>,
    /// Mensagens por ler, neste canal ou na conversa de um de voz.
    pub unread: u32,
    /// A conversa de um canal de voz.
    pub talk: Option<i64>,
    /// Falta digitar o PIN.
    pub is_locked: bool,
    /// Falta dizer que pode ver o que é para maiores de 18.
    pub asks_age: bool,
    /// A minha voz está nele, por este celular.
    pub is_here: bool,
    /// Uma sala de um membro, que fecha sozinha depois de um tempo sem ninguém.
    pub is_passing: bool,
    /// E que eu posso fechar.
    pub can_close: bool,
}

/// Um bot, e o que ele toca.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Player {
    pub name: String,
    pub face: Option<String>,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub id: i64,
    pub name: String,
    pub face: Option<String>,
    pub is_mine: bool,
    pub text: String,
    /// Em segundos desde 1970.
    pub at: u64,
    pub files: Vec<File>,
    /// Ainda não chegou ao servidor.
    pub is_waiting: bool,
    /// A chave de quem escreveu, para a bloquear.
    pub by: String,
    /// A que ela responde.
    pub quote: Option<Quote>,
    pub is_edited: bool,
    /// O texto como foi escrito, das que posso mudar.
    pub draft: Option<String>,
    pub can_answer: bool,
    pub can_erase: bool,
    /// Onde há alguém marcado no texto, contado como o Kotlin conta as letras.
    pub marks: Vec<(usize, usize)>,
    /// Fui eu, ou responde a mim.
    pub calls_me: bool,
}

/// O começo da mensagem a que outra responde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Quote {
    pub name: String,
    pub text: String,
}

/// O aviso da administração que ainda não dispensei.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shouted {
    pub id: i64,
    pub text: String,
    pub by: String,
}

/// Um som do grupo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Jingle {
    pub id: i64,
    pub name: String,
}

/// O canal de texto aberto.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Talk {
    pub name: String,
    pub messages: Vec<Message>,
    pub can_write: bool,
    pub is_ready: bool,
    /// Há outras antes destas.
    pub has_more: bool,
    /// Falta dizer que pode ver: até lá, as mensagens não vêm.
    pub asks_age: bool,
    /// O maior arquivo que o servidor aceita. Zero, não disse.
    pub most: u64,
    /// O que está indo para ele.
    pub sending: Option<Sending>,
    /// Os comandos que posso dar aqui.
    pub orders: Vec<Order>,
    pub slip: Slip,
    /// As fixadas, com a lista delas aberta.
    pub pins: Option<Pins>,
}

/// O que está fixado: os lembretes da administração, só para ela, e as mensagens do canal.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Pins {
    pub staff: Vec<Note>,
    pub here: Vec<Note>,
    /// Posso soltar as do canal.
    pub can_drop: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    pub id: i64,
    pub name: String,
    pub text: String,
    /// Em segundos desde 1970.
    pub at: u64,
}

/// Um comando, para a lista que aparece ao escrever a barra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Order {
    pub name: String,
    pub parts: String,
    pub about: &'static str,
}

/// O que o último comando deixou.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Slip {
    /// Por que ele não foi.
    pub wrong: Option<String>,
    /// Banir esta pessoa e apagar o que ela escreveu?
    pub asks: Option<String>,
    pub about: Option<Someone>,
}

/// O que se quis saber de alguém do servidor.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Someone {
    pub name: String,
    /// Só as punições.
    pub only: bool,
    /// A resposta do servidor ainda não veio.
    pub is_waiting: bool,
    /// Em segundos desde 1970. `None`: não está mais nele.
    pub since: Option<u64>,
    pub grades: Vec<String>,
    /// O que houve, e quando.
    pub past: Vec<(String, u64)>,
}

/// O comando que espera uma resposta minha, ou o que ele mostra.
#[derive(Default)]
enum Held {
    #[default]
    Nothing,
    Wrong(String),
    Sure(Box<Ask>, PublicKey),
    About(PublicKey, bool),
}

/// O canal de voz em que estou, para a tela da chamada.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Here {
    pub hub: usize,
    pub talk: Option<i64>,
    pub unread: u32,
    pub sounds: Vec<Jingle>,
}

/// Uma categoria, ou os canais que não estão em nenhuma.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Group {
    pub name: Option<String>,
    /// Dos soltos, o que são.
    pub kind: Option<Kind>,
    pub rooms: Vec<Room>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Shown {
    /// Continua o mesmo quando a ordem muda.
    pub id: String,
    pub name: String,
    pub standing: Standing,
    pub online: usize,
    pub image: Option<String>,
    pub banner: Option<String>,
    pub unread: u32,
    /// Nos canais de voz, quem está neles pode ver o meu IP.
    pub is_direct: bool,
    pub groups: Vec<Group>,
    /// As regras dele, enquanto não as aceito.
    pub order: Option<String>,
    /// O que está no megafone.
    pub shout: Option<Shouted>,
    /// Quem o criou não sai dele.
    pub is_mine: bool,
    /// Cuido de algo nele.
    pub can_manage: bool,
    /// Posso abrir uma sala de voz minha.
    pub can_open_room: bool,
    /// O último pedido não deu certo.
    pub trouble: Option<Trouble>,
}

#[derive(Default)]
struct Hub {
    /// O que ele e eu sabíamos dos banidos do programa quando um contou ao outro.
    judged: Option<(String, String)>,
    /// Como está salvo. Muda se a conta mudar.
    address: String,
    /// Cochilando, até quando fico ligado a ele, se ele está na casa de alguém: esse caminho não espera parado.
    peeks: Option<Instant>,
    /// O caminho até um servidor que fica no computador de alguém.
    tunnel: Option<Tunnel>,
    client: Option<Client>,
    state: State,
    /// Desde quando o que se mostra é só o que se sabia: a ligação ainda não voltou.
    stale: Option<Instant>,
    mirror: profile::Mirror,
    /// Canais cuja conversa já pedi nesta ligação.
    opened: Vec<i64>,
    reads: nekoyobu_core::reads::Reads,
    ticket: u64,
    trouble: Option<Trouble>,
    sending: Option<Bound>,
}

/// O que cada arquivo virou no servidor, com o resumo da versão leve.
type Sent = Vec<(Attached, String)>;

/// Uma mensagem com arquivos, a caminho de um canal.
struct Bound {
    channel: i64,
    text: String,
    reply: Option<i64>,
    files: Vec<Outgoing>,
    percent: Arc<AtomicU32>,
    /// `None` depois de falhar.
    result: Option<Receiver<Option<Sent>>>,
}

impl Bound {
    fn start(&mut self, from: Source, knows_small: bool) {
        let (sender, receiver) = channel();
        (self.percent, self.result) = (Arc::default(), Some(receiver));
        let (files, percent) = (self.files.clone(), self.percent.clone());
        std::thread::spawn(move || {
            let place = (&from.address, &*from.me, from.server);
            let count = files.len();
            let send = |(at, file): (usize, &Outgoing)| {
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss
                )]
                let step = |part: f32| {
                    let all = (at as f32 + part) / count as f32 * 100.0;
                    percent.store(all as u32, Ordering::Relaxed);
                    true
                };
                let sent = upload(place, &file.path, file.name(), step).ok()?;
                // Sem a leve, quem lê espera a inteira.
                let small = file.small.as_ref().filter(|_| knows_small);
                let small = small.and_then(|path| std::fs::read(path).ok());
                let small = small.filter(|small| small.len() as u64 <= Smalls::MOST);
                let small = small.and_then(|small| upload_bytes(place, &small).ok());
                Some((sent, small.unwrap_or_default()))
            };
            // Quem desistiu não ouve mais.
            let _ = sender.send(files.iter().enumerate().map(send).collect());
        });
    }

    fn shown(&self) -> Sending {
        Sending {
            text: self.text.clone(),
            count: self.files.len(),
            percent: self.percent.load(Ordering::Relaxed),
            has_failed: self.result.is_none(),
        }
    }
}

/// O servidor já tem o que foi mandado, ou a pessoa desistiu.
fn drop_copies(files: &[Outgoing]) {
    let all = files.iter().flat_map(|it| std::iter::once(&it.path).chain(&it.small));
    all.for_each(|path: &PathBuf| _ = std::fs::remove_file(path));
}

impl Hub {
    /// Por onde os arquivos vão e vêm.
    fn source(&self, account: &Account) -> Option<Source> {
        let server = self.state.key.filter(|_| self.state.phase == Phase::Open)?;
        Some(Source { address: self.place()?, me: account.hub_key()?.into(), server })
    }

    fn asks_age(&self, saved: &SavedServer, of: Sign) -> bool {
        adult::missing(saved, self.state.rules.as_ref(), of).is_some()
    }

    fn write(
        &mut self,
        account: &Account,
        (channel, text, reply): (i64, String, Option<i64>),
        files: Sent,
    ) {
        let Some((me, server)) = account.hub_key().zip(self.state.key) else { return };
        self.ticket += 1;
        let (files, smalls) = files.into_iter().unzip();
        let post = Post::write(&me, server, (channel, now()), text, files);
        let post = post.with_smalls(&me, server, smalls);
        // A que saiu do lugar enquanto eu escrevia fica sem resposta, e o texto vai assim mesmo.
        let of = reply.and_then(|id| self.said(channel, id));
        let of = of.map(|said| (said.id, said.post.signature.clone()));
        let post = match of {
            Some((to, of)) => post.replying(&me, server, to, of),
            None => post,
        };
        self.ask(Ask::Say { ticket: self.ticket, post });
    }

    /// Os arquivos chegaram ao servidor: agora a mensagem pode citá-los.
    fn follow_sending(&mut self, account: &Account) {
        let Some(bound) = &mut self.sending else { return };
        let result = match bound.result.as_ref().map(Receiver::try_recv) {
            None | Some(Err(TryRecvError::Empty)) => return,
            Some(Ok(sent)) => sent,
            Some(Err(TryRecvError::Disconnected)) => None,
        };
        match result {
            Some(sent) if self.state.phase == Phase::Open => {
                let Some(bound) = self.sending.take() else { return };
                self.write(account, (bound.channel, bound.text, bound.reply), sent);
                drop_copies(&bound.files);
            }
            _ => bound.result = None,
        }
    }

    fn said(&self, channel: i64, id: i64) -> Option<&Said> {
        self.state.pages.get(&channel)?.all.iter().find(|said| said.id == id)
    }

    /// O endereço de verdade. `None` enquanto não há caminho.
    fn place(&self) -> Option<Address> {
        let Some(tunnel) = &self.tunnel else { return self.address.parse().ok() };
        let is_known = self.client.is_some() && self.state.phase != Phase::Connecting;
        let here = Address { host: "127.0.0.1".into(), port: tunnel.address.port() };
        (is_known || tunnel.way() == Way::Open).then_some(here)
    }

    fn standing(&self) -> Standing {
        // Sem caminho, o que se sabe é por que ele não se abriu.
        let way = self.tunnel.as_ref().filter(|_| self.state.phase != Phase::Open).map(Tunnel::way);
        match way {
            Some(Way::Waiting) => return Standing::Waiting,
            Some(Way::Refused) => return Standing::Refused,
            Some(Way::Absent) => return Standing::Absent,
            Some(Way::NoPath) => return Standing::NoPath,
            Some(Way::Offline) => return Standing::Offline,
            Some(Way::Connecting | Way::Open) | None => {}
        }
        match self.state.phase {
            Phase::Connecting => Standing::Connecting,
            Phase::Waiting => Standing::Waiting,
            Phase::Guarded => Standing::Guarded,
            Phase::Open => Standing::Open,
            Phase::Lost => Standing::Lost,
            Phase::Refused(_) | Phase::Unlinked | Phase::Elsewhere | Phase::Changed => {
                Standing::Refused
            }
        }
    }

    fn voice(&self, channel: i64) -> Option<&VoiceChannel> {
        self.state.voices.iter().find(|voice| voice.id == channel)
    }

    /// Se neste servidor ninguém vê o IP de ninguém.
    fn is_hidden(&self) -> bool {
        self.state.rules.as_ref().is_some_and(|rules| rules.relay && rules.hidden)
    }

    /// Um servidor de antes dos cargos não diz: qualquer membro.
    fn allowed(&self, voice: &VoiceChannel) -> Vec<PublicKey> {
        if voice.allowed.is_empty() {
            return self.state.members.iter().map(|member| member.key).collect();
        }
        voice.allowed.clone()
    }

    /// Leva recados entre os membros.
    fn whispers(&self) -> bool {
        self.state.phase == Phase::Open && self.state.my_letters.is_some()
    }

    fn ask(&self, ask: Ask) {
        if let Some(client) = &self.client {
            client.ask(ask);
        }
    }

    fn sign(&self, of: Sign, pictures: &Pictures) -> Option<String> {
        pictures.ready(&self.state.sign(of)?.still)
    }

    fn face(&self, key: PublicKey, pictures: &Pictures) -> Option<String> {
        let member = self.state.members.iter().find(|member| member.key == key)?;
        pictures.ready(&member.face.as_ref()?.still)
    }

    fn player(&self, voice: i64, pictures: &Pictures) -> Option<Player> {
        let (music, _) = self.state.music(voice).filter(|(it, _)| !it.is_paused())?;
        let bot = self.state.members.iter().find(|member| member.key == music.by)?;
        Some(Player {
            name: bot.name.clone(),
            face: self.face(bot.key, pictures),
            title: music.title.clone(),
        })
    }

    fn voice_room(&self, voice: &VoiceChannel, view: &View<'_>) -> Room {
        let talker = |key: &PublicKey| {
            let member = self.state.members.iter().find(|member| member.key == *key)?;
            let doing = voice.doing(*key);
            Some(Talker {
                name: member.name.clone(),
                face: self.face(*key, view.pictures),
                muted: doing.muted,
                deafened: doing.deaf,
                shares: doing.screen,
                is_me: *key == view.me,
                on_phone: member.on_phone,
            })
        };
        Room {
            id: voice.id,
            kind: Kind::Voice,
            name: voice.name.clone(),
            banner: self.sign(Sign::Voice(voice.id), view.pictures),
            player: self.player(voice.id, view.pictures),
            people: voice
                .people
                .iter()
                .filter(|key| !view.has_left || **key != view.me)
                .filter_map(talker)
                .collect(),
            unread: voice.talk.as_ref().map_or(0, |talk| self.unread(talk, view)),
            talk: voice.talk.as_ref().map(|talk| talk.id),
            is_locked: voice.locked == Some(true),
            asks_age: self.asks_age(view.saved, Sign::Voice(voice.id)),
            is_here: view.here == Some(voice.id),
            is_passing: voice.host.is_some(),
            can_close: voice.host.is_some_and(|host| {
                host == view.me || self.state.can(Some(view.me), Power::Channels)
            }),
        }
    }

    /// De outras pessoas, depois da última que li. Antes de a conversa chegar, só se sabe que há algo.
    fn unread(&self, channel: &Channel, view: &View<'_>) -> u32 {
        let id = channel.id.to_string();
        let seen = view.saved.seen.get(&id).copied().unwrap_or(0);
        if channel.last <= seen || is_hushed(view.saved, &id) {
            return 0;
        }
        let Some(pages) = self.state.pages.get(&channel.id).filter(|it| it.ready) else { return 1 };
        let is_new =
            |it: &&Said| it.id > seen && it.author != view.me && !view.blocked.contains(&it.author);
        let new = pages.all.iter().filter(is_new);
        u32::try_from(new.count()).unwrap_or(u32::MAX)
    }

    fn text_room(&self, channel: &Channel, view: &View<'_>) -> Room {
        Room {
            id: channel.id,
            kind: Kind::Text,
            name: channel.name.clone(),
            banner: self.sign(Sign::Text(channel.id), view.pictures),
            people: Vec::new(),
            player: None,
            unread: self.unread(channel, view),
            talk: None,
            is_locked: channel.locked == Some(true),
            asks_age: self.asks_age(view.saved, Sign::Text(channel.id)),
            is_here: false,
            is_passing: false,
            can_close: false,
        }
    }

    /// Os membros podem, e ainda não tenho uma.
    fn can_open_room(&self, me: PublicKey) -> bool {
        self.state.phase == Phase::Open
            && self.state.rules.as_ref().and_then(|it| it.rooms) == Some(true)
            && !self.state.voices.iter().any(|voice| voice.host == Some(me))
    }

    /// Os canais na ordem do servidor: primeiro os soltos, por tipo, e depois cada categoria.
    fn groups(&self, view: &View<'_>) -> Vec<Group> {
        let room = |sign: &Sign| match sign {
            Sign::Text(id) => {
                let channel = self.state.channels.iter().find(|it| it.id == *id)?;
                Some(self.text_room(channel, view))
            }
            Sign::Voice(id) => Some(self.voice_room(self.voice(*id)?, view)),
            Sign::Server => None,
        };
        let order = self.state.line_up();
        let is_loose =
            |sign: &&Sign| self.state.categories.iter().all(|it| !it.rooms.contains(sign));
        let loose: Vec<_> = order.iter().filter(is_loose).filter_map(room).collect();
        let (texts, voices): (Vec<_>, Vec<_>) =
            loose.into_iter().partition(|room| room.kind == Kind::Text);
        let loose = [(Kind::Text, texts), (Kind::Voice, voices)].map(|(kind, rooms)| Group {
            name: None,
            kind: Some(kind),
            rooms,
        });
        let categories = self.state.categories.iter().map(|it| Group {
            name: Some(it.name.clone()),
            kind: None,
            rooms: order.iter().filter(|sign| it.rooms.contains(sign)).filter_map(room).collect(),
        });
        loose.into_iter().chain(categories).filter(|it| !it.rooms.is_empty()).collect()
    }

    /// O que se vê de cada arquivo: a versão pequena ou, sem ela, a imagem, se for leve.
    fn small(said: &Said, at: usize) -> Option<(&str, u64)> {
        let file = &said.post.files[at];
        let small = said.post.small.as_ref().and_then(|it| it.all.get(at));
        if let Some(small) = small.filter(|it| !it.is_empty()) {
            return Some((small, Smalls::MOST));
        }
        (is_picture(&file.name) && file.size <= LIGHT).then_some((file.sha256.as_str(), LIGHT))
    }

    fn message(&self, said: &Said, view: &View<'_>) -> Message {
        let member = self.state.members.iter().find(|member| member.key == said.author);
        let files = said.post.files.iter().enumerate().map(|(at, file)| {
            let small = Self::small(said, at).and_then(|(hash, _)| view.pictures.ready(hash));
            view.pictures.files.shown(file, small)
        });
        let is_mine = said.author == view.me;
        let is_open = self.state.phase == Phase::Open;
        let running = version(&self.state.running);
        let can_edit = is_open && is_mine && said.post.poll.is_none() && running >= EDITS;
        let text = marks::plain(said.text());
        let (members, grades) = (&self.state.members, &self.state.grades);
        let marked = mention::find(&text, members, mention::leads(members, grades, said.author));
        let place = |at: usize| text[..at].encode_utf16().count();
        let marked = marked.iter().map(|it| (place(it.range.start), place(it.range.end)));
        let quote = said.quoted.as_ref().filter(|it| !view.blocked.contains(&it.author));
        Message {
            by: said.author.to_string(),
            marks: marked.collect(),
            calls_me: !is_mine && mention::is_for(said, (members, grades), view.me),
            quote: quote.map(|it| self.quote(it)),
            is_edited: said.edit.is_some(),
            draft: can_edit.then(|| said.text().to_owned()),
            can_answer: is_open && running >= TALKS,
            can_erase: is_open && (is_mine || self.state.can(Some(view.me), Power::Messages)),
            id: said.id,
            name: member.map_or(&said.name, |member| &member.name).clone(),
            face: self.face(said.author, view.pictures),
            is_mine,
            text,
            at: said.post.at / 1000,
            files: files.collect(),
            is_waiting: false,
        }
    }

    fn quote(&self, said: &Said) -> Quote {
        let member = self.state.members.iter().find(|member| member.key == said.author);
        let words = marks::plain(said.text());
        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
        let file = said.post.files.first().filter(|_| words.is_empty());
        Quote {
            name: member.map_or(&said.name, |member| &member.name).clone(),
            text: file.map_or(words, |file| file.name.clone()).chars().take(120).collect(),
        }
    }

    fn talk(&self, channel: i64, view: &View<'_>) -> Option<Talk> {
        let about = self.state.channel(channel)?;
        // A conversa de um canal de voz é dele: a marca é a do canal.
        let of = self.state.voice_of(channel).map_or(Sign::Text(channel), |it| Sign::Voice(it.id));
        let asks_age = self.asks_age(view.saved, of);
        let pages = self.state.pages.get(&channel).filter(|_| !asks_age);
        let said = pages.into_iter().flat_map(|it| &it.all);
        let said = said.filter(|said| !view.blocked.contains(&said.author));
        let mut messages: Vec<_> = said.map(|said| self.message(said, view)).collect();
        // O que escrevi e o servidor ainda não tem.
        let unsent = self.state.unsent.iter().filter(|(_, post)| post.channel == channel);
        messages.extend(unsent.map(|(ticket, post)| Message {
            id: -i64::try_from(*ticket).unwrap_or(i64::MAX),
            name: String::new(),
            face: None,
            is_mine: true,
            text: marks::plain(&post.text),
            at: post.at / 1000,
            files: post.files.iter().map(|it| view.pictures.files.shown(it, None)).collect(),
            is_waiting: true,
            by: String::new(),
            quote: None,
            is_edited: false,
            draft: None,
            can_answer: false,
            can_erase: false,
            marks: Vec::new(),
            calls_me: false,
        }));
        let is_closed = matches!(about.mode, Some(Mode::Notices | Mode::Other));
        Some(Talk {
            name: about.name.clone(),
            messages,
            can_write: !is_closed || self.state.can(Some(view.me), Power::Messages),
            is_ready: pages.is_some_and(|it| it.ready),
            has_more: pages.is_some_and(|it| it.more),
            asks_age,
            most: self.state.limits.map_or(0, |limits| limits.file),
            sending: self.sending.as_ref().filter(|it| it.channel == channel).map(Bound::shown),
            orders: Vec::new(),
            slip: Slip::default(),
            pins: None,
        })
    }

    fn pins(&self, channel: i64, view: &View<'_>) -> Pins {
        let briefs = self.state.briefs.iter().flatten().map(|it| Note {
            id: it.id,
            name: it.by.name.clone(),
            text: it.text.clone(),
            at: it.at / 1000,
        });
        let here = self.state.pins.get(&channel).into_iter().flatten();
        let here = here.filter(|said| !view.blocked.contains(&said.author)).map(|said| {
            let files = said.post.files.iter().map(|file| file.name.as_str());
            let words = marks::plain(said.text());
            let words = Some(words).filter(|it| !it.is_empty());
            Note {
                id: said.id,
                name: said.name.clone(),
                text: words.unwrap_or_else(|| files.collect::<Vec<_>>().join(", ")),
                at: said.post.at / 1000,
            }
        });
        Pins {
            staff: briefs.collect(),
            here: here.collect(),
            can_drop: self.state.can(Some(view.me), Power::Messages),
        }
    }

    /// Pede a conversa do canal aberto e as que têm algo por ler, e marca a aberta como lida. Devolve se
    /// algo mudou no que está salvo.
    fn read(&mut self, me: PublicKey, saved: &mut SavedServer, open: Option<i64>) -> bool {
        // Antes de a ligação voltar, o pedido se perderia, e a conversa nunca mais viria.
        if self.state.phase != Phase::Open || !self.is_backed() {
            self.opened.clear();
            return false;
        }
        let seen =
            |saved: &SavedServer, id: i64| saved.seen.get(&id.to_string()).copied().unwrap_or(0);
        let talks = self.state.voices.iter().filter_map(|voice| voice.talk.as_ref());
        let new = self.state.channels.iter().chain(talks);
        let new = new.filter(|it| it.last > seen(saved, it.id));
        let new = new.map(|it| it.id).filter(|id| !self.opened.contains(id));
        // Uma de cada vez: nenhuma delas tem pressa.
        let next = open.filter(|id| !self.opened.contains(id)).or_else(|| new.take(1).next());
        if let Some(channel) = next {
            self.ask(Ask::History { channel, before: None });
            self.opened.push(channel);
        }
        // O que li em outro dispositivo também está lido aqui.
        let before = saved.seen.clone();
        if let Some(ask) = self.reads.follow(&self.state, &mut saved.seen) {
            self.ask(ask);
        }
        // Quem escreve em um canal, de qualquer dispositivo, leu o que havia antes.
        let mut has_changed = before != saved.seen;
        for (id, pages) in &self.state.pages {
            let mine = pages.all.iter().rev().find(|said| said.author == me);
            if let Some(mine) = mine.filter(|said| said.id > seen(saved, *id)) {
                saved.seen.insert(id.to_string(), mine.id);
                has_changed = true;
            }
        }
        let Some(open) = open else { return has_changed };
        let last = self.state.channel(open).map_or(0, |it| it.last);
        let is_new = seen(saved, open) < last;
        if is_new {
            saved.seen.insert(open.to_string(), last);
        }
        is_new || has_changed
    }

    /// Traz as imagens que esta tela mostra. Fechado, só a que o representa.
    fn want_pictures(
        &self,
        from: &Source,
        pictures: &mut Pictures,
        (is_shown, open): (bool, Option<i64>),
    ) {
        // A minha animada não vem com o perfil: pesa demais para o QR.
        let mine = self.state.members.iter().find(|member| member.key == from.me.public());
        if let Some(motion) = mine.and_then(|it| it.face.as_ref()?.motion.as_ref()) {
            pictures.want(from, motion, Face::MOST_MOTION);
        }
        let mut want = |face: Option<&Face>| {
            if let Some(face) = face {
                pictures.want(from, &face.still, Face::MOST_STILL);
            }
        };
        want(self.state.image.as_ref());
        if !is_shown {
            return;
        }
        self.state.signs.iter().for_each(|(_, face)| want(Some(face)));
        let pages = open.and_then(|id| self.state.pages.get(&id));
        let said: Vec<_> = pages.into_iter().flat_map(|it| &it.all).collect();
        let talking = self.state.voices.iter().flat_map(|voice| &voice.people);
        let seen: HashSet<_> = talking
            .copied()
            .chain(said.iter().map(|it| it.author))
            .chain(self.state.musics.iter().map(|(music, _)| music.by))
            .collect();
        let seen = self.state.members.iter().filter(|member| seen.contains(&member.key));
        seen.for_each(|member| want(member.face.as_ref()));
        for said in said {
            for (at, file) in said.post.files.iter().enumerate() {
                pictures.files.look(file);
                if let Some((hash, most)) = Self::small(said, at) {
                    pictures.want(from, hash, most);
                }
            }
        }
    }
}

/// O que é preciso para mostrar um servidor.
struct View<'a> {
    me: PublicKey,
    pictures: &'a Pictures,
    saved: &'a SavedServer,
    blocked: &'a [PublicKey],
    /// O canal de voz em que este celular está.
    here: Option<i64>,
    /// E se acabou de sair de um: aí ainda não estou em outro dispositivo.
    has_left: bool,
}

/// Desde quando um servidor deixa responder, e mudar o que se escreveu.
const TALKS: [u32; 3] = [0, 18, 0];
const EDITS: [u32; 3] = [0, 15, 3];

/// Uma imagem que vem sozinha, sem gastar os dados de ninguém.
const LIGHT: u64 = 400 * 1024;

/// O canal em que estou.
struct Seat {
    address: String,
    channel: i64,
    ticket: Ticket,
    /// Quem pode estar nele e a senha de agora, como contei à chamada.
    only: Vec<PublicKey>,
    secret: String,
    hidden: bool,
    /// O que o servidor já sabe de mim, e quando contei.
    doing: Doing,
    told: Instant,
}

/// O que é preciso para abrir a chamada de um canal.
pub struct Entry {
    pub key: RoomKey,
    pub about: About,
    pub network: Network,
}

/// O que mudou para quem está em um canal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A chamada acaba aqui.
    Over(Option<Trouble>),
    /// Quem pode estar nele, e a senha.
    Only(Vec<PublicKey>, String),
    /// Me levaram a outro canal deste servidor.
    Move(usize, i64),
}

#[derive(Default)]
pub struct Hubs {
    all: Vec<Hub>,
    seat: Option<Seat>,
    /// O que o servidor mandou, para a chamada saber.
    order: Option<Change>,
    /// Os sons do grupo que alguém tocou onde estou.
    played: Vec<(i64, PublicKey)>,
    /// De que servidor era a chamada que acabou de cair.
    fell: Option<(String, Instant)>,
    /// Quando saí de um canal por este celular.
    left: Option<Instant>,
    is_away: bool,
    /// Só fica o servidor da chamada.
    is_deaf: bool,
    naps: bool,
    /// O servidor que está na tela, e o canal de texto aberto nele.
    page: Option<String>,
    text: Option<i64>,
    /// O servidor cuja tela de Gerenciar está aberta.
    desk: Option<String>,
    /// O contexto das denúncias que fiz: o servidor, o número e o que ele juntou.
    cases: Vec<(PublicKey, i64, nekoyobu_hub::Evidence)>,
    /// Recados fechados de amigos que os servidores trouxeram.
    whispers: Vec<(PublicKey, Vec<u8>)>,
    reached: Option<(HashSet<PublicKey>, bool)>,
    /// O servidor que pode ligar os meus dispositivos entre si. O de fora é se já contei aos amigos.
    bridge: Option<Option<String>>,
    /// Por onde passa a conversa com cada amigo. O de fora é se já contei a eles.
    ways: Option<HashMap<PublicKey, Vec<Bypass>>>,
    /// O servidor em que a pessoa acabou de pedir para entrar, até a tela o abrir.
    entered: Option<String>,
    /// O convite que veio com o endereço, ou o código de dono, até a primeira ligação.
    invited: Option<(String, String)>,
    /// O último comando, e o servidor em que foi dado.
    held: (String, Held),
    /// A lista das fixadas está na tela.
    shows_pins: bool,
    /// A conta deixou de valer neste celular.
    pub is_unlinked: bool,
}

fn relay_address(Address { host, port }: &Address) -> String {
    if host.contains(':') { format!("[{host}]:{port}") } else { format!("{host}:{port}") }
}

/// Quanto dura uma olhada em um servidor na casa de alguém, com o celular cochilando.
const PEEK: Duration = Duration::from_secs(20);
/// E a cada quantos sinais de vida.
const PEEK_EVERY: u64 = 2;

impl Hub {
    fn is_home(&self) -> bool {
        read_code(&self.address).is_some()
    }

    /// O que se mostra veio desta ligação, e não do que se sabia antes de ela voltar.
    fn is_backed(&self) -> bool {
        let is_fresh = |it: &State| it.phase != Phase::Connecting && !it.renews;
        self.client.as_ref().is_some_and(|client| client.with(is_fresh))
    }

    /// De volta à tela, o que se mostra é o que se sabia. A ligação costuma voltar em um instante, e nada pisca. Se não
    /// volta, ou se já se sabe que não há ninguém lá, ele deixa de aparecer online.
    fn doubt(&mut self) {
        if self.is_backed() || self.state.phase != Phase::Open {
            self.stale = None;
            return;
        }
        let since = *self.stale.get_or_insert_with(Instant::now);
        let way = self.tunnel.as_ref().map(Tunnel::way);
        let is_over = way.is_some_and(|way| !matches!(way, Way::Connecting | Way::Open));
        if is_over || since.elapsed() > DOUBT {
            self.state.fall();
            self.stale = None;
        }
    }
}

impl Hubs {
    /// O aparelho vai dormir, ou acordou para a pessoa.
    pub fn doze(&mut self, account: &Account, on: bool) {
        self.naps = on;
        let saved = account.settings.servers.iter().filter(|it| !it.here);
        for (hub, saved) in self.all.iter_mut().zip(saved) {
            hub.peeks = None;
            let Some(client) = &hub.client else { continue };
            if !on {
                client.wake();
                continue;
            }
            // O que não vira aviso não precisa acordar ninguém.
            let is_out = |it: &&Channel| {
                is_hushed(saved, &it.id.to_string()) || hub.asks_age(saved, Sign::Text(it.id))
            };
            client.nap(hub.state.channels.iter().filter(is_out).map(|it| it.id).collect());
        }
    }

    /// O despertador tocou: mostra que ainda estou aqui.
    pub fn beat(&mut self, count: u64) {
        for hub in &mut self.all {
            if let Some(client) = &hub.client {
                client.beat();
            }
            if hub.is_home() && count.is_multiple_of(PEEK_EVERY) {
                hub.peeks = Some(Instant::now() + PEEK);
            }
        }
    }

    /// De quanto em quanto tempo é preciso dar sinal, pelo servidor menos paciente.
    pub fn patience(&self) -> Option<Duration> {
        self.all.iter().filter_map(|hub| hub.client.as_ref()).map(Client::patience).min()
    }

    /// Há uma mensagem saindo, ou uma olhada no meio.
    pub fn is_busy(&self) -> bool {
        self.all.iter().any(|hub| {
            hub.sending.is_some()
                || !hub.state.unsent.is_empty()
                || (self.naps && hub.peeks.is_some())
        })
    }

    pub fn set_away(&mut self, on: bool, is_deaf: bool) {
        if self.is_away && !on {
            // O sistema pode ter parado o app no meio: a ligação que parece de pé pode não estar.
            for client in self.all.iter().filter_map(|hub| hub.client.as_ref()) {
                client.beat();
            }
        }
        (self.is_away, self.is_deaf) = (on, is_deaf);
    }

    /// Acabei de sair daqui: o servidor ainda me mostra lá por um instante.
    fn has_just_left(&self) -> bool {
        self.left.is_some_and(|at| at.elapsed() < LATE)
    }

    /// O nome do canal em que estou por outro dispositivo.
    pub fn elsewhere(&self, me: PublicKey) -> Option<String> {
        if self.has_just_left() {
            return None;
        }
        let mut voices = self.all.iter().flat_map(|hub| &hub.state.voices);
        voices.find(|voice| voice.people.contains(&me)).map(|voice| voice.name.clone())
    }

    /// O nome do canal em que estou.
    pub fn seat_name(&self) -> Option<String> {
        let (hub, seat) = self.seated()?;
        Some(hub.voice(seat.channel)?.name.clone())
    }

    pub const fn is_seated(&self) -> bool {
        self.seat.is_some()
    }

    fn seated(&self) -> Option<(&Hub, &Seat)> {
        let seat = self.seat.as_ref()?;
        Some((self.all.iter().find(|hub| hub.address == seat.address)?, seat))
    }

    fn open_client(
        &self,
        account: &Account,
        address: Address,
        saved: &str,
        code: Option<String>,
    ) -> Option<Client> {
        let it = &account.settings.interface;
        let me = account.hub_key()?.in_mood(Mood::from_code(&it.mood));
        let me = me.with_phrase(&clean_phrase(&it.phrase)).looking(it.look_at);
        // Sem dizer a sessão: um servidor de antes da 0.34 só aceita uma por conta, e o celular e o
        // computador se tirariam de lá. A lista de dispositivos já diz quem pode entrar.
        Some(Client::open(address, me, clean_name(&it.nickname), saved.parse().ok(), code))
    }

    /// Liga-se aos servidores da conta, e ouve o que eles contam.
    pub fn follow(&mut self, account: &mut Account, network: &Network, pictures: &mut Pictures) {
        self.arrange(account);
        let saved: Vec<_> =
            account.settings.servers.iter().filter(|it| !it.here).cloned().collect();
        let seat = self.seat.as_ref().map(|seat| seat.address.clone());
        let mut has_changed = false;
        for (index, saved) in saved.iter().enumerate() {
            let hub = &mut self.all[index];
            if self.is_deaf && seat.as_ref() != Some(&hub.address) {
                // O que já se sabia continua na tela.
                (hub.client, hub.tunnel, hub.stale) = (None, None, None);
                continue;
            }
            if self.naps && hub.is_home() && hub.peeks.is_none_or(|until| until <= Instant::now()) {
                (hub.client, hub.tunnel, hub.peeks) = (None, None, None);
                hub.stale = None;
                continue;
            }
            if hub.tunnel.is_none()
                && let Some(code) = read_code(&hub.address)
            {
                let bare = Network { photo: None, ..network.clone() };
                hub.tunnel = Tunnel::open(code, account.me.name.clone(), bare).ok();
            }
            if hub.client.is_none()
                && let Some(place) = hub.place()
            {
                let code = self.invited.take_if(|(address, _)| *address == saved.address);
                let code = code.map(|(_, code)| code);
                let client = self.open_client(account, place, &saved.key, code);
                self.all[index].client = client;
                // Uma ligação nova não sabe do que se pediu na de antes.
                self.all[index].opened.clear();
            }
            self.all[index].doubt();
            has_changed |= self.listen(index, account);
            has_changed |= self.all[index].follow_profile(account, pictures);
            self.all[index].follow_sending(account);
            has_changed |= self.follow_page(index, account, pictures);
        }
        if has_changed {
            account.save();
        }
    }

    /// A conversa aberta, o que há por ler e as imagens deste servidor.
    fn follow_page(
        &mut self,
        index: usize,
        account: &mut Account,
        pictures: &mut Pictures,
    ) -> bool {
        let (key, me) = (account.key(), account.hub_key());
        let hub = &mut self.all[index];
        let is_shown = !self.is_away && self.page.as_ref() == Some(&hub.address);
        let open = self.text.filter(|_| is_shown);
        let saved = account.settings.servers.iter_mut().filter(|it| !it.here).nth(index);
        let has_changed = saved.is_some_and(|saved| hub.read(key, saved, open));
        if let (Some(address), Some(me), Some(server), Phase::Open) =
            (hub.place(), me, hub.state.key, hub.state.phase)
        {
            hub.want_pictures(
                &Source { address, me: me.into(), server },
                pictures,
                (is_shown, open),
            );
        }
        has_changed
    }

    /// Verdadeiro quando há algo novo para salvar.
    fn listen(&mut self, index: usize, account: &mut Account) -> bool {
        let hub = &mut self.all[index];
        let Some(client) = &hub.client else { return false };
        // Até ela saber algo, fica o que já se sabia: a lista de canais não some e volta.
        let knows = |it: &State| it.phase != Phase::Connecting || !it.server.is_empty();
        if hub.state.server.is_empty() || client.with(knows) {
            client.refresh(&mut hub.state);
        }
        let events: Vec<_> = std::iter::from_fn(|| client.poll()).collect();
        for event in events {
            let fell = self.fell.as_ref().filter(|(_, at)| at.elapsed() < LATE);
            let place = self.seat.as_ref().map(|it| &it.address).or(fell.map(|(place, _)| place));
            let is_mine = place == Some(&hub.address);
            match event {
                Event::Trouble(trouble) => {
                    hub.trouble = Some(match trouble {
                        nekoyobu_hub::Trouble::WrongPin => Trouble::WrongPin,
                        nekoyobu_hub::Trouble::HasRoom => Trouble::HasRoom,
                        nekoyobu_hub::Trouble::WrongCode => Trouble::WrongCode,
                        nekoyobu_hub::Trouble::TooBig => Trouble::TooBig,
                        nekoyobu_hub::Trouble::Slow(_) | nekoyobu_hub::Trouble::TooFast => {
                            Trouble::TooFast
                        }
                        _ => Trouble::NotAllowed,
                    });
                }
                // A voz é de um dispositivo só, e o último a entrar fica com ela.
                Event::SpeaksElsewhere if is_mine => {
                    self.order = Some(Change::Over(Some(Trouble::Elsewhere)));
                }
                Event::Expelled(_) if is_mine => {
                    self.order = Some(Change::Over(Some(Trouble::Expelled)));
                }
                Event::Case(id, evidence) => {
                    self.cases.extend(hub.state.key.map(|key| (key, id, *evidence)));
                }
                Event::Justice(news) => _ = account.learn([*news]),
                Event::Played(id, by) if is_mine => self.played.push((id, by)),
                Event::Whispered(from, data) => {
                    self.whispers.extend(unhex(&data).map(|data| (from, data)));
                }
                Event::Carried(channel, ..) if is_mine => {
                    self.order = Some(Change::Move(index, channel));
                }
                _ => {}
            }
        }
        if let Some(roster) = hub.state.unlinked.clone() {
            self.is_unlinked |= account.is_out(&roster);
            return false;
        }
        let hub = &mut self.all[index];
        if hub.state.phase != Phase::Open {
            return false;
        }
        let theirs = hub.state.rules.as_ref().and_then(|it| it.justice.clone());
        for ask in crate::justice::gossip(theirs, &account.medals, &mut hub.judged) {
            hub.ask(ask);
        }
        let mut has_changed = false;
        let saved = account.settings.servers.iter_mut().filter(|it| !it.here).nth(index);
        if let Some(saved) = saved {
            let key = hub.state.key.map(|key| key.to_string()).unwrap_or_default();
            if (&saved.name, &saved.key) != (&hub.state.server, &key) {
                (saved.name, saved.key) = (hub.state.server.clone(), key);
                has_changed = true;
            }
        }
        has_changed
    }

    pub fn shown(&self, account: &Account, pictures: &Pictures) -> Vec<Shown> {
        let (me, has_left, blocked) = (account.key(), self.has_just_left(), account.blocked());
        let shown = |(hub, saved): (&Hub, &SavedServer)| {
            let seat = self.seat.as_ref().filter(|seat| seat.address == hub.address);
            let here = seat.map(|seat| seat.channel);
            let view = View { me, pictures, saved, blocked: &blocked, here, has_left };
            let groups = hub.groups(&view);
            let is_open = hub.state.phase == Phase::Open;
            let order = hub.state.order.as_ref().filter(|it| is_open && !it.agreed);
            Shown {
                id: sha256(hub.address.as_bytes())[..16].to_owned(),
                order: order.map(|it| it.text.clone()).filter(|text| !text.is_empty()),
                shout: hub.state.shouted(&saved.seen).map(|it| Shouted {
                    id: it.id,
                    text: it.text.clone(),
                    by: it.by.name.clone(),
                }),
                is_mine: hub.state.role == Role::Owner,
                can_manage: hub.can_manage(me),
                can_open_room: hub.can_open_room(me),
                name: saved.name.clone(),
                standing: hub.standing(),
                online: hub.state.online(),
                image: hub.state.image.as_ref().and_then(|it| pictures.ready(&it.still)),
                banner: hub.sign(Sign::Server, pictures),
                unread: groups.iter().flat_map(|it| &it.rooms).map(|it| it.unread).sum(),
                is_direct: !hub.is_hidden(),
                groups,
                trouble: hub.trouble,
            }
        };
        let saved = account.settings.servers.iter().filter(|it| !it.here);
        self.all.iter().zip(saved).map(shown).collect()
    }

    /// Os canais com algo por ler. O de um canal silenciado, ou de quem silenciei, não conta.
    pub fn alerts(&self, account: &Account, pictures: &Pictures) -> Vec<Alert> {
        let (me, blocked) = (account.key(), account.blocked());
        let saved = account.settings.servers.iter().filter(|it| !it.here);
        let mut all = Vec::new();
        for (index, (hub, saved)) in self.all.iter().zip(saved).enumerate() {
            let Some(server) = hub.state.key else { continue };
            for channel in &hub.state.channels {
                let id = channel.id.to_string();
                let seen = saved.seen.get(&id).copied().unwrap_or(0);
                let pages = hub.state.pages.get(&channel.id).filter(|it| it.ready);
                let is_shown =
                    !is_hushed(saved, &id) && !hub.asks_age(saved, Sign::Text(channel.id));
                let Some(pages) = pages.filter(|_| is_shown) else { continue };
                let is_new = |said: &&Said| {
                    said.id > seen
                        && said.author != me
                        && !blocked.contains(&said.author)
                        && !is_quiet(&account.settings.quiet, &said.author.to_string())
                };
                let new: Vec<_> = pages.all.iter().filter(is_new).collect();
                let calls = |said: &&&Said| {
                    mention::is_for(said, (&hub.state.members, &hub.state.grades), me)
                };
                let call = new.iter().rev().find(calls);
                let Some(last) = new.last() else { continue };
                let said = call.unwrap_or(last);
                let member = hub.state.members.iter().find(|it| it.key == said.author);
                let name = member.map_or(&said.name, |member| &member.name);
                let words = marks::plain(said.text());
                let files = said.post.files.iter().map(|file| file.name.as_str());
                let words =
                    if words.is_empty() { files.collect::<Vec<_>>().join(", ") } else { words };
                all.push(Alert {
                    place: format!("hub:{server}:{id}"),
                    about: if call.is_some() { Matter::Mention } else { Matter::Hub },
                    title: format!("# {} · {}", channel.name, saved.name),
                    text: format!("{name}: {words}"),
                    face: hub.face(said.author, pictures),
                    count: u32::try_from(new.len()).unwrap_or(u32::MAX),
                    stamp: last.id.unsigned_abs(),
                    code: String::new(),
                    hub: Some(index),
                    channel: Some(channel.id),
                });
            }
        }
        all
    }

    /// O canal de texto aberto.
    pub fn talk(&self, account: &Account, pictures: &Pictures, language: Language) -> Option<Talk> {
        let index = self.all.iter().position(|hub| self.page.as_ref() == Some(&hub.address))?;
        let saved = account.settings.servers.iter().filter(|it| !it.here).nth(index)?;
        let (me, blocked) = (account.key(), account.blocked());
        let view = View { me, pictures, saved, blocked: &blocked, here: None, has_left: false };
        let (hub, channel) = (&self.all[index], self.text?);
        let scene = Scene { state: &hub.state, me, channel, answers: None };
        let all = orders::offer("/", scene, language).into_iter();
        let all = all.map(|it| Order { name: it.name, parts: it.parts, about: it.about });
        Some(Talk {
            orders: all.collect(),
            slip: self.slip(hub, language),
            pins: self.shows_pins.then(|| hub.pins(channel, &view)),
            ..hub.talk(channel, &view)?
        })
    }

    /// A minha foto animada, de um servidor em que ela esteja.
    pub fn my_motion(&self, me: PublicKey, pictures: &Pictures) -> Option<String> {
        self.all.iter().find_map(|hub| {
            let member = hub.state.members.iter().find(|member| member.key == me)?;
            pictures.ready(member.face.as_ref()?.motion.as_ref()?)
        })
    }

    /// A foto desta pessoa, de um servidor em que ela esteja comigo.
    pub fn face_of(&self, key: PublicKey, pictures: &Pictures) -> Option<String> {
        self.all.iter().find_map(|hub| hub.face(key, pictures))
    }

    /// O servidor que está na tela, e o canal de texto aberto nele.
    pub fn open(&mut self, index: Option<usize>, text: Option<i64>) {
        if self.text != text {
            self.held = Default::default();
            self.shows_pins = false;
        }
        self.page = index.and_then(|index| self.all.get(index)).map(|hub| hub.address.clone());
        self.text = text.filter(|_| self.page.is_some());
        if let Some(hub) = index.and_then(|index| self.all.get_mut(index)) {
            hub.trouble = None;
            self.entered = None;
        }
    }

    /// Onde está, na lista, o servidor em que a pessoa acabou de pedir para entrar.
    pub fn entered(&self) -> Option<usize> {
        let address = self.entered.as_ref()?;
        self.all.iter().position(|hub| hub.address == *address)
    }

    /// Põe um servidor na lista da conta, pelo endereço ou código dele, com ou sem um convite.
    pub fn enter(&mut self, account: &mut Account, words: &str) -> Result<(), Trouble> {
        let (place, invite) = Invitation::split(words);
        let address = read_place(place).ok_or(Trouble::BadServer)?;
        let servers = &mut account.settings.servers;
        if !servers.iter().any(|it| !it.here && it.address == address) {
            if servers.len() >= SavedServer::MOST {
                return Err(Trouble::NotSaved);
            }
            // Até ele contar o nome, vale o endereço.
            let name = address.clone();
            servers.push(SavedServer { address: address.clone(), name, ..SavedServer::default() });
            account.save();
        }
        if let Some(code) = invite {
            self.invited = Some((address.clone(), code.to_owned()));
        }
        // Já na lista, precisa se apresentar de novo: com o convite, ou porque antes não deu.
        if let Some(hub) = self.all.iter_mut().find(|hub| hub.address == address)
            && (invite.is_some() || hub.state.phase.is_over())
        {
            (hub.client, hub.state) = (None, State::default());
        }
        self.entered = Some(address);
        Ok(())
    }

    /// A conta vai ser excluída: sai de todos em que sou membro. Verdadeiro enquanto algum ainda está ligando.
    pub fn part(&mut self, account: &mut Account, erases: bool) -> bool {
        let is_guest = |hub: &Hub| hub.state.phase == Phase::Open && hub.state.role != Role::Owner;
        while let Some(index) = self.all.iter().position(is_guest) {
            self.quit(account, index, erases);
        }
        self.all.iter().any(|hub| hub.state.phase == Phase::Connecting)
    }

    /// Sai de um servidor, ou só o tira da lista, se não estou nele. `erases`: com o que escrevi. Verdadeiro se a
    /// chamada era de lá.
    pub fn quit(&mut self, account: &mut Account, index: usize, erases: bool) -> bool {
        let Some(hub) = self.all.get_mut(index) else { return false };
        if hub.state.phase == Phase::Open {
            if hub.state.role == Role::Owner {
                return false;
            }
            hub.ask(Ask::Leave { erase: erases });
        }
        let (client, tunnel) = (hub.client.take(), hub.tunnel.take());
        std::thread::spawn(move || {
            // Dá tempo de o pedido sair antes de a ligação acabar.
            std::thread::sleep(Duration::from_secs(3));
            drop((client, tunnel));
        });
        let address = hub.address.clone();
        account.settings.servers.retain(|it| it.here || it.address != address);
        account.save();
        self.all.remove(index);
        (self.page, self.text) = (None, None);
        self.seat.as_ref().is_some_and(|seat| seat.address == address)
    }

    /// Aceito as regras deste servidor.
    pub fn agree(&self, index: usize) {
        if let Some(hub) = self.all.get(index) {
            hub.ask(Ask::Accept);
        }
    }

    /// Posso ver o que há neste canal, ou no servidor inteiro, se a marca é dele.
    pub fn grow(&self, account: &mut Account, index: usize, of: Sign) {
        let saved = account.settings.servers.iter_mut().filter(|it| !it.here).nth(index);
        let Some((hub, saved)) = self.all.get(index).zip(saved) else { return };
        let of = match of {
            Sign::Text(id) => hub.state.voice_of(id).map_or(of, |voice| Sign::Voice(voice.id)),
            _ => of,
        };
        let needed = adult::missing(saved, hub.state.rules.as_ref(), of);
        if needed.is_some_and(|needed| adult::confirm(saved, needed)) {
            account.save();
        }
    }

    /// Traz este arquivo do canal aberto.
    pub fn take(&mut self, account: &Account, pictures: &mut Pictures, key: &str) {
        let Some((hub, channel)) = self.opened() else { return };
        let Some((from, pages)) = hub.source(account).zip(hub.state.pages.get(&channel)) else {
            return;
        };
        let mut files = pages.all.iter().flat_map(|said| &said.post.files);
        if let Some(file) = files.find(|file| file.sha256 == key) {
            pictures.files.fetch(from, file);
        }
    }

    /// Manda de novo o que não foi, ou desiste.
    pub fn retry(&mut self, account: &Account, yes: bool) {
        let Some((hub, _)) = self.opened() else { return };
        let from = hub.source(account);
        let knows_small = version(&hub.state.running) >= Smalls::SINCE;
        match (&mut hub.sending, from) {
            (Some(bound), Some(from)) if yes => {
                if bound.result.is_none() {
                    bound.start(from, knows_small);
                }
            }
            (Some(_), _) if !yes => {
                drop_copies(&hub.sending.take().map(|it| it.files).unwrap_or_default());
            }
            _ => {}
        }
    }

    /// O canal de voz em que estou.
    pub fn here(&self, account: &Account, pictures: &Pictures) -> Option<Here> {
        let (hub, seat) = self.seated()?;
        let index = self.all.iter().position(|it| it.address == hub.address)?;
        let saved = account.settings.servers.iter().filter(|it| !it.here).nth(index)?;
        let (me, blocked) = (account.key(), account.blocked());
        let here = Some(seat.channel);
        let view = View { me, pictures, saved, blocked: &blocked, here, has_left: false };
        let talk = hub.voice(seat.channel)?.talk.as_ref();
        let unread = talk.map_or(0, |talk| hub.unread(talk, &view));
        let sounds = hub.state.sounds.iter().map(|it| Jingle { id: it.id, name: it.name.clone() });
        Some(Here { hub: index, talk: talk.map(|talk| talk.id), unread, sounds: sounds.collect() })
    }

    /// Pede a próxima música do canal em que estou.
    pub fn skip_music(&self) {
        if let Some((hub, seat)) = self.seated() {
            hub.ask(Ask::Skip { voice: seat.channel });
        }
    }

    /// A imagem parada do que esta pessoa transmite no canal em que estou.
    pub fn glimpse(&self, key: PublicKey) -> Option<Arc<[u8]>> {
        let (hub, seat) = self.seated()?;
        let (voice, jpeg) = hub.state.glimpses.as_ref()?.get(&key)?;
        (*voice == seat.channel).then(|| jpeg.clone())
    }

    /// O que toca no canal em que estou, e por quem.
    pub fn playing(&self) -> Option<(Now<'_>, PublicKey)> {
        let (hub, seat) = self.seated()?;
        let (music, at) = hub.state.music(seat.channel).filter(|(it, _)| !it.is_paused())?;
        let stream: Option<&Stream> = hub.state.streams.get(&seat.channel).filter(|_| music.live);
        Some((Now { music, at, stream }, music.by))
    }

    /// Como esta pessoa aparece em um servidor em que nós dois estamos, e se é pelo celular.
    pub fn seen(&self, key: PublicKey) -> Option<(Mood, bool)> {
        let open = self.all.iter().filter(|hub| hub.state.phase == Phase::Open);
        let mut members = open.flat_map(|hub| &hub.state.members);
        let it = members.find(|it| it.key == key && it.online && it.mood.is_visible())?;
        Some((it.mood, it.on_phone))
    }

    /// Como alguém do servidor em que estou aparece.
    pub fn neighbor(
        &self,
        key: PublicKey,
        pictures: &Pictures,
    ) -> Option<(String, Option<String>)> {
        let (hub, _) = self.seated()?;
        let member = hub.state.members.iter().find(|member| member.key == key)?;
        Some((member.name.clone(), hub.face(key, pictures)))
    }

    /// Por onde vêm os arquivos do servidor em que estou.
    pub fn seat_source(&self, account: &Account) -> Option<Source> {
        self.seated()?.0.source(account)
    }

    /// Os sons do grupo do canal em que estou.
    pub fn sounds(&self) -> &[Sound] {
        self.seated().map_or(&[], |(hub, _)| &hub.state.sounds)
    }

    /// Os que alguém tocou desde a última vez, menos os de quem não quero ouvir.
    pub fn take_played(&mut self, account: &Account) -> Vec<Sound> {
        let played = std::mem::take(&mut self.played);
        let blocked = account.blocked();
        let is_heard =
            |by: PublicKey| !blocked.contains(&by) && !is_silenced(&account.settings.people, by);
        let played = played.into_iter().filter(|(_, by)| is_heard(*by));
        let all = self.sounds();
        played.filter_map(|(id, _)| all.iter().find(|it| it.id == id).cloned()).collect()
    }

    /// Dispensa o aviso do megafone, em todos os meus aparelhos.
    pub fn heard(&self, account: &mut Account, index: usize, id: i64) {
        let mut servers = account.settings.servers.iter_mut().filter(|it| !it.here);
        let Some((saved, hub)) = servers.nth(index).zip(self.all.get(index)) else { return };
        saved.seen.insert(Shout::READ.to_string(), id);
        hub.ask(Ask::Read(vec![(Shout::READ, id)]));
        account.save();
    }

    /// Toca este para todos do canal. Volta do servidor para mim também.
    pub fn play(&self, id: i64) {
        if let Some((hub, _)) = self.seated() {
            hub.ask(Ask::PlaySound { id });
        }
    }

    /// Troca o texto de uma mensagem minha do canal aberto.
    pub fn rewrite(&mut self, account: &Account, id: i64, text: &str) {
        let (text, me) = (clean_text(text), account.hub_key());
        let Some((hub, channel)) = self.opened() else { return };
        let Some(((said, me), server)) = hub.said(channel, id).zip(me).zip(hub.state.key) else {
            return;
        };
        // Vazia, é apagar, que é outra coisa.
        if (text.is_empty() && said.post.files.is_empty()) || text == said.text() {
            return;
        }
        let edit = Edit::write(&me, (server, &said.post.signature), now(), text);
        hub.trouble = None;
        hub.ask(Ask::Edit { id, edit });
    }

    /// Apaga uma mensagem do canal aberto.
    pub fn erase(&mut self, id: i64) {
        if let Some((hub, _)) = self.opened() {
            hub.trouble = None;
            hub.ask(Ask::Delete { id });
        }
    }

    /// Denuncia mensagens do canal aberto. Um servidor antigo só conhece a denúncia de uma.
    pub fn accuse(&mut self, marked: Vec<i64>, reason: String) {
        let Some((hub, _)) = self.opened() else { return };
        let Some(id) = marked.first().copied() else { return };
        hub.trouble = None;
        let has_cases = hub.state.rules.as_ref().is_some_and(|it| it.justice.is_some());
        hub.ask(if has_cases {
            Ask::Accuse { marked, reason }
        } else {
            Ask::Report { id, reason }
        });
    }

    pub fn take_cases(&mut self) -> Vec<(PublicKey, i64, nekoyobu_hub::Evidence)> {
        std::mem::take(&mut self.cases)
    }

    /// Pede de novo o contexto de uma denúncia minha.
    pub fn ask_case(&self, filed: &nekoyobu_storage::Filed) {
        let is_it = |hub: &&Hub| {
            hub.state.phase == Phase::Open
                && hub.state.key.is_some_and(|key| key.to_string() == filed.server)
        };
        if let Some(hub) = self.all.iter().find(is_it) {
            hub.ask(Ask::Case { id: filed.case });
        }
    }

    /// Abre a lista das fixadas, ou a fecha.
    pub fn show_pins(&mut self, on: bool) {
        self.shows_pins = on;
        if let Some((hub, channel)) = self.opened().filter(|_| on) {
            hub.ask(Ask::Pins { channel });
        }
    }

    /// Solta uma mensagem do canal ou, com `is_staff`, apaga um lembrete da administração.
    pub fn unpin(&mut self, id: i64, is_staff: bool) {
        if let Some((hub, _)) = self.opened() {
            hub.ask(if is_staff { Ask::DropBrief { id } } else { Ask::Pin { id, on: false } });
        }
    }

    /// Uma sala de voz minha, com ou sem PIN.
    pub fn open_room(&mut self, index: usize, name: String, pin: &str) {
        let Some(hub) = self.all.get_mut(index) else { return };
        let pin = Some(pin.trim().to_owned()).filter(|pin| !pin.is_empty());
        let is_wrong = pin.as_deref().is_some_and(|pin| !is_pin(pin));
        hub.trouble = is_wrong.then_some(Trouble::PinSize);
        if !is_wrong {
            hub.ask(Ask::NewRoom { name, pin });
        }
    }

    pub fn close_room(&mut self, index: usize, id: i64) {
        if let Some(hub) = self.all.get_mut(index) {
            hub.trouble = None;
            hub.ask(Ask::DropVoice { id });
        }
    }

    fn opened(&mut self) -> Option<(&mut Hub, i64)> {
        let hub = self.all.iter_mut().find(|hub| self.page.as_ref() == Some(&hub.address))?;
        Some((hub, self.text?))
    }

    /// As mensagens antes das que já vieram.
    pub fn older(&mut self) {
        if let Some((hub, channel)) = self.opened()
            && let Some(first) = hub.state.pages.get(&channel).and_then(|it| it.all.first())
        {
            hub.ask(Ask::History { channel, before: Some(first.id) });
        }
    }

    /// Obedece a um comando escrito no canal aberto. Falso, se era só uma mensagem.
    pub fn obeys(
        &mut self,
        account: &Account,
        text: &str,
        reply: Option<i64>,
        language: Language,
    ) -> bool {
        self.held = Default::default();
        let Some((hub, channel)) = self.opened() else { return false };
        let scene = Scene { state: &hub.state, me: account.key(), channel, answers: reply };
        let Some(read) = orders::read(text, scene, language) else { return false };
        hub.trouble = None;
        let held = match read {
            Ok(Act::Do(ask)) => {
                hub.ask(ask);
                Held::Nothing
            }
            Ok(Act::Sure(ask, key)) => Held::Sure(Box::new(ask), key),
            Ok(Act::Show(key, only)) => {
                hub.ask(Ask::About(key));
                Held::About(key, only)
            }
            Err(wrong) => Held::Wrong(wrong.words(&language.texts().orders)),
        };
        self.held = (hub.address.clone(), held);
        true
    }

    /// Respondi ao que um comando perguntou, ou li o que ele mostrou.
    pub fn settle(&mut self, yes: bool) {
        let (address, held) = std::mem::take(&mut self.held);
        let hub = self.all.iter_mut().find(|hub| hub.address == address);
        if let (true, Held::Sure(ask, _), Some(hub)) = (yes, held, hub) {
            hub.ask(*ask);
        }
    }

    fn slip(&self, hub: &Hub, language: Language) -> Slip {
        let (address, held) = &self.held;
        let state = &hub.state;
        let member = |key: PublicKey| {
            state.members.iter().chain(&state.banned).find(|member| member.key == key)
        };
        let name = |key| member(key).map(|member| member.name.clone()).unwrap_or_default();
        let none = Slip::default();
        match held {
            _ if *address != hub.address => none,
            Held::Nothing => none,
            Held::Wrong(words) => Slip { wrong: Some(words.clone()), ..none },
            Held::Sure(_, key) => Slip { asks: Some(name(*key)), ..none },
            Held::About(key, only) => {
                let found = state.about.as_ref().filter(|(who, ..)| who == key);
                let has = member(*key).map(|it| it.grades.as_slice()).unwrap_or_default();
                let grades = state.grades.iter().filter(|grade| has.contains(&grade.id));
                let past = found.into_iter().flat_map(|(.., records)| records).filter_map(|it| {
                    let words = orders::sentenced(language.texts(), &it.deed)?;
                    Some((format!("{} {words}", it.by.name), it.at / 1000))
                });
                let about = Someone {
                    name: name(*key),
                    only: *only,
                    is_waiting: found.is_none(),
                    since: found.and_then(|(_, since, _)| *since).map(|at| at / 1000),
                    grades: grades.map(|grade| grade.name.clone()).collect(),
                    past: past.collect(),
                };
                Slip { about: Some(about), ..none }
            }
        }
    }

    /// Responde em um canal sem o abrir. Um comando vale, menos o que pergunta ou mostra algo: esses pedem a tela.
    pub fn reply(
        &mut self,
        account: &Account,
        index: usize,
        channel: i64,
        text: &str,
        language: Language,
    ) {
        let Some(hub) = self.all.get_mut(index).filter(|hub| hub.state.key.is_some()) else {
            return;
        };
        let text = clean_text(text);
        let scene = Scene { state: &hub.state, me: account.key(), channel, answers: None };
        match orders::read(&text, scene, language) {
            Some(Ok(Act::Do(ask))) => hub.ask(ask),
            Some(_) => {}
            None if text.is_empty() => {}
            None => hub.write(account, (channel, text, None), Vec::new()),
        }
    }

    /// Escreve no canal aberto. Com arquivos, eles vão antes, e a mensagem depois deles.
    pub fn say(&mut self, account: &Account, text: &str, files: Vec<Outgoing>, reply: Option<i64>) {
        let text = clean_text(text);
        let Some((hub, channel)) = self.opened() else { return drop_copies(&files) };
        if hub.state.key.is_none() || (text.is_empty() && files.is_empty()) {
            return drop_copies(&files);
        }
        hub.trouble = None;
        if files.is_empty() {
            return hub.write(account, (channel, text, reply), Vec::new());
        }
        let most = hub.state.limits.map_or(u64::MAX, |limits| limits.file);
        let fits = |it: &Outgoing| it.size().is_some_and(|size| (1..=most).contains(&size));
        // Uma de cada vez: a tela não deixa escolher outros enquanto estes vão.
        if hub.sending.is_some() || !files.iter().all(fits) {
            hub.trouble = Some(Trouble::TooBig);
            return drop_copies(&files);
        }
        let mut bound =
            Bound { channel, text, reply, files, percent: Arc::default(), result: None };
        // Sem ligação agora, fica à espera de a pessoa tentar de novo.
        if let Some(from) = hub.source(account) {
            bound.start(from, version(&hub.state.running) >= Smalls::SINCE);
        }
        hub.sending = Some(bound);
    }

    /// O código da segunda verificação.
    pub fn prove(&mut self, index: usize, code: String) {
        if let Some(hub) = self.all.get_mut(index) {
            hub.trouble = None;
            hub.ask(Ask::Code(code));
        }
    }

    pub fn unlock(&mut self, index: usize, of: Sign, pin: String) {
        let Some(hub) = self.all.get_mut(index) else { return };
        hub.trouble = (!is_pin(&pin)).then_some(Trouble::WrongPin);
        if hub.trouble.is_none() {
            hub.ask(Ask::Unlock { of, pin });
        }
    }

    /// Senta em um canal. Quem chama abre a chamada, já fora da anterior.
    pub fn sit(&mut self, index: usize, channel: i64, network: &Network) -> Option<Entry> {
        self.stand();
        (self.order, self.fell) = (None, None);
        self.played.clear();
        let hub = self.all.get_mut(index).filter(|hub| hub.state.phase == Phase::Open)?;
        hub.trouble = None;
        let voice = hub.voice(channel).filter(|voice| voice.locked != Some(true))?.clone();
        let (place, ticket) = (hub.place()?, Ticket::random().ok()?);
        let (only, hidden) = (hub.allowed(&voice), hub.is_hidden());
        let has_relay = hub.state.rules.as_ref().map_or(hub.state.relay, |rules| rules.relay);
        let relay = has_relay.then(|| RelayPass {
            server: relay_address(&place),
            ticket,
            lent: None,
            is_ample: hub.state.rules.is_some(),
        });
        // Antes de ligar: o servidor precisa conhecer o bilhete.
        let doing = Doing::default();
        hub.ask(Ask::Voice { channel: Some(channel), ticket: ticket.to_string(), doing });
        self.seat = Some(Seat {
            address: hub.address.clone(),
            channel,
            ticket,
            only: only.clone(),
            secret: voice.secret.clone(),
            hidden,
            doing,
            told: Instant::now(),
        });
        let server = network.meeting.first().cloned();
        let invite = Invite { addresses: Vec::new(), secret: voice.secret, server, lent: None };
        Some(Entry {
            key: RoomKey { invite, pass: voice.pass },
            about: About { owner: None, keeping: Keeping::Nobody, ..voice.name.as_str().into() },
            network: Network { only: Some(only), relay, hidden, ..network.clone() },
        })
    }

    /// Conta que saí.
    pub fn stand(&mut self) {
        if let Some((hub, seat)) = self.seated() {
            let ticket = seat.ticket.to_string();
            hub.ask(Ask::Voice { channel: None, ticket, doing: Doing::default() });
            self.left = Some(Instant::now());
        }
        self.seat = None;
    }

    /// A chamada acabou sem eu pedir: o servidor ainda pode dizer por quê.
    pub fn fall(&mut self) {
        self.fell = self.seat.as_ref().map(|seat| (seat.address.clone(), Instant::now()));
        self.stand();
    }

    /// Por que a chamada que caiu acabou, se o servidor já disse.
    pub fn why_fell(&mut self) -> Option<Trouble> {
        self.fell.as_ref()?;
        let Some(Change::Over(why)) = self.order.take() else { return None };
        self.fell = None;
        why
    }

    /// Quem está em um servidor comigo se acha por ele, sem gastar o ponto de encontro.
    pub fn reach(&mut self, desk: &Friends) {
        for (from, data) in std::mem::take(&mut self.whispers) {
            desk.carried(from, data);
        }
        let open = self.all.iter().filter(|hub| hub.whispers());
        let members = open.flat_map(|hub| &hub.state.members).filter(|it| it.whispers);
        let here: HashSet<_> = members.map(|member| member.key).collect();
        let is_connecting =
            |hub: &Hub| hub.client.is_some() && hub.state.phase == Phase::Connecting;
        let reach = (here, self.all.iter().any(is_connecting));
        if self.reached.as_ref() != Some(&reach) {
            desk.set_reach(reach.0.clone(), reach.1);
            self.reached = Some(reach);
        }
        // O mesmo em todos os meus dispositivos: o primeiro, em ordem.
        let bridge = self.bridges().map(|(server, _)| server).min();
        if self.bridge.as_ref() != Some(&bridge) {
            desk.set_bridge(bridge.clone());
            self.bridge = Some(bridge);
        }
    }

    /// Os servidores que podem levar a conversa entre dois membros, cada um com a chave e o endereço dele.
    fn bypasses(&self, account: &Account) -> Vec<(&Hub, Bypass)> {
        let open = self.all.iter().filter(|hub| hub.tunnel.is_none() && hub.state.paths());
        open.filter_map(|hub| {
            let saved = account.settings.servers.iter().find(|it| it.address == hub.address)?;
            let (server, address) = (saved.key.clone(), relay_address(&hub.place()?));
            (!server.is_empty()).then_some((hub, Bypass { server, address }))
        })
        .collect()
    }

    /// Conta aos amigos por onde a nossa conversa pode passar, enquanto um de nós não confia no outro.
    pub fn pave(&mut self, desk: &Friends, account: &Account, is_near: impl Fn(PublicKey) -> bool) {
        let mut all: HashMap<_, Vec<_>> = HashMap::new();
        for (hub, way) in self.bypasses(account) {
            for member in hub.state.members.iter().filter(|it| !it.bot && is_near(it.key)) {
                all.entry(member.key).or_default().push(way.clone());
            }
        }
        if self.ways.as_ref() != Some(&all) {
            desk.set_ways(all.clone());
            self.ways = Some(all);
        }
    }

    /// A pessoa deste ID está em um servidor comigo, que pode levar a nossa conversa.
    pub fn has_bypass(&self, id: &str) -> bool {
        let mut open = self.all.iter().filter(|hub| hub.tunnel.is_none() && hub.state.paths());
        open.any(|hub| hub.state.members.iter().any(|it| !it.bot && code(it.key) == id))
    }

    /// Uma sala com este membro passa por um servidor em que estamos os dois.
    pub fn lend(&self, account: &Account, key: PublicKey) -> Option<Lent> {
        let all = self.bypasses(account);
        let (hub, way) =
            all.into_iter().find(|(hub, _)| hub.state.members.iter().any(|it| it.key == key))?;
        let seed = nekoyobu_hub::Key::random_seed().ok()?;
        let lent = Lent { server: way.address, pass: *seed.first_chunk()? };
        hub.ask(hub.state.bridge(&lent.pass));
        Some(lent)
    }

    /// Os servidores longe de casa que podem ligar os meus dispositivos entre si.
    fn bridges(&self) -> impl Iterator<Item = (String, &Hub)> {
        let open = self.all.iter().filter(|hub| hub.tunnel.is_none() && hub.state.bridges());
        open.filter_map(|hub| Some((relay_address(&hub.place()?), hub)))
    }

    /// Este dispositivo vai se ligar a outro meu por este servidor, que precisa conhecer a senha.
    pub fn cross(&self, lent: &Lent) {
        if let Some((_, hub)) = self.bridges().find(|(server, _)| *server == lent.server) {
            hub.ask(hub.state.bridge(&lent.pass));
        }
    }

    /// Outra mesa de amigos ainda não sabe de ninguém.
    pub fn forget_reach(&mut self) {
        self.reached = None;
        self.bridge = None;
        self.ways = None;
    }

    /// Manda um recado fechado por um servidor em que os dois estão.
    pub fn whisper(&self, to: PublicKey, data: &[u8]) {
        let knows = |hub: &&Hub| hub.state.members.iter().any(|it| it.key == to && it.whispers);
        if let Some(hub) = self.all.iter().filter(|hub| hub.whispers()).find(knows) {
            hub.ask(Ask::Whisper { to, data: hex(data) });
        }
    }

    /// Mantém a chamada em dia com o servidor. `shown` é a senha que ela usa, se fui eu que a abri.
    pub fn follow_voice(&mut self, now: Doing, shown: Option<&str>) -> Option<Change> {
        if let Some(order) = self.order.take().filter(|_| self.seat.is_some()) {
            return Some(order);
        }
        let Some((hub, seat)) = self.seated() else {
            return self.seat.take().map(|_| Change::Over(None));
        };
        let has_news = seat.doing != now && seat.told.elapsed() > TELL_EVERY;
        if has_news {
            let ticket = seat.ticket.to_string();
            hub.ask(Ask::Voice { channel: Some(seat.channel), ticket, doing: now });
        }
        let change = Self::changed(hub, seat, shown);
        let seat = self.seat.as_mut()?;
        if has_news {
            (seat.doing, seat.told) = (now, Instant::now());
        }
        if let Some(Change::Only(only, secret)) = &change {
            (seat.only, seat.secret) = (only.clone(), secret.clone());
        }
        change
    }

    fn changed(hub: &Hub, seat: &Seat, shown: Option<&str>) -> Option<Change> {
        if hub.state.phase.is_over() {
            return Some(Change::Over(Some(Trouble::Refused)));
        }
        // Fora do ar, a conversa continua: ela não passa pelo servidor.
        if hub.state.phase != Phase::Open || hub.state.voices.is_empty() {
            return None;
        }
        let Some(voice) = hub.voice(seat.channel) else {
            return Some(Change::Over(Some(Trouble::Closed)));
        };
        // A administração mudou como as pessoas se ligam: entrar de novo é o que vale.
        if hub.state.rules.is_some() && seat.hidden != hub.is_hidden() {
            return Some(Change::Over(Some(Trouble::Lost)));
        }
        let only = hub.allowed(voice);
        let is_old = shown.is_some_and(|secret| secret != voice.secret);
        let is_new = is_old || seat.only != only || seat.secret != voice.secret;
        is_new.then(|| Change::Only(only, voice.secret.clone()))
    }

    /// Quem a administração calou no canal em que estou, e se fui eu.
    pub fn hushed(&self, me: PublicKey) -> (Vec<PublicKey>, bool) {
        let Some((hub, seat)) = self.seated() else { return Default::default() };
        let members = hub.state.members.iter().filter(|it| it.is_hushed(seat.channel));
        let all: Vec<_> = members.map(|member| member.key).collect();
        let is_me = all.contains(&me);
        (all, is_me)
    }
}

/// A lista da conta em que este celular não está mais.
pub fn is_out(roster: &Roster, mine: &Roster, here: PublicKey) -> bool {
    roster.replaces(mine) && !roster.devices.contains(&here)
}
