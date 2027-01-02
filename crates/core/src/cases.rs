//! Denúncias à equipe do Nekoyobu: o que vai, como é lido, e o registro do que a equipe fez com cada uma.
//!
//! Cada mensagem leva a assinatura de quem a escreveu, e o que vem de um servidor leva também a dele. Cada passo da
//! equipe é assinado por quem o deu: dá para conferir quem baniu, quando e por quê, e ninguém assina por outro.

use std::collections::BTreeMap;

use nekoyobu_hub::{Evidence, Named, Scene};
use nekoyobu_network::{
    BanReason, CREW_BOARD, Content, Crew, CrewKey, Found, Identity, Medals, Paper, Proof,
    PublicKey, Tidings, Vault, code, is_step, new_code, read_board, send_paper, sign_step,
};
use nekoyobu_storage::Filed;
use serde::{Deserialize, Serialize};

use crate::journal::{CallLog, What, Who};

/// O que se denuncia.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Dossier {
    pub about: Named,
    pub reason: String,
    pub body: Body,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Body {
    /// De um servidor, que juntou o que foi dito em volta.
    Server(Evidence),
    /// De uma conversa particular ou de uma sala, do registro de quem denuncia. Nunca com o endereço de ninguém.
    Talk(Vec<Line>),
}

/// Uma linha de uma conversa.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Line {
    /// Milésimos desde 1970.
    pub at: u64,
    pub who: Option<PublicKey>,
    pub name: String,
    pub text: String,
    pub is_marked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proof: Option<Box<Proof>>,
}

impl Line {
    /// Foi esta pessoa que escreveu isto.
    fn is_proven(&self) -> bool {
        self.proof.as_ref().is_some_and(|it| {
            let says = match &it.statement.content {
                Content::Text(text) => *text == self.text,
                Content::File { name, .. } => *name == self.text,
            };
            says && Some(it.key) == self.who && it.is_valid()
        })
    }
}

/// O que a equipe lê.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub at: u64,
    pub who: Option<PublicKey>,
    pub name: String,
    pub text: String,
    pub is_marked: bool,
    /// A assinatura confere.
    pub is_proven: bool,
}

/// Uma denúncia aberta e conferida.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Opened {
    pub about: Named,
    pub reason: String,
    /// O servidor e o canal. `None` em uma conversa particular.
    pub place: Option<String>,
    /// Ainda falta o que foi dito depois.
    pub is_partial: bool,
    pub lines: Vec<Seen>,
}

/// O que cabe de uma conversa, em linhas e em bytes.
const MOST: usize = 400;
const MOST_BYTES: usize = 200_000;

impl Dossier {
    /// Desta chamada do registro: as marcadas, pela posição em [`CallLog::entries`], e uma hora em volta de cada uma.
    pub fn of_talk(log: &CallLog, about: &Who, marked: &[usize], reason: &str) -> Option<Self> {
        let times: Vec<_> =
            marked.iter().filter_map(|at| log.entries.get(*at)).map(|it| it.at).collect();
        let far = |at: u64| times.iter().map(|it| it.abs_diff(at)).min().unwrap_or(u64::MAX);
        let proof_of_file = |who: &Who, number: u32| {
            log.entries.iter().find_map(|it| match &it.what {
                What::Proven(proof)
                    if Some(proof.key) == who.key && proof.statement.number == number =>
                {
                    Some(proof.clone())
                }
                _ => None,
            })
        };
        let lines = log.entries.iter().enumerate().filter(|(_, it)| far(it.at) <= Scene::AROUND);
        let lines = lines.filter_map(|(index, entry)| {
            let (who, to, text, proof) = match &entry.what {
                What::Said { who, to, text, proof } => (who, to, text, proof.clone()),
                What::File { who, to, number, name, .. } => {
                    (who, to, name, proof_of_file(who, *number))
                }
                _ => return None,
            };
            // Um recado só entre outras pessoas não tem a ver com isto.
            let belongs = to.as_ref().is_none_or(|to| who.is(about) || to.is(about));
            belongs.then(|| Line {
                at: entry.at,
                who: who.key,
                name: who.name.clone(),
                text: text.clone(),
                is_marked: marked.contains(&index),
                proof,
            })
        });
        let mut lines: Vec<_> = lines.collect();
        if lines.iter().all(|it| !it.is_marked) {
            return None;
        }
        lines.sort_by_key(|it| (!it.is_marked, far(it.at)));
        let mut bytes = 0;
        let fits = lines.iter().take(MOST).take_while(|it| {
            bytes += serde_json::to_string(it).map_or(0, |it| it.len());
            bytes <= MOST_BYTES
        });
        let count = fits.count().max(1);
        lines.truncate(count);
        lines.sort_by_key(|it| it.at);
        let about = Named { key: about.key?, name: about.name.clone() };
        Some(Self { about, reason: reason.to_owned(), body: Body::Talk(lines) })
    }

    /// Do que um servidor juntou a meu pedido.
    pub fn of_server(evidence: Evidence) -> Option<Self> {
        let Scene { about, reason, .. } = evidence.open()?;
        Some(Self { about, reason, body: Body::Server(evidence) })
    }

    /// Confere tudo. `from`: quem a mandou, já provado. `None` se foi mexida, ou se é de outra pessoa.
    pub fn open(self, from: PublicKey) -> Option<Opened> {
        let Self { about, reason, body } = self;
        let evidence = match body {
            Body::Server(evidence) => evidence,
            Body::Talk(lines) => {
                let lines = lines.into_iter().map(|it| Seen {
                    is_proven: it.is_proven(),
                    at: it.at,
                    who: it.who,
                    name: it.name,
                    text: it.text,
                    is_marked: it.is_marked,
                });
                let (place, lines) = (None, lines.collect());
                return Some(Opened { about, reason, place, is_partial: false, lines });
            }
        };
        let scene = evidence.open().filter(|it| it.by.key == from)?;
        let lines = scene.said.iter().map(|it| {
            let mut text = it.post.text.clone();
            // O que era, e o que passou a ser.
            if let Some(edit) = &it.edit {
                text = format!("{text}\n→ {}", edit.text);
            }
            for file in &it.post.files {
                text = format!("{text}\n{}", file.name);
            }
            Seen {
                at: it.post.at,
                who: Some(it.author),
                name: it.name.clone(),
                text: text.trim().to_owned(),
                is_marked: scene.marked.contains(&it.id),
                is_proven: Scene::is_proven(it, evidence.server),
            }
        });
        Some(Opened {
            lines: lines.collect(),
            about: scene.about,
            reason: scene.reason,
            place: Some(format!("{} · {}", scene.server, scene.place)),
            is_partial: !scene.is_whole,
        })
    }

    fn keep(&self, servers: &[String], code: &str, now: u64) -> bool {
        let content = serde_json::to_vec(self).ok();
        let Some((vault, content)) = Vault::of(code).zip(content) else { return false };
        vault.pack([content], now).is_some_and(|sealed| vault.keep(servers, &sealed))
    }

    /// Lacra e manda à equipe. Devolve o código do cofre, para completar depois. Demora: chame fora da janela.
    /// `now` em segundos desde 1970, aqui e abaixo.
    pub fn send(&self, servers: &[String], me: &Identity, crew: &Crew, now: u64) -> Option<String> {
        let code = new_code()?;
        let is_kept = self.keep(servers, &code, now);
        let paper = Paper::Report { code: code.clone() };
        (is_kept && send_paper(servers, me, crew, &paper)).then_some(code)
    }

    /// Troca a que mandei por esta, mais completa.
    pub fn complete(&self, servers: &[String], code: &str, now: u64) -> bool {
        self.keep(servers, code, now)
    }

    /// A que está no cofre deste código.
    pub fn find(servers: &[String], code: &str) -> Option<Self> {
        match Vault::of(code)?.find(servers) {
            Found::Here(content) => serde_json::from_slice(&content).ok(),
            Found::Nothing | Found::Unreachable => None,
        }
    }
}

/// Lê o aviso de quem criou o programa, e o mural da equipe que ele disser. Demora: chame fora da janela.
pub fn look(servers: &[String], mut medals: Medals) -> Vec<Tidings> {
    let mut all = read_board(servers, CREW_BOARD);
    for news in all.clone() {
        medals.learn(news);
    }
    if let Some(crew) = medals.crew().filter(|crew| !crew.board().is_empty()) {
        all.extend(read_board(servers, crew.board()));
    }
    all
}

/// O que fazer com o contexto que um servidor juntou a meu pedido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Errand {
    /// Mandar à equipe.
    Send(Filed, Dossier),
    /// Trocar a que já foi por esta, completa.
    Complete(Filed, Dossier),
}

/// Anota a denúncia na fila, se é nova. `None` se não há nada a fazer, ou se não é minha.
pub fn weigh(
    filed: &mut Vec<Filed>,
    me: PublicKey,
    (server, id): (PublicKey, i64),
    evidence: Evidence,
) -> Option<Errand> {
    let scene = evidence.open().filter(|it| evidence.server == server && it.by.key == me)?;
    let new = Filed {
        server: server.to_string(),
        case: id,
        code: String::new(),
        until: scene.until / 1000,
    };
    let dossier = Dossier::of_server(evidence)?;
    let Some(known) = filed.iter().find(|it| it.is(&new)) else {
        filed.push(new.clone());
        return Some(Errand::Send(new, dossier));
    };
    if known.code.is_empty() {
        return Some(Errand::Send(known.clone(), dossier));
    }
    scene.is_whole.then(|| Errand::Complete(known.clone(), dossier))
}

/// As que ainda pedem algo ao servidor delas. As que esperaram demais saem da fila. `now` em segundos desde 1970.
pub fn waiting(filed: &mut Vec<Filed>, now: u64) -> Vec<Filed> {
    const PATIENCE: u64 = 20 * 24 * 60 * 60;
    filed.retain(|it| now < it.until.saturating_add(PATIENCE));
    filed.iter().filter(|it| it.code.is_empty() || it.until < now).cloned().collect()
}

/// Saiu, com este código. Se já estava completa, não há mais o que esperar na próxima volta.
pub fn sent(filed: &mut [Filed], which: &Filed, code: String) {
    if let Some(mine) = filed.iter_mut().find(|it| it.is(which)) {
        mine.code = code;
    }
}

/// Um passo do registro da equipe.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    /// Chegou: o código do cofre, e quem denunciou.
    Filed {
        code: String,
        from: PublicKey,
    },
    /// Alguém recorreu do banimento desta hora.
    Appealed {
        from: PublicKey,
        ban: u64,
        text: String,
    },
    /// Encerrado sem banir ninguém, ou com o banimento mantido.
    Closed,
    Banned {
        id: String,
        name: String,
        until: Option<u64>,
        why: BanReason,
    },
    /// A equipe voltou atrás.
    Pardoned {
        id: String,
        name: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    /// De qual caso.
    pub case: String,
    /// Segundos desde 1970.
    pub at: u64,
    pub by: PublicKey,
    /// Como se chamava quem o deu.
    pub name: String,
    pub act: Act,
    signature: String,
}

impl Step {
    fn words(case: &str, at: u64, name: &str, act: &Act) -> Option<Vec<u8>> {
        serde_json::to_vec(&(case, at, name, act)).ok()
    }

    pub fn new(me: &Identity, name: &str, case: &str, at: u64, act: Act) -> Option<Self> {
        let signature = sign_step(me, &Self::words(case, at, name, &act)?);
        let (case, name) = (case.to_owned(), name.to_owned());
        Some(Self { case, at, by: me.key(), name, act, signature })
    }

    fn is_signed(&self) -> bool {
        let words = Self::words(&self.case, self.at, &self.name, &self.act);
        words.is_some_and(|words| is_step(self.by, &words, &self.signature))
    }

    /// O mesmo papel, recolhido por duas pessoas.
    fn is_arrival(&self) -> bool {
        matches!(self.act, Act::Filed { .. } | Act::Appealed { .. })
    }
}

/// O registro: só cresce. Cada um da equipe tem uma cópia, e há uma lacrada nos pontos de encontro.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ledger(Vec<Step>);

/// Um caso, pelo que o registro diz.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case<'a> {
    pub key: &'a str,
    pub arrival: &'a Step,
    /// O que a equipe fez, do mais velho ao mais novo.
    pub steps: Vec<&'a Step>,
}

impl Case<'_> {
    pub fn is_open(&self) -> bool {
        self.steps.is_empty()
    }
}

impl Ledger {
    /// Quantos passos ficam. Os mais velhos saem primeiro.
    const MOST: usize = 1200;

    pub fn read(text: &str) -> Self {
        let mut ledger = Self::default();
        ledger.join(serde_json::from_str::<Vec<Step>>(text).unwrap_or_default());
        ledger
    }

    pub fn written(&self) -> String {
        serde_json::to_string(&self.0).unwrap_or_default()
    }

    pub fn steps(&self) -> &[Step] {
        &self.0
    }

    /// Junta os que não conheço e que têm a assinatura certa. Devolve se algum era novo.
    pub fn join(&mut self, more: impl IntoIterator<Item = Step>) -> bool {
        let mut has_new = false;
        for step in more {
            let same = |it: &Step| {
                it.signature == step.signature
                    || (step.is_arrival() && it.is_arrival() && it.case == step.case)
            };
            if !self.0.iter().any(same) && step.is_signed() {
                self.0.push(step);
                has_new = true;
            }
        }
        self.0.sort_by_key(|it| it.at);
        let extra = self.0.len().saturating_sub(Self::MOST);
        self.0.drain(..extra);
        has_new
    }

    /// Os casos, do mais novo ao mais velho.
    pub fn cases(&self) -> Vec<Case<'_>> {
        let mut all: BTreeMap<&str, Case<'_>> = BTreeMap::new();
        for step in self.0.iter().filter(|it| it.is_arrival()) {
            all.entry(&step.case).or_insert(Case {
                key: &step.case,
                arrival: step,
                steps: Vec::new(),
            });
        }
        for step in self.0.iter().filter(|it| !it.is_arrival()) {
            if let Some(case) = all.get_mut(step.case.as_str()) {
                case.steps.push(step);
            }
        }
        let mut all: Vec<_> = all.into_values().collect();
        all.sort_by_key(|case| std::cmp::Reverse(case.arrival.at));
        all
    }

    /// O último banimento desta pessoa, com quem o deu.
    pub fn ban_of(&self, id: &str) -> Option<&Step> {
        let is_it = |it: &&Step| matches!(&it.act, Act::Banned { id: of, .. } if of == id);
        self.0.iter().rfind(is_it)
    }

    /// Quem baniu não julga o recurso contra o próprio banimento. Só se não houver mais ninguém na equipe.
    pub fn may_judge(&self, case: &Case<'_>, me: PublicKey, crew: &Crew) -> bool {
        let Act::Appealed { from, .. } = &case.arrival.act else { return true };
        crew.size() < 2 || self.ban_of(&code(*from)).is_none_or(|it| it.by != me)
    }

    /// Recolhe o que chegou e deixa o registro igual para todos. `keys`: a chave de agora, e as de antes que eu ainda
    /// tenha, para não perder o que foi mandado a elas. Demora: chame fora da janela.
    pub fn sync(
        mut self,
        servers: &[String],
        (me, name): (&Identity, &str),
        keys: &[CrewKey],
        now: u64,
    ) -> Self {
        let Some(key) = keys.first() else { return self };
        for (from, paper) in keys.iter().flat_map(|key| key.gather(servers)) {
            let (case, act) = match paper {
                Paper::Report { code } => (code.clone(), Act::Filed { code, from }),
                Paper::Appeal { ban, text } => {
                    let text = text.chars().take(Paper::LONGEST).collect();
                    (format!("{from}:{ban}"), Act::Appealed { from, ban, text })
                }
            };
            self.join(Step::new(me, name, &case, now, act));
        }
        let Some(shelf) = key.shelf() else { return self };
        let theirs = match shelf.find(servers) {
            Found::Here(content) => Self::read(&String::from_utf8_lossy(&content)),
            Found::Nothing => Self::default(),
            // Sem ler o de lá, escrever por cima poderia apagar o de outro.
            Found::Unreachable => return self,
        };
        self.join(theirs.0.iter().cloned());
        if self != theirs {
            // Se um dia não couber, vai só a metade mais nova: cada um ainda tem o resto.
            let half = Self(self.0[self.0.len() / 2..].to_vec());
            let all = [self.written().into_bytes(), half.written().into_bytes()];
            if let Some(sealed) = shelf.pack(all, now) {
                shelf.keep(servers, &sealed);
            }
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use nekoyobu_network::Mint;

    use super::*;
    use crate::journal::Entry;

    fn person() -> Identity {
        Identity::from_seed(&Identity::new_seed().unwrap()).unwrap()
    }

    fn who(it: &Identity, name: &str, mine: bool) -> Who {
        let address = Some("200.1.2.3:4000".into());
        Who { name: name.into(), key: Some(it.key()), address, mine }
    }

    #[test]
    fn a_talk_goes_with_an_hour_around_and_no_address() {
        let (ana, eva, bia) = (person(), person(), person());
        let (ana, eva, bia) =
            (who(&ana, "Ana", true), who(&eva, "Eva", false), who(&bia, "Bia", false));
        let minute = 60_000;
        let said = |at: u64, from: &Who, to: Option<&Who>, text: &str| Entry {
            at: 10_000_000 + at * minute,
            call: 1,
            room: "Sala".into(),
            what: What::Said { who: from.clone(), to: to.cloned(), text: text.into(), proof: None },
            came: None,
        };
        let entries = vec![
            said(0, &eva, None, "cedo demais"),
            said(61, &ana, None, "provoquei"),
            said(120, &eva, None, "ofensa"),
            said(125, &ana, Some(&bia), "segredo com Bia"),
            said(179, &bia, None, "gente?"),
            said(181, &eva, None, "tarde demais"),
        ];
        let log = CallLog { call: 1, room: "Sala".into(), entries, lines: Vec::new() };
        let dossier = Dossier::of_talk(&log, &eva, &[2], "assédio").unwrap();
        assert!(!serde_json::to_string(&dossier).unwrap().contains("200.1.2.3"));
        let seen = dossier.open(ana.key.unwrap()).unwrap();
        let words: Vec<_> = seen.lines.iter().map(|it| it.text.as_str()).collect();
        assert_eq!(words, ["provoquei", "ofensa", "gente?"]);
        // Sem a assinatura de quem escreveu, a equipe fica sabendo.
        assert!(seen.lines.iter().all(|it| !it.is_proven) && seen.lines[1].is_marked);
        assert!(Dossier::of_talk(&log, &eva, &[], "nada").is_none());
    }

    #[test]
    fn the_ledger_keeps_who_did_what_and_nobody_signs_for_another() {
        let (ana, leo, eva) = (person(), person(), person());
        let step = |me: &Identity, case: &str, at, act| Step::new(me, "x", case, at, act).unwrap();
        let filed = || Act::Filed { code: "C".into(), from: eva.key() };
        let id = code(eva.key());
        let banned =
            Act::Banned { id: id.clone(), name: "Eva".into(), until: None, why: BanReason::Scam };
        let mut ledger = Ledger::default();
        assert!(ledger.join([step(&ana, "C", 1, filed())]));
        assert!(!ledger.join([step(&leo, "C", 2, filed())]), "o mesmo papel, recolhido duas vezes");
        assert!(ledger.cases()[0].is_open());
        assert!(ledger.join([step(&ana, "C", 3, banned.clone())]) && !ledger.cases()[0].is_open());
        // Ana não passa o banimento para o nome de Leo.
        let forged = Step { by: leo.key(), ..step(&ana, "C", 4, banned) };
        assert!(!ledger.join([forged]));
        let appeal = Act::Appealed { from: eva.key(), ban: 3, text: "não fui eu".into() };
        ledger.join([step(&ana, "R", 5, appeal)]);
        assert_eq!(Ledger::read(&ledger.written()), ledger);
        // Quem baniu não julga o recurso, a menos que esteja só.
        let mint = Mint::random().unwrap();
        let place = |it: &Identity| (it.key(), it.card().mailbox);
        let crew = |others: &[_]| CrewKey::form(&mint, &ana, others, 1).unwrap().0;
        let cases = ledger.cases();
        assert_eq!(cases[0].key, "R");
        let both = crew(&[place(&leo)]);
        assert!(!ledger.may_judge(&cases[0], ana.key(), &both));
        assert!(ledger.may_judge(&cases[0], leo.key(), &both));
        assert!(ledger.may_judge(&cases[0], ana.key(), &crew(&[])));
        assert!(ledger.may_judge(&cases[1], ana.key(), &both));
    }

    /// Com pontos de encontro de verdade neste computador: da denúncia ao registro igual para todos.
    #[test]
    fn a_report_reaches_the_whole_crew() {
        let server = nekoyobu_meeting_point::Server::start();
        let servers = [server.address.clone()];
        let (ana, leo, eva, bia) = (person(), person(), person(), person());
        let mint = Mint::random().unwrap();
        let (crew, _) = CrewKey::form(&mint, &ana, &[(leo.key(), leo.card().mailbox)], 1).unwrap();
        let line = Line {
            at: 5,
            who: Some(eva.key()),
            name: "Eva".into(),
            text: "ofensa".into(),
            is_marked: true,
            proof: None,
        };
        let about = Named { key: eva.key(), name: "Eva".into() };
        let dossier = Dossier { about, reason: "assédio".into(), body: Body::Talk(vec![line]) };
        let code = dossier.send(&servers, &bia, &crew, 10).expect("enviada");
        let key = |me: &Identity| vec![CrewKey::open(&crew, me).unwrap()];
        let anas = Ledger::default().sync(&servers, (&ana, "Ana"), &key(&ana), 20);
        let leos = Ledger::default().sync(&servers, (&leo, "Leo"), &key(&leo), 21);
        // Ana recolheu, e Leo soube por ela.
        assert!(anas == leos && anas.cases().len() == 1);
        let Act::Filed { code: found, from } = &leos.cases()[0].arrival.act else { panic!() };
        assert!(*found == code && *from == bia.key());
        let seen = Dossier::find(&servers, found).unwrap().open(*from).unwrap();
        assert_eq!((seen.about.key, seen.lines[0].text.as_str()), (eva.key(), "ofensa"));
        // Os dois escrevem, e nada se perde.
        let close = |me: &Identity, mut it: Ledger, at| {
            it.join(Step::new(me, "x", &code, at, Act::Closed));
            it.sync(&servers, (me, "x"), &key(me), at)
        };
        let anas = close(&ana, anas, 30);
        let leos = close(&leo, leos, 31);
        let anas = anas.sync(&servers, (&ana, "Ana"), &key(&ana), 40);
        assert!(anas == leos && anas.cases()[0].steps.len() == 2);
    }
}
