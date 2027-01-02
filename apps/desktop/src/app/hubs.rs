//! Servidores de grupo: criar, entrar, conversar e guardar a configuração dos que são meus.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, PoisonError};
use std::time::{Duration, Instant};

use iced::Task;
use nekoyobu_audio::Cue;
use nekoyobu_hub::{
    Access, Ask, Attached, Channel, Client, Edit, Event, Face, Grade, Guard, Invitation, Key,
    Likeness, Mood, Pages, Phase, Poll, Post, Role, Said, Setup, Shout, Sieve, Sign, Smalls, Sort,
    State, Trouble, upload, upload_bytes,
};
use nekoyobu_network::{
    FileId, PublicKey, Room, Snapshot, Tunnel, Way, clean_file_name, clean_name, clean_phrase,
    clean_text,
};
use nekoyobu_storage::{SavedBackup, SavedServer};

use super::alerts::{Lead, Topic};
use super::backup::{self, BackupMessage, Kept, Restoring};
use super::doors::DoorMessage;
use super::extra::{self, Draft, ExtraMessage, Jingles, Replying};
use super::hosting::{Broken, Hosted, Move, code_of, prepare, read_place};
use super::managing::{ManageMessage, Managing, Section};
use super::more::{self, More, MoreMessage};
use super::shelf::Shelf;
use super::{App, CallPlace, Goal, Message, dialog, in_background};
use crate::chat::{Attachment, ChatMessage};
use crate::friends::{Other, Talk};
use crate::preview;
use crate::ui::call::Side;
use crate::ui::chat::FIELD;
use crate::ui::files::size;
use crate::ui::glow;
use crate::ui::hubs::{COUNTS, carries_live, has_previews, version};
use crate::ui::widgets::shorten;
use crate::{journal, mention};
use nekoyobu_server::copy_data;

/// O que vai junto na pasta exportada, para quem hospeda.
const COMPOSE: &str = include_str!("../../../server/docker/compose.yml");
const READ_ME: &str = include_str!("../../../server/docker/LEIA-ME.txt");
const UPDATE_SH: [(&str, &str); 3] = [
    ("atualizar.sh", include_str!("../../../server/docker/atualizar.sh")),
    // Os mesmos, com as mensagens em inglês.
    ("update.sh", include_str!("../../../server/docker/update.sh")),
    ("actualizar.sh", include_str!("../../../server/docker/actualizar.sh")),
];
const INSTALL_SH: &str = include_str!("../../../server/docker/instalar.sh");
const UPDATE_BAT: &str = include_str!("../../../server/docker/atualizar.bat");

#[derive(Debug, Clone)]
pub enum HubMessage {
    /// Vai para esta página, ou de volta ao início.
    Go(Option<HubPage>),
    /// O que é +18.
    Adult(super::adult::AdultMessage),
    /// O espaço dos arquivos do servidor à vista. Sem nada, só pergunta de novo quanto se usou.
    Space(Option<nekoyobu_hub::Limits>),
    /// E de um que vai começar aqui, em GB.
    HostSpace(Option<u64>),
    /// Abre ou fecha a busca da conversa, dos canais e dos membros.
    Searches(bool),
    SeekRoom(Option<String>),
    SeekMember(Option<String>),
    HideMembers(bool),
    /// Recolhe ou abre esta parte.
    ShutPart(String),
    /// Abre este quadro, ou fecha o que estiver aberto.
    Open(Option<HubDialog>),
    Name(String),
    Create,
    Address(String),
    SaveAddress,
    Code(String),
    /// Quem hospeda diz que tem um código de dono.
    AskCode(bool),
    Enter,
    /// Escolhe em que pasta fica o servidor à vista.
    ChooseFolder,
    /// Dentro desta, em uma com o nome dele.
    Folder(PathBuf),
    /// Passa a hospedar na pasta escolhida, ou muda para ela.
    Host,
    /// A pasta está pronta, ou não deu.
    Settled(Box<Move>, bool),
    /// Deixa de hospedar. Os dados ficam onde estão.
    StopHosting,
    /// Mostra a pasta em que ele está.
    ShowFolder,
    /// Copia o código dele.
    CopyCode,
    Export,
    ExportTo(PathBuf, Arc<Setup>),
    Exported(Option<bool>),
    Channel(i64),
    /// Da conversa, neste servidor.
    Chat(PublicKey, ChatMessage),
    /// Põe esta reação, ou tira a minha.
    React(i64, String),
    /// Uma imagem ficou à vista.
    Seen(PublicKey, FileId),
    /// O que foi escrito com arquivos, pronto para ir. `None` se algum não foi.
    Uploaded(PublicKey, i64, String, Vec<Attachment>, Option<Vec<Attached>>),
    /// A página do link abriu: falta mandar o que há nela.
    Looked(PublicKey, Box<Ask>),
    Older,
    Delete(i64),
    /// Põe o texto desta mensagem no campo, para mudá-lo.
    Rewrite(i64),
    /// Responder, fixar, votar, denunciar e os sons do grupo.
    Extra(ExtraMessage),
    /// Neste servidor da lista, diz que esta pessoa é um bot, ou que não é.
    Bot(usize, PublicKey, bool),
    /// O PIN de um canal, e os que só alguns veem.
    Door(DoorMessage),
    /// Convites, apelidos, bots e lembretes.
    More(MoreMessage),
    Justice(super::JusticeMessage),
    /// Copiar um servidor que fica aqui, e trazer de volta.
    Backup(BackupMessage),
    /// Marca esta pessoa no que está sendo escrito neste servidor.
    /// `None`: o servidor inteiro.
    Mark(PublicKey, Option<PublicKey>),
    /// Deixa escrito, neste servidor, o comando escolhido na lista.
    Order(PublicKey, String),
    /// Bane esta pessoa deste servidor da lista, e apaga o que ela escreveu.
    Wipe(usize, PublicKey),
    /// Silencia um canal de texto de um servidor da lista, ou o traz de volta.
    QuietChannel(usize, i64, Option<u64>),
    /// O servidor inteiro.
    QuietServer(usize, Option<u64>),
    /// Desiste, e volta o que estava sendo escrito.
    StopRewrite,
    /// Escolhe esta mensagem para apagar com outras, ou a tira da escolha.
    Pick(i64),
    StopPicking,
    DeletePicked,
    /// Mostra os textos que ela já teve.
    ShowEdits(i64),
    Search(String),
    /// O que mais a busca precisa ter. Vale na hora.
    Sift(Sifting),
    /// Só as imagens do canal à vista.
    Gallery,
    OlderFound,
    StopSearch,
    Find,
    NewChannel(String),
    AddChannel,
    AskDrop(Option<i64>),
    Drop(i64),
    Keep(Channel),
    EnterVoice(i64),
    NewVoice(String),
    AddVoice,
    AskDropVoice(Option<i64>),
    DropVoice(i64),
    ChangeVoice {
        id: i64,
        name: String,
        access: Access,
    },
    /// O que está à vista em Gerenciar.
    Manage(ManageMessage),
    /// Dispensei este aviso do megafone.
    Heard(usize, i64),
    NewCategory(String),
    AddCategory,
    CategoryName(String),
    RenameCategory(i64),
    DropCategory(i64),
    /// Põe esta categoria antes da outra, ou no fim.
    MoveCategory(i64, Option<i64>),
    /// Em um servidor da lista, põe este canal em uma categoria, ou fora de todas.
    Place(usize, Sign, Option<i64>),
    /// Esconde ou mostra as pessoas deste canal de voz do servidor da lista.
    Shut(usize, i64),
    /// Abre ou fecha uma categoria na lista de canais, ou os que não estão em nenhuma:
    /// [`SavedServer::TEXTS`] e [`SavedServer::VOICES`].
    Fold(usize, i64),
    NewGrade(String),
    AddGrade,
    GradeName(String),
    ChangeGrade(Grade),
    AskDropGrade(Option<i64>),
    DropGrade(i64),
    Grant(PublicKey, Vec<i64>),
    Unban(PublicKey),
    /// Escolhe a imagem do servidor à vista, ou a tira.
    ChooseImage,
    DropImage,
    /// O mesmo com uma larga, neste servidor da lista.
    ChooseSign(usize, Sign),
    DropSign(usize, Sign),
    /// Os arquivos dela chegaram, ou não.
    Imaged(PublicKey, Option<Sign>, Option<Face>),
    /// Da tela inicial, entra em um canal de voz deste servidor da lista.
    JoinVoice(usize, i64),
    /// Sai da chamada de agora e vai para onde eu tinha pedido.
    Switch,
    /// Da tela inicial, abre um canal de texto.
    OpenChannel(usize, i64),
    Rename,
    Admit(PublicKey, bool),
    /// Quem chega precisa ser aceito, ou entra direto.
    Approval(bool),
    /// Põe este servidor da minha lista antes do outro, ou no fim.
    Shuffle(usize, Option<usize>),
    /// Destrava os canais deste servidor para arrastar, ou trava.
    Arrange(Option<usize>),
    /// No servidor à vista, põe este canal antes do outro, ou no fim.
    MoveRoom(Sign, Option<Sign>),
    /// Leva alguém a este canal de voz do servidor da lista.
    Carry(usize, PublicKey, i64),
    /// O mesmo, com a transmissão dela no ar ou não.
    CarryWith(usize, PublicKey, i64, bool),
    /// Cala alguém para todos, neste canal de voz ou em todos, ou desfaz.
    Hush(usize, PublicKey, Option<i64>, bool),
    /// Tira esta pessoa do canal de voz em que está.
    Expel(usize, PublicKey),
    BanFrom(usize, PublicKey),
    /// Abre a conversa escrita deste canal de voz.
    OpenVoiceChat(usize, i64),
    /// O servidor precisa ser atualizado para o que a pessoa quis.
    TooOld,
    /// Troca a lista de membros pela de amigos, ou volta.
    Friends,
    Strict(bool),
    Proof(String),
    /// Das Preferências, vai a este servidor para ligar ou desligar a segunda verificação.
    GuardOf(usize),
    /// Liga a segunda verificação com o código escrito, ou desliga.
    Guard(bool),
    Unguard(PublicKey),
    /// Entra com o código escrito, no servidor à vista.
    Prove,
    /// As senhas de reserva já foram anotadas.
    SpareKept,
    CopySpare,
    /// Registros mais antigos.
    OlderLog,
    SetRole(PublicKey, Role),
    Give(PublicKey),
    Leave {
        erase: bool,
    },
    /// Sai deste servidor da lista, ou só o tira dela, se não estou nele.
    LeaveFrom(usize),
}

/// Quantas mensagens se apaga de uma vez.
const MOST_PICKED: usize = 100;

/// Um quadro por cima da tela em que a pessoa está.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubDialog {
    Create,
    /// Entrar em um que já existe.
    Enter,
    /// Onde ficam os dados de um que vai funcionar neste computador.
    Host,
    /// Banir esta pessoa deste servidor da lista?
    Ban(usize, PublicKey),
    /// Bani-la, e apagar tudo o que ela escreveu? O pedido espera em [`Hubs::order`].
    Wipe(usize, PublicKey),
    /// O que há sobre esta pessoa. Verdadeiro: só as punições.
    About(usize, PublicKey, bool),
    /// Punir esta pessoa deste servidor da lista.
    Punish(usize, PublicKey),
    /// As regras do servidor à vista, para escrever.
    Order,
    /// Apagar esta mensagem do servidor à vista?
    Delete(i64),
    /// E as que escolhi?
    DeletePicked,
    /// Os textos que esta mensagem já teve.
    Edits(i64),
    /// As mensagens fixadas no canal à vista.
    Pins,
    /// O que vem depois do que toca no canal de voz em que estou.
    Queue,
    /// Uma enquete nova.
    Poll,
    /// Abrir uma sala de voz minha.
    OpenRoom,
    /// Denunciar esta mensagem.
    Report(i64),
    /// O que foi dito em volta de uma denúncia.
    Context(i64),
    /// As cópias automáticas do servidor à vista, que fica aqui.
    Backup,
    /// Trazer um servidor de uma cópia.
    Restore,
    /// Liga ou desliga a minha segunda verificação no servidor à vista.
    Guard,
    /// O que a administração do servidor à vista fez.
    Log,
    /// Levar esta pessoa a este canal com o que ela está mostrando?
    CarryLive(usize, PublicKey, i64),
    /// O PIN deste canal, para entrar nele.
    Pin(usize, Sign),
    /// O que há aqui é +18: confirma, e entra neste canal de voz.
    Adult(usize, Sign, i64),
    /// Quem vai ver este canal do servidor à vista.
    Circle(Sign),
    /// Um convite novo, e um bot novo, no servidor à vista.
    Invite,
    Bot,
    /// O apelido desta pessoa neste servidor da lista.
    Nick(usize, PublicKey),
    /// Sair deste servidor da lista?
    Leave(usize),
    /// Sair do servidor à vista: o que escrevi fica? Verdadeiro pergunta de novo antes de apagar.
    Quit(bool),
    /// Mudar este canal do servidor à vista.
    Room(Sign),
    /// Um canal ou uma categoria, conforme a lista à vista em Gerenciar.
    NewRoom,
    Category(i64),
    NewGrade,
    Grade(i64),
    /// Passar a posse a esta pessoa? Não se desfaz sozinho.
    Give(PublicKey),
    /// Desligar a verificação de quem perdeu o celular?
    Unguard(PublicKey),
    /// Sair da chamada em que estou, para ir a [`Hubs::going`]?
    Switch,
}

/// Para onde vou, se eu aceitar sair da chamada de agora.
pub struct Going {
    /// `None` quando só se saberá lá.
    pub name: Option<String>,
    pub(super) to: Place,
}

#[cfg(test)]
impl Going {
    pub fn named(name: &str) -> Self {
        Self { name: Some(name.into()), to: Place::Voice(0, 1) }
    }
}

pub(super) enum Place {
    /// O servidor da lista e o canal.
    Voice(usize, i64),
    Room(Box<Goal>),
    /// Chamar este amigo.
    Friend(PublicKey),
    /// Atender este amigo.
    Answer(PublicKey),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HubPage {
    Talk(usize),
    Manage(usize),
}

/// Uma mensagem minha com o texto no campo de escrever.
#[derive(Debug, Clone)]
pub struct Rewrite {
    pub id: i64,
    channel: i64,
    /// O que estava sendo escrito antes.
    kept: String,
}

/// Um servidor da lista, ligado ou tentando.
#[derive(Default)]
pub struct Live {
    /// `None` enquanto não tem endereço.
    client: Option<Client>,
    pub state: State,
    pub channel: Option<i64>,
    /// O que se escreve, e as mensagens à vista com o que há nelas.
    pub talk: Talk,
    pub shelf: Shelf,
    /// A mensagem que estou mudando.
    pub rewriting: Option<Rewrite>,
    /// Escolhendo mensagens para apagar de uma vez.
    pub picked: Option<BTreeSet<i64>>,
    /// E a que estou respondendo.
    pub replying: Option<Replying>,
    /// Com quem falo em um canal de atendimento.
    pub to: Option<(i64, PublicKey)>,
    /// Quanto dos arquivos já foi, de 0 a 100.
    pub sending: Option<Arc<AtomicU32>>,
    /// Canais de que já pedi as mensagens. A ligação os mantém em dia.
    opened: Vec<i64>,
    /// O que li, igual nos meus outros dispositivos.
    reads: nekoyobu_core::reads::Reads,
    /// De cada canal, o que já pedi para o servidor contar.
    asked: HashMap<i64, (i64, i64)>,
    /// As mensagens fechadas que mandei para cá, e que ele ainda não confirmou.
    pub posted: HashSet<String>,
    /// E as que já disse que recebi, ou que não quero mais aqui.
    pub settled: HashSet<String>,
    /// Deixei o meu cartão nesta ligação, e os que pedi.
    pub(super) carded: bool,
    pub(super) asked_cards: HashMap<PublicKey, Instant>,
    tickets: u64,
    /// O caminho até ele, se estiver no computador de alguém.
    pub way: Option<Way>,
    /// É daqui, e não ligou.
    pub broken: Option<Broken>,
    /// A pasta em que está.
    pub folder: Option<PathBuf>,
    /// O que o servidor e eu sabíamos dos banidos do programa quando um contou ao outro.
    judged: Option<(String, String)>,
    /// Quando escrevi pela última vez em cada canal, para o modo lento.
    spoke: HashMap<i64, Instant>,
}

/// O que a busca à vista precisa ter.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Sifting {
    pub author: Option<PublicKey>,
    /// Dos últimos tantos dias.
    pub days: Option<u32>,
    pub sort: Option<Sort>,
    /// As imagens deste canal, lado a lado.
    pub gallery: Option<i64>,
}

impl Sifting {
    fn sieve(self, before: Option<i64>) -> Sieve {
        let day = 24 * 3600 * 1000;
        let since =
            self.days.map(|days| crate::journal::now().saturating_sub(u64::from(days) * day));
        let Self { author, sort, gallery, .. } = self;
        Sieve { author, since, sort, channel: gallery, before }
    }
}

/// A segunda verificação sendo ligada.
pub struct Guarding {
    pub guard: Guard,
    pub picture: iced::widget::qr_code::Data,
}

#[derive(Default)]
pub struct Hubs {
    /// Na mesma ordem da lista salva.
    pub lives: Vec<Live>,
    /// O espaço escolhido para um servidor que vai começar aqui, em GB.
    pub host_space: Option<u64>,
    pub glimpses: super::glimpses::Glimpses,
    pub justice: super::justice::Justice,
    pub page: Option<HubPage>,
    /// A lista de amigos no lugar da de membros.
    pub friends: bool,
    pub dialog: Option<HubDialog>,
    /// O comando que espera um sim.
    pub order: Option<Ask>,
    pub going: Option<Going>,
    /// Quando saí de um canal de voz por este dispositivo.
    pub left: Option<Instant>,
    pub name: String,
    pub address: String,
    pub code: String,
    /// O campo dele está à vista.
    pub asks_code: bool,
    pub search: String,
    /// O campo de busca da conversa está aberto.
    pub searches: bool,
    /// O que se procura entre os canais e entre os membros. `None` com o campo fechado.
    pub seek_room: Option<String>,
    pub seek_member: Option<String>,
    /// A lista de membros está escondida.
    pub hides_members: bool,
    /// As partes recolhidas: as dos membros e a dos canais de texto.
    pub shut_parts: HashSet<String>,
    pub sifting: Sifting,
    pub new_channel: String,
    /// Canal que a pessoa talvez queira apagar.
    pub dropping: Option<i64>,
    pub new_voice: String,
    pub dropping_voice: Option<i64>,
    /// Cargo que talvez se queira apagar.
    pub dropping_grade: Option<i64>,
    pub managing: Managing,
    pub guarding: Option<Guarding>,
    /// O código de seis números que a pessoa está escrevendo.
    pub proof: String,
    /// O servidor com os canais destravados.
    pub arranging: Option<usize>,
    /// A enquete sendo escrita, e o motivo de uma denúncia.
    pub poll: Draft,
    pub reason: String,
    /// As mensagens marcadas nela.
    pub marked: Vec<i64>,
    /// Os contextos que chegaram: o servidor, o número e o que ele juntou.
    pub cases: Vec<(PublicKey, i64, nekoyobu_hub::Evidence)>,
    /// A denúncia aberta em Gerenciar: o servidor, o número e o que foi dito em volta.
    pub context: Option<(PublicKey, i64, Option<nekoyobu_core::cases::Opened>)>,
    pub opening: super::extra::Opening,
    pub jingles: Jingles,
    pub more: More,
    /// As cópias automáticas em andamento, pela chave do servidor, e a que está sendo mudada.
    pub backups: HashMap<String, Kept>,
    pub backup: SavedBackup,
    /// Quando copiei o código dele.
    pub backup_copied: Option<Instant>,
    /// Como está o do servidor à vista.
    pub backup_status: Option<nekoyobu_server::backup::Status>,
    pub restoring: Restoring,
    /// O PIN que se digita, e o canal de voz em que se entra com ele.
    pub pin: String,
    pub entering: Option<(usize, i64)>,
    /// Quem foi escolhido para ver um canal.
    pub some: Vec<PublicKey>,
    pub new_category: String,
    pub category_name: String,
    pub new_grade: String,
    pub grade_name: String,
    /// Os que estão ligados aqui, pela chave.
    pub hosted: HashMap<String, Hosted>,
    /// Os que não ligaram, e por quê.
    pub broken: HashMap<String, Broken>,
    /// A pasta oferecida para o servidor à vista.
    pub folder: Option<PathBuf>,
    /// Parado enquanto os dados mudam de pasta.
    pub moving: Option<String>,
    /// Pelo código.
    pub tunnels: HashMap<String, Tunnel>,
}

impl Hubs {
    pub fn line(&self, key: PublicKey) -> Option<(Option<&Room>, &Snapshot)> {
        let live = self.lives.iter().find(|live| live.state.key == Some(key))?;
        Some((None, &live.shelf.snapshot))
    }

    /// Algo está indo, vindo ou tocando.
    pub fn is_busy(&self) -> bool {
        self.lives
            .iter()
            .any(|live| live.sending.is_some() || live.talk.is_busy() || live.shelf.is_busy())
    }
}

impl Live {
    /// Conta ao servidor como apareço, se mudou.
    pub fn set_mood(&self, mood: Mood) {
        if let Some(client) = &self.client {
            client.set_mood(mood);
        }
    }

    /// O que sei de quem a equipe do Nekoyobu baniu vai para o servidor, e o que ele sabe vem. Uma vez para cada novidade.
    pub fn tell_justice(&mut self, medals: &nekoyobu_network::Medals) {
        let theirs = self.state.rules.as_ref().and_then(|it| it.justice.clone());
        let Some(theirs) = theirs.filter(|_| self.state.phase == Phase::Open) else { return };
        let now = (theirs, medals.justice_mark());
        if now.0 == now.1 || self.judged.as_ref() == Some(&now) {
            return;
        }
        self.ask(Ask::Judged);
        for news in medals.justice() {
            self.ask(Ask::Justice(Box::new(news)));
        }
        self.judged = Some(now);
    }

    /// Ele junta o contexto de uma denúncia. Desde a 0.38.0.
    pub fn has_cases(&self) -> bool {
        self.state.rules.as_ref().is_some_and(|it| it.justice.is_some())
    }

    /// O servidor entende os filtros da busca.
    pub const fn sifts(&self) -> bool {
        self.state.my_letters.is_some()
    }

    /// Volta da busca para a conversa.
    pub fn stop_search(&mut self) {
        self.state.found = None;
        if let Some(client) = &self.client {
            client.forget_found();
        }
    }

    /// Os computadores da minha conta mudaram.
    pub fn set_linked(&self, linked: Option<std::sync::Arc<nekoyobu_network::Linked>>) {
        if let Some(client) = &self.client {
            client.set_linked(linked);
        }
    }

    pub fn set_name(&self, name: &str) {
        if let Some(client) = &self.client {
            client.set_name(name);
        }
    }

    /// Manda o meu perfil aos meus outros computadores.
    pub fn keep(&self, likeness: Likeness) {
        if let Some(client) = &self.client {
            client.keep(likeness);
        }
    }

    /// Já apareço como no perfil mais novo que ele tem.
    pub fn catch_up(&self, at: u64) {
        if let Some(client) = &self.client {
            client.catch_up(at);
        }
    }

    /// E a frase do meu perfil.
    pub fn set_phrase(&self, phrase: &str) {
        if let Some(client) = &self.client {
            client.set_phrase(phrase);
        }
    }

    /// Uma mensagem à vista, na conversa ou no que a busca achou.
    pub fn said(&self, id: i64) -> Option<&Said> {
        self.visible().iter().find(|said| said.id == id)
    }

    fn rewrite(&mut self, id: i64) -> bool {
        self.stop_rewriting();
        self.replying = None;
        let Some(said) = self.said(id) else { return false };
        let (channel, text) = (said.post.channel, said.text().to_owned());
        let kept = self.talk.chat.draft.take();
        self.talk.chat.draft.set(&text);
        self.rewriting = Some(Rewrite { id, channel, kept });
        true
    }

    #[cfg(test)]
    pub fn rewrite_for_photo(&mut self, id: i64) {
        assert!(self.rewrite(id));
    }

    /// Falso se não havia nenhuma.
    pub(super) fn stop_rewriting(&mut self) -> bool {
        let Some(rewrite) = self.rewriting.take() else { return false };
        self.talk.chat.draft.set(&rewrite.kept);
        true
    }

    /// Estou nele, e não sou o dono: dá para sair.
    pub fn is_guest(&self) -> bool {
        self.state.phase == Phase::Open && self.state.role != Role::Owner
    }

    pub(super) fn ask(&self, ask: Ask) {
        if let Some(client) = &self.client {
            client.ask(ask);
        }
    }

    /// O servidor guarda cartões, desde a 0.32.0.
    pub(super) fn has_cards(&self) -> bool {
        self.state.rules.as_ref().is_some_and(|it| it.radio_rules.is_some())
    }

    /// Para outra thread mandar por aqui.
    pub(super) fn messenger(&self) -> Option<impl Fn(Ask) + Send + 'static> {
        self.client.as_ref().map(nekoyobu_hub::Client::messenger)
    }

    /// Uma mensagem de um bot na conversa de um canal de voz, como o nome da música que começou: aparece,
    /// e não avisa ninguém.
    fn is_chatter(&self, channel: i64, author: PublicKey) -> bool {
        let mut talks = self.state.voices.iter().filter_map(|it| it.talk.as_ref());
        talks.any(|it| it.id == channel) && self.state.is_bot(author)
    }

    /// Quantas mensagens há por ler neste canal, sem as minhas e as de quem silenciei. Um canal
    /// silenciado não conta.
    pub fn unread_in(
        &self,
        saved: &SavedServer,
        channel: &Channel,
        (me, quiet): (Option<PublicKey>, &HashSet<PublicKey>),
    ) -> usize {
        let seen = saved.seen.get(&channel.id.to_string()).copied().unwrap_or(0);
        if channel.last <= seen || saved.is_quiet(channel.id) {
            return 0;
        }
        // Por um instante, ou em um canal trancado, só se sabe que há algo novo.
        let Some(pages) = self.state.pages.get(&channel.id).filter(|it| it.ready) else {
            return 1;
        };
        let new = pages.all.iter().filter(|said| said.id > seen);
        let is_quiet = |it: PublicKey| quiet.contains(&it) || self.is_chatter(channel.id, it);
        let count = new.filter(|it| Some(it.author) != me && !is_quiet(it.author)).count();
        let range = pages.unread_before(seen);
        let older = self.state.counted.get(&channel.id);
        let older = older.filter(|(after, before, _)| Some((*after, *before)) == range);
        count + older.map_or(0, |(.., count)| *count as usize)
    }

    /// Em todos os canais de texto.
    pub fn unread(
        &self,
        saved: &SavedServer,
        who: (Option<PublicKey>, &HashSet<PublicKey>),
    ) -> usize {
        self.state.channels.iter().map(|it| self.unread_in(saved, it, who)).sum()
    }

    /// O nome de um canal de texto, ou da conversa de um canal de voz.
    pub fn channel_name(&self, id: i64) -> Option<String> {
        let voices = || self.state.voices.iter();
        let talk = voices().find(|it| it.talk.as_ref().is_some_and(|talk| talk.id == id));
        let text = self.state.channels.iter().find(|it| it.id == id);
        text.map(|it| format!("# {}", it.name)).or_else(|| Some(talk?.name.clone()))
    }

    /// Quantas vezes me marcaram neste canal desde que o li. Quem silenciei não conta.
    pub fn marks(
        &self,
        saved: &SavedServer,
        channel: i64,
        me: Option<PublicKey>,
        quiet: &HashSet<PublicKey>,
    ) -> usize {
        let seen = saved.seen.get(&channel.to_string()).copied().unwrap_or(0);
        let pages = self.state.pages.get(&channel);
        let new = pages.into_iter().flat_map(|it| it.all.iter().rev());
        let new = new.take_while(|said| said.id > seen);
        let new = new.filter(|said| Some(said.author) != me && !quiet.contains(&said.author));
        new.filter(|said| {
            me.is_some_and(|me| {
                mention::is_for(said, (&self.state.members, &self.state.grades), me)
            })
        })
        .count()
    }
}

/// Grava a pasta e a mostra.
/// Com `data`, vai junto tudo o que o servidor já guardou.
fn write_kit(folder: &Path, setup: &Setup, data: Option<&Path>) -> std::io::Result<()> {
    let compose = write_kit_files(folder, setup, data)?;
    nekoyobu_window::reveal(&compose);
    Ok(())
}

fn write_kit_files(folder: &Path, setup: &Setup, data: Option<&Path>) -> std::io::Result<PathBuf> {
    // Um nome que serve em qualquer sistema.
    let folder = folder.join(clean_file_name(&format!("Servidor {}", setup.name)));
    let place = folder.join("data");
    // Misturar com o que já está ali poderia trocar um servidor por outro.
    if data.is_some() && place.join("servidor.db").exists() {
        return Err(std::io::ErrorKind::AlreadyExists.into());
    }
    if let Some(data) = data {
        copy_data(data, &place).map_err(std::io::Error::other)?;
    }
    setup.write(&place)?;
    std::fs::write(folder.join("compose.yml"), COMPOSE)?;
    // O Bloco de Notas antigo só separa as linhas assim.
    std::fs::write(folder.join("LEIA-ME.txt"), READ_ME.replace('\n', "\r\n"))?;
    for (name, script) in UPDATE_SH {
        std::fs::write(folder.join(name), script)?;
    }
    std::fs::write(folder.join("instalar.sh"), INSTALL_SH)?;
    std::fs::write(folder.join("atualizar.bat"), UPDATE_BAT.replace('\n', "\r\n"))?;
    Ok(folder.join("compose.yml"))
}

impl App {
    /// O servidor com a conversa do canal de voz aberta ao lado da chamada.
    fn voice_chat(&self) -> Option<usize> {
        let is_open = self.side == Some(Side::Chat) && self.is_call_large() && self.tab.is_none();
        let (index, talk, _) = self.home().voice_talk().filter(|_| is_open)?;
        (self.hubs.lives[index].channel == Some(talk.id)).then_some(index)
    }

    /// O servidor à vista.
    pub(super) fn shown(&self) -> Option<usize> {
        let Some(page) = self.hubs.page else { return self.voice_chat() };
        match page {
            HubPage::Talk(index) | HubPage::Manage(index) => {
                Some(index).filter(|index| *index < self.hubs.lives.len())
            }
        }
    }

    /// A conversa à vista, mesmo com outro programa na frente.
    pub(super) fn visible_hub(&self) -> Option<usize> {
        if let Some(index) = self.voice_chat() {
            return Some(index);
        }
        let Some(HubPage::Talk(index)) = self.hubs.page else { return None };
        Some(index).filter(|index| self.is_hub_shown() && *index < self.hubs.lives.len())
    }

    fn is_talk_shown(&self, index: usize) -> bool {
        self.visible_hub() == Some(index) && self.focused
    }

    /// Liga-se aos servidores da lista que ainda não têm ligação, e ouve os que têm.
    pub(super) fn follow_hubs(&mut self) {
        if self.settings.interface.terms < super::TERMS {
            return;
        }
        let (count, mood) = (self.settings.servers.len(), self.mood());
        self.hubs.lives.resize_with(count, Live::default);
        let name = clean_name(&self.settings.interface.nickname);
        if !name.is_empty() {
            self.follow_hosting();
            self.follow_backups();
        }
        for index in 0..count {
            let (saved, place) = (&self.settings.servers[index], self.place_of(index));
            let way = self.way_of(saved);
            let broken = self.hubs.broken.get(&saved.key).copied();
            let folder = || saved.folder.clone().or_else(|| self.hosting_folder(saved));
            let folder = saved.here.then(folder).flatten();
            let me = self.hubs.lives[index].client.is_none().then(|| self.my_key()).flatten();
            let live = &mut self.hubs.lives[index];
            (live.way, live.broken, live.folder) = (way, broken, folder);
            let (None, Some(address)) = (&live.client, place) else { continue };
            let phrase = clean_phrase(&self.settings.interface.phrase);
            let look = self.settings.interface.look_at;
            let me = me.map(|me| me.in_mood(mood).with_phrase(&phrase).looking(look));
            // Entre dispositivos vinculados, um servidor de antes da 0.34 tiraria um para pôr o outro.
            let session = if self.computers.has_others() { "" } else { self.session.as_str() };
            let me = me.map(|me| me.in_session(session));
            if let Some(me) = me.filter(|_| !name.is_empty()) {
                let code = Some(std::mem::take(&mut self.hubs.code)).filter(|it| !it.is_empty());
                let known = saved.key.parse().ok();
                live.client = Some(Client::open(address, me, name.clone(), known, code));
            }
        }
        let mut has_changed = false;
        for index in 0..count {
            has_changed |= self.follow_hub(index);
        }
        self.drop_stale_dialog();
        has_changed |= self.join_twins();
        self.follow_doors();
        let mut all = self.hubs.lives.iter();
        if let Some(roster) = all.find_map(|live| live.state.unlinked.clone()) {
            self.heard_unlinked(&roster);
        }
        if has_changed {
            self.persist();
        }
    }

    /// Quem hospeda trocou de domínio, e a pessoa entrou pelo novo: é o mesmo servidor, com a mesma
    /// chave. Continua um só na lista, no lugar de antes e com o endereço que acabou de funcionar.
    fn join_twins(&mut self) -> bool {
        let servers = &mut self.settings.servers;
        let twins = (1..servers.len()).rev().find_map(|new| {
            let is_open = self.hubs.lives[new].state.phase == Phase::Open;
            let key = Some(&servers[new].key).filter(|key| is_open && !key.is_empty())?;
            Some((servers[..new].iter().position(|server| server.key == *key)?, new))
        });
        let Some((old, new)) = twins else { return false };
        servers[old].address = servers.remove(new).address;
        self.hubs.lives[old] = self.hubs.lives.remove(new);
        let moved = |index| match index {
            index if index == new => old,
            index if index > new => index - 1,
            index => index,
        };
        self.hubs.page = self.hubs.page.map(|page| match page {
            HubPage::Talk(index) => HubPage::Talk(moved(index)),
            HubPage::Manage(index) => HubPage::Manage(moved(index)),
        });
        true
    }

    /// Verdadeiro quando há algo novo para salvar.
    fn follow_hub(&mut self, index: usize) -> bool {
        let is_shown = self.is_talk_shown(index);
        let live = &mut self.hubs.lives[index];
        let Some(client) = &live.client else { return false };
        client.refresh(&mut live.state);
        let events: Vec<_> = std::iter::from_fn(|| client.poll()).collect();
        // Um canal que não abri não está em `pages`: os comandos dele só passam por aqui.
        if let Some(key) = live.state.key.filter(|_| self.voice.is_some()) {
            let orders = events.iter().filter_map(|it| match it {
                Event::Said(said) if said.post.text.starts_with('!') => {
                    Some((key, (&**said).into()))
                }
                _ => None,
            });
            self.radio_inbox.extend(orders);
        }
        let saved = &mut self.settings.servers[index];
        let before = saved.clone();
        if !live.state.server.is_empty() {
            saved.name.clone_from(&live.state.server);
        }
        if let Some(key) = live.state.key.filter(|_| live.state.phase == Phase::Open) {
            saved.key = key.to_string();
        }
        let talks = || live.state.voices.iter().filter_map(|voice| voice.talk.as_ref());
        let ids = || live.state.channels.iter().chain(talks()).map(|channel| channel.id);
        if live.channel.is_none_or(|id| ids().all(|known| known != id)) {
            // De preferência um que esteja aberto.
            let is_open =
                |id: &i64| live.state.channel(*id).is_some_and(|it| it.locked != Some(true));
            live.channel = ids().find(is_open).or_else(|| ids().next());
        }
        // As escolhidas para apagar que ainda estão à vista. Em outro canal, nenhuma.
        if let Some(picked) = &mut live.picked {
            let page = live.channel.and_then(|id| live.state.pages.get(&id));
            let is_here = |id: &i64| page.is_some_and(|it| it.all.iter().any(|it| it.id == *id));
            let count = picked.len();
            picked.retain(is_here);
            if picked.is_empty() && count > 0 {
                live.picked = None;
            }
        }
        // Em outro canal, ou apagada por alguém, não há mais o que mudar.
        let mut over = false;
        if let Some(rewrite) = &live.rewriting {
            let pages = live.state.pages.get(&rewrite.channel);
            let is_gone = |it: &Pages| it.ready && it.all.iter().all(|it| it.id != rewrite.id);
            if live.channel != Some(rewrite.channel) || pages.is_some_and(is_gone) {
                over = true;
            }
        }
        nekoyobu_core::reads::forget_gone(&live.state, &mut saved.seen);
        // Um canal que trancou pede as mensagens de novo quando abrir.
        let is_locked = |id: i64| live.state.channel(id).is_some_and(|it| it.locked == Some(true));
        let locked: Vec<_> = live.opened.iter().copied().filter(|id| is_locked(*id)).collect();
        let shown = live.channel.filter(|id| is_shown && !is_locked(*id));
        live.opened.retain(|id| !locked.contains(id));
        if let Some(id) = shown.filter(|_| live.state.phase == Phase::Open) {
            if !live.opened.contains(&id) {
                live.ask(Ask::History { channel: id, before: None });
                live.opened.push(id);
            }
            let last = live.state.channel(id).map_or(0, |it| it.last);
            if saved.seen.get(&id.to_string()).copied().unwrap_or(0) < last {
                saved.seen.insert(id.to_string(), last);
            }
        }
        if let Some(ask) = live.reads.follow(&live.state, &mut saved.seen) {
            live.ask(ask);
        }
        // Do que falta ler, para saber se me marcaram enquanto eu estava fora.
        if live.state.phase == Phase::Open {
            let seen = |id: i64| saved.seen.get(&id.to_string()).copied().unwrap_or(0);
            // E quantas são, também na conversa dos canais de voz.
            let talks = live.state.voices.iter().filter_map(|voice| voice.talk.as_ref());
            let talks = talks.filter(|it| it.locked != Some(true));
            let all = live.state.channels.iter().chain(talks);
            let new = all.filter(|it| it.last > seen(it.id));
            let new = new.map(|it| it.id).filter(|id| !live.opened.contains(id));
            for id in new.take(1).collect::<Vec<_>>() {
                live.ask(Ask::History { channel: id, before: None });
                live.opened.push(id);
            }
            // As que não couberam no que veio, o servidor só conta.
            if version(&live.state.running) >= COUNTS {
                let pages = live.state.pages.iter().filter(|(_, pages)| pages.ready);
                let missing =
                    pages.filter_map(|(id, it)| Some((*id, it.unread_before(seen(*id))?)));
                let missing = missing.filter(|(id, range)| live.asked.get(id) != Some(range));
                for (channel, (after, before)) in missing.collect::<Vec<_>>() {
                    live.ask(Ask::Count { channel, after, before });
                    live.asked.insert(channel, (after, before));
                }
            }
        } else {
            live.asked.clear();
            live.posted.clear();
            live.settled.clear();
        }
        let has_changed = *saved != before;
        if over {
            live.stop_rewriting();
        }
        live.arrange(self.identity.as_ref().map(|identity| identity.key()));
        self.hubs.lives[index].tell_justice(&self.portraits.medals);
        for event in events {
            self.hear_hub(index, &event);
        }
        has_changed
    }

    fn hear_hub(&mut self, index: usize, event: &Event) {
        let t = &self.t().hub;
        let live = &self.hubs.lives[index];
        let key = live.state.key.unwrap_or(PublicKey([0; 32]));
        match event {
            Event::Justice(news) => self.hear_news((**news).clone()),
            Event::Case(id, evidence) => {
                self.hubs.cases.push((key, *id, (**evidence).clone()));
            }
            Event::Said(said) => {
                let channel = said.post.channel;
                let is_shown = self.is_talk_shown(index) && live.channel == Some(channel);
                let is_hushed = self.is_quiet(said.author)
                    || self.blocked.iter().any(|(key, _)| *key == said.author)
                    || self.settings.servers[index].is_quiet(channel);
                if is_shown || is_hushed {
                    return;
                }
                let me = self.identity.as_ref().map(|it| it.key());
                let calls_me = me.is_some_and(|me| {
                    mention::is_for(said, (&live.state.members, &live.state.grades), me)
                });
                if !calls_me && live.is_chatter(channel, said.author) {
                    return;
                }
                let place = live.channel_name(channel).filter(|_| calls_me);
                let answers = said.quoted.as_ref().is_some_and(|it| Some(it.author) == me);
                let words = if answers { t.replied_you } else { t.marked };
                let server = shorten(&live.state.server, 28);
                let words = place
                    .map(|place| format!("{} · {server}", words(&shorten(&said.name, 20), &place)));
                if let Some(title) = &words {
                    let files = said.post.files.iter().map(|file| file.name.as_str());
                    let text = match said.text() {
                        "" => files.collect::<Vec<_>>().join(", "),
                        text => text.to_owned(),
                    };
                    let photo = self.face_for(None, Some(said.author));
                    self.notify_system(title, &text, Lead::Hub(key, Some(channel)), photo);
                }
                self.is_calling |= !self.focused;
                self.shine(glow::Place::Hub(key, Some(channel)));
                self.play(if calls_me { Cue::MessagePrivate } else { Cue::MessageGroup });
                // Ocupado, nada aparece por cima: a marca fica contada ao lado do canal.
                if let Some(words) = words.filter(|_| !self.is_busy()) {
                    self.news = Topic::Message.lead(words, Lead::Hub(key, Some(channel)));
                }
            }
            Event::Knocked(name) => {
                if self.settings.servers[index].is_all_quiet() {
                    return;
                }
                let words = (t.knocked)(name, &live.state.server);
                self.news = Topic::Server.lead(words, Lead::Manage(key, Section::Members));
                self.shine(glow::Place::Hub(key, None));
                self.play(Cue::JoinRequest);
            }
            Event::SpeaksElsewhere => {
                if self.voice_place().is_some_and(|(at, _)| at == index) {
                    self.close_call(false);
                    self.news = Topic::Call.tell(t.speaks_elsewhere);
                }
            }
            Event::Expelled(by) => {
                let words = (t.expelled)(by);
                if self.voice_place().is_some_and(|(at, _)| at == index) {
                    self.close_call(false);
                    self.news = Topic::Server.lead(words, Lead::Hub(key, None));
                }
            }
            Event::Played(id, by) => self.hear_sound(index, *id, *by),
            Event::Proposed(wish) => {
                let me = self.identity.as_ref().map(|it| it.key());
                if wish.waiting.iter().any(|it| Some(it.key) == me) {
                    let words = (t.some_told)(&shorten(&wish.by.name, 24), &wish.place);
                    self.news = Topic::Server.lead(words, Lead::Hub(key, None));
                    self.play(Cue::JoinRequest);
                }
            }
            Event::Reported(_) => {
                let words = (t.reported)(&live.state.server);
                self.news = Topic::Server.lead(words, Lead::Manage(key, Section::Reports));
                self.shine(glow::Place::Hub(key, None));
                self.play(Cue::JoinRequest);
            }
            Event::Carried(channel, by, keep) => self.carried(index, *channel, by, *keep),
            Event::Punished(sentence) => {
                let server = live.state.server.clone();
                self.hubs.justice.unread.push((server, (**sentence).clone()));
                self.play(Cue::JoinRequest);
            }
            // Só um bot pede para ouvir isto.
            Event::Skipped(voice, by) => self.radio_skipped(*voice, *by),
            Event::Changing(change) => self.heard_change(change),
            Event::Radio(voice, why) => self.radio_lent(*voice, *why),
            Event::Whispered(from, data) => self.heard_whisper(*from, data),
            Event::Trouble(trouble) => {
                let most = live.state.limits.map_or(0, |limits| limits.file);
                let is_locked = live.state.phase == Phase::Guarded;
                let words = match trouble {
                    Trouble::Slow(left) => (t.slow_wait)(&crate::ui::staff::span(u64::from(*left))),
                    Trouble::NeedsGuard => t.needs_guard.to_owned(),
                    Trouble::WrongCode => t.wrong_code.to_owned(),
                    Trouble::WrongPin => self.t().profiles.pin_wrong.to_owned(),
                    Trouble::TooFast if is_locked || self.hubs.dialog == Some(HubDialog::Guard) => {
                        t.too_many_codes.to_owned()
                    }
                    Trouble::NotAllowed => t.not_allowed.to_owned(),
                    Trouble::Gone => t.gone.to_owned(),
                    Trouble::TooBig => (t.too_big)(&size(most, self.t())),
                    Trouble::Full => t.full.to_owned(),
                    Trouble::OwnFull => t.own_full.to_owned(),
                    Trouble::TooFast => t.too_fast.to_owned(),
                    Trouble::Broken => t.broken.to_owned(),
                    Trouble::Old => t.their_old.to_owned(),
                    Trouble::Muted => self.t().justice.muted_now.to_owned(),
                    Trouble::Unagreed => self.t().justice.agree_first.to_owned(),
                    Trouble::Fresh => self.t().justice.too_fresh.to_owned(),
                    Trouble::HasRoom => t.room_has.to_owned(),
                };
                self.news = Topic::Trouble.tell(words);
            }
        }
    }

    /// Esquece as ligações: a lista ou quem eu sou mudou.
    pub(super) fn reopen_hubs(&mut self) {
        self.hubs.lives.clear();
        // A conta mudou, e quem bate é outra pessoa.
        self.hubs.tunnels.clear();
    }

    /// Manda, e devolve a assinatura, pela qual a mensagem se acha depois.
    fn say_in_hub(
        &mut self,
        key: PublicKey,
        channel: i64,
        text: String,
        files: Vec<Attached>,
    ) -> Option<String> {
        self.post_in_hub(key, channel, text, files, None)
    }

    pub(super) fn post_in_hub(
        &mut self,
        key: PublicKey,
        channel: i64,
        text: String,
        files: Vec<Attached>,
        poll: Option<Poll>,
    ) -> Option<String> {
        let index = self.hub_index(key)?;
        let me = Key::from_seed(self.seed?)?;
        let live = &mut self.hubs.lives[index];
        live.tickets += 1;
        let ticket = live.tickets;
        let post = Post::write(&me, key, (channel, journal::now()), text, files);
        let post = match poll {
            Some(poll) => post.asking(&me, key, poll),
            None => live.bind(&me, key, post),
        };
        let made = live.shelf.made.lock().unwrap_or_else(PoisonError::into_inner);
        let small = |file: &Attached| made.get(&file.sha256).cloned().unwrap_or_default();
        let smalls = post.files.iter().map(small).collect();
        drop(made);
        let post = post.with_smalls(&me, key, smalls);
        let post = Post { to: live.to_in(channel), ..post };
        let of = post.signature.clone();
        live.spoke.insert(channel, Instant::now());
        live.ask(Ask::Say { ticket, post });
        Some(of)
    }

    /// Os anexos que este servidor aceita. Nas outras conversas, todos.
    pub(super) fn that_fit(&mut self, files: Vec<Attachment>) -> Vec<Attachment> {
        let Some(Other::Hub(key)) = self.talking else { return files };
        let Some(index) = self.hub_index(key) else { return files };
        let most = self.hubs.lives[index].state.limits.map_or(u64::MAX, |limits| limits.file);
        let (fit, big): (Vec<_>, Vec<_>) =
            files.into_iter().partition(|file| (1..=most).contains(&file.size));
        if !big.is_empty() {
            self.hear_hub(index, &Event::Trouble(Trouble::TooBig));
        }
        fit
    }

    pub(super) fn hub(&mut self, message: HubMessage) -> Task<Message> {
        // O que se faz com o servidor à vista.
        let shown = self.shown();
        let ask = |app: &Self, ask: Ask| {
            if let Some(live) = shown.and_then(|index| app.hubs.lives.get(index)) {
                live.ask(ask);
            }
        };
        match message {
            HubMessage::Open(dialog) => {
                let before = std::mem::replace(&mut self.hubs.dialog, dialog);
                self.hubs.pin.clear();
                (self.hubs.folder, self.hubs.asks_code) = (None, false);
                if dialog == Some(HubDialog::Host) {
                    let saved = shown.and_then(|index| self.settings.servers.get(index));
                    // Com a pasta sumida, a certa é a pessoa que sabe.
                    let saved = saved.filter(|it| !self.hubs.broken.contains_key(&it.key));
                    self.hubs.folder = saved.and_then(|saved| self.folder_for(saved, None));
                    self.hubs.host_space = None;
                } else if before != Some(HubDialog::Host) {
                    (self.hubs.name, self.hubs.address) = Default::default();
                    self.hubs.code.clear();
                }
                (self.hubs.guarding, self.hubs.proof) = (None, String::new());
                (self.hubs.dropping, self.hubs.dropping_voice) = (None, None);
                self.hubs.dropping_grade = None;
                self.open_to_change(dialog);
                extra::open(self, dialog);
                more::open(self, dialog);
                super::justice::open(self, dialog);
                backup::open(self, dialog);
                match dialog {
                    Some(HubDialog::Guard) => {
                        self.hubs.guarding = shown.and_then(|index| self.start_guard(index))
                    }
                    Some(HubDialog::Log) => ask(self, Ask::Log { before: None }),
                    Some(HubDialog::NewRoom | HubDialog::NewGrade) => {
                        return iced::widget::operation::focus(crate::ui::manage::NEW);
                    }
                    // Fechar sem dizer que anotou também vale: elas não aparecem de novo.
                    None if before == Some(HubDialog::Guard) => {
                        return self.hub(HubMessage::SpareKept);
                    }
                    _ => {}
                }
            }
            HubMessage::Adult(message) => return self.adult(message),
            HubMessage::Space(limits) => ask(self, Ask::Space(limits)),
            HubMessage::HostSpace(gigas) => self.hubs.host_space = gigas,
            HubMessage::Go(page) => {
                self.hubs.dialog = None;
                // Para ver outra coisa, a chamada dá lugar. Em cima da conversa, só se a pessoa puser.
                if self.call_place == CallPlace::Large {
                    self.call_place = CallPlace::Small;
                }
                self.hubs.page = page;
                if self.circle.is_large {
                    self.close_talk();
                }
                // A conversa do canal de voz é da chamada: na página, volta uma de texto.
                for live in &mut self.hubs.lives {
                    let is_voice = |id: &i64| live.state.voice_of(*id).is_some();
                    live.channel = live.channel.filter(|id| !is_voice(id));
                }
                self.hubs.arranging = self.hubs.arranging.filter(|it| self.shown() == Some(*it));
                (self.hubs.dropping, self.hubs.dropping_voice) = (None, None);
                self.hubs.dropping_grade = None;
                self.hubs.managing.clear();
                (self.hubs.name, self.hubs.search) = Default::default();
                (self.hubs.address, self.hubs.code) = Default::default();
                if let Some(index) = self.shown() {
                    let saved = &self.settings.servers[index];
                    self.hubs.address.clone_from(&saved.address);
                    self.hubs.name.clone_from(&saved.name);
                    self.hubs.lives[index].stop_search();
                }
                self.hubs.sifting = Sifting::default();
            }
            HubMessage::Name(name) => self.hubs.name = name,
            HubMessage::Create => {
                let owner = self.identity.as_ref().map(|identity| identity.key());
                let is_full = self.settings.servers.len() >= SavedServer::MOST;
                let Ok(setup) = Setup::new(&self.hubs.name, owner) else { return Task::none() };
                if is_full || owner.is_none() {
                    return Task::none();
                }
                let key = setup.key().map(|key| key.public().to_string()).unwrap_or_default();
                self.settings.servers.push(SavedServer {
                    name: setup.name.clone(),
                    key,
                    setup: setup.text(),
                    ..SavedServer::default()
                });
                self.hubs.lives.push(Live::default());
                self.persist();
                let index = self.settings.servers.len() - 1;
                // Falta escolher onde ele fica.
                let key = &self.settings.servers[index].key;
                self.hubs.managing.open(key, Section::Overview);
                let there = self.hub(HubMessage::Go(Some(HubPage::Manage(index))));
                return Task::batch([there, self.hub(HubMessage::Open(Some(HubDialog::Host)))]);
            }
            HubMessage::Address(address) => self.hubs.address = address,
            HubMessage::SaveAddress => {
                if let (Some(index), Some(address)) = (shown, read_place(&self.hubs.address)) {
                    let saved = &mut self.settings.servers[index];
                    // Agora ele fica em outro lugar. O que está aqui continua guardado.
                    (saved.address, saved.here) = (address, false);
                    self.hubs.lives[index] = Live::default();
                    self.persist();
                    self.follow_hubs();
                }
            }
            HubMessage::Code(code) => self.hubs.code = code,
            HubMessage::AskCode(on) => {
                self.hubs.asks_code = on;
                self.hubs.code.clear();
            }
            HubMessage::Enter => {
                // O convite pode vir junto do endereço.
                let typed = self.hubs.address.clone();
                let (place, invite) = Invitation::split(&typed);
                let Some(address) = read_place(place) else {
                    return Task::none();
                };
                if let Some(invite) = invite.filter(|_| self.hubs.code.trim().is_empty()) {
                    invite.clone_into(&mut self.hubs.code);
                }
                let servers = &mut self.settings.servers;
                let known = servers.iter().position(|server| server.address == address);
                let index = known.unwrap_or_else(|| {
                    // Até ele contar o nome, vale o endereço.
                    let name = address.clone();
                    servers.push(SavedServer { address, name, ..SavedServer::default() });
                    servers.len() - 1
                });
                self.persist();
                // Já na lista, mas agora com o código de dono: precisa se apresentar de novo.
                if !self.hubs.code.trim().is_empty()
                    && let Some(live) = self.hubs.lives.get_mut(index)
                {
                    *live = Live::default();
                }
                self.follow_hubs();
                return self.hub(HubMessage::Go(Some(HubPage::Talk(index))));
            }
            HubMessage::Export => {
                let setup = shown.and_then(|index| self.setup_of(index));
                let Some(setup) = setup.map(Arc::new) else {
                    return self.hub(HubMessage::Exported(Some(false)));
                };
                let chosen = dialog(self.main, |dialog| dialog.pick_folder());
                return chosen.and_then(move |folder| {
                    let (folder, setup) = (folder.path().to_owned(), setup.clone());
                    Task::done(Message::Hub(HubMessage::ExportTo(folder, setup)))
                });
            }
            HubMessage::ExportTo(folder, setup) => {
                let key = setup.key().map(|key| key.public().to_string());
                let saved = self.settings.servers.iter().find(|it| Some(&it.key) == key.as_ref());
                let data = saved.and_then(|saved| self.hosting_folder(saved));
                let data = data.filter(|data| data.join("servidor.db").exists());
                return in_background(move || write_kit(&folder, &setup, data.as_deref()).is_ok())
                    .map(|done| Message::Hub(HubMessage::Exported(done)));
            }
            HubMessage::ChooseFolder => {
                let chosen = dialog(self.main, |dialog| dialog.pick_folder());
                return chosen.and_then(|folder| {
                    Task::done(Message::Hub(HubMessage::Folder(folder.path().to_owned())))
                });
            }
            HubMessage::Folder(base) => {
                let saved = shown.and_then(|index| self.settings.servers.get(index));
                self.hubs.folder = saved.and_then(|saved| self.folder_for(saved, Some(&base)));
            }
            HubMessage::Host => {
                let saved = shown.and_then(|index| self.settings.servers.get(index));
                let Some(plan) = saved.and_then(|saved| self.plan_move(saved)) else {
                    return Task::none();
                };
                if saved.is_some_and(|saved| saved.folder.is_some()) && !plan.has_data() {
                    // Ali começaria outro, vazio, com o mesmo nome.
                    self.news = Topic::Trouble.tell(self.t().hub.folder_empty);
                    return Task::none();
                }
                (self.hubs.dialog, self.hubs.folder) = (None, None);
                // De um que ainda vai começar, o espaço é o que a pessoa escolheu.
                if let (Some(index), Some(gigas), false) =
                    (shown, self.hubs.host_space.take(), plan.has_data())
                    && let Some(mut setup) = self.setup_of(index)
                {
                    setup.total_gb = gigas;
                    self.settings.servers[index].setup = setup.text();
                    self.persist();
                }
                // Parado, nada se escreve na pasta antiga enquanto ela é copiada.
                self.hubs.hosted.remove(&plan.key);
                self.hubs.moving = Some(plan.key.clone());
                let going = plan.clone();
                return in_background(move || {
                    prepare(&going.folder, &going.code, going.from.as_deref()).is_ok()
                })
                .map(move |done| {
                    Message::Hub(HubMessage::Settled(Box::new(plan.clone()), done == Some(true)))
                });
            }
            HubMessage::Settled(plan, is_ready) => {
                self.hubs.moving = None;
                let mut servers = self.settings.servers.iter();
                let Some(index) = servers.position(|saved| saved.key == plan.key) else {
                    return Task::none();
                };
                if is_ready && self.settle_in(index, &plan) {
                    if shown == Some(index) {
                        self.hubs.address.clone_from(&plan.code);
                    }
                } else {
                    self.news = Topic::Trouble.tell(self.t().hub.host_failed);
                }
                if let Some(live) = self.hubs.lives.get_mut(index) {
                    *live = Live::default();
                }
                self.persist();
                self.follow_hubs();
            }
            HubMessage::StopHosting => {
                if let Some(index) = shown {
                    let is_gone = self.hubs.broken.contains_key(&self.settings.servers[index].key);
                    let saved = &mut self.settings.servers[index];
                    saved.here = false;
                    saved.address.clear();
                    // Quem desiste de achar a pasta pode começar de novo em outra.
                    saved.folder = saved.folder.take().filter(|_| !is_gone);
                    self.hubs.address.clear();
                    self.hubs.lives[index] = Live::default();
                    self.persist();
                    self.follow_hubs();
                }
            }
            HubMessage::ShowFolder => {
                let saved = shown.and_then(|index| self.settings.servers.get(index));
                if let Some(folder) = saved.and_then(|saved| self.hosting_folder(saved)) {
                    nekoyobu_window::reveal(&folder.join(nekoyobu_server::DATABASE));
                }
            }
            HubMessage::CopyCode => {
                let saved = shown.and_then(|index| self.settings.servers.get(index));
                if let Some(code) = saved.and_then(code_of) {
                    self.news = Topic::Done.tell(self.t().hub.code_copied);
                    return iced::clipboard::write(code);
                }
            }
            HubMessage::Exported(done) => {
                let t = &self.t().hub;
                let words = if done == Some(true) { t.exported } else { t.export_failed };
                self.news = Topic::done(done == Some(true)).tell(words);
            }
            HubMessage::Channel(id) => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    live.channel = Some(id);
                    live.picked = None;
                    live.stop_search();
                }
                self.hubs.sifting = Sifting::default();
                self.hubs.pin.clear();
                self.follow_hubs();
            }
            HubMessage::GuardOf(index) => {
                self.close_settings();
                if let Some(saved) = self.settings.servers.get(index) {
                    self.hubs.managing.open(&saved.key, Section::Safety);
                }
                let there = self.hub(HubMessage::Go(Some(HubPage::Manage(index))));
                let open = self.hub(HubMessage::Open(Some(HubDialog::Guard)));
                return Task::batch([there, open]);
            }
            HubMessage::Extra(message) => return self.extra(message),
            HubMessage::Door(message) => return self.door(message),
            HubMessage::More(message) => return self.more(message),
            HubMessage::Justice(message) => return self.justice(message),
            HubMessage::Bot(index, key, on) => {
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Bot { key, on });
                }
            }
            HubMessage::Backup(message) => return self.backup(message),
            HubMessage::Chat(key, message) => return self.write_to(Other::Hub(key), message),
            HubMessage::QuietChannel(index, channel, time) => {
                self.quiet_channel(index, Some(channel), time);
            }
            HubMessage::QuietServer(index, time) => self.quiet_channel(index, None, time),
            HubMessage::Mark(key, who) => {
                let Some(index) = self.hub_index(key) else { return Task::none() };
                let live = &mut self.hubs.lives[index];
                let members = &live.state.members;
                let draft = &live.talk.chat.draft;
                let draft = match who {
                    None => Some(mention::complete_all(draft, self.language.texts().hub.call_all)),
                    Some(who) => {
                        let member = members.iter().find(|member| member.key == who);
                        member.map(|member| mention::complete(draft, member, members))
                    }
                };
                if let Some(draft) = draft {
                    live.talk.chat.write(&draft);
                }
                return iced::widget::operation::focus(FIELD);
            }
            HubMessage::Order(key, name) => {
                if let Some(index) = self.hub_index(key) {
                    self.hubs.lives[index].talk.chat.write(&format!("{name} "));
                }
                return iced::widget::operation::focus(FIELD);
            }
            HubMessage::Wipe(index, key) => self.wipe(index, key),
            HubMessage::Seen(key, id) => {
                if let Some(index) = self.hub_index(key) {
                    self.hubs.lives[index].see(id);
                }
            }
            HubMessage::Uploaded(key, channel, text, files, sent) => {
                let Some(index) = self.hub_index(key) else { return Task::none() };
                self.hubs.lives[index].sending = None;
                if let Some(sent) = sent {
                    let paths = files.into_iter().map(|file| file.path).collect();
                    self.keep_mine(index, &sent, paths);
                    let of = self.say_in_hub(key, channel, text.clone(), sent);
                    return of.map_or_else(Task::none, |of| self.look_for_hub(key, of, &text));
                }
                // Volta tudo ao lugar, para tentar de novo.
                let chat = &mut self.hubs.lives[index].talk.chat;
                chat.files.splice(0..0, files);
                if chat.draft.is_empty() {
                    chat.draft.set(&text);
                }
                self.news = Topic::Trouble.tell(self.t().hub.send_failed);
            }
            HubMessage::Looked(key, ask) => {
                let index = self.hub_index(key);
                if let Some(live) = index.map(|index| &self.hubs.lives[index])
                    && live.state.phase == Phase::Open
                    && has_previews(&live.state.running)
                {
                    live.ask(*ask);
                }
            }
            HubMessage::Older => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get(index))
                    && let Some(channel) = live.channel
                    && let Some(oldest) =
                        live.state.pages.get(&channel).and_then(|it| it.all.first())
                {
                    live.ask(Ask::History { channel, before: Some(oldest.id) });
                }
            }
            HubMessage::Delete(id) => {
                self.hubs.dialog = None;
                ask(self, Ask::Delete { id });
            }
            HubMessage::Pick(id) => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    live.stop_rewriting();
                    let picked = live.picked.get_or_insert_default();
                    if !picked.remove(&id) && picked.len() < MOST_PICKED {
                        picked.insert(id);
                    }
                }
            }
            HubMessage::StopPicking => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    live.picked = None;
                }
            }
            HubMessage::DeletePicked => {
                self.hubs.dialog = None;
                let live = shown.and_then(|index| self.hubs.lives.get_mut(index));
                // Um servidor antigo também entende: é um pedido para cada uma.
                for id in live.and_then(|live| live.picked.take()).into_iter().flatten() {
                    ask(self, Ask::Delete { id });
                }
            }
            HubMessage::Rewrite(id) => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index))
                    && live.rewrite(id)
                {
                    return iced::widget::operation::focus(FIELD);
                }
            }
            HubMessage::StopRewrite => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    live.stop_rewriting();
                }
            }
            HubMessage::ShowEdits(id) => {
                self.hubs.dialog = Some(HubDialog::Edits(id));
                ask(self, Ask::Edits { id });
            }
            HubMessage::Search(text) => {
                self.hubs.search = text;
                // Com um filtro escolhido, a busca continua sem as palavras.
                if self.hubs.search.trim().is_empty() && self.hubs.sifting != Sifting::default() {
                    return self.hub(HubMessage::Find);
                }
                if self.hubs.search.trim().is_empty()
                    && let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index))
                {
                    live.stop_search();
                }
            }
            HubMessage::Find => {
                let text = self.hubs.search.trim().to_owned();
                let sifts = shown.is_some_and(|index| self.hubs.lives[index].sifts());
                if sifts {
                    ask(self, Ask::Sift { text, sieve: self.hubs.sifting.sieve(None) });
                } else if !text.is_empty() {
                    ask(self, Ask::Search { text });
                }
            }
            HubMessage::Sift(sifting) => {
                self.hubs.sifting = sifting;
                return self.hub(HubMessage::Find);
            }
            HubMessage::Gallery => {
                self.hubs.search.clear();
                let gallery = shown.and_then(|index| self.hubs.lives[index].channel);
                let sort = Some(Sort::Picture);
                self.hubs.sifting = Sifting { gallery, sort, ..Sifting::default() };
                return self.hub(HubMessage::Find);
            }
            HubMessage::OlderFound => {
                let found = shown.and_then(|index| self.hubs.lives[index].state.found.as_ref());
                if let Some((text, last)) = found.and_then(|(text, all)| Some((text, all.last()?)))
                {
                    let sieve = self.hubs.sifting.sieve(Some(last.id));
                    let text = text.clone();
                    ask(self, Ask::Sift { text, sieve });
                }
            }
            HubMessage::Searches(true) => {
                self.hubs.searches = true;
                return iced::widget::operation::focus(crate::ui::hubs::SEARCH);
            }
            HubMessage::SeekRoom(text) => {
                let opens = text.is_some() && self.hubs.seek_room.is_none();
                self.hubs.seek_room = text;
                if opens {
                    return iced::widget::operation::focus(crate::ui::hubs::SEEK_ROOM);
                }
            }
            HubMessage::SeekMember(text) => {
                let opens = text.is_some() && self.hubs.seek_member.is_none();
                self.hubs.seek_member = text;
                if opens {
                    return iced::widget::operation::focus(crate::ui::hubs::SEEK_MEMBER);
                }
            }
            HubMessage::HideMembers(on) => self.hubs.hides_members = on,
            HubMessage::ShutPart(part) => {
                if !self.hubs.shut_parts.remove(&part) {
                    self.hubs.shut_parts.insert(part);
                }
            }
            HubMessage::Searches(false) | HubMessage::StopSearch => {
                self.hubs.searches = false;
                self.hubs.search.clear();
                self.hubs.sifting = Sifting::default();
                if let Some(index) = shown {
                    self.hubs.lives[index].stop_search();
                }
            }
            HubMessage::NewChannel(name) => self.hubs.new_channel = name,
            HubMessage::AddChannel => {
                self.hubs.dialog = None;
                let name = std::mem::take(&mut self.hubs.new_channel);
                ask(self, Ask::NewChannel { name });
            }
            HubMessage::AskDrop(id) => self.hubs.dropping = id,
            HubMessage::Drop(id) => {
                (self.hubs.dropping, self.hubs.dialog) = (None, None);
                ask(self, Ask::DropChannel { id });
            }
            HubMessage::React(id, emoji) => self.react(id, &emoji),
            HubMessage::Keep(channel) => ask(self, Ask::ChangeChannel(channel)),
            HubMessage::EnterVoice(id) => {
                if let Some(index) = shown {
                    return self.hub(HubMessage::JoinVoice(index, id));
                }
            }
            HubMessage::JoinVoice(index, id) if self.asks_age(index, id) => {}
            HubMessage::JoinVoice(index, id)
                if self.cautions_voice(index, Message::Hub(HubMessage::JoinVoice(index, id))) => {}
            HubMessage::JoinVoice(index, id) if self.leaves_call_for(index, id) => {
                let voices = &self.hubs.lives[index].state.voices;
                let voice = voices.iter().find(|voice| voice.id == id);
                let name = voice.map(|voice| voice.name.clone());
                self.ask_switch(name, Place::Voice(index, id));
            }
            HubMessage::NewVoice(name) => self.hubs.new_voice = name,
            HubMessage::AddVoice => {
                self.hubs.dialog = None;
                let name = std::mem::take(&mut self.hubs.new_voice);
                ask(self, Ask::NewVoice { name });
            }
            HubMessage::AskDropVoice(id) => self.hubs.dropping_voice = id,
            HubMessage::DropVoice(id) => {
                (self.hubs.dropping_voice, self.hubs.dialog) = (None, None);
                ask(self, Ask::DropVoice { id });
            }
            HubMessage::ChangeVoice { id, name, access } => {
                ask(self, Ask::ChangeVoice { id, name, access });
            }
            HubMessage::Heard(index, id) => {
                if let Some(saved) = self.settings.servers.get_mut(index) {
                    saved.seen.insert(Shout::READ.to_string(), id);
                    self.hubs.lives[index].ask(Ask::Read(vec![(Shout::READ, id)]));
                    self.persist();
                }
            }
            HubMessage::Manage(message) => return self.manage(message),
            HubMessage::NewCategory(name) => self.hubs.new_category = name,
            HubMessage::AddCategory => {
                self.hubs.dialog = None;
                let name = std::mem::take(&mut self.hubs.new_category);
                ask(self, Ask::NewCategory { name });
            }
            HubMessage::CategoryName(name) => self.hubs.category_name = name,
            HubMessage::RenameCategory(id) => {
                let name = self.hubs.category_name.trim().to_owned();
                ask(self, Ask::RenameCategory { id, name });
            }
            HubMessage::DropCategory(id) => {
                self.hubs.dialog = None;
                ask(self, Ask::DropCategory { id });
            }
            HubMessage::MoveCategory(id, before) => ask(self, Ask::MoveCategory { id, before }),
            HubMessage::Place(index, room, category) => {
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Place { room, category });
                }
            }
            HubMessage::Shut(index, id) => {
                let shut = &mut self.settings.servers[index].shut;
                if shut.contains(&id) {
                    shut.retain(|it| *it != id);
                } else {
                    shut.push(id);
                }
                self.persist();
            }
            HubMessage::Fold(index, id) => {
                let folded = &mut self.settings.servers[index].folded;
                if folded.contains(&id) {
                    folded.retain(|it| *it != id);
                } else {
                    folded.push(id);
                }
                self.persist();
            }
            HubMessage::NewGrade(name) => self.hubs.new_grade = name,
            HubMessage::AddGrade => {
                self.hubs.dialog = None;
                let name = std::mem::take(&mut self.hubs.new_grade);
                ask(self, Ask::NewGrade { name });
            }
            HubMessage::GradeName(name) => self.hubs.grade_name = name,
            HubMessage::ChangeGrade(grade) => ask(self, Ask::ChangeGrade(grade)),
            HubMessage::AskDropGrade(id) => self.hubs.dropping_grade = id,
            HubMessage::DropGrade(id) => {
                (self.hubs.dropping_grade, self.hubs.dialog) = (None, None);
                ask(self, Ask::DropGrade { id });
            }
            HubMessage::Grant(key, grades) => ask(self, Ask::Grant { key, grades }),
            HubMessage::ChooseImage => {
                let key = shown.and_then(|index| self.hubs.lives[index].state.key);
                return key.map_or_else(Task::none, |key| self.choose_image(key, None));
            }
            HubMessage::DropImage => ask(self, Ask::Image(None)),
            HubMessage::ChooseSign(index, of) => {
                let key = self.hubs.lives.get(index).and_then(|live| live.state.key);
                return key.map_or_else(Task::none, |key| self.choose_image(key, Some(of)));
            }
            HubMessage::DropSign(index, of) => {
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Sign { of, picture: None });
                }
            }
            HubMessage::Imaged(key, of, Some(face)) => {
                if let Some(index) = self.hub_index(key) {
                    let picture = Some(face);
                    self.hubs.lives[index].ask(match of {
                        Some(of) => Ask::Sign { of, picture },
                        None => Ask::Image(picture),
                    });
                }
            }
            HubMessage::Imaged(_, _, None) => {
                self.news = Topic::Trouble.tell(self.t().hub.send_failed);
            }
            HubMessage::JoinVoice(index, id) if self.is_voice_locked(index, id) => {
                return self.ask_pin(index, id);
            }
            HubMessage::JoinVoice(index, id) => self.enter_voice(index, id),
            HubMessage::Switch => {
                self.hubs.dialog = None;
                match self.hubs.going.take().map(|going| going.to) {
                    Some(Place::Voice(index, id)) if self.is_voice_locked(index, id) => {
                        return self.ask_pin(index, id);
                    }
                    Some(Place::Voice(index, id)) => self.enter_voice(index, id),
                    Some(Place::Room(goal)) => self.go_to(*goal),
                    Some(Place::Friend(key)) => self.ring_friend(key),
                    Some(Place::Answer(key)) => return self.answer_call(key, true),
                    None => {}
                }
            }
            HubMessage::OpenChannel(index, id) => {
                let _ = self.hub(HubMessage::Go(Some(HubPage::Talk(index))));
                return self.hub(HubMessage::Channel(id));
            }
            HubMessage::Unban(key) => ask(self, Ask::Ban { key, on: false }),
            HubMessage::Rename => {
                let name = self.hubs.name.clone();
                ask(self, Ask::RenameServer { name });
            }
            HubMessage::Admit(key, yes) => ask(self, Ask::Admit { key, yes }),
            HubMessage::SetRole(key, role) => ask(self, Ask::SetRole { key, role }),
            HubMessage::Give(key) => {
                self.hubs.dialog = None;
                ask(self, Ask::SetRole { key, role: Role::Owner });
            }
            HubMessage::Approval(on) => {
                ask(self, Ask::Approval(on));
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    live.state.approval = Some(on);
                }
            }
            HubMessage::Shuffle(from, before) => self.shuffle(from, before),
            HubMessage::Arrange(index) => (self.hubs.arranging, self.menu) = (index, None),
            HubMessage::MoveRoom(room, before) => {
                // Já aparece no lugar novo. O que o servidor responder é o que vale.
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get_mut(index)) {
                    let wanted = live.state.move_room(room, before);
                    wanted.into_iter().for_each(|ask| live.ask(ask));
                }
            }
            HubMessage::Carry(index, key, channel) => {
                let is_me = self.identity.as_ref().is_some_and(|it| it.key() == key);
                let live = self.hubs.lives.get(index);
                let is_live = live.is_some_and(|live| {
                    let doing = live.state.voices.iter().map(|voice| voice.doing(key));
                    let shows = doing.into_iter().any(|it| it.screen || it.camera);
                    shows && (is_me || carries_live(&live.state.running))
                });
                if is_live {
                    // Quem leva escolhe se a transmissão continua.
                    self.hubs.dialog = Some(HubDialog::CarryLive(index, key, channel));
                } else {
                    return self.hub(HubMessage::CarryWith(index, key, channel, false));
                }
            }
            HubMessage::CarryWith(index, key, channel, keep) => {
                self.hubs.dialog = None;
                if self.identity.as_ref().is_some_and(|it| it.key() == key) {
                    if self.move_to(index, channel, keep).is_none() {
                        self.enter_voice(index, channel);
                    }
                } else if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Carry { key, channel, keep });
                }
            }
            HubMessage::Expel(index, key) => {
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Expel(key));
                }
            }
            HubMessage::Hush(index, key, voice, on) => {
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Hush { key, voice, on });
                }
            }
            HubMessage::BanFrom(index, key) => {
                self.hubs.dialog = None;
                if let Some(live) = self.hubs.lives.get(index) {
                    live.ask(Ask::Ban { key, on: true });
                }
            }
            HubMessage::OpenVoiceChat(index, voice) => {
                if self.voice_place() == Some((index, voice)) {
                    self.place_call(CallPlace::Large);
                    return self.update(Message::ToggleSide(Side::Chat));
                }
                let live = self.hubs.lives.get(index);
                let voice = live.and_then(|it| it.state.voices.iter().find(|it| it.id == voice));
                if let Some(talk) = voice.and_then(|voice| voice.talk.as_ref()).map(|it| it.id) {
                    return self.hub(HubMessage::OpenChannel(index, talk));
                }
            }
            HubMessage::Friends => self.hubs.friends = !self.hubs.friends,
            HubMessage::Strict(on) => ask(self, Ask::Strict(on)),
            HubMessage::Proof(code) => self.hubs.proof = code,
            HubMessage::Guard(on) => {
                let code = std::mem::take(&mut self.hubs.proof);
                let guard = self.hubs.guarding.as_ref().map(|it| it.guard.to_string());
                match (on, guard, self.identity.as_ref().map(|it| it.key())) {
                    (true, Some(secret), _) => ask(self, Ask::Guard { secret, code }),
                    (false, _, Some(key)) => {
                        ask(self, Ask::Unguard { key, code });
                    }
                    _ => {}
                }
            }
            HubMessage::Unguard(key) => {
                self.hubs.dialog = None;
                ask(self, Ask::Unguard { key, code: String::new() });
            }
            HubMessage::Prove => {
                let code = std::mem::take(&mut self.hubs.proof);
                ask(self, Ask::Code(code));
            }
            HubMessage::SpareKept => {
                self.hubs.dialog = None;
                for client in self.hubs.lives.iter().filter_map(|live| live.client.as_ref()) {
                    client.forget_spare();
                }
            }
            HubMessage::CopySpare => {
                if let Some(live) = shown.and_then(|index| self.hubs.lives.get(index)) {
                    return iced::clipboard::write(live.state.spare.join("\r\n"));
                }
            }
            HubMessage::OlderLog => {
                let live = shown.and_then(|index| self.hubs.lives.get(index));
                let oldest = live.and_then(|live| live.state.log.as_ref()?.0.last());
                if let Some(before) = oldest.map(|record| record.id) {
                    ask(self, Ask::Log { before: Some(before) });
                }
            }
            HubMessage::TooOld => {
                self.news = Topic::Trouble.tell(self.t().hub.too_old);
            }
            HubMessage::Leave { erase } => {
                if let Some(index) = shown {
                    self.leave_hub(index, erase);
                }
            }
            HubMessage::LeaveFrom(index) => {
                self.hubs.dialog = None;
                let is_inside = |live: &Live| live.is_guest();
                match self.hubs.lives.get(index).map(is_inside) {
                    Some(true) => self.leave_hub(index, false),
                    Some(false) => self.drop_hub(index),
                    None => {}
                }
            }
        }
        Task::none()
    }

    /// O que se vai mudar começa como está.
    fn open_to_change(&mut self, dialog: Option<HubDialog>) {
        let live = self.shown().and_then(|index| self.hubs.lives.get(index));
        let Some((live, dialog)) = live.zip(dialog) else { return };
        match dialog {
            HubDialog::Room(of) => self.hubs.managing.plan = live.plan(of),
            HubDialog::NewRoom => {
                self.hubs.new_channel.clear();
                self.hubs.new_voice.clear();
                self.hubs.new_category.clear();
            }
            HubDialog::NewGrade => self.hubs.new_grade.clear(),
            HubDialog::Category(id) => {
                let found = live.state.categories.iter().find(|it| it.id == id);
                self.hubs.category_name = found.map_or_else(String::new, |it| it.name.clone());
            }
            HubDialog::Grade(id) => {
                let found = live.state.grades.iter().find(|it| it.id == id);
                self.hubs.grade_name = found.map_or_else(String::new, |it| it.name.clone());
            }
            _ => {}
        }
    }

    pub(super) fn leave_hub(&mut self, index: usize, erase: bool) {
        self.hubs.dialog = None;
        if let Some(live) = self.hubs.lives.get_mut(index) {
            live.ask(Ask::Leave { erase });
            // Dá tempo de o pedido sair antes de a ligação acabar.
            if let Some(client) = live.client.take() {
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(3));
                    drop(client);
                });
            }
        }
        self.drop_hub(index);
    }

    /// Tira da lista este servidor.
    pub(super) fn drop_hub(&mut self, index: usize) {
        let Some(saved) = self.settings.servers.get(index) else { return };
        // Os dados que ficaram aqui só servem com a chave.
        let folder = self.hosting_folder(saved);
        if let (Some(folder), Some(setup)) = (folder, self.setup_of(index))
            && folder.exists()
            && setup.write(&folder).is_err()
        {
            self.news = Topic::Trouble.tell(self.t().hub.export_failed);
            return;
        }
        // A conversa do canal dele não tem mais de onde vir.
        if self.voice_place().is_some_and(|(at, _)| at == index) {
            self.close_call(false);
        }
        self.settings.servers.remove(index);
        if index < self.hubs.lives.len() {
            self.hubs.lives.remove(index);
        }
        // Os de baixo sobem um lugar, e o que está à vista continua o mesmo.
        let moved = |at: usize| (at != index).then(|| if at > index { at - 1 } else { at });
        self.hubs.page = self.hubs.page.and_then(|page| match page {
            HubPage::Talk(at) => moved(at).map(HubPage::Talk),
            HubPage::Manage(at) => moved(at).map(HubPage::Manage),
        });
        self.hubs.arranging = self.hubs.arranging.and_then(moved);
        self.persist();
    }

    /// A ordem é só minha. Tudo que aponta para um servidor pelo lugar dele muda junto.
    fn shuffle(&mut self, from: usize, before: Option<usize>) {
        let len = self.settings.servers.len();
        if from >= len || before.is_some_and(|before| before > len) {
            return;
        }
        let before = before.unwrap_or(len);
        self.move_hub(from, if before > from { before - 1 } else { before });
        self.persist();
    }

    /// Sem salvar ainda. Os dois lugares existem.
    pub(super) fn move_hub(&mut self, from: usize, to: usize) {
        let len = self.settings.servers.len();
        self.hubs.lives.resize_with(len, Live::default);
        let saved = self.settings.servers.remove(from);
        self.settings.servers.insert(to, saved);
        let live = self.hubs.lives.remove(from);
        self.hubs.lives.insert(to, live);
        let moved = |at: usize| match at {
            at if at == from => to,
            at if from < at && at <= to => at - 1,
            at if to <= at && at < from => at + 1,
            at => at,
        };
        let page = |page: HubPage| match page {
            HubPage::Talk(at) => HubPage::Talk(moved(at)),
            HubPage::Manage(at) => HubPage::Manage(moved(at)),
        };
        self.hubs.page = self.hubs.page.map(page);
        self.hubs.arranging = self.hubs.arranging.map(moved);
        self.trail.shuffle(page);
        self.menu = None;
    }

    fn start_guard(&self, index: usize) -> Option<Guarding> {
        let state = &self.hubs.lives.get(index)?.state;
        state.rules.as_ref().filter(|rules| !rules.guarded)?;
        let guard = Guard::random().ok()?;
        let picture = iced::widget::qr_code::Data::new(guard.link(&state.server)).ok()?;
        Some(Guarding { guard, picture })
    }

    pub(super) fn setup_of(&self, index: usize) -> Option<Setup> {
        let saved = self.settings.servers.get(index)?;
        let mut setup = Setup::parse(&saved.setup).ok()?;
        setup.name.clone_from(&saved.name);
        Some(setup)
    }

    /// Manda o que está escrito. A conversa deste servidor está em `talk` agora.
    /// Manda o texto novo de uma mensagem minha.
    fn send_rewrite(
        &mut self,
        key: PublicKey,
        index: usize,
        rewrite: Rewrite,
        text: String,
    ) -> Task<Message> {
        let live = &mut self.hubs.lives[index];
        let pages = live.state.pages.get(&rewrite.channel);
        let said = pages.and_then(|it| it.all.iter().find(|said| said.id == rewrite.id));
        let Some((said, me)) = said.zip(self.seed.and_then(Key::from_seed)) else {
            return Task::none();
        };
        if text.is_empty() && said.post.files.is_empty() {
            // Vazia, é apagar, que é outra coisa.
            live.rewriting = Some(rewrite);
            return Task::none();
        }
        self.talk.chat.draft.set(&rewrite.kept);
        if text == said.text() {
            return Task::none();
        }
        let of = said.post.signature.clone();
        let has_new_link = preview::first(&text) != preview::first(said.text());
        let edit = Edit::write(&me, (key, &of), journal::now(), text.clone());
        live.ask(Ask::Edit { id: rewrite.id, edit });
        if has_new_link { self.look_for_hub(key, of, &text) } else { Task::none() }
    }

    /// Quem sou, neste computador. O servidor só atende os da lista da conta: toda ligação com ele, a
    /// da conversa ou a de um arquivo, sai daqui.
    pub(super) fn my_key(&self) -> Option<Key> {
        let me = Key::from_seed(self.seed?)?.on_device(&self.device);
        let born = self.settings.born.clone();
        let born = born.map(|(at, signature)| nekoyobu_network::Birth { at, signature });
        Some(me.linked_by(self.computers.linked()).born_at(born))
    }

    /// Quanto falta para eu poder escrever de novo neste canal, no modo lento.
    /// O modo lento ainda não deixa. Avisa quanto falta.
    pub(super) fn is_too_soon(&mut self, index: usize, channel: i64) -> bool {
        let Some(left) = self.slow_left(index, channel) else { return false };
        let words = (self.t().hub.slow_wait)(&crate::ui::staff::span(left));
        self.news = Topic::Trouble.tell(words);
        true
    }

    fn slow_left(&self, index: usize, channel: i64) -> Option<u64> {
        let live = &self.hubs.lives[index];
        let me = self.identity.as_ref().map(|it| it.key());
        let slow = live
            .state
            .channel(channel)?
            .slow
            .filter(|_| !live.state.can(me, nekoyobu_hub::Power::Messages))?;
        let left =
            Duration::from_secs(slow.into()).checked_sub(live.spoke.get(&channel)?.elapsed())?;
        Some(left.as_secs() + 1)
    }

    pub(super) fn send_in_hub(&mut self) -> Task<Message> {
        let Some(Other::Hub(key)) = self.talking else { return Task::none() };
        let Some(index) = self.hub_index(key) else { return Task::none() };
        let place = self.place_of(index);
        let live = &mut self.hubs.lives[index];
        let text = clean_text(&self.talk.chat.draft);
        if let Some(rewrite) = live.rewriting.take_if(|_| live.state.phase == Phase::Open) {
            return self.send_rewrite(key, index, rewrite, text);
        }
        if live.rewriting.is_some() {
            return Task::none();
        }
        let files = &mut self.talk.chat.files;
        let Some(channel) = live.channel else { return Task::none() };
        if live.sending.is_some() || (text.is_empty() && files.is_empty()) {
            return Task::none();
        }
        if files.is_empty() && self.obeys(index, channel, &text) {
            return Task::none();
        }
        // O que foi escrito continua no campo.
        if self.is_too_soon(index, channel) {
            return Task::none();
        }
        let me = self.my_key();
        let (live, files) = (&mut self.hubs.lives[index], &mut self.talk.chat.files);
        if files.is_empty() {
            self.talk.chat.draft.clear();
            let of = self.say_in_hub(key, channel, text.clone(), Vec::new());
            return of.map_or_else(Task::none, |of| self.look_for_hub(key, of, &text));
        }
        let (Some(address), Some(me)) = (place, me) else {
            return Task::none();
        };
        let (files, progress) = (std::mem::take(files), Arc::new(AtomicU32::new(0)));
        self.talk.chat.draft.clear();
        live.sending = Some(progress.clone());
        let going = files.clone();
        let made = live.shelf.made.clone();
        let knows_small = version(&live.state.running) >= Smalls::SINCE;
        in_background(move || {
            let count = going.len();
            let sent = going.iter().enumerate().map(|(at, file)| {
                #[allow(
                    clippy::cast_precision_loss,
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss
                )]
                let step = |part: f32| {
                    let percent = (at as f32 + part) / count as f32 * 100.0;
                    progress.store(percent as u32, Ordering::Relaxed);
                    true
                };
                let place = (&address, &me, key);
                let sent = upload(place, &file.path, file.name.clone(), step).ok()?;
                // Sem a pequena, quem lê espera a inteira, como sempre.
                let small =
                    knows_small.then(|| crate::pictures::small(&file.path, Smalls::MOST)).flatten();
                if let Some(hash) = small.and_then(|small| upload_bytes(place, &small).ok()) {
                    let mut made = made.lock().unwrap_or_else(PoisonError::into_inner);
                    made.insert(sent.sha256.clone(), hash);
                }
                Some(sent)
            });
            sent.collect::<Option<Vec<_>>>()
        })
        .map(move |sent| {
            let (text, files) = (text.clone(), files.clone());
            Message::Hub(HubMessage::Uploaded(key, channel, text, files, sent.flatten()))
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use nekoyobu_network::TransferState;
    use nekoyobu_server::Server;

    use super::super::tests::{app, until};
    use super::super::{Stage, Which};
    use super::*;
    use crate::pictures::Picture;
    use crate::ui::menu;

    fn chat(app: &mut App, message: ChatMessage) {
        let key = app.hubs.lives[0].state.key.unwrap();
        let _ = app.update(Message::Hub(HubMessage::Chat(key, message)));
    }

    fn say(app: &mut App, text: &str) {
        chat(app, ChatMessage::Draft(text.into()));
        chat(app, ChatMessage::Send);
    }

    fn texts(app: &App) -> Vec<&str> {
        let live = &app.hubs.lives[0];
        let pages = live.channel.and_then(|id| live.state.pages.get(&id));
        pages.map_or_else(Vec::new, |it| it.all.iter().map(|it| it.post.text.as_str()).collect())
    }

    /// Mudar um servidor de lugar leva junto a conversa dele, a página aberta e os passos de voltar.
    #[test]
    fn servers_change_places() {
        let mut app = app("Ana");
        let saved = |name: &str| SavedServer { name: name.into(), ..SavedServer::default() };
        app.settings.servers = ["a", "b", "c", "d"].map(saved).to_vec();
        app.hubs.lives = (0..4).map(|id| Live { channel: Some(id), ..Live::default() }).collect();
        let order = |app: &App| -> String {
            let names = app.settings.servers.iter().map(|it| it.name.as_str());
            // Cada ligação continua com o servidor dela.
            for (saved, live) in app.settings.servers.iter().zip(&app.hubs.lives) {
                assert_eq!(live.channel, "abcd".find(&saved.name).map(|at| at as i64));
            }
            names.collect()
        };
        let shuffle = |app: &mut App, from, before| {
            let _ = app.handle(Message::Hub(HubMessage::Shuffle(from, before)));
            order(app)
        };
        app.hubs.page = Some(HubPage::Talk(0));
        let place = app.place();
        app.hubs.page = Some(HubPage::Manage(1));
        app.track(place, false);
        assert_eq!(shuffle(&mut app, 0, None), "bcda");
        assert_eq!(app.hubs.page, Some(HubPage::Manage(0)));
        assert_eq!(shuffle(&mut app, 3, Some(1)), "bacd");
        assert_eq!(shuffle(&mut app, 0, Some(2)), "abcd");
        assert_eq!(shuffle(&mut app, 3, Some(0)), "dabc");
        assert_eq!(app.hubs.page, Some(HubPage::Manage(2)));
        assert_eq!(shuffle(&mut app, 9, None), "dabc");
        // Voltar leva ao mesmo servidor de antes, onde ele estiver.
        let _ = app.handle(Message::Go(false));
        assert_eq!(app.hubs.page, Some(HubPage::Talk(1)));
    }

    /// Ana cria e hospeda, Leo entra pelo endereço, e os dois conversam.
    #[test]
    fn a_server_is_made_here_and_friends_enter_by_its_address() {
        let hub = |app: &mut App, message| drop(app.handle(Message::Hub(message)));
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        hub(&mut ana, HubMessage::Open(Some(HubDialog::Create)));
        hub(&mut ana, HubMessage::Name("Toca dos gatos".into()));
        hub(&mut ana, HubMessage::Create);
        assert_eq!(ana.hubs.page, Some(HubPage::Manage(0)));

        // A pasta que ela exporta é a que o servidor usa.
        let folder = std::env::temp_dir().join(format!("turma-kit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let data = folder.join("data");
        let setup = Setup { port: 0, ..ana.setup_of(0).unwrap() };
        setup.write(&data).unwrap();
        let read = Setup::read(&data).unwrap();
        assert_eq!(read, setup);
        let server = Server::start(&data, &read, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        assert!(server.code.is_none(), "a dona já vem na configuração");
        let address = format!("127.0.0.1:{}", server.address.port());

        hub(&mut ana, HubMessage::Address("isto não".into()));
        hub(&mut ana, HubMessage::SaveAddress);
        assert!(ana.settings.servers[0].address.is_empty());
        hub(&mut ana, HubMessage::Address(address.clone()));
        hub(&mut ana, HubMessage::SaveAddress);
        hub(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));

        // O campo de convite é só para salas. O endereço tem o lugar dele.
        let _ = leo.update(Message::Pasted(Some(address.clone())));
        assert!(leo.bad_invite);
        hub(&mut leo, HubMessage::Open(Some(HubDialog::Enter)));
        hub(&mut leo, HubMessage::Address("isto não".into()));
        hub(&mut leo, HubMessage::Enter);
        assert!(leo.hubs.dialog.is_some() && leo.hubs.page.is_none());
        assert!(leo.settings.servers.is_empty());
        hub(&mut leo, HubMessage::Address(address));
        hub(&mut leo, HubMessage::Enter);
        until([&mut ana, &mut leo], "Leo esperar", |ana, leo| {
            leo.hubs.lives[0].state.phase == Phase::Waiting
                && ana.hubs.lives[0].state.waiting.len() == 1
        });
        assert!(ana.news.as_ref().is_some_and(|(words, _)| words.contains("Leo")));
        assert_eq!(leo.settings.servers[0].name, "Toca dos gatos");
        let key = ana.hubs.lives[0].state.waiting[0].key;
        hub(&mut ana, HubMessage::Admit(key, true));
        until([&mut ana, &mut leo], "Leo entrar", |ana, leo| {
            [ana, leo].iter().all(|app| {
                app.hubs.lives[0].state.phase == Phase::Open
                    && app.hubs.lives[0].channel.is_some()
                    && app.hubs.lives[0].opened.len() == 1
            })
        });

        say(&mut leo, "cheguei <3");
        until([&mut ana, &mut leo], "a conversa", |ana, leo| {
            texts(ana) == ["cheguei <3"] && texts(leo) == ["cheguei <3"]
        });
        // Lida, porque está à vista. Fora dela, fica por ler.
        let unread = |app: &App| app.home().unread(0, &app.settings.servers[0]);
        assert_eq!(unread(&ana), 0);
        // O botão de voltar do mouse também sai do servidor, e o de avançar volta a ele.
        let _ = ana.handle(Message::Go(false));
        assert_ne!(ana.hubs.page, Some(HubPage::Talk(0)));
        let _ = ana.handle(Message::Go(true));
        assert_eq!(ana.hubs.page, Some(HubPage::Talk(0)));
        hub(&mut ana, HubMessage::Go(None));
        say(&mut leo, "alguém?");
        until([&mut ana, &mut leo], "por ler", |ana, _| unread(ana) == 1);
        // Silenciado, o servidor inteiro deixa de contar e de avisar.
        let _ = ana.update(Message::Hub(HubMessage::QuietServer(0, Some(900))));
        assert_eq!(unread(&ana), 0);
        let _ = ana.update(Message::Hub(HubMessage::QuietServer(0, None)));
        assert_eq!(unread(&ana), 1);
        // A chave só fica com quem criou.
        assert!(leo.settings.servers[0].setup.is_empty());
        assert_eq!(leo.settings.servers[0].key, ana.settings.servers[0].key);
        // Sai pelo menu do primeiro, e o segundo, que está à vista, continua à vista.
        leo.settings.servers.push(SavedServer { name: "Outro".into(), ..SavedServer::default() });
        leo.hubs.lives.push(Live::default());
        leo.hubs.page = Some(HubPage::Manage(1));
        let _ = leo.update(Message::Hub(HubMessage::LeaveFrom(0)));
        assert_eq!(leo.settings.servers.len(), 1);
        assert_eq!((leo.hubs.lives.len(), leo.hubs.page), (1, Some(HubPage::Manage(0))));
        assert_eq!(leo.settings.servers[0].name, "Outro");
        let _ = leo.update(Message::Hub(HubMessage::LeaveFrom(0)));
        assert!(leo.settings.servers.is_empty() && leo.hubs.page.is_none());
        until([&mut ana, &mut leo], "Leo sair", |ana, _| {
            ana.hubs.lives[0].state.members.len() == 1
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Sair pelo cartão do canto não tira ninguém da página em que está. Pela tela da chamada, volta ao servidor.
    #[test]
    fn leaving_a_small_call_stays_on_the_same_page() {
        use super::super::CallPlace;
        let (mut ana, mut leo, server, folder) = toca("sair-no-lugar");
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let mut enter = |ana: &mut App| {
            press(ana, HubMessage::JoinVoice(0, voice));
            until([ana, &mut leo], "entrar", |ana, _| ana.voice_place() == Some((0, voice)));
        };
        enter(&mut ana);
        let _ = ana.update(Message::Leave);
        assert_eq!(ana.hubs.page, Some(HubPage::Talk(0)));
        enter(&mut ana);
        let _ = ana.update(Message::PlaceCall(CallPlace::Small));
        press(&mut ana, HubMessage::Go(None));
        assert!(ana.hubs.page.is_none() && ana.voice_place().is_some());
        let _ = ana.update(Message::Leave);
        assert!(matches!(ana.stage, Stage::Home) && ana.voice_place().is_none());
        assert_eq!(ana.hubs.page, None, "continua no início");
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// O aviso da administração aparece na conversa e na chamada, e quem o dispensa não o vê mais.
    #[test]
    fn the_megaphone_reaches_everyone_until_they_close_it() {
        use super::super::ManageMessage;
        use iced::widget::text_editor::{Action, Edit};
        let (mut ana, mut leo, server, folder) = toca("megafone");
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        let write = |ana: &mut App, words: String| {
            let paste = Action::Edit(Edit::Paste(std::sync::Arc::new(words)));
            press(ana, HubMessage::Manage(ManageMessage::Shout(paste)));
        };
        write(&mut ana, "a".repeat(900));
        assert_eq!(ana.hubs.managing.shout.text().trim().chars().count(), Shout::MOST);
        ana.hubs.managing.shout = iced::widget::text_editor::Content::new();
        write(&mut ana, "Servidor parado às 20h".into());
        press(&mut ana, HubMessage::Manage(ManageMessage::Cry));
        assert!(ana.hubs.managing.shout.text().trim().is_empty());
        let shown = |app: &App| {
            let seen = &app.settings.servers[0].seen;
            app.hubs.lives[0].state.shouted(seen).map(|it| (it.id, it.text.clone()))
        };
        until([&mut ana, &mut leo], "o aviso", |ana, leo| {
            [ana, leo].iter().all(|it| shown(it).is_some_and(|it| it.1.ends_with("20h")))
        });
        let first = shown(&leo).unwrap().0;
        press(&mut leo, HubMessage::Heard(0, first));
        assert!(shown(&leo).is_none() && shown(&ana).is_some());
        // O servidor fica sabendo, para os outros aparelhos dele.
        until([&mut ana, &mut leo], "contar", |_, leo| {
            leo.hubs.lives[0].state.reads.as_ref().is_some_and(|it| it.get(&0) == Some(&first))
        });
        write(&mut ana, "Voltou".into());
        press(&mut ana, HubMessage::Manage(ManageMessage::Cry));
        until([&mut ana, &mut leo], "o seguinte", |_, leo| shown(leo).is_some());
        press(&mut ana, HubMessage::Manage(ManageMessage::Hush));
        until([&mut ana, &mut leo], "tirar", |ana, leo| {
            shown(leo).is_none() && shown(ana).is_none()
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ana cuida do servidor e chama todos de uma vez. Leo, que não cuida, só escreve a palavra.
    #[test]
    fn everyone_is_called_by_who_runs_the_server() {
        let (mut ana, mut leo, server, folder) = toca("todos");
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.channel.and_then(|id| live.state.pages.get(&id)).is_some_and(|it| it.ready)
            })
        });
        let channel = leo.hubs.lives[0].channel.unwrap();
        let key = |app: &App| app.identity.as_ref().unwrap().key();
        let marks = |app: &App| {
            let saved = &app.settings.servers[0];
            app.hubs.lives[0].marks(saved, channel, Some(key(app)), &app.circle.quiet)
        };
        press(&mut ana, HubMessage::Go(None));
        say(&mut leo, "@todos olhem");
        until([&mut ana, &mut leo], "a de Leo", |ana, _| {
            ana.hubs.lives[0].state.pages.get(&channel).is_some_and(|it| it.all.len() == 1)
        });
        assert_eq!(marks(&ana), 0);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(None));
        leo.news = None;
        let server_key = ana.hubs.lives[0].state.key.unwrap();
        chat(&mut ana, ChatMessage::Draft("oi @to".into()));
        press(&mut ana, HubMessage::Mark(server_key, None));
        // No idioma do computador.
        let all = ana.language.texts().hub.call_all;
        assert_eq!(ana.hubs.lives[0].talk.chat.draft, format!("oi @{all} ").as_str());
        chat(&mut ana, ChatMessage::Send);
        until([&mut ana, &mut leo], "a de Ana", |_, leo| marks(leo) == 1 && leo.news.is_some());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Marcado com @, Leo fica sabendo, a não ser que tenha pedido silêncio.
    #[test]
    fn a_mark_calls_whoever_did_not_ask_for_silence() {
        let (mut ana, mut leo, server, folder) = toca("marca");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| !app.hubs.lives[0].opened.is_empty())
                && ana.hubs.lives[0].state.members.len() == 2
        });
        let (a, l) = (ana.identity.as_ref().unwrap().key(), leo.identity.as_ref().unwrap().key());
        let channel = leo.hubs.lives[0].channel.unwrap();
        press(&mut leo, HubMessage::Go(None));
        // Ana escreve o começo do nome e o escolhe na lista.
        let server_key = ana.hubs.lives[0].state.key.unwrap();
        chat(&mut ana, ChatMessage::Draft("oi @le".into()));
        press(&mut ana, HubMessage::Mark(server_key, Some(l)));
        assert_eq!(ana.hubs.lives[0].talk.chat.draft, "oi @Leo ");
        chat(&mut ana, ChatMessage::Send);
        let marks = |leo: &App| {
            let live = &leo.hubs.lives[0];
            live.marks(&leo.settings.servers[0], channel, Some(l), &leo.circle.quiet)
        };
        let heard = |leo: &App| leo.hubs.lives[0].state.channels[0].last;
        until([&mut ana, &mut leo], "a marca", |_, leo| marks(leo) == 1 && leo.news.is_some());
        let words = leo.news.take().unwrap().0;
        assert!(words.contains("Ana") && words.contains("# geral"), "{words}");

        // Sem marca, só fica por ler. Ocupado, a marca conta e nada aparece por cima.
        let mut last = heard(&leo);
        let mut tell = |ana: &mut App, leo: &mut App, text: &str| {
            say(ana, text);
            until([ana, leo], text, |_, leo| heard(leo) > last);
            // O aviso, se houver, vem junto.
            for _ in 0..5 {
                let _ = leo.update(Message::Tick);
            }
            last = heard(leo);
            leo.news.take().is_some()
        };
        assert!(!tell(&mut ana, &mut leo, "e o Leo?") && marks(&leo) == 1);
        let _ = leo.update(Message::Mood(Mood::Busy));
        leo.news = None;
        assert!(!tell(&mut ana, &mut leo, "@leo?") && marks(&leo) == 2);
        let _ = leo.update(Message::Mood(Mood::Online));
        assert!(tell(&mut ana, &mut leo, "@Leo!") && marks(&leo) == 3);

        // Canal silenciado: não avisa nem fica por ler, e a marca continua contada.
        let unread = |leo: &App| leo.home().unread(0, &leo.settings.servers[0]);
        assert_eq!(unread(&leo), 4, "cada mensagem conta, e não o canal");
        press(&mut leo, HubMessage::QuietChannel(0, channel, Some(3600)));
        assert!(!tell(&mut ana, &mut leo, "@Leo, cadê?") && marks(&leo) == 4);
        assert_eq!(unread(&leo), 0);
        press(&mut leo, HubMessage::QuietChannel(0, channel, None));
        assert_eq!(unread(&leo), 5);

        // Ana silenciada, mesmo sem ser amiga: nada dela avisa nem conta.
        assert!(leo.settings.friends.is_empty());
        let quiet = |time| Message::Friends(crate::ui::friends::FriendsMessage::Quiet(a, time));
        let _ = leo.update(quiet(Some(3600)));
        assert!(leo.is_quiet(a) && !tell(&mut ana, &mut leo, "@Leo, oi") && marks(&leo) == 0);
        // O prazo acaba sozinho.
        leo.settings.quiet.insert(a.to_string(), 1);
        leo.follow_quiet();
        assert!(!leo.is_quiet(a) && leo.settings.quiet.is_empty() && marks(&leo) == 5);
        // Lido o canal, não sobra nada.
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "lido", |_, leo| marks(leo) == 0);
        // Marcado enquanto estava fora, sabe ao voltar.
        press(&mut leo, HubMessage::Go(None));
        leo.hubs.lives.clear();
        say(&mut ana, "@Leo, amanhã?");
        until([&mut ana, &mut leo], "voltar", |_, leo| {
            !leo.hubs.lives.is_empty() && marks(leo) == 1
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A pasta do servidor se perde, e ele volta da cópia que ia para a nuvem.
    #[test]
    fn a_lost_server_comes_back_from_the_cloud() {
        let folder = std::env::temp_dir().join(format!("turma-copia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.store = Some(nekoyobu_storage::Store::at(&folder.join("ana")));
        press(&mut ana, HubMessage::Name("Toca".into()));
        press(&mut ana, HubMessage::Create);
        press(&mut ana, HubMessage::Open(Some(HubDialog::Host)));
        let plan = ana.plan_move(&ana.settings.servers[0]).unwrap();
        press(&mut ana, HubMessage::Host);
        prepare(&plan.folder, &plan.code, None).unwrap();
        press(&mut ana, HubMessage::Settled(Box::new(plan.clone()), true));
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "ligar", |ana, _| ana.hubs.lives[0].channel.is_some());
        say(&mut ana, "não me perca");
        until([&mut ana, &mut leo], "salvar", |ana, _| texts(ana).len() == 1);

        let backup = |app: &mut App, it| press(app, HubMessage::Backup(it));
        let cloud = folder.join("OneDrive");
        std::fs::create_dir_all(&cloud).unwrap();
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Backup)));
        backup(&mut ana, BackupMessage::Save);
        assert!(ana.settings.servers[0].backup.is_none(), "sem pasta não há o que ligar");
        backup(&mut ana, BackupMessage::Chosen(cloud.clone()));
        assert!(ana.hubs.backup.locked, "na nuvem, o código não vai junto");
        backup(&mut ana, BackupMessage::Save);
        until([&mut ana, &mut leo], "a primeira cópia", |ana, _| {
            let status = ana.hubs.backup_status.clone().unwrap_or_default();
            assert!(status.trouble.is_none(), "{status:?}");
            status.last.is_some() && !status.is_busy
        });
        let saved = ana.settings.servers[0].backup.clone().unwrap();
        assert_eq!(saved.folder, cloud.join("Backup Toca"));

        ana.hubs.hosted.clear();
        ana.hubs.lives.clear();
        ana.settings.servers.clear();
        std::fs::remove_dir_all(&plan.folder).unwrap();
        press(&mut ana, HubMessage::Open(Some(HubDialog::Restore)));
        backup(&mut ana, BackupMessage::Found(saved.folder.clone()));
        let found = ana.hubs.restoring.clone();
        assert!(!found.is_open && found.copies.len() == 1 && found.code.is_empty());
        let base = ana.store.as_ref().unwrap().folder().unwrap().join("Servers");
        // Fora da janela não há quem rode a tarefa: ela é feita aqui.
        let bring = |code: &str| {
            super::super::backup::bring(&saved.folder, found.picked.unwrap(), code, &base)
        };
        assert!(bring("AAAAA-AAAAA-AAAAA-AAAAA-AAAAA").is_err());
        assert!(std::fs::read_dir(&base).unwrap().next().is_none(), "nada ficou pela metade");
        backup(&mut ana, BackupMessage::Code(saved.code.clone()));
        let done = bring(&saved.code).unwrap();
        backup(&mut ana, BackupMessage::Restored(Some(Box::new(done))));
        assert_eq!(ana.settings.servers[0].name, "Toca");
        assert_eq!(ana.settings.servers[0].backup.as_ref().unwrap().folder, saved.folder);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "voltar", |ana, _| texts(ana) == ["não me perca"]);
        assert_eq!(ana.hubs.lives[0].state.role, Role::Owner);
        drop((ana, leo));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A conta de quem hospeda entra em outro computador: este volta aos perfis, mas o servidor que
    /// está nele continua no ar para os amigos. Outro perfil aqui o desliga.
    #[test]
    fn a_server_stays_up_when_its_owner_goes_to_another_computer() {
        let folder = std::env::temp_dir().join(format!("turma-fica-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.store = Some(nekoyobu_storage::Store::at(&folder.join("ana")));
        press(&mut ana, HubMessage::Name("Toca".into()));
        press(&mut ana, HubMessage::Create);
        press(&mut ana, HubMessage::Folder(folder.join("casa")));
        let plan = ana.plan_move(&ana.settings.servers[0]).unwrap();
        prepare(&plan.folder, &plan.code, None).unwrap();
        press(&mut ana, HubMessage::Settled(Box::new(plan), true));
        until([&mut ana, &mut leo], "abrir aqui", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Open
        });
        ana.computers.elsewhere = true;
        ana.entered = Instant::now().checked_sub(std::time::Duration::from_secs(60)).unwrap();
        let _ = ana.update(Message::Tick);
        assert!(
            ana.gate.is_some() && ana.settings.servers.is_empty() && ana.hubs.hosted.len() == 1
        );
        assert!(ana.hubs.hosted.values().all(|hosted| hosted.port() > 0));
        let port = ana.hubs.hosted.values().next().unwrap().port();
        assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok(), "saiu do ar");
        // Entra outra pessoa neste computador.
        ana.gate = None;
        ana.settings.interface.nickname = "Bia".into();
        ana.settings.interface.terms = crate::app::TERMS;
        let _ = ana.update(Message::Tick);
        assert!(ana.hubs.hosted.is_empty());
        drop((ana, leo));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// O servidor está no computador de Ana. Leo entra na voz dele pelo app do celular, com a mesma conta.
    #[test]
    fn the_phone_talks_in_a_server_at_someones_home() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown, Stage as Place, Standing, Trouble};
        use nekoyobu_mobile::{HubShown, Kind, Room as Channel};
        fn voice_of(hub: &HubShown) -> &Channel {
            let mut all = hub.groups.iter().flat_map(|group| &group.rooms);
            all.find(|room| room.kind == Kind::Voice).unwrap()
        }
        use nekoyobu_storage::{SavedServer, Store};
        nekoyobu_audio::silence();
        let folder = std::env::temp_dir().join(format!("turma-celular-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.store = Some(Store::at(&folder.join("ana")));
        press(&mut ana, HubMessage::Name("Toca".into()));
        press(&mut ana, HubMessage::Create);
        press(&mut ana, HubMessage::Folder(folder.join("casa")));
        let plan = ana.plan_move(&ana.settings.servers[0]).unwrap();
        prepare(&plan.folder, &plan.code, None).unwrap();
        press(&mut ana, HubMessage::Settled(Box::new(plan), true));
        until([&mut ana, &mut leo], "abrir aqui", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Open
                && ana.hubs.hosted.values().all(Hosted::is_reachable)
        });
        let code = ana.settings.servers[0].address.clone();

        // A conta de Leo no celular, com o servidor na lista.
        let seed = leo.seed.unwrap();
        leo.computers.begin(seed);
        let mut there = crate::app::computers::Computers::default();
        there.join(&leo.computers, seed);
        let links = there.links.unwrap();
        let place = folder.join("celular");
        let store = Store::at(&place);
        store.adopt(&PublicKey(seed).to_string()).unwrap();
        store.save_links(Some(&links)).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Leo".into();
        settings.servers = vec![SavedServer { address: code.clone(), ..SavedServer::default() }];
        store.save(&settings).unwrap();
        let phone = std::cell::RefCell::new(Phone::at(leo.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        tap(Tap::Open {
            folder: place.to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        until([&mut ana, &mut leo], "bater", |ana, _| {
            sees(&|it| it.hubs[0].standing == Standing::Waiting)
                && ana.hubs.lives[0].state.waiting.len() == 1
        });
        let his = ana.hubs.lives[0].state.waiting[0].key;
        assert_eq!(his, leo.identity.as_ref().unwrap().key());
        press(&mut ana, HubMessage::Admit(his, true));
        until([&mut ana, &mut leo], "aceito", |ana, _| ana.hubs.lives[0].state.members.len() == 2);
        // Aceito, entraria sozinho na próxima pergunta. Sair da tela e voltar pergunta já.
        tap(Tap::Away { on: true, listens: false });
        assert!(tap(Tap::Look).hubs[0].standing != Standing::Open);
        tap(Tap::Away { on: false, listens: false });
        until([&mut ana, &mut leo], "entrar", |_, _| {
            // Os canais de voz e os membros chegam um instante depois.
            sees(&|it| {
                let hub = &it.hubs[0];
                hub.standing == Standing::Open && hub.groups.len() == 2 && hub.online == 2
            })
        });
        let shown = tap(Tap::Look);
        let hub = &shown.hubs[0];
        assert!(hub.name == "Toca" && hub.is_direct && hub.online == 2, "{hub:?}");

        // Da administração, ele cuida do servidor pelo que escreve no celular.
        let ask = nekoyobu_hub::Ask::SetRole { key: his, role: Role::Admin };
        ana.hubs.lives[0].ask(ask);
        let text = ana.hubs.lives[0].state.channels[0].id;
        let post = |text: &str| {
            let (text, files) = (text.to_owned(), Vec::new());
            tap(Tap::Post { text, files, reply: None }).talk.unwrap()
        };
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        until([&mut ana, &mut leo], "os comandos", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.is_ready && it.orders.len() > 10))
        });
        let wrong = post("/bann @Ana").slip.wrong;
        assert_eq!(wrong.as_deref(), Some("Este comando não existe."));
        assert!(post("/trancar").slip.wrong.is_none());
        let is_shut = |app: &App| {
            app.hubs.lives[0].state.channels[0].mode == Some(nekoyobu_hub::Mode::Notices)
        };
        until([&mut ana, &mut leo], "trancar", |ana, _| {
            tap(Tap::Look);
            is_shut(ana)
        });
        assert!(post("/historico @Ana").slip.about.is_some_and(|it| it.only && it.name == "Ana"));
        until([&mut ana, &mut leo], "o histórico", |_, _| {
            let slip = tap(Tap::Look).talk.unwrap().slip;
            slip.about.is_some_and(|it| !it.is_waiting && it.past.is_empty())
        });
        assert!(tap(Tap::Settle { yes: true }).talk.unwrap().slip.about.is_none());
        // Pelo aviso, com o app fechado, uma mensagem vai, e um comando também.
        tap(Tap::Page { hub: None, text: None });
        tap(Tap::Away { on: true, listens: true });
        let reply = |text: &str| Tap::Reply {
            text: text.into(),
            code: String::new(),
            hub: Some(0),
            channel: Some(ana.hubs.lives[0].state.channels[0].id),
        };
        let (unlock, hello) = (reply("/destrancar"), reply("pelo aviso"));
        tap(unlock);
        tap(hello);
        until([&mut ana, &mut leo], "a resposta", |ana, _| {
            tap(Tap::Look);
            let state = &ana.hubs.lives[0].state;
            let said = state.pages.get(&text).and_then(|it| it.all.last());
            !is_shut(ana) && said.is_some_and(|it| it.author == his && it.text() == "pelo aviso")
        });
        tap(Tap::Away { on: false, listens: false });
        let said = ana.hubs.lives[0].state.pages[&text].all[0].id;
        ana.hubs.lives[0].ask(nekoyobu_hub::Ask::Delete { id: said });
        let ask = nekoyobu_hub::Ask::SetRole { key: his, role: Role::Member };
        ana.hubs.lives[0].ask(ask);
        until([&mut ana, &mut leo], "apagar", |ana, _| {
            tap(Tap::Look);
            ana.hubs.lives[0].state.pages[&text].all.is_empty()
        });

        // Ana já está no canal, e o celular a vê nele antes de entrar.
        let voice = ana.hubs.lives[0].state.voices[0].id;
        assert_eq!(voice_of(hub).id, voice);
        press(&mut ana, HubMessage::JoinVoice(0, voice));
        until([&mut ana, &mut leo], "ver Ana", |_, _| {
            sees(&|it| voice_of(&it.hubs[0]).people.iter().any(|it| it.name == "Ana"))
        });
        tap(Tap::Sit { hub: 0, channel: voice, muted: false, deafened: false });
        until([&mut ana, &mut leo], "falar", |ana, _| {
            let hears = matches!(&ana.stage, crate::app::Stage::Call(call) if
                call.snapshot.people.iter().any(|it| it.connected && it.identity == Some(his)));
            hears
                && sees(&|it| {
                    it.stage == Place::InCall
                        && it.people.iter().any(|it| it.name == "Ana" && it.connected)
                        && voice_of(&it.hubs[0]).is_here
                })
        });
        // O microfone dele aparece fechado na lista de canais de todos.
        tap(Tap::Mute { on: true });
        until([&mut ana, &mut leo], "mudo", |ana, _| {
            tap(Tap::Look);
            ana.hubs.lives[0].state.voices[0].doing(his).muted
        });
        // Fora da tela, a chamada continua.
        tap(Tap::Away { on: true, listens: false });
        let start = Instant::now();
        until([&mut ana, &mut leo], "seguir", |_, _| {
            assert!(sees(&|it| it.stage == Place::InCall));
            start.elapsed() > std::time::Duration::from_secs(2)
        });
        tap(Tap::Away { on: false, listens: false });

        // Leo entra pelo computador: a voz passa para lá, e o celular sai dizendo por quê.
        press(&mut leo, HubMessage::Address(code));
        press(&mut leo, HubMessage::Enter);
        until([&mut ana, &mut leo], "Leo no computador", |_, leo| {
            tap(Tap::Look);
            let state = &leo.hubs.lives[0].state;
            state.phase == Phase::Open && !state.voices.is_empty() && state.members.len() == 2
        });
        // O texto também: o que o celular escreve chega a todos, e o que os outros escrevem chega a ele.
        let text = ana.hubs.lives[0].state.channels[0].id;
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        until([&mut ana, &mut leo], "abrir o canal", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|talk| talk.is_ready && talk.can_write))
        });
        tap(Tap::Post { text: "do **celular**".into(), files: Vec::new(), reply: None });
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "chegar a Ana", |ana, _| {
            tap(Tap::Look);
            texts(ana) == ["do **celular**"]
        });
        say(&mut ana, "recebido");
        until([&mut ana, &mut leo], "a resposta no celular", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|talk| talk.messages.len() == 2))
        });
        let messages = tap(Tap::Look).talk.unwrap().messages;
        let all: Vec<_> = messages.iter().map(|it| (it.is_mine, &*it.name, &*it.text)).collect();
        assert_eq!(all, [(true, "Leo", "do celular"), (false, "Ana", "recebido")]);
        // Lido aqui, não fica por ler. Fechado, o que chega conta.
        assert_eq!(tap(Tap::Look).hubs[0].unread, 0);
        tap(Tap::Page { hub: None, text: None });
        say(&mut ana, "mais uma");
        until([&mut ana, &mut leo], "por ler", |_, _| sees(&|it| it.hubs[0].unread == 1));
        // Com o app fechado, os avisos continuam a chegar. Lida, a mensagem sai deles.
        tap(Tap::Away { on: true, listens: true });
        // No computador dele, em segundo plano, o sistema avisa da menção, e só dela.
        leo.focused = false;
        assert!(leo.noticed.is_none());
        say(&mut ana, "@Leo vem");
        until([&mut ana, &mut leo], "o aviso do sistema", |_, leo| leo.noticed.is_some());
        let (title, words, _) = leo.noticed.take().unwrap();
        assert!(title.starts_with("Ana") && title.contains("geral"), "{title}");
        assert_eq!(words, "@Leo vem");
        until([&mut ana, &mut leo], "a menção", |_, _| {
            sees(&|it| it.alerts.iter().any(|it| it.count == 2))
        });
        let alert = tap(Tap::Look).alerts.remove(0);
        assert_eq!((alert.about, alert.hub), (nekoyobu_mobile::About::Mention, Some(0)));
        assert_eq!((&*alert.text, alert.channel), ("Ana: @Leo vem", Some(text)));
        // Voltar à lista não lê nada. Abrir o canal, sim.
        tap(Tap::Away { on: false, listens: false });
        assert_eq!(tap(Tap::Look).alerts.len(), 1);
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        until([&mut ana, &mut leo], "lido", |_, _| sees(&|it| it.alerts.is_empty()));
        tap(Tap::Page { hub: None, text: None });

        // O que Leo lê no computador deixa de estar por ler no celular.
        say(&mut ana, "para ler no computador");
        until([&mut ana, &mut leo], "por ler no celular", |_, _| sees(&|it| it.alerts.len() == 1));
        leo.focused = true;
        press(&mut leo, HubMessage::OpenChannel(0, text));
        until([&mut ana, &mut leo], "lido no celular", |_, _| sees(&|it| it.alerts.is_empty()));

        // A conversa de um canal de voz, lida, não volta como nova ao abrir o programa outra vez.
        let talk = ana.hubs.lives[0].state.voices[0].talk.as_ref().unwrap().id;
        press(&mut ana, HubMessage::OpenChannel(0, talk));
        say(&mut ana, "na conversa da voz");
        let unread = |app: &App| {
            let (live, saved) = (&app.hubs.lives[0], &app.settings.servers[0]);
            let talk = live.state.channel(talk);
            talk.map_or(0, |talk| live.unread_in(saved, talk, (Some(his), &HashSet::new())))
        };
        until([&mut ana, &mut leo], "chegar a Leo", |_, leo| {
            tap(Tap::Look);
            unread(leo) == 1
        });
        press(&mut leo, HubMessage::OpenChannel(0, talk));
        until([&mut ana, &mut leo], "Leo ler", |_, leo| {
            tap(Tap::Look);
            unread(leo) == 0
        });
        press(&mut leo, HubMessage::Go(None));
        leo.reopen_hubs();
        until([&mut ana, &mut leo], "voltar", |_, leo| {
            tap(Tap::Look);
            let Some(state) = leo.hubs.lives.first().map(|it| &it.state) else { return false };
            assert!(
                state.voices.is_empty() || unread(leo) == 0,
                "voltou como nova: {:?} {:?} {:?} reads {:?}",
                leo.settings.servers[0].seen,
                state.phase,
                state.channel(talk).map(|it| it.last),
                state.reads
            );
            // Até o servidor confirmar que sabe das duas.
            state.reads.as_ref().is_some_and(|reads| reads.len() == 2)
        });
        assert_eq!(leo.settings.servers[0].seen.len(), 2, "{:?}", leo.settings.servers[0].seen);
        // Um computador que nunca viu nada daqui também sabe.
        leo.settings.servers[0].seen.clear();
        leo.reopen_hubs();
        until([&mut ana, &mut leo], "saber pelo servidor", |_, leo| {
            tap(Tap::Look);
            let state = leo.hubs.lives.first().map(|it| &it.state);
            leo.settings.servers[0].seen.len() == 2
                && state.is_some_and(|it| it.voices.iter().any(|it| it.id == voice))
                && unread(leo) == 0
        });

        leo.enter_voice(0, voice);
        assert!(matches!(leo.stage, crate::app::Stage::Call(_)));
        until([&mut ana, &mut leo], "sair do celular", |_, _| {
            sees(&|it| it.stage == Place::Home && it.trouble == Some(Trouble::Elsewhere))
        });
        // Fora da chamada, o celular mostra que a minha voz está lá, por outro dispositivo.
        until([&mut ana, &mut leo], "me ver no canal", |_, _| {
            sees(&|it| {
                let room = voice_of(&it.hubs[0]);
                !room.is_here
                    && room.people.iter().any(|it| it.is_me && it.name == "Leo")
                    && it.elsewhere.as_deref() == Some("voz")
            })
        });
        // E de volta ao celular: o computador sai.
        tap(Tap::Sit { hub: 0, channel: voice, muted: false, deafened: false });
        until([&mut ana, &mut leo], "voltar", |ana, leo| {
            tap(Tap::Look);
            let is_alone = matches!(&ana.stage, crate::app::Stage::Call(call) if
                call.snapshot.people.iter().filter(|it| it.connected).count() == 1);
            is_alone && !matches!(leo.stage, crate::app::Stage::Call(_))
        });
        // Quem entra calado já aparece calado, e ao sair não fica “em outro dispositivo” nem por um instante.
        tap(Tap::Leave);
        assert_eq!(tap(Tap::Look).elsewhere, None);
        assert!(voice_of(&tap(Tap::Look).hubs[0]).people.iter().all(|it| !it.is_me));
        tap(Tap::Sit { hub: 0, channel: voice, muted: true, deafened: false });
        assert!(tap(Tap::Look).muted);
        until([&mut ana, &mut leo], "calado", |ana, _| {
            tap(Tap::Look);
            ana.hubs.lives[0].state.voices[0].doing(his).muted
        });
        tap(Tap::Leave);
        until([&mut ana, &mut leo], "sair", |ana, _| {
            tap(Tap::Look);
            !ana.hubs.lives[0].state.voices[0].people.contains(&his)
        });
        // Fora da tela e de volta: o que se sabia fica à vista, e a conversa aberta vem de novo.
        tap(Tap::Leave);
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        until([&mut ana, &mut leo], "a conversa", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.is_ready))
        });
        let leave = || {
            tap(Tap::Away { on: true, listens: false });
            tap(Tap::Look);
        };
        leave();
        let me = nekoyobu_hub::Key::from_seed(ana.seed.unwrap()).unwrap();
        let server = ana.hubs.lives[0].state.key.unwrap();
        let now = nekoyobu_core::journal::now();
        let post = nekoyobu_hub::Post::write(&me, server, (text, now), "sumiu?".into(), vec![]);
        ana.hubs.lives[0].ask(nekoyobu_hub::Ask::Say { ticket: 900, post });
        tap(Tap::Away { on: false, listens: false });
        assert_eq!(tap(Tap::Look).hubs[0].standing, Standing::Open, "sem piscar");
        until([&mut ana, &mut leo], "o que foi dito enquanto isso", |_, _| {
            sees(&|it| {
                let talk = it.talk.as_ref().unwrap();
                talk.is_ready && talk.messages.iter().any(|it| it.text == "sumiu?")
            })
        });
        // Desligado enquanto o app estava fora: ao voltar, não continua online.
        leave();
        ana.stop_hosting();
        tap(Tap::Away { on: false, listens: false });
        let back = Instant::now();
        until([&mut ana, &mut leo], "deixar de aparecer online", |_, _| {
            sees(&|it| it.hubs[0].standing != Standing::Open && it.hubs[0].online == 0)
        });
        assert!(back.elapsed() < Duration::from_secs(8), "{:?}", back.elapsed());
        assert!(!tap(Tap::Look).hubs[0].groups.is_empty(), "os canais continuam à vista");
        drop((phone, ana, leo));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Ana hospeda no próprio computador, Leo entra pelo código, e depois tudo vai para outro lugar.
    #[test]
    fn a_server_lives_here_and_then_moves_with_everything() {
        let folder = std::env::temp_dir().join(format!("turma-aqui-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        ana.store = Some(nekoyobu_storage::Store::at(&folder.join("ana")));
        press(&mut ana, HubMessage::Name("Toca".into()));
        press(&mut ana, HubMessage::Create);
        press(&mut ana, HubMessage::Open(Some(HubDialog::Host)));
        // Sem escolher, seria junto dos outros dados. Escolhida uma, é dentro dela, com o nome dele.
        let data = ana.store.as_ref().unwrap().folder().unwrap();
        assert_eq!(ana.hubs.folder, Some(data.join("Servers").join("Toca")));
        let settle = |ana: &mut App, base: &Path| {
            press(ana, HubMessage::Folder(base.to_owned()));
            let plan = ana.plan_move(&ana.settings.servers[0]).unwrap();
            press(ana, HubMessage::Host);
            assert!(ana.hubs.dialog.is_none() && ana.hubs.hosted.is_empty());
            prepare(&plan.folder, &plan.code, plan.from.as_deref()).unwrap();
            press(ana, HubMessage::Settled(Box::new(plan), true));
        };
        settle(&mut ana, &folder.join("casa"));
        assert!(folder.join("casa/Toca").join(nekoyobu_server::DATABASE).exists());
        let code = ana.settings.servers[0].address.clone();
        assert_eq!(nekoyobu_network::read_code(&code).as_ref(), Some(&code));
        until([&mut ana, &mut leo], "abrir aqui", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Open
                && ana.hubs.hosted.values().all(Hosted::is_reachable)
        });
        assert_eq!(ana.hubs.lives[0].state.role, Role::Owner);
        assert!(!ana.hubs.lives[0].state.relay);

        // Leo digita o código de qualquer jeito, e espera ser aceito. Ana fica sabendo.
        press(&mut leo, HubMessage::Address(code.to_lowercase().replace('-', " ")));
        press(&mut leo, HubMessage::Enter);
        assert_eq!(leo.settings.servers[0].address, code);
        until([&mut ana, &mut leo], "Leo bater", |ana, leo| {
            leo.hubs.lives[0].way == Some(Way::Waiting)
                && ana.hubs.lives[0].state.waiting.len() == 1
        });
        assert!(leo.hubs.lives[0].client.is_none(), "nada passou ainda");
        let key = ana.hubs.lives[0].state.waiting[0].key;
        press(&mut ana, HubMessage::Admit(key, true));
        until([&mut ana, &mut leo], "aceito", |ana, _| ana.hubs.lives[0].state.members.len() == 2);
        // Aceito, entraria sozinho na próxima pergunta. Aqui, sem esperar por ela.
        leo.reopen_hubs();
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "Leo entrar", |ana, leo| {
            [ana, leo].iter().all(|app| {
                app.hubs.lives[0].state.phase == Phase::Open && !app.hubs.lives[0].opened.is_empty()
            })
        });
        say(&mut leo, "cheguei sem mexer no roteador");
        until([&mut ana, &mut leo], "conversa", |ana, _| texts(ana).len() == 1);

        // Na casa de alguém, a voz vai direto de um ao outro, sem gastar a internet de quem hospeda.
        let voice = leo.hubs.lives[0].state.voices[0].id;
        press(&mut ana, HubMessage::JoinVoice(0, voice));
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        let is_direct = |app: &App| match &app.stage {
            crate::app::Stage::Call(call) => call.snapshot.people.iter().any(|person| {
                person.connected
                    && person.path.is_some_and(|path| path != nekoyobu_network::Path::Relayed)
            }),
            _ => false,
        };
        until([&mut ana, &mut leo], "falar direto", |ana, leo| is_direct(ana) && is_direct(leo));
        let _ = leo.update(Message::Leave);
        let _ = ana.update(Message::Leave);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));

        // Um arquivo passa pelo mesmo caminho.
        let file = folder.join("mapa.zip");
        let content: Vec<u8> = (0..700_000_u32).map(|at| (at * 7 % 251) as u8).collect();
        std::fs::write(&file, &content).unwrap();
        let (address, me) = (leo.place_of(0).unwrap(), leo.my_key().unwrap());
        let server = leo.hubs.lives[0].state.key.unwrap();
        let sent = upload((&address, &me, server), &file, "mapa.zip".into(), |_| true).unwrap();
        let channel = leo.hubs.lives[0].channel.unwrap();
        leo.say_in_hub(server, channel, "o mapa".into(), vec![sent.clone()]);
        until([&mut ana, &mut leo], "arquivo", |ana, _| texts(ana).len() == 2);

        // Muda de pasta, com tudo, e a antiga some. Outra com o mesmo nome não é tocada.
        std::fs::create_dir_all(folder.join("nova/Toca")).unwrap();
        std::fs::write(folder.join("nova/Toca/foto.txt"), "minha").unwrap();
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Host)));
        settle(&mut ana, &folder.join("nova"));
        assert_eq!(ana.settings.servers[0].folder.as_deref(), Some(&*folder.join("nova/Toca 2")));
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "mudar de pasta", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Open && texts(ana).len() == 2
        });
        until([&mut ana, &mut leo], "limpar", |_, _| !folder.join("casa/Toca").exists());
        assert!(folder.join("nova/Toca/foto.txt").exists());
        // Se a pasta sumir, o programa não começa outro servidor vazio no lugar.
        ana.stop_hosting();
        let away = folder.join("guardada");
        until([&mut ana, &mut leo], "soltar", |_, _| {
            std::fs::rename(folder.join("nova/Toca 2"), &away).is_ok()
        });
        ana.hubs.hosted.clear();
        ana.follow_hubs();
        assert_eq!(ana.hubs.lives[0].broken, Some(Broken::Missing));
        assert!(!folder.join("nova/Toca 2").exists());
        // Nem se a pessoa apontar uma pasta em que ele não está.
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Host)));
        assert!(ana.hubs.folder.is_none());
        press(&mut ana, HubMessage::Folder(folder.join("casa")));
        press(&mut ana, HubMessage::Host);
        assert!(ana.hubs.dialog.is_some() && ana.hubs.moving.is_none());
        // Apontada onde está agora, volta como era.
        settle(&mut ana, &away);
        assert_eq!(ana.settings.servers[0].folder.as_ref(), Some(&away));
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "voltar", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Open && texts(ana).len() == 2
        });

        // Vai para outro lugar com tudo, e o daqui continua no ar enquanto isso.
        let setup = ana.setup_of(0).unwrap();
        let data = ana.hosting_folder(&ana.settings.servers[0]).unwrap();
        let kit = write_kit_files(&folder.join("fora"), &setup, Some(&data)).unwrap();
        assert!(write_kit_files(&folder.join("fora"), &setup, Some(&data)).is_err());
        assert_eq!(ana.hubs.lives[0].state.phase, Phase::Open);
        let place = kit.with_file_name("data");
        let read = Setup::read(&place).unwrap();
        assert!(read.relay && read.port == nekoyobu_hub::PORT);
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::StopHosting);
        assert!(ana.hubs.hosted.is_empty() && ana.settings.servers[0].address.is_empty());
        assert!(data.join(nekoyobu_server::DATABASE).exists(), "o daqui não some");
        let new = Setup { port: 0, ..read };
        let new = Server::start(&place, &new, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let address = format!("127.0.0.1:{}", new.address.port());
        press(&mut ana, HubMessage::Address(address.clone()));
        press(&mut ana, HubMessage::SaveAddress);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        assert!(!data.join(Setup::FILE).exists());
        // Leo entra pelo endereço novo, e continua com um servidor só.
        press(&mut leo, HubMessage::Address(address.clone()));
        press(&mut leo, HubMessage::Enter);
        until([&mut ana, &mut leo], "mudança", |ana, leo| {
            leo.settings.servers.len() == 1
                && leo.settings.servers[0].address == address
                && [ana, leo].iter().all(|app| texts(app).len() == 2)
        });
        assert_eq!(ana.hubs.lives[0].state.role, Role::Owner);
        let place = leo.place_of(0).unwrap();
        let back = folder.join("de-volta.zip");
        let me = leo.my_key().unwrap();
        nekoyobu_hub::download((&place, &me, server), &sent, &back, |_| true).unwrap();
        assert!(std::fs::read(back).unwrap() == content);
        press(&mut ana, HubMessage::LeaveFrom(0));
        assert_eq!(Setup::read(&data).unwrap().key, setup.key, "a chave fica com os dados");
        ana.stop_hosting();
        leo.stop_hosting();
        drop((ana, leo, new));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Em um endereço sem servidor, a pessoa fica sabendo, em vez de esperar para sempre.
    #[test]
    fn a_silent_address_is_not_an_endless_wait() {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        press(&mut ana, HubMessage::Name("Toca".into()));
        press(&mut ana, HubMessage::Create);
        press(&mut ana, HubMessage::Address("127.0.0.1:9".into()));
        press(&mut ana, HubMessage::SaveAddress);
        until([&mut ana, &mut leo], "silêncio", |ana, _| ana.hubs.lives[0].state.is_silent);
        assert_eq!(ana.hubs.lives[0].state.phase, Phase::Connecting);
        // O mesmo para o código de quem está com o programa fechado.
        press(&mut leo, HubMessage::Address("ABCD-EFGH-JKLM".into()));
        press(&mut leo, HubMessage::Enter);
        until([&mut ana, &mut leo], "fechado", |_, leo| leo.hubs.lives[0].way == Some(Way::Absent));
    }

    /// O servidor mudou de endereço, e Leo entra pelo novo sem tirar o antigo: na lista fica um só.
    #[test]
    fn a_new_address_does_not_double_the_server() {
        let (ana, mut leo, server, folder) = toca("endereco");
        let new = leo.settings.servers[0].address.clone();
        leo.settings.servers[0].address = "antigo.invalid".into();
        let before = SavedServer { name: "Outro".into(), ..SavedServer::default() };
        leo.settings.servers.insert(0, before);
        leo.reopen_hubs();
        press(&mut leo, HubMessage::Address(new.clone()));
        press(&mut leo, HubMessage::Enter);
        assert_eq!(leo.settings.servers.len(), 3);
        let mut ana = ana;
        until([&mut ana, &mut leo], "juntar", |_, leo| leo.settings.servers.len() == 2);
        assert_eq!(leo.settings.servers[1].address, new);
        assert_eq!(leo.hubs.page, Some(HubPage::Talk(1)));
        assert_eq!((leo.hubs.lives.len(), leo.hubs.lives[1].state.phase), (2, Phase::Open));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Qualquer membro confere o ID de qualquer outro, sem estar em uma chamada com ele.
    #[test]
    fn anyone_checks_the_id_of_anyone() {
        use crate::ui::menu::Item;
        let (ana, mut leo, server, folder) = toca("conferir");
        let [ana_key, leo_key] = [&ana, &leo].map(|app| app.identity.as_ref().unwrap().key());
        let offers = |app: &App, key| {
            let (_, items) = app.member_options(0, key).unwrap();
            items.into_iter().find_map(|item| match item {
                Item::Action(_, Message::Checked(key, on)) => Some((key, on)),
                _ => None,
            })
        };
        assert!(leo.settings.people.is_empty(), "nunca se falaram");
        assert_eq!(offers(&leo, ana_key), Some((ana_key, true)));
        assert_eq!(offers(&leo, leo_key), None, "não em si");
        // Antes, diz que os dois passam a ver o IP um do outro. Desistir deixa como estava.
        let _ = leo.update(Message::Checked(ana_key, true));
        assert_eq!(leo.caution.as_ref().and_then(|it| it.trusts.as_deref()), Some("Ana"));
        let _ = leo.update(Message::Caution(false));
        assert_eq!(offers(&leo, ana_key), Some((ana_key, true)));
        let _ = leo.update(Message::Checked(ana_key, true));
        let _ = leo.update(Message::Caution(true));
        assert!(leo.caution.is_none());
        assert_eq!(offers(&leo, ana_key), Some((ana_key, false)));
        assert_eq!(leo.settings.people[0].name, "Ana");
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Um membro abre a sala dele com PIN e já entra nela. E o que se escreve à administração não vai ao canal.
    #[test]
    fn a_member_opens_a_room_and_staff_notes_stay_apart() {
        let extra = |app: &mut App, message| press(app, HubMessage::Extra(message));
        nekoyobu_audio::silence();
        let (mut ana, mut leo, server, folder) = toca("sala");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        let can = |app: &App| app.home().hub().can_open_room(&app.hubs.lives[0]);
        assert!(!can(&leo), "só depois de a administração deixar");
        extra(&mut ana, ExtraMessage::Rooms(true));
        until([&mut ana, &mut leo], "poder abrir", |_, leo| can(leo));
        press(&mut leo, HubMessage::Open(Some(HubDialog::OpenRoom)));
        extra(&mut leo, ExtraMessage::RoomName("LoL".into()));
        extra(&mut leo, ExtraMessage::RoomPin("12".into()));
        extra(&mut leo, ExtraMessage::OpenRoom);
        assert!(leo.hubs.dialog.is_some(), "um PIN curto demais não vai");
        extra(&mut leo, ExtraMessage::RoomPin("1234".into()));
        extra(&mut leo, ExtraMessage::OpenRoom);
        let him = leo.identity.as_ref().unwrap().key();
        let room = |app: &App| {
            let mut all = app.hubs.lives[0].state.voices.iter();
            all.find(|it| it.host == Some(him)).cloned()
        };
        until([&mut ana, &mut leo], "entrar nela", |ana, _| {
            room(ana).is_some_and(|it| it.name == "LoL" && it.people == [him])
        });
        assert!(!can(&leo), "uma por pessoa");
        let id = room(&leo).unwrap().id;
        let closes = |app: &App| {
            let items = app.home().hub().sign_options(0, Sign::Voice(id)).unwrap().1;
            items.iter().any(|it| {
                let close = |it: &Message| {
                    matches!(it, Message::Hub(HubMessage::Extra(ExtraMessage::CloseRoom(0, at))) if *at == id)
                };
                matches!(it, crate::ui::menu::Item::Danger(_, message) if close(message))
            })
        };
        assert!(closes(&leo) && closes(&ana));
        let _ = leo.update(Message::Leave);
        extra(&mut leo, ExtraMessage::CloseRoom(0, id));
        until([&mut ana, &mut leo], "fechar", |ana, leo| {
            room(ana).is_none() && room(leo).is_none()
        });

        say(&mut ana, "/admin-pin olho no Leo");
        let briefs = |app: &App| app.hubs.lives[0].state.briefs.as_ref().map(Vec::len);
        until([&mut ana, &mut leo], "o lembrete", |ana, _| briefs(ana) == Some(1));
        say(&mut ana, "fim");
        let said = |app: &App| -> Vec<String> {
            let live = &app.hubs.lives[0];
            let pages = live.channel.and_then(|id| live.state.pages.get(&id));
            pages.into_iter().flat_map(|it| &it.all).map(|it| it.text().to_owned()).collect()
        };
        until([&mut ana, &mut leo], "o que é de todos", |_, leo| {
            said(leo).contains(&"fim".into())
        });
        assert!(said(&leo) == ["fim"] && briefs(&leo).is_none());
        let id = ana.hubs.lives[0].state.briefs.as_ref().unwrap()[0].id;
        extra(&mut ana, ExtraMessage::DropBrief(id));
        until([&mut ana, &mut leo], "apagar", |ana, _| briefs(ana) == Some(0));
        drop((ana, leo, server));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Não só quem criou o servidor: quem administra também troca o nome, e o resto do canal fica como está.
    #[test]
    fn an_admin_renames_the_channels() {
        use crate::app::{ManageMessage, Plan};
        let (mut ana, mut leo, server, folder) = toca("renomear");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(Some(HubPage::Manage(0))));
        let key = leo.identity.as_ref().unwrap().key();
        press(&mut ana, HubMessage::SetRole(key, Role::Admin));
        until([&mut ana, &mut leo], "administrar", |_, leo| {
            leo.hubs.lives[0].state.role == Role::Admin
        });
        let state = &leo.hubs.lives[0].state;
        let rooms = [Sign::Text(state.channels[0].id), Sign::Voice(state.voices[0].id)];
        let plan = |app: &App, of| app.hubs.lives[0].plan(of).unwrap();
        let old = rooms.map(|of| plan(&leo, of));
        for (of, name) in rooms.into_iter().zip(["avisos", "  League of Legends "]) {
            press(&mut leo, HubMessage::Open(Some(HubDialog::Room(of))));
            let named: Plan = leo.hubs.managing.plan.as_ref().unwrap().named(name.into());
            press(&mut leo, HubMessage::Manage(ManageMessage::Plan(named)));
            press(&mut leo, HubMessage::Manage(ManageMessage::Save));
            assert!(leo.hubs.dialog.is_none());
        }
        let new = [old[0].named("avisos".into()), old[1].named("League of Legends".into())];
        until([&mut ana, &mut leo], "os nomes", |ana, leo| {
            [ana, leo].iter().all(|app| rooms.map(|of| plan(app, of)) == new)
        });
        drop((ana, leo, server));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// A nova ordem aparece na hora para quem mexeu, e chega aos outros.
    #[test]
    fn a_new_order_of_channels_reaches_everyone() {
        let (mut ana, mut leo, server, folder) = toca("ordem");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut ana, HubMessage::NewChannel("jogos".into()));
        press(&mut ana, HubMessage::AddChannel);
        press(&mut ana, HubMessage::NewVoice("jogos".into()));
        press(&mut ana, HubMessage::AddVoice);
        let order = |app: &App| {
            let state = &app.hubs.lives[0].state;
            let voices = state.voices.iter().map(|it| it.name.clone());
            state.channels.iter().map(|it| it.name.clone()).chain(voices).collect::<Vec<_>>()
        };
        until([&mut ana, &mut leo], "criar", |ana, leo| {
            [ana, leo].iter().all(|it| order(it) == ["geral", "jogos", "voz", "jogos"])
        });
        press(&mut ana, HubMessage::Arrange(Some(0)));
        let state = &ana.hubs.lives[0].state;
        let (first, second) = (state.channels[0].id, state.channels[1].id);
        let voice = state.voices[0].id;
        let (first, second) = (Sign::Text(first), Sign::Text(second));
        press(&mut ana, HubMessage::MoveRoom(second, Some(first)));
        press(&mut ana, HubMessage::MoveRoom(Sign::Voice(voice), None));
        let wanted = ["jogos", "geral", "jogos", "voz"];
        assert_eq!(order(&ana), wanted, "na hora");
        until([&mut ana, &mut leo], "chegar", |ana, leo| {
            [ana, leo].iter().all(|it| order(it) == wanted)
        });
        // O de voz entre os de texto.
        press(&mut ana, HubMessage::MoveRoom(Sign::Voice(voice), Some(first)));
        let line = |app: &App| app.hubs.lives[0].state.line_up();
        let mixed = line(&ana);
        assert_eq!(mixed[..3], [second, Sign::Voice(voice), first]);
        until([&mut ana, &mut leo], "misturar", |ana, leo| {
            [ana, leo].iter().all(|it| line(it) == mixed)
        });
        // Esc trava, sem sair da página. Ir a outro lugar também.
        let _ = ana.escape();
        assert_eq!((ana.hubs.arranging, ana.hubs.page), (None, Some(HubPage::Talk(0))));
        press(&mut ana, HubMessage::Arrange(Some(0)));
        press(&mut ana, HubMessage::Go(None));
        assert_eq!(ana.hubs.arranging, None);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A rádio do teste local, com o Aeri de verdade: só quem pediu recebe, e desligar fecha tudo.
    #[cfg(feature = "aeri")]
    #[test]
    #[ignore = "abre o Aeri e toca baixinho por alguns segundos"]
    fn the_radio_reaches_only_who_asked() {
        use crate::app::{Owner, Stage};
        let (mut ana, mut leo, server, folder) = toca("radio");
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let talk = ana.hubs.lives[0].state.voices[0].talk.clone().unwrap().id;
        let key = ana.hubs.lives[0].state.key.unwrap();
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::JoinVoice(0, voice));
        }
        until([&mut ana, &mut leo], "a chamada", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let Stage::Call(call) = &app.stage else { return false };
                call.snapshot.people.iter().any(|person| person.identity.is_some())
            })
        });
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::OpenVoiceChat(0, voice));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo]
                .iter()
                .all(|app| app.hubs.lives[0].state.pages.get(&talk).is_some_and(|it| it.ready))
        });
        let write = |app: &mut App, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.handle(Message::Hub(HubMessage::Chat(key, message)));
            }
        };
        let said = |app: &App, words: &str| {
            app.hubs.lives[0].talk.chat.lines.iter().any(|line| line.text.contains(words))
        };
        let screen = |app: &App| {
            app.tiles.iter().find_map(|it| match it.owner {
                Owner::Peer(id) => {
                    Some((id, it.screen.as_ref().is_some_and(|it| it.latest().is_some())))
                }
                _ => None,
            })
        };
        write(&mut ana, "!radio");
        write(&mut ana, "!volume 4");
        until([&mut ana, &mut leo], "ligar", |_, leo| said(leo, "Rádio ligada"));
        assert!(leo.station.is_none());
        write(&mut leo, "!tocar https://www.youtube.com/watch?v=jNQXAC9IVRw");
        until([&mut ana, &mut leo], "recusar", |_, leo| said(leo, "ou um link do YouTube Music."));
        let pass = |ana: &mut App, leo: &mut App, seconds| {
            let start = Instant::now();
            until([ana, leo], "um tempo", |_, _| start.elapsed().as_secs_f32() > seconds);
        };
        // Só quem ligou manda. Os outros esperam ela tocar para todos.
        write(&mut leo, "!joingroup");
        until([&mut ana, &mut leo], "não manda", |_, leo| said(leo, "Só quem ligou a rádio"));
        write(&mut leo, "!tocar whistle");
        until([&mut ana, &mut leo], "ainda não", |_, leo| said(leo, "ainda não toca para todos"));
        let music = |app: &App| app.hubs.lives[0].state.musics.first().map(|it| it.0.clone());
        write(&mut ana, "!join");
        write(&mut ana, "!tocar never gonna give you up rick astley");
        until([&mut ana, &mut leo], "tocar", |_, leo| said(leo, "♪ **Never Gonna Give You Up"));
        assert!(music(&leo).is_none() && screen(&leo).is_none(), "só para quem ligou");
        // Para todos, na barra, com o nome do robô.
        write(&mut ana, "!joingroup");
        until([&mut ana, &mut leo], "a barra", |ana, leo| {
            [ana, leo].iter().all(|it| {
                music(it).is_some_and(|it| it.live && it.title.starts_with("Never Gonna"))
            })
        });
        let by = music(&leo).unwrap().by;
        let bot = leo.hubs.lives[0].state.members.iter().find(|it| it.key == by).unwrap();
        assert!(bot.made && bot.name == "Utaneko" && bot.face.is_some());
        until([&mut ana, &mut leo], "a foto dele", |_, leo| leo.portraits.of_member(by).is_some());
        assert_eq!(leo.home().voice_talk().map(|(.., it)| it), Some(0), "nada por ler");
        // O som chega aos dois, e quem toca o ouve pela barra como os outros.
        for app in [&ana, &leo] {
            assert!(app.hubs.lives[0].state.streams.contains_key(&voice));
        }
        until([&mut ana, &mut leo], "tocar na barra", |ana, leo| {
            [ana, leo].iter().all(|it| it.hubs.more.plays_live())
        });
        // A capa, a letra e o ponto da música chegam pelo servidor a quem só ouve, e o espectro se mexe.
        until([&mut ana, &mut leo], "a capa e a letra", |_, leo| {
            leo.my_music().is_some_and(|it| {
                let sleeve = it.music.sleeve.as_ref();
                let has_verses = sleeve.is_some_and(|it| it.verses.len() > 20);
                // No começo, o som ainda não chegou ao fone.
                it.art.is_some() && has_verses && it.at > 500
            })
        });
        let (first, moved) = (leo.my_music().unwrap().at, Instant::now());
        until([&mut ana, &mut leo], "o espectro", |_, leo| {
            let bands = leo.my_music().and_then(|it| Some(it.bands?.now()));
            moved.elapsed().as_secs() >= 2 && bands.is_some_and(|it| it.iter().any(|it| *it > 0.2))
        });
        let (passed, now) = (moved.elapsed().as_millis() as u64, leo.my_music().unwrap().at);
        assert!((first + passed).abs_diff(now) < 900, "{first} {passed} {now}");
        let there = ana.my_music().unwrap().at;
        assert!(there.abs_diff(now) < 300, "os dois no mesmo ponto: {there} {now}");
        // Dois pedem quase juntos: entram na ordem em que pediram, mesmo que a busca de um demore mais.
        write(&mut leo, "!tocar tempo perdido legião urbana");
        until([&mut ana, &mut leo], "o de Leo", |ana, _| said(ana, "!tocar tempo perdido"));
        write(&mut ana, "!tocar https://music.youtube.com/watch?v=jNQXAC9IVRw");
        until([&mut ana, &mut leo], "os dois", |_, leo| {
            said(leo, "Na fila, em 2º: **Me at the zoo")
        });
        assert!(said(&leo, "Na fila, em 1º: **Tempo Perdido"));
        assert_eq!(music(&leo).unwrap().next.len(), 2);
        write(&mut leo, "!buscar construção chico buarque");
        until([&mut ana, &mut leo], "a lista", |_, leo| said(leo, "Escolha com"));
        write(&mut leo, "!tocar 1");
        until([&mut ana, &mut leo], "a fila", |_, leo| {
            music(leo).is_some_and(|it| it.next.iter().any(|it| it.contains("Construção")))
        });
        // De dois, os dois precisam querer. O botão da barra também é um voto, e votar de novo não conta.
        press(&mut leo, HubMessage::More(MoreMessage::SkipMusic));
        until([&mut ana, &mut leo], "a votação", |_, leo| said(leo, "1 de 2 votos"));
        write(&mut leo, "!pular");
        pass(&mut ana, &mut leo, 1.0);
        assert!(music(&leo).is_some_and(|it| it.title.starts_with("Never Gonna")));
        write(&mut ana, "!pular");
        until([&mut ana, &mut leo], "a seguinte", |_, leo| {
            music(leo).is_some_and(|it| it.title.starts_with("Tempo Perdido"))
        });
        pass(&mut ana, &mut leo, 1.0);
        // De um canal de texto, que Ana nunca abriu: a resposta vai para lá, e a música, para a chamada.
        press(&mut ana, HubMessage::NewChannel("musica".into()));
        press(&mut ana, HubMessage::AddChannel);
        until([&mut ana, &mut leo], "criar o canal", |ana, leo| {
            [ana, leo].iter().all(|it| it.hubs.lives[0].state.channels.len() == 2)
        });
        let text = ana.hubs.lives[0].state.channels[1].id;
        press(&mut leo, HubMessage::OpenChannel(0, text));
        until([&mut ana, &mut leo], "o canal", |_, leo| {
            leo.hubs.lives[0].state.pages.get(&text).is_some_and(|it| it.ready)
        });
        assert!(!ana.hubs.lives[0].state.pages.contains_key(&text));
        let there = |app: &App, at: i64, words: &str| {
            let pages = app.hubs.lives[0].state.pages.get(&at);
            pages.map_or(0, |it| it.all.iter().filter(|it| it.post.text.contains(words)).count())
        };
        write(&mut leo, "!play californication red hot chili peppers");
        until([&mut ana, &mut leo], "de outro canal", |_, leo| {
            there(leo, text, "Na fila, em ") == 1
                && music(leo)
                    .is_some_and(|it| it.next.iter().any(|it| it.contains("Californication")))
        });
        assert_eq!(there(&ana, talk, "**Californication"), 0, "a resposta é só de quem pediu");
        // Um voto de lá aparece nos dois lugares.
        let before = there(&ana, talk, "1 de 2 votos");
        write(&mut leo, "!skip");
        until([&mut ana, &mut leo], "votar de lá", |ana, leo| {
            there(leo, text, "1 de 2 votos") == 1 && there(ana, talk, "1 de 2 votos") == before + 1
        });
        // Tempo Perdido é de Leo, com outras na fila: ele a interrompe, e a rádio não sai.
        write(&mut leo, "!stop");
        until([&mut ana, &mut leo], "interromper", |ana, leo| {
            let is_paused = music(leo).is_some_and(|it| it.is_paused());
            is_paused && there(leo, text, "Música interrompida.") == 1 && ana.station.is_some()
        });
        pass(&mut ana, &mut leo, 1.5);
        assert!(music(&leo).is_some_and(|it| it.is_paused()), "não volta sozinha");
        // Pular segue para a próxima, que é de Ana: parar a dela é por votos.
        write(&mut leo, "!skip");
        until([&mut ana, &mut leo], "a próxima", |_, leo| {
            music(leo).is_some_and(|it| !it.is_paused() && it.title.starts_with("Me at the zoo"))
        });
        write(&mut leo, "!stop");
        until([&mut ana, &mut leo], "votar", |_, leo| {
            there(leo, text, "Parar esta música? 1 de 2") == 1
        });
        // Com um canal só para ela, os outros não valem, e tudo o que ela conta fica nele.
        press(&mut ana, HubMessage::More(MoreMessage::RadioRoom(Some(text))));
        until([&mut ana, &mut leo], "escolher", |ana, leo| {
            [ana, leo].iter().all(|it| {
                it.hubs.lives[0].state.rules.as_ref().and_then(nekoyobu_hub::Rules::radio_room)
                    == Some(text)
            })
        });
        let (songs, lines) = (music(&ana).unwrap().next.len(), there(&ana, talk, ""));
        write(&mut ana, "!tocar https://music.youtube.com/watch?v=jNQXAC9IVRw");
        write(&mut ana, "!radio");
        until([&mut ana, &mut leo], "apontar", |ana, _| {
            there(ana, talk, "atende em **#musica**") == 1
        });
        pass(&mut ana, &mut leo, 1.5);
        assert!(ana.station.is_some() && music(&ana).unwrap().next.len() == songs);
        write(&mut leo, "!queue");
        until([&mut ana, &mut leo], "a fila de lá", |_, leo| there(leo, text, "1. ") == 1);
        press(&mut leo, HubMessage::More(MoreMessage::SkipMusic));
        pass(&mut ana, &mut leo, 1.0);
        assert_eq!(there(&ana, talk, ""), lines + 3, "só o que Ana escreveu e a resposta");
        press(&mut ana, HubMessage::More(MoreMessage::RadioRoom(None)));
        until([&mut ana, &mut leo], "soltar", |ana, _| {
            ana.hubs.lives[0].state.rules.as_ref().is_some_and(|it| it.radio == Some(0))
        });
        // Fora da chamada, ninguém manda nela.
        let _ = leo.update(Message::Leave);
        until([&mut ana, &mut leo], "sair", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.len() == 1
        });
        write(&mut leo, "!fila");
        write(&mut leo, "!skip");
        pass(&mut ana, &mut leo, 1.5);
        assert_eq!(there(&leo, text, "1. "), 1, "só a de antes");
        assert!(ana.station.is_some());
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        until([&mut ana, &mut leo], "voltar", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.len() == 2
        });
        press(&mut leo, HubMessage::OpenVoiceChat(0, voice));
        write(&mut ana, "!radio");
        until([&mut ana, &mut leo], "desligar", |ana, leo| {
            ana.station.is_none() && music(leo).is_none()
        });
        // Com um robô que cuida dela sozinho, o programa não abre a sua.
        let place = ana.place_of(0).unwrap();
        let made = nekoyobu_hub::Key::from_seed([77; 32]).unwrap();
        let new = Ask::NewBot { key: made.public(), name: "VPS".into(), grades: Vec::new() };
        ana.hubs.lives[0].ask(new);
        until([&mut ana, &mut leo], "criar o robô", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.name == "VPS")
        });
        let keeper = nekoyobu_hub::Client::open(place, made, String::new(), Some(key), None);
        keeper.set_phrase("!radio");
        until([&mut ana, &mut leo], "a frase dele", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.online && it.phrase == "!radio")
        });
        write(&mut ana, "!radio");
        pass(&mut ana, &mut leo, 1.0);
        assert!(ana.station.is_none());
        drop(keeper);
        until([&mut ana, &mut leo], "ele sair", |ana, _| {
            ana.hubs.lives[0].state.members.iter().all(|it| it.phrase != "!radio" || !it.online)
        });
        // Quem administra também pode controlar a de outra pessoa, e pular vira na hora.
        let admins = nekoyobu_hub::Access::Only(Vec::new());
        let rules =
            nekoyobu_hub::RadioRules { control: Some(admins), votes: false, ..Default::default() };
        press(&mut ana, HubMessage::More(MoreMessage::RadioRules(Box::new(rules.clone()))));
        until([&mut ana, &mut leo], "as regras", |ana, leo| {
            [ana, leo].iter().all(|it| {
                let known = it.hubs.lives[0].state.rules.as_ref();
                known.is_some_and(|it| it.radio_rules.as_ref() == Some(&rules))
            })
        });
        // Leo, que não administra nada, liga a dele, e o robô é o mesmo.
        write(&mut leo, "!radio");
        write(&mut leo, "!volume 4");
        write(&mut leo, "!joingroup");
        write(&mut leo, "!tocar https://music.youtube.com/watch?v=jNQXAC9IVRw");
        write(&mut leo, "!tocar tempo perdido legião urbana");
        until([&mut ana, &mut leo], "a de Leo", |ana, _| {
            music(ana).is_some_and(|it| it.by == by && it.next.len() == 1)
        });
        assert!(leo.station.is_some() && ana.station.is_none());
        write(&mut ana, "!pular");
        until([&mut ana, &mut leo], "pular na hora", |ana, _| {
            music(ana).is_some_and(|it| it.title.starts_with("Tempo Perdido"))
        });
        write(&mut ana, "!radio");
        until([&mut ana, &mut leo], "desligar a dele", |ana, leo| {
            leo.station.is_none() && music(ana).is_none()
        });
        // De novo: o robô é o mesmo.
        write(&mut ana, "!radio");
        write(&mut ana, "!joingroup");
        write(&mut ana, "!tocar https://music.youtube.com/watch?v=jNQXAC9IVRw");
        until([&mut ana, &mut leo], "de novo", |_, leo| music(leo).is_some_and(|it| it.by == by));
        let all = &leo.hubs.lives[0].state.members;
        assert_eq!(all.iter().filter(|it| it.made && it.name == "Utaneko").count(), 1);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Trocar de chamada não abre o microfone de ninguém: tudo continua como estava. Sair e entrar depois
    /// segue as preferências.
    #[test]
    fn changing_calls_never_opens_the_microphone() {
        use crate::app::{Goal, Stage};
        let (mut ana, leo, server, folder) = toca("mudo-ao-trocar");
        press(&mut ana, HubMessage::NewVoice("outra".into()));
        press(&mut ana, HubMessage::AddVoice);
        let mut leo = leo;
        until([&mut ana, &mut leo], "criar", |ana, _| ana.hubs.lives[0].state.voices.len() == 2);
        let [one, two] = [0, 1].map(|at| ana.hubs.lives[0].state.voices[at].id);
        let mute = |app: &App| match &app.stage {
            Stage::Call(call) => call.mute(),
            _ => panic!("fora da chamada"),
        };
        let go = |app: &mut App, to| {
            press(app, HubMessage::JoinVoice(0, to));
            press(app, HubMessage::Switch);
            assert_eq!(app.voice_place(), Some((0, to)));
        };
        assert!(!ana.settings.audio.join_muted);
        press(&mut ana, HubMessage::JoinVoice(0, one));
        assert!(!mute(&ana).chose_silence());
        let _ = ana.update(Message::ToggleMic);
        assert!(mute(&ana).chose_silence());
        go(&mut ana, two);
        assert!(mute(&ana).chose_silence() && !mute(&ana).is_deafened());
        // Aberto, também continua aberto, mesmo com a preferência de entrar mudo.
        let _ = ana.update(Message::ToggleMic);
        ana.settings.audio.join_muted = true;
        go(&mut ana, one);
        assert!(!mute(&ana).chose_silence());
        ana.settings.audio.join_muted = false;
        // O áudio total desligado e o reduzido.
        let _ = ana.update(Message::ToggleDeafen);
        go(&mut ana, two);
        assert!(mute(&ana).is_deafened());
        let _ = ana.update(Message::ToggleDeafen);
        let _ = ana.update(Message::Reduce(50));
        let _ = ana.update(Message::ToggleMic);
        go(&mut ana, one);
        assert_eq!((mute(&ana).cut(), mute(&ana).chose_silence()), (50, true));
        // Levada por outra pessoa, e com tudo desligado e reduzido ao mesmo tempo.
        let _ = ana.update(Message::ToggleDeafen);
        assert!(ana.move_to(0, two, false).is_some());
        let now = mute(&ana);
        assert_eq!((now.cut(), now.chose_silence(), now.is_deafened()), (50, true, true));
        let _ = ana.update(Message::ToggleDeafen);
        go(&mut ana, one);
        assert_eq!((mute(&ana).cut(), mute(&ana).chose_silence()), (50, true));
        // De um canal para uma sala.
        ana.settings.interface.skip_lobby = true;
        ana.go_to(Goal::Create);
        assert!(ana.voice_place().is_none() && mute(&ana).chose_silence());
        assert_eq!(mute(&ana).cut(), 50);
        // Saindo, a próxima segue as preferências.
        let _ = ana.update(Message::Leave);
        press(&mut ana, HubMessage::JoinVoice(0, one));
        assert!(!mute(&ana).chose_silence() && mute(&ana).cut() == 0);
        // Quem recebia os outros encerrou, e a conversa recomeça sozinha: tudo continua como estava.
        until(
            [&mut ana, &mut leo],
            "ana recebe",
            |ana, _| matches!(&ana.stage, Stage::Call(call) if call.snapshot.is_host),
        );
        press(&mut leo, HubMessage::JoinVoice(0, one));
        let _ = leo.update(Message::ToggleMic);
        let _ = leo.update(Message::Reduce(25));
        let met = |app: &App| matches!(&app.stage, Stage::Call(call) if call.snapshot.people.iter().any(|it| it.connected));
        until([&mut ana, &mut leo], "juntos", |ana, leo| met(ana) && met(leo));
        ana.close_call(true);
        until(
            [&mut ana, &mut leo],
            "leo sozinho",
            |_, leo| matches!(&leo.stage, Stage::Call(call) if call.snapshot.people.is_empty()),
        );
        assert!(leo.voice_place() == Some((0, one)) && mute(&leo).chose_silence());
        assert_eq!(mute(&leo).cut(), 25);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Os dois no canal de voz: a conversa dele abre ao lado da chamada, fica no servidor, e abrir um
    /// canal de texto minimiza a chamada.
    #[test]
    fn a_voice_channel_has_its_own_chat_beside_the_call() {
        use crate::app::Stage;
        let (mut ana, mut leo, server, folder) = toca("conversa");
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let talk = ana.hubs.lives[0].state.voices[0].talk.clone().unwrap().id;
        let key = ana.hubs.lives[0].state.key.unwrap();
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::JoinVoice(0, voice));
        }
        until([&mut ana, &mut leo], "a chamada", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let Stage::Call(call) = &app.stage else { return false };
                call.snapshot.people.iter().any(|person| person.identity.is_some())
            })
        });
        press(&mut leo, HubMessage::OpenVoiceChat(0, voice));
        assert!(leo.is_call_large() && leo.visible_other() == Some(Other::Hub(key)));
        until([&mut ana, &mut leo], "abrir", |_, leo| {
            leo.hubs.lives[0].state.pages.get(&talk).is_some_and(|it| it.ready)
        });
        let write =
            |app: &mut App, message| drop(app.handle(Message::Hub(HubMessage::Chat(key, message))));
        write(&mut leo, ChatMessage::Draft("começou".into()));
        write(&mut leo, ChatMessage::Send);
        // Quem não está com ela aberta vê que há algo novo.
        until([&mut ana, &mut leo], "a novidade", |ana, _| {
            ana.home().voice_talk().is_some_and(|(.., it)| it > 0)
        });
        let _ = ana.update(Message::ToggleSide(Side::Chat));
        until([&mut ana, &mut leo], "ler", |ana, _| {
            let live = &ana.hubs.lives[0];
            live.talk.chat.lines.iter().any(|line| line.text == "começou")
                && ana.home().voice_talk().is_some_and(|(.., it)| it == 0)
        });
        // Um canal de texto abre na página, e a chamada vai para o canto.
        let text = ana.hubs.lives[0].state.channels[0].id;
        press(&mut ana, HubMessage::OpenChannel(0, text));
        assert_eq!(ana.call_place, CallPlace::Small);
        assert_eq!(ana.hubs.lives[0].channel, Some(text));
        // De fora do canal, a mesma conversa abre na página.
        let _ = leo.update(Message::Leave);
        press(&mut leo, HubMessage::OpenVoiceChat(0, voice));
        assert_eq!(
            (leo.hubs.page, leo.hubs.lives[0].channel),
            (Some(HubPage::Talk(0)), Some(talk))
        );
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "voltar ao de texto", |_, leo| {
            leo.hubs.lives[0].channel == Some(text)
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo abre um atendimento, Ana responde só a ele, e Bia não vê nada disso.
    #[test]
    fn a_ticket_stays_between_two_people() {
        use nekoyobu_hub::Mode;
        let (mut ana, mut leo, server, folder) = toca("atendimento");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let write = |app: &mut App, text: &str| {
            for it in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                press(app, HubMessage::Chat(key, it));
            }
        };
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        let channel = ana.hubs.lives[0].state.channels[0].clone();
        press(&mut ana, HubMessage::Keep(Channel { mode: Some(Mode::Tickets), ..channel }));
        until([&mut ana, &mut leo], "virar atendimento", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.state.channels[0].mode == Some(Mode::Tickets)
                    && live
                        .channel
                        .and_then(|id| live.state.pages.get(&id))
                        .is_some_and(|it| it.ready)
            })
        });
        let last = |app: &App| app.hubs.lives[0].visible().last().cloned();
        let him = leo.identity.as_ref().unwrap().key();
        write(&mut leo, "me banem sem motivo");
        until([&mut ana, &mut leo], "chegar", |ana, _| last(ana).is_some());
        let ticket = last(&ana).unwrap();
        assert_eq!(ticket.whose, Some(him));
        // Ana escolhe Leo e escreve sem responder a nada.
        press(&mut ana, HubMessage::Extra(ExtraMessage::To(Some(him))));
        assert_eq!(ana.hubs.lives[0].only(), Some(him));
        write(&mut ana, "vou ver");
        until([&mut ana, &mut leo], "a resposta", |_, leo| {
            last(leo).is_some_and(|it| it.text() == "vou ver" && it.whose == Some(him))
        });
        // Enquanto algo sobe, não se troca para todos.
        ana.hubs.lives[0].sending = Some(Arc::default());
        press(&mut ana, HubMessage::Extra(ExtraMessage::To(None)));
        assert_eq!(ana.hubs.lives[0].only(), Some(him));
        ana.hubs.lives[0].sending = None;
        press(&mut leo, HubMessage::React(ticket.id, "🫡".into()));
        let count = |app: &App| {
            let said = app.hubs.lives[0].said(ticket.id).unwrap();
            said.reactions.iter().map(|it| it.who.len()).sum::<usize>()
        };
        until([&mut ana, &mut leo], "reagir", |ana, leo| (count(ana), count(leo)) == (1, 1));
        press(&mut leo, HubMessage::React(ticket.id, "🫡".into()));
        until([&mut ana, &mut leo], "tirar", |ana, leo| (count(ana), count(leo)) == (0, 0));
        press(&mut ana, HubMessage::Extra(ExtraMessage::To(None)));
        write(&mut ana, "aviso geral");
        until([&mut ana, &mut leo], "para todos", |_, leo| {
            last(leo).is_some_and(|it| it.text() == "aviso geral" && it.whose.is_none())
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo responde a Ana, ela fixa, os dois votam, e ele denuncia. E um som toca para os dois.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn a_talk_has_answers_pins_polls_reports_and_sounds() {
        let (mut ana, mut leo, server, folder) = toca("respostas");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let extra = |app: &mut App, it| press(app, HubMessage::Extra(it));
        let write = |app: &mut App, text: &str| {
            for it in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                press(app, HubMessage::Chat(key, it));
            }
        };
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.channel.and_then(|id| live.state.pages.get(&id)).is_some_and(|it| it.ready)
            })
        });
        let last = |app: &App| app.hubs.lives[0].visible().last().cloned();
        write(&mut ana, "sábado às nove?");
        until([&mut ana, &mut leo], "chegar", |_, leo| last(leo).is_some());
        let id = last(&leo).unwrap().id;
        // Fora da conversa, Ana conta a resposta como conta uma marca.
        press(&mut ana, HubMessage::Go(None));
        ana.news = None;
        extra(&mut leo, ExtraMessage::Reply(id));
        assert_eq!(leo.hubs.lives[0].answering().unwrap().name, "Ana");
        write(&mut leo, "fechado");
        assert!(leo.hubs.lives[0].replying.is_none());
        until([&mut ana, &mut leo], "a resposta", |ana, leo| {
            ana.news.is_some() && last(leo).is_some_and(|it| it.text() == "fechado")
        });
        let answer = last(&leo).unwrap();
        assert_eq!(answer.quoted.as_ref().unwrap().text(), "sábado às nove?");
        let words = (ana.t().hub.replied_you)("Leo", "# geral") + " · Toca";
        assert_eq!(ana.news.as_ref().unwrap().0, words);
        let channel = answer.post.channel;
        let marks = ana.hubs.lives[0].marks(
            &ana.settings.servers[0],
            channel,
            ana.identity.as_ref().map(|it| it.key()),
            &HashSet::new(),
        );
        assert_eq!(marks, 1);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));

        // Só quem cuida das mensagens fixa.
        let labels = |app: &App, id| {
            let items = app.home().hub().said_options(id).unwrap().1;
            items.len()
        };
        assert!(labels(&ana, id) > labels(&leo, id));
        extra(&mut ana, ExtraMessage::Pin(id, true));
        press(&mut leo, HubMessage::Open(Some(HubDialog::Pins)));
        until([&mut ana, &mut leo], "fixar", |_, leo| {
            let live = &leo.hubs.lives[0];
            live.state.pins.get(&channel).is_some_and(|all| all.len() == 1)
                && live.said(id).unwrap().pinned
        });

        press(&mut leo, HubMessage::Open(Some(HubDialog::Poll)));
        extra(&mut leo, ExtraMessage::Question("Que mapa?".into()));
        extra(&mut leo, ExtraMessage::Poll);
        assert!(leo.hubs.dialog.is_some(), "sem opções não vai");
        for (at, option) in ["dust2", "mirage", "nuke"].into_iter().enumerate() {
            extra(&mut leo, ExtraMessage::Choice(at, option.into()));
        }
        assert_eq!(leo.hubs.poll.options.len(), 4, "há sempre um campo a mais");
        extra(&mut leo, ExtraMessage::Poll);
        assert!(leo.hubs.dialog.is_none());
        until([&mut ana, &mut leo], "a enquete", |ana, leo| {
            [ana, leo].iter().all(|app| last(app).is_some_and(|it| it.post.poll.is_some()))
        });
        let poll = last(&ana).unwrap().id;
        let votes = |app: &App, option| {
            let said = app.hubs.lives[0].said(poll).unwrap();
            said.tally.as_ref().map_or(0, |tally| tally.who(option).count())
        };
        extra(&mut ana, ExtraMessage::Vote(poll, 1));
        extra(&mut leo, ExtraMessage::Vote(poll, 1));
        until([&mut ana, &mut leo], "os votos", |ana, leo| {
            [ana, leo].iter().all(|app| votes(app, 1) == 2)
        });
        // Em outra opção, o voto muda. Na mesma, sai.
        extra(&mut ana, ExtraMessage::Vote(poll, 0));
        extra(&mut leo, ExtraMessage::Vote(poll, 1));
        until([&mut ana, &mut leo], "mudar", |ana, leo| {
            [ana, leo].iter().all(|app| (votes(app, 0), votes(app, 1)) == (1, 0))
        });

        ana.news = None;
        press(&mut leo, HubMessage::Open(Some(HubDialog::Report(id))));
        extra(&mut leo, ExtraMessage::Reason("teste".into()));
        extra(&mut leo, ExtraMessage::Report(id));
        std::thread::sleep(Duration::from_millis(300));
        let _ = ana.update(Message::Tick);
        // A dona é a denunciada: ela não fica sabendo.
        assert!(ana.hubs.lives[0].state.reports.is_empty() && ana.news.is_none());
        extra(&mut ana, ExtraMessage::Report(answer.id));
        until([&mut ana, &mut leo], "a denúncia", |ana, _| {
            ana.hubs.lives[0].state.reports.len() == 1
        });

        // O som sai do computador de Ana já no nosso formato, e toca para os dois.
        let file = folder.join("Buzina_do_time.wav");
        std::fs::write(&file, include_bytes!("../../../../assets/sounds/ringing.wav")).unwrap();
        let (_, address, me) = ana.hub_place(key).unwrap();
        let sent = extra::send_sound((&address, &me, key), &file);
        extra(&mut ana, ExtraMessage::SoundSent(key, extra::name_of(&file), sent));
        until([&mut ana, &mut leo], "o som na lista", |_, leo| {
            leo.hubs.lives[0].state.sounds.first().is_some_and(|it| it.name == "Buzina do time")
        });
        let voice = ana.hubs.lives[0].state.voices[0].id;
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::JoinVoice(0, voice));
        }
        until([&mut ana, &mut leo], "no canal de voz", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.len() == 2
        });
        assert!(leo.home().hub().has_sounds());
        let sound = leo.hubs.lives[0].state.sounds[0].id;
        extra(&mut leo, ExtraMessage::PlaySound(sound));
        until([&mut ana, &mut leo], "tocar nos dois", |ana, leo| {
            [ana, leo].iter().all(|app| app.hubs.jingles.heard() == 1)
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ana muda o que escreveu, e todos veem. O que ela estava escrevendo volta ao campo.
    #[test]
    fn a_message_can_be_rewritten() {
        let (mut ana, mut leo, server, folder) = toca("editar");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let write = |app: &mut App, it| drop(app.handle(Message::Hub(HubMessage::Chat(key, it))));
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        let line =
            |app: &App| app.hubs.lives[0].talk.chat.lines.first().map(|line| line.text.clone());
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.channel.and_then(|id| live.state.pages.get(&id)).is_some_and(|it| it.ready)
            })
        });
        write(&mut ana, ChatMessage::Draft("sabado".into()));
        write(&mut ana, ChatMessage::Send);
        until([&mut ana, &mut leo], "chegar", |ana, leo| {
            line(leo).is_some() && line(ana).is_some()
        });
        let id = ana.hubs.lives[0].visible()[0].id;
        write(&mut ana, ChatMessage::Draft("rascunho".into()));
        let draft = |app: &App| app.hubs.lives[0].talk.chat.draft.to_string();
        press(&mut ana, HubMessage::Rewrite(id));
        assert_eq!(draft(&ana), "sabado");
        press(&mut ana, HubMessage::StopRewrite);
        assert_eq!(draft(&ana), "rascunho");
        press(&mut ana, HubMessage::Rewrite(id));
        write(&mut ana, ChatMessage::Draft("sábado".into()));
        write(&mut ana, ChatMessage::Send);
        assert!(draft(&ana) == "rascunho" && ana.hubs.lives[0].rewriting.is_none());
        until([&mut ana, &mut leo], "mudar", |ana, leo| {
            [ana, leo].iter().all(|app| line(app).as_deref() == Some("sábado"))
        });
        press(&mut leo, HubMessage::ShowEdits(id));
        until([&mut ana, &mut leo], "as versões", |_, leo| {
            leo.hubs.lives[0].state.edits.as_ref().is_some_and(|(_, all)| all.len() == 1)
        });
        assert_eq!(leo.hubs.lives[0].visible()[0].post.text, "sabado");
        // Apagar pergunta antes, e só o sim apaga.
        press(&mut ana, HubMessage::Open(Some(HubDialog::Delete(id))));
        assert!(line(&ana).is_some() && ana.hubs.dialog.is_some());
        press(&mut ana, HubMessage::Delete(id));
        assert!(ana.hubs.dialog.is_none());
        until([&mut ana, &mut leo], "apagar", |ana, leo| {
            line(ana).is_none() && line(leo).is_none()
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Escolher várias e apagar de uma vez. Quem não cuida das mensagens só apaga as suas, e trocar de
    /// canal desiste.
    #[test]
    fn many_messages_go_at_once() {
        let (mut ana, mut leo, server, folder) = toca("apagar-varias");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let channel = ana.hubs.lives[0].state.channels[0].id;
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Channel(channel));
        }
        let texts = |app: &App| {
            let pages = app.hubs.lives[0].state.pages.get(&channel);
            let all = pages.map_or(&[][..], |it| &it.all);
            all.iter().map(|it| (it.id, it.text().to_owned())).collect::<Vec<_>>()
        };
        for (app, words) in
            [(true, "um"), (true, "dois\nlinhas"), (false, "três"), (true, "quatro")]
        {
            let app = if app { &mut ana } else { &mut leo };
            for it in [ChatMessage::Draft(words.into()), ChatMessage::Send] {
                press(app, HubMessage::Chat(key, it));
            }
            until([&mut ana, &mut leo], "chegar", |ana, leo| {
                [ana, leo].iter().all(|it| texts(it).last().is_some_and(|it| it.1 == words))
            });
        }
        let ids: Vec<_> = texts(&ana).iter().map(|it| it.0).collect();
        let tail = &ids[ids.len() - 4..];
        // De novo tira, e Esc desiste sem apagar.
        for id in [tail[0], tail[1], tail[1]] {
            press(&mut leo, HubMessage::Pick(id));
        }
        assert_eq!(leo.hubs.lives[0].picked.as_ref().unwrap().len(), 1);
        let _ = leo.escape();
        assert!(leo.hubs.lives[0].picked.is_none());
        // O servidor não apaga a dos outros por quem não cuida disso.
        for id in [tail[0], tail[2]] {
            press(&mut leo, HubMessage::Pick(id));
        }
        press(&mut leo, HubMessage::Open(Some(HubDialog::DeletePicked)));
        press(&mut leo, HubMessage::DeletePicked);
        assert!(leo.hubs.dialog.is_none() && leo.hubs.lives[0].picked.is_none());
        until([&mut ana, &mut leo], "só a dele", |ana, leo| {
            [ana, leo].iter().all(|it| texts(it).iter().all(|it| it.0 != tail[2]))
        });
        assert!(texts(&ana).iter().any(|it| it.0 == tail[0]));
        for id in [tail[0], tail[1], tail[3]] {
            press(&mut ana, HubMessage::Pick(id));
        }
        press(&mut ana, HubMessage::DeletePicked);
        until([&mut ana, &mut leo], "todas", |ana, leo| {
            [ana, leo].iter().all(|it| texts(it).iter().all(|it| !tail.contains(&it.0)))
        });
        press(&mut ana, HubMessage::Pick(tail[0]));
        press(&mut ana, HubMessage::Channel(channel));
        assert!(ana.hubs.lives[0].picked.is_none());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Em uma chamada, clicar em outra pergunta antes. Desistir não muda nada.
    #[test]
    fn another_call_asks_before_taking_the_place_of_this_one() {
        let (mut ana, mut leo, server, folder) = toca("trocar");
        press(&mut ana, HubMessage::NewVoice("dois".into()));
        press(&mut ana, HubMessage::AddVoice);
        until([&mut ana, &mut leo], "o canal", |_, leo| leo.hubs.lives[0].state.voices.len() == 2);
        let voices = &leo.hubs.lives[0].state.voices;
        let (first, second) = (voices[0].id, voices[1].id);
        press(&mut leo, HubMessage::JoinVoice(0, first));
        assert!(leo.voice_place() == Some((0, first)) && leo.hubs.dialog.is_none());
        // O mesmo canal só amplia a chamada.
        press(&mut leo, HubMessage::JoinVoice(0, first));
        assert!(leo.hubs.dialog.is_none());
        press(&mut leo, HubMessage::JoinVoice(0, second));
        assert_eq!(
            (leo.hubs.dialog, leo.voice_place()),
            (Some(HubDialog::Switch), Some((0, first)))
        );
        assert_eq!(leo.hubs.going.as_ref().unwrap().name.as_deref(), Some("dois"));
        press(&mut leo, HubMessage::Open(None));
        assert_eq!(leo.voice_place(), Some((0, first)));
        // Uma sala nova também pergunta.
        let _ = leo.handle(Message::PrepareRoom);
        assert_eq!(
            (leo.hubs.dialog, leo.voice_place()),
            (Some(HubDialog::Switch), Some((0, first)))
        );
        press(&mut leo, HubMessage::Open(None));
        press(&mut leo, HubMessage::JoinVoice(0, second));
        press(&mut leo, HubMessage::Switch);
        assert_eq!((leo.hubs.dialog, leo.voice_place()), (None, Some((0, second))));
        // Um aviso da chamada volta a ela, e o de um canal o abre.
        press(&mut leo, HubMessage::Go(None));
        let key = leo.hubs.lives[0].state.key.unwrap();
        let talk = leo.hubs.lives[0].state.channels[0].id;
        let _ = leo.handle(Message::Lead(Lead::Hub(key, Some(talk))));
        assert!(leo.hubs.page == Some(HubPage::Talk(0)) && !leo.is_call_large());
        assert_eq!(leo.hubs.lives[0].channel, Some(talk));
        let _ = leo.handle(Message::Lead(Lead::Call));
        assert!(leo.is_call_large());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Calado pela administração, Leo não fala nem querendo, e o programa de Ana também o ignora.
    #[test]
    fn someone_hushed_is_heard_by_nobody() {
        use crate::app::Stage;
        let (mut ana, mut leo, server, folder) = toca("calado");
        let voice = ana.hubs.lives[0].state.voices[0].id;
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::JoinVoice(0, voice));
        }
        let key = leo.identity.as_ref().unwrap().key();
        let mute = |app: &App| match &app.stage {
            Stage::Call(call) => call.mute(),
            _ => panic!("fora da chamada"),
        };
        until([&mut ana, &mut leo], "Leo no canal", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.contains(&key)
        });
        press(&mut ana, HubMessage::Hush(0, key, Some(voice), true));
        until([&mut ana, &mut leo], "calar", |ana, leo| {
            mute(leo).is_hushed() && ana.hushed() == [key]
        });
        let _ = leo.update(Message::ToggleMic);
        assert!(!mute(&leo).sends_voice() && mute(&leo).is_mic_muted());
        assert!(!mute(&ana).is_hushed());
        press(&mut ana, HubMessage::Hush(0, key, Some(voice), false));
        until([&mut ana, &mut leo], "liberar", |ana, leo| {
            mute(leo).sends_voice() && ana.hushed().is_empty()
        });
        // Pelo menu, banir pergunta antes, e aí a pessoa sai da chamada.
        press(&mut ana, HubMessage::Open(Some(HubDialog::Ban(0, key))));
        assert!(ana.hubs.lives[0].state.members.len() == 2 && ana.hubs.dialog.is_some());
        press(&mut ana, HubMessage::BanFrom(0, key));
        until([&mut ana, &mut leo], "banir", |ana, leo| {
            matches!(leo.stage, Stage::Home) && ana.hubs.lives[0].state.members.len() == 1
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo transmite, e Ana vê uma imagem parada sem entrar no canal. Quando ele para, ela some.
    #[test]
    fn a_still_picture_shows_what_is_on_before_going_in() {
        use crate::app::Stage;
        let (mut ana, mut leo, server, folder) = toca("parada");
        let voice = leo.hubs.lives[0].state.voices[0].id;
        let who = leo.identity.as_ref().unwrap().key();
        let here = ana.hubs.lives[0].state.key.unwrap();
        let shot = image::RgbImage::from_pixel(384, 216, image::Rgb([200, 30, 90]));
        let mut file = std::io::Cursor::new(Vec::new());
        shot.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        leo.hubs.glimpses.fake = Some(file.into_inner());
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        until([&mut ana, &mut leo], "Leo no canal", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people == [who]
        });
        let share = |app: &mut App, window| {
            let Stage::Call(call) = &mut app.stage else { panic!("fora da chamada") };
            call.share(choice(window));
        };
        let sees = |app: &App| app.hubs.glimpses.of(here, who).is_some();
        share(&mut leo, 1);
        assert!(!sees(&ana));
        until([&mut ana, &mut leo], "a imagem", |ana, _| sees(ana));
        // Quem chega depois também a vê, e a de outra janela tira a anterior na hora.
        assert!(ana.hubs.glimpses.anywhere(who).is_some());
        share(&mut leo, 2);
        until([&mut ana, &mut leo], "a de antes some", |ana, _| !sees(ana));
        until([&mut ana, &mut leo], "a da outra janela", |ana, _| sees(ana));
        // Desligada, ela sai de lá.
        leo.settings.video.glimpse = false;
        until([&mut ana, &mut leo], "desligada", |ana, _| !sees(ana));
        leo.settings.video.glimpse = true;
        until([&mut ana, &mut leo], "de volta", |ana, _| sees(ana));
        let Stage::Call(call) = &mut leo.stage else { panic!("fora da chamada") };
        call.stop_sharing();
        until([&mut ana, &mut leo], "a transmissão acabou", |ana, _| !sees(ana));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo transmite. Do cartão dele, Ana entra no canal já com a tela dele aberta.
    #[test]
    fn the_card_of_who_streams_leads_to_the_stream() {
        use crate::app::{ProfileMessage, Stage};
        use crate::ui::peek::{Whom, keep};
        use crate::ui::stage::Owner;
        let (mut ana, mut leo, server, folder) = toca("assistir");
        let voice = leo.hubs.lives[0].state.voices[0].id;
        let who = leo.identity.as_ref().unwrap().key();
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        let share = |app: &mut App| {
            let Stage::Call(call) = &mut app.stage else { panic!("fora da chamada") };
            call.share(choice(1));
        };
        until([&mut ana, &mut leo], "Leo no canal", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people == [who]
        });
        assert!(ana.streaming_in(who).is_none());
        share(&mut leo);
        until([&mut ana, &mut leo], "a marca da tela", |ana, _| {
            ana.streaming_in(who) == Some((0, voice))
        });
        // O clique mostra o cartão. Parar o mouse em outra pessoa não o troca, e outro clique o fecha.
        let mine = ana.identity.as_ref().unwrap().key();
        let _ = ana.update(keep(who));
        assert!(ana.profile.is_none() && ana.peek_view().is_some());
        let Message::Peek(Some(other)) = keep(mine) else { unreachable!() };
        let passing = crate::ui::peek::Peek { is_kept: false, ..other };
        let _ = ana.update(Message::Peek(Some(passing)));
        assert_eq!(ana.peek.map(|peek| peek.whom), Some(Whom::Key(who)));
        let _ = ana.update(keep(who));
        assert!(ana.peek.is_none());
        let _ = ana.update(keep(who));
        let _ = ana.update(Message::Profile(ProfileMessage::Watch(who)));
        assert!(ana.peek.is_none() && ana.voice_place() == Some((0, voice)));
        let opened = |ana: &App| {
            let Stage::Call(call) = &ana.stage else { return false };
            let person = call.snapshot.people.iter().find(|it| it.identity == Some(who));
            person.is_some_and(|it| it.watched.screen && ana.focus == Some(Owner::Peer(it.id)))
        };
        until([&mut ana, &mut leo], "a tela aberta", |ana, _| opened(ana));
        assert!(ana.watching.is_none());
        // Já na chamada, também serve para voltar a ela.
        ana.focus = None;
        let _ = ana.update(Message::Profile(ProfileMessage::Watch(who)));
        assert!(opened(&ana) || ana.focus.is_some());
        // Se a transmissão acaba antes, só se entra no canal.
        let _ = ana.update(Message::Leave);
        until([&mut ana, &mut leo], "Ana fora", |ana, _| ana.streaming_in(who).is_some());
        let Stage::Call(call) = &mut leo.stage else { panic!("fora da chamada") };
        call.stop_sharing();
        let _ = ana.update(Message::Profile(ProfileMessage::Watch(who)));
        until([&mut ana, &mut leo], "desistir", |ana, _| ana.watching.is_none());
        assert!(ana.focus.is_none() && ana.voice_place() == Some((0, voice)));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn choice(window: isize) -> crate::sharing::Choice {
        crate::sharing::Choice {
            source: nekoyobu_video::Source {
                id: nekoyobu_video::SourceId::Window(window),
                name: "Jogo".into(),
                size: (1920, 1080),
                hertz: 0,
                process: None,
                is_primary: false,
            },
            region: None,
            quality: nekoyobu_video::Quality { height: Some(720), fps: 90 },
            format: nekoyobu_storage::VideoFormat::default(),
            device: nekoyobu_video::Device::Automatic,
            sound: crate::sharing::Sound::Nothing,
            upload: 20_000_000,
            bitrate: 5_000_000,
            picture: None,
            veil: None,
        }
    }

    /// Ana leva Leo a outro canal: ele muda sozinho, continua mudo e fica sabendo quem foi.
    #[test]
    fn someone_is_carried_to_another_voice_channel() {
        use crate::app::Stage;
        let (mut ana, mut leo, server, folder) = toca("levar");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut ana, HubMessage::NewVoice("jogos".into()));
        press(&mut ana, HubMessage::AddVoice);
        until([&mut ana, &mut leo], "criar", |ana, leo| {
            [ana, leo].iter().all(|it| it.hubs.lives[0].state.voices.len() == 2)
        });
        let [first, second] = [0, 1].map(|at| leo.hubs.lives[0].state.voices[at].id);
        press(&mut leo, HubMessage::JoinVoice(0, first));
        let _ = leo.update(Message::ToggleMic);
        let key = leo.identity.as_ref().unwrap().key();
        let place = |app: &App, id: i64| {
            let voices = &app.hubs.lives[0].state.voices;
            voices.iter().find(|voice| voice.id == id).unwrap().people.clone()
        };
        until([&mut ana, &mut leo], "Leo no primeiro", |ana, _| place(ana, first) == [key]);
        // As opções dele, na lista de canais, já oferecem o outro.
        let (_, items) = ana.member_options(0, key).unwrap();
        assert!(
            items.iter().any(|item| matches!(item,
            crate::ui::menu::Item::More(_, crate::ui::menu::Target::Carry(0, who)) if *who == key))
        );
        let (title, ways) = ana.home().hub().carry_list(0, key).unwrap();
        assert!(title.contains("Leo") && ways.len() == 1);
        assert!(matches!(&ways[0],
            crate::ui::menu::Item::Named(name, Message::Hub(HubMessage::Carry(0, who, to)))
                if name == "jogos" && *who == key && *to == second));
        drop((items, ways));
        // Sem cargo, Leo só leva a si mesmo.
        let mine = ana.identity.as_ref().unwrap().key();
        press(&mut ana, HubMessage::JoinVoice(0, first));
        until([&mut ana, &mut leo], "os dois", |_, leo| place(leo, first).len() == 2);
        assert!(leo.home().hub().carry_list(0, mine).is_none());
        assert!(leo.home().hub().carry_list(0, key).is_some());
        let _ = ana.update(Message::Leave);
        until([&mut ana, &mut leo], "só Leo", |ana, _| place(ana, first) == [key]);
        // Transmitindo, quem leva escolhe se ela continua.
        let share = |app: &mut App| {
            let Stage::Call(call) = &mut app.stage else { panic!("fora da chamada") };
            call.share(choice(1));
        };
        let sharing = |app: &App| match &app.stage {
            Stage::Call(call) => call.sharing().map(|it| it.choice.quality.fps),
            _ => None,
        };
        let shows = |ana: &App| {
            let voices = &ana.hubs.lives[0].state.voices;
            voices.iter().any(|voice| voice.doing(key).screen)
        };
        share(&mut leo);
        until([&mut ana, &mut leo], "Ana saber da tela", |ana, _| shows(ana));
        press(&mut ana, HubMessage::Carry(0, key, second));
        assert_eq!(ana.hubs.dialog, Some(HubDialog::CarryLive(0, key, second)));
        press(&mut ana, HubMessage::CarryWith(0, key, second, true));
        assert!(ana.hubs.dialog.is_none());
        until([&mut ana, &mut leo], "Leo com a tela no segundo", |ana, _| {
            place(ana, second) == [key] && shows(ana)
        });
        assert_eq!(sharing(&leo), Some(90), "a transmissão parou");
        press(&mut ana, HubMessage::CarryWith(0, key, first, false));
        until([&mut ana, &mut leo], "Leo sem a tela no primeiro", |ana, _| {
            place(ana, first) == [key] && !shows(ana)
        });
        assert_eq!(sharing(&leo), None);
        press(&mut ana, HubMessage::Carry(0, key, second));
        until([&mut ana, &mut leo], "Leo no segundo", |ana, _| {
            place(ana, second) == [key] && place(ana, first).is_empty()
        });
        let Stage::Call(call) = &leo.stage else { panic!("saiu da chamada") };
        assert!(call.mute().is_mic_muted(), "quem estava mudo continua mudo");
        assert!(leo.news.as_ref().is_some_and(|(words, _)| words.contains("Ana")));
        // Quem não está em canal nenhum não vai a lugar algum sozinho.
        let _ = leo.update(Message::Leave);
        leo.carried(0, first, "Ana", true);
        assert!(matches!(leo.stage, Stage::Home));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Tudo passa pelo servidor, sem ninguém escolher: um membro nunca vê o IP do outro. Só dois que
    /// já se conferiram vão direto, e com um só querendo nada muda.
    #[test]
    fn nobody_in_a_server_sees_the_address_of_another() {
        use nekoyobu_network::Path;
        let (mut ana, mut leo, server, folder) = toca("escondido");
        let voice = leo.hubs.lives[0].state.voices[0].id;
        press(&mut ana, HubMessage::JoinVoice(0, voice));
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        let path = |app: &App| match &app.stage {
            crate::app::Stage::Call(call) => {
                call.snapshot.people.iter().find(|person| person.connected)?.path
            }
            _ => None,
        };
        let both = |ana: &App, leo: &App| [path(ana), path(leo)];
        until([&mut ana, &mut leo], "pelo servidor", |ana, leo| {
            both(ana, leo) == [Some(Path::Relayed); 2]
        });
        for app in [&ana, &leo] {
            let crate::app::Stage::Call(call) = &app.stage else { panic!("caiu") };
            assert!(call.snapshot.people[0].address.is_none());
        }
        let keys = [&ana, &leo].map(|app| app.identity.as_ref().unwrap().key());
        let remembers = |app: &App, key: nekoyobu_network::PublicKey| {
            app.settings.people.iter().any(|it| it.key == key.to_string())
        };
        until([&mut ana, &mut leo], "um lembrar do outro", |ana, leo| {
            remembers(ana, keys[1]) && remembers(leo, keys[0])
        });
        let trust = |app: &mut App, key: nekoyobu_network::PublicKey| {
            let person = app.settings.people.iter_mut().find(|it| it.key == key.to_string());
            person.expect("quem está comigo é lembrado").checked = true;
            app.sync_friends();
        };
        let again = |ana: &mut App, leo: &mut App| {
            for app in [&mut *ana, &mut *leo] {
                let _ = app.update(Message::Leave);
            }
            // A sala de antes leva um instante para fechar, e ninguém volta no mesmo milésimo.
            std::thread::sleep(std::time::Duration::from_millis(1500));
            for app in [&mut *ana, &mut *leo] {
                press(app, HubMessage::JoinVoice(0, voice));
            }
        };
        trust(&mut ana, keys[1]);
        again(&mut ana, &mut leo);
        until([&mut ana, &mut leo], "pelo servidor de novo", |ana, leo| {
            both(ana, leo) == [Some(Path::Relayed); 2]
        });
        for _ in 0..40 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let _ = (ana.update(Message::Tick), leo.update(Message::Tick));
        }
        assert_eq!(both(&ana, &leo), [Some(Path::Relayed); 2], "só um quis");
        trust(&mut leo, keys[0]);
        again(&mut ana, &mut leo);
        until([&mut ana, &mut leo], "direto", |ana, leo| {
            both(ana, leo).iter().all(|it| it.is_some_and(|path| path != Path::Relayed))
        });
        // Marcados pelo menu, no meio da chamada, vão direto sem ninguém sair dela.
        for app in [&mut ana, &mut leo] {
            app.settings.people.iter_mut().for_each(|it| it.checked = false);
            app.sync_friends();
        }
        again(&mut ana, &mut leo);
        until([&mut ana, &mut leo], "pelo servidor outra vez", |ana, leo| {
            both(ana, leo) == [Some(Path::Relayed); 2]
        });
        for (app, key) in [(&mut ana, keys[1]), (&mut leo, keys[0])] {
            let _ = app.update(Message::Checked(key, true));
            let _ = app.update(Message::Caution(true));
        }
        until([&mut ana, &mut leo], "direto na mesma chamada", |ana, leo| {
            both(ana, leo).iter().all(|it| it.is_some_and(|path| path != Path::Relayed))
        });
        // Uma sala de fora só passa por aqui depois de o dono dizer, e quem cuida disso confere antes.
        let lent = nekoyobu_network::Lent { server: server.address.to_string(), pass: [7; 12] };
        assert!(!nekoyobu_network::relay_answers(&lent), "ninguém a emprestou");
        ana.hubs.lives[0].ask(Ask::Lend("07".repeat(12)));
        assert!(nekoyobu_network::relay_answers(&lent));
        assert!(ana.lender().is_none(), "o que fica neste computador não serve a quem é de fora");
        // O registro é da administração.
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Log)));
        until([&mut ana, &mut leo], "registro", |ana, _| {
            let log = ana.hubs.lives[0].state.log.as_ref();
            log.is_some_and(|(all, _)| {
                !all.is_empty() && all.iter().all(|it| ["Ana", "Leo"].contains(&&*it.by.name))
            })
        });
        assert!(leo.home().hub().manage_safety(&leo.hubs.lives[0])[0].is_some());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ligar a segunda verificação mostra as senhas de reserva uma vez. Com a mesma conta em outro
    /// computador, só se entra com o código.
    #[test]
    fn a_new_computer_asks_for_the_code() {
        let (mut ana, mut leo, server, folder) = toca("codigo-novo");
        press(&mut leo, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut leo, HubMessage::Open(Some(HubDialog::Guard)));
        let guard = leo.hubs.guarding.as_ref().unwrap().guard.clone();
        let now = || journal::now() / 1000;
        press(&mut leo, HubMessage::Proof(guard.code(now())));
        press(&mut leo, HubMessage::Guard(true));
        until([&mut ana, &mut leo], "ligar", |_, leo| leo.hubs.lives[0].state.spare.len() == 8);
        let spare = leo.hubs.lives[0].state.spare[3].clone();
        press(&mut leo, HubMessage::Open(None));
        until([&mut ana, &mut leo], "esquecer", |_, leo| {
            leo.hubs.dialog.is_none() && leo.hubs.lives[0].state.spare.is_empty()
        });
        until([&mut ana, &mut leo], "Ana ver", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.name == "Leo" && it.guarded)
        });

        leo.device = "outro computador".into();
        leo.reopen_hubs();
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        let phase = |app: &App| app.hubs.lives.first().map(|live| live.state.phase);
        until([&mut ana, &mut leo], "pedir", |_, leo| phase(leo) == Some(Phase::Guarded));
        press(&mut leo, HubMessage::Proof("000000".into()));
        press(&mut leo, HubMessage::Prove);
        until([&mut ana, &mut leo], "recusar", |_, leo| {
            leo.news.as_ref().is_some_and(|(words, _)| words == leo.t().hub.wrong_code)
        });
        press(&mut leo, HubMessage::Proof(spare));
        press(&mut leo, HubMessage::Prove);
        until([&mut ana, &mut leo], "entrar", |_, leo| phase(leo) == Some(Phase::Open));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// No modo lento, a segunda mensagem espera no campo, sem se perder.
    #[test]
    fn slow_mode_keeps_what_was_typed() {
        let (mut ana, mut leo, server, folder) = toca("lento");
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        let channel = ana.hubs.lives[0].state.channels[0].clone();
        press(&mut ana, HubMessage::Keep(Channel { slow: Some(60), ..channel }));
        until([&mut ana, &mut leo], "ficar lento", |_, leo| {
            let live = &leo.hubs.lives[0];
            live.state.channels[0].slow == Some(60) && !live.opened.is_empty()
        });
        let write = |app: &mut App, text: &str| {
            let key = app.hubs.lives[0].state.key.unwrap();
            press(app, HubMessage::Chat(key, ChatMessage::Draft(text.into())));
            press(app, HubMessage::Chat(key, ChatMessage::Send));
            app.hubs.lives[0].talk.chat.draft.to_string()
        };
        assert_eq!(write(&mut leo, "um"), "");
        assert_eq!(write(&mut leo, "dois"), "dois");
        assert!(
            leo.news
                .as_ref()
                .is_some_and(|(words, _)| words.contains("1 min") || words.contains(" s"))
        );
        // Quem cuida das mensagens não espera.
        assert_eq!([write(&mut ana, "três"), write(&mut ana, "quatro")], ["", ""]);
        until([&mut ana, &mut leo], "chegar", |ana, _| {
            ana.hubs.lives[0].state.pages.values().any(|page| page.all.len() == 3)
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Um banner chega a quem vê o canal, e a lista de amigos cabe ao lado da conversa.
    #[test]
    fn banners_and_friends_live_in_the_server_page() {
        let (mut ana, mut leo, server, folder) = toca("banner");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let path = folder.join("banner.png");
        image::RgbImage::from_pixel(900, 200, image::Rgb([30, 90, 200])).save(&path).unwrap();
        let draft = crate::portraits::open(&path).unwrap();
        for of in [Sign::Server, Sign::Voice(voice)] {
            let cut = crate::portraits::Cut::new(crate::portraits::shape_of(of));
            let made = crate::portraits::make(&draft, cut).unwrap();
            let (_, address, me) = ana.hub_place(key).unwrap();
            let still = nekoyobu_hub::upload_bytes((&address, &me, key), &made.photo).unwrap();
            let face = Some(Face { still, motion: None });
            press(&mut ana, HubMessage::Imaged(key, Some(of), face));
        }
        until([&mut ana, &mut leo], "os banners", |ana, leo| {
            [ana, leo].iter().all(|app| {
                [Sign::Server, Sign::Voice(voice)]
                    .iter()
                    .all(|of| app.portraits.sign(key, *of).is_some())
            })
        });
        // Leo não tem cargo: nem as opções aparecem.
        // Quem não cuida dos canais só escolhe se eles avisam.
        let (_, items) = leo.home().hub().sign_options(0, Sign::Voice(voice)).unwrap();
        let only = &items[..];
        let [menu::Item::Action(shut, _), menu::Item::More(_, quiet)] = only else {
            panic!("{}", only.len())
        };
        assert_eq!(*shut, leo.t().hub.voice_shut);
        assert!(matches!(quiet, menu::Target::QuietChannel(0, _)));
        drop(items);
        let (_, items) = ana.home().hub().sign_options(0, Sign::Voice(voice)).unwrap();
        assert_eq!(items.len(), 5, "escolher, tirar, destravar, recolher e silenciar");
        drop(items);
        press(&mut ana, HubMessage::DropSign(0, Sign::Voice(voice)));
        until([&mut ana, &mut leo], "tirar um", |_, leo| {
            leo.portraits.sign(key, Sign::Voice(voice)).is_none()
        });
        assert!(leo.portraits.sign(key, Sign::Server).is_some());

        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        assert_eq!(ana.visible_others().count(), 1);
        press(&mut ana, HubMessage::Friends);
        assert!(ana.hubs.friends && ana.visible_other() == Some(Other::Hub(key)));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Entrar sem o código e só depois lembrar dele também faz de alguém o dono.
    #[test]
    fn the_owner_code_works_on_a_second_try() {
        let hub = |app: &mut App, message| drop(app.handle(Message::Hub(message)));
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let folder = std::env::temp_dir().join(format!("turma-codigo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let setup = Setup { port: 0, ..Setup::new("Toca", None).unwrap() };
        let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let address = format!("127.0.0.1:{}", server.address.port());
        let enter = |app: &mut App, code: &str| {
            hub(app, HubMessage::Open(Some(HubDialog::Enter)));
            hub(app, HubMessage::Address(address.clone()));
            hub(app, HubMessage::Code(code.into()));
            hub(app, HubMessage::Enter);
        };
        enter(&mut ana, "");
        until([&mut ana, &mut leo], "esperar", |ana, _| {
            ana.hubs.lives[0].state.phase == Phase::Waiting
        });
        enter(&mut ana, server.code.as_ref().unwrap());
        until([&mut ana, &mut leo], "ser dona", |ana, _| {
            let state = &ana.hubs.lives[0].state;
            state.phase == Phase::Open && state.role == Role::Owner
        });
        assert!(ana.settings.servers.len() == 1 && ana.hubs.code.is_empty());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn press(app: &mut App, message: HubMessage) {
        drop(app.handle(Message::Hub(message)));
    }

    /// Ana, a dona, e Leo, com foto, em um servidor com um canal de voz.
    /// Como em uma VPS: ninguém vê o IP de ninguém.
    fn toca(name: &str) -> (App, App, Server, PathBuf) {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let owner = ana.identity.as_ref().map(|it| it.key());
        let folder = std::env::temp_dir().join(format!("turma-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let setup = Setup::new("Toca", owner).unwrap();
        let setup = Setup { port: 0, approval: false, home: Some(false), ..setup };
        let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let photo = image::RgbImage::from_pixel(64, 64, image::Rgb([200, 40, 90]));
        let mut file = std::io::Cursor::new(Vec::new());
        photo.write_to(&mut file, image::ImageFormat::Jpeg).unwrap();
        leo.portraits.set(None, Some(file.into_inner().into()), None);
        for app in [&mut ana, &mut leo] {
            // Como uma conta de verdade: o servidor só atende os computadores da lista dela.
            app.computers.begin(app.seed.unwrap());
            press(app, HubMessage::Address(format!("127.0.0.1:{}", server.address.port())));
            press(app, HubMessage::Enter);
        }
        until([&mut ana, &mut leo], "ver o canal", |ana, leo| {
            [ana, leo].iter().all(|it| {
                let state = &it.hubs.lives[0].state;
                state.voices.len() == 1 && state.members.len() == 2
            })
        });
        (ana, leo, server, folder)
    }

    /// Uma amizade nova dentro de um servidor: conversam e se ligam por ele, sem ninguém ver o endereço de ninguém,
    /// até os dois confiarem. Aí tudo passa a ir direto.
    #[test]
    fn new_friends_talk_through_the_server_until_both_trust() {
        use crate::ui::friends::FriendsMessage as Said;
        use nekoyobu_network::Path;
        let (mut ana, mut leo, server, folder) = toca("confianca");
        let [a, l] = [&ana, &leo].map(|app| app.identity.as_ref().unwrap().key());
        for app in [&mut ana, &mut leo] {
            app.circle.asks_trust = true;
            app.settings.interface.friends = true;
        }
        let _ = leo.update(Message::Friends(Said::AddKey(a)));
        assert!(leo.caution.is_none(), "com um servidor em comum, não há o que perguntar");
        until([&mut ana, &mut leo], "pedido", |ana, _| !ana.settings.friends.is_empty());
        let id = ana.settings.friends[0].code.clone();
        let _ = ana.update(Message::Friends(Said::Answer(id, true)));
        assert!(ana.caution.is_none());
        let path = |app: &App, key| {
            let people = &app.circle.lives.get(&key)?.snapshot.people;
            people.iter().find(|it| it.connected)?.path
        };
        let both = |ana: &App, leo: &App| [path(ana, l), path(leo, a)];
        until([&mut ana, &mut leo], "conversar pelo servidor", |ana, leo| {
            both(ana, leo) == [Some(Path::Relayed); 2]
        });
        // A chamada também.
        let _ = ana.update(Message::Friends(Said::Call(l)));
        until([&mut ana, &mut leo], "tocar", |_, leo| {
            leo.rings.called.iter().any(|it| it.key == a)
        });
        assert!(!leo.is_call_direct(a));
        let _ = leo.update(Message::AnswerCall(a, true));
        let in_call = |app: &App| match &app.stage {
            Stage::Call(call) => call.snapshot.people.iter().find(|it| it.connected)?.path,
            _ => None,
        };
        until([&mut ana, &mut leo], "falar pelo servidor", |ana, leo| {
            [in_call(ana), in_call(leo)] == [Some(Path::Relayed); 2]
        });
        // Um só não basta.
        let trust = |app: &mut App, key| {
            let _ = app.update(Message::Checked(key, true));
            let _ = app.update(Message::Caution(true));
        };
        trust(&mut ana, l);
        for _ in 0..60 {
            std::thread::sleep(std::time::Duration::from_millis(25));
            let _ = (ana.update(Message::Tick), leo.update(Message::Tick));
        }
        assert_eq!(both(&ana, &leo), [Some(Path::Relayed); 2], "só um quis");
        assert_eq!(in_call(&ana), Some(Path::Relayed));
        trust(&mut leo, a);
        let is_direct = |it: Option<Path>| it.is_some_and(|it| it != Path::Relayed);
        until([&mut ana, &mut leo], "tudo direto", |ana, leo| {
            both(ana, leo).into_iter().all(is_direct)
                && is_direct(in_call(ana))
                && is_direct(in_call(leo))
        });
        // E quem volta atrás sai do caminho direto.
        let _ = (ana.update(Message::Leave), leo.update(Message::Leave));
        let _ = ana.update(Message::Checked(l, false));
        until([&mut ana, &mut leo], "de volta ao servidor", |ana, leo| {
            both(ana, leo) == [Some(Path::Relayed); 2]
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Um amigo no mesmo servidor está online também na lista de amigos, mesmo sem a ligação entre os dois.
    #[test]
    fn a_friend_in_the_same_server_is_online_in_the_list() {
        let (mut ana, mut leo, server, folder) = toca("amigo-no-servidor");
        let his = leo.identity.as_ref().unwrap().key();
        // A lista de Ana o conhece, e nunca se ligaram.
        let live = crate::friends::Live::default();
        ana.circle.lives.insert(his, live);
        let see = |ana: &mut App| {
            ana.see_around(his);
            let live = &ana.circle.lives[&his];
            (live.is_online(), live.mood(), live.link.is_none())
        };
        assert_eq!(see(&mut ana), (true, Some(Mood::Online), true));
        let _ = leo.update(Message::Mood(Mood::Busy));
        until([&mut ana, &mut leo], "ocupado", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.mood == Mood::Busy)
        });
        assert_eq!(see(&mut ana).1, Some(Mood::Busy));
        // Invisível, não aparece em lugar nenhum.
        let _ = leo.update(Message::Mood(Mood::Invisible));
        until([&mut ana, &mut leo], "invisível", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.key == his && !it.online)
        });
        assert_eq!(see(&mut ana), (false, None, true));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Quem cuida do servidor escreve o que quer, e nada disso aparece na conversa.
    #[test]
    fn a_server_is_kept_by_what_is_written() {
        let (mut ana, mut leo, server, folder) = toca("comandos");
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.channel.and_then(|id| live.state.pages.get(&id)).is_some_and(|it| it.ready)
            })
        });
        let key = ana.hubs.lives[0].state.key.unwrap();
        let write = |app: &mut App, message| press(app, HubMessage::Chat(key, message));
        let say = |app: &mut App, text: &str| {
            write(app, ChatMessage::Draft(text.into()));
            write(app, ChatMessage::Send);
        };
        let draft = |app: &App| app.hubs.lives[0].talk.chat.draft.to_string();
        let count = |app: &App| app.hubs.lives[0].talk.chat.lines.len();
        say(&mut leo, "oi");
        say(&mut leo, "oi de novo");
        until([&mut ana, &mut leo], "chegar", |ana, _| count(ana) == 2);
        // Quem não pode é avisado, e o texto fica para mudar.
        say(&mut leo, "/ban @Ana");
        assert!(leo.news.is_some() && draft(&leo) == "/ban @Ana");
        write(&mut leo, ChatMessage::Draft(String::new()));
        say(&mut ana, "/bann @Leo");
        assert!(ana.news.is_some() && draft(&ana) == "/bann @Leo");
        say(&mut ana, "/trancar");
        let news = ana.news.as_ref().map(|(words, _)| words.clone());
        assert!(news.is_none() && draft(&ana).is_empty(), "{news:?} {}", draft(&ana));
        let mode = |app: &App| {
            let live = &app.hubs.lives[0];
            live.channel.and_then(|id| live.state.channel(id)).and_then(|it| it.mode)
        };
        until([&mut ana, &mut leo], "trancar", |_, leo| {
            mode(leo) == Some(nekoyobu_hub::Mode::Notices)
        });
        say(&mut ana, "/destrancar");
        until([&mut ana, &mut leo], "destrancar", |_, leo| {
            mode(leo) == Some(nekoyobu_hub::Mode::Open)
        });
        say(&mut ana, "/silenciar @Leo 2h barulho");
        until([&mut ana, &mut leo], "em silêncio", |_, leo| {
            leo.hubs.justice.unread.iter().any(|(_, it)| it.reason == "barulho")
        });
        say(&mut ana, "/apelido @Leo Leozinho");
        let name = |app: &App, name: &str| {
            app.hubs.lives[0].state.members.iter().any(|it| it.name == name)
        };
        until([&mut ana, &mut leo], "o apelido", |ana, _| name(ana, "Leozinho"));
        say(&mut ana, "/historico @Leozinho");
        assert!(matches!(ana.hubs.dialog, Some(HubDialog::About(0, _, true))));
        until([&mut ana, &mut leo], "o histórico", |ana, _| {
            ana.hubs.lives[0].state.about.as_ref().is_some_and(|(.., all)| all.len() == 1)
        });
        // O que apaga só vai depois de um sim.
        say(&mut ana, "/dban @Leozinho spam");
        let Some(HubDialog::Wipe(0, who)) = ana.hubs.dialog else { panic!() };
        press(&mut ana, HubMessage::Open(None));
        press(&mut ana, HubMessage::Wipe(0, who));
        assert!(ana.hubs.lives[0].state.banned.is_empty());
        say(&mut ana, "/dban @Leozinho spam");
        press(&mut ana, HubMessage::Wipe(0, who));
        until([&mut ana, &mut leo], "apagar tudo", |ana, leo| {
            count(ana) == 0
                && ana.hubs.lives[0].state.banned.len() == 1
                && matches!(leo.hubs.lives[0].state.phase, Phase::Refused(_))
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ana escreve a Leo, que não é amigo e está com o programa fechado. Ele recebe ao voltar, e responde sem
    /// aceitar o pedido.
    #[test]
    fn anyone_in_the_server_can_be_written_to_even_away() {
        use crate::friends::Live as Talk;
        use crate::ui::friends::FriendsMessage;
        let (mut ana, mut leo, server, folder) = toca("escrever-fora");
        let mut nobody = app("Ninguém");
        let key = |app: &App| app.identity.as_ref().unwrap().key();
        let (hers, his) = (key(&ana), key(&leo));
        for app in [&mut ana, &mut leo] {
            let _ = app.update(Message::Friends(FriendsMessage::Enable(true)));
        }
        until([&mut ana, &mut leo], "os cartões", |ana, leo| {
            [ana, leo].iter().all(|it| it.circle.desk.is_some() && it.hubs.lives[0].carded)
        });
        // Dá tempo de o servidor guardar, e Leo fecha o programa.
        until([&mut ana, &mut leo], "guardar", |ana, _| {
            ana.hubs.lives[0].ask(Ask::CardOf(his));
            ana.hubs.lives[0].state.cards.get(&his).is_some_and(|it| it.0.is_some())
        });
        leo.hubs.lives.clear();
        leo.circle.desk = None;
        let write = |app: &mut App, to, text: &str| {
            for message in [ChatMessage::Draft(text.into()), ChatMessage::Send] {
                let _ = app.update(Message::Friend(to, message));
            }
        };
        let texts = |app: &App, with| -> Vec<String> {
            let live: Option<&Talk> = app.circle.lives.get(&with);
            live.map_or_else(Vec::new, |it| {
                it.talk.chat.lines.iter().map(|line| line.text.clone()).collect()
            })
        };
        let _ = ana.talk_to(his);
        until([&mut ana, &mut nobody], "saber que chega", |ana, _| ana.circle.reaches == Some(his));
        write(&mut ana, his, "oi, tudo bem?");
        let left = |app: &App, with| {
            let live: &Talk = &app.circle.lives[&with];
            live.talk.chat.lines.last().is_some_and(|line| line.letter.is_some())
        };
        until([&mut ana, &mut nobody], "deixar no servidor", |ana, _| left(ana, his));

        // De volta, a mensagem está lá, e Ana aparece como quem pediu.
        let _ = leo.update(Message::Friends(FriendsMessage::Enable(true)));
        until([&mut ana, &mut leo], "chegar", |_, leo| texts(leo, hers) == ["oi, tudo bem?"]);
        let bond = |app: &App, with| {
            let id = nekoyobu_network::code(with);
            app.settings.friends.iter().find(|it| it.code == id).map(|it| it.bond)
        };
        assert_eq!(bond(&leo, hers), Some(nekoyobu_storage::Bond::Wants));
        assert!(leo.circle.unread() > 0);
        let _ = leo.talk_to(hers);
        until([&mut ana, &mut leo], "poder responder", |_, leo| leo.circle.reaches == Some(hers));
        write(&mut leo, hers, "tudo, e você?");
        until([&mut ana, &mut leo], "a resposta", |ana, _| {
            texts(ana, his) == ["oi, tudo bem?", "tudo, e você?"]
        });
        assert_eq!(bond(&leo, hers), Some(nekoyobu_storage::Bond::Wants), "responder não aceita");
        assert_eq!(bond(&ana, his), Some(nekoyobu_storage::Bond::Asked));

        // Recusado o pedido, o que ela escrever some, e não volta a pedir.
        let id = nekoyobu_network::code(hers);
        let _ = leo.update(Message::Friends(FriendsMessage::Answer(id, false)));
        write(&mut ana, his, "ainda aí?");
        until([&mut ana, &mut leo], "sumir", |ana, _| !left(ana, his));
        assert!(texts(&leo, hers).is_empty());
        assert_eq!(bond(&leo, hers), Some(nekoyobu_storage::Bond::Refused));
        drop((ana, leo, nobody, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// O laptop é a mesma conta de Leo, com um perfil antigo. Cada um muda uma parte, e os dois ficam
    /// iguais, sem que o antigo apareça para ninguém.
    #[test]
    fn a_profile_is_the_same_on_every_computer() {
        let (mut ana, mut leo, server, folder) = toca("perfil-igual");
        let who = leo.identity.as_ref().unwrap().key();
        let seen = |ana: &App| {
            let mut all = ana.hubs.lives[0].state.members.iter();
            all.find(|it| it.key == who).cloned()
        };
        leo.write_phrase("no computador".into());
        let _ = leo.update(Message::Mood(Mood::Busy));
        let _ = leo.update(Message::Nickname("Leonardo".into()));
        until([&mut ana, &mut leo], "Leo mudar", |ana, leo| {
            let kept = leo.hubs.lives[0].state.kept.is_some();
            kept && seen(ana).is_some_and(|it| {
                let is_new = it.name == "Leonardo" && it.phrase == "no computador";
                is_new && it.mood == Mood::Busy && it.face.is_some()
            })
        });

        let mut laptop = app("Leo velho");
        (laptop.seed, laptop.code) = (leo.seed, leo.code.clone());
        laptop.identity.clone_from(&leo.identity);
        laptop.computers.join(&leo.computers, leo.seed.unwrap());
        laptop.settings.servers.clone_from(&leo.settings.servers);
        // Os dois ao mesmo tempo, como um programa antigo: aqui importa só o que um conta ao outro.
        (laptop.session, leo.session) = Default::default();
        leo.reopen_hubs();
        // Vinculado: o principal é o outro.
        laptop.computers.shown.is_main = false;
        until([&mut laptop, &mut ana], "o laptop ficar igual", |laptop, ana| {
            let it = seen(ana).unwrap();
            assert!(it.name == "Leonardo" && !it.phrase.contains("velho"), "{it:?}");
            let mine = &laptop.settings.interface;
            let is_same = mine.nickname == "Leonardo" && mine.phrase == "no computador";
            is_same && laptop.chosen_mood() == Mood::Busy && laptop.portraits.mine().0.is_some()
        });
        assert_eq!(laptop.portraits.mine().0, leo.portraits.mine().0);

        // O laptop muda a frase e tira a foto. No outro, o que ele não mexeu continua.
        laptop.write_phrase("no laptop".into());
        laptop.change_photo(None);
        until([&mut laptop, &mut leo], "chegar ao outro", |_, leo| {
            leo.settings.interface.phrase == "no laptop" && leo.portraits.mine().0.is_none()
        });
        assert_eq!(leo.settings.interface.nickname, "Leonardo");
        assert_eq!(leo.chosen_mood(), Mood::Busy);
        let _ = leo.update(Message::Mood(Mood::Invisible));
        until([&mut laptop, &mut leo], "o status", |laptop, _| {
            laptop.chosen_mood() == Mood::Invisible
        });
        until([&mut ana, &mut laptop], "sumir para Ana", |ana, _| {
            seen(ana).is_some_and(|it| !it.online && it.face.is_none())
        });
        // Parados, não ficam mandando um ao outro.
        let at = |app: &App| app.settings.interface.look_at;
        let before = at(&leo);
        let start = Instant::now();
        until([&mut laptop, &mut leo], "um tempo", |_, _| {
            start.elapsed() > std::time::Duration::from_secs(3)
        });
        assert!(at(&leo) == before && at(&laptop) == before);
        drop((ana, leo, laptop, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Voltar anda pelos canais, fecha a busca antes de sair, e só então deixa o servidor.
    #[test]
    fn going_back_walks_through_the_channels() {
        let (mut ana, mut leo, server, folder) = toca("voltar");
        press(&mut ana, HubMessage::NewChannel("jogos".into()));
        press(&mut ana, HubMessage::AddChannel);
        until([&mut ana, &mut leo], "o canal", |ana, leo| {
            [ana, leo].iter().all(|app| app.hubs.lives[0].state.channels.len() == 2)
        });
        press(&mut leo, HubMessage::Go(None));
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        let _ = leo.handle(Message::Tick);
        let ids: Vec<_> = leo.hubs.lives[0].state.channels.iter().map(|it| it.id).collect();
        let at = |app: &App| app.hubs.page.and(app.hubs.lives[0].channel);
        assert_eq!(at(&leo), Some(ids[0]));
        press(&mut leo, HubMessage::Channel(ids[1]));
        press(&mut leo, HubMessage::Search("nada".into()));
        press(&mut leo, HubMessage::Find);
        until([&mut ana, &mut leo], "a busca", |_, leo| leo.hubs.lives[0].state.found.is_some());
        for (forward, channel) in [
            (false, Some(ids[1])),
            (false, Some(ids[0])),
            (false, None),
            (true, Some(ids[0])),
            (true, Some(ids[1])),
        ] {
            let _ = leo.handle(Message::Go(forward));
            assert_eq!(at(&leo), channel);
            assert!(leo.hubs.lives[0].state.found.is_none());
        }
        // Uma mensagem nova não traz de volta o que a busca achou.
        say(&mut ana, "cheguei");
        until([&mut ana, &mut leo], "a mensagem", |_, leo| {
            leo.hubs.lives[0].state.channels[0].last > 0
        });
        assert!(leo.hubs.lives[0].state.found.is_none());
        // Quem eu vejo online conta, mesmo que o servidor de encontro não saiba.
        leo.online = Some(nekoyobu_network::Online::open("localhost:9".into()));
        assert_eq!(leo.people_online(), Some(2));
        // Um bot, não: nem para os outros, nem na conta dele mesmo.
        let ana_key = ana.identity.as_ref().unwrap().key();
        let leo_key = leo.identity.as_ref().unwrap().key();
        let mark = |app: &mut App, key, on| {
            let mut members = app.hubs.lives[0].state.members.iter_mut();
            members.find(|it| it.key == key).unwrap().bot = on;
        };
        mark(&mut leo, ana_key, true);
        assert!(leo.people_online() == Some(1) && !leo.am_bot());
        // O servidor de encontro conta o programa de um bot marcado à mão. Um com chave não passa lá.
        assert_eq!(leo.people_among(4), 3);
        let ana_there = &mut leo.hubs.lives[0].state.members;
        ana_there.iter_mut().find(|it| it.key == ana_key).unwrap().made = true;
        assert_eq!((leo.people_among(4), leo.people_among(0)), (4, 1));
        mark(&mut leo, leo_key, true);
        assert!(leo.am_bot());
        mark(&mut leo, leo_key, false);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ana cria um convite com um cargo, Leo cola o endereço com ele e entra sem esperar. Quem escreve
    /// aparece para o outro, e o apelido só vale ali.
    #[test]
    fn an_invitation_is_pasted_with_the_address() {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let owner = ana.identity.as_ref().map(|it| it.key());
        let folder = std::env::temp_dir().join(format!("turma-convite-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let setup = Setup { port: 0, ..Setup::new("Toca", owner).unwrap() };
        let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let address = format!("127.0.0.1:{}", server.address.port());
        press(&mut ana, HubMessage::Address(address.clone()));
        press(&mut ana, HubMessage::Enter);
        let is_open = |app: &App| app.hubs.lives.first().is_some_and(|it| it.state.is_newest);
        until([&mut ana, &mut leo], "abrir", |ana, _| is_open(ana));
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Invite)));
        press(&mut ana, HubMessage::More(MoreMessage::Uses(Some(1))));
        press(&mut ana, HubMessage::More(MoreMessage::Invite));
        assert!(ana.hubs.dialog.is_none());
        until([&mut ana, &mut leo], "o convite", |ana, _| {
            ana.hubs.lives[0].state.invites.len() == 1
        });
        let code = ana.hubs.lives[0].state.invites[0].code.clone();
        press(&mut leo, HubMessage::Address(format!(" {address}#{code} ")));
        press(&mut leo, HubMessage::Enter);
        until([&mut ana, &mut leo], "entrar", |ana, leo| {
            is_open(leo) && ana.hubs.lives[0].state.members.len() == 2
        });
        assert_eq!(leo.settings.servers[0].address, address, "o convite não fica salvo");
        // Quem escreve aparece, some ao mandar, e só uma vez a cada tantos segundos.
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        let writers = |app: &App| {
            let state = &app.hubs.lives[0].state;
            let names: Vec<_> = state.writers(1).map(|it| it.name.clone()).collect();
            names
        };
        chat(&mut leo, ChatMessage::Draft("oi".into()));
        until([&mut ana, &mut leo], "escrever", |ana, _| writers(ana) == ["Leo"]);
        assert!(writers(&leo).is_empty());
        chat(&mut leo, ChatMessage::Style(crate::marks::Sign::Bold));
        assert_eq!(leo.hubs.lives[0].talk.chat.draft, "**oi**");
        chat(&mut leo, ChatMessage::Send);
        until([&mut ana, &mut leo], "mandar", |ana, _| {
            texts(ana) == ["**oi**"] && writers(ana).is_empty()
        });
        let who = leo.identity.as_ref().unwrap().key();
        press(&mut leo, HubMessage::More(MoreMessage::Nick(0, who)));
        press(&mut leo, HubMessage::More(MoreMessage::NickName("Leozinho".into())));
        press(&mut leo, HubMessage::More(MoreMessage::NickColor(Some(3))));
        press(&mut leo, HubMessage::More(MoreMessage::SaveNick));
        until([&mut ana, &mut leo], "o apelido", |ana, _| {
            let member = ana.hubs.lives[0].state.members.iter().find(|it| it.key == who).unwrap();
            member.name == "Leozinho" && member.color == Some(3)
        });
        assert_eq!(leo.settings.interface.nickname, "Leo");
        // De novo, o apelido vem no campo. O nome de sempre, não.
        press(&mut leo, HubMessage::More(MoreMessage::Nick(0, who)));
        assert_eq!(leo.hubs.more.nick, "Leozinho");
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Ana cria um bot, que se liga com a chave dele e põe uma música. Ela toca para quem está no canal,
    /// e quem fica parado vai para outro, mudo.
    #[test]
    fn a_bot_plays_and_who_rests_moves() {
        let (mut ana, mut leo, server, folder) = toca("bot-toca");
        let voice = ana.hubs.lives[0].state.voices[0].id;
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Bot)));
        press(&mut ana, HubMessage::More(MoreMessage::BotName("DJ".into())));
        press(&mut ana, HubMessage::More(MoreMessage::MakeBot));
        let key: nekoyobu_hub::BotKey =
            ana.hubs.more.made.as_ref().unwrap().to_string().parse().unwrap();
        until([&mut ana, &mut leo], "o bot", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.made && it.name == "DJ")
        });
        press(&mut ana, HubMessage::Open(None));
        assert!(ana.hubs.more.made.is_none(), "a chave não fica na tela");
        let me = key.key().unwrap();
        let place: nekoyobu_hub::Address = key.address.parse().unwrap();
        let bot = Client::open(place.clone(), me, "x".into(), Some(key.server), None);
        let tone: Vec<f32> =
            (0..480_u16).cycle().take(192_000).map(|at| f32::from(at) / 4800.0).collect();
        let file = nekoyobu_audio::note::pack(&tone).unwrap();
        press(&mut leo, HubMessage::EnterVoice(voice));
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        until([&mut ana, &mut leo], "a voz", |ana, _| {
            bot.with(|it| it.phase == Phase::Open)
                && ana.hubs.lives[0].state.voices[0].people.len() == 1
        });
        let sha256 =
            nekoyobu_hub::upload_bytes((&place, &key.key().unwrap(), key.server), &file).unwrap();
        bot.ask(Ask::Play(nekoyobu_hub::Music {
            voice,
            by: key.server,
            title: "Samba".into(),
            sha256,
            size: file.len() as u64,
            lasts: 4_000,
            at: 0,
            live: false,
            next: Vec::new(),
            skips: false,
            sleeve: None,
        }));
        until([&mut ana, &mut leo], "tocar", |_, leo| leo.is_music_playing());
        let (title, can_stop) =
            leo.my_music().map(|it| (it.music.title.clone(), it.can_stop)).unwrap();
        assert!(title == "Samba" && !can_stop && ana.my_music().is_none());
        // Ao vivo, sem arquivo: o som chega aos pedaços e o programa o vai gastando.
        let (title, sha256) = ("Rádio".into(), String::new());
        let by = key.server;
        let radio = nekoyobu_hub::Music {
            voice,
            by,
            title,
            sha256,
            size: 0,
            lasts: 0,
            at: 0,
            live: true,
            next: Vec::new(),
            skips: false,
            sleeve: None,
        };
        bot.ask(Ask::Play(radio));
        until([&mut ana, &mut leo], "trocar", |_, leo| {
            leo.my_music().is_some_and(|it| it.music.live) && leo.is_music_playing()
        });
        let packets = nekoyobu_audio::note::packets(&file);
        for some in packets.chunks(nekoyobu_hub::Piece::PACKETS) {
            bot.ask(Ask::Sound { voice, piece: nekoyobu_hub::Piece(some.to_vec()).write() });
        }
        let waiting = |leo: &App| leo.hubs.lives[0].state.streams[&voice].lock().unwrap().len();
        until([&mut ana, &mut leo], "chegar", |_, leo| waiting(leo) > 100);
        until([&mut ana, &mut leo], "gastar", |_, leo| waiting(leo) == 0);
        assert!(ana.hubs.lives[0].state.streams[&voice].lock().unwrap().is_empty());
        // Muda para mim, sem perder o volume. Mexer nele traz o som de volta.
        let sound = |app: &App| {
            let it = &app.settings.sounds;
            (it.music, it.music_off, it.music_now())
        };
        press(&mut leo, HubMessage::More(MoreMessage::MusicVolume(35)));
        press(&mut leo, HubMessage::More(MoreMessage::MuteMusic));
        assert_eq!(sound(&leo), (35, true, 0));
        press(&mut leo, HubMessage::More(MoreMessage::MuteMusic));
        assert_eq!(sound(&leo), (35, false, 35));
        press(&mut leo, HubMessage::More(MoreMessage::MuteMusic));
        press(&mut leo, HubMessage::More(MoreMessage::MusicVolume(20)));
        assert_eq!(sound(&leo), (20, false, 20));
        // O que ele escreve no chat da chamada aparece, e não avisa ninguém. O de uma pessoa avisa.
        let talk = ana.hubs.lives[0].state.voices[0].talk.clone().unwrap().id;
        let unread = |app: &App| app.home().voice_talk().map(|(.., it)| it);
        let last = |app: &App| {
            let pages = app.hubs.lives[0].state.pages.get(&talk);
            pages.and_then(|it| Some(it.all.last()?.post.text.clone())).unwrap_or_default()
        };
        let writes = |text: &str| {
            let me = key.key().unwrap();
            let post = nekoyobu_hub::Post::write(
                &me,
                key.server,
                (talk, journal::now()),
                text.into(),
                vec![],
            );
            bot.ask(Ask::Say { ticket: 1, post });
        };
        leo.news = None;
        writes("♪ Samba");
        until([&mut ana, &mut leo], "a mensagem do bot", |_, leo| last(leo) == "♪ Samba");
        assert!(unread(&leo) == Some(0) && leo.news.is_none());
        let place = ana.hubs.lives[0].state.key.unwrap();
        ana.post_in_hub(place, talk, "oi".into(), Vec::new(), None);
        until([&mut ana, &mut leo], "a da Ana", |_, leo| unread(leo) == Some(1));
        // Acabou, ou o bot saiu: silêncio.
        drop(bot);
        until([&mut ana, &mut leo], "parar", |_, leo| !leo.is_music_playing());
        // Um canal para quem está ausente.
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::NewVoice("longe".into()));
        press(&mut ana, HubMessage::AddVoice);
        until([&mut ana, &mut leo], "o canal", |_, leo| leo.hubs.lives[0].state.voices.len() == 2);
        let away = ana.hubs.lives[0].state.voices[1].id;
        let rest = nekoyobu_hub::Rest { voice: away, minutes: 5 };
        press(&mut ana, HubMessage::More(MoreMessage::Rest(Some(rest))));
        until([&mut ana, &mut leo], "a escolha", |_, leo| {
            leo.hubs.lives[0].state.rest == Some(rest)
        });
        let idle = Some(Duration::from_secs(301));
        // Quem falou há pouco, ou mexe no computador, fica onde está.
        leo.follow_rest(idle);
        leo.silent_since(Duration::from_secs(301));
        leo.follow_rest(Some(Duration::from_secs(10)));
        assert_eq!(leo.voice_place(), Some((0, voice)));
        leo.follow_rest(idle);
        assert_eq!(leo.voice_place(), Some((0, away)));
        assert!(matches!(&leo.stage, Stage::Call(call) if call.mute().is_mic_muted()));
        // Lá, já não há para onde ir.
        leo.follow_rest(idle);
        assert_eq!(leo.voice_place(), Some((0, away)));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Um lembrete espera a hora, avisa e leva à conversa.
    #[test]
    fn a_reminder_waits_and_leads_back() {
        let (mut ana, mut leo, server, folder) = toca("lembrete");
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        say(&mut ana, "**sábado** às ||nove||");
        until([&mut ana, &mut leo], "a mensagem", |ana, _| texts(ana).len() == 1);
        let id = ana.hubs.lives[0].state.pages[&1].all[0].id;
        let remind = |seconds| HubMessage::More(MoreMessage::Remind(Which::Post(id), seconds));
        press(&mut ana, remind(3600));
        assert!(ana.due().is_none() && ana.settings.reminders.len() == 1);
        press(&mut ana, remind(0));
        let (at, reminder) = ana.due().unwrap();
        assert_eq!((at, reminder.text.as_str()), (0, "sábado às ▒▒▒"));
        press(&mut ana, HubMessage::Go(None));
        press(&mut ana, HubMessage::More(MoreMessage::Remember(at)));
        assert_eq!(ana.hubs.page, Some(HubPage::Talk(0)));
        assert!(ana.due().is_none() && ana.settings.reminders.len() == 1);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo copia a pasta para outro computador, sem vincular: neste, a conta fecha, e quem entrou por último
    /// continua.
    #[test]
    fn the_last_computer_keeps_the_account() {
        let (mut ana, mut leo, server, folder) = toca("um-por-vez");
        let mut laptop = app("Leo");
        (laptop.seed, laptop.code) = (leo.seed, leo.code.clone());
        laptop.identity.clone_from(&leo.identity);
        laptop.computers.copy_for_test(&leo.computers);
        laptop.settings.servers.clone_from(&leo.settings.servers);
        until([&mut leo, &mut laptop], "dar lugar", |leo, _| {
            let step = leo.gate.as_ref().map(|gate| &gate.step);
            matches!(step, Some(crate::app::Step::Elsewhere))
        });
        let key = |app: &App| app.identity.as_ref().map(|it| it.key());
        assert!(key(&leo) != key(&laptop) && leo.hubs.lives.is_empty());
        until([&mut ana, &mut laptop], "continuar", |ana, laptop| {
            let state = &ana.hubs.lives[0].state;
            laptop.hubs.lives[0].state.phase == Phase::Open
                && state.members.iter().filter(|it| it.online).count() == 2
        });
        assert!(laptop.gate.is_none());
        // O quadro que explica fecha, e ficam os perfis.
        let _ = leo.update(Message::Gate(crate::app::GateMessage::Back));
        assert!(matches!(leo.gate.as_ref().unwrap().step, crate::app::Step::Choose));
        drop((ana, leo, laptop, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Vinculados, os dois ficam abertos, e a voz é de um só: entrar no outro pergunta antes.
    #[test]
    fn linked_devices_stay_open_and_only_one_speaks() {
        let (mut ana, mut leo, server, folder) = toca("juntos");
        let mut phone = app("Leo");
        (phone.seed, phone.code) = (leo.seed, leo.code.clone());
        phone.identity.clone_from(&leo.identity);
        phone.computers.join(&leo.computers, leo.seed.unwrap());
        leo.computers.follow_for_test(&phone.computers);
        phone.settings.servers.clone_from(&leo.settings.servers);
        let is_open =
            |app: &App| app.hubs.lives.first().is_some_and(|live| live.state.phase == Phase::Open);
        until([&mut leo, &mut phone], "os dois abertos", |leo, phone| {
            is_open(leo) && is_open(phone)
        });
        let voice = ana.hubs.lives[0].state.voices[0].id;
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        until([&mut leo, &mut phone], "o celular saber", |_, phone| phone.speaks_elsewhere());
        assert!(leo.voice_place().is_some() && !leo.speaks_elsewhere());
        press(&mut phone, HubMessage::JoinVoice(0, voice));
        assert!(phone.voice_place().is_none(), "entrou sem perguntar");
        assert!(matches!(phone.hubs.dialog, Some(HubDialog::Switch)));
        press(&mut phone, HubMessage::Switch);
        until([&mut leo, &mut phone], "trocar", |leo, phone| {
            leo.voice_place().is_none() && phone.voice_place().is_some()
        });
        assert!(leo.gate.is_none() && is_open(&leo) && is_open(&phone));
        until([&mut ana, &mut phone], "Ana ver um só", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.len() == 1
        });
        drop((ana, leo, phone, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Leo só lê, escreve e fala depois do PIN, e tudo fecha de novo quando ele muda.
    #[test]
    fn a_pin_opens_a_channel_and_its_talk() {
        let (mut ana, mut leo, server, folder) = toca("porta");
        let say = |app: &mut App, message| press(app, HubMessage::Door(message));
        let text = Sign::Text(ana.hubs.lives[0].state.channels[0].id);
        let voice = ana.hubs.lives[0].state.voices[0].id;
        chat(&mut ana, ChatMessage::Draft("a senha do wi-fi".into()));
        chat(&mut ana, ChatMessage::Send);
        until([&mut ana, &mut leo], "Leo ler", |_, leo| texts(leo).len() == 1);
        for of in [text, Sign::Voice(voice)] {
            say(&mut ana, DoorMessage::Pin("2468".into()));
            say(&mut ana, DoorMessage::Lock(of));
        }
        let locked = |app: &App| {
            let state = &app.hubs.lives[0].state;
            (state.channels[0].locked == Some(true), state.voices[0].locked == Some(true))
        };
        until([&mut ana, &mut leo], "trancar", |_, leo| locked(leo) == (true, true));
        assert_eq!(locked(&ana), (false, false));
        assert!(!leo.hubs.lives[0].state.pages.contains_key(&1), "o que já tinha vindo some");
        say(&mut leo, DoorMessage::Pin("1111".into()));
        say(&mut leo, DoorMessage::Unlock(0, text));
        until([&mut ana, &mut leo], "o errado", |_, leo| {
            let wrong = leo.t().profiles.pin_wrong;
            leo.news.as_ref().is_some_and(|(words, _)| words == wrong)
        });
        say(&mut leo, DoorMessage::Pin("2468".into()));
        say(&mut leo, DoorMessage::Unlock(0, text));
        until([&mut ana, &mut leo], "ler de novo", |_, leo| texts(leo).len() == 1);

        // Na voz, o PIN é pedido ao clicar, e com ele a pessoa já entra.
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        assert_eq!(leo.hubs.dialog, Some(HubDialog::Pin(0, Sign::Voice(voice))));
        assert!(leo.voice_place().is_none());
        say(&mut leo, DoorMessage::Pin("2468".into()));
        say(&mut leo, DoorMessage::Unlock(0, Sign::Voice(voice)));
        until([&mut ana, &mut leo], "entrar na voz", |_, leo| {
            leo.voice_place() == Some((0, voice)) && leo.hubs.dialog.is_none()
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Quem cuida de um servidor faz pelo celular o mesmo que pelo computador, e quem não cuida não vê a tela.
    #[test]
    fn the_phone_manages_a_server() {
        use nekoyobu_hub::{Penalty, Power};
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Deed, Desk, Standing};
        use nekoyobu_storage::Store;
        nekoyobu_audio::silence();
        let folder = std::env::temp_dir().join(format!("turma-cuida-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let owner = ana.identity.as_ref().map(|it| it.key());
        let setup = Setup::new("Toca", owner).unwrap();
        let setup = Setup { port: 0, approval: false, home: Some(false), ..setup };
        let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let address = format!("127.0.0.1:{}", server.address.port());
        for app in [&mut ana, &mut leo] {
            app.computers.begin(app.seed.unwrap());
            press(app, HubMessage::Address(address.clone()));
            press(app, HubMessage::Enter);
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            ana.hubs.lives[0].state.members.len() == 2 && leo.hubs.lives[0].state.voices.len() == 1
        });

        let place = folder.join("celular");
        let store = Store::at(&place);
        store.adopt(&PublicKey([7; 32]).to_string()).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Bia".into();
        store.save(&settings).unwrap();
        let phone = std::cell::RefCell::new(Phone::at(leo.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        tap(Tap::Open {
            folder: place.to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        tap(Tap::Enter { place: address.clone() });
        until([&mut ana, &mut leo], "o celular entrar", |ana, _| {
            tap(Tap::Look).hubs[0].standing == Standing::Open
                && ana.hubs.lives[0].state.members.len() == 3
        });
        // Sem cuidar de nada, a tela não abre, e pedir não adianta.
        assert!(!tap(Tap::Look).hubs[0].can_manage);
        assert!(tap(Tap::Manage { hub: Some(0) }).desk.is_none());
        let deed = |what: Deed| tap(Tap::Deed { hub: 0, what });
        deed(Deed::NewChannel { name: "invasão".into(), is_text: true });
        // A recusa volta antes de ela poder: senão, o pedido chegaria já como administradora.
        until([&mut ana, &mut leo], "a recusa", |_, _| {
            tap(Tap::Look).hubs[0].trouble == Some(nekoyobu_mobile::Trouble::NotAllowed)
        });

        let key = |ana: &App, name: &str| {
            let members = &ana.hubs.lives[0].state.members;
            members.iter().find(|it| it.name == name).unwrap().key
        };
        let (bia, his) = (key(&ana, "Bia"), key(&ana, "Leo"));
        press(&mut ana, HubMessage::SetRole(bia, Role::Admin));
        until([&mut ana, &mut leo], "virar administradora", |_, _| tap(Tap::Look).desk.is_some());
        let desk = || tap(Tap::Look).desk.unwrap();
        let first = desk();
        assert!(first.is_admin && first.can_people && first.can_channels && first.has_megaphone);
        assert!(first.channels.iter().all(|it| it.name != "invasão"), "{:?}", first.channels);
        // Está abaixo da dona, e acima dos membros.
        let human = |desk: &Desk, name: &str| {
            desk.members.iter().find(|it| it.name == name).unwrap().clone()
        };
        assert!(!human(&first, "Ana").can_rule && human(&first, "Leo").can_rule);
        assert!(human(&first, "Bia").is_me && !human(&first, "Leo").can_raise);
        assert_eq!(first.members[0].role, "owner");
        let leo_key = human(&first, "Leo").key;

        // Canais: criar, mudar o nome sem mexer no resto, e apagar.
        deed(Deed::NewChannel { name: "avisos".into(), is_text: true });
        deed(Deed::NewChannel { name: "jogos".into(), is_text: false });
        until([&mut ana, &mut leo], "os canais", |ana, _| {
            let state = &ana.hubs.lives[0].state;
            state.channels.iter().any(|it| it.name == "avisos") && state.voices.len() == 2
        });
        until([&mut ana, &mut leo], "no celular", |_, _| desk().channels.len() >= 4);
        let find = |name: &str| desk().channels.into_iter().find(|it| it.name == name).unwrap();
        let (text, voice) = (find("avisos"), find("jogos"));
        deed(Deed::RenameChannel { id: text.id, is_text: true, name: "novidades".into() });
        deed(Deed::DropChannel { id: voice.id, is_text: false });
        until([&mut ana, &mut leo], "mudar", |ana, _| {
            let state = &ana.hubs.lives[0].state;
            state.voices.len() == 1 && state.channels.iter().any(|it| it.name == "novidades")
        });

        // Um cargo, com poder, para Leo.
        deed(Deed::NewGrade { name: "Moderador".into() });
        until([&mut ana, &mut leo], "o cargo", |_, _| desk().grades.len() == 1);
        let grade = desk().grades[0].clone();
        let powers = vec![Power::Messages];
        let name = "Guarda".to_owned();
        deed(Deed::ChangeGrade { id: grade.id, name, color: 200, powers: powers.clone() });
        deed(Deed::Grant { key: leo_key.clone(), grades: vec![grade.id, 999] });
        until([&mut ana, &mut leo], "o cargo dele", |ana, _| {
            let state = &ana.hubs.lives[0].state;
            let him = state.members.iter().find(|it| it.key == his).unwrap();
            him.grades == [grade.id]
                && state.grades[0].name == "Guarda"
                && state.grades[0].powers == powers
        });

        // Convite, regras, megafone e o nome do servidor.
        deed(Deed::Invite { hours: Some(24), uses: Some(3), grade: Some(grade.id) });
        until([&mut ana, &mut leo], "o convite", |_, _| desk().invites.len() == 1);
        let pass = desk().invites[0].clone();
        assert_eq!(pass.link, format!("{address}#{}", pass.code));
        assert!(pass.left == Some(3) && pass.until.is_some());
        assert_eq!(pass.grade.as_deref(), Some("Guarda"));
        deed(Deed::DropInvite { code: pass.code });
        deed(Deed::Rules { text: "Sem spam".into() });
        deed(Deed::Shout { text: " Hoje tem jogo ".into(), seconds: None });
        until([&mut ana, &mut leo], "tudo chegar", |ana, _| {
            let state = &ana.hubs.lives[0].state;
            state.invites.is_empty()
                && state.order.as_ref().is_some_and(|it| it.text == "Sem spam")
                && state.shout.as_ref().is_some_and(|it| it.text == "Hoje tem jogo")
        });
        assert_eq!(desk().rules.as_deref(), Some("Sem spam"));
        deed(Deed::HushShout);

        // De castigo, perdoado, banido, e de volta à porta.
        let punish = |penalty| Deed::Punish {
            key: leo_key.clone(),
            penalty,
            hours: Some(24),
            reason: "spam".into(),
        };
        deed(punish(Penalty::Mute));
        until([&mut ana, &mut leo], "de castigo", |_, _| human(&desk(), "Leo").is_punished);
        deed(Deed::Pardon { key: leo_key.clone() });
        until([&mut ana, &mut leo], "perdoado", |_, _| !human(&desk(), "Leo").is_punished);
        deed(punish(Penalty::Ban));
        until([&mut ana, &mut leo], "banido", |_, _| {
            desk().banned.len() == 1 && desk().members.len() == 2
        });
        assert_eq!(desk().banned[0].key, leo_key);
        deed(Deed::Unban { key: leo_key.clone() });
        until([&mut ana, &mut leo], "liberado", |_, _| desk().banned.is_empty());

        // O que só a administração lê, e o que está fixado no canal.
        let post = |text: &str| {
            tap(Tap::Post { text: text.into(), files: Vec::new(), reply: None });
        };
        let text = tap(Tap::Look).hubs[0].groups[0].rooms[0].id;
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        assert!(tap(Tap::Look).talk.unwrap().pins.is_none());
        tap(Tap::Pins { on: true });
        let pins = || tap(Tap::Look).talk.unwrap().pins.unwrap();
        post("/admin-pin Olho no spam");
        until([&mut ana, &mut leo], "o lembrete", |_, _| pins().staff.len() == 1);
        let all = pins();
        assert!(all.staff[0].text == "Olho no spam" && all.here.is_empty() && all.can_drop);
        assert!(tap(Tap::Look).talk.unwrap().messages.iter().all(|it| !it.text.contains("Olho")));
        tap(Tap::Unpin { id: all.staff[0].id, is_staff: true });
        until([&mut ana, &mut leo], "sem lembrete", |_, _| pins().staff.is_empty());
        tap(Tap::Page { hub: Some(0), text: None });

        // O que o servidor confere por si.
        assert!(desk().adult_for == Some(Vec::new()) && desk().arrivals == Some(0));
        let most = desk().ceilings[1];
        deed(Deed::Screens { height: most.height, fps: most.fps });
        deed(Deed::Arrivals { most: 2 });
        until([&mut ana, &mut leo], "os limites", |_, _| {
            desk().screens == Some(most) && desk().arrivals == Some(2)
        });
        let grade = desk().grades[0].id;
        deed(Deed::AdultFor { grades: vec![grade] });
        until([&mut ana, &mut leo], "+18 por cargo", |ana, _| {
            let rules = ana.hubs.lives[0].state.rules.as_ref();
            desk().adult_for == Some(vec![grade])
                && rules.is_some_and(|it| it.adult_for == Some(vec![grade]))
        });

        // Uma sala dela, com PIN. Só uma por pessoa.
        assert_eq!(desk().rooms, Some(false));
        assert!(!tap(Tap::Look).hubs[0].can_open_room);
        deed(Deed::Rooms { on: true });
        until([&mut ana, &mut leo], "salas", |_, _| tap(Tap::Look).hubs[0].can_open_room);
        let make =
            |pin: &str| tap(Tap::OpenRoom { hub: 0, name: "Da Bia".into(), pin: pin.into() });
        assert_eq!(make("12").hubs[0].trouble, Some(nekoyobu_mobile::Trouble::PinSize));
        make("1234");
        let room = || {
            let groups = tap(Tap::Look).hubs[0].groups.clone();
            groups.into_iter().flat_map(|it| it.rooms).find(|it| it.is_passing)
        };
        until([&mut ana, &mut leo], "a sala", |_, _| room().is_some());
        let mine = room().unwrap();
        assert!(mine.name == "Da Bia" && mine.can_close && !mine.is_locked);
        assert!(!tap(Tap::Look).hubs[0].can_open_room);
        make("");
        until([&mut ana, &mut leo], "a segunda", |_, _| {
            tap(Tap::Look).hubs[0].trouble == Some(nekoyobu_mobile::Trouble::HasRoom)
        });
        tap(Tap::CloseRoom { hub: 0, channel: mine.id });
        until([&mut ana, &mut leo], "fechar a sala", |_, _| room().is_none());

        // Sem a administração, a tela fecha sozinha.
        press(&mut ana, HubMessage::SetRole(bia, Role::Member));
        until([&mut ana, &mut leo], "fechar", |_, _| tap(Tap::Look).desk.is_none());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Bia só tem o celular: entra no servidor de Ana com o convite, aceita as regras, manda e recebe arquivos,
    /// conversa no canal de voz, confirma a idade e sai.
    #[test]
    fn the_phone_enters_a_new_server_and_trades_files() {
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Outgoing, Shown, Standing, Trouble};
        use nekoyobu_storage::Store;
        nekoyobu_audio::silence();
        let folder = std::env::temp_dir().join(format!("turma-novo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(folder.join("sai")).unwrap();
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let owner = ana.identity.as_ref().map(|it| it.key());
        let setup = Setup::new("Toca", owner).unwrap();
        let setup = Setup { port: 0, home: Some(false), ..setup };
        let server = Server::start(&folder, &setup, &[Ipv4Addr::LOCALHOST.into()]).unwrap();
        let address = format!("127.0.0.1:{}", server.address.port());
        ana.computers.begin(ana.seed.unwrap());
        press(&mut ana, HubMessage::Address(address.clone()));
        press(&mut ana, HubMessage::Enter);
        until([&mut ana, &mut leo], "abrir", |ana, _| ana.hubs.lives[0].state.voices.len() == 1);
        let text = ana.hubs.lives[0].state.channels[0].id;
        let talk = ana.hubs.lives[0].state.voices[0].talk.as_ref().unwrap().id;
        ana.hubs.lives[0].ask(Ask::Order { text: "Sem spam".into(), fresh: 0 });
        ana.hubs.lives[0].ask(Ask::Invite { hours: None, uses: None, grade: None });
        until([&mut ana, &mut leo], "o convite", |ana, _| {
            ana.hubs.lives[0].state.invites.len() == 1
        });
        let code = ana.hubs.lives[0].state.invites[0].code.clone();

        let place = folder.join("celular");
        let store = Store::at(&place);
        store.adopt(&PublicKey([9; 32]).to_string()).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Bia".into();
        store.save(&settings).unwrap();
        let phone = std::cell::RefCell::new(Phone::at(leo.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        tap(Tap::Open {
            folder: place.to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        let shown = tap(Tap::Enter { place: "o servidor da Ana".into() });
        assert!(shown.trouble == Some(Trouble::BadServer) && shown.hubs.is_empty());
        // Sem o convite, espera. Com ele, entra, sem repetir o servidor na lista.
        let shown = tap(Tap::Enter { place: address.clone() });
        assert_eq!((shown.trouble, shown.entered, shown.hubs.len()), (None, Some(0), 1));
        let shown = tap(Tap::Page { hub: Some(0), text: None });
        assert_eq!(shown.entered, None);
        until([&mut ana, &mut leo], "esperar", |_, _| {
            sees(&|it| it.hubs[0].standing == Standing::Waiting)
        });
        let shown = tap(Tap::Enter { place: format!(" {address}#{code} ") });
        assert_eq!(shown.hubs.len(), 1);
        until([&mut ana, &mut leo], "as regras", |_, _| {
            sees(&|it| {
                let hub = &it.hubs[0];
                hub.standing == Standing::Open && hub.order.as_deref() == Some("Sem spam")
            })
        });
        tap(Tap::Agree { hub: 0 });
        until([&mut ana, &mut leo], "aceitas", |_, _| sees(&|it| it.hubs[0].order.is_none()));

        // Uma imagem com a versão leve e um arquivo, na mesma mensagem.
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        until([&mut ana, &mut leo], "a conversa", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.is_ready && it.can_write))
        });
        let write = |name: &str, data: &[u8]| {
            let path = folder.join("sai").join(name);
            std::fs::write(&path, data).unwrap();
            path
        };
        let (big, leve) = (vec![7; 700_000], vec![8; 5_000]);
        let picture = write("praia.jpg", &big);
        let small = Some(write("praia.jpg.leve", &leve));
        let map = write("mapa.zip", b"mapa");
        let gone = write("vazio.txt", b"");
        let files = vec![Outgoing { path: gone, small: None }];
        let shown = tap(Tap::Post { text: String::new(), files, reply: None });
        assert!(shown.hubs[0].trouble == Some(Trouble::TooBig));
        let files = vec![
            Outgoing { path: picture.clone(), small },
            Outgoing { path: map.clone(), small: None },
        ];
        let shown = tap(Tap::Post { text: "olha".into(), files, reply: None });
        assert_eq!(shown.talk.unwrap().sending.unwrap().count, 2);
        press(&mut ana, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "chegar a Ana", |ana, _| {
            tap(Tap::Look);
            texts(ana) == ["olha"]
        });
        let post = ana.hubs.lives[0].state.pages[&text].all[0].post.clone();
        let names: Vec<_> = post.files.iter().map(|it| (&*it.name, it.size)).collect();
        assert_eq!(names, [("praia.jpg", 700_000), ("mapa.zip", 4)]);
        assert_eq!(post.small.unwrap().all, [nekoyobu_hub::sha256(&leve), String::new()]);
        until([&mut ana, &mut leo], "a leve no celular", |_, _| {
            sees(&|it| {
                let talk = it.talk.as_ref().unwrap();
                talk.sending.is_none() && talk.messages[0].files[0].picture.is_some()
            })
        });
        assert!(!picture.exists() && !map.exists(), "as cópias ficaram");

        // Um de Ana, que só vem quando Bia pede.
        let from_ana = write("receita.pdf", &vec![3; 400_000]);
        let (key, me) = (ana.hubs.lives[0].state.key.unwrap(), ana.my_key().unwrap());
        let at = address.parse().unwrap();
        let sent = upload((&at, &me, key), &from_ana, "receita.pdf".into(), |_| true).unwrap();
        assert!(ana.say_in_hub(key, text, String::new(), vec![sent]).is_some());
        until([&mut ana, &mut leo], "o de Ana", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.messages.len() == 2))
        });
        let file = tap(Tap::Look).talk.unwrap().messages[1].files[0].clone();
        assert!(file.path.is_none() && file.percent.is_none() && file.name == "receita.pdf");
        tap(Tap::Take { key: file.key });
        let mut path = None;
        until([&mut ana, &mut leo], "trazer", |_, _| {
            path = tap(Tap::Look).talk.unwrap().messages[1].files[0].path.clone();
            path.is_some()
        });
        assert_eq!(std::fs::read(path.unwrap()).unwrap(), vec![3; 400_000]);

        // A conversa do canal de voz, por ler na lista e lida ao abrir.
        press(&mut ana, HubMessage::OpenChannel(0, talk));
        say(&mut ana, "na voz");
        let voice_of = |it: &Shown| {
            let mut all = it.hubs[0].groups.iter().flat_map(|group| &group.rooms);
            all.find(|room| room.talk == Some(talk)).cloned().unwrap()
        };
        until([&mut ana, &mut leo], "por ler", |_, _| sees(&|it| voice_of(it).unread == 1));
        let voice = voice_of(&tap(Tap::Look)).id;
        tap(Tap::Sit { hub: 0, channel: voice, muted: true, deafened: false });
        let here = tap(Tap::Look).here.unwrap();
        assert_eq!((here.hub, here.talk, here.unread), (0, Some(talk), 1));
        tap(Tap::Page { hub: Some(0), text: Some(talk) });
        until([&mut ana, &mut leo], "lida", |_, _| {
            sees(&|it| {
                it.here.as_ref().is_some_and(|it| it.unread == 0)
                    && it.talk.as_ref().is_some_and(|it| it.messages.len() == 1)
            })
        });
        tap(Tap::Post { text: "ouvi".into(), files: Vec::new(), reply: None });
        until([&mut ana, &mut leo], "a resposta", |ana, _| {
            tap(Tap::Look);
            texts(ana) == ["na voz", "ouvi"]
        });
        tap(Tap::Leave);

        // O que é para maiores só aparece depois de dizer que pode ver.
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        ana.hubs.lives[0].ask(Ask::Adult { of: Sign::Text(text), on: true });
        until([&mut ana, &mut leo], "perguntar", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.asks_age && it.messages.is_empty()))
        });
        let shown = tap(Tap::Grow { hub: 0, channel: text, is_text: true });
        let shown = shown.talk.unwrap();
        assert!(!shown.asks_age && shown.messages.len() == 2);

        let shown = tap(Tap::Quit { hub: 0 });
        assert!(shown.hubs.is_empty() && shown.talk.is_none());
        until([&mut ana, &mut leo], "Bia sair", |ana, _| {
            tap(Tap::Look);
            ana.hubs.lives[0].state.members.len() == 1
        });
        assert!(Store::at(&place).load().servers.is_empty());
        drop((phone, ana, leo, server));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Bia, no celular, responde, muda e apaga o que escreveu, bloqueia Leo, ouve a música do robô e toca um som.
    #[test]
    #[allow(clippy::too_many_lines)]
    fn the_phone_answers_changes_blocks_and_hears() {
        use nekoyobu_hub::{BotKey, Music, Piece};
        use nekoyobu_mobile::{App as Phone, Ask as Tap, Shown};
        use nekoyobu_storage::Store;
        nekoyobu_audio::silence();
        let (mut ana, mut leo, server, folder) = toca("celular-responde");
        let address = format!("127.0.0.1:{}", server.address.port());
        let place = folder.join("celular");
        let store = Store::at(&place);
        store.adopt(&PublicKey([9; 32]).to_string()).unwrap();
        let mut settings = nekoyobu_storage::Settings::default();
        settings.interface.nickname = "Bia".into();
        store.save(&settings).unwrap();
        let phone = std::cell::RefCell::new(Phone::at(leo.servers[0].clone()));
        let tap = |tap: Tap| phone.borrow_mut().answer(tap);
        let sees = |done: &dyn Fn(&Shown) -> bool| done(&tap(Tap::Look));
        tap(Tap::Open {
            folder: place.to_str().unwrap().to_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        tap(Tap::Enter { place: address });
        let text = ana.hubs.lives[0].state.channels[0].id;
        let voice = ana.hubs.lives[0].state.voices[0].id;
        until([&mut ana, &mut leo], "entrar", |_, _| {
            sees(&|it| it.hubs.len() == 1 && !it.hubs[0].groups.is_empty())
        });
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        say(&mut ana, "**sábado** às nove?");
        let talk = || tap(Tap::Look).talk.unwrap().messages;
        until([&mut ana, &mut leo], "a de Ana", |_, _| {
            sees(&|it| it.talk.as_ref().is_some_and(|it| it.messages.len() == 1))
        });
        let hers = talk().remove(0);
        assert!(hers.can_answer && !hers.can_erase && hers.draft.is_none());
        let reply = Some(hers.id);
        tap(Tap::Post { text: "fechdo".into(), files: Vec::new(), reply });
        until([&mut ana, &mut leo], "a resposta", |ana, _| {
            tap(Tap::Look);
            texts(ana) == ["**sábado** às nove?", "fechdo"]
        });
        let said = ana.hubs.lives[0].visible().last().unwrap().clone();
        assert_eq!(said.quoted.unwrap().id, hers.id);
        until([&mut ana, &mut leo], "no celular", |_, _| {
            talk().last().is_some_and(|it| !it.is_waiting)
        });
        let mine = talk().pop().unwrap();
        let quote = mine.quote.unwrap();
        assert_eq!((&*quote.name, &*quote.text), ("Ana", "sábado às nove?"));
        assert!(mine.can_erase && mine.draft.as_deref() == Some("fechdo") && !mine.is_edited);
        // Vazia, não muda nada. A de outra pessoa, também não.
        tap(Tap::Rewrite { id: mine.id, text: "  ".into() });
        tap(Tap::Rewrite { id: hers.id, text: "domingo".into() });
        tap(Tap::Rewrite { id: mine.id, text: "**fechado**".into() });
        until([&mut ana, &mut leo], "mudar", |ana, _| {
            let last = talk().pop().unwrap();
            last.is_edited
                && last.text == "fechado"
                && last.draft.as_deref() == Some("**fechado**")
                && ana.hubs.lives[0].visible().last().unwrap().text() == "**fechado**"
        });
        assert_eq!(ana.hubs.lives[0].visible()[0].text(), "**sábado** às nove?");
        tap(Tap::Erase { id: mine.id });
        until([&mut ana, &mut leo], "apagar", |ana, _| texts(ana).len() == 1 && talk().len() == 1);

        // O que Leo escreve some com o bloqueio, e volta sem ele.
        say(&mut leo, "oi Bia");
        until([&mut ana, &mut leo], "a de Leo", |_, _| talk().len() == 2);
        let key = talk().pop().unwrap().by;
        tap(Tap::Block { key: key.clone(), name: "Leo".into(), on: true });
        let shown = tap(Tap::Look);
        assert!(shown.blocked.len() == 1 && shown.blocked[0].name == "Leo");
        assert_eq!(shown.talk.unwrap().messages.len(), 1);
        tap(Tap::Page { hub: None, text: None });
        say(&mut leo, "@Bia responde");
        until([&mut ana, &mut leo], "mais uma", |ana, _| texts(ana).len() == 3);
        std::thread::sleep(Duration::from_millis(400));
        let shown = tap(Tap::Look);
        assert!(shown.alerts.is_empty() && shown.hubs[0].unread == 0, "{:?}", shown.alerts);
        tap(Tap::Block { key, name: String::new(), on: false });
        assert!(tap(Tap::Look).blocked.is_empty());
        until([&mut ana, &mut leo], "o aviso", |_, _| sees(&|it| it.alerts.len() == 1));
        tap(Tap::Page { hub: Some(0), text: Some(text) });
        say(&mut leo, "🐱 é com @Ana");
        until([&mut ana, &mut leo], "as marcas", |_, _| talk().len() == 4);
        let marks: Vec<_> = talk().iter().map(|it| (it.marks.clone(), it.calls_me)).collect();
        // O gato conta por dois, como no Kotlin.
        let wanted =
            [(vec![], false), (vec![], false), (vec![(0, 4)], true), (vec![(9, 13)], false)];
        assert_eq!(marks, wanted);

        // Um robô toca um arquivo, e depois ao vivo.
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::Open(Some(HubDialog::Bot)));
        press(&mut ana, HubMessage::More(MoreMessage::BotName("DJ".into())));
        press(&mut ana, HubMessage::More(MoreMessage::MakeBot));
        let bot_key: BotKey = ana.hubs.more.made.as_ref().unwrap().to_string().parse().unwrap();
        until([&mut ana, &mut leo], "o robô", |ana, _| {
            ana.hubs.lives[0].state.members.iter().any(|it| it.made)
        });
        let at: nekoyobu_hub::Address = bot_key.address.parse().unwrap();
        let me = || bot_key.key().unwrap();
        let bot = Client::open(at.clone(), me(), "x".into(), Some(bot_key.server), None);
        let tone: Vec<f32> =
            (0..480_u16).cycle().take(192_000).map(|at| f32::from(at) / 4800.0).collect();
        let file = nekoyobu_audio::note::pack(&tone).unwrap();
        let shown = tap(Tap::Sit { hub: 0, channel: voice, muted: true, deafened: false });
        assert!(shown.tune.is_none() && shown.chat.is_none());
        press(&mut ana, HubMessage::JoinVoice(0, voice));
        until([&mut ana, &mut leo], "na voz", |ana, _| {
            tap(Tap::Look);
            bot.with(|it| it.phase == Phase::Open)
                && ana.hubs.lives[0].state.voices[0].people.len() == 2
        });
        let sha256 = nekoyobu_hub::upload_bytes((&at, &me(), bot_key.server), &file).unwrap();
        let samba = Music {
            voice,
            by: bot_key.server,
            title: "Samba".into(),
            sha256,
            size: file.len() as u64,
            lasts: 4_000,
            at: 0,
            live: false,
            next: Vec::new(),
            skips: false,
            sleeve: None,
        };
        bot.ask(Ask::Play(samba.clone()));
        until([&mut ana, &mut leo], "tocar", |_, _| {
            sees(&|it| it.tune.as_ref().is_some_and(|it| it.title == "Samba" && it.by == "DJ"))
                && phone.borrow().is_music_playing()
        });
        bot.ask(Ask::Play(Music { title: "Rádio".into(), live: true, lasts: 0, ..samba }));
        until([&mut ana, &mut leo], "ao vivo", |_, _| {
            sees(&|it| it.tune.as_ref().is_some_and(|it| it.title == "Rádio"))
                && phone.borrow().is_music_playing()
        });
        for some in nekoyobu_audio::note::packets(&file).chunks(Piece::PACKETS) {
            bot.ask(Ask::Sound { voice, piece: Piece(some.to_vec()).write() });
        }
        assert_eq!(tap(Tap::MusicVolume { percent: 35 }).tune.unwrap().volume, 35);
        assert_eq!(Store::at(&place).load().sounds.music, 35);
        drop(bot);
        until([&mut ana, &mut leo], "parar", |_, _| {
            sees(&|it| it.tune.is_none()) && !phone.borrow().is_music_playing()
        });

        // Um som do grupo, tocado pelo celular, sai nos dois.
        let wave = folder.join("Buzina.wav");
        std::fs::write(&wave, include_bytes!("../../../../assets/sounds/ringing.wav")).unwrap();
        let key = ana.hubs.lives[0].state.key.unwrap();
        let (_, address, me) = ana.hub_place(key).unwrap();
        let sent = extra::send_sound((&address, &me, key), &wave);
        press(&mut ana, HubMessage::Extra(ExtraMessage::SoundSent(key, "Buzina".into(), sent)));
        until([&mut ana, &mut leo], "o som na lista", |_, _| {
            sees(&|it| it.here.as_ref().is_some_and(|it| it.sounds.len() == 1))
        });
        let sound = tap(Tap::Look).here.unwrap().sounds.remove(0);
        assert_eq!(sound.name, "Buzina");
        tap(Tap::PlaySound { id: sound.id });
        until([&mut ana, &mut leo], "tocar nos dois", |ana, _| {
            tap(Tap::Look);
            ana.hubs.jingles.heard() == 1 && phone.borrow().sounds_heard() == 1
        });
        // O volume de Ana fica salvo, e só vale aqui.
        until([&mut ana, &mut leo], "Ana na chamada", |_, _| {
            sees(&|it| it.people.iter().any(|it| it.name == "Ana" && it.key.is_some()))
        });
        let person = tap(Tap::Look).people.into_iter().find(|it| it.name == "Ana").unwrap();
        assert!(person.volume == 100 && person.key.is_some());
        let shown = tap(Tap::Loudness { person: person.id, percent: 140, is_screen: false });
        assert_eq!(shown.people.iter().find(|it| it.name == "Ana").unwrap().volume, 140);
        tap(Tap::Leave);
        drop((phone, ana, leo, server));
        let _ = std::fs::remove_dir_all(folder);
    }

    /// Leo confirma uma vez o que Ana marcou como +18. Ela, que marcou, não precisa.
    #[test]
    fn what_is_for_adults_asks_once() {
        use super::super::adult::{AdultMessage, missing};
        let (mut ana, mut leo, server, folder) = toca("adultos");
        let text = Sign::Text(ana.hubs.lives[0].state.channels[0].id);
        let voice = ana.hubs.lives[0].state.voices[0].id;
        let of_voice = Sign::Voice(voice);
        let asks = |app: &App, of| missing(&app.settings.servers[0], &app.hubs.lives[0], of);
        for of in [text, of_voice] {
            press(&mut ana, HubMessage::Adult(AdultMessage::Mark(of, true)));
        }
        until([&mut ana, &mut leo], "marcar", |ana, leo| {
            let marked = |app: &App| {
                let rules = app.hubs.lives[0].state.rules.as_ref();
                rules.is_some_and(|it| it.is_adult(text) && it.is_adult(of_voice))
            };
            marked(ana) && marked(leo)
        });
        assert_eq!((asks(&ana, text), asks(&leo, text)), (None, Some(text)));
        // Voltar leva de onde a pessoa veio, sem confirmar nada.
        let say = |app: &mut App, message| drop(app.handle(message));
        say(&mut leo, Message::Hub(HubMessage::Go(None)));
        say(&mut leo, Message::Hub(HubMessage::Go(Some(HubPage::Talk(0)))));
        assert!(leo.is_age_asked() && !ana.is_age_asked());
        say(&mut leo, Message::Hub(HubMessage::Adult(AdultMessage::Back)));
        assert!(leo.hubs.page.is_none() && asks(&leo, text) == Some(text));
        press(&mut leo, HubMessage::Adult(AdultMessage::Confirm(0, text, None)));
        assert_eq!((asks(&leo, text), asks(&leo, of_voice)), (None, Some(of_voice)));
        // Na voz, pergunta ao clicar. Confirmado, a pessoa já entra.
        press(&mut leo, HubMessage::JoinVoice(0, voice));
        assert_eq!(leo.hubs.dialog, Some(HubDialog::Adult(0, of_voice, voice)));
        assert!(leo.voice_place().is_none());
        press(&mut leo, HubMessage::Adult(AdultMessage::Confirm(0, of_voice, Some(voice))));
        assert!(leo.hubs.dialog.is_none() && leo.voice_place() == Some((0, voice)));
        // A marca no servidor inteiro é outra coisa a confirmar, e vale por todas.
        press(&mut ana, HubMessage::Adult(AdultMessage::Mark(Sign::Server, true)));
        until([&mut ana, &mut leo], "o servidor", |_, leo| asks(leo, text) == Some(Sign::Server));
        press(&mut leo, HubMessage::Adult(AdultMessage::Confirm(0, Sign::Server, None)));
        assert_eq!((asks(&leo, text), asks(&leo, of_voice)), (None, None));
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Imagem, arquivo e link no canal: aparecem para o outro, e o que ele salva é o original.
    #[test]
    fn pictures_and_links_are_shown_in_the_channel() {
        use crate::pictures::load_light;
        use crate::preview::LinkCard;
        use nekoyobu_hub::LinkPreview;
        let (mut ana, mut leo, server, folder) = toca("imagens");
        let key = ana.hubs.lives[0].state.key.unwrap();
        // Aqui se prova a prévia que o programa faz: com esta, quem abriria o link é o servidor.
        ana.hubs.lives[0].ask(Ask::Previews(false));
        until([&mut ana, &mut leo], "a regra", |ana, _| {
            ana.hubs.lives[0].state.rules.as_ref().is_some_and(|it| it.previews == Some(false))
        });
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let live = &app.hubs.lives[0];
                live.channel.and_then(|id| live.state.pages.get(&id)).is_some_and(|it| it.ready)
            })
        });
        let path = folder.join("grande.png");
        image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([x as u8, y as u8, 90]))
            .save(&path)
            .unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        let attached = |path: &Path| Attachment {
            path: path.to_owned(),
            name: path.file_name().unwrap().to_string_lossy().into_owned(),
            size: std::fs::metadata(path).unwrap().len(),
            picture: Some(Picture::Waiting),
        };
        chat(&mut ana, ChatMessage::Attached(vec![attached(&path)]));
        assert_eq!(ana.hubs.lives[0].talk.chat.files.len(), 1);
        chat(&mut ana, ChatMessage::Draft("olha https://exemplo.com/gol".into()));
        chat(&mut ana, ChatMessage::Send);
        assert!(
            ana.hubs.lives[0].sending.is_some() && ana.hubs.lives[0].talk.chat.files.is_empty()
        );
        // Fora da janela não há quem rode as tarefas: aqui, é como elas fariam.
        let address = ana.settings.servers[0].address.parse::<nekoyobu_hub::Address>().unwrap();
        let me = ana.my_key().unwrap();
        let sent = upload((&address, &me, key), &path, "grande.png".into(), |_| true).unwrap();
        let channel = ana.hubs.lives[0].channel.unwrap();
        let text = "olha https://exemplo.com/gol".to_owned();
        let files = vec![attached(&path)];
        press(&mut ana, HubMessage::Uploaded(key, channel, text.clone(), files, Some(vec![sent])));
        until([&mut ana, &mut leo], "chegar", |ana, leo| {
            [ana, leo].iter().all(|app| app.hubs.lives[0].talk.chat.lines.len() == 1)
        });
        let of = ana.hubs.lives[0].visible()[0].post.signature.clone();
        let link = "https://exemplo.com/gol".to_owned();
        let preview = LinkPreview::write(&me, (key, &of), link, "Um gol".into(), None);
        press(&mut ana, HubMessage::Looked(key, Box::new(Ask::Preview { of, preview })));
        until([&mut ana, &mut leo], "a prévia", |ana, leo| {
            let title = |card: &LinkCard| card.title == "Um gol";
            [ana, leo]
                .iter()
                .all(|app| app.hubs.lives[0].talk.chat.lines[0].preview.as_ref().is_some_and(title))
        });

        // À vista, a imagem vem sozinha para o Leo. Para Ana, é a do computador dela.
        let id = leo.hubs.lives[0].talk.chat.lines[0].files[0].id;
        let here = |app: &App| {
            let live = &app.hubs.lives[0];
            let card = live.talk.chat.file(id).unwrap();
            card.here(&live.shelf.snapshot).map(Path::to_owned)
        };
        assert!(here(&ana) == Some(path.clone()) && here(&leo).is_none());
        press(&mut leo, HubMessage::Seen(key, id));
        until([&mut ana, &mut leo], "a imagem", |_, leo| here(leo).is_some());
        let kept = here(&leo).unwrap();
        assert!(kept.starts_with(std::env::temp_dir()) && kept != path);
        chat(&mut leo, ChatMessage::Drawn(id, load_light(&kept)));
        let shown = |app: &App| app.hubs.lives[0].talk.chat.file(id).unwrap().picture.clone();
        assert!(matches!(shown(&leo), Some(Picture::Ready(_, (840, _)))), "{:?}", shown(&leo));
        chat(&mut leo, ChatMessage::Enlarge(Some(id)));
        assert!(leo.talk_of(leo.visible_other().unwrap()).unwrap().chat.enlarged.is_some());
        let _ = leo.escape();
        assert!(leo.hubs.lives[0].talk.chat.enlarged.is_none() && leo.visible_hub() == Some(0));

        // Um arquivo comum só vem quando ela quer, para onde ela quer. E dá para desistir.
        let (big, target) = (folder.join("mapa.zip"), folder.join("salvo.zip"));
        std::fs::write(&big, vec![7; 6_000_000]).unwrap();
        let sent = upload((&address, &me, key), &big, "mapa.zip".into(), |_| true).unwrap();
        let files = vec![Attachment { picture: None, ..attached(&big) }];
        press(&mut ana, HubMessage::Uploaded(key, channel, "".into(), files, Some(vec![sent])));
        until([&mut ana, &mut leo], "o mapa", |_, leo| {
            leo.hubs.lives[0].talk.chat.lines.len() == 2
        });
        assert!(shown(&leo).is_some(), "a imagem continua aberta quando chega outra mensagem");
        let map = leo.hubs.lives[0].talk.chat.lines[1].files[0].id;
        chat(&mut leo, ChatMessage::SaveTo(map, Some(target.clone())));
        chat(&mut leo, ChatMessage::Hold(map, true));
        let state = |app: &App| {
            let mut all = app.hubs.lives[0].shelf.snapshot.transfers.iter();
            all.find(|it| it.id == map).unwrap().state.clone()
        };
        until([&mut ana, &mut leo], "pausar", |_, leo| {
            matches!(state(leo), TransferState::Paused { .. } | TransferState::Kept)
        });
        chat(&mut leo, ChatMessage::Hold(map, false));
        until([&mut ana, &mut leo], "salvar", |_, leo| state(leo) == TransferState::Kept);
        assert_eq!(std::fs::read(&target).unwrap(), std::fs::read(&big).unwrap());
        assert_eq!(std::fs::metadata(&kept).unwrap().len(), size);
        drop((ana, leo, server));
        assert!(!kept.exists(), "o que veio só para mostrar some");
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Quem abre o chat vê a imagem sem clicar e sem baixar a inteira, que só vem para ampliar ou copiar.
    #[test]
    fn a_heavy_picture_shows_at_once_and_comes_whole_when_asked() {
        let (mut ana, mut leo, server, folder) = toca("leves");
        let key = ana.hubs.lives[0].state.key.unwrap();
        for app in [&mut ana, &mut leo] {
            press(app, HubMessage::Go(Some(HubPage::Talk(0))));
        }
        until([&mut ana, &mut leo], "abrir", |ana, leo| {
            [ana, leo].iter().all(|app| app.hubs.lives[0].channel.is_some())
        });
        // Pesada, como a captura de uma tela.
        let path = folder.join("tela.png");
        let noise = |x: u32, y: u32| (x.wrapping_mul(7919) ^ y.wrapping_mul(104_729)) as u8;
        image::RgbImage::from_fn(1600, 900, |x, y| image::Rgb([noise(x, y), (x / 8) as u8, 90]))
            .save(&path)
            .unwrap();
        assert!(std::fs::metadata(&path).unwrap().len() > 1_000_000);
        let address = ana.settings.servers[0].address.parse::<nekoyobu_hub::Address>().unwrap();
        let me = ana.my_key().unwrap();
        let place = (&address, &me, key);
        let sent = upload(place, &path, "tela.png".into(), |_| true).unwrap();
        let small = crate::pictures::small(&path, Smalls::MOST).unwrap();
        assert!(small.len() as u64 <= Smalls::MOST);
        let hash = upload_bytes(place, &small).unwrap();
        ana.hubs.lives[0].shelf.made.lock().unwrap().insert(sent.sha256.clone(), hash);
        let channel = ana.hubs.lives[0].channel.unwrap();
        press(&mut ana, HubMessage::Uploaded(key, channel, "".into(), vec![], Some(vec![sent])));
        until([&mut ana, &mut leo], "chegar", |_, leo| {
            leo.hubs.lives[0].talk.chat.lines.len() == 1
        });
        let id = leo.hubs.lives[0].talk.chat.lines[0].files[0].id;
        let shown = |app: &App| app.hubs.lives[0].talk.chat.file(id).unwrap().picture.clone();
        let whole = |app: &App| {
            let live = &app.hubs.lives[0];
            live.talk.chat.file(id).unwrap().here(&live.shelf.snapshot).map(Path::to_owned)
        };
        press(&mut leo, HubMessage::Seen(key, id));
        until([&mut ana, &mut leo], "a pequena", |_, leo| {
            matches!(shown(leo), Some(Picture::Ready(_, (840, _))))
        });
        assert!(whole(&leo).is_none() && leo.hubs.lives[0].shelf.snapshot.transfers[0].done == 0);
        // Longe da vista e de volta, ela não é pedida de novo.
        leo.hubs.lives[0].talk.chat.draw(id, Some(&Picture::Waiting));
        press(&mut leo, HubMessage::Seen(key, id));
        assert!(matches!(shown(&leo), Some(Picture::Ready(..))));
        chat(&mut leo, ChatMessage::Enlarge(Some(id)));
        until([&mut ana, &mut leo], "a inteira", |_, leo| whole(leo).is_some());
        assert_eq!(std::fs::read(whole(&leo).unwrap()).unwrap(), std::fs::read(&path).unwrap());
        assert!(shown(&leo).is_some(), "a pequena fica enquanto a inteira se abre");
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Uma imagem que falha tenta de novo sozinha, em vez de virar um arquivo à espera de um clique.
    #[test]
    fn a_picture_that_fails_is_asked_again() {
        let (mut ana, mut leo, server, folder) = toca("falhas");
        let key = ana.hubs.lives[0].state.key.unwrap();
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "abrir", |_, leo| leo.hubs.lives[0].channel.is_some());
        let path = folder.join("leve.png");
        image::RgbImage::from_pixel(60, 40, image::Rgb([9, 9, 90])).save(&path).unwrap();
        let address = ana.settings.servers[0].address.parse::<nekoyobu_hub::Address>().unwrap();
        let me = ana.my_key().unwrap();
        let sent = upload((&address, &me, key), &path, "leve.png".into(), |_| true).unwrap();
        let channel = leo.hubs.lives[0].channel.unwrap();
        press(&mut ana, HubMessage::Uploaded(key, channel, "".into(), vec![], Some(vec![sent])));
        until([&mut ana, &mut leo], "chegar", |_, leo| {
            leo.hubs.lives[0].talk.chat.lines.len() == 1
        });
        // O arquivo some do disco do servidor por um instante: o pedido cai no meio.
        let (kept, away) = (folder.join("files"), folder.join("fora"));
        let files = [kept, folder.join("servidor/files"), folder.join("toca/files")];
        let kept = files.into_iter().find(|it| it.is_dir()).expect("a pasta do servidor");
        std::fs::rename(&kept, &away).unwrap();
        let id = leo.hubs.lives[0].talk.chat.lines[0].files[0].id;
        press(&mut leo, HubMessage::Seen(key, id));
        until([&mut ana, &mut leo], "falhar", |_, leo| leo.hubs.lives[0].shelf.has_failed(id));
        assert!(leo.hubs.lives[0].talk.chat.file(id).unwrap().picture.is_some());
        assert!(leo.news.is_none(), "sem incomodar ninguém");
        std::fs::rename(&away, &kept).unwrap();
        until([&mut ana, &mut leo], "vir na outra vez", |_, leo| {
            let live = &leo.hubs.lives[0];
            live.talk.chat.file(id).unwrap().here(&live.shelf.snapshot).is_some()
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// O vídeo toca enquanto vem do servidor. É o de `tools/film-test.ps1`.
    #[test]
    #[ignore = "abre a saída de som deste computador"]
    fn a_film_plays_from_the_server() {
        use crate::film::Showing;
        let (mut ana, mut leo, server, folder) = toca("filme");
        let key = ana.hubs.lives[0].state.key.unwrap();
        let film = concat!(env!("CARGO_MANIFEST_DIR"), "/../../target/filmes/h264.mp4");
        let address = ana.settings.servers[0].address.parse::<nekoyobu_hub::Address>().unwrap();
        let me = ana.my_key().unwrap();
        let sent = upload((&address, &me, key), Path::new(film), "gol.mp4".into(), |_| true);
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "abrir", |_, leo| leo.hubs.lives[0].channel.is_some());
        let channel = leo.hubs.lives[0].channel.unwrap();
        ana.say_in_hub(key, channel, String::new(), vec![sent.unwrap()]);
        until([&mut ana, &mut leo], "chegar", |_, leo| {
            !leo.hubs.lives[0].talk.chat.lines.is_empty()
        });
        let id = leo.hubs.lives[0].talk.chat.lines[0].files[0].id;
        chat(&mut leo, ChatMessage::Volume(0));
        chat(&mut leo, ChatMessage::Play(id));
        let playing = |app: &App| app.hubs.lives[0].talk.showing.as_ref().map(Showing::state);
        until([&mut ana, &mut leo], "tocar", |_, leo| {
            let state = playing(leo);
            assert!(state.as_ref().is_none_or(|it| it.trouble.is_none()), "{state:?}");
            state.is_some_and(|it| it.position > std::time::Duration::from_millis(1500))
        });
        chat(&mut leo, ChatMessage::GoTo(0.5));
        until([&mut ana, &mut leo], "pular", |_, leo| {
            playing(leo).unwrap().position > std::time::Duration::from_millis(4200)
        });
        // Sair da página não deixa som sem dono.
        press(&mut leo, HubMessage::Go(None));
        until([&mut ana, &mut leo], "pausar", |_, leo| playing(leo).unwrap().paused);
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Uma mensagem de voz fica no servidor, e toca sem ser salva.
    #[test]
    fn a_voice_message_plays_from_the_server() {
        use crate::film::{Showing, audio_name};
        let (mut ana, mut leo, server, folder) = toca("audio");
        let key = ana.hubs.lives[0].state.key.unwrap();
        #[allow(clippy::cast_precision_loss)]
        let tone: Vec<_> = (0..3 * 48_000).map(|at| (at as f32 * 0.05).sin() * 0.3).collect();
        let name = audio_name(Duration::from_secs(3));
        let file = folder.join(&name);
        std::fs::write(&file, nekoyobu_audio::note::pack(&tone).unwrap()).unwrap();
        let (_, address, me) = ana.hub_place(key).unwrap();
        let sent = upload((&address, &me, key), &file, name, |_| true).unwrap();
        press(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        until([&mut ana, &mut leo], "abrir", |_, leo| leo.hubs.lives[0].channel.is_some());
        let channel = leo.hubs.lives[0].channel.unwrap();
        ana.say_in_hub(key, channel, String::new(), vec![sent]);
        until([&mut ana, &mut leo], "chegar", |_, leo| {
            !leo.hubs.lives[0].talk.chat.lines.is_empty()
        });
        let id = leo.hubs.lives[0].talk.chat.lines[0].files[0].id;
        chat(&mut leo, ChatMessage::Volume(0));
        chat(&mut leo, ChatMessage::Play(id));
        let playing = |app: &App| app.hubs.lives[0].talk.showing.as_ref().map(Showing::state);
        until([&mut ana, &mut leo], "abrir o som", |_, leo| playing(leo).is_some());
        assert_eq!(playing(&leo).unwrap().length, Duration::from_secs(3));
        // Uma máquina sem saída de som só abre o arquivo.
        let output = nekoyobu_audio::Flow::Output;
        if !nekoyobu_audio::devices(output).unwrap_or_default().is_empty() {
            until([&mut ana, &mut leo], "tocar", |_, leo| {
                playing(leo).unwrap().position > Duration::from_millis(300)
            });
            chat(&mut leo, ChatMessage::GoTo(0.9));
            until([&mut ana, &mut leo], "acabar", |_, leo| playing(leo).unwrap().ended);
        }
        // Um arquivo qualquer com esse nome não derruba nada.
        std::fs::write(&file, b"OggS isto nao e audio").unwrap();
        let sent = upload((&address, &me, key), &file, "falso.ogg".into(), |_| true).unwrap();
        ana.say_in_hub(key, channel, String::new(), vec![sent]);
        until([&mut ana, &mut leo], "chegar o falso", |_, leo| {
            leo.hubs.lives[0].talk.chat.lines.len() == 2
        });
        let id = leo.hubs.lives[0].talk.chat.lines[1].files[0].id;
        leo.news = None;
        chat(&mut leo, ChatMessage::Play(id));
        until([&mut ana, &mut leo], "avisar", |_, leo| leo.news.is_some());
        assert!(leo.hubs.lives[0].talk.showing.is_none());
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// A conversa era de quem entrou primeiro. Banido, ela recomeça sem ele, e ninguém clica em nada.
    #[test]
    fn the_talk_goes_on_when_the_first_one_is_banned() {
        use crate::app::Stage;
        use crate::app::tests::call;
        let (mut ana, mut leo, server, folder) = toca("banido");
        let channel = ana.hubs.lives[0].state.voices[0].id;
        press(&mut leo, HubMessage::EnterVoice(channel));
        until([&mut ana, &mut leo], "Leo abrir", |_, leo| call(leo).snapshot.is_host);
        press(&mut ana, HubMessage::EnterVoice(channel));
        until([&mut ana, &mut leo], "conversar", |ana, _| {
            let people = &call(ana).snapshot.people;
            people.len() == 1 && people[0].identity.is_some()
        });
        press(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        press(&mut ana, HubMessage::BanFrom(0, leo.identity.as_ref().unwrap().key()));
        press(&mut ana, HubMessage::Go(None));
        until([&mut ana, &mut leo], "Ana ficar no canal, sem Leo", |ana, leo| {
            let Stage::Call(call) = &ana.stage else { return false };
            let state = &ana.hubs.lives[0].state;
            matches!(leo.stage, Stage::Home)
                && call.snapshot.is_host
                && call.snapshot.people.is_empty()
                && state.voices[0].people.len() == 1
        });
        drop((ana, leo, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    /// Um clique, e os dois conversam no mesmo canal, com a foto de cada um na lista.
    #[test]
    fn a_voice_channel_is_one_click_away() {
        use crate::app::Stage;
        use crate::app::tests::call;
        let hub = press;
        let (mut ana, mut leo, server, folder) = toca("canal");
        let key = leo.identity.as_ref().unwrap().key();
        until([&mut ana, &mut leo], "a foto", |ana, _| ana.portraits.of_member(key).is_some());

        let channel = ana.hubs.lives[0].state.voices[0].id;
        hub(&mut ana, HubMessage::EnterVoice(channel));
        assert!(ana.hubs.page.is_none() && ana.voice_place() == Some((0, channel)));
        until([&mut ana, &mut leo], "Leo ver Ana no canal", |ana, leo| {
            matches!(ana.stage, Stage::Call(_))
                && leo.hubs.lives[0].state.voices[0].people.len() == 1
        });
        until([&mut ana, &mut leo], "Ana abrir", |ana, _| call(ana).snapshot.key.is_some());
        hub(&mut leo, HubMessage::EnterVoice(channel));
        until([&mut ana, &mut leo], "conversar", |ana, leo| {
            [ana, leo].iter().all(|app| {
                let people = &call(app).snapshot.people;
                people.len() == 1 && people[0].connected && people[0].identity.is_some()
            })
        });
        // O servidor à vista durante a chamada, com mensagens. Voltar, ou clicar no canal, leva
        // de volta a ela.
        hub(&mut leo, HubMessage::Go(Some(HubPage::Talk(0))));
        say(&mut leo, "da chamada");
        until([&mut ana, &mut leo], "a mensagem", |_, leo| texts(leo) == ["da chamada"]);
        // Ela fica no canto, ou some atrás de outra tela, sem nunca acabar.
        assert!(!leo.is_call_seen() && leo.call_place == CallPlace::Small);
        let place = |app: &mut App, place| drop(app.update(Message::PlaceCall(place)));
        assert!(leo.mini().is_some() && leo.hubs.page == Some(HubPage::Talk(0)));
        hub(&mut leo, HubMessage::Go(None));
        assert!(leo.hubs.page.is_none() && !leo.is_call_large() && leo.mini().is_some());
        place(&mut leo, CallPlace::Large);
        assert!(leo.is_call_large() && leo.is_call_seen());
        // Das Preferências, a miniatura também leva a ela.
        let _ = leo.update(Message::OpenSettings);
        assert!(!leo.is_call_seen() && leo.mini().is_some());
        place(&mut leo, CallPlace::Large);
        assert!(leo.tab.is_none() && leo.is_call_seen());
        hub(&mut leo, HubMessage::Go(None));
        assert!(!leo.is_call_large() && matches!(leo.stage, Stage::Call(_)));
        place(&mut leo, CallPlace::Small);
        assert_eq!(leo.hubs.page, Some(HubPage::Talk(0)), "minimizada, mostra o servidor dela");
        hub(&mut leo, HubMessage::EnterVoice(channel));
        assert!(leo.hubs.page.is_none() && leo.is_call_large());
        // Não vira uma sala salva, e a senha não vai para a lista.
        assert!(ana.settings.rooms.is_empty() && leo.settings.rooms.is_empty());

        // A senha muda quando alguém deixa o servidor. Quem está na chamada nem percebe.
        let eve = Key::from_seed([9; 32]).unwrap();
        let address: nekoyobu_hub::Address = leo.settings.servers[0].address.parse().unwrap();
        let eve = Client::open(address, eve, "Eva".into(), None, None);
        until([&mut ana, &mut leo], "Eva", |ana, _| ana.hubs.lives[0].state.members.len() == 3);
        let old = call(&ana).snapshot.invite.clone().unwrap().secret;
        eve.ask(Ask::Leave { erase: false });
        until([&mut ana, &mut leo], "a senha nova", |ana, leo| {
            let new = &ana.hubs.lives[0].state.voices[0].secret;
            let is_new =
                |app: &App| call(app).snapshot.invite.as_ref().is_some_and(|it| it.secret == *new);
            *new != old && is_new(ana) && is_new(leo) && call(ana).snapshot.people[0].connected
        });

        // Banido, sai da chamada na hora, e a de quem fica continua.
        hub(&mut ana, HubMessage::Go(Some(HubPage::Manage(0))));
        hub(&mut ana, HubMessage::BanFrom(0, key));
        hub(&mut ana, HubMessage::Go(None));
        until([&mut ana, &mut leo], "Leo sair", |ana, leo| {
            matches!(leo.stage, Stage::Home) && call(ana).snapshot.people.is_empty()
        });
        assert!(leo.voice.is_none());
        let _ = ana.update(Message::Leave);
        assert_eq!(ana.hubs.page, None, "estava no início, e continua nele");
        until([&mut ana, &mut leo], "o canal vazio", |ana, _| {
            ana.hubs.lives[0].state.voices[0].people.is_empty()
        });
        drop((ana, leo, eve, server));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_exported_folder_has_all_that_hosting_needs() {
        let folder = std::env::temp_dir().join(format!("turma-pasta-{}", std::process::id()));
        let setup = Setup::new("Toca: dos/gatos", None).unwrap();
        write_kit_files(&folder, &setup, None).unwrap();
        let kit = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
        assert_eq!(Setup::read(&kit.join("data")).unwrap(), setup);
        let compose = std::fs::read_to_string(kit.join("compose.yml")).unwrap();
        assert!(compose.contains("./data:/data") && compose.contains("47800:47800"));
        for name in ["LEIA-ME.txt", "atualizar.sh", "update.sh", "actualizar.sh", "atualizar.bat"] {
            assert!(kit.join(name).exists(), "{name}");
        }
        std::fs::remove_dir_all(folder).unwrap();
    }
}
