//! O que acompanha uma mensagem sem fazer parte do texto dela: a que ela responde e a enquete. Cada
//! um tem a própria assinatura, presa à da mensagem. Um programa ou servidor antigo só os ignora, e
//! o texto continua valendo.
//!
//! E o que o servidor guarda à parte: os votos, os sons do grupo e as denúncias.

use nekoyobu_protocol::{PublicKey, clean_text};
use serde::{Deserialize, Serialize};

use crate::{Key, Named, Sign};

/// O que uma mensagem procurada tem junto.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Sort {
    Picture,
    Link,
    /// Um arquivo que não é imagem.
    File,
}

/// O que se procura, além das palavras.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sieve {
    pub author: Option<PublicKey>,
    /// Chegada depois disto, em milésimos desde 1970.
    pub since: Option<u64>,
    pub sort: Option<Sort>,
    pub channel: Option<i64>,
    /// Só as mais antigas que esta.
    pub before: Option<i64>,
}

/// A mensagem que esta responde.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub to: i64,
    /// A assinatura dela: o servidor não consegue pôr outra no lugar.
    pub of: String,
    pub signature: String,
}

impl Reply {
    fn signed(&self, server: PublicKey, mine: &str) -> Vec<u8> {
        let content = serde_json::json!([server, mine, self.of]);
        format!("BandoLargo resposta 1\0{content}").into_bytes()
    }

    /// `mine` é a assinatura da mensagem que responde.
    pub fn write(me: &Key, (server, mine): (PublicKey, &str), to: i64, of: String) -> Self {
        let reply = Self { to, of, signature: String::new() };
        let signature = me.sign(&reply.signed(server, mine));
        Self { signature, ..reply }
    }

    pub fn is_from(&self, author: PublicKey, server: PublicKey, mine: &str) -> bool {
        Key::is_signed(author, &self.signed(server, mine), &self.signature)
    }
}

/// Uma pergunta com opções. A pergunta é o texto da mensagem.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Poll {
    pub question: String,
    pub options: Vec<String>,
    /// Dá para marcar mais de uma.
    pub many: bool,
    pub signature: String,
}

impl Poll {
    pub const MOST: usize = 10;
    pub const LONGEST: usize = 80;
    pub const LONGEST_QUESTION: usize = 200;

    fn signed(&self, server: PublicKey, mine: &str) -> Vec<u8> {
        let content = serde_json::json!([server, mine, self.question, self.options, self.many]);
        format!("BandoLargo enquete 1\0{content}").into_bytes()
    }

    /// Sem assinatura ainda. `None` sem pergunta ou com menos de duas opções diferentes.
    pub fn draft(question: &str, options: &[String], many: bool) -> Option<Self> {
        let line = |text: &str, most: usize| -> String {
            let words = clean_text(text).split_whitespace().collect::<Vec<_>>().join(" ");
            words.chars().take(most).collect::<String>().trim_end().to_owned()
        };
        let question = line(question, Self::LONGEST_QUESTION);
        let mut kept: Vec<String> = Vec::new();
        for option in options.iter().map(|it| line(it, Self::LONGEST)) {
            if !option.is_empty() && !kept.contains(&option) {
                kept.push(option);
            }
        }
        kept.truncate(Self::MOST);
        let is_ready = !question.is_empty() && kept.len() > 1;
        is_ready.then_some(Self { question, options: kept, many, signature: String::new() })
    }

    /// O texto da mensagem, para quem não conhece as enquetes.
    pub fn text(&self) -> String {
        let options = self.options.iter().enumerate();
        options.fold(self.question.clone(), |all, (at, it)| format!("{all}\n{}. {it}", at + 1))
    }

    #[must_use]
    pub fn sign(self, me: &Key, (server, mine): (PublicKey, &str)) -> Self {
        let signature = me.sign(&self.signed(server, mine));
        Self { signature, ..self }
    }

    pub fn is_from(&self, author: PublicKey, server: PublicKey, mine: &str) -> bool {
        Key::is_signed(author, &self.signed(server, mine), &self.signature)
    }

    /// Tem o formato que [`Self::draft`] dá.
    pub fn is_clean(&self) -> bool {
        let same = Self::draft(&self.question, &self.options, self.many);
        same.is_some_and(|it| it.question == self.question && it.options == self.options)
    }
}

/// Como está uma enquete.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tally {
    /// O que cada um marcou, pelo lugar da opção.
    pub votes: Vec<(PublicKey, Vec<u8>)>,
    pub closed: bool,
}

impl Tally {
    pub fn of(&self, who: PublicKey) -> &[u8] {
        self.votes.iter().find(|(key, _)| *key == who).map_or(&[], |(_, all)| all)
    }

    /// Quem marcou esta opção.
    pub fn who(&self, option: usize) -> impl Iterator<Item = PublicKey> {
        let has = move |all: &[u8]| all.iter().any(|it| usize::from(*it) == option);
        self.votes.iter().filter(move |(_, all)| has(all)).map(|(key, _)| *key)
    }
}

/// Quem reagiu a uma mensagem com um emoji.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reaction {
    pub emoji: String,
    pub who: Vec<PublicKey>,
}

impl Reaction {
    /// Emojis diferentes em uma mensagem.
    pub const MOST: usize = 20;

    /// Um emoji, e não uma palavra: nada que se leia, e curto.
    pub fn is_emoji(text: &str) -> bool {
        let is_symbol = |it: char| {
            !it.is_ascii() && !it.is_alphanumeric() && !it.is_whitespace() && !it.is_control()
        };
        (1..=8).contains(&text.chars().count()) && text.chars().all(is_symbol)
    }
}

/// Um grupo de canais na lista, com quantas salas de texto e de voz se quiser.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Category {
    pub id: i64,
    pub name: String,
    /// Os canais dela. A ordem entre eles é a de todos.
    #[serde(default)]
    pub rooms: Vec<Sign>,
}

impl Category {
    pub const MOST: usize = 30;
}

/// Todos os canais em uma ordem só. Os que `order` não conhece ficam depois do último do mesmo tipo:
/// sem ordem nenhuma, os de texto e depois os de voz.
pub fn line_up(
    order: &[Sign],
    texts: impl IntoIterator<Item = i64>,
    voices: impl IntoIterator<Item = i64>,
) -> Vec<Sign> {
    let texts: Vec<_> = texts.into_iter().map(Sign::Text).collect();
    let voices: Vec<_> = voices.into_iter().map(Sign::Voice).collect();
    let is_here = |room: &&Sign| texts.contains(room) || voices.contains(room);
    let mut all: Vec<_> = order.iter().filter(is_here).copied().collect();
    let is_text = |room: &Sign| matches!(room, Sign::Text(_));
    for room in texts.iter().chain(&voices) {
        if !all.contains(room) {
            let last = all.iter().rposition(|it| is_text(it) == is_text(room));
            let at = last.map_or(if is_text(room) { 0 } else { all.len() }, |last| last + 1);
            all.insert(at, *room);
        }
    }
    all
}

/// Põe um canal antes deste outro, ou no fim. `false` se um dos dois não existe.
pub fn move_room(all: &mut Vec<Sign>, room: Sign, before: Option<Sign>) -> bool {
    let is_known = |room: Sign| all.contains(&room);
    if !is_known(room) || !before.is_none_or(is_known) {
        return false;
    }
    if before != Some(room) {
        all.retain(|it| *it != room);
        let at = all.iter().position(|it| Some(*it) == before).unwrap_or(all.len());
        all.insert(at, room);
    }
    true
}

/// Um som do grupo. O dono os escolhe, e todos os tocam nas chamadas.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Sound {
    pub id: i64,
    pub name: String,
    /// O arquivo, no formato que o programa usa. Ver `nekoyobu_audio::Clip`.
    pub sha256: String,
}

impl Sound {
    /// Até a 0.28.2 eram 30: um servidor que já tenha mais fica com eles, e só não ganha outro.
    pub const MOST: usize = 9;
    /// Em bytes.
    pub const BIGGEST: u64 = 256 * 1024;
}

/// Uma denúncia para quem cuida do servidor. Fica o texto, nunca os arquivos.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Report {
    pub id: i64,
    /// Milésimos desde 1970.
    pub at: u64,
    pub by: Named,
    pub about: Named,
    pub place: String,
    /// Pode já ter sido apagada.
    pub message: i64,
    pub text: String,
    pub files: usize,
    pub reason: String,
}

impl Report {
    pub const LONGEST: usize = 500;
    /// Por quantos dias fica, se ninguém a encerrar.
    pub const DAYS: u64 = 180;
    /// De uma mesma pessoa, sem ninguém ter olhado.
    pub const MOST_EACH: usize = 20;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Com outra palavra aqui, as respostas e enquetes já escritas deixariam de valer.
    #[test]
    fn words_inside_the_math_never_change() {
        let server = PublicKey([1; 32]);
        let reply = Reply { to: 1, of: "a".into(), signature: String::new() };
        let poll = Poll {
            question: "q".into(),
            options: vec!["a".into(), "b".into()],
            many: false,
            signature: String::new(),
        };
        assert_eq!(
            brand::print(&[&reply.signed(server, "x"), &poll.signed(server, "x")]),
            0xe9cc_9017_1cee_b4d1
        );
    }

    #[test]
    fn a_poll_is_cleaned_and_reads_as_text() {
        let options = ["  sexta ", "sábado", "", "sábado", "dom\ningo"].map(str::to_owned);
        let poll = Poll::draft(" Que  dia? ", &options, false).unwrap();
        assert_eq!(poll.options, ["sexta", "sábado", "dom ingo"]);
        assert_eq!(poll.text(), "Que dia?\n1. sexta\n2. sábado\n3. dom ingo");
        assert!(poll.is_clean());
        assert!(!Poll { options: vec!["a".into(), " b".into()], ..poll }.is_clean());
        assert!(Poll::draft("", &options, false).is_none());
        assert!(Poll::draft("Só uma?", &options[..1], false).is_none());
    }

    #[test]
    fn what_goes_along_is_tied_to_its_message_and_author() {
        let (ana, eve) = (Key::from_seed([1; 32]).unwrap(), Key::from_seed([2; 32]).unwrap());
        let server = PublicKey([9; 32]);
        let reply = Reply::write(&ana, (server, "minha"), 7, "dela".into());
        assert!(reply.is_from(ana.public(), server, "minha"));
        assert!(!reply.is_from(ana.public(), server, "outra"));
        assert!(!reply.is_from(eve.public(), server, "minha"));
        assert!(!Reply { of: "trocada".into(), ..reply }.is_from(ana.public(), server, "minha"));
        let poll = Poll::draft("Vai?", &["sim".into(), "não".into()], true).unwrap();
        let poll = poll.sign(&ana, (server, "minha"));
        assert!(poll.is_from(ana.public(), server, "minha"));
        assert!(!Poll { many: false, ..poll }.is_from(ana.public(), server, "minha"));
    }

    #[test]
    fn a_tally_knows_who_chose_what() {
        let [a, b] = [1, 2].map(|it| PublicKey([it; 32]));
        let tally = Tally { votes: vec![(a, vec![0, 2]), (b, vec![2])], closed: false };
        assert_eq!(tally.of(a), [0, 2]);
        assert_eq!(tally.who(2).collect::<Vec<_>>(), [a, b]);
        assert_eq!((tally.who(1).count(), tally.of(PublicKey([3; 32])).len()), (0, 0));
    }

    #[test]
    fn texts_and_voices_share_one_order() {
        let (text, voice) = (Sign::Text, Sign::Voice);
        // Ninguém mexeu: os de texto e depois os de voz.
        let usual = [text(1), text(2), voice(1), voice(2)];
        assert_eq!(line_up(&[], [1, 2], [1, 2]), usual);
        let mut all = usual.to_vec();
        assert!(move_room(&mut all, voice(2), Some(text(2))));
        assert_eq!(all, [text(1), voice(2), text(2), voice(1)]);
        assert!(move_room(&mut all, text(1), None));
        assert_eq!(all, [voice(2), text(2), voice(1), text(1)]);
        assert!(move_room(&mut all, text(1), Some(text(1))), "antes de si, nada muda");
        assert!(
            !move_room(&mut all, text(9), None) && !move_room(&mut all, text(1), Some(voice(9)))
        );
        // Os novos ficam depois do último do mesmo tipo, e os apagados somem.
        let now = line_up(&all, [1, 3], [1, 2, 3]);
        assert_eq!(now, [voice(2), voice(1), voice(3), text(1), text(3)]);
        assert_eq!(line_up(&[voice(1)], [1], [1]), [text(1), voice(1)]);
    }
}
