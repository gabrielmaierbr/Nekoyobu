//! Conversa escrita da chamada. Só existe em memória: some ao sair da sala.

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::app::HUB;
use crate::draft::Draft;
use crate::film::{is_audio, is_film};
use crate::friends::PAST;
use crate::marks;
use crate::past::OLD;
use crate::pictures::{Picture, comes_alone};
use crate::preview::LinkCard;
use crate::ui::copied::SHOWN as SHOWN_COPIED;
use crate::ui::widgets::shorten;
use nekoyobu_audio::note::Recorder;
use nekoyobu_hub::TYPING;
use nekoyobu_network::{FileId, PeerId, Preview, Snapshot, Transfer, TransferState, clean_text};

/// Mensagens guardadas. As mais antigas saem.
pub const MOST: usize = 500;
/// Uma entrega normal leva bem menos. Antes disto não vale avisar.
const PATIENCE: Duration = Duration::from_secs(3);

/// No lugar do número de uma carta: a mensagem espera em outro dispositivo meu, e é ele que a manda.
pub const ELSEWHERE: &str = "outro";

/// Arquivos em uma mensagem só.
pub const MOST_FILES: usize = 10;
/// Por quanto tempo uma mensagem ainda recebe o que faltava dela.
const JOINS: Duration = Duration::from_secs(60);

/// Mensagens seguidas da mesma pessoa ficam juntas, até este tempo depois da primeira, em segundos.
pub const TOGETHER: u64 = 7 * 60;

/// Letras e tempo da mensagem no aviso.
const PREVIEW: usize = 80;
const SHOWN: Duration = Duration::from_secs(6);

/// Para quem vai a próxima mensagem. Sem `id`, para todos.
#[derive(Debug, Clone)]
pub struct Recipient {
    pub id: Option<PeerId>,
    pub name: String,
}

impl PartialEq for Recipient {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl fmt::Display for Recipient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Author {
    /// Com o número da mensagem, para acompanhar a entrega.
    Me(u32),
    Peer(PeerId),
}

#[derive(Debug, Clone)]
pub struct Line {
    pub author: Author,
    /// Quem mandou ou, em uma privada minha, quem recebe.
    pub name: String,
    pub private: bool,
    pub text: String,
    /// Hora e minuto.
    pub time: Option<(u16, u16)>,
    /// Quando foi, em segundos desde 1970, se foi antes de o programa abrir.
    pub since: Option<u64>,
    pub at: Instant,
    /// O que foi junto com o texto, ou no lugar dele.
    pub files: Vec<FileCard>,
    /// Número que a mensagem tem para quem a mandou. Só com arquivos, o do primeiro.
    pub number: u32,
    /// O que há no link dela.
    pub preview: Option<LinkCard>,
    /// Não chegou a esta pessoa antes de a ligação cair. Vai de novo quando ela voltar.
    pub waits_for: Option<String>,
    /// Enquanto espera, está fechada em um servidor dos dois, com este número.
    pub letter: Option<String>,
    /// Já chegou, mas a pessoa quer parecer fora: aparece como se esperasse por ela.
    pub seems_late: Option<String>,
    /// Quem a escreveu pode chamar o servidor inteiro.
    pub calls_all: bool,
}

#[derive(Debug, Clone)]
pub struct FileCard {
    pub id: FileId,
    pub name: String,
    pub size: u64,
    /// Apelido de quem mandou.
    pub from: String,
    /// Aparece na conversa. `None` para os outros arquivos.
    pub picture: Option<Picture>,
    /// Onde está o original, quando fui eu que mandei.
    pub mine: Option<PathBuf>,
    /// Veio para uma pasta que some ao sair, sem a pessoa escolher onde salvar.
    pub passing: bool,
}

/// O que distingue uma mensagem das outras: as que vêm do registro chegam todas no mesmo instante.
type Mark = (Instant, u32, Author);

impl Line {
    const fn mark(&self) -> Mark {
        (self.at, self.number, self.author)
    }

    /// Segundos desde 1970.
    fn moment(&self) -> u64 {
        let now = crate::journal::now() / 1000;
        self.since.unwrap_or_else(|| now.saturating_sub(self.at.elapsed().as_secs()))
    }

    /// Continua o que `first` começou: a mesma pessoa, para os mesmos, logo depois.
    pub fn goes_with(&self, first: &Self) -> bool {
        let is_same = match (first.author, self.author) {
            (Author::Me(_), Author::Me(_)) => true,
            (Author::Peer(one), Author::Peer(two)) => one == two,
            _ => false,
        };
        let gap = self.moment().saturating_sub(first.moment());
        is_same && first.private == self.private && first.name == self.name && gap <= TOGETHER
    }
}

impl FileCard {
    pub fn is_audio(&self) -> bool {
        is_audio(&self.name)
    }

    pub fn is_film(&self) -> bool {
        is_film(&self.name)
    }

    /// Veio em uma ligação que já acabou. O que não chegou não chega mais.
    pub fn is_past(&self) -> bool {
        self.id.owner == Some(PAST) || self.is_old()
    }

    /// É de outro dia: só ficou o nome.
    pub fn is_old(&self) -> bool {
        self.id.owner == Some(OLD)
    }

    /// Uma imagem que apareceria sozinha, se viesse de alguém conhecido.
    pub fn is_held(&self, snapshot: &Snapshot) -> bool {
        let is_offered = |transfer: &Transfer| transfer.state == TransferState::Offered;
        self.picture.is_none()
            && self.id.owner != Some(HUB)
            && comes_alone(&self.name, self.size)
            && self.arrival(snapshot).is_some_and(is_offered)
    }

    /// O arquivo inteiro, se já está neste computador.
    pub fn here<'a>(&'a self, snapshot: &'a Snapshot) -> Option<&'a Path> {
        self.mine.as_deref().or_else(|| self.arrival(snapshot)?.path.as_deref())
    }

    /// O mesmo, ou o que já chegou dele.
    pub fn so_far<'a>(&'a self, snapshot: &'a Snapshot) -> Option<&'a Path> {
        self.here(snapshot).or_else(|| self.arrival(snapshot)?.partial.as_deref())
    }

    /// O recebimento, quando foi outra pessoa que mandou.
    pub fn arrival<'a>(&self, snapshot: &'a Snapshot) -> Option<&'a Transfer> {
        self.id.owner?;
        snapshot.transfers.iter().find(|it| it.id == self.id)
    }
}

/// Escolhido, mas ainda não enviado.
#[derive(Debug, Clone)]
pub struct Attachment {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    /// Aparece antes de enviar. `None` para os outros arquivos.
    pub picture: Option<Picture>,
}

#[derive(Debug, Default)]
pub struct Chat {
    pub draft: Draft,
    /// Pessoa escolhida. `None` é a sala toda.
    pub to: Option<Recipient>,
    pub lines: Vec<Line>,
    pub files: Vec<Attachment>,
    pub unread: usize,
    /// Mensagem que chegou com o painel fechado: quem mandou e o começo do texto.
    preview: Option<(String, String, Instant)>,
    /// A que foi copiada, quem a mandou, e quando se copiou.
    copied: Option<(Mark, Instant)>,
    /// Imagem ou vídeo ampliado.
    pub enlarged: Option<FileId>,
    /// Vídeo pedido, que começa quando houver o que mostrar.
    pub wanted: Option<FileId>,
    /// Dos vídeos, em porcentagem.
    pub volume: Volume,
    /// A mensagem de voz que estou gravando.
    pub recorder: Option<Recorder>,
    /// Os spoilers que já quis ver: de que mensagem, e qual dela.
    pub revealed: HashSet<(Instant, usize)>,
    /// Quem está escrevendo aqui, e quando contou.
    writing: Vec<(PeerId, String, Instant)>,
    /// Quando contei que estou escrevendo.
    told: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume(pub u16);

impl Default for Volume {
    fn default() -> Self {
        Self(100)
    }
}

#[derive(Debug, Clone)]
pub enum ChatMessage {
    Draft(String),
    /// O que se fez no campo de escrever.
    Write(iced::widget::text_editor::Action),
    /// Põe este sinal em volta do que está escrito, ou o tira.
    Style(marks::Sign),
    To(Recipient),
    Send,
    /// Copia a mensagem nesta posição.
    Copy(usize),
    /// Clicou em um link desta mensagem: copia ou, com Ctrl, abre.
    Link(usize, String),
    OpenLink(String),
    /// O que há no link da mensagem que mandei, e a quem ela foi.
    Looked(u32, Option<PeerId>, Option<Preview>),
    /// Abre a escolha de arquivos.
    Attach,
    /// Escolhidos ou soltos na janela.
    Picked(Vec<PathBuf>),
    Attached(Vec<Attachment>),
    /// Ctrl+V: a imagem ou os arquivos copiados viram anexos.
    Paste,
    /// A prévia do anexo deste arquivo, ou não deu.
    Sketched(PathBuf, Option<Picture>),
    /// Tira o anexo nesta posição.
    Detach(usize),
    /// Mostra as imagens desta mensagem, que esperavam um clique.
    Show(FileId),
    /// Pergunta onde salvar.
    Accept(FileId),
    SaveTo(FileId, Option<PathBuf>),
    /// Recusa ou desiste.
    Stop(FileId),
    Hold(FileId, bool),
    /// Abre a pasta com o arquivo selecionado.
    Reveal(PathBuf),
    /// A imagem foi aberta, ou não deu.
    Drawn(FileId, Option<Picture>),
    /// A imagem foi copiada para onde a pessoa escolheu, ou não deu.
    Saved(bool),
    /// Amplia uma imagem ou vídeo, ou volta.
    Enlarge(Option<FileId>),
    /// Toca o vídeo, ou pausa.
    Play(FileId),
    /// Vai a um ponto do vídeo que está tocando, de 0 a 1.
    GoTo(f32),
    /// Dos vídeos.
    Volume(u16),
    /// Copia o arquivo, para colar em outro lugar.
    CopyFile(FileId),
    FileCopied(FileId, bool),
    /// Abre o vídeo no programa que a pessoa usa.
    OpenOutside(FileId),
    /// Começa a gravar uma mensagem de voz.
    Record,
    /// Manda o que foi gravado, ou joga fora.
    Recorded(bool),
    /// O arquivo dela, pronto para ir.
    Spoken(Vec<Attachment>),
    /// Manda este sticker, sem o que está escrito.
    Sticker(PathBuf),
    /// Põe na minha coleção um que recebi.
    KeepSticker(FileId),
    /// Um novo, desta imagem.
    MakeSticker(FileId),
}

impl Chat {
    /// Esta pessoa está escrevendo.
    pub fn hear_writing(&mut self, who: PeerId, name: String) {
        self.writing.retain(|(id, _, at)| *id != who && at.elapsed() < TYPING);
        self.writing.push((who, name, Instant::now()));
    }

    /// Ela mandou, ou saiu.
    pub fn stop_writing(&mut self, who: PeerId) {
        self.writing.retain(|(id, ..)| *id != who);
    }

    pub fn writers(&self) -> impl Iterator<Item = &str> {
        let now = self.writing.iter().filter(|(.., at)| at.elapsed() < TYPING);
        now.map(|(_, name, _)| name.as_str())
    }

    /// Se é hora de contar que estou escrevendo: ao começar, e de tempos em tempos.
    pub fn tells_writing(&mut self) -> bool {
        let letters = self.draft.trim().chars().count();
        // A primeira letra é outra mensagem: a de antes já foi.
        if letters < 2 {
            self.told = self.told.filter(|at| at.elapsed().as_secs() < 1);
        }
        if letters == 0 {
            return false;
        }
        let is_time = self.told.is_none_or(|at| at.elapsed() >= TYPING / 2);
        if is_time {
            self.told = Some(Instant::now());
        }
        is_time
    }

    pub fn write(&mut self, text: &str) {
        self.draft.set(text);
    }

    pub fn choose(&mut self, recipient: Recipient) {
        self.to = Some(recipient).filter(|recipient| recipient.id.is_some());
    }

    /// Quem ia receber em particular saiu. A mensagem não pode ir para todos por engano.
    pub fn lost_recipient(&self, snapshot: &Snapshot) -> Option<&str> {
        let to = self.to.as_ref()?;
        let is_here = snapshot.people.iter().any(|person| Some(person.id) == to.id);
        (!is_here).then_some(&to.name)
    }

    /// O texto a mandar agora, se der para mandar. Só com anexos, vem vazio.
    pub fn ready(&self, snapshot: &Snapshot) -> Option<String> {
        let text = clean_text(&self.draft);
        // Sozinho na sala também se escreve: fica no registro daqui.
        let can = self.lost_recipient(snapshot).is_none();
        (can && !(text.is_empty() && self.files.is_empty())).then_some(text)
    }

    /// O texto que pode esperar por quem não está. Um arquivo não espera: ele sai do lugar.
    pub fn for_later(&self) -> Option<String> {
        let text = clean_text(&self.draft);
        (self.files.is_empty() && !text.is_empty()).then_some(text)
    }

    pub fn file(&self, id: FileId) -> Option<&FileCard> {
        self.lines.iter().flat_map(|line| &line.files).find(|file| file.id == id)
    }

    /// Troca a imagem deste arquivo, em todas as mensagens em que ele está.
    pub fn draw(&mut self, id: FileId, picture: Option<&Picture>) {
        for file in self.lines.iter_mut().flat_map(|line| &mut line.files) {
            if file.id == id {
                file.picture = picture.cloned();
            }
        }
    }

    pub fn set_passing(&mut self, id: FileId, on: bool) {
        for file in self.lines.iter_mut().flat_map(|line| &mut line.files) {
            if file.id == id {
                file.passing = on;
            }
        }
    }

    /// Os arquivos da mensagem em que este está.
    pub fn beside(&mut self, id: FileId) -> &mut [FileCard] {
        let mut lines = self.lines.iter_mut();
        let line = lines.find(|line| line.files.iter().any(|file| file.id == id));
        line.map_or(&mut [], |line| &mut line.files)
    }

    pub fn file_mut(&mut self, id: FileId) -> Option<&mut FileCard> {
        self.lines.iter_mut().flat_map(|line| &mut line.files).find(|file| file.id == id)
    }

    /// Junta anexos, até o limite. Falso quando algum ficou de fora.
    pub fn attach(&mut self, files: Vec<Attachment>) -> bool {
        let room = MOST_FILES.saturating_sub(self.files.len());
        let fits = files.len() <= room;
        self.files.extend(files.into_iter().take(room));
        fits
    }

    /// A mensagem desta pessoa com este número, se acabou de chegar.
    pub fn recent(&mut self, from: PeerId, number: u32) -> Option<&mut Line> {
        let is_it = |line: &&mut Line| {
            line.author == Author::Peer(from) && line.number == number && line.at.elapsed() < JOINS
        };
        self.lines.iter_mut().rev().find(is_it)
    }

    pub fn add(&mut self, line: Line) {
        self.lines.push(line);
        let extra = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..extra);
    }

    /// Põe o que é de antes acima do que já está aqui.
    pub fn precede(&mut self, lines: &[Line]) {
        self.lines.splice(0..0, lines.iter().cloned());
        let extra = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..extra);
    }

    /// Põe no lugar certo o que foi dito em outro dispositivo meu. O que já está aqui fica como está.
    pub fn join(&mut self, lines: &[Line]) {
        for line in lines {
            let at = line.moment();
            let is_it = |old: &Line| {
                old.moment() == at
                    && old.text == line.text
                    && matches!(old.author, Author::Me(_)) == matches!(line.author, Author::Me(_))
                    && old.files.len() == line.files.len()
            };
            if self.lines.iter().any(is_it) {
                continue;
            }
            let is_before = |old: &Line| old.waits_for.is_none() && old.moment() <= at;
            let place = self.lines.iter().rposition(is_before).map_or(0, |it| it + 1);
            self.lines.insert(place, line.clone());
        }
        let extra = self.lines.len().saturating_sub(MOST);
        self.lines.drain(..extra);
    }

    /// Apagada em outro dispositivo até esta hora, em segundos desde 1970.
    pub fn forget(&mut self, until: u64) {
        self.lines.retain(|line| line.waits_for.is_some() || line.moment() > until);
    }

    /// Chegou com o painel fechado.
    pub fn announce(&mut self, who: String, text: &str) {
        self.unread += 1;
        let text = marks::plain(text).replace('\n', " ");
        self.preview = Some((who, shorten(&text, PREVIEW), Instant::now()));
    }

    /// Quem mandou e o começo do texto, por alguns segundos.
    pub fn preview(&self) -> Option<(&str, &str)> {
        let (who, text, at) = self.preview.as_ref()?;
        (at.elapsed() < SHOWN).then_some((who, text))
    }

    /// Desde quando ela está à vista, e por quanto tempo fica.
    pub fn preview_time(&self) -> Option<(Instant, Duration)> {
        self.preview.as_ref().map(|(.., at)| (*at, SHOWN))
    }

    /// O painel abriu.
    pub fn read(&mut self) {
        (self.unread, self.preview) = (0, None);
    }

    /// Texto da mensagem, que passa a mostrar “Copiado”.
    pub fn copy(&mut self, index: usize) -> Option<String> {
        let line = self.lines.get(index)?;
        self.copied = Some((line.mark(), Instant::now()));
        Some(line.text.clone())
    }

    /// Deixa um comando escrito, pronto para mandar. O que a pessoa já escrevia fica, a não ser que também seja
    /// só um comando. Os que pedem mais alguma coisa deixam o cursor depois de um espaço.
    pub fn suggest(&mut self, command: &str) {
        let takes_more = ["!tocar", "!play", "!buscar", "!search", "!volume"].contains(&command);
        let command = if takes_more { format!("{command} ") } else { command.to_owned() };
        let old = self.draft.trim().to_owned();
        let is_command = old.starts_with('!') && !old.contains(char::is_whitespace);
        let new = if old.is_empty() || is_command { command } else { format!("{old} {command}") };
        self.write(&new);
    }

    /// Copiei o link ou o comando desta mensagem, que passa a mostrar “Copiado”.
    pub fn copied_link(&mut self, index: usize) {
        self.copied = self.lines.get(index).map(|line| (line.mark(), Instant::now()));
    }

    /// A prévia do link de uma mensagem. Sem `from`, minha.
    pub fn show_preview(&mut self, from: Option<PeerId>, number: u32, preview: &Preview) {
        let is_it = |line: &&mut Line| match (line.author, from) {
            (Author::Me(mine), None) => mine == number,
            (Author::Peer(id), Some(from)) => id == from && line.number == number,
            _ => false,
        };
        // Uma só por mensagem.
        let line = self.lines.iter_mut().rev().find(is_it).filter(|line| line.preview.is_none());
        if let Some(line) = line {
            line.preview = LinkCard::new(preview, &line.text);
        }
    }

    /// A mensagem deste arquivo passa a mostrar “Copiado”.
    pub fn copied_file(&mut self, id: FileId) {
        let is_it = |line: &&Line| line.files.iter().any(|file| file.id == id);
        if let Some(line) = self.lines.iter().find(is_it) {
            self.copied = Some((line.mark(), Instant::now()));
        }
    }

    /// Há quanto tempo esta foi copiada, enquanto ela o mostra.
    pub fn copied(&self, line: &Line) -> Option<Instant> {
        let (_, when) = self.copied.filter(|(mark, _)| *mark == line.mark())?;
        Some(when).filter(|when| when.elapsed() < SHOWN_COPIED)
    }

    /// Nomes de quem ainda não recebeu, quando já deveria.
    pub fn missing<'a>(&self, line: &'a Line, snapshot: &'a Snapshot) -> Vec<&'a str> {
        if let Some(name) = line.waits_for.as_ref().or(line.seems_late.as_ref()) {
            return vec![name];
        }
        let Author::Me(number) = line.author else { return Vec::new() };
        if line.at.elapsed() < PATIENCE {
            return Vec::new();
        }
        let late = snapshot.undelivered.iter().filter(|(late, _)| *late == number);
        late.filter_map(|(_, id)| snapshot.people.iter().find(|person| person.id == *id))
            .map(|person| person.name.as_str())
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use nekoyobu_network::MAX_TEXT_LETTERS;

    use super::*;

    /// Só o que a mesma pessoa diz logo em seguida, e para os mesmos.
    #[test]
    fn a_command_is_left_written_without_losing_the_rest() {
        let mut chat = Chat::default();
        let mut leave = |typed: Option<&str>, command: &str| {
            if let Some(typed) = typed {
                chat.write(typed);
            }
            chat.suggest(command);
            chat.draft.to_string()
        };
        assert_eq!(leave(None, "!join"), "!join");
        // Outro comando troca o que só foi sugerido, e os que pedem um nome deixam o espaço.
        assert_eq!(leave(None, "!tocar"), "!tocar ");
        assert_eq!(leave(None, "!fila"), "!fila");
        assert_eq!(leave(Some("alguém quer"), "!pular"), "alguém quer !pular");
    }

    #[test]
    fn what_is_said_at_once_stays_together() {
        let line = |author, since| Line {
            author,
            name: "Leo".into(),
            private: false,
            text: "oi".into(),
            time: None,
            since: Some(since),
            at: Instant::now(),
            files: Vec::new(),
            number: 0,
            preview: None,
            waits_for: None,
            letter: None,
            seems_late: None,
            calls_all: false,
        };
        let (me, leo) = (Author::Me(1), Author::Peer(PeerId(1)));
        let first = line(me, 1000);
        assert!(line(Author::Me(2), 1000 + TOGETHER).goes_with(&first));
        assert!(!line(me, 1001 + TOGETHER).goes_with(&first) && !line(leo, 1001).goes_with(&first));
        assert!(!line(Author::Peer(PeerId(2)), 1001).goes_with(&line(leo, 1000)));
        assert!(!Line { private: true, ..line(me, 1001) }.goes_with(&first));
        assert!(Line { since: None, ..line(me, 0) }.goes_with(&Line { since: None, ..first }));
    }

    #[test]
    fn private_text_never_goes_to_everyone_by_mistake() {
        let person = |id, name| nekoyobu_core::trial::person(PeerId(id), name);
        let mut room =
            Snapshot { people: vec![person(1, "Leo"), person(2, "Bia")], ..Snapshot::default() };
        let mut chat = Chat::default();
        chat.write("  segredo ");
        chat.choose(Recipient { id: Some(PeerId(1)), name: "Leo".into() });
        assert_eq!(chat.ready(&room).as_deref(), Some("segredo"));
        room.people.remove(0);
        assert_eq!((chat.ready(&room), chat.lost_recipient(&room)), (None, Some("Leo")));
        chat.choose(Recipient { id: None, name: "Todos".into() });
        assert!(chat.ready(&room).is_some());
        // Só com anexos também vai.
        chat.write("");
        assert!(chat.ready(&room).is_none());
        let file = Attachment { path: "a".into(), name: "a".into(), size: 1, picture: None };
        assert!(chat.attach(vec![file.clone()]));
        assert_eq!(chat.ready(&room).as_deref(), Some(""));
        // Dez de uma vez, e o resto fica de fora.
        assert!(chat.attach(vec![file.clone(); 9]) && !chat.attach(vec![file]));
        assert_eq!(chat.files.len(), MOST_FILES);
        // Sozinho na sala, também se escreve.
        room.people.clear();
        assert!(chat.ready(&room).is_some());
        chat.write(&"a".repeat(MAX_TEXT_LETTERS + 5));
        assert_eq!(chat.draft.len(), MAX_TEXT_LETTERS);
    }

    #[test]
    fn old_lines_make_room_for_new_ones() {
        let mut chat = Chat::default();
        for number in 0..=u32::try_from(MOST).unwrap() {
            let (name, text) = (String::new(), number.to_string());
            let author = Author::Me(number);
            chat.add(Line {
                author,
                name,
                private: false,
                text,
                time: None,
                since: None,
                at: Instant::now(),
                files: Vec::new(),
                number,
                preview: None,
                waits_for: None,
                letter: None,
                seems_late: None,
                calls_all: false,
            });
        }
        assert_eq!((chat.lines.len(), chat.lines[0].text.as_str()), (MOST, "1"));
        assert_eq!(chat.copy(0).as_deref(), Some("1"));
        chat.announce("Leo".into(), "oi\nturma");
        assert_eq!((chat.unread, chat.preview()), (1, Some(("Leo", "oi turma"))));
        chat.read();
        assert_eq!((chat.unread, chat.preview()), (0, None));
        assert!(chat.copied(&chat.lines[0]).is_some() && chat.copy(MOST).is_none());
        // Só a que se copiou, mesmo que outra tenha chegado no mesmo instante.
        let twin = Line { number: 77, ..chat.lines[0].clone() };
        chat.add(twin);
        assert!(chat.copied(chat.lines.last().unwrap()).is_none());
    }
}
