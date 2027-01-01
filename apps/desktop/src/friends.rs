//! Os amigos em funcionamento: quem está online, e a conversa com cada um.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use nekoyobu_core::same_talks::{SameTalks, Waiting};
use nekoyobu_network::{
    FileId, Friends, Listening, Look, Mood, PeerId, Person, Playing, PublicKey, Room, Snapshot,
};

use crate::chat::{Author, Chat};
use crate::film::Showing;
use crate::journal::Journal;
use crate::past::Past;
use crate::pictures::{Album, Picture};
use crate::portraits::Portraits;

/// De quanto em quanto tempo olhar se alguém chegou ou escreveu, fora de uma chamada.
pub const SLOW: Duration = Duration::from_millis(500);
/// Com uma conversa aberta.
pub const QUICK: Duration = Duration::from_millis(100);
/// Dono dos arquivos de uma ligação que já acabou. Nenhuma pessoa tem este número.
pub const PAST: PeerId = PeerId(0);

/// Com quem é uma conversa que não é a da sala.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Other {
    Friend(PublicKey),
    /// No canal à vista deste servidor.
    Hub(PublicKey),
}

/// Uma conversa: o que foi escrito, e o que veio junto.
#[derive(Default)]
pub struct Talk {
    /// O vídeo que está tocando. Vem primeiro para soltar o arquivo antes de a pasta ser apagada.
    pub showing: Option<Showing>,
    pub chat: Chat,
    /// Imagens que chegaram.
    pub album: Album,
    /// Chegou, e falta abrir.
    pub arrived: Vec<(FileId, PathBuf)>,
    /// Para onde copiar o que ainda está chegando.
    pub saves: Vec<(FileId, PathBuf)>,
    pub journal: Journal,
    /// Arquivos de ligações anteriores.
    past: u32,
}

impl Talk {
    /// Uma conversa vazia, que anota no mesmo registro.
    pub fn new(journal: Journal) -> Self {
        Self { journal, ..Self::default() }
    }

    /// Alguma imagem animada está na conversa.
    pub fn is_moving(&self) -> bool {
        let sent = self.chat.lines.iter().flat_map(|line| &line.files).map(|file| &file.picture);
        let mut all = sent.chain(self.chat.files.iter().map(|file| &file.picture)).flatten();
        all.any(Picture::is_moving)
    }

    /// Um vídeo, que pede a tela a cada quadro.
    pub fn is_playing(&self) -> bool {
        self.showing.as_ref().is_some_and(|it| it.screen().is_some())
    }

    /// Há algo a acompanhar além do texto.
    pub fn is_busy(&self) -> bool {
        self.showing.is_some()
            || self.chat.recorder.is_some()
            || self.chat.wanted.is_some()
            || !(self.arrived.is_empty() && self.saves.is_empty())
    }

    /// A ligação acabou, e a próxima vai contar tudo do começo. O que já foi escrito continua à
    /// vista, e o que não chegou a `name` espera por ela.
    fn settle(&mut self, snapshot: &Snapshot, name: &str) {
        self.showing = None;
        self.arrived.clear();
        self.saves.clear();
        (self.chat.wanted, self.chat.enlarged) = (None, None);
        for line in &mut self.chat.lines {
            if let Author::Me(number) = line.author {
                let is_late = snapshot.undelivered.iter().any(|(late, _)| *late == number);
                if is_late && !line.text.is_empty() {
                    line.waits_for = Some(name.to_owned());
                }
                line.author = Author::Me(0);
            }
            for file in &mut line.files {
                if file.is_past() {
                    continue;
                }
                file.mine = file.here(snapshot).map(Into::into);
                self.past += 1;
                file.id = FileId { owner: Some(PAST), number: self.past };
                if matches!(file.picture, Some(Picture::Waiting)) {
                    file.picture = None;
                }
            }
        }
    }
}

/// O que se sabe de um amigo agora.
#[derive(Default)]
pub struct Live {
    pub talk: Talk,
    pub link: Option<(u64, Room)>,
    /// Só com ele, e só depois de provar quem é.
    pub snapshot: Snapshot,
    /// O celular dele cochila: como aparecia por último, e quando pedi que acordasse.
    pub asleep: Option<Person>,
    pub roused: Option<Instant>,
    /// Como aparece agora em um servidor em que também estou, e se é pelo celular. A ligação entre nós pode demorar,
    /// ou cair, e ele continua aqui.
    pub seen: Option<(Mood, bool)>,
    /// Quando o procurei por causa disso.
    pub sought: Option<Instant>,
    /// Havia algo por ler, da última vez que olhei.
    pub had_unread: bool,
    /// Está aqui, e só falta confiarmos um no outro para conversar.
    pub is_apart: bool,
    /// Quem ele é nesta ligação.
    pub peer: Option<PeerId>,
    /// Desde quando.
    pub met: Option<Instant>,
}

impl Live {
    /// Quem está invisível conta como fora.
    pub fn is_online(&self) -> bool {
        self.mood().is_some_and(Mood::is_visible)
    }

    /// Como aparece agora. `None` sem ligação.
    pub fn mood(&self) -> Option<Mood> {
        let told = self.person().map(|person| person.mood);
        // O que ele conta a mim vale mais. Só não vale mais do que estar à vista em outro lugar.
        told.filter(|mood| mood.is_visible()).or(self.seen.map(|(mood, _)| mood)).or(told)
    }

    /// Ele agora ou, com o celular dele cochilando, como estava.
    fn person(&self) -> Option<&Person> {
        let here = self.snapshot.people.iter().find(|person| person.connected);
        // Um celular que parou de responder quase sempre só dormiu: enquanto a ligação espera por ele, continua aqui.
        let quiet = || self.snapshot.people.iter().find(|it| it.on_phone && self.link.is_some());
        here.or(self.asleep.as_ref()).or_else(quiet)
    }

    /// Tenho algo para ele: acorda o celular, se for preciso. Uma vez a cada tanto.
    pub fn rouse(&mut self, desk: &Friends, key: PublicKey) {
        const AGAIN: Duration = Duration::from_secs(15);
        let is_due = self.roused.is_none_or(|at| at.elapsed() > AGAIN);
        if self.asleep.is_some() && self.link.is_none() && is_due {
            self.roused = Some(Instant::now());
            desk.rouse(key);
        }
    }

    /// Só pelo celular.
    pub fn on_phone(&self) -> bool {
        let told = self.person().map(|person| person.on_phone);
        told.or(self.seen.map(|(_, on_phone)| on_phone)).unwrap_or(false)
    }

    pub fn playing(&self) -> Option<&Playing> {
        let person = self.person()?;
        person.playing.as_ref().filter(|_| self.is_online())
    }

    /// O que ele ouve no Spotify.
    pub fn listening(&self) -> Option<&Listening> {
        let person = self.person()?;
        person.listening.as_ref().filter(|_| self.is_online())
    }

    /// A frase do perfil dele. De quem está invisível, contaria que está aqui.
    pub fn phrase(&self) -> Option<&str> {
        let person = self.person().filter(|_| self.is_online())?;
        Some(person.phrase.as_str()).filter(|phrase| !phrase.is_empty())
    }

    /// Troca a ligação, ou fica sem nenhuma.
    pub fn relink(&mut self, link: Option<(u64, Room)>, name: &str) {
        self.talk.settle(&self.snapshot, name);
        (self.link, self.snapshot, self.peer) = (link, Snapshot::default(), None);
        self.met = None;
    }
}

/// Por que não deu para adicionar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    BadId,
    OwnId,
    Already,
    Full,
}

/// O que precisa de confirmação.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    Remove,
    Block,
    /// A conversa.
    Erase,
}

/// Uma pasta da lista ganhando nome.
#[derive(Debug, Clone, Default)]
pub struct Naming {
    pub name: String,
    /// O nome de antes. Sem ele, é uma pasta nova.
    pub old: Option<String>,
    /// Quem vai para ela, pelo ID.
    pub friend: Option<String>,
}

/// Uma parte da lista de amigos.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Part {
    Requests,
    Pinned,
    Online,
    Offline,
}

#[derive(Default)]
pub struct Circle {
    /// Aceitei confiar na pessoa deste ID, e o pedido dela ainda vai ser feito.
    pub vouched: Option<String>,
    /// Nas provas, só a que é sobre isso pergunta antes de uma amizade nova.
    #[cfg(test)]
    pub asks_trust: bool,
    /// De onde vieram os últimos avisos.
    pub lights: crate::ui::glow::Lights,
    /// `None` com a lista desligada.
    pub desk: Option<Friends>,
    pub lives: HashMap<PublicKey, Live>,
    /// A conversa aberta.
    pub open: Option<PublicKey>,
    /// No meio da tela, e não no lugar da lista.
    pub is_large: bool,
    /// O que se conversou antes de o programa abrir.
    pub past: HashMap<PublicKey, Past>,
    /// Ainda estou lendo isso do registro.
    pub is_recalling: bool,
    /// As conversas, iguais em todos os dispositivos da conta.
    pub talks: SameTalks,
    /// O que escrevi em outro deles, e ainda espera por alguém lá.
    pub beyond: Vec<Waiting>,
    /// As conversas apagadas desde então.
    pub erased: HashSet<PublicKey>,
    /// Alguém fora da lista com quem abri uma conversa. Só entra nela quando eu escrever.
    pub stranger: Option<(PublicKey, String)>,
    /// A conversa aberta chega a esta pessoa por um servidor dos dois, mesmo com ela fora.
    pub reaches: Option<PublicKey>,
    /// O ID que a pessoa está escrevendo.
    pub draft: String,
    pub trouble: Option<Trouble>,
    /// O campo do ID de um amigo novo está aberto.
    pub adding: bool,
    /// O nome que se procura na lista.
    pub seek: String,
    /// As partes dela que estão recolhidas.
    pub shut: HashSet<Part>,
    pub copied: Option<Instant>,
    /// Pedidos que já chegaram a quem eu pedi.
    pub delivered: HashSet<String>,
    /// Pedidos que chegaram agora e a pessoa ainda não viu, pelo ID.
    pub fresh: Vec<String>,
    /// O pedido aberto no meio da tela.
    pub considering: Option<String>,
    pub naming: Option<Naming>,
    /// Pelo ID.
    pub asking: Option<(String, Doubt)>,
    /// Amigos cujas mensagens não avisam agora.
    pub quiet: HashSet<PublicKey>,
    /// As mensagens fechadas que já recebi, para nenhuma aparecer duas vezes.
    pub took: HashSet<String>,
    /// O nome com que me apresento.
    pub name: String,
}

impl Circle {
    pub fn talk(&self, key: PublicKey) -> Option<&Talk> {
        self.lives.get(&key).map(|live| &live.talk)
    }

    pub fn line(&self, key: PublicKey) -> Option<(Option<&Room>, &Snapshot)> {
        let live = self.lives.get(&key)?;
        Some((live.link.as_ref().map(|(_, room)| room), &live.snapshot))
    }

    /// De quanto em quanto tempo olhar. `None` quando não há o que esperar.
    pub fn pace(&self) -> Option<Duration> {
        self.desk.as_ref()?;
        let is_busy = self.lives.values().any(|live| live.talk.is_busy());
        Some(if self.open.is_some() || is_busy { QUICK } else { SLOW })
    }

    pub fn is_showing(&self) -> bool {
        self.lives.values().any(|live| live.talk.is_playing())
    }

    /// Mensagens por ler, de todos os que não silenciei.
    pub fn unread(&self) -> usize {
        let loud = self.lives.iter().filter(|(key, _)| !self.quiet.contains(key));
        loud.map(|(_, live)| live.talk.chat.unread).sum()
    }

    pub fn set_me(&mut self, name: &str, portraits: &Portraits) {
        name.clone_into(&mut self.name);
        let ((still, motion), banner) = (portraits.mine(), portraits.my_banner());
        let effect = portraits.my_effect();
        for (_, room) in self.lives.values().filter_map(|live| live.link.as_ref()) {
            room.set_photo(still.clone(), motion.clone());
            room.set_banner(banner.clone());
            room.set_effect(effect.clone());
        }
        if let Some(desk) = &self.desk {
            desk.set_me(name, Look { still, motion }, banner, effect);
        }
    }

    /// Fica offline. Cada thread termina quando a despedida chegar, em um instante.
    pub fn close(&mut self) -> Vec<JoinHandle<()>> {
        self.desk = None;
        self.talks.near(Vec::new());
        self.talks.close();
        let links = self.lives.drain().filter_map(|(_, live)| live.link);
        links.map(|(_, room)| std::thread::spawn(move || room.leave())).collect()
    }
}
