//! As insígnias: chegam pelos outros programas, ficam guardadas e seguem para quem não as conhece.
//! Só quem criou o programa as dá, com a chave que está no computador dele.

use std::path::PathBuf;

use nekoyobu_network::{Award, Medal, Medals, Mint, PublicKey};

use super::alerts::Topic;
use super::{App, now};
use crate::ui::medal::{Amount, badge};

/// O que só quem criou o programa pode pedir.
#[derive(Debug, Clone, Copy)]
pub enum MedalMessage {
    /// A próxima deste tipo vai para esta pessoa.
    Give(PublicKey, u8),
    Take(PublicKey, Award),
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
    medals.learn(all.iter().filter_map(|text| serde_json::from_str(text).ok()).collect());
    medals
}

impl App {
    pub(super) fn hear_medals(&mut self, medals: Vec<Medal>) {
        if self.portraits.medals.learn(medals) {
            self.spread_medals();
        }
    }

    /// Grava as que mudaram, e conta a todos com quem estou ligado.
    fn spread_medals(&mut self) {
        let medals = &self.portraits.medals;
        let texts = medals.list().into_iter().filter_map(|it| serde_json::to_string(&it).ok());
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
        let Some(mint) = &self.mint else { return };
        let (medals, now) = (&mut self.portraits.medals, now());
        let has_changed = match message {
            MedalMessage::Give(key, kind) => match badge(kind).map(|badge| badge.amount) {
                None => false,
                Some(Amount::Mine) => medals.assign(mint, key, kind, now),
                Some(Amount::Numbered(most)) => medals.give(mint, key, (kind, most), now).is_some(),
                Some(Amount::Any) => medals.give(mint, key, (kind, u16::MAX), now).is_some(),
            },
            MedalMessage::Take(key, award) => medals.take(mint, key, award, now),
        };
        if has_changed {
            self.spread_medals();
        } else if matches!(message, MedalMessage::Give(..)) {
            self.news = Topic::Trouble.tell(self.t().medals.none_left);
        }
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
            app.portraits.medals = Medals::under(mint.public());
        }
        let keys = [&ana, &leo].map(|app| app.identity.as_ref().unwrap().key());
        // Sem a chave, os botões nem aparecem, e o pedido não faz nada.
        let _ = leo.update(Message::Medal(MedalMessage::Give(keys[1], 0)));
        assert!(!leo.profile_of(keys[0]).gives && leo.portraits.medals.is_empty());
        ana.mint = Some(Arc::new(mint));
        assert!(ana.profile_of(keys[1]).gives);
        let _ = ana.update(Message::Medal(MedalMessage::Give(keys[0], 0)));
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
        let _ = ana.update(Message::Medal(MedalMessage::Give(keys[1], 1)));
        until([&mut ana, &mut leo], "a dele", |_, leo| of(leo, keys[1]) == [first]);
        assert_eq!(leo.settings.medals.len(), 2);
        assert_eq!(leo.profile_of(keys[1]).medals, [first]);
        let _ = ana.update(Message::Medal(MedalMessage::Take(keys[1], first)));
        until([&mut ana, &mut leo], "tirada", |_, leo| of(leo, keys[1]).is_empty());
        // De outra chave, as guardadas não valem ao abrir.
        assert!(saved(&leo.settings.medals).is_empty());
    }
}
