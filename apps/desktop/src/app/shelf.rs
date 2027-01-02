//! O que vai junto com as mensagens de um servidor: imagens, vídeos, arquivos e prévias de links.
//!
//! A conversa é mostrada com as mesmas peças da chamada. Aqui, cada arquivo do servidor vira um
//! deles: o que falta baixar aparece como oferecido, e o que está vindo, como andamento.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, LazyLock, Mutex, PoisonError};
use std::time::{Duration, Instant};

use iced::Task;
use nekoyobu_audio::Cue;
use nekoyobu_hub::{Address, Ask, Attached, Key, LinkPreview, Said, download, fetch, upload_bytes};
use nekoyobu_hub::{Phase, Smalls};
use nekoyobu_network::{FileId, PeerId, Preview, PublicKey, Snapshot, Transfer, TransferState};

use super::alerts::Topic;
use super::circle::to_other;
use super::hubs::Live;
use super::{App, HubMessage, Message, in_background};
use crate::chat::{Author, FileCard, Line};
use crate::friends::{Other, Talk};
use crate::pictures::{self, Picture, is_picture};
use crate::preview::{self, LinkCard};
use nekoyobu_core::mention;

/// Dono dos arquivos de um servidor. Nenhuma pessoa tem este número.
pub const HUB: PeerId = PeerId(1);
/// Uma imagem maior que isto, e sem a versão pequena, espera um clique, como qualquer arquivo.
const LARGEST: u64 = 32 * 1024 * 1024;
/// Quantas vezes uma imagem que não veio é pedida de novo, e a espera antes de cada uma.
const RETRIES: [u64; 5] = [1, 3, 10, 30, 60];
/// Versões pequenas guardadas na memória, já comprimidas.
const MOST_SMALLS: usize = 200;
/// Imagens vindo ao mesmo tempo.
const TOGETHER: usize = 3;
/// O que se guarda no disco para não baixar de novo, até fechar o programa.
const STOCK: u64 = 1024 * 1024 * 1024;
/// E abertas, na memória. As de longe se abrem de novo ao chegar à vista.
const MEMORY: usize = 64 * 1024 * 1024;
/// Espera para tentar de novo a imagem de uma prévia.
const AGAIN: Duration = Duration::from_secs(60);

#[derive(Debug)]
struct Load {
    path: PathBuf,
    /// Para mostrar aqui, e não onde a pessoa escolheu.
    passing: bool,
    held: bool,
    done: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    /// Se deu certo, quando acabar.
    over: Arc<Mutex<Option<bool>>>,
}

/// Uma versão pequena que chegou, ou não.
type Came = (FileId, Option<Vec<u8>>);

#[derive(Default)]
pub struct Shelf {
    /// Só os arquivos, no formato que a conversa da chamada entende.
    pub snapshot: Snapshot,
    files: HashMap<FileId, Attached>,
    numbers: HashMap<String, u32>,
    /// Os que eu mandei daqui, pelo resumo.
    mine: HashMap<String, PathBuf>,
    loads: HashMap<FileId, Load>,
    /// Imagens à vista que ainda vão começar a vir.
    queue: VecDeque<FileId>,
    /// Da que está fora da vista há mais tempo à última.
    seen: VecDeque<FileId>,
    stock: VecDeque<(FileId, PathBuf, u64)>,
    /// A versão pequena de cada imagem, pelo resumo dela, e as que estão vindo.
    smalls: HashMap<FileId, String>,
    coming: HashSet<FileId>,
    asking: HashSet<FileId>,
    came: Arc<Mutex<Vec<Came>>>,
    light: VecDeque<(FileId, Arc<[u8]>)>,
    /// Das que eu mandei daqui: a pequena de cada uma.
    pub made: Arc<Mutex<HashMap<String, String>>>,
    /// As que não vieram: quantas vezes, e quando pedir de novo.
    failed: HashMap<FileId, usize>,
    again: Vec<(Instant, FileId)>,
    /// A que vai ser copiada assim que chegar inteira.
    pub copying: Option<FileId>,
    /// De que estado são as linhas de agora.
    drawn: Option<(u64, Option<i64>, bool)>,
    cards: HashMap<i64, LinkCard>,
    asked: HashMap<i64, Instant>,
    arrived: Arc<Mutex<Vec<(i64, LinkCard)>>>,
}

fn partial(path: &Path) -> PathBuf {
    let mut partial = path.as_os_str().to_owned();
    partial.push(".parte");
    partial.into()
}

impl Shelf {
    pub fn is_busy(&self) -> bool {
        !self.queue.is_empty()
            || !self.coming.is_empty()
            || !self.asking.is_empty()
            || !self.again.is_empty()
            || self.loads.values().any(|load| !load.held)
    }

    fn transfer(&mut self, id: FileId) -> Option<&mut Transfer> {
        self.snapshot.transfers.iter_mut().find(|it| it.id == id)
    }

    fn card_with(&mut self, file: &Attached, small: String, from: &str) -> FileCard {
        if !small.is_empty() && is_picture(&file.name) {
            let id = self.number(file);
            self.smalls.insert(id, small);
        }
        self.card(file, from)
    }

    fn number(&mut self, file: &Attached) -> FileId {
        let next = u32::try_from(self.numbers.len()).unwrap_or(u32::MAX);
        let number = *self.numbers.entry(file.sha256.clone()).or_insert(next);
        FileId { owner: Some(HUB), number }
    }

    /// Traz a imagem inteira, para ampliar ou copiar.
    pub fn want_whole(&mut self, id: FileId) {
        if !self.loads.contains_key(&id) && !self.queue.contains(&id) {
            self.queue.push_front(id);
        }
    }

    #[cfg(test)]
    pub fn has_failed(&self, id: FileId) -> bool {
        self.failed.contains_key(&id)
    }

    /// Pede de novo depois de um tempo. Falso se já foram vezes demais.
    fn try_again(&mut self, id: FileId) -> bool {
        let times = self.failed.entry(id).or_default();
        let Some(wait) = RETRIES.get(*times) else { return false };
        *times += 1;
        self.again.push((Instant::now() + Duration::from_secs(*wait), id));
        true
    }

    fn card(&mut self, file: &Attached, from: &str) -> FileCard {
        let id = self.number(file);
        if self.files.insert(id, file.clone()).is_none() {
            let state = TransferState::Offered;
            let transfer = Transfer { id, peer: HUB, done: 0, state, partial: None, path: None };
            self.snapshot.transfers.push(transfer);
        }
        let has_small = self.smalls.contains_key(&id);
        let is_shown = is_picture(&file.name) && (has_small || file.size <= LARGEST);
        FileCard {
            id,
            name: file.name.clone(),
            size: file.size,
            from: from.to_owned(),
            picture: is_shown.then_some(Picture::Waiting),
            mine: self.mine.get(&file.sha256).cloned(),
            passing: self.loads.get(&id).is_some_and(|load| load.passing)
                || self.stock.iter().any(|(kept, ..)| *kept == id),
        }
    }

    /// Solta do disco as mais antigas, menos a que está tocando.
    fn fit_disk(&mut self, playing: Option<FileId>) {
        let mut used: u64 = self.stock.iter().map(|(_, _, size)| size).sum();
        while used > STOCK && self.stock.len() > 1 {
            let at = self.stock.iter().position(|(id, ..)| Some(*id) != playing);
            let Some((id, path, size)) = at.and_then(|at| self.stock.remove(at)) else { return };
            used -= size;
            let _ = std::fs::remove_file(path);
            if let Some(transfer) = self.transfer(id) {
                (transfer.state, transfer.path, transfer.done) = (TransferState::Offered, None, 0);
            }
        }
    }
}

impl Live {
    /// As mensagens à vista: as do canal, ou as que a busca achou.
    pub fn visible(&self) -> &[Said] {
        if let Some((_, found)) = &self.state.found {
            return found;
        }
        let pages = self.channel.and_then(|id| self.state.pages.get(&id));
        pages.map_or(&[], |pages| &pages.all)
    }

    /// Põe as mensagens à vista na conversa, se algo mudou.
    pub fn arrange(&mut self, me: Option<PublicKey>) {
        /// Cada mensagem tem a sua hora, para se saber qual foi copiada.
        static START: LazyLock<Instant> = LazyLock::new(Instant::now);
        let now = (self.state.version, self.channel, self.state.found.is_some());
        if self.shelf.drawn.replace(now) == Some(now) {
            return;
        }
        let old = std::mem::take(&mut self.talk.chat.lines).into_iter();
        let mut pictures: HashMap<_, _> =
            old.flat_map(|line| line.files).map(|file| (file.id, file.picture)).collect();
        let all = self.visible().to_vec();
        let (members, grades) = (&self.state.members, &self.state.grades);
        let shelf = &mut self.shelf;
        let lines = all.iter().map(|said| {
            let smalls = said.post.small.iter().flat_map(|it| it.all.iter().cloned());
            let smalls = smalls.chain(std::iter::repeat(String::new()));
            let both = said.post.files.iter().zip(smalls);
            let mut files: Vec<_> =
                both.map(|(file, small)| shelf.card_with(file, small, &said.name)).collect();
            for file in &mut files {
                if let Some(picture) = pictures.get(&file.id) {
                    file.picture.clone_from(picture);
                }
            }
            let number = u32::try_from(said.id).unwrap_or(u32::MAX);
            Line {
                author: if Some(said.author) == me {
                    Author::Me(number)
                } else {
                    Author::Peer(HUB)
                },
                name: said.name.clone(),
                private: false,
                text: said.text().to_owned(),
                time: None,
                since: None,
                at: *START + Duration::from_micros(u64::from(number)),
                files,
                number,
                preview: shelf
                    .cards
                    .get(&said.id)
                    .filter(|card| said.text().contains(&card.link))
                    .cloned(),
                waits_for: None,
                letter: None,
                seems_late: None,
                calls_all: mention::leads(members, grades, said.author),
            }
        });
        self.talk.chat.lines = lines.collect();
        pictures.clear();
        let chat = &self.talk.chat;
        self.shelf.seen.retain(|id| chat.file(*id).is_some());
        self.shelf.queue.retain(|id| chat.file(*id).is_some());
    }

    /// Esta imagem ficou à vista: traz, ou abre de novo.
    pub fn see(&mut self, id: FileId) {
        let Self { talk, shelf, .. } = self;
        shelf.seen.retain(|seen| *seen != id);
        shelf.seen.push_back(id);
        let Some(card) = talk.chat.file(id) else { return };
        if !matches!(card.picture, Some(Picture::Waiting)) {
            return;
        }
        let here = card.here(&shelf.snapshot).filter(|path| path.exists());
        if let Some(path) = here.map(Path::to_owned) {
            if talk.arrived.iter().all(|(arrived, _)| *arrived != id) {
                talk.arrived.push((id, path));
            }
        } else if let Some((_, data)) = shelf.light.iter().find(|(kept, _)| *kept == id) {
            // Já esteve aqui: é só abrir.
            talk.chat.draw(id, pictures::open_light(data).as_ref());
        } else if shelf.smalls.contains_key(&id) {
            if !shelf.asking.contains(&id) {
                shelf.coming.insert(id);
            }
        } else if !shelf.loads.contains_key(&id) && !shelf.queue.contains(&id) {
            shelf.queue.push_back(id);
        }
    }

    /// Fecha as imagens que estão longe da vista, se já pesam demais.
    fn fit_memory(&mut self, keep: FileId) {
        let Self { talk, shelf, .. } = self;
        let mut used = HashMap::new();
        for file in talk.chat.lines.iter().flat_map(|line| &line.files) {
            used.insert(file.id, file.picture.as_ref().map_or(0, Picture::weight));
        }
        let mut total: usize = used.values().sum();
        let order: Vec<_> = shelf.seen.iter().copied().filter(|id| *id != keep).collect();
        for id in order {
            if total <= MEMORY {
                return;
            }
            total -= used.get(&id).copied().unwrap_or(0);
            shelf.seen.retain(|seen| *seen != id);
            talk.chat.draw(id, Some(&Picture::Waiting));
        }
    }
}

impl App {
    pub(super) fn hub_index(&self, key: PublicKey) -> Option<usize> {
        self.hubs.lives.iter().position(|live| live.state.key == Some(key))
    }

    pub(super) fn hub_place(&self, key: PublicKey) -> Option<(usize, Address, Key)> {
        let index = self.hub_index(key)?;
        let address = self.place_of(index)?;
        Some((index, address, self.my_key()?))
    }

    /// Começa a trazer um arquivo, ou continua de onde parou.
    pub(super) fn load_from_hub(
        &mut self,
        key: PublicKey,
        id: FileId,
        path: PathBuf,
        passing: bool,
    ) {
        let Some((index, address, me)) = self.hub_place(key) else { return };
        let shelf = &mut self.hubs.lives[index].shelf;
        let Some(file) = shelf.files.get(&id).cloned() else { return };
        let load = Load {
            path: path.clone(),
            passing,
            held: false,
            done: Arc::default(),
            stop: Arc::default(),
            over: Arc::default(),
        };
        let (done, stop, over) = (load.done.clone(), load.stop.clone(), load.over.clone());
        shelf.queue.retain(|queued| *queued != id);
        if let Some(old) = shelf.loads.insert(id, load) {
            old.stop.store(true, Ordering::Relaxed);
        }
        if let Some(transfer) = shelf.transfer(id) {
            (transfer.state, transfer.path) = (TransferState::Running, None);
            transfer.partial = Some(partial(&path));
        }
        std::thread::spawn(move || {
            #[allow(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss
            )]
            let step = |part: f32| {
                done.store((f64::from(part) * file.size as f64) as u64, Ordering::Relaxed);
                !stop.load(Ordering::Relaxed)
            };
            let is_done = download((&address, &me, key), &file, &path, step).is_ok();
            *over.lock().unwrap_or_else(PoisonError::into_inner) = Some(is_done);
        });
    }

    /// Desiste de um arquivo que estava vindo.
    pub(super) fn drop_load(&mut self, key: PublicKey, id: FileId) {
        let Some(index) = self.hub_index(key) else { return };
        let shelf = &mut self.hubs.lives[index].shelf;
        let Some(load) = shelf.loads.get_mut(&id) else { return };
        load.held = false;
        load.stop.store(true, Ordering::Relaxed);
    }

    pub(super) fn hold_load(&mut self, key: PublicKey, id: FileId, on: bool) {
        let Some(index) = self.hub_index(key) else { return };
        let Some(load) = self.hubs.lives[index].shelf.loads.get_mut(&id) else { return };
        if on {
            load.held = true;
            load.stop.store(true, Ordering::Relaxed);
        } else if load.held {
            let (path, passing) = (load.path.clone(), load.passing);
            self.load_from_hub(key, id, path, passing);
        }
    }

    /// Uma imagem abriu. `fit_memory` olha para a conversa, que agora está em `talk`.
    pub(super) fn drawn_in_hub(&mut self, key: PublicKey, id: FileId) {
        if let Some(index) = self.hub_index(key) {
            std::mem::swap(&mut self.talk, &mut self.hubs.lives[index].talk);
            self.hubs.lives[index].fit_memory(id);
            std::mem::swap(&mut self.talk, &mut self.hubs.lives[index].talk);
        }
    }

    /// Lembra onde está o que mandei, para não baixar de volta.
    pub(super) fn keep_mine(&mut self, index: usize, sent: &[Attached], paths: Vec<PathBuf>) {
        if let Some(live) = self.hubs.lives.get_mut(index) {
            let all = sent.iter().map(|file| file.sha256.clone()).zip(paths);
            live.shelf.mine.extend(all);
        }
    }

    pub(super) fn follow_shelves(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        for index in 0..self.hubs.lives.len() {
            let Some(key) = self.hubs.lives[index].state.key else { continue };
            self.follow_loads(index);
            self.follow_smalls(index, key);
            tasks.extend(self.copy_whole(index, key));
            let shelf = &mut self.hubs.lives[index].shelf;
            let running = shelf.loads.values().filter(|load| load.passing && !load.held).count();
            for _ in running..TOGETHER {
                let live = &mut self.hubs.lives[index];
                let Some(id) = live.shelf.queue.pop_front() else { break };
                let name = live.talk.chat.file(id).map(|card| card.name.clone());
                let place = name.and_then(|name| live.talk.album.place(id, &name));
                if let Some(place) = place {
                    self.load_from_hub(key, id, place, true);
                    self.hubs.lives[index].talk.chat.set_passing(id, true);
                }
            }
            self.follow_previews(index, key);
            if self.hubs.lives[index].talk.is_busy() {
                let other = Other::Hub(key);
                let task = self.with_other(other, |app| {
                    Task::batch([app.follow_files(), app.open_pictures()])
                });
                tasks.push(task.map(move |message| to_other(other, message)));
            }
        }
        Task::batch(tasks)
    }

    fn follow_loads(&mut self, index: usize) {
        let Live { shelf, talk, state, .. } = &mut self.hubs.lives[index];
        let (mut is_kept, mut is_lost, mut pictures) = (false, false, Vec::new());
        for transfer in &mut shelf.snapshot.transfers {
            let Some(load) = shelf.loads.get(&transfer.id) else { continue };
            let id = transfer.id;
            transfer.done = load.done.load(Ordering::Relaxed).max(transfer.done);
            let over = load.over.lock().unwrap_or_else(PoisonError::into_inner).take();
            match over {
                None => continue,
                Some(true) => {
                    let path = load.path.clone();
                    (transfer.state, transfer.partial) = (TransferState::Kept, None);
                    transfer.path = Some(path.clone());
                    if talk.chat.file(id).is_some_and(|card| card.picture.is_some()) {
                        talk.arrived.push((id, path.clone()));
                    }
                    if load.passing {
                        let size = shelf.files.get(&id).map_or(0, |file| file.size);
                        shelf.stock.push_back((id, path, size));
                    } else {
                        is_kept = true;
                    }
                }
                Some(false) if load.held => {
                    transfer.state = TransferState::Paused { by_me: true };
                    continue;
                }
                Some(false) => {
                    let is_stopped = load.stop.load(Ordering::Relaxed);
                    if is_stopped {
                        let _ = std::fs::remove_file(partial(&load.path));
                    }
                    (transfer.state, transfer.done) = (TransferState::Offered, 0);
                    transfer.partial = None;
                    talk.chat.set_passing(id, false);
                    let has_picture = talk.chat.file(id).is_some_and(|it| it.picture.is_some());
                    if load.passing && has_picture && !is_stopped {
                        pictures.push(id);
                    } else {
                        is_lost |= !is_stopped;
                    }
                    if talk.chat.wanted == Some(id) {
                        talk.chat.wanted = None;
                    }
                }
            }
            shelf.loads.remove(&id);
        }
        for id in pictures {
            // Uma imagem que não vem de jeito nenhum vira um arquivo comum, para a pessoa tentar.
            if !shelf.try_again(id) {
                talk.chat.draw(id, None);
                is_lost = true;
            }
        }
        // Sem o servidor, espera ele voltar.
        if state.phase == Phase::Open {
            let now = Instant::now();
            for (_, id) in shelf.again.extract_if(.., |(at, _)| *at <= now) {
                shelf.queue.push_back(id);
            }
        }
        shelf.fit_disk(talk.showing.as_ref().map(|showing| showing.id));
        if is_kept {
            self.play(Cue::FileComplete);
        }
        if is_lost {
            self.news = Topic::Trouble.tell(self.t().hub.get_failed);
        }
    }

    /// As versões pequenas das imagens à vista: pede as que faltam e mostra as que chegaram.
    fn follow_smalls(&mut self, index: usize, key: PublicKey) {
        let place = self.hub_place(key);
        let Live { shelf, talk, .. } = &mut self.hubs.lives[index];
        let came = std::mem::take(&mut *shelf.came.lock().unwrap_or_else(PoisonError::into_inner));
        for (id, data) in came {
            shelf.asking.remove(&id);
            let picture = data.as_deref().and_then(pictures::open_light);
            let Some((picture, data)) = picture.zip(data) else {
                // Sem ela, vem a inteira.
                shelf.smalls.remove(&id);
                shelf.queue.push_back(id);
                continue;
            };
            shelf.light.push_back((id, data.into()));
            if shelf.light.len() > MOST_SMALLS {
                shelf.light.pop_front();
            }
            // A inteira pode ter chegado antes.
            if matches!(talk.chat.file(id).map(|it| &it.picture), Some(Some(Picture::Waiting))) {
                talk.chat.draw(id, Some(&picture));
            }
        }
        let Some((_, address, me)) = place else { return };
        let me = Arc::new(me);
        let wanted: Vec<_> = shelf.coming.drain().collect();
        for id in wanted {
            let Some(hash) = shelf.smalls.get(&id).cloned() else { continue };
            let (came, address, me) = (shelf.came.clone(), address.clone(), me.clone());
            shelf.asking.insert(id);
            std::thread::spawn(move || {
                let data = fetch((&address, &me, key), &hash, Smalls::MOST).ok();
                came.lock().unwrap_or_else(PoisonError::into_inner).push((id, data));
            });
        }
    }

    /// A que a pessoa mandou copiar acabou de chegar inteira.
    fn copy_whole(&mut self, index: usize, key: PublicKey) -> Option<Task<Message>> {
        let Live { shelf, talk, .. } = &mut self.hubs.lives[index];
        let id = shelf.copying?;
        let is_here = talk.chat.file(id).is_some_and(|it| it.here(&shelf.snapshot).is_some());
        let copy = crate::chat::ChatMessage::CopyFile(id);
        is_here.then(|| {
            shelf.copying = None;
            Task::done(Message::Hub(HubMessage::Chat(key, copy)))
        })
    }

    /// Monta as prévias que vieram com as mensagens. A imagem de cada uma também vem do servidor.
    fn follow_previews(&mut self, index: usize, key: PublicKey) {
        let Some((_, address, me)) = self.hub_place(key) else { return };
        let Live { shelf, talk, state, channel, .. } = &mut self.hubs.lives[index];
        let list =
            std::mem::take(&mut *shelf.arrived.lock().unwrap_or_else(PoisonError::into_inner));
        for (id, card) in list {
            let number = u32::try_from(id).unwrap_or(u32::MAX);
            let mut lines = talk.chat.lines.iter_mut();
            // A mensagem pode ter mudado enquanto a imagem vinha.
            let is_it = |it: &&mut Line| it.number == number && it.text.contains(&card.link);
            if let Some(line) = lines.find(is_it) {
                line.preview = Some(card.clone());
            }
            shelf.cards.insert(id, card);
        }
        let pages = channel.and_then(|id| state.pages.get(&id)).map_or(&[][..], |it| &it.all);
        let found = state.found.as_ref().map_or(&[][..], |(_, found)| found);
        let mut missing = Vec::new();
        for said in pages.iter().chain(found) {
            let Some(preview) = &said.preview else { continue };
            let is_waiting = shelf.asked.get(&said.id).is_some_and(|at| at.elapsed() < AGAIN);
            match shelf.cards.get(&said.id) {
                Some(card) if card.link == preview.link => continue,
                // De outro link, que saiu dela.
                Some(_) => drop(shelf.cards.remove(&said.id)),
                None if is_waiting => continue,
                None => {}
            }
            shelf.asked.insert(said.id, Instant::now());
            missing.push((said.id, preview.clone(), said.text().to_owned()));
        }
        if missing.is_empty() {
            return;
        }
        let arrived = shelf.arrived.clone();
        std::thread::spawn(move || {
            for (id, LinkPreview { link, title, picture, .. }, text) in missing {
                let place = (&address, &me, key);
                let picture =
                    picture.and_then(|it| fetch(place, &it, LinkPreview::MOST_PICTURE).ok());
                let preview = Preview { link, title, picture: picture.map(Arc::from) };
                if let Some(card) = LinkCard::new(&preview, &text) {
                    arrived.lock().unwrap_or_else(PoisonError::into_inner).push((id, card));
                }
            }
        });
    }

    /// Abre a página do primeiro link do que acabei de escrever, e manda a prévia depois.
    pub(super) fn look_for_hub(&self, key: PublicKey, of: String, text: &str) -> Task<Message> {
        // Onde é o servidor que as faz, o meu programa não abre a página.
        let is_theirs = |it: &super::hubs::Live| {
            it.state.key == Some(key)
                && it.state.rules.as_ref().is_some_and(|it| it.previews == Some(true))
        };
        let wants = self.settings.interface.link_previews && !self.hubs.lives.iter().any(is_theirs);
        let place = self.hub_place(key);
        let link = preview::first(text).filter(|_| wants);
        let (Some((_, address, me)), Some(link)) = (place, link) else { return Task::none() };
        in_background(move || {
            let Preview { link, title, picture } = preview::look(link)?;
            let picture =
                picture.and_then(|picture| upload_bytes((&address, &me, key), &picture).ok());
            let title = title.chars().take(LinkPreview::MOST_TITLE).collect();
            let preview = LinkPreview::write(&me, (key, &of), link, title, picture);
            Some(Box::new(Ask::Preview { of, preview }))
        })
        .and_then(move |ask| match ask {
            Some(ask) => Task::done(Message::Hub(HubMessage::Looked(key, ask))),
            None => Task::none(),
        })
    }

    /// Ampliada, a imagem é aberta de novo no tamanho dela.
    pub(super) fn open_whole(&mut self, key: PublicKey, id: FileId) -> Task<Message> {
        // Até aqui só veio a versão pequena: agora vem a de verdade, que se abre ao chegar.
        if let Some(index) = self.hub_index(key)
            && let Some(card) = self.talk.chat.file(id)
            && card.picture.is_some()
            && card.here(&self.hubs.lives[index].shelf.snapshot).is_none()
        {
            self.hubs.lives[index].shelf.want_whole(id);
            return Task::none();
        }
        let shelf = self.hub_index(key).map(|index| &self.hubs.lives[index].shelf);
        let card = self.talk.chat.file(id);
        let is_reduced = card.is_some_and(|card| match card.picture.as_ref() {
            Some(Picture::Ready(_, (width, height))) => *width.max(height) == pictures::LIGHT,
            _ => false,
        });
        let path = card.zip(shelf).and_then(|(card, shelf)| card.here(&shelf.snapshot));
        let Some(path) = path.filter(|_| is_reduced).map(Path::to_owned) else {
            return Task::none();
        };
        in_background(move || pictures::load(&path)).and_then(move |picture| match picture {
            Some(picture) => {
                Task::done(Message::Chat(crate::chat::ChatMessage::Drawn(id, Some(picture))))
            }
            None => Task::none(),
        })
    }

    pub(super) fn hub_talk(&self, key: PublicKey) -> Option<&Talk> {
        self.hub_index(key).map(|index| &self.hubs.lives[index].talk)
    }
}
