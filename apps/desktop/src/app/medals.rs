//! As insígnias: chegam pelos outros programas, ficam guardadas e seguem para quem não as conhece.
//! Só quem criou o programa as dá, com a chave que está no computador dele.

use std::path::PathBuf;

use nekoyobu_network::{Award, Medals, Mint};

use super::alerts::Topic;
use super::{App, now};
use crate::ui::medal::{Amount, badge};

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
}

/// A chave que as assina, se este é o computador de quem criou o programa. Fica fora do projeto e da
/// pasta do programa, junto da que assina os lançamentos.
pub fn mint() -> Option<Mint> {
    let home = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME"))?;
    let file = std::fs::read(PathBuf::from(home).join(".bandolargo").join("medals.key")).ok()?;
    Mint::read(&file).filter(|mint| Medals::default().is_mint(mint))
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
        if self.portraits.medals.join(medals) {
            self.spread_medals();
        }
    }

    /// Grava as que mudaram, e conta a todos com quem estou ligado.
    fn spread_medals(&mut self) {
        let medals = &self.portraits.medals;
        let texts = medals.tidings().into_iter().filter_map(|it| serde_json::to_string(&it).ok());
        self.settings.medals = texts.collect();
        if let Some(desk) = &self.circle.desk {
            desk.set_medals(medals);
        }
        let friends = self.circle.lives.values().filter_map(|live| live.link.as_ref());
        friends.for_each(|(_, room)| room.set_medals(medals));
        self.with_room(|room| room.set_medals(medals));
        self.persist();
    }

    pub(super) fn medal(&mut self, message: MedalMessage) {
        let (id, kind) = match message {
            MedalMessage::Choose(kind) => return self.seeking.badge = kind,
            MedalMessage::Seek(text) => return self.seeking.holder = text,
            MedalMessage::Give(id, kind) => (id, kind),
            MedalMessage::Take(id, award) => {
                let Some(mint) = &self.mint else { return };
                if self.portraits.medals.take(mint, &id, award, now()) {
                    self.spread_medals();
                }
                return;
            }
        };
        let (Some(mint), Some(badge)) = (&self.mint, badge(kind)) else { return };
        let (medals, now) = (&mut self.portraits.medals, now());
        let is_given = match badge.amount {
            Amount::Mine => medals.assign(mint, &id, kind, now),
            Amount::Numbered(most) => medals.give(mint, &id, (kind, most), now).is_some(),
            Amount::Any => medals.give(mint, &id, (kind, u16::MAX), now).is_some(),
        };
        if !is_given {
            self.news = Topic::Trouble.tell(self.t().medals.none_left);
            return;
        }
        // O bilhete só leva um resumo do ID. Para poder tirar depois, este computador se lembra.
        if !self.settings.decorated.contains(&id) {
            self.settings.decorated.push(id);
        }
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
        assert!(!leo.profile_of(keys[0]).gives);
        assert!(leo.portraits.medals.of(keys[1]).is_empty());
        ana.mint = Some(Arc::new(mint));
        assert!(ana.profile_of(keys[1]).gives);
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
        let _ = ana.update(Message::Medal(MedalMessage::Take(ids[1].clone(), first)));
        until([&mut ana, &mut leo], "tirada", |_, leo| of(leo, keys[1]).is_empty());
        // De outra chave, as guardadas não valem ao abrir: ficam só as que vêm com o programa.
        assert_eq!(saved(&leo.settings.medals), Medals::default());
    }
}
