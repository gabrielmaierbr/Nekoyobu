//! As insígnias: chegam pelos outros programas, ficam guardadas e seguem para quem não as conhece.
//! Só quem criou o programa as dá, com a chave que está no computador dele.

use std::path::PathBuf;

use std::time::{Duration, Instant};

use iced::Task;
use nekoyobu_network::{
    Award, CLERK, Clerk, Medals, Mint, PublicKey, STAFF, Tidings, ask_medal, code, send_medal,
};

use super::alerts::Topic;
use super::{App, Message, in_background, now};
use crate::ui::medal::{Amount, FIRSTS, badge};

/// O que só quem criou o programa pode pedir.
#[derive(Debug, Clone)]
pub enum MedalMessage {
    /// A que se está dando, na página delas.
    Choose(u8),
    /// O nome ou o ID de quem se procura.
    Seek(String),
    /// A próxima deste tipo vai para quem tem este ID.
    Give(String, u8),
    Take(String, Award),
    /// Mostrar, ou não, a deste tipo no meu perfil.
    Show(u8, bool),
    /// Dar as dos primeiros a quem pedir, ou só uma por uma.
    Auto(bool),
    /// Quem pediu a dele, pelos pontos de encontro.
    Asked(Vec<PublicKey>),
}

/// De quanto em quanto tempo quem as dá recolhe os pedidos, e quantas saem sozinhas por dia: uma pessoa
/// só, com muitas contas, não leva todas de uma vez.
const GATHER: Duration = Duration::from_secs(2 * 60);
const PER_DAY: usize = 10;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);
/// Quem pede espera o programa se acomodar, e desiste depois de tantas vezes.
const SETTLE: Duration = Duration::from_secs(40);
const MOST_ASKS: u8 = 10;

/// O vaivém dos pedidos.
#[derive(Debug)]
pub struct Claims {
    /// Quando recolher, ou pedir, de novo.
    next: Instant,
    is_busy: bool,
    /// Quando cada uma saiu sozinha.
    given: Vec<Instant>,
}

impl Default for Claims {
    fn default() -> Self {
        Self { next: Instant::now() + SETTLE, is_busy: false, given: Vec::new() }
    }
}

/// A chave que as assina, se este é o computador de quem criou o programa. Fica fora do projeto e da
/// pasta do programa, junto da que assina os lançamentos.
pub fn mint() -> Option<Mint> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let file = std::fs::read(PathBuf::from(home).join(".bandolargo").join("medals.key")).ok()?;
    Mint::read(&file).filter(|mint| Medals::default().is_mint(mint))
}

/// Como ficam salvas.
pub fn written(medals: &Medals) -> Vec<String> {
    medals.tidings().iter().filter_map(|it| serde_json::to_string(it).ok()).collect()
}

/// As guardadas. As que não valem ficam de fora.
pub fn saved(all: &[String]) -> Medals {
    let mut medals = Medals::default();
    for news in all.iter().filter_map(|text| serde_json::from_str(text).ok()) {
        medals.learn(news);
    }
    medals
}

impl App {
    pub(super) fn hear_medals(&mut self, medals: &Medals) {
        self.learn_medals(|mine| mine.join(medals));
    }

    /// Uma resposta ao meu pedido.
    pub(super) fn hear_news(&mut self, news: Tidings) {
        self.learn_medals(|mine| mine.learn(news));
    }

    /// Conta a mim as que são minhas, e novas.
    fn learn_medals(&mut self, learn: impl FnOnce(&mut Medals) -> bool) {
        let me = self.identity.as_ref().map(|it| it.key());
        let mine = |app: &Self| me.map(|me| app.portraits.medals.of(me)).unwrap_or_default();
        let before = mine(self);
        let crew = self.portraits.medals.crew().cloned();
        if !learn(&mut self.portraits.medals) {
            return;
        }
        if let Some(old) = crew.filter(|old| self.portraits.medals.crew() != Some(old)) {
            self.bureau.leave_crew(old);
        }
        let new = mine(self).into_iter().find(|it| !before.contains(it));
        if let Some((new, badge)) = new.and_then(|it| Some((it, badge(it.kind)?))) {
            let t = self.t();
            self.news = Topic::Done.tell((t.medals.won)(&badge.words(t, new.number)));
        }
        if mine(self) != before {
            self.computers.list.touch();
        }
        self.spread_medals();
    }

    /// Ainda há das dos primeiros, e quem as dá deixou que saiam sozinhas.
    fn has_first(&self) -> bool {
        self.next_first().is_some()
    }

    /// A dos primeiros que está saindo agora, e os números dela.
    fn next_first(&self) -> Option<(u8, std::ops::RangeInclusive<u16>)> {
        FIRSTS.iter().find_map(|kind| {
            let amount = badge(*kind)?.amount;
            let Amount::Numbered(from, to) = amount else { return None };
            let is_left = self.portraits.medals.given(*kind) < amount.most();
            is_left.then_some((*kind, from..=to))
        })
    }

    /// A que esta pessoa já tem.
    fn first_of(&self, id: &str) -> Option<u8> {
        let all = self.portraits.medals.of_id(id);
        all.iter().map(|it| it.kind).find(|kind| FIRSTS.contains(kind))
    }

    /// Pede a minha, uma vez por dia, até ela chegar. No computador de quem as dá, recolhe os pedidos.
    pub(super) fn follow_claims(&mut self) -> Task<Message> {
        if cfg!(test) || self.medal_claims.is_busy || Instant::now() < self.medal_claims.next {
            return Task::none();
        }
        let servers = self.servers.clone();
        if let Some(mint) = self.mint.clone() {
            self.medal_claims.next = Instant::now() + GATHER;
            if self.settings.gives_by_hand || !self.has_first() {
                return Task::none();
            }
            self.medal_claims.is_busy = true;
            let gather =
                move || Clerk::new(&mint).map(|it| it.gather(&servers)).unwrap_or_default();
            return in_background(gather)
                .map(|all| Message::Medal(MedalMessage::Asked(all.unwrap_or_default())));
        }
        self.medal_claims.next = Instant::now() + DAY;
        // A resposta chega pela porta dos amigos: sem ela, não adianta pedir.
        let (Some(me), Some(_), true) = (&self.identity, &self.circle.desk, self.gate.is_none())
        else {
            self.medal_claims.next = Instant::now() + SETTLE;
            return Task::none();
        };
        let has_mine =
            self.portraits.medals.of(me.key()).iter().any(|it| FIRSTS.contains(&it.kind));
        if has_mine || !self.has_first() || self.settings.medal_asks >= MOST_ASKS {
            return Task::none();
        }
        let (me, Ok(clerk)) = (me.clone(), CLERK.parse()) else { return Task::none() };
        self.settings.medal_asks += 1;
        self.persist();
        in_background(move || ask_medal(&servers, &me, clerk)).discard()
    }

    /// Dá a próxima a cada um que pediu, e manda a insígnia.
    fn answer_claims(&mut self, asked: Vec<PublicKey>) -> Task<Message> {
        self.medal_claims.is_busy = false;
        let Some(mint) = self.mint.clone().filter(|_| !self.settings.gives_by_hand) else {
            return Task::none();
        };
        let mut answers = Vec::new();
        for key in asked {
            if self.blocked.iter().any(|(blocked, _)| *blocked == key) {
                continue;
            }
            let id = code(key);
            if self.first_of(&id).is_none() {
                self.medal_claims.given.retain(|at| at.elapsed() < DAY);
                // De quem foi tirada, não volta sozinha.
                let was_taken = self.settings.decorated.contains(&id);
                if was_taken || self.medal_claims.given.len() >= PER_DAY {
                    continue;
                }
                let Some(first) = self.next_first() else { break };
                if self.portraits.medals.give(&mint, &id, first, now()).is_none() {
                    break;
                }
                self.medal_claims.given.push(Instant::now());
                self.settings.decorated.push(id.clone());
            }
            let news = self.first_of(&id);
            let news = news.and_then(|kind| self.portraits.medals.told_to(&id, kind));
            answers.extend(news.map(|news| (id, news)));
        }
        if answers.is_empty() {
            return Task::none();
        }
        self.spread_medals();
        let servers = self.servers.clone();
        in_background(move || {
            for (id, news) in answers {
                send_medal(&servers, &id, &news);
            }
        })
        .discard()
    }

    /// Grava as que mudaram, e conta a todos com quem estou ligado.
    pub(super) fn spread_medals(&mut self) {
        let medals = &self.portraits.medals;
        self.settings.medals = written(medals);
        if let Some(desk) = &self.circle.desk {
            desk.set_medals(medals);
        }
        let friends = self.circle.lives.values().filter_map(|live| live.link.as_ref());
        friends.for_each(|(_, room)| room.set_medals(medals));
        self.with_room(|room| room.set_medals(medals));
        for live in &mut self.hubs.lives {
            live.tell_justice(&self.portraits.medals);
        }
        self.persist();
    }

    pub(super) fn medal(&mut self, message: MedalMessage) -> Task<Message> {
        match message {
            MedalMessage::Asked(all) => return self.answer_claims(all),
            MedalMessage::Auto(on) => {
                self.settings.gives_by_hand = !on;
                self.medal_claims.next = Instant::now();
                self.persist();
            }
            MedalMessage::Show(kind, on) => self.show_medal(kind, on),
            other => self.change_medal(other),
        }
        Task::none()
    }

    /// A insígnia continua minha: só deixa de aparecer.
    fn show_medal(&mut self, kind: u8, on: bool) {
        let Some(me) = self.identity.clone() else { return };
        let medals = &mut self.portraits.medals;
        let mut hides = medals.hidden(me.key()).to_vec();
        hides.retain(|it| *it != kind);
        if !on {
            hides.push(kind);
        }
        if me.hide_medals(medals, hides, now()) {
            self.computers.list.touch();
            self.spread_medals();
        }
    }

    fn change_medal(&mut self, message: MedalMessage) {
        let (id, kind) = match message {
            MedalMessage::Choose(kind) => return self.seeking.badge = kind,
            MedalMessage::Seek(text) => return self.seeking.holder = text,
            MedalMessage::Auto(_) | MedalMessage::Asked(_) | MedalMessage::Show(..) => return,
            MedalMessage::Give(id, kind) => (id, kind),
            MedalMessage::Take(id, award) => {
                let Some(mint) = &self.mint else { return };
                if self.portraits.medals.take(mint, &id, award, now()) {
                    if award.kind == STAFF {
                        self.form_crew();
                    }
                    self.computers.list.touch();
                    self.spread_medals();
                }
                return;
            }
        };
        let (Some(mint), Some(badge)) = (&self.mint, badge(kind)) else { return };
        // A chave da equipe vai trancada para cada um: é preciso conhecer a caixa da pessoa.
        if kind == STAFF && !self.can_join_crew(&id) {
            self.news = Topic::Trouble.tell(self.t().medals.staff_friends);
            return;
        }
        let (medals, now) = (&mut self.portraits.medals, now());
        let is_given = match badge.amount {
            Amount::Mine => medals.assign(mint, &id, kind, now),
            Amount::Numbered(from, to) => medals.give(mint, &id, (kind, from..=to), now).is_some(),
            Amount::Any => medals.give(mint, &id, (kind, 1..=u16::MAX), now).is_some(),
        };
        if !is_given {
            self.news = Topic::Trouble.tell(self.t().medals.none_left);
            return;
        }
        // O bilhete só leva um resumo do ID. Para poder tirar depois, este computador se lembra.
        if !self.settings.decorated.contains(&id) {
            self.settings.decorated.push(id);
        }
        if kind == STAFF {
            self.form_crew();
        }
        // Pode ser para mim.
        self.computers.list.touch();
        self.spread_medals();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{app, call, until};
    use super::super::*;
    use super::*;

    /// Dada na chamada, chega à pessoa e a quem está com ela, e continua depois de fechar o programa.
    #[test]
    fn a_medal_reaches_everyone_and_stays() {
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let mint = Mint::random().unwrap();
        for app in [&mut ana, &mut leo] {
            app.portraits.medals = Medals::trusting(&mint);
        }
        let keys = [&ana, &leo].map(|app| app.identity.as_ref().unwrap().key());
        let ids = keys.map(nekoyobu_network::code);
        // Sem a chave, os botões nem aparecem, e o pedido não faz nada.
        let _ = leo.update(Message::Medal(MedalMessage::Give(ids[1].clone(), 0)));
        assert!(leo.portraits.medals.of(keys[1]).is_empty());
        ana.mint = Some(Arc::new(mint));
        let _ = ana.update(Message::Medal(MedalMessage::Give(ids[0].clone(), 0)));
        let _ = ana.update(Message::PrepareRoom);
        let _ = ana.update(Message::Enter);
        until([&mut ana, &mut leo], "convite", |ana, _| call(ana).snapshot.invite.is_some());
        let invite = call(&ana).snapshot.invite.clone().unwrap().to_string();
        let _ = leo.update(Message::Pasted(Some(invite)));
        let _ = leo.update(Message::PrepareJoin);
        let _ = leo.update(Message::Enter);
        // A que já existia vai na chegada.
        let of = |app: &App, key| app.portraits.medals.of(key);
        until([&mut ana, &mut leo], "a de quem criou", |_, leo| {
            of(leo, keys[0]) == [Award::only(0)]
        });
        // E a nova, na hora.
        let first = Award { kind: 1, number: 1 };
        let _ = ana.update(Message::Medal(MedalMessage::Give(ids[1].clone(), 1)));
        until([&mut ana, &mut leo], "a dele", |_, leo| of(leo, keys[1]) == [first]);
        assert_eq!(leo.settings.medals.len(), 2);
        // Só quem as dá se lembra de para quem foram.
        assert!(ana.settings.decorated == ids && leo.settings.decorated.is_empty());
        assert_eq!(leo.profile_of(keys[1]).medals, [first]);
        // Leo a esconde: some do perfil dele para todos, e continua dele.
        let _ = leo.update(Message::Medal(MedalMessage::Show(1, false)));
        assert!(leo.profile_of(keys[1]).medals.is_empty() && of(&leo, keys[1]) == [first]);
        until([&mut ana, &mut leo], "escondida", |ana, _| {
            ana.profile_of(keys[1]).medals.is_empty() && of(ana, keys[1]) == [first]
        });
        let _ = leo.update(Message::Medal(MedalMessage::Show(1, true)));
        until([&mut ana, &mut leo], "de volta", |ana, _| ana.profile_of(keys[1]).medals == [first]);
        let _ = ana.update(Message::Medal(MedalMessage::Take(ids[1].clone(), first)));
        until([&mut ana, &mut leo], "tirada", |_, leo| of(leo, keys[1]).is_empty());
        // De outra chave, as guardadas não valem ao abrir: ficam só as que vêm com o programa.
        assert_eq!(saved(&leo.settings.medals), Medals::default());
    }

    /// Quem entra pede a dele, e quem as dá responde a cada um, sem repetir nem devolver a tirada.
    #[test]
    fn whoever_joins_gets_one_of_the_first() {
        const FIRST: u8 = FIRSTS[0];
        let (mut ana, mut leo) = (app("Ana"), app("Leo"));
        let mint = Arc::new(Mint::random().unwrap());
        for app in [&mut ana, &mut leo] {
            app.portraits.medals = Medals::trusting(&mint);
        }
        ana.mint = Some(mint.clone());
        let clerk = Clerk::new(&mint).unwrap();
        let key = leo.identity.as_ref().unwrap().key();
        let _ = leo.update(Message::Friends(FriendsMessage::Enable(true)));
        until([&mut ana, &mut leo], "a porta do Leo", |_, leo| leo.circle.desk.is_some());
        assert!(ask_medal(&leo.servers, leo.identity.as_ref().unwrap(), clerk.public()));
        let mut others = clerk.gather(&ana.servers);
        assert!(others.contains(&key) && clerk.gather(&ana.servers).is_empty(), "já recolhido");
        others.retain(|it| *it == key);
        let _ = ana.update(Message::Medal(MedalMessage::Asked(others.clone())));
        let first = Award { kind: FIRST, number: 1 };
        assert_eq!(ana.portraits.medals.of(key), [first]);
        // Sem amigos nem salas em comum, a resposta vai pelo ponto de encontro.
        let news = ana.portraits.medals.told_to(&code(key), FIRST).unwrap();
        assert!(send_medal(&ana.servers, &code(key), &news));
        until([&mut ana, &mut leo], "a insígnia", |_, leo| {
            leo.portraits.medals.of(key) == [first]
        });
        assert!(leo.news.is_some());
        // Pedir de novo não dá outra, e a tirada não volta sozinha.
        let _ = ana.update(Message::Medal(MedalMessage::Asked(others.clone())));
        assert_eq!(ana.portraits.medals.given(FIRST), 1);
        let _ = ana.update(Message::Medal(MedalMessage::Take(code(key), first)));
        let _ = ana.update(Message::Medal(MedalMessage::Asked(others)));
        assert_eq!(ana.portraits.medals.given(FIRST), 0);
        // Em um dia, só algumas saem sozinhas. Desligado, nenhuma.
        let crowd = |from: u8| (from..from + 15).map(|it| PublicKey([it; 32])).collect::<Vec<_>>();
        let _ = ana.update(Message::Medal(MedalMessage::Asked(crowd(1))));
        assert_eq!(ana.portraits.medals.given(FIRST), PER_DAY - 1);
        let _ = ana.update(Message::Medal(MedalMessage::Auto(false)));
        ana.medal_claims.given.clear();
        let _ = ana.update(Message::Medal(MedalMessage::Asked(crowd(50))));
        assert_eq!(ana.portraits.medals.given(FIRST), PER_DAY - 1);
    }

    /// Quem chega em 51º ganha a dos primeiros 100, e em 101º, a dos primeiros 500. Uma por pessoa.
    #[test]
    fn the_next_badge_starts_when_the_last_one_ends() {
        let mut ana = app("Ana");
        let mint = Arc::new(Mint::random().unwrap());
        ana.portraits.medals = Medals::trusting(&mint);
        ana.mint = Some(mint.clone());
        let mut arrive = |at: u16| {
            let mut key = [7; 32];
            key[..2].copy_from_slice(&at.to_be_bytes());
            let key = PublicKey(key);
            ana.medal_claims.given.clear();
            let _ = ana.update(Message::Medal(MedalMessage::Asked(vec![key])));
            ana.portraits.medals.of(key).to_vec()
        };
        for at in 1..=502 {
            let award = match at {
                1..=50 => vec![Award { kind: 1, number: at }],
                51..=100 => vec![Award { kind: 9, number: at }],
                101..=500 => vec![Award { kind: 10, number: at }],
                _ => Vec::new(),
            };
            assert_eq!(arrive(at), award, "{at}");
        }
        assert_eq!(arrive(60).len(), 1, "pedir de novo não dá outra");
    }
}
