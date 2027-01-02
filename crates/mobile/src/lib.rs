//! O app do celular, sem telas. Quem as desenha é o Kotlin, em `apps/android`: ele pede algo, em JSON, e
//! recebe como tudo está. Assim a mesma parte roda nas provas, em qualquer computador.

mod account;
mod alerts;
#[cfg(target_os = "android")]
mod bridge;
mod call;
mod chat;
mod circle;
mod files;
mod hubs;
mod justice;
mod keeping;
mod paint;
mod pictures;
mod reach;
mod renewal;
mod rest;
mod rooms;
mod screens;
mod sound;

use std::path::PathBuf;
use std::sync::{LazyLock, Mutex, PoisonError};

use nekoyobu_core::journal::{now, seconds};
use nekoyobu_core::people::{blocked, meet, set_blocked, set_volume_of};
use nekoyobu_i18n::Language;
use nekoyobu_network::{
    About as RoomAbout, Codec, End, Event, Invite, Keeping, Look, MEETING_POINTS, Network, PeerId,
    Phase, PublicKey, STUN, STUN_TOO, Stream, Taste,
};
use serde::{Deserialize, Serialize};

use account::Bringing;
pub use account::{Account, Device, Me, Words};
pub use alerts::{About, Alert};
pub use call::Wish;
use call::{Call, Eyes};
pub use chat::Talk as RoomTalk;
use chat::{Chat, Scene};
use circle::Circle;
pub use circle::{Calling, Line, Ring, Shown as FriendShown, Standing as Bond};
pub use files::{File, Outgoing, Sending};
pub use hubs::{
    Badge, Complaint, Deed, Desk, Group, Here, Human, Jingle, Kind, Message, Pass, Path, Player,
    Quote, Room, Shown as HubShown, Spot, Standing, Talk as HubTalk, Talker,
};
use hubs::{Change, Hubs};
pub use justice::Banned;
use justice::Justice;
use keeping::Care;
pub use keeping::{Paper, PaperKind};
use nekoyobu_hub::Sign;
pub use paint::Window;
use pictures::{Peeks, Pictures};
pub use renewal::Renewal;
use rest::Rest;
pub use rooms::Place;
pub use screens::Screens;
pub use sound::Tune;
use sound::{Jukebox, Now, Prompter, Radio};

/// O que a tela pede.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Ask {
    /// Só quer saber como está.
    Look,
    /// A pasta do app. Sem ela, não há conta.
    Open {
        folder: String,
        /// Os formatos de vídeo que este celular abre bem, além do H.264.
        #[serde(default)]
        plays: Vec<String>,
        /// A chave que tranca a conta, em hexadecimal, quando é o cofre do Android que a guarda.
        #[serde(default)]
        key: String,
        /// O idioma do celular, em duas letras.
        #[serde(default)]
        language: String,
    },
    /// O máximo que quero receber das telas. Quem guarda é o Android.
    Taste {
        height: Option<u32>,
        fps: Option<u32>,
    },
    /// O que este aparelho diz que abre.
    Reach(reach::Reach),
    /// A tela de Gerenciar deste servidor abriu. Sem `hub`, fechou.
    Manage {
        hub: Option<usize>,
    },
    /// Faz algo por ela.
    Deed {
        hub: usize,
        what: Deed,
    },
    /// Dispensei este aviso do megafone.
    Heard {
        hub: usize,
        id: i64,
    },
    /// Traz a conta com o que o computador mostra.
    Bring {
        code: String,
        /// Aceita também o código de recuperação: quem tinha a conta não a tem mais.
        #[serde(default)]
        recovers: bool,
    },
    /// Uma conta nova. `device` é o nome deste celular.
    Create {
        name: String,
        #[serde(default)]
        device: String,
    },
    /// Traz a conta de um arquivo salvo, com o código dele.
    Unpack {
        path: String,
        code: String,
    },
    /// Salva a conta neste arquivo.
    Export {
        path: String,
    },
    /// Mostra um código de recuperação.
    Code,
    /// Já o salvei: é este.
    Protect {
        code: String,
    },
    /// Tira o código da tela.
    Fold,
    /// Vincula outro dispositivo. `code` é o de recuperação.
    Lend {
        name: String,
        #[serde(default)]
        code: String,
    },
    /// Tira um dispositivo da conta.
    Unlink {
        key: String,
        #[serde(default)]
        code: String,
    },
    /// O PIN que abre a conta neste celular.
    Unseal {
        pin: String,
    },
    /// Põe ou troca esse PIN. Com `new` vazio, tira.
    Pin {
        #[serde(default)]
        old: String,
        new: String,
    },
    /// Muda o nome, a frase ou o status.
    Wear {
        #[serde(flatten)]
        words: Words,
    },
    /// A minha foto, já recortada, em JPEG. Vazio, tira a que há.
    Photo {
        path: String,
    },
    /// Tira a conta daqui.
    Forget,
    /// Pede a exclusão da conta, que espera 45 dias.
    Depart {
        code: String,
        /// Apaga também o que escrevi nos servidores.
        #[serde(default)]
        erases: bool,
    },
    /// Desiste dela.
    Stay,
    /// O app saiu da tela, ou voltou.
    Away {
        on: bool,
        /// Continua ligado, para avisar do que chegar.
        #[serde(default)]
        listens: bool,
    },
    /// Chegou algo pela rede enquanto o celular cochilava.
    Stir,
    /// O despertador tocou: dá sinal de vida aos servidores.
    Beat,
    /// Entra em um canal de voz. `hub` é o lugar do servidor na lista.
    Sit {
        hub: usize,
        channel: i64,
        /// Como entro: calado, ou sem ouvir ninguém.
        #[serde(default)]
        muted: bool,
        #[serde(default)]
        deafened: bool,
    },
    /// O PIN de um canal, de texto ou de voz.
    Unlock {
        hub: usize,
        channel: i64,
        #[serde(default)]
        is_text: bool,
        pin: String,
    },
    /// Abre uma sala de voz minha. `pin` vazio, sem PIN.
    OpenRoom {
        hub: usize,
        name: String,
        #[serde(default)]
        pin: String,
    },
    CloseRoom {
        hub: usize,
        channel: i64,
    },
    /// A lista das fixadas do canal aberto.
    Pins {
        on: bool,
    },
    /// Solta uma, ou apaga um lembrete da administração.
    Unpin {
        id: i64,
        #[serde(default)]
        is_staff: bool,
    },
    /// O servidor que está na tela, e o canal de texto aberto nele.
    Page {
        hub: Option<usize>,
        #[serde(default)]
        text: Option<i64>,
    },
    /// As mensagens antes das que já vieram.
    Older,
    /// Escreve no canal aberto.
    Post {
        text: String,
        #[serde(default)]
        files: Vec<Outgoing>,
        /// A mensagem que esta responde.
        #[serde(default)]
        reply: Option<i64>,
    },
    /// O que a tela pergunta depois de um comando: banir e apagar, ou fechar o que ele mostrou.
    Settle {
        yes: bool,
    },
    /// Responde de um aviso, com o app fechado: a este amigo, ou a este canal de um servidor.
    Reply {
        text: String,
        #[serde(default)]
        code: String,
        #[serde(default)]
        hub: Option<usize>,
        #[serde(default)]
        channel: Option<i64>,
    },
    /// O Android trouxe a descrição da versão mais nova, e a assinatura dela: os dois arquivos.
    News {
        text: String,
        signature: String,
    },
    /// E o app novo.
    Fresh {
        path: String,
    },
    /// Troca o texto de uma mensagem minha do canal aberto.
    Rewrite {
        id: i64,
        text: String,
    },
    /// Apaga uma mensagem do canal aberto.
    Erase {
        id: i64,
    },
    /// Denuncia estas mensagens do canal aberto, todas da mesma pessoa.
    Accuse {
        marked: Vec<i64>,
        reason: String,
    },
    /// Denuncia o que um amigo me escreveu. `marked`: as horas das mensagens, em segundos.
    AccuseFriend {
        key: String,
        marked: Vec<u64>,
        reason: String,
    },
    /// Recorre do banimento da minha conta.
    Appeal {
        text: String,
    },
    /// Não ouço, não leio e não vejo mais quem tem esta chave, ou volto a ver.
    Block {
        key: String,
        #[serde(default)]
        name: String,
        on: bool,
    },
    /// O volume de alguém da chamada, só para mim.
    Loudness {
        person: u32,
        percent: u16,
        /// O da tela dela, e não o da voz.
        #[serde(default)]
        is_screen: bool,
    },
    /// Assiste à tela desta pessoa, ou para. Uma por vez.
    Watch {
        person: u32,
        on: bool,
    },
    /// Vê a câmera desta pessoa, ou não.
    See {
        person: u32,
        on: bool,
    },
    /// A minha câmera está no ar, com este tamanho. Zero, desligou.
    Camera {
        width: u32,
        height: u32,
        fps: u32,
    },
    /// O da música que toca nela.
    MusicVolume {
        percent: u8,
    },
    /// A próxima música, ou o meu voto por ela.
    SkipMusic,
    /// A letra toda está na tela, ou saiu dela.
    Lyrics {
        on: bool,
    },
    /// Toca um som do grupo para todos do canal de voz.
    PlaySound {
        id: i64,
    },
    /// A chamada virou a barra embaixo das outras telas, ou voltou a tomar a tela.
    Small {
        on: bool,
    },
    /// A conversa da sala em que estou está na tela, ou saiu dela.
    Chat {
        on: bool,
    },
    /// Escreve nela.
    Tell {
        text: String,
        #[serde(default)]
        files: Vec<Outgoing>,
    },
    /// Manda de novo os arquivos que não foram, ou desiste deles.
    Retry {
        yes: bool,
    },
    /// Traz um arquivo da conversa aberta.
    Take {
        key: String,
    },
    /// Entra em um servidor, pelo endereço ou código dele.
    Enter {
        place: String,
    },
    /// Sai de um servidor, ou o tira da lista.
    Quit {
        hub: usize,
    },
    /// Aceita as regras de um servidor.
    Agree {
        hub: usize,
    },
    /// Posso ver o que é para maiores de 18, neste canal.
    Grow {
        hub: usize,
        channel: i64,
        #[serde(default)]
        is_text: bool,
    },
    /// Chama um amigo. `room` é o nome da sala que se abre para os dois.
    Ring {
        code: String,
        room: String,
    },
    /// Abre a conversa com o amigo deste ID. Vazio, fecha.
    Talk {
        code: String,
    },
    /// Escreve na conversa aberta.
    Say {
        text: String,
        #[serde(default)]
        files: Vec<Outgoing>,
    },
    /// Pede amizade.
    Befriend {
        code: String,
        /// Já disse que confia na pessoa.
        #[serde(default)]
        trusts: bool,
    },
    /// Aceita ou recusa um pedido. Com `yes` falso, também desfaz a amizade ou desiste do meu.
    Answer {
        code: String,
        yes: bool,
        #[serde(default)]
        trusts: bool,
    },
    /// Confia neste amigo, ou deixa de confiar.
    Trust {
        code: String,
        on: bool,
    },
    /// Atende a chamada de um amigo, ou não.
    PickUp {
        code: String,
        yes: bool,
    },
    /// O código da segunda verificação de um servidor.
    Prove {
        hub: usize,
        code: String,
    },
    Join {
        invite: String,
        name: String,
        /// O PIN da sala, depois de ela o pedir.
        #[serde(default)]
        pin: String,
    },
    /// Volta a uma sala da lista.
    Reopen {
        room: String,
        #[serde(default)]
        pin: String,
    },
    /// Salva a sala, ou a tira das salvas.
    Keep {
        room: String,
        on: bool,
    },
    /// Tira a sala da lista.
    Drop {
        room: String,
    },
    Mute {
        on: bool,
    },
    Deafen {
        on: bool,
    },
    Leave,
}

/// Como tudo está.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Shown {
    pub stage: Stage,
    pub room: String,
    /// Eu primeiro.
    pub people: Vec<Face>,
    pub muted: bool,
    pub deafened: bool,
    /// O microfone abriu.
    pub has_microphone: bool,
    /// Por que a última chamada acabou, ou não começou.
    pub trouble: Option<Trouble>,
    /// `None` sem uma conta neste celular.
    pub me: Option<Me>,
    /// A conta está vindo do computador.
    pub is_bringing: bool,
    /// Falta o PIN da conta.
    pub is_locked: bool,
    /// Erros demais: quantos segundos esperar.
    pub pin_wait: Option<u64>,
    /// O celular pode dormir: o próximo sinal de vida é daqui a tantos segundos.
    pub rests: Option<u64>,
    /// Um código para a pessoa salvar ou levar a outro dispositivo.
    pub paper: Option<Paper>,
    /// Preparando o que vincula outro dispositivo.
    pub is_lending: bool,
    pub hubs: Vec<HubShown>,
    /// A tela de Gerenciar, enquanto está aberta e me cabe.
    pub desk: Option<Desk>,
    /// O canal de texto aberto.
    pub talk: Option<HubTalk>,
    pub friends: Vec<FriendShown>,
    /// A conversa aberta.
    pub lines: Vec<Line>,
    /// Amigos me chamando.
    pub rings: Vec<Ring>,
    /// O que há por ler.
    pub alerts: Vec<Alert>,
    /// A sala em que estou por outro dispositivo. O nome pode ser vazio.
    pub elsewhere: Option<String>,
    /// As salas da conta: as salvas, e depois as recentes.
    pub rooms: Vec<Place>,
    /// O servidor em que acabei de pedir para entrar, até a tela o abrir.
    pub entered: Option<usize>,
    /// O canal de voz em que estou.
    pub here: Option<Here>,
    /// O amigo que estou chamando.
    pub calling: Option<Calling>,
    /// A conversa da sala em que estou. A de um canal de voz é do servidor.
    pub chat: Option<RoomTalk>,
    /// A música que toca na chamada.
    pub tune: Option<Tune>,
    /// Quem bloqueei.
    pub blocked: Vec<Blocked>,
    /// O que os outros pedem da minha câmera, com ela no ar.
    pub camera: Option<Wish>,
    /// Uma versão nova do app.
    pub renewal: Option<Renewal>,
    /// A minha conta está banida do programa.
    pub banned: Option<Banned>,
    /// Há uma equipe do Nekoyobu para receber denúncias.
    pub has_crew: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Blocked {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    #[default]
    Home,
    /// Procurando a sala.
    Entering,
    /// Quem abriu a sala precisa aceitar.
    Waiting,
    InCall,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    BadInvite,
    /// O convite não abre nenhuma sala agora.
    NoRoom,
    Refused,
    NoPath,
    Closed,
    Lost,
    NoSound,
    /// Não é um código, ou não há nada à espera com ele.
    BadCode,
    /// É o de recuperação, e não o de vincular.
    NotForLinking,
    Offline,
    NotSaved,
    WrongPin,
    PinWait,
    PinSize,
    /// Já nasceu uma conta neste celular há menos de um dia.
    OneADay,
    /// Já tenho uma sala aberta neste servidor.
    HasRoom,
    /// O código de recuperação não é este.
    WrongRecovery,
    /// O arquivo não é de um perfil, ou o código dele é outro.
    BadFile,
    TooManyDevices,
    /// A sala tem PIN.
    RoomPin,
    WrongCode,
    NotAllowed,
    /// A voz passou para outro dispositivo meu.
    Elsewhere,
    /// Tirado do canal.
    Expelled,
    /// A conta foi desvinculada deste celular.
    Unlinked,
    /// A conta foi excluída.
    Departed,
    /// Não é o endereço nem o código de um servidor.
    BadServer,
    TooBig,
    TooFast,
    NotSent,
    /// O amigo que chamei não quer vir agora, ou não respondeu.
    Declined,
    NoAnswer,
    BadId,
    OwnId,
    Already,
    /// Não há servidor em comum: a conversa iria direto, e a pessoa ainda não disse que confia.
    NeedsTrust,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Face {
    pub name: String,
    /// A foto, pelo resumo: a tela abre o arquivo dela.
    pub face: Option<String>,
    /// A animada, do mesmo jeito. O arquivo são os quadros do programa. Ver `portraits.rs` no computador.
    pub motion: Option<String>,
    pub is_me: bool,
    pub connected: bool,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    /// Ida e volta, em milésimos.
    pub delay: u32,
    /// O número da pessoa nesta chamada, e a chave que ela provou ter.
    pub id: u32,
    pub key: Option<String>,
    /// Em que volume a ouço.
    pub volume: u16,
    /// A tela e a câmera que ela manda, pelo tamanho.
    pub screen: Option<(u32, u32)>,
    /// Quantos quadros por segundo ela tem, se o programa dela sabe mandar menos a quem pedir.
    pub screen_fps: Option<u32>,
    pub camera: Option<(u32, u32)>,
    /// Assisto à tela dela, e vejo a câmera.
    pub is_watched: bool,
    pub is_seen: bool,
    pub screen_volume: u16,
    /// Uma imagem parada da tela a que ainda não assisto: o arquivo dela.
    pub glimpse: Option<String>,
    /// Assisto a ela, e este celular não consegue abrir nem a menor.
    pub is_dark: bool,
}

#[derive(Default)]
pub struct App {
    call: Option<Call>,
    trouble: Option<Trouble>,
    /// Outros pontos de encontro, nas provas.
    meeting: Vec<String>,
    folder: Option<PathBuf>,
    account: Option<Account>,
    bringing: Option<Bringing>,
    hubs: Hubs,
    circle: Circle,
    pictures: Pictures,
    chat: Chat,
    radio: Radio,
    jukebox: Jukebox,
    eyes: Eyes,
    taste: Taste,
    visit: rooms::Visit,
    care: Care,
    justice: Justice,
    /// Nas provas: pede o PIN assim que se sai da tela.
    pub is_hasty: bool,
    /// A chamada é só uma barra embaixo das outras telas.
    is_small: bool,
    /// Fora da tela.
    is_away: bool,
    language: Language,
    peeks: Peeks,
    renewal: Option<Renewal>,
    prompter: Prompter,
    /// Fora da tela, e sem avisar de nada: só a chamada fica ligada.
    is_deaf: bool,
    rest: Rest,
    /// Como já contei que apareço: o nome, a frase, o status e a foto.
    told: Option<(Me, Look)>,
}

const fn why(end: &End) -> Option<Trouble> {
    Some(match end {
        End::Mine => return None,
        End::Refused(nekoyobu_network::Refusal::WrongInvite) | End::Unreachable | End::Asleep => {
            Trouble::NoRoom
        }
        End::Refused(nekoyobu_network::Refusal::Pin) => Trouble::RoomPin,
        End::NoDirectPath(_) => Trouble::NoPath,
        End::Refused(_) | End::Removed => Trouble::Refused,
        End::Closed => Trouble::Closed,
        _ => Trouble::Lost,
    })
}

impl App {
    /// Para as provas, com um ponto de encontro neste computador.
    #[must_use]
    pub fn at(meeting: String) -> Self {
        Self { meeting: vec![meeting], ..Self::default() }
    }

    /// Por onde passam as imagens. No app de verdade, o Android fala direto com elas: ver `bridge.rs`.
    #[must_use]
    pub const fn screens(&self) -> &Screens {
        &self.eyes.screens
    }

    fn network(&self) -> Network {
        let known = || MEETING_POINTS.map(str::to_owned).to_vec();
        let (meeting, stun) = if self.meeting.is_empty() {
            (known(), [STUN, STUN_TOO].map(str::to_owned).to_vec())
        } else {
            (self.meeting.clone(), Vec::new())
        };
        let network = Network { meeting, stun, ..Network::default() };
        match &self.account {
            Some(account) => account.dress(network),
            None => network,
        }
    }

    pub fn answer(&mut self, ask: Ask) -> Shown {
        match ask {
            Ask::Look => {}
            Ask::Open { folder, plays, key, language } => {
                self.language = match language.as_str() {
                    "pt" => Language::PortugueseBrazil,
                    "es" => Language::Spanish,
                    _ => Language::English,
                };
                if let Ok(key) = key.parse::<PublicKey>() {
                    nekoyobu_storage::give_key(key.0);
                }
                self.eyes.plays =
                    plays.iter().filter(|it| *it == "av1").map(|_| Codec::Av1).collect();
                let folder = PathBuf::from(folder);
                // A tela pode ser refeita no meio de uma chamada: a conta é a mesma.
                if self.account.is_none() || self.folder.as_ref() != Some(&folder) {
                    self.account = Account::open(&folder);
                    self.settle(&folder);
                    self.folder = Some(folder);
                }
            }
            Ask::Bring { code, recovers } => self.bring(&code, recovers),
            Ask::Create { name, device } => self.trouble = self.create(&name, &device).err(),
            Ask::Unpack { path, code } => self.trouble = self.unpack(&path, &code).err(),
            Ask::Export { path } => self.trouble = self.export(&path).err(),
            Ask::Code => self.trouble = self.show_code().err(),
            Ask::Protect { code } => self.trouble = self.protect(&code).err(),
            Ask::Fold => self.fold(),
            Ask::Lend { name, code } => self.trouble = self.lend(&name, &code).err(),
            Ask::Unlink { key, code } => self.trouble = self.unlink(&key, &code).err(),
            Ask::Unseal { pin } => self.trouble = self.unseal(&pin).err(),
            Ask::Pin { old, new } => self.trouble = self.set_pin(&old, &new).err(),
            Ask::Wear { words } => {
                if let Some(account) = &mut self.account {
                    account.write(words);
                }
            }
            Ask::Photo { path } => {
                if let Some(account) = &mut self.account {
                    let path = Some(path).filter(|it| !it.is_empty()).map(PathBuf::from);
                    self.trouble = account.choose_photo(path.as_deref(), &mut self.pictures).err();
                }
            }
            Ask::Forget => {
                if self.call.is_none() {
                    self.forget();
                }
            }
            Ask::Depart { code, erases } => self.trouble = self.depart(&code, erases).err(),
            Ask::Stay => self.trouble = self.stay().err(),
            Ask::Away { on, listens } => {
                self.is_away = on;
                self.is_deaf = on && !listens;
                self.leave_screen(on);
                self.hubs.set_away(on, self.is_deaf);
                self.circle.set_away(on);
            }
            Ask::Stir => self.stir(),
            Ask::Beat => self.beat(),
            Ask::Talk { code } => {
                if let Some(account) = &self.account {
                    self.circle.talk(account, &code);
                }
            }
            Ask::Say { text, files } => {
                if let Some(account) = &mut self.account {
                    self.trouble = self.circle.say(account, &text, files).err();
                }
            }
            Ask::Ring { code, room } => self.ring(&code, &room),
            Ask::Take { key } => {
                if key.starts_with(chat::ROOM) {
                    if let Some(call) = &self.call {
                        self.chat.take(call.room(), &mut self.pictures, &key);
                    }
                } else if key.starts_with(circle::MINE) {
                    self.circle.take(&mut self.pictures, &key);
                } else if let Some(account) = &self.account {
                    self.hubs.take(account, &mut self.pictures, &key);
                }
            }
            Ask::Enter { place } => {
                if let Some(account) = &mut self.account {
                    self.trouble = self.hubs.enter(account, &place).err();
                }
            }
            Ask::Quit { hub } => {
                if let Some(account) = &mut self.account
                    && self.hubs.quit(account, hub, false)
                {
                    self.hang_up();
                }
            }
            Ask::Agree { hub } => self.hubs.agree(hub),
            Ask::Grow { hub, channel, is_text } => {
                let of = if is_text { Sign::Text(channel) } else { Sign::Voice(channel) };
                if let Some(account) = &mut self.account {
                    self.hubs.grow(account, hub, of);
                }
            }
            Ask::Befriend { code, trusts } => {
                if let Some(account) = &mut self.account {
                    let done = self.circle.befriend(account, &self.hubs, (&code, trusts));
                    self.trouble = done.err();
                }
            }
            Ask::Answer { code, yes, trusts } => {
                if let Some(account) = &mut self.account {
                    let done = self.circle.answer(account, &self.hubs, &code, (yes, trusts));
                    self.trouble = done.err();
                }
            }
            Ask::Trust { code, on } => {
                if let Some(account) = &mut self.account {
                    self.circle.trust(account, &code, on);
                }
            }
            Ask::PickUp { code, yes } => {
                let account = self.account.as_ref();
                let invite = account.and_then(|it| self.circle.pick_up(it, &code, yes));
                if let Some(invite) = invite {
                    self.join(&invite.to_string(), "", String::new());
                }
            }
            Ask::Sit { hub, channel, muted, deafened } => {
                self.sit(hub, channel);
                match &mut self.call {
                    Some(call) if deafened => call.deafen(true),
                    Some(call) if muted => call.mute(true),
                    _ => {}
                }
            }
            Ask::Unlock { hub, channel, is_text, pin } => {
                let of = if is_text { Sign::Text(channel) } else { Sign::Voice(channel) };
                self.hubs.unlock(hub, of, pin);
            }
            Ask::OpenRoom { hub, name, pin } => self.hubs.open_room(hub, name, &pin),
            Ask::CloseRoom { hub, channel } => self.hubs.close_room(hub, channel),
            Ask::Pins { on } => self.hubs.show_pins(on),
            Ask::Unpin { id, is_staff } => self.hubs.unpin(id, is_staff),
            Ask::Page { hub, text } => self.hubs.open(hub, text),
            Ask::Older => self.hubs.older(),
            Ask::Post { text, files, reply } => {
                if let Some(account) = &self.account
                    && (!files.is_empty() || !self.hubs.obeys(account, &text, reply, self.language))
                {
                    self.hubs.say(account, &text, files, reply);
                }
            }
            Ask::News { text, signature } => {
                let files = std::fs::read(text).ok().zip(std::fs::read(signature).ok());
                self.renewal = files.and_then(|(text, signature)| renewal::read(&text, &signature));
            }
            Ask::Fresh { path } => {
                if let Some(renewal) = &mut self.renewal {
                    renewal.check(std::path::Path::new(&path));
                }
            }
            Ask::Settle { yes } => self.hubs.settle(yes),
            Ask::Reply { text, code, hub, channel } => self.reply(&text, &code, hub.zip(channel)),
            Ask::Rewrite { id, text } => {
                if let Some(account) = &self.account {
                    self.hubs.rewrite(account, id, &text);
                }
            }
            Ask::Erase { id } => self.hubs.erase(id),
            Ask::Accuse { marked, reason } => self.hubs.accuse(marked, reason),
            Ask::AccuseFriend { key, marked, reason } => {
                self.trouble = None;
                self.accuse_friend(&key, marked, reason);
            }
            Ask::Appeal { text } => self.appeal(&text),
            Ask::Block { key, name, on } => self.block(&key, &name, on),
            Ask::Loudness { person, percent, is_screen } => {
                self.set_loudness(person, percent, is_screen);
            }
            Ask::Watch { person, on } => {
                if let Some(call) = &mut self.call {
                    call.watch(PeerId(person), on);
                }
            }
            Ask::See { person, on } => {
                if let Some(call) = &mut self.call {
                    call.see(PeerId(person), on);
                }
            }
            Ask::Camera { width, height, fps } => {
                if let Some(call) = &mut self.call {
                    let stream = Stream { size: (width, height), fps, has_sound: false };
                    call.set_lens((width > 0 && height > 0).then_some(stream));
                }
            }
            Ask::SkipMusic => self.skip_music(),
            Ask::Lyrics { on } => self.prompter.is_open = on,
            Ask::MusicVolume { percent } => {
                if let Some(account) = &mut self.account {
                    let sounds = &mut account.settings.sounds;
                    (sounds.music, sounds.music_off) = (percent.min(100), false);
                    account.save();
                }
            }
            Ask::PlaySound { id } => self.hubs.play(id),
            Ask::Reach(reach) => self.eyes.reach = reach,
            Ask::Taste { height, fps } => self.taste = Taste { height, fps },
            Ask::Manage { hub } => {
                if let Some(account) = &self.account {
                    self.hubs.manage(account, hub);
                }
            }
            Ask::Deed { hub, what } => self.hubs.deed(hub, what),
            Ask::Heard { hub, id } => {
                if let Some(account) = &mut self.account {
                    self.hubs.heard(account, hub, id);
                }
            }
            Ask::Small { on } => self.is_small = on,
            Ask::Chat { on } => self.chat.open(on),
            Ask::Tell { text, files } => {
                if let Some(call) = self.call.as_ref().filter(|_| !self.hubs.is_seated()) {
                    let snapshot = &call.snapshot();
                    let scene =
                        Scene { room: call.room(), snapshot, account: self.account.as_ref() };
                    self.trouble = self.chat.say(&scene, &text, files).err();
                }
            }
            Ask::Retry { yes } => {
                if let Some(account) = &self.account {
                    self.hubs.retry(account, yes);
                }
            }
            Ask::Prove { hub, code } => self.hubs.prove(hub, code),
            Ask::Join { invite, name, pin } => self.join(&invite, &name, pin),
            Ask::Reopen { room, pin } => self.reopen(&room, pin),
            Ask::Keep { room, on } => self.keep_room(&room, on),
            Ask::Drop { room } => self.drop_room(&room),
            Ask::Mute { on } => {
                if let Some(call) = &mut self.call {
                    call.mute(on);
                }
            }
            Ask::Deafen { on } => {
                if let Some(call) = &mut self.call {
                    call.deafen(on);
                }
            }
            Ask::Leave => {
                self.trouble = None;
                self.remember_room(true);
                self.visit = rooms::Visit::default();
                self.hubs.stand();
                self.circle.call_off();
                self.quiet_down();
                if let Some(call) = self.call.take() {
                    call.leave();
                }
            }
        }
        self.look()
    }

    /// Bloqueia quem tem esta chave, ou desfaz. Vale em todos os dispositivos da conta.
    fn block(&mut self, key: &str, name: &str, on: bool) {
        let Some(account) = &mut self.account else { return };
        let Some(key) = key.parse::<PublicKey>().ok().filter(|key| *key != account.key()) else {
            return;
        };
        set_blocked(&mut account.settings.people, (key, name), on, seconds());
        if on {
            let hex = key.to_string();
            account.settings.friends.retain(|friend| friend.key != hex);
        }
        account.save();
        self.circle.sync(account);
    }

    fn set_loudness(&mut self, person: u32, percent: u16, is_screen: bool) {
        let Some((call, account)) = self.call.as_ref().zip(self.account.as_mut()) else { return };
        let snapshot = call.snapshot();
        let Some(person) = snapshot.people.iter().find(|it| it.id.0 == person) else { return };
        let settings = &mut account.settings;
        let percent = percent.min(settings.audio.limit());
        meet(&mut settings.people, person, &settings.audio, seconds());
        if is_screen {
            let key = person.identity.map(|key| key.to_string());
            let known = settings.people.iter_mut().find(|it| Some(&it.key) == key.as_ref());
            if let Some(known) = known {
                (known.screen, known.screen_off) = (Some(percent), false);
            }
        } else {
            set_volume_of(&mut settings.people, &mut settings.audio, person, percent);
        }
        account.save();
    }

    /// Nada mais toca, e a conversa da sala acaba com ela.
    fn quiet_down(&mut self) {
        let name = self.call.as_ref().map(|call| call.snapshot().room);
        self.chat.leave(&name.unwrap_or_default());
        self.radio = Radio::default();
        self.jukebox.stop();
        self.eyes.screens.disconnect();
    }

    /// O que se escreve na sala, e o que toca na chamada.
    fn follow_sounds(&mut self) {
        let Some(call) = &mut self.call else { return };
        let (news, snapshot) = (call.news(), call.snapshot());
        let is_seated = self.hubs.is_seated();
        let mut rest = Vec::new();
        for event in news {
            match event {
                Event::Radio(from, note) if !is_seated => self.radio.heed(from, note),
                event if !is_seated => rest.push(event),
                _ => {}
            }
        }
        let people = &snapshot.people;
        self.radio.keep_if(|id| !is_seated && people.iter().any(|it| it.id == id));
        let account = self.account.as_ref();
        if !is_seated {
            let scene = Scene { room: call.room(), snapshot: &snapshot, account };
            self.chat.follow(&scene, rest, &mut self.pictures);
        }
        let hidden = account.map(Account::blocked).unwrap_or_default();
        let now = match self.hubs.playing() {
            Some((now, by)) => (!hidden.contains(&by)).then_some(now),
            None => self.radio.now().map(|(_, music, stream)| Now {
                music,
                at: 0,
                stream: Some(stream),
            }),
        };
        let now = now.filter(|now| !now.music.is_paused());
        let source = || self.hubs.seat_source(account?);
        let sounds = account.map(|it| it.settings.sounds.clone()).unwrap_or_default();
        self.jukebox.follow(&call.speakers(), now, sounds.music_now(), source);
        self.jukebox.gather(self.hubs.sounds(), source);
        let Some(account) = account else { return };
        for sound in self.hubs.take_played(account) {
            let from = self.hubs.seat_source(account);
            self.jukebox.play(call.speakers(), &sound, from, sounds.group);
        }
    }

    /// A música que toca, para a tela. A de quem bloqueei não toca.
    fn tune(&mut self) -> Option<Tune> {
        let account = self.account.as_ref();
        let volume = account.map(|it| it.settings.sounds.clone()).unwrap_or_default().music_now();
        let (music, at, by, face) = if let Some((now, by)) = self.hubs.playing() {
            let is_hidden = account.is_some_and(|it| it.blocked().contains(&by));
            let (name, face) = self.hubs.neighbor(by, &self.pictures).filter(|_| !is_hidden)?;
            (now.music, now.at, name, face)
        } else {
            let (from, music, _) = self.radio.now().filter(|(_, music, _)| !music.is_paused())?;
            let snapshot = self.call.as_ref()?.snapshot();
            let person = snapshot.people.iter().find(|it| it.id == from)?;
            (music, self.radio.at(), person.name.clone(), None)
        };
        let (verse, lyrics) = self.prompter.read(music, at, now());
        let (title, skips) = (music.title.clone(), music.skips);
        Some(Tune { title, by, face, volume, skips, verse, lyrics })
    }

    /// Pede a próxima a quem toca: o robô do servidor, ou o programa de quem ligou a rádio na sala.
    fn skip_music(&self) {
        if self.hubs.playing().is_some() {
            self.hubs.skip_music();
        } else if let (Some((from, ..)), Some(call)) = (self.radio.now(), &self.call) {
            call.ask_next(from);
        }
    }

    /// Toca algo nesta chamada agora. Para as provas.
    #[must_use]
    pub const fn is_music_playing(&self) -> bool {
        self.jukebox.is_playing()
    }

    /// Quantos sons do grupo já tocaram aqui. Para as provas.
    #[must_use]
    pub fn sounds_heard(&self) -> usize {
        self.jukebox.heard()
    }

    fn hang_up(&mut self) {
        self.remember_room(true);
        self.visit = rooms::Visit::default();
        self.hubs.stand();
        self.circle.call_off();
        self.quiet_down();
        if let Some(call) = self.call.take() {
            // A despedida leva um instante, e quem pediu pode ser a tela.
            std::thread::spawn(move || call.leave());
        }
    }

    pub(crate) fn forget(&mut self) {
        // Sem saber o PIN também se tira a conta daqui.
        let is_here = self.account.is_some() || self.is_locked();
        self.circle.stop_talks();
        self.close_account();
        self.care = Care::default();
        nekoyobu_storage::pin::lock();
        let is_gone = || self.folder.as_deref().is_some_and(Account::forget);
        if is_here {
            self.trouble = (!is_gone()).then_some(Trouble::NotSaved);
        }
    }

    /// Abre uma sala só para nós dois, e o chama.
    fn ring(&mut self, code: &str, room: &str) {
        self.trouble = None;
        self.hang_up();
        let Some(account) = &self.account else { return };
        if !self.circle.dial(account, code) {
            self.trouble = Some(Trouble::NoAnswer);
            return;
        }
        let about = RoomAbout { keeping: Keeping::Nobody, ..room.into() };
        let lent = self.circle.lent(account, &self.hubs, code);
        let network = Network { lent, ..self.network() };
        let call = Call::host(about, &account.me.name, network, &self.eyes);
        self.enter(false, call);
        self.visit.is_between_two = true;
        if self.call.is_none() {
            self.circle.call_off();
        }
    }

    fn follow_ring(&mut self) {
        let Some(call) = &self.call else { return self.circle.call_off() };
        let snapshot = call.snapshot();
        if self.visit.is_between_two && call.follow_company(&snapshot) {
            self.visit.is_between_two = false;
        }
        if let Err(trouble) = self.circle.follow_dialed(&snapshot) {
            self.hang_up();
            self.trouble = Some(trouble);
        }
    }

    fn sit(&mut self, hub: usize, channel: i64) {
        self.trouble = None;
        let Some(name) = self.account.as_ref().map(|it| it.me.name.clone()) else { return };
        self.hang_up();
        let network = self.network();
        let Some(entry) = self.hubs.sit(hub, channel, &network) else { return };
        self.call = Call::sit(entry, &name, &self.eyes);
        if self.call.is_none() {
            self.hubs.stand();
            self.trouble = Some(Trouble::NoSound);
        }
    }

    fn follow_hubs(&mut self) {
        if self.account.is_none() {
            return;
        }
        let network = self.network();
        if let Some(account) = &mut self.account {
            self.pictures.follow();
            self.hubs.follow(account, &network, &mut self.pictures);
        }
        self.follow_circle(&network);
        if let Some(account) = &self.account {
            // A lista pode ter mudado agora: a tela os conta pelo lugar.
            self.hubs.arrange(account);
        }
        self.follow_profile();
        self.follow_ring();
        let is_out = self.account.as_ref().is_some_and(|it| it.is_unlinked);
        if self.hubs.is_unlinked || self.circle.is_unlinked || is_out {
            self.hang_up();
            self.forget();
            self.trouble = Some(Trouble::Unlinked);
            return;
        }
        if self.call.is_none() {
            self.trouble = self.hubs.why_fell().or(self.trouble);
        }
        let (Some(call), Some(account)) = (&mut self.call, &self.account) else { return };
        let (hushed, is_me) = self.hubs.hushed(account.key());
        call.hush(&hushed, is_me, &account.settings);
        if !self.hubs.is_seated() {
            return;
        }
        let snapshot = call.snapshot();
        let secret = snapshot.invite.filter(|_| snapshot.is_host).map(|invite| invite.secret);
        match self.hubs.follow_voice(call.doing(), secret.as_deref()) {
            Some(Change::Only(only, secret)) => call.set_only(only, secret),
            Some(Change::Over(trouble)) => {
                self.hang_up();
                self.trouble = trouble;
            }
            Some(Change::Move(hub, channel)) => self.sit(hub, channel),
            None => {}
        }
    }

    fn follow_circle(&mut self, network: &Network) {
        let Some(account) = self.account.as_mut().filter(|it| !it.is_leaving) else { return };
        // Já com o nome: contar de novo por causa dele tiraria a voz de quem a tomasse nesse instante. O de
        // um canal se sabe antes de entrar, e aí o outro dispositivo precisa sair para dar o lugar. Por um
        // convite, só depois de entrar: a chamada pode nem se formar.
        let room = self.call.as_ref().and_then(|call| {
            let snapshot = call.snapshot();
            let is_in = snapshot.phase == Phase::InRoom || self.circle.speaks_here();
            self.hubs.seat_name().or_else(|| is_in.then_some(snapshot.room))
        });
        let state = (room, self.is_away, self.is_deaf);
        self.circle.follow(account, network, &mut self.hubs, &mut self.pictures, state);
        if self.circle.speaks.take().is_some() && self.call.is_some() {
            self.hang_up();
            self.trouble = Some(Trouble::Elsewhere);
        }
    }

    fn bring(&mut self, code: &str, recovers: bool) {
        // Uma por vez, e nunca por cima de outra.
        if self.empty().is_none() {
            return;
        }
        self.trouble = None;
        match Bringing::start(code, recovers, self.network().meeting) {
            Ok(bringing) => self.bringing = Some(bringing),
            Err(trouble) => self.trouble = Some(trouble),
        }
    }

    /// A conta acabou de abrir nesta pasta.
    fn settle(&mut self, folder: &std::path::Path) {
        self.pictures = Pictures::at(folder);
        self.peeks = Peeks::at(folder);
        if let Some(account) = &mut self.account {
            account.show_photo(&mut self.pictures);
        }
    }

    fn follow_bringing(&mut self) {
        let Some(result) = self.bringing.as_ref().and_then(Bringing::look) else { return };
        let (Some(bringing), Some(folder)) = (self.bringing.take(), self.folder.clone()) else {
            return;
        };
        let servers = self.network().meeting;
        match result.and_then(|content| bringing.settle(&content, &folder, servers)) {
            Ok(account) => {
                self.account = Some(account);
                self.settle(&folder);
            }
            Err(trouble) => self.trouble = Some(trouble),
        }
    }

    fn join(&mut self, invite: &str, name: &str, pin: String) {
        self.trouble = None;
        self.hang_up();
        let Ok(invite) = invite.trim().parse::<Invite>() else {
            self.trouble = Some(Trouble::BadInvite);
            return;
        };
        // De uma sala da lista, o mesmo convite serve também para abri-la.
        if let Some(room) = self.known_room(&invite) {
            return self.reopen(&room, pin);
        }
        // Com uma conta, o nome é o dela.
        let name = self.account.as_ref().map_or(name, |it| &it.me.name);
        let network = Network { pin: pin.clone(), ..self.network() };
        self.enter(!pin.is_empty(), Call::join(invite, name, network, &self.eyes));
    }

    /// Com a conta fechada por um PIN, ninguém escreve por ela.
    fn reply(&mut self, text: &str, code: &str, place: Option<(usize, i64)>) {
        if self.is_locked() {
            return;
        }
        // Com o app fechado, a ligação com a pessoa pode ter de se formar de novo.
        self.rouse();
        let Some(account) = &mut self.account else { return };
        if let Some((hub, channel)) = place {
            self.hubs.reply(account, hub, channel, text, self.language);
        } else {
            self.trouble = self.circle.reply(account, code, text).err();
        }
    }

    /// As telas a que não assisto, no canal em que estou, com a imagem parada de cada uma.
    fn with_glimpses(&mut self, mut shown: Shown) -> Shown {
        let mut seen = Vec::new();
        let waits = |it: &&mut Face| it.screen.is_some() && !it.is_watched && !it.is_me;
        for face in shown.people.iter_mut().filter(waits) {
            let key = face.key.as_ref().and_then(|key| key.parse::<PublicKey>().ok());
            let found = key.and_then(|key| Some((key, self.hubs.glimpse(key)?)));
            if let Some((key, jpeg)) = found {
                seen.push(key);
                face.glimpse = self.peeks.show(key, &jpeg);
            }
        }
        self.peeks.keep(&seen);
        shown
    }

    fn look(&mut self) -> Shown {
        self.follow_bringing();
        self.follow_keeping();
        if !self.follow_justice() {
            self.follow_hubs();
        }
        // Só depois de ler tudo o que chegou: cochilar fecha as conversas.
        self.follow_rest();
        self.remember_room(false);
        let shown = self.look_at_call();
        self.follow_sounds();
        let camera = self.call.as_mut().and_then(|call| {
            call.follow_screens(self.is_away, self.is_small);
            call.follow_lens(self.is_away)
        });
        let shown = self.with_glimpses(shown);
        let is_in_room = self.call.is_some() && !self.hubs.is_seated();
        let tune = self.tune();
        let people = account_people(self.account.as_ref());
        let me = self.account.as_ref().map(|it| Me { motion: self.my_motion(it), ..it.me.clone() });
        let hubs =
            self.account.as_ref().map(|it| self.hubs.shown(it, &self.pictures)).unwrap_or_default();
        let account = self.account.as_ref();
        Shown {
            me,
            is_bringing: self.bringing.is_some(),
            is_locked: self.is_locked(),
            banned: self.banned(),
            has_crew: self.account.as_ref().is_some_and(|it| it.medals.crew().is_some()),
            pin_wait: self.pin_wait(),
            paper: self.care.paper(),
            rests: self.rests(),
            is_lending: self.care.is_lending(),
            hubs,
            alerts: account
                .map(|it| {
                    let mut all = self.circle.alerts(it);
                    all.extend(self.hubs.alerts(it, &self.pictures));
                    all
                })
                .unwrap_or_default(),
            elsewhere: account.filter(|_| self.call.is_none()).and_then(|it| {
                self.hubs.elsewhere(it.key()).or_else(|| self.circle.elsewhere.clone())
            }),
            talk: account.and_then(|it| self.hubs.talk(it, &self.pictures, self.language)),
            desk: account.and_then(|it| self.hubs.desk(it, &self.pictures)),
            friends: account
                .map(|it| self.circle.shown(it, &self.hubs, &self.pictures))
                .unwrap_or_default(),
            lines: self.circle.lines(),
            rooms: account.map(Account::rooms).unwrap_or_default(),
            entered: self.hubs.entered(),
            here: account.and_then(|it| self.hubs.here(it, &self.pictures)),
            calling: account.and_then(|it| self.circle.calling(it, &self.hubs, &self.pictures)),
            rings: account.map(|it| self.circle.rings(it)).unwrap_or_default(),
            chat: is_in_room.then(|| self.chat.shown()),
            tune,
            renewal: self.renewal.clone(),
            blocked: people,
            camera,
            ..shown
        }
    }

    /// A daqui ou, enquanto ela não veio, a de um servidor.
    fn my_motion(&self, account: &Account) -> Option<String> {
        if account.photo_at().is_some() {
            return account.me.motion.clone();
        }
        self.hubs.my_motion(account.key(), &self.pictures)
    }

    /// Conta aos amigos e à chamada quando o meu perfil muda, aqui ou em outro dispositivo.
    fn follow_profile(&mut self) {
        let Some(account) = &mut self.account else { return self.told = None };
        account.end_mood();
        if std::mem::take(&mut account.has_news) {
            self.circle.tell_links(account);
            self.hubs.tell_links(account);
            if let Some(call) = &self.call {
                call.room().set_links(account.linked(), account.rosters());
            }
        }
        let now = (account.me.clone(), account.photo.clone());
        // A primeira vez, as ligações já nascem com ele.
        if self.told.as_ref().is_some_and(|told| *told != now) {
            self.circle.tell_me(account);
            if let Some(call) = &self.call {
                let photo = &account.photo;
                call.room().set_photo(photo.still.clone(), photo.motion.clone());
                call.room().set_phrase(&account.settings.interface.phrase);
                call.room().set_presence(account.standing());
            }
        }
        self.told = Some(now);
    }

    fn look_at_call(&mut self) -> Shown {
        if let Some(call) = &mut self.call {
            // Abrir uma tela inteira e mandar a câmera ao mesmo tempo atrasa as duas, mesmo em um celular bom.
            call.set_taste(if call.is_on_air() { eased(self.taste) } else { self.taste });
        }
        if let Some(end) = self.call.as_mut().and_then(Call::follow) {
            self.trouble = why(&end);
            self.end_visit(&end);
            self.quiet_down();
            self.call = None;
            self.hubs.fall();
        }
        let Some(call) = &self.call else {
            return Shown { trouble: self.trouble, ..Shown::default() };
        };
        let snapshot = call.snapshot();
        Shown {
            stage: match snapshot.phase {
                Phase::Waiting => Stage::Waiting,
                Phase::InRoom => Stage::InCall,
                _ => Stage::Entering,
            },
            people: call.faces(
                &snapshot,
                match &self.account {
                    Some(it) => (it.me.face.clone(), self.my_motion(it)),
                    None => (None, None),
                },
                &mut self.pictures,
                self.account.as_ref().map(|it| &it.settings),
            ),
            room: snapshot.room,
            muted: call.is_muted,
            deafened: call.is_deafened,
            has_microphone: call.has_microphone(),
            trouble: None,
            ..Shown::default()
        }
    }
}

/// O máximo que se pede de uma tela com a câmera deste celular no ar.
fn eased(taste: Taste) -> Taste {
    let most = |it: Option<u32>, most: u32| Some(it.map_or(most, |it| it.min(most)));
    Taste { height: most(taste.height, 720), fps: most(taste.fps, 30) }
}

fn account_people(account: Option<&Account>) -> Vec<Blocked> {
    let all = account.map(|it| blocked(&it.settings.people)).unwrap_or_default();
    all.into_iter().map(|(key, name)| Blocked { key: key.to_string(), name }).collect()
}

/// O app de verdade. Há um só por processo, e o serviço que segura a chamada fala com o mesmo que a tela.
static APP: Mutex<Option<App>> = Mutex::new(None);

/// As imagens dele. À parte, para um quadro da câmera não esperar por um pedido da tela.
static SCREENS: LazyLock<Screens> = LazyLock::new(Screens::default);

/// Atende um pedido em JSON. O que não entende é como só olhar: a tela pode ser mais nova.
pub fn call(words: &str) -> String {
    let mut app = APP.lock().unwrap_or_else(PoisonError::into_inner);
    let ask = serde_json::from_str(words).unwrap_or(Ask::Look);
    let shown = app
        .get_or_insert_with(|| App {
            eyes: Eyes { screens: SCREENS.clone(), ..Eyes::default() },
            ..App::default()
        })
        .answer(ask);
    serde_json::to_string(&shown).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::{Duration, Instant};

    use nekoyobu_meeting_point::Server;
    use nekoyobu_network::{Feed, Picture, Room, Sink};

    use super::*;

    #[test]
    fn a_camera_on_air_asks_less_of_the_screens() {
        let ask = |height, fps| {
            let eased = eased(Taste { height, fps });
            (eased.height, eased.fps)
        };
        assert_eq!(ask(None, None), (Some(720), Some(30)));
        assert_eq!(ask(Some(1080), Some(60)), (Some(720), Some(30)));
        // Quem já pediu menos continua com menos.
        assert_eq!(ask(Some(480), Some(15)), (Some(480), Some(15)));
    }

    struct Deaf;

    impl Sink for Deaf {
        fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
            0
        }
    }

    fn until(app: &mut App, what: &str, done: impl Fn(&Shown) -> bool) -> Shown {
        let start = Instant::now();
        loop {
            let shown = app.answer(Ask::Look);
            if done(&shown) {
                return shown;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "não aconteceu: {what} {shown:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Uma foto precisa ser mesmo um JPEG.
    const FACE: &[u8; 5078] = include_bytes!("../../../apps/server/examples/faixa.jpg");

    /// Entra com o convite, aparece para os outros, silencia, sai, e diz por que não deu.
    #[test]
    fn a_phone_joins_a_room_with_an_invite() {
        nekoyobu_audio::silence();
        let server = Server::start();
        let (photo, motion): (Arc<[u8]>, Arc<[u8]>) = ((*FACE).into(), (*b"quadros").into());
        let network = Network {
            meeting: vec![server.address.clone()],
            photo: Some(photo.clone()),
            motion: Some(motion.clone()),
            ..Network::default()
        };
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let host = Room::host("Ana", "Sala", (false, false), network, sinks).unwrap();
        let folder = std::env::temp_dir().join(format!("nekoyobu-app-{}", std::process::id()));
        let mut app = App::at(server.address.clone());
        assert_eq!(app.answer(Ask::Look), Shown::default());
        let shown = app.answer(Ask::Join {
            invite: "isto não é".into(),
            name: "Lia".into(),
            pin: String::new(),
        });
        assert_eq!(shown.trouble, Some(Trouble::BadInvite));

        let start = Instant::now();
        let invite = loop {
            if let Some(invite) = host.snapshot().invite {
                break invite;
            }
            assert!(start.elapsed() < Duration::from_secs(10));
        };
        app.answer(Ask::Join {
            invite: format!(" {invite} \n"),
            name: "Lia".into(),
            pin: String::new(),
        });
        let shown = until(&mut app, "entrar", |it| {
            it.stage == Stage::InCall && it.people.len() == 2 && it.people[1].connected
        });
        assert_eq!((shown.room.as_str(), shown.people[1].name.as_str()), ("Sala", "Ana"));
        assert!(shown.people[0].is_me && shown.trouble.is_none());
        // A foto e a animada chegam à tela pelo nome do arquivo em que ficaram.
        app.pictures = Pictures::at(&folder);
        let shown = until(&mut app, "as duas", |it| {
            it.people[1].motion.is_some() && it.people[1].face.is_some()
        });
        let ana = &shown.people[1];
        for (hash, data) in [(&ana.face, &photo), (&ana.motion, &motion)] {
            let file = folder.join("Cache").join(hash.as_ref().unwrap());
            assert_eq!(std::fs::read(file).unwrap(), **data);
        }
        let _ = std::fs::remove_dir_all(&folder);
        app.answer(Ask::Mute { on: true });
        let start = Instant::now();
        while !host.snapshot().people.iter().any(|it| it.name == "Lia" && it.mic_muted) {
            assert!(start.elapsed() < Duration::from_secs(10), "Ana não soube");
            std::thread::sleep(Duration::from_millis(10));
        }
        // Não ouvir também silencia, e falar de novo volta a ouvir.
        let shown = app.answer(Ask::Deafen { on: true });
        assert!(shown.muted && shown.deafened);
        let shown = app.answer(Ask::Mute { on: false });
        assert!(!shown.muted && !shown.deafened);
        assert_eq!(app.answer(Ask::Leave), Shown::default());

        // Com um PIN, ela o pede, e diz quando não é ele.
        host.lock(nekoyobu_network::seal_pin("2468").ok());
        for (pin, trouble) in [("", Trouble::RoomPin), ("1111", Trouble::WrongPin)] {
            let invite = invite.to_string();
            app.answer(Ask::Join { invite, name: "Lia".into(), pin: pin.into() });
            let shown = until(&mut app, "pedir o PIN", |it| it.stage == Stage::Home);
            assert_eq!(shown.trouble, Some(trouble));
        }
        app.answer(Ask::Join {
            invite: invite.to_string(),
            name: "Lia".into(),
            pin: "2468".into(),
        });
        until(&mut app, "o PIN certo", |it| it.people.len() == 2 && it.people[1].connected);
        app.answer(Ask::Leave);

        // A sala fecha com ele dentro: volta ao início, e diz por quê.
        app.answer(Ask::Join {
            invite: invite.to_string(),
            name: "Lia".into(),
            pin: "2468".into(),
        });
        until(&mut app, "voltar", |it| it.people.len() == 2 && it.people[1].connected);
        host.close();
        let shown = until(&mut app, "fechar", |it| it.stage == Stage::Home);
        assert_eq!(shown.trouble, Some(Trouble::Closed));
    }

    #[derive(Default, Clone)]
    struct Counts(Arc<AtomicU32>);

    impl Sink for Counts {
        fn voice(&mut self, _: u64, _: &[u8], _: u64) -> u32 {
            0
        }

        fn picture(&mut self, feed: Feed, _: Picture) {
            assert_eq!(feed, Feed::Camera);
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// Assiste à tela de Ana só quando pede, vê a câmera sozinha, nada com o app fora da tela, e a minha câmera
    /// chega a ela.
    #[test]
    fn a_phone_watches_and_is_seen() {
        nekoyobu_audio::silence();
        let server = Server::start();
        let network = Network { meeting: vec![server.address.clone()], ..Network::default() };
        let seen = Counts::default();
        let mine = seen.clone();
        let sinks = Box::new(move |_| Box::new(mine.clone()) as Box<dyn Sink>);
        let host = Room::host("Ana", "Sala", (false, false), network, sinks).unwrap();
        let wait = |what: &str, done: &mut dyn FnMut() -> bool| {
            let start = Instant::now();
            while !done() {
                assert!(start.elapsed() < Duration::from_secs(20), "não aconteceu: {what}");
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        wait("convite", &mut || host.snapshot().invite.is_some());
        let invite = host.snapshot().invite.unwrap().to_string();
        let mut app = App::at(server.address.clone());
        app.answer(Ask::Join { invite, name: "Lia".into(), pin: String::new() });
        let shown = until(&mut app, "entrar", |it| it.people.len() == 2 && it.people[1].connected);
        let ana = shown.people[1].id;
        let stream = |size| Some(Stream { size, fps: 30, has_sound: false });
        host.share(Feed::Screen, stream((1280, 720)), 2_000_000);
        host.share(Feed::Camera, stream((640, 480)), 500_000);
        let shown = until(&mut app, "saber das duas", |it| {
            it.people[1].screen == Some((1280, 720)) && it.people[1].camera == Some((640, 480))
        });
        assert!(shown.people[1].is_seen && !shown.people[1].is_watched);
        let watches = |feed| host.snapshot().people.iter().any(|it| it.watches_me[feed]);
        let (screen, camera) = (Window::default(), Window::default());
        app.screens().set_window((Feed::Screen, PeerId(ana)), screen.clone(), true);
        app.screens().set_window((Feed::Camera, PeerId(ana)), camera.clone(), true);
        let media = host.media();
        let whole: Arc<[u8]> =
            [0, 0, 1, 0x67, 0x64, 0, 40, 0xac, 0, 0, 1, 0x68, 0xee, 0, 0, 1, 0x65, 9, 9].into();
        let send = |app: &mut App, feed, window: &Window, count: u32| {
            wait("a imagem", &mut || {
                app.answer(Ask::Look);
                media.picture(feed, nekoyobu_clock::now(), Codec::H264, whole.clone());
                window.shown() >= count
            });
        };
        send(&mut app, Feed::Camera, &camera, 3);
        assert!(!watches(Feed::Screen) && screen.shown() == 0, "a tela espera a pessoa querer");
        app.answer(Ask::Watch { person: ana, on: true });
        send(&mut app, Feed::Screen, &screen, 3);
        assert!(app.answer(Ask::Look).people[1].is_watched);
        // Peço menos dela, e ela fica sabendo.
        app.answer(Ask::Taste { height: Some(720), fps: None });
        wait("o gosto", &mut || {
            app.answer(Ask::Look);
            host.snapshot().people[0].taste == Taste { height: Some(720), fps: None }
        });

        // Fora da tela, nada. Na volta, tudo como estava.
        app.answer(Ask::Away { on: true, listens: false });
        wait("largar as duas", &mut || {
            app.answer(Ask::Look);
            !watches(Feed::Screen) && !watches(Feed::Camera)
        });
        app.answer(Ask::Away { on: false, listens: false });
        let (first, second) = (screen.shown(), camera.shown());
        send(&mut app, Feed::Screen, &screen, first + 1);
        send(&mut app, Feed::Camera, &camera, second + 1);
        app.answer(Ask::See { person: ana, on: false });
        wait("esconder a câmera", &mut || {
            app.answer(Ask::Look);
            !watches(Feed::Camera) && watches(Feed::Screen)
        });
        // Com a chamada só na barra, a câmera não vem. A tela continua, pelo som dela.
        app.answer(Ask::See { person: ana, on: true });
        app.answer(Ask::Small { on: true });
        for _ in 0..40 {
            app.answer(Ask::Look);
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(!watches(Feed::Camera) && watches(Feed::Screen));
        app.answer(Ask::Small { on: false });
        wait("voltar à chamada", &mut || {
            app.answer(Ask::Look);
            watches(Feed::Camera)
        });
        // Ela para e volta: é outra tela, que espera eu querer.
        host.share(Feed::Screen, None, 0);
        until(&mut app, "parar", |it| it.people[1].screen.is_none() && !it.people[1].is_watched);
        host.share(Feed::Screen, stream((1280, 720)), 2_000_000);
        let shown = until(&mut app, "voltar", |it| it.people[1].screen.is_some());
        assert!(!shown.people[1].is_watched);

        // A minha câmera: só manda quando alguém a vê, com uma imagem completa para quem chega.
        let shown = app.answer(Ask::Camera { width: 720, height: 1280, fps: 30 });
        let wish = shown.camera.unwrap();
        assert!(!wish.is_watched && (1_500_000..2_500_000).contains(&wish.bitrate), "{wish:?}");
        let lia = host.snapshot().people[0].id;
        wait("Ana saber", &mut || {
            app.answer(Ask::Look);
            host.snapshot().people[0].stream.camera.is_some_and(|it| it.size == (720, 1280))
        });
        host.watch(Feed::Camera, lia, true);
        until(&mut app, "ser vista", |it| {
            it.camera.is_some_and(|it| it.is_watched && it.keyframes > wish.keyframes)
        });
        wait("Ana ver", &mut || {
            app.answer(Ask::Look);
            app.screens().send(&whole);
            seen.0.load(Ordering::Relaxed) > 2
        });
        assert!(app.answer(Ask::Away { on: true, listens: false }).camera.is_none());
        wait("sumir para Ana", &mut || {
            app.answer(Ask::Look);
            host.snapshot().people[0].stream.camera.is_none()
        });
        assert!(app.answer(Ask::Away { on: false, listens: false }).camera.is_some());
        let shown = app.answer(Ask::Camera { width: 0, height: 0, fps: 0 });
        assert!(shown.camera.is_none());
        app.answer(Ask::Leave);
    }

    /// Quem transmite em AV1 sem nunca mandar uma imagem que se abra: o celular pede em H.264.
    #[test]
    fn a_phone_that_sees_nothing_asks_for_the_plain_format() {
        nekoyobu_audio::silence();
        let server = Server::start();
        let network = Network { meeting: vec![server.address.clone()], ..Network::default() };
        let sinks = Box::new(|_| Box::new(Deaf) as Box<dyn Sink>);
        let host = Room::host("Ana", "Sala", (false, false), network, sinks).unwrap();
        let start = Instant::now();
        while host.snapshot().invite.is_none() {
            assert!(start.elapsed() < Duration::from_secs(10));
        }
        let invite = host.snapshot().invite.unwrap().to_string();
        let mut app = App::at(server.address.clone());
        app.eyes.plays = vec![Codec::Av1];
        app.answer(Ask::Join { invite, name: "Lia".into(), pin: String::new() });
        let stream = Stream { size: (1280, 720), fps: 30, has_sound: false };
        host.share(Feed::Screen, Some(stream), 2_000_000);
        let shown =
            until(&mut app, "a tela", |it| it.people.len() == 2 && it.people[1].screen.is_some());
        let ana = shown.people[1].id;
        app.answer(Ask::Watch { person: ana, on: true });
        let plays = || host.snapshot().people[0].plays.clone();
        assert_eq!(plays(), [Codec::H264, Codec::Av1]);
        // Um quadro que depende de outro, que ninguém tem.
        let media = host.media();
        let part: Arc<[u8]> = [0x12, 0, 0x32, 4, 0x30, 9, 9, 9].into();
        let start = Instant::now();
        while plays() != [Codec::H264] {
            assert!(start.elapsed() < Duration::from_secs(12), "não pediu");
            app.answer(Ask::Look);
            media.picture(Feed::Screen, nekoyobu_clock::now(), Codec::Av1, part.clone());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(start.elapsed() > Duration::from_secs(3), "cedo demais");
        app.answer(Ask::Leave);
    }

    /// A tela só conhece estes nomes: mudar um sem mudar o Kotlin a deixaria cega.
    #[test]
    fn the_screen_and_the_rest_agree_on_the_words() {
        let shown = call(r#"{"do":"join","invite":"x","name":"Lia"}"#);
        assert_eq!(
            shown,
            r#"{"stage":"home","room":"","people":[],"muted":false,"deafened":false,"has_microphone":false,"trouble":"bad_invite","me":null,"is_bringing":false,"is_locked":false,"pin_wait":null,"rests":null,"paper":null,"is_lending":false,"hubs":[],"desk":null,"talk":null,"friends":[],"lines":[],"rings":[],"alerts":[],"elsewhere":null,"rooms":[],"entered":null,"here":null,"calling":null,"chat":null,"tune":null,"blocked":[],"camera":null,"renewal":null,"banned":null,"has_crew":false}"#
        );
        assert_eq!(call(r#"{"do":"algo novo"}"#), shown);
    }
}
