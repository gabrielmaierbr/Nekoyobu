//! A mesa da equipe do Nekoyobu: as denúncias que chegam, o que se faz com cada uma, e o registro disso. E, de quem
//! denuncia, as que foram mandadas e ainda esperam a hora seguinte para ficarem completas.

use std::time::{Duration, Instant};

use iced::Task;
use nekoyobu_core::cases::{self, Act, Case, Dossier, Errand, Ledger, Opened, Step};
use nekoyobu_hub::{Ask, Evidence, Phase};
use nekoyobu_network::{BanReason, Crew, CrewKey, PublicKey, code};
use nekoyobu_storage::Filed;

use super::alerts::Topic;
use super::{App, Message, in_background, now};

#[derive(Debug, Clone)]
pub enum BureauMessage {
    /// O registro, em dia com o dos outros.
    Synced(Ledger),
    /// Mostra um caso, ou volta à lista.
    Show(Option<String>),
    /// O que há no cofre dele.
    Found(String, Option<Box<Opened>>),
    /// Abre a escolha do banimento, ou desiste.
    AskBan(bool),
    Term(Option<u32>),
    Why(BanReason),
    Ban,
    /// Encerra o caso à vista sem mudar nada.
    Close,
    /// Volta atrás: o ID, e o nome.
    Pardon(String, String),
    /// Uma denúncia minha saiu, com o código do cofre, ou não.
    Sent(Filed, Option<String>),
    /// E uma foi completada.
    Completed(Filed, bool),
}

/// De quanto em quanto tempo se recolhe o que chegou, e se olha o que espera.
const GATHER: Duration = Duration::from_secs(5 * 60);
const FOLLOW: Duration = Duration::from_secs(60);

/// Prazos de um banimento, em dias. `None`, para sempre.
pub const TERMS: [Option<u32>; 5] = [Some(1), Some(7), Some(30), Some(365), None];

/// O caso à vista.
#[derive(Debug, Clone)]
pub struct Showing {
    pub case: String,
    /// `None` enquanto não chega, e `Some(None)` se não há mais nada no cofre, ou se foi mexido.
    pub opened: Option<Option<Box<Opened>>>,
}

#[derive(Debug, Clone)]
pub struct Bureau {
    pub ledger: Ledger,
    pub showing: Option<Showing>,
    /// Escolhendo o banimento.
    pub asks_ban: bool,
    pub term: Option<u32>,
    pub why: BanReason,
    /// As equipes de antes: o que foi mandado a elas ainda se recolhe.
    past: Vec<Crew>,
    next: Instant,
    is_busy: bool,
    follows: Instant,
}

impl Default for Bureau {
    fn default() -> Self {
        Self {
            ledger: Ledger::default(),
            showing: None,
            asks_ban: false,
            term: Some(7),
            why: BanReason::Harassment,
            past: Vec::new(),
            next: Instant::now() + Duration::from_secs(15),
            is_busy: false,
            follows: Instant::now() + FOLLOW,
        }
    }
}

impl Bureau {
    pub fn read(text: &str) -> Self {
        Self { ledger: Ledger::read(text), ..Self::default() }
    }

    /// O caso à vista, pelo registro.
    pub fn shown(&self) -> Option<Case<'_>> {
        let showing = self.showing.as_ref()?;
        self.ledger.cases().into_iter().find(|case| case.key == showing.case)
    }

    /// De quem é o caso à vista: o ID e o nome.
    pub fn accused(&self) -> Option<(String, String)> {
        let opened = self.showing.as_ref()?.opened.as_ref()?.as_ref()?;
        Some((code(opened.about.key), opened.about.name.clone()))
    }

    /// A equipe trocou de chave.
    pub fn leave_crew(&mut self, crew: Crew) {
        self.past.insert(0, crew);
        self.past.truncate(4);
        self.next = Instant::now();
    }
}

impl App {
    /// A chave da equipe, se sou dela.
    fn crew_key(&self) -> Option<CrewKey> {
        CrewKey::open(self.portraits.medals.crew()?, self.identity.as_ref()?)
    }

    pub(super) fn is_staff(&self) -> bool {
        let me = self.identity.as_ref().map(|it| it.key());
        me.zip(self.portraits.medals.crew()).is_some_and(|(me, crew)| crew.has(me))
    }

    pub(super) fn follow_bureau(&mut self) -> Task<Message> {
        if self.gate.is_some() {
            return Task::none();
        }
        self.follow_filed();
        let cases = std::mem::take(&mut self.hubs.cases).into_iter();
        let heard = cases.map(|(server, id, evidence)| self.hear_case(server, id, evidence));
        let heard = Task::batch(heard.collect::<Vec<_>>());
        let is_early = self.bureau.is_busy || Instant::now() < self.bureau.next;
        if is_early || !self.is_staff() {
            return heard;
        }
        Task::batch([heard, self.sync_ledger()])
    }

    /// Recolhe o que chegou e acerta o registro com o dos outros.
    fn sync_ledger(&mut self) -> Task<Message> {
        self.bureau.next = Instant::now() + GATHER;
        let (Some(me), Some(key)) = (self.identity.clone(), self.crew_key()) else {
            return Task::none();
        };
        let past = self.bureau.past.iter().filter_map(|crew| CrewKey::open(crew, &me));
        let keys: Vec<_> = std::iter::once(key).chain(past).collect();
        let (ledger, servers) = (self.bureau.ledger.clone(), self.servers.clone());
        let name = self.settings.interface.nickname.clone();
        self.bureau.is_busy = true;
        in_background(move || ledger.sync(&servers, (&me, &name), &keys, now()))
            .map(|all| Message::Bureau(BureauMessage::Synced(all.unwrap_or_default())))
    }

    /// Anota o que fiz com um caso, e conta aos outros da equipe.
    fn take_step(&mut self, case: &str, act: Act) -> Task<Message> {
        let Some(me) = self.identity.clone() else { return Task::none() };
        let name = self.settings.interface.nickname.clone();
        self.bureau.ledger.join(Step::new(&me, &name, case, now(), act));
        self.keep_ledger();
        // Com uma volta já no ar, a próxima sai logo depois dela.
        if self.bureau.is_busy {
            self.bureau.next = Instant::now();
            return Task::none();
        }
        self.sync_ledger()
    }

    fn keep_ledger(&mut self) {
        self.settings.ledger = self.bureau.ledger.written();
        self.persist();
    }

    /// Posso decidir o caso à vista.
    fn may_judge(&self) -> bool {
        let me = self.identity.as_ref().map(|it| it.key());
        let crew = self.portraits.medals.crew();
        self.bureau.shown().zip(me.zip(crew)).is_some_and(|(case, (me, crew))| {
            case.is_open() && self.bureau.ledger.may_judge(&case, me, crew)
        })
    }

    pub(super) fn bureau(&mut self, message: BureauMessage) -> Task<Message> {
        match message {
            BureauMessage::Synced(ledger) => {
                self.bureau.is_busy = false;
                let open = |it: &Ledger| it.cases().iter().filter(|it| it.is_open()).count();
                let before = open(&self.bureau.ledger);
                if self.bureau.ledger.join(ledger.steps().iter().cloned()) {
                    if open(&self.bureau.ledger) > before {
                        self.news = Topic::Done.tell(self.t().staff.arrived);
                    }
                    self.keep_ledger();
                }
            }
            BureauMessage::Show(None) => {
                (self.bureau.showing, self.bureau.asks_ban) = (None, false)
            }
            BureauMessage::Show(Some(case)) => return self.show_case(case),
            BureauMessage::Found(case, opened) => {
                if let Some(showing) = self.bureau.showing.as_mut().filter(|it| it.case == case) {
                    showing.opened = Some(opened);
                }
            }
            BureauMessage::AskBan(on) => self.bureau.asks_ban = on,
            BureauMessage::Term(term) => self.bureau.term = term,
            BureauMessage::Why(why) => self.bureau.why = why,
            BureauMessage::Ban => return self.ban_accused(),
            BureauMessage::Close => {
                let Some(showing) = self.bureau.showing.as_ref().filter(|_| self.may_judge())
                else {
                    return Task::none();
                };
                let case = showing.case.clone();
                self.bureau.showing = None;
                return self.take_step(&case, Act::Closed);
            }
            BureauMessage::Pardon(id, name) => {
                let Some(key) = self.crew_key() else { return Task::none() };
                // Por um recurso, só quem pode julgá-lo.
                let case = match &self.bureau.showing {
                    Some(_) if !self.may_judge() => return Task::none(),
                    Some(showing) => showing.case.clone(),
                    None => {
                        self.bureau.ledger.ban_of(&id).map(|it| it.case.clone()).unwrap_or_default()
                    }
                };
                if !self.portraits.medals.judge(key.pair(), &id, None, now()) {
                    self.news = Topic::Trouble.tell(self.t().staff.too_many);
                    return Task::none();
                }
                self.bureau.showing = None;
                self.spread_medals();
                self.keep_boards();
                return self.take_step(&case, Act::Pardoned { id, name });
            }
            BureauMessage::Sent(filed, vault) => return self.hear_sent(&filed, vault),
            BureauMessage::Completed(filed, done) => {
                if done {
                    self.settings.filed.retain(|it| !it.is(&filed));
                    self.persist();
                }
            }
        }
        Task::none()
    }

    fn show_case(&mut self, case: String) -> Task<Message> {
        self.bureau.asks_ban = false;
        self.bureau.showing = Some(Showing { case, opened: None });
        let Some(shown) = self.bureau.shown() else { return Task::none() };
        let Act::Filed { code, from } = &shown.arrival.act else { return Task::none() };
        let (vault, from, servers) = (code.clone(), *from, self.servers.clone());
        let case = vault.clone();
        in_background(move || Dossier::find(&servers, &vault)?.open(from)).map(move |opened| {
            let opened = opened.flatten().map(Box::new);
            Message::Bureau(BureauMessage::Found(case.clone(), opened))
        })
    }

    fn ban_accused(&mut self) -> Task<Message> {
        self.bureau.asks_ban = false;
        let Some((id, name)) = self.bureau.accused().filter(|_| self.may_judge()) else {
            return Task::none();
        };
        let Some(key) = self.crew_key() else { return Task::none() };
        let day = 24 * 60 * 60;
        let until = self.bureau.term.map(|days| now() + u64::from(days) * day);
        let why = self.bureau.why;
        let medals = &mut self.portraits.medals;
        if medals.crew().is_some_and(|crew| crew.has_id(&id)) {
            self.news = Topic::Trouble.tell(self.t().staff.is_staff);
            return Task::none();
        }
        if !medals.judge(key.pair(), &id, Some((until, why)), now()) {
            self.news = Topic::Trouble.tell(self.t().staff.too_many);
            return Task::none();
        }
        self.spread_medals();
        self.keep_boards();
        let case = self.bureau.showing.take().map(|it| it.case).unwrap_or_default();
        self.take_step(&case, Act::Banned { id, name, until, why })
    }

    /// As que mandei: pede ao servidor as que ele já completou, e as que ainda não saíram.
    fn follow_filed(&mut self) {
        if self.settings.filed.is_empty() || Instant::now() < self.bureau.follows {
            return;
        }
        self.bureau.follows = Instant::now() + FOLLOW;
        let before = self.settings.filed.len();
        for filed in cases::waiting(&mut self.settings.filed, now()) {
            let is_it = |it: &&super::hubs::Live| {
                it.state.phase == Phase::Open
                    && it.state.key.is_some_and(|key| key.to_string() == filed.server)
            };
            if let Some(live) = self.hubs.lives.iter().find(is_it) {
                live.ask(Ask::Case { id: filed.case });
            }
        }
        if self.settings.filed.len() != before {
            self.persist();
        }
    }

    /// O servidor juntou o contexto: da minha denúncia, para a equipe, ou de uma que estou lendo em Gerenciar.
    fn hear_case(&mut self, server: PublicKey, id: i64, evidence: Evidence) -> Task<Message> {
        if self.hubs.context.as_ref().is_some_and(|it| (it.0, it.1) == (server, id)) {
            let by = evidence.open().filter(|_| evidence.server == server).map(|it| it.by.key);
            let opened = by.and_then(|by| Dossier::of_server(evidence)?.open(by));
            self.hubs.context = Some((server, id, opened));
            return Task::none();
        }
        let (Some(me), Some(crew)) = (self.identity.clone(), self.portraits.medals.crew().cloned())
        else {
            return Task::none();
        };
        let errand = cases::weigh(&mut self.settings.filed, me.key(), (server, id), evidence);
        self.persist();
        let servers = self.servers.clone();
        match errand {
            Some(Errand::Send(filed, dossier)) => in_background(move || {
                dossier.send(&servers, &me, &crew, now())
            })
            .map(move |vault| Message::Bureau(BureauMessage::Sent(filed.clone(), vault.flatten()))),
            Some(Errand::Complete(filed, dossier)) => {
                let vault = filed.code.clone();
                in_background(move || dossier.complete(&servers, &vault, now())).map(move |done| {
                    let done = done == Some(true);
                    Message::Bureau(BureauMessage::Completed(filed.clone(), done))
                })
            }
            None => Task::none(),
        }
    }

    /// Saiu. A que não saiu continua na fila.
    fn hear_sent(&mut self, filed: &Filed, vault: Option<String>) -> Task<Message> {
        // De uma conversa particular: não há servidor para completar depois.
        if filed.server.is_empty() {
            let t = &self.t().staff;
            let words = if vault.is_some() { t.sent } else { t.not_sent };
            self.news = if vault.is_some() { Topic::Done } else { Topic::Trouble }.tell(words);
            return Task::none();
        }
        let Some(vault) = vault else { return Task::none() };
        cases::sent(&mut self.settings.filed, filed, vault);
        self.persist();
        Task::none()
    }

    /// De uma conversa particular ou de uma sala, pelo meu registro.
    pub(super) fn file_talk(&mut self, dossier: Dossier) -> Task<Message> {
        let (Some(me), Some(crew)) = (self.identity.clone(), self.portraits.medals.crew().cloned())
        else {
            return Task::none();
        };
        let servers = self.servers.clone();
        in_background(move || dossier.send(&servers, &me, &crew, now()))
            .map(|vault| Message::Bureau(BureauMessage::Sent(Filed::default(), vault.flatten())))
    }
}

#[cfg(test)]
pub mod tests {
    use nekoyobu_core::cases::{Body, Line, Seen};
    use nekoyobu_hub::Named;
    use nekoyobu_network::{Identity, Medals, Mint, Paper, STAFF, send_paper};

    use super::super::tests::app;
    use super::super::{MedalMessage, Message};
    use super::*;
    use std::sync::Arc;

    fn step(me: &Identity, case: &str, at: u64, act: Act) -> Step {
        Step::new(me, "Ana", case, at, act).unwrap()
    }

    impl Bureau {
        /// Com o que há no cofre já lido, para as fotos.
        pub fn show(&mut self, case: Option<&str>) {
            let line = |at: u64, name: &str, text: &str, is_marked| Seen {
                at: 1_798_800_000_000 + at * 60_000,
                who: Some(PublicKey([9; 32])),
                name: name.into(),
                text: text.into(),
                is_marked,
                is_proven: name != "Bia",
            };
            let opened = Opened {
                about: Named { key: PublicKey([9; 32]), name: "Eva Martins".into() },
                reason: "Não para de me ofender.".into(),
                place: Some("Os Amigos da Onça · geral".into()),
                is_partial: true,
                lines: vec![
                    line(0, "Leo", "alguém topa uma partida?", false),
                    line(2, "Eva Martins", "com você não, seu lixo", true),
                    line(3, "Bia", "para com isso", false),
                    line(4, "Eva Martins", "e você some daqui também", true),
                ],
            };
            let show =
                |case: &str| Showing { case: case.into(), opened: Some(Some(Box::new(opened))) };
            self.showing = case.map(show);
        }
    }

    pub fn bureau_for_photos() -> (PublicKey, Crew, Bureau) {
        let me = Identity::from_seed(&[5; 32]).unwrap();
        let (bia, mint) = (Identity::from_seed(&[6; 32]).unwrap(), Mint::random().unwrap());
        let others = [(bia.key(), bia.card().mailbox)];
        let (crew, _) = CrewKey::form(&mint, &me, &others, 1).unwrap();
        let mut bureau = Bureau::default();
        let (day, from) = (1_798_800_000, PublicKey([8; 32]));
        let id = code(PublicKey([7; 32]));
        let (name, until) = ("Caio".to_owned(), None);
        bureau.ledger.join([
            step(&bia, "A", day, Act::Filed { code: "A".into(), from }),
            step(&bia, "B", day - 900, Act::Filed { code: "B".into(), from }),
            step(&bia, "B", day - 600, Act::Banned { id, name, until, why: BanReason::Scam }),
            step(
                &bia,
                "R",
                day + 60,
                Act::Appealed {
                    from: PublicKey([7; 32]),
                    ban: day - 600,
                    text: "Não fui eu, entraram na minha conta.".into(),
                },
            ),
        ]);
        (me.key(), crew, bureau)
    }

    /// Da denúncia ao recurso: Leo denuncia Eva, Ana bane, e quem julga o recurso é outra pessoa.
    #[test]
    fn a_report_becomes_a_ban_and_an_appeal_goes_to_someone_else() {
        let (mut ana, mut bia, mut eva) = (app("Ana"), app("Bia"), app("Eva"));
        let leo = Identity::from_seed(&[3; 32]).unwrap();
        let mint = Mint::random().unwrap();
        for app in [&mut ana, &mut bia, &mut eva] {
            app.portraits.medals = Medals::trusting(&mint);
        }
        ana.mint = Some(Arc::new(mint));
        assert!(!ana.is_staff());
        let card = bia.identity.as_ref().unwrap().card();
        let bias = code(card.key);
        ana.settings.friends.push(nekoyobu_storage::Friend {
            code: bias.clone(),
            key: card.key.to_string(),
            mailbox: card.mailbox.to_string(),
            ..Default::default()
        });
        let _ = ana.update(Message::Medal(MedalMessage::Give(bias, STAFF)));
        bia.hear_medals(&ana.portraits.medals);
        eva.hear_medals(&ana.portraits.medals);
        assert!(ana.is_staff() && bia.is_staff() && !eva.is_staff());

        let (servers, evas) = (ana.servers.clone(), eva.identity.as_ref().unwrap().key());
        let crew = ana.portraits.medals.crew().unwrap().clone();
        let line = Line {
            at: 5,
            who: Some(evas),
            name: "Eva".into(),
            text: "ofensa".into(),
            is_marked: true,
            proof: None,
        };
        let about = Named { key: evas, name: "Eva".into() };
        let dossier = Dossier { about, reason: "assédio".into(), body: Body::Talk(vec![line]) };
        let vault = dossier.send(&servers, &leo, &crew, now()).unwrap();
        // O que a volta de fundo faz, aqui às claras.
        let sync = |app: &mut App| {
            let me = app.identity.clone().unwrap();
            let keys = [app.crew_key().unwrap()];
            let ledger = app.bureau.ledger.clone().sync(&servers, (&me, "x"), &keys, now());
            let _ = app.update(Message::Bureau(BureauMessage::Synced(ledger)));
        };
        let act = |app: &mut App, it| drop(app.update(Message::Bureau(it)));
        sync(&mut ana);
        assert!(ana.news.is_some() && ana.bureau.ledger.cases()[0].is_open());
        act(&mut ana, BureauMessage::Show(Some(vault.clone())));
        // Antes de ler, não há quem banir.
        act(&mut ana, BureauMessage::Ban);
        assert!(ana.portraits.medals.ban_of(evas, now()).is_none());
        let opened = Dossier::find(&servers, &vault).unwrap().open(leo.key()).unwrap();
        act(&mut ana, BureauMessage::Found(vault.clone(), Some(Box::new(opened))));
        act(&mut ana, BureauMessage::AskBan(true));
        act(&mut ana, BureauMessage::Term(None));
        act(&mut ana, BureauMessage::Why(BanReason::Threats));
        act(&mut ana, BureauMessage::Ban);
        let ban = ana.portraits.medals.ban_of(evas, now()).expect("banida").clone();
        assert!(ban.until.is_none() && ban.why == BanReason::Threats);
        assert!(!ana.bureau.asks_ban && ana.bureau.showing.is_none());
        ana.bureau.is_busy = false;
        sync(&mut ana);
        sync(&mut bia);
        assert!(!bia.bureau.ledger.cases()[0].is_open(), "Bia vê o que Ana fez");
        assert!(!bia.settings.ledger.is_empty());

        // Eva recorre. Ana não decide o recurso contra o próprio banimento, e Bia decide.
        bia.hear_medals(&ana.portraits.medals);
        let paper = Paper::Appeal { ban: ban.at, text: "não fui eu".into() };
        assert!(send_paper(&servers, eva.identity.as_ref().unwrap(), &crew, &paper));
        sync(&mut ana);
        sync(&mut bia);
        let appeal = ana.bureau.ledger.cases()[0].key.to_owned();
        let pardon = || BureauMessage::Pardon(code(evas), "Eva".into());
        act(&mut ana, BureauMessage::Show(Some(appeal.clone())));
        act(&mut ana, pardon());
        assert!(ana.portraits.medals.ban_of(evas, now()).is_some());
        act(&mut bia, BureauMessage::Show(Some(appeal)));
        act(&mut bia, pardon());
        assert!(bia.portraits.medals.ban_of(evas, now()).is_none());
        ana.hear_medals(&bia.portraits.medals);
        assert!(ana.portraits.medals.ban_of(evas, now()).is_none());
        // O registro abre igual na próxima vez.
        assert_eq!(Bureau::read(&bia.settings.ledger).ledger, bia.bureau.ledger);
    }
}
