//! A equipe do Nekoyobu: quem é dela, quem ela baniu, e o que um perfil banido ainda pode fazer, que é recorrer.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::Task;
use iced::widget::text_editor;
use nekoyobu_core::cases::look;
use nekoyobu_network::{
    BanReason, Birth, CrewKey, Identity, Medals, Paper, PublicKey, STAFF, STAMP_KEY, Tidings,
    ask_birth, code, post_crew, send_paper,
};
use nekoyobu_storage::Store;

use super::circle::key_of;
use super::gate::Step;
use super::{App, Message, in_background, medals, now};

#[derive(Debug, Clone)]
pub enum CrewMessage {
    /// O que estava escrito nos murais.
    Read(Vec<Tidings>),
    /// Desde quando a minha conta existe.
    Born(Option<Birth>),
    /// O perfil banido quer recorrer, e o texto dele.
    Appeal,
    Write(text_editor::Action),
    Send,
    Sent(bool),
}

/// Depois de abrir, e de quanto em quanto tempo, se olham os murais.
const SETTLE: Duration = Duration::from_secs(20);
const LOOK: Duration = Duration::from_secs(12 * 60 * 60);

/// O perfil que não entra, com o que é preciso para recorrer.
#[derive(Debug, Clone)]
pub struct Outcast {
    me: Arc<Identity>,
    medals: Medals,
    folder: Option<PathBuf>,
    /// Qual banimento é.
    at: u64,
    pub until: Option<u64>,
    pub why: BanReason,
    /// Um recurso por banimento.
    pub has_appealed: bool,
    /// O que se escreve, com o campo aberto.
    pub text: Option<text_editor::Content>,
    pub is_sending: bool,
    pub has_failed: bool,
}

/// O vaivém dos murais.
#[derive(Debug)]
pub struct Boards {
    next: Instant,
}

impl Default for Boards {
    fn default() -> Self {
        Self { next: Instant::now() + SETTLE }
    }
}

impl App {
    fn look_at_boards(&self, medals: Medals) -> Task<Message> {
        if cfg!(test) {
            return Task::none();
        }
        let servers = self.servers.clone();
        in_background(move || look(&servers, medals))
            .map(|all| Message::Crew(CrewMessage::Read(all.unwrap_or_default())))
    }

    /// Pede a certidão da conta, uma vez na vida dela. A hora é a de agora: quem já existia também começa daqui.
    fn ask_birth(&self) -> Task<Message> {
        let (Some(me), Ok(stamps)) = (&self.identity, STAMP_KEY.parse()) else {
            return Task::none();
        };
        if cfg!(test) || self.settings.born.is_some() {
            return Task::none();
        }
        let (me, servers) = (me.key(), self.servers.clone());
        in_background(move || ask_birth(&servers, me, stamps))
            .map(|born| Message::Crew(CrewMessage::Born(born.flatten())))
    }

    /// O perfil aberto foi banido do programa: fecha tudo e diz por quê.
    pub(super) fn shut_out(&mut self) -> Option<Task<Message>> {
        if self.gate.is_some() {
            return None;
        }
        let me = self.identity.clone()?;
        let medals = self.portraits.medals.clone();
        let ban = medals.ban_of(me.key(), now())?.clone();
        let outcast = Outcast {
            me,
            folder: self.store.as_ref().and_then(Store::folder),
            at: ban.at,
            until: ban.until,
            why: ban.why,
            has_appealed: self.settings.appealed == ban.at,
            text: None,
            is_sending: false,
            has_failed: false,
            medals: medals.clone(),
        };
        // Um servidor hospedado aqui fecha junto: ele também é um recurso do programa.
        let left = self.leave_profile();
        if let Some(gate) = &mut self.gate {
            gate.step = Step::Banned(Box::new(outcast));
        }
        // A equipe pode ter voltado atrás, e daqui ninguém contaria.
        Some(Task::batch([left, self.look_at_boards(medals)]))
    }

    /// Em dia com os murais, e fora se for o caso.
    pub(super) fn follow_crew(&mut self) -> Task<Message> {
        if let Some(out) = self.shut_out() {
            return out;
        }
        if self.gate.is_some() || Instant::now() < self.boards.next {
            return Task::none();
        }
        self.boards.next = Instant::now() + LOOK;
        // Formada antes de cada membro assinar com a própria chave: sem isso, o que ela decidiu não vale mais.
        if self.mint.is_some()
            && self.portraits.medals.crew().is_some_and(|crew| crew.signers().is_empty())
        {
            self.form_crew();
            self.spread_medals();
        }
        let boards = self.look_at_boards(self.portraits.medals.clone());
        Task::batch([self.ask_birth(), boards])
    }

    pub(super) fn crew(&mut self, message: CrewMessage) -> Task<Message> {
        let message = match message {
            CrewMessage::Read(news) => return self.hear_boards(news),
            CrewMessage::Born(born) => {
                if let Some(born) = born.filter(|_| self.settings.born.is_none()) {
                    self.settings.born = Some((born.at, born.signature));
                    self.computers.list.touch();
                    self.persist();
                }
                return Task::none();
            }
            message => message,
        };
        let Some(Step::Banned(outcast)) = self.gate.as_mut().map(|gate| &mut gate.step) else {
            return Task::none();
        };
        let outcast = outcast.as_mut();
        match message {
            CrewMessage::Read(_) | CrewMessage::Born(_) => {}
            CrewMessage::Appeal => outcast.text = Some(text_editor::Content::new()),
            CrewMessage::Write(action) => {
                if let Some(text) = &mut outcast.text {
                    write(text, action, Paper::LONGEST);
                }
            }
            CrewMessage::Send => {
                let text = outcast.text.as_ref().map(text_editor::Content::text);
                let text = text.unwrap_or_default().trim().to_owned();
                let Some(crew) = outcast.medals.crew().cloned() else { return Task::none() };
                if text.is_empty() || outcast.is_sending || outcast.has_appealed {
                    return Task::none();
                }
                (outcast.is_sending, outcast.has_failed) = (true, false);
                let (me, paper) = (outcast.me.clone(), Paper::Appeal { ban: outcast.at, text });
                let servers = self.servers.clone();
                return in_background(move || send_paper(&servers, &me, &crew, &paper))
                    .map(|done| Message::Crew(CrewMessage::Sent(done == Some(true))));
            }
            CrewMessage::Sent(done) => {
                (outcast.is_sending, outcast.has_failed) = (false, !done);
                if done {
                    (outcast.has_appealed, outcast.text) = (true, None);
                    let at = outcast.at;
                    outcast.change(|settings| settings.appealed = at);
                }
            }
        }
        Task::none()
    }

    fn hear_boards(&mut self, news: Vec<Tidings>) -> Task<Message> {
        let Some(gate) = &mut self.gate else {
            for news in news {
                self.hear_news(news);
            }
            self.keep_boards();
            return Task::none();
        };
        let Step::Banned(outcast) = &mut gate.step else { return Task::none() };
        let outcast = outcast.as_mut();
        if !news.into_iter().fold(false, |all, it| outcast.medals.learn(it) | all) {
            return Task::none();
        }
        let all = medals::written(&outcast.medals);
        outcast.change(|settings| settings.medals = all);
        match outcast.medals.ban_of(outcast.me.key(), now()).cloned() {
            Some(ban) => {
                // Um banimento novo, outro recurso.
                outcast.has_appealed &= outcast.at == ban.at;
                (outcast.at, outcast.until, outcast.why) = (ban.at, ban.until, ban.why);
            }
            None => gate.step = Step::Choose,
        }
        Task::none()
    }

    /// Escreve nos murais o que sei e eles não: quem criou o programa, qual é a equipe; quem é dela, os banidos.
    pub(super) fn keep_boards(&self) {
        if cfg!(test) {
            return;
        }
        let (mint, medals) = (self.mint.clone(), self.portraits.medals.clone());
        let Some(crew) = medals.crew().cloned() else { return };
        let key = self.identity.as_ref().and_then(|me| CrewKey::open(&crew, me));
        if mint.is_none() && key.is_none() {
            return;
        }
        let servers = self.servers.clone();
        std::thread::spawn(move || {
            // O que outro da equipe acabou de escrever não pode se perder.
            let mut medals = medals;
            for news in look(&servers, medals.clone()) {
                medals.learn(news);
            }
            if let Some(mint) = mint {
                post_crew(&servers, &mint, &medals);
            }
            if let Some(key) = key {
                key.post(&servers, &medals);
            }
        });
    }

    /// A chave e a caixa de um amigo.
    pub(super) fn whereabouts(&self, id: &str) -> Option<(PublicKey, PublicKey)> {
        let friend = self.settings.friends.iter().find(|it| it.code == id)?;
        Some((key_of(friend)?, friend.mailbox.parse().ok()?))
    }

    /// A chave da equipe vai trancada para cada um: é preciso conhecer a caixa da pessoa.
    pub(super) fn can_join_crew(&self, id: &str) -> bool {
        let is_me = self.identity.as_ref().is_some_and(|me| code(me.key()) == id);
        is_me || self.whereabouts(id).is_some()
    }

    /// Troca a chave da equipe, e a dá a quem tem a insígnia agora. Quem a perdeu fica com a antiga, que não vale mais.
    pub(super) fn form_crew(&mut self) {
        let (Some(mint), Some(me)) = (&self.mint, &self.identity) else { return };
        let medals = &self.portraits.medals;
        let is_crew = |id: &&String| medals.of_id(id).iter().any(|it| it.kind == STAFF);
        let crew = self.settings.decorated.iter().filter(is_crew);
        let members: Vec<_> = crew.filter_map(|id| self.whereabouts(id)).collect();
        let at = medals.crew().map_or_else(now, |old| now().max(old.at() + 1));
        if let Some((crew, key)) = CrewKey::form(mint, me, &members, at) {
            if let Some(old) = self.portraits.medals.crew().cloned() {
                self.bureau.leave_crew(old);
            }
            self.portraits.medals.form(crew, &key.pair().crew, mint);
            self.keep_boards();
        }
    }
}

impl Outcast {
    /// Muda o que está salvo no perfil, que continua fechado.
    fn change(&self, change: impl FnOnce(&mut nekoyobu_storage::Settings)) {
        let Some(folder) = &self.folder else { return };
        let store = Store::at(folder);
        let mut settings = store.load();
        change(&mut settings);
        let _ = store.save(&settings);
    }
}

/// Um texto com tamanho máximo: apagar sempre dá.
pub(super) fn write(text: &mut text_editor::Content, action: text_editor::Action, most: usize) {
    use text_editor::{Action, Edit};
    let removes = matches!(action, Action::Edit(Edit::Backspace | Edit::Delete));
    if !action.is_edit() || removes || text.text().chars().count() <= most {
        text.perform(action);
    }
}

#[cfg(test)]
pub mod tests {
    use nekoyobu_network::Mint;

    use super::super::tests::app;
    use super::super::*;
    use super::*;

    /// A insígnia forma a equipe com quem é amigo, e quem ela bane é posto para fora do perfil, com um recurso só.
    #[test]
    fn the_staff_badge_makes_a_crew_and_a_ban_closes_the_profile() {
        let (mut ana, mut leo, mut eva) = (app("Ana"), app("Leo"), app("Eva"));
        let mint = Mint::random().unwrap();
        for app in [&mut ana, &mut leo, &mut eva] {
            app.portraits.medals = Medals::trusting(&mint);
        }
        ana.mint = Some(Arc::new(mint));
        let key = |app: &App| app.identity.as_ref().unwrap().key();
        let (leos, evas) = (code(key(&leo)), code(key(&eva)));
        let give = |id: &str| Message::Medal(MedalMessage::Give(id.to_owned(), STAFF));
        // Quem não é amigo não recebe: não haveria como entregar a chave.
        let _ = ana.update(give(&leos));
        assert!(ana.portraits.medals.of_id(&leos).is_empty() && ana.news.is_some());
        let contact = leo.identity.as_ref().unwrap().card();
        ana.settings.friends.push(nekoyobu_storage::Friend {
            code: leos.clone(),
            key: contact.key.to_string(),
            mailbox: contact.mailbox.to_string(),
            ..Default::default()
        });
        let _ = ana.update(give(&leos));
        let crew = ana.portraits.medals.crew().expect("a equipe").clone();
        let open = |app: &App, crew| CrewKey::open(crew, app.identity.as_ref().unwrap());
        assert!(open(&ana, &crew).is_some() && open(&eva, &crew).is_none());
        let pair = open(&leo, &crew).expect("Leo é da equipe");
        // Leo bane Eva, e a notícia chega a ela.
        leo.hear_medals(&ana.portraits.medals);
        let ban = Some((Some(now() + 3600), BanReason::Scam));
        assert!(leo.portraits.medals.judge(pair.pair(), &evas, ban, now()));
        assert!(eva.follow_crew().units() == 0 && eva.gate.is_none());
        eva.hear_medals(&leo.portraits.medals);
        let _ = eva.follow_crew();
        let outcast = |app: &App| match app.gate.as_ref().map(|gate| &gate.step) {
            Some(Step::Banned(it)) => Some((**it).clone()),
            _ => None,
        };
        let it = outcast(&eva).expect("fora");
        assert!(it.why == BanReason::Scam && it.until.is_some() && !it.has_appealed);
        // Recorre uma vez. Sem conseguir enviar, pode tentar de novo.
        let paste = |text: &str| {
            let edit = text_editor::Edit::Paste(Arc::new(text.to_owned()));
            Message::Crew(CrewMessage::Write(text_editor::Action::Edit(edit)))
        };
        let _ = eva.update(Message::Crew(CrewMessage::Appeal));
        let _ = eva.update(paste("não fui eu"));
        let _ = eva.update(Message::Crew(CrewMessage::Send));
        assert!(outcast(&eva).unwrap().is_sending);
        let _ = eva.update(Message::Crew(CrewMessage::Sent(false)));
        assert!(outcast(&eva).is_some_and(|it| it.has_failed && it.text.is_some()));
        let _ = eva.update(Message::Crew(CrewMessage::Sent(true)));
        assert!(outcast(&eva).is_some_and(|it| it.has_appealed && it.text.is_none()));
        // Perdoada, a tela volta à escolha dos perfis.
        assert!(leo.portraits.medals.judge(pair.pair(), &evas, None, now()));
        let _ = eva.update(Message::Crew(CrewMessage::Read(leo.portraits.medals.justice())));
        assert!(matches!(eva.gate.as_ref().unwrap().step, Step::Choose));
        // Leo sai da equipe: a chave troca, e a dele não serve mais.
        let _ = ana.update(Message::Medal(MedalMessage::Take(
            leos,
            nekoyobu_network::Award { kind: STAFF, number: 1 },
        )));
        let next = ana.portraits.medals.crew().unwrap();
        assert!(next.at() > crew.at() && open(&leo, next).is_none() && open(&ana, next).is_some());
    }

    pub fn outcast(until: Option<u64>, text: Option<&str>, has_appealed: bool) -> Outcast {
        Outcast {
            me: Arc::new(Identity::from_seed(&[7; 32]).unwrap()),
            medals: Medals::default(),
            folder: None,
            at: 1,
            until,
            why: BanReason::Harassment,
            has_appealed,
            text: text.map(text_editor::Content::with_text),
            is_sending: false,
            has_failed: false,
        }
    }
}
