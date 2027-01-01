//! Cuidar da conta neste celular: criar, salvar em arquivo, o código de recuperação, os outros dispositivos e o
//! PIN. As regras são as do computador.

use std::path::Path;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use nekoyobu_core::devices;
use nekoyobu_core::farewell;
use nekoyobu_core::journal::seconds;
use nekoyobu_core::luggage::{Luggage, mark};
use nekoyobu_core::same_list::farewell_page;
use nekoyobu_network::{Pair, PublicKey, Roster, Vault, clean_name, new_code};
use nekoyobu_storage::{Links, Settings, Store, pin, profiles};
use serde::Serialize;

use crate::account::{Account, Bringing};
use crate::circle::Circle;
use crate::hubs::Hubs;
use crate::{App, Trouble};

/// Quanto o código que vincula fica à vista.
const SHOWN: Duration = Duration::from_secs(10 * 60);
/// De quanto em quanto se olha se o perfil mudou, e se tenta de novo sem internet.
const LOOK: Duration = Duration::from_secs(60 * 60);
const AGAIN: Duration = Duration::from_secs(5 * 60);
const SOON: Duration = Duration::from_secs(60);
/// Sem mudar nada, a cópia é renovada: sem isto por um ano, o servidor a apaga.
const RENEW: u64 = 30 * 24 * 60 * 60;
/// Quanto se espera pelos servidores de grupo para sair deles.
const PARTS: Duration = Duration::from_secs(60);
/// Fora da tela por mais do que isto, o PIN é pedido de novo.
const TRUST: Duration = Duration::from_secs(60);

/// Um código na tela.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Paper {
    pub kind: PaperKind,
    pub code: String,
    /// O que vai nos quadradinhos, para outro celular ler.
    pub squares: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum PaperKind {
    /// O de recuperação, ainda sem valer.
    Recovery,
    /// Abre o arquivo que acabei de salvar.
    File,
    /// Vincula outro dispositivo.
    Link,
}

struct Held {
    paper: Paper,
    /// A chave da lista, fechada pelo código de recuperação.
    locked: String,
    since: Instant,
}

impl Held {
    fn new(kind: PaperKind, code: String, locked: String) -> Self {
        let is_link = kind == PaperKind::Link;
        let squares = is_link.then(|| format!("{}:perfil:{code}", brand::NOW.name));
        Self { paper: Paper { kind, code, squares }, locked, since: Instant::now() }
    }
}

/// O perfil a caminho do ponto de encontro, à espera de outro dispositivo.
struct Lending {
    done: Receiver<bool>,
    links: Links,
    code: String,
}

#[derive(Default)]
pub struct Care {
    held: Option<Held>,
    lending: Option<Lending>,
    /// Apagando de lá o que ninguém mais vai ler, e qual é.
    returning: Option<(Receiver<bool>, String)>,
    return_at: Option<Instant>,
    /// Renovando a cópia da internet, com este resumo.
    copying: Option<(Receiver<bool>, String)>,
    copy_at: Option<Instant>,
    /// Quando saí da tela.
    left: Option<Instant>,
    /// Voltei depois de um tempo, e falta o PIN.
    is_veiled: bool,
    /// Perguntando a hora a um ponto de encontro: o prazo da exclusão passou? E quando perguntar de novo.
    timing: Option<Receiver<bool>>,
    time_at: Option<Instant>,
    /// Excluindo a conta, desde quando, e a faxina nos pontos de encontro.
    parting: Option<Instant>,
    sweeping: Option<Receiver<bool>>,
}

impl Care {
    pub fn paper(&self) -> Option<Paper> {
        self.held.as_ref().map(|it| it.paper.clone())
    }

    pub const fn is_lending(&self) -> bool {
        self.lending.is_some()
    }
}

/// O que houve em segundo plano. `None` enquanto não acaba.
fn end(receiver: &Receiver<bool>) -> Option<bool> {
    match receiver.try_recv() {
        Err(TryRecvError::Empty) => None,
        Err(TryRecvError::Disconnected) => Some(false),
        Ok(done) => Some(done),
    }
}

fn in_background(work: impl FnOnce() -> bool + Send + 'static) -> Receiver<bool> {
    let (sender, receiver) = channel();
    std::thread::spawn(move || sender.send(work()));
    receiver
}

const fn why(trouble: pin::Trouble) -> Trouble {
    match trouble {
        pin::Trouble::Wrong => Trouble::WrongPin,
        pin::Trouble::Wait(_) => Trouble::PinWait,
        pin::Trouble::Size => Trouble::PinSize,
        pin::Trouble::Broken => Trouble::NotSaved,
    }
}

type Answer = Result<(), Trouble>;

impl App {
    /// A conta está aqui, e só o PIN a mostra.
    pub(crate) fn is_locked(&self) -> bool {
        self.care.is_veiled || self.is_shut()
    }

    fn is_shut(&self) -> bool {
        self.account.is_none() && self.folder.as_deref().is_some_and(pin::is_shut)
    }

    /// Quanto falta para poder tentar o PIN de novo, em segundos.
    pub(crate) fn pin_wait(&self) -> Option<u64> {
        let is_asked = self.is_locked() || self.trouble == Some(Trouble::PinWait);
        let folder = self.folder.as_deref().filter(|_| is_asked)?;
        pin::wait(folder).map(|left| left.as_secs().max(1))
    }

    /// Onde pôr uma conta, sem nenhuma por baixo.
    pub(crate) fn empty(&self) -> Option<&Path> {
        let is_empty = self.account.is_none() && self.bringing.is_none() && !self.is_shut();
        self.folder.as_deref().filter(|_| is_empty)
    }

    /// Uma conta nova, que nasce neste celular.
    pub(crate) fn create(&mut self, name: &str, device: &str) -> Answer {
        let folder = self.empty().ok_or(Trouble::NotSaved)?.to_owned();
        let place = folder.parent().ok_or(Trouble::NotSaved)?.to_owned();
        if profiles::wait(&place).is_some() {
            return Err(Trouble::OneADay);
        }
        let store = Store::at(&folder);
        let made = || {
            let name = Some(clean_name(name)).filter(|it| !it.is_empty())?;
            let seed = Pair::random()?.seed();
            let links = devices::first(seed, &device_name(device))?;
            let mut settings = Settings::default();
            settings.interface.nickname = name;
            store.adopt(&devices::hex(seed)).ok()?;
            store.save_links(Some(&links)).ok()?;
            store.save(&settings).ok()?;
            Account::open(&folder)
        };
        self.account = Some(made().ok_or(Trouble::NotSaved)?);
        profiles::born(&place);
        self.settle(&folder);
        // Sem ele, perder o celular é perder a conta.
        self.show_code()
    }

    /// Traz a conta de um arquivo salvo.
    pub(crate) fn unpack(&mut self, path: &str, code: &str) -> Answer {
        let folder = self.empty().ok_or(Trouble::NotSaved)?.to_owned();
        let file = std::fs::read(path).map_err(|_| Trouble::BadFile)?;
        let luggage = Luggage::open(&file, code).ok_or(Trouble::BadFile)?;
        self.account = Some(Bringing::adopt(luggage, &folder)?);
        self.settle(&folder);
        Ok(())
    }

    /// Salva a conta neste arquivo, e mostra o código que o abre.
    pub(crate) fn export(&mut self, path: &str) -> Answer {
        let account = self.account.as_ref().ok_or(Trouble::NotSaved)?;
        let luggage = account.luggage(account.links(), true);
        let (file, code) = luggage.and_then(|it| it.seal()).ok_or(Trouble::NotSaved)?;
        std::fs::write(path, file).map_err(|_| Trouble::NotSaved)?;
        self.care.held = Some(Held::new(PaperKind::File, code, String::new()));
        Ok(())
    }

    pub(crate) fn show_code(&mut self) -> Answer {
        let links = self.account.as_ref().and_then(Account::links);
        let made = links.and_then(|it| devices::lock(&it.keeper?));
        let (locked, code) = made.ok_or(Trouble::NotSaved)?;
        self.care.held = Some(Held::new(PaperKind::Recovery, code, locked));
        Ok(())
    }

    /// A pessoa digitou o código que salvou: daqui em diante, a conta depende dele.
    pub(crate) fn protect(&mut self, typed: &str) -> Answer {
        let is_recovery = |it: &&Held| it.paper.kind == PaperKind::Recovery;
        let held = self.care.held.as_ref().filter(is_recovery).ok_or(Trouble::NotSaved)?;
        let sealed = Links { locked: Some(held.locked.clone()), ..Links::default() };
        devices::unlock(&sealed, typed).ok_or(Trouble::WrongRecovery)?;
        let account = self.account.as_mut().ok_or(Trouble::NotSaved)?;
        let links = account.links().ok_or(Trouble::NotSaved)?;
        let links = devices::protect(links, held.locked.clone(), &held.paper.code);
        account.set_links(&links)?;
        let it = &mut account.settings.interface;
        (it.vault_at, it.vault_mark) = Default::default();
        account.save();
        (self.care.held, self.care.copy_at) = (None, None);
        Ok(())
    }

    /// O código sai da tela. O perfil que esperava por outro dispositivo é apagado de lá.
    pub(crate) fn fold(&mut self) {
        self.care.held = None;
        self.care.lending = None;
        self.care.return_at = None;
    }

    /// Mudar a lista refaz as ligações, e derrubaria uma chamada.
    fn change_devices(&self) -> Result<(&Account, Links), Trouble> {
        let account = self.account.as_ref().filter(|it| it.me.can_manage && self.call.is_none());
        let account = account.ok_or(Trouble::NotSaved)?;
        Ok((account, account.links().ok_or(Trouble::NotSaved)?))
    }

    /// Deixa o perfil à espera de outro dispositivo, que passa a ser da conta.
    pub(crate) fn lend(&mut self, name: &str, recovery: &str) -> Answer {
        if self.care.lending.is_some() || self.care.held.is_some() {
            return Ok(());
        }
        let (account, links) = self.change_devices()?;
        if links.computers.len() >= Roster::MOST {
            return Err(Trouble::TooManyDevices);
        }
        devices::unlock(&links, recovery).ok_or(Trouble::WrongRecovery)?;
        let made = || {
            let (mine, theirs) = devices::with(&links, account.seed, &device_name(name), recovery)?;
            let code = new_code()?;
            let vault = Vault::of(&code)?;
            let sealed = vault.pack(account.luggage(Some(theirs), false)?.light()?, seconds())?;
            Some((mine, code, vault, sealed))
        };
        let (links, code, vault, sealed) = made().ok_or(Trouble::NotSaved)?;
        let servers = self.network().meeting;
        if let Some(account) = &mut self.account {
            // Salvo antes de ir: se o app fechar agora, ao abrir ele o apaga de lá.
            account.settings.interface.lent = vault.saved();
            account.save();
        }
        let done = in_background(move || vault.keep(&servers, &sealed));
        self.care.lending = Some(Lending { done, links, code });
        Ok(())
    }

    pub(crate) fn unlink(&mut self, key: &str, recovery: &str) -> Answer {
        let (account, links) = self.change_devices()?;
        devices::unlock(&links, recovery).ok_or(Trouble::WrongRecovery)?;
        let key = key.parse::<PublicKey>().map_err(|_| Trouble::NotSaved)?;
        let links = devices::without(&links, account.seed, key, recovery);
        self.adopt_links(&links.ok_or(Trouble::NotSaved)?)
    }

    /// A lista nova só vale para quem se liga depois dela: todas as ligações recomeçam.
    fn adopt_links(&mut self, links: &Links) -> Answer {
        self.account.as_mut().ok_or(Trouble::NotSaved)?.set_links(links)?;
        self.renew();
        Ok(())
    }

    pub(crate) fn renew(&mut self) {
        let Some(folder) = self.folder.clone() else { return };
        self.close_account();
        self.account = Account::open(&folder);
        self.hubs.set_away(self.is_away, self.is_deaf);
        self.settle(&folder);
    }

    pub(crate) fn close_account(&mut self) {
        self.hubs = Hubs::default();
        self.circle.close();
        self.circle = Circle::default();
        self.account = None;
    }

    /// Digitaram o PIN.
    pub(crate) fn unseal(&mut self, typed: &str) -> Answer {
        let folder = self.folder.clone().ok_or(Trouble::NotSaved)?;
        pin::unlock(&folder, typed).map_err(why)?;
        self.care.is_veiled = false;
        if self.account.is_none() {
            self.renew();
        }
        Ok(())
    }

    /// Põe um PIN, ou troca o que há. Vazio, tira.
    pub(crate) fn set_pin(&mut self, old: &str, new: &str) -> Answer {
        let folder = self.folder.clone().ok_or(Trouble::NotSaved)?;
        let account = self.account.as_mut().ok_or(Trouble::NotSaved)?;
        let done =
            if new.is_empty() { pin::remove(&folder, old) } else { pin::set(&folder, old, new) };
        account.me.has_pin = pin::is_set(&folder);
        done.map_err(why)
    }

    pub(crate) fn leave_screen(&mut self, on: bool) {
        if on {
            self.care.left.get_or_insert_with(Instant::now);
        } else {
            self.follow_veil();
            self.care.left = None;
        }
    }

    fn follow_veil(&mut self) {
        let has_pin = self.account.as_ref().is_some_and(|it| it.me.has_pin);
        let is_late = self.care.left.is_some_and(|at| at.elapsed() >= self.trust());
        // Quem está em uma chamada volta a ela sem perguntas.
        self.care.is_veiled |= has_pin && is_late && self.call.is_none();
        self.care.is_veiled &= has_pin;
    }

    const fn trust(&self) -> Duration {
        if self.is_hasty { Duration::ZERO } else { TRUST }
    }

    /// O que anda sozinho: o código que sai da tela, o perfil emprestado que volta e a cópia da internet.
    pub(crate) fn follow_keeping(&mut self) {
        self.follow_veil();
        let is_old = |it: &Held| it.paper.kind == PaperKind::Link && it.since.elapsed() > SHOWN;
        if self.care.held.as_ref().is_some_and(is_old) {
            self.fold();
        }
        self.follow_farewell();
        self.follow_lending();
        self.follow_returning();
        if !self.is_deaf && self.care.parting.is_none() {
            self.follow_copy();
        }
    }

    /// Pede a exclusão da conta.
    pub(crate) fn depart(&mut self, code: &str, erases: bool) -> Answer {
        let account = self.account.as_mut().ok_or(Trouble::NotSaved)?;
        let links = account.links().ok_or(Trouble::NotSaved)?;
        let links = farewell::ask(&links, account.seed, code, erases);
        account.set_links(&links.ok_or(Trouble::WrongRecovery)?)
    }

    /// Desiste dela.
    pub(crate) fn stay(&mut self) -> Answer {
        let account = self.account.as_mut().filter(|it| !it.is_leaving).ok_or(Trouble::NotSaved)?;
        let links = account.links().ok_or(Trouble::NotSaved)?;
        account.set_links(&farewell::cancel(&links, account.seed).ok_or(Trouble::NotSaved)?)
    }

    /// No dia, sai dos servidores, apaga o que há nos pontos de encontro e, por último, o que há aqui.
    fn follow_farewell(&mut self) {
        if let Some(swept) = &self.care.sweeping {
            if end(swept).is_some() {
                self.forget();
                if self.account.is_none() {
                    self.trouble = Some(Trouble::Departed);
                }
            }
            return;
        }
        let servers = self.network().meeting;
        let Some(account) = &mut self.account else { return };
        let Some(leaving) = account.leaving().filter(|it| it.due <= seconds()) else { return };
        if let Some(since) = self.care.parting {
            let waits = self.hubs.part(account, leaving.erases);
            if waits && since.elapsed() < PARTS {
                return;
            }
            self.circle.stop_talks();
            self.circle.close();
            let (me, links) = (account.identity(), account.links());
            self.care.sweeping = Some(in_background(move || {
                if let Some(links) = links {
                    farewell::sweep(&servers, &me, &links, farewell_page(&links).as_deref());
                }
                // Dá tempo de a despedida sair para os servidores de grupo.
                std::thread::sleep(Duration::from_secs(3));
                true
            }));
            return;
        }
        if let Some(timing) = &self.care.timing {
            let Some(has_passed) = end(timing) else { return };
            self.care.timing = None;
            if has_passed && self.call.is_none() {
                account.is_leaving = true;
                self.care.parting = Some(Instant::now());
            }
            return;
        }
        let is_early = self.care.time_at.is_some_and(|at| at.elapsed() < SOON);
        if is_early || self.call.is_some() {
            return;
        }
        self.care.time_at = Some(Instant::now());
        let (due, trusts) = (leaving.due, self.is_hasty);
        self.care.timing =
            Some(in_background(move || trusts || farewell::has_passed(&servers, due)));
    }

    fn follow_lending(&mut self) {
        let Some(done) = self.care.lending.as_ref().and_then(|it| end(&it.done)) else { return };
        let Some(Lending { links, code, .. }) = self.care.lending.take() else { return };
        if !done {
            self.trouble = Some(Trouble::Offline);
            return;
        }
        // Uma chamada pode ter começado nesse meio-tempo.
        let kept =
            if self.call.is_some() { Err(Trouble::NotSaved) } else { self.adopt_links(&links) };
        match kept {
            Ok(()) => {
                self.care.held = Some(Held::new(PaperKind::Link, code, String::new()));
            }
            Err(trouble) => self.trouble = Some(trouble),
        }
    }

    fn follow_returning(&mut self) {
        if let Some((done, gone)) = &self.care.returning
            && let Some(done) = end(done)
        {
            // Outro pode ter ido para lá nesse meio-tempo.
            if let Some(account) = &mut self.account
                && done
                && account.settings.interface.lent == *gone
            {
                account.settings.interface.lent.clear();
                account.save();
            }
            self.care.returning = None;
        }
        let is_shown = self.care.held.as_ref().is_some_and(|it| it.paper.squares.is_some());
        let is_early = self.care.return_at.is_some_and(|at| at.elapsed() < SOON);
        if is_shown || is_early || self.care.lending.is_some() || self.care.returning.is_some() {
            return;
        }
        let lent = self.account.as_ref().map(|it| it.settings.interface.lent.as_str());
        let Some(vault) = lent.and_then(Vault::read) else { return };
        self.care.return_at = Some(Instant::now());
        let servers = self.network().meeting;
        let gone = vault.saved();
        self.care.returning = Some((in_background(move || vault.forget(&servers)), gone));
    }

    /// Renova a cópia que o código de recuperação traz de volta. Só o dispositivo que começou a lista: dos
    /// outros, uma apagaria a outra.
    fn follow_copy(&mut self) {
        if let Some((done, mark)) = &self.care.copying {
            let Some(done) = end(done) else { return };
            let mark = mark.clone();
            self.care.copying = None;
            if !done {
                self.care.copy_at = Some(Instant::now() + AGAIN);
            } else if let Some(account) = &mut self.account {
                let it = &mut account.settings.interface;
                (it.vault_at, it.vault_mark) = (seconds(), mark);
                account.save();
            }
        }
        if self.care.copy_at.is_some_and(|at| Instant::now() < at) {
            return;
        }
        let Some(account) = self.account.as_ref().filter(|it| it.me.is_main) else { return };
        self.care.copy_at = Some(Instant::now() + LOOK);
        let links = account.links();
        let vault = links.as_ref().and_then(|it| Vault::read(it.vault.as_ref()?));
        let Some(vault) = vault else { return };
        let copies = account.luggage(links, true).and_then(Luggage::light);
        let Some(copies) = copies.filter(|it| !it.is_empty()) else { return };
        let (mark, now, it) = (mark(&copies[0]), seconds(), &account.settings.interface);
        if it.vault_mark == mark && now.saturating_sub(it.vault_at) < RENEW {
            return;
        }
        let servers = self.network().meeting;
        let work =
            move || vault.pack(copies, now).is_some_and(|sealed| vault.keep(&servers, &sealed));
        self.care.copying = Some((in_background(work), mark));
    }
}

fn device_name(name: &str) -> String {
    let name = clean_name(name);
    if name.is_empty() { "Android".to_owned() } else { name }
}
