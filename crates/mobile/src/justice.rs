//! Denunciar à equipe do Nekoyobu, e o que acontece quando é a minha conta que ela bane.

use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use nekoyobu_core::cases::{self, Dossier, Errand};
use nekoyobu_core::journal::{CallLog, What, Who, calls, seconds};
use nekoyobu_network::{
    BanReason, Birth, Medals, Paper, PublicKey, STAMP_KEY, Tidings, ask_birth, send_paper,
};
use nekoyobu_storage::Filed;
use serde::Serialize;

use crate::circle::Circle;
use crate::hubs::Hubs;
use crate::{App, Trouble};

const SETTLE: Duration = Duration::from_secs(10);
const LOOK: Duration = Duration::from_secs(12 * 60 * 60);
const FOLLOW: Duration = Duration::from_secs(60);

/// O que a tela de quem foi banido mostra.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Banned {
    /// Quantos segundos faltam. `None`, para sempre.
    pub left: Option<u64>,
    /// O lugar do motivo na lista deles.
    pub why: usize,
    pub has_appealed: bool,
    pub is_sending: bool,
    pub has_failed: bool,
}

/// O que volta de um trabalho de fundo.
enum Done {
    /// Desde quando a conta existe.
    Born(Option<Birth>),
    Read(Vec<Tidings>),
    Appealed(u64, bool),
    Sent(Filed, Option<String>),
    Completed(Filed, bool),
    /// De uma conversa particular: saiu, ou não.
    Told(bool),
}

#[derive(Default)]
pub struct Justice {
    works: Vec<Receiver<Done>>,
    /// Quando olhar os murais de novo, e as denúncias que esperam.
    look: Option<Instant>,
    follow: Option<Instant>,
    /// A conta foi fechada por um banimento.
    is_out: bool,
    is_appealing: bool,
    has_failed: bool,
    /// O que já contei aos amigos e à chamada.
    told: String,
}

impl App {
    fn work(&mut self, run: impl FnOnce() -> Done + Send + 'static) {
        let (sender, answer) = channel();
        std::thread::spawn(move || {
            let _ = sender.send(run());
            nekoyobu_clock::stir();
        });
        self.justice.works.push(answer);
    }

    fn ban(&self) -> Option<(u64, Option<u64>, BanReason)> {
        let account = self.account.as_ref()?;
        let ban = account.medals.ban_of(account.key(), seconds())?;
        Some((ban.at, ban.until, ban.why))
    }

    pub(crate) fn banned(&self) -> Option<Banned> {
        let (at, until, why) = self.ban()?;
        Some(Banned {
            left: until.map(|until| until.saturating_sub(seconds())),
            why: BanReason::ALL.iter().position(|it| *it == why).unwrap_or(0),
            has_appealed: self.account.as_ref().is_some_and(|it| it.settings.appealed == at),
            is_sending: self.justice.is_appealing,
            has_failed: self.justice.has_failed,
        })
    }

    /// Verdadeiro se a conta está banida: nada se liga enquanto isso.
    pub(crate) fn follow_justice(&mut self) -> bool {
        let works = std::mem::take(&mut self.justice.works);
        for work in works {
            match work.try_recv() {
                Ok(done) => self.hear_done(done),
                Err(std::sync::mpsc::TryRecvError::Empty) => self.justice.works.push(work),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if self.account.is_none() {
            return false;
        }
        let is_banned = self.ban().is_some();
        let is_due = self.justice.look.get_or_insert_with(|| Instant::now() + SETTLE);
        // Quem foi banido olha logo ao abrir: a equipe pode ter voltado atrás.
        if Instant::now() >= *is_due || (is_banned && !self.justice.is_out) {
            self.justice.look = Some(Instant::now() + LOOK);
            self.look_at_boards();
        }
        if is_banned {
            if !self.justice.is_out {
                self.justice.is_out = true;
                self.hang_up();
                self.circle.stop_talks();
                self.hubs = Hubs::default();
                self.circle.close();
                self.circle = Circle::default();
            }
            return true;
        }
        if std::mem::take(&mut self.justice.is_out) {
            self.renew();
            return false;
        }
        self.tell_justice();
        self.follow_filed();
        false
    }

    fn look_at_boards(&mut self) {
        // Nas provas, o ponto de encontro é outro, e os murais também.
        let Some(account) = self.account.as_ref().filter(|_| self.meeting.is_empty()) else {
            return;
        };
        let (medals, servers) = (account.medals.clone(), self.network().meeting);
        if account.settings.born.is_none()
            && let Ok(stamps) = STAMP_KEY.parse()
        {
            let (me, servers) = (account.key(), servers.clone());
            self.work(move || Done::Born(ask_birth(&servers, me, stamps)));
        }
        self.work(move || Done::Read(cases::look(&servers, medals)));
    }

    /// Com algo novo, conta aos amigos e a quem está na chamada.
    fn tell_justice(&mut self) {
        let Some(account) = &self.account else { return };
        let mark = account.medals.justice_mark();
        if mark == self.justice.told {
            return;
        }
        self.justice.told = mark;
        self.circle.set_medals(&account.medals);
        if let Some(call) = &self.call {
            call.set_medals(&account.medals);
        }
    }

    pub(crate) fn appeal(&mut self, text: &str) {
        let text: String = text.trim().chars().take(Paper::LONGEST).collect();
        let (Some((at, ..)), Some(account)) = (self.ban(), &self.account) else { return };
        let crew = account.medals.crew().cloned();
        let is_done = account.settings.appealed == at || self.justice.is_appealing;
        let (Some(crew), false, false) = (crew, text.is_empty(), is_done) else { return };
        (self.justice.is_appealing, self.justice.has_failed) = (true, false);
        let (me, servers) = (account.identity(), self.network().meeting);
        self.work(move || {
            let paper = Paper::Appeal { ban: at, text };
            Done::Appealed(at, send_paper(&servers, &me, &crew, &paper))
        });
    }

    fn follow_filed(&mut self) {
        let evidences = self.hubs.take_cases();
        let Some(account) = &mut self.account else { return };
        let crew = account.medals.crew().cloned();
        let mut errands = Vec::new();
        for (server, id, evidence) in evidences {
            if crew.is_some() {
                let me = account.key();
                errands.extend(cases::weigh(
                    &mut account.settings.filed,
                    me,
                    (server, id),
                    evidence,
                ));
                account.save();
            }
        }
        let me = account.identity();
        let is_due = self.justice.follow.is_none_or(|at| Instant::now() >= at);
        if is_due && !account.settings.filed.is_empty() {
            self.justice.follow = Some(Instant::now() + FOLLOW);
            for filed in cases::waiting(&mut account.settings.filed, seconds()) {
                self.hubs.ask_case(&filed);
            }
        }
        let servers = self.network().meeting;
        for errand in errands {
            let (servers, me, crew) = (servers.clone(), me.clone(), crew.clone());
            self.work(move || match errand {
                Errand::Send(filed, dossier) => {
                    let code = crew.and_then(|crew| dossier.send(&servers, &me, &crew, seconds()));
                    Done::Sent(filed, code)
                }
                Errand::Complete(filed, dossier) => {
                    let done = dossier.complete(&servers, &filed.code, seconds());
                    Done::Completed(filed, done)
                }
            });
        }
    }

    fn hear_done(&mut self, done: Done) {
        let Some(account) = &mut self.account else { return };
        match done {
            Done::Born(born) => {
                if let Some(born) = born.filter(|_| account.settings.born.is_none()) {
                    account.settings.born = Some((born.at, born.signature));
                    account.save();
                }
            }
            Done::Read(news) => _ = account.learn(news),
            Done::Appealed(at, done) => {
                (self.justice.is_appealing, self.justice.has_failed) = (false, !done);
                if done {
                    account.settings.appealed = at;
                    account.save();
                }
            }
            Done::Sent(filed, code) => {
                if let Some(code) = code {
                    cases::sent(&mut account.settings.filed, &filed, code);
                    account.save();
                }
            }
            Done::Completed(filed, done) => {
                if done {
                    account.settings.filed.retain(|it| !it.is(&filed));
                    account.save();
                }
            }
            Done::Told(done) => self.trouble = (!done).then_some(Trouble::NotSent),
        }
    }

    /// Denuncia o que esta pessoa me escreveu em particular. `marked`: as horas das mensagens, em segundos.
    pub(crate) fn accuse_friend(&mut self, key: &str, marked: Vec<u64>, reason: String) {
        let Some((account, key)) = self.account.as_ref().zip(key.parse::<PublicKey>().ok()) else {
            return;
        };
        let Some(crew) = account.medals.crew().cloned() else {
            self.trouble = Some(Trouble::NotSent);
            return;
        };
        let (me, record) = (account.identity(), account.record());
        let servers = self.network().meeting;
        self.work(move || {
            let dossier = of_friend(calls(&record), key, &marked, &reason);
            Done::Told(dossier.is_some_and(|it| it.send(&servers, &me, &crew, seconds()).is_some()))
        });
    }
}

/// Todas as conversas só com esta pessoa, como se fossem uma.
fn of_friend(all: Vec<CallLog>, key: PublicKey, marked: &[u64], reason: &str) -> Option<Dossier> {
    let is_with = |log: &CallLog| {
        let others = log.others();
        others.len() == 1 && others[0].key == Some(key)
    };
    let all: Vec<_> = all.into_iter().filter(is_with).collect();
    let about: Who = all.first()?.others().into_iter().next()?;
    let mut entries: Vec<_> = all.into_iter().flat_map(|log| log.entries).collect();
    entries.sort_by_key(|it| it.at);
    let is_marked = |it: &nekoyobu_core::journal::Entry| {
        let is_hers = match &it.what {
            What::Said { who, .. } | What::File { who, .. } => who.key == Some(key),
            _ => false,
        };
        is_hers && marked.iter().any(|at| at.abs_diff(it.at / 1000) <= 1)
    };
    let marked: Vec<_> =
        entries.iter().enumerate().filter(|(_, it)| is_marked(it)).map(|(at, _)| at).collect();
    let log = CallLog { call: 0, room: String::new(), entries, lines: Vec::new() };
    Dossier::of_talk(&log, &about, &marked, reason)
}

/// O que um servidor e eu sabemos dos banidos, quando um conta ao outro: uma vez para cada novidade.
pub(crate) fn gossip(
    theirs: Option<String>,
    medals: &Medals,
    told: &mut Option<(String, String)>,
) -> Vec<nekoyobu_hub::Ask> {
    let Some(theirs) = theirs else { return Vec::new() };
    let now = (theirs, medals.justice_mark());
    if now.0 == now.1 || told.as_ref() == Some(&now) {
        return Vec::new();
    }
    *told = Some(now);
    let mine = medals.justice().into_iter().map(|it| nekoyobu_hub::Ask::Justice(Box::new(it)));
    std::iter::once(nekoyobu_hub::Ask::Judged).chain(mine).collect()
}

#[cfg(test)]
mod tests {
    use nekoyobu_core::cases::Ledger;
    use nekoyobu_core::journal::Entry;
    use nekoyobu_meeting_point::Server;
    use nekoyobu_network::{CrewKey, Identity, Mint, code};

    use super::*;
    use crate::{Ask, Shown};

    /// Banida, a conta não se liga a ninguém, recorre uma vez, e volta quando a equipe a perdoa.
    #[test]
    fn a_banned_account_can_only_appeal() {
        let server = Server::start();
        let servers = [server.address.clone()];
        let home = std::env::temp_dir().join(format!("nekoyobu-banido-{}", std::process::id()));
        // A hora do último perfil fica ao lado da pasta dele.
        let folder = home.join("Data");
        let mut app = App::at(server.address.clone());
        app.answer(Ask::Open {
            folder: folder.to_string_lossy().into_owned(),
            plays: Vec::new(),
            key: String::new(),
            language: "pt".into(),
        });
        app.answer(Ask::Create { name: "Eva".into(), device: "Celular".into() });
        let (mint, ana) =
            (Mint::random().unwrap(), Identity::from_seed(&Identity::new_seed().unwrap()).unwrap());
        let mut medals = Medals::trusting(&mint);
        let (crew, key) = CrewKey::form(&mint, &ana, &[], 1).unwrap();
        assert!(medals.form(crew, &key.pair().crew, &mint));
        let eva = app.account.as_ref().unwrap().key();
        assert!(app.answer(Ask::Look).banned.is_none());
        let until_end = Some((Some(seconds() + 3600), BanReason::Spam));
        assert!(medals.judge(key.pair(), &code(eva), until_end, seconds()));
        app.account.as_mut().unwrap().medals = medals.clone();
        let shown = app.answer(Ask::Look);
        let banned = shown.banned.expect("banida");
        assert!(banned.left.is_some_and(|left| left > 3500) && banned.why == 4);
        assert!(!banned.has_appealed && shown.hubs.is_empty() && shown.friends.is_empty());

        app.answer(Ask::Appeal { text: "  ".into() });
        assert!(!app.justice.is_appealing);
        app.answer(Ask::Appeal { text: "não fui eu".into() });
        let until = |app: &mut App, what: &str, done: &dyn Fn(&Shown) -> bool| {
            let start = Instant::now();
            while !done(&app.answer(Ask::Look)) {
                assert!(start.elapsed() < Duration::from_secs(20), "{what}");
                std::thread::sleep(Duration::from_millis(10));
            }
        };
        until(&mut app, "recorrer", &|it| it.banned.as_ref().is_some_and(|it| it.has_appealed));
        let ledger = Ledger::default().sync(&servers, (&ana, "Ana"), &[key], seconds());
        assert_eq!(ledger.cases().len(), 1);

        // A conta continua no celular, e volta.
        app.account.as_mut().unwrap().medals = Medals::trusting(&mint);
        until(&mut app, "voltar", &|it| it.banned.is_none() && it.me.is_some());
        assert!(!app.justice.is_out);
        app.answer(Ask::Forget);
        let _ = std::fs::remove_dir_all(home);
    }

    /// Como o Kotlin os escreve, e como ele os lê.
    #[test]
    fn the_screen_says_it_the_same_way() {
        let asks = [
            r#"{"do":"accuse","marked":[3,4],"reason":"x"}"#,
            r#"{"do":"accuse_friend","key":"k","marked":[1],"reason":""}"#,
            r#"{"do":"appeal","text":"x"}"#,
        ];
        for words in asks {
            assert!(serde_json::from_str::<Ask>(words).is_ok(), "{words}");
        }
        let banned =
            Banned { left: None, why: 2, has_appealed: true, is_sending: false, has_failed: false };
        assert_eq!(
            serde_json::to_string(&banned).unwrap(),
            r#"{"left":null,"why":2,"has_appealed":true,"is_sending":false,"has_failed":false}"#
        );
    }

    #[test]
    fn a_friends_words_are_found_by_the_hour() {
        let [me, eva, bia] = [1, 2, 3].map(|it| PublicKey([it; 32]));
        let who = |key: PublicKey| Who {
            name: "x".into(),
            key: Some(key),
            address: None,
            mine: key == me,
        };
        let said = |call, at: u64, from, text: &str| Entry {
            at: at * 1000,
            call,
            room: String::new(),
            what: What::Said { who: who(from), to: None, text: text.into(), proof: None },
            came: None,
        };
        let log = |call, entries| CallLog { call, room: String::new(), entries, lines: Vec::new() };
        let all = vec![
            log(1, vec![said(1, 100, eva, "ofensa"), said(1, 130, me, "pare")]),
            log(2, vec![said(2, 200, eva, "não paro")]),
            log(3, vec![said(3, 150, bia, "outra conversa")]),
        ];
        let dossier = of_friend(all.clone(), eva, &[100, 200], "assédio").unwrap();
        let seen = dossier.open(me).unwrap();
        let words: Vec<_> = seen.lines.iter().map(|it| (it.text.as_str(), it.is_marked)).collect();
        assert_eq!(words, [("ofensa", true), ("pare", false), ("não paro", true)]);
        // O que eu escrevi não serve de prova contra ela.
        assert!(of_friend(all, eva, &[130], "").is_none());
    }
}
