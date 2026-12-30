//! Os servidores de grupo acompanham a conta entre os dispositivos dela, pelo mesmo caminho dos amigos: ver
//! [`crate::same_list`].
//!
//! Um servidor é o mesmo pela chave dele ou, antes da primeira visita, pelo endereço. O que fica no computador
//! de quem o hospeda nunca sai da lista de lá por causa de outro dispositivo.

use nekoyobu_hub::Address;
use nekoyobu_network::{PublicKey, clean_name, read_code};
use nekoyobu_storage::{Gone, SavedServer, Settings};

use crate::same_list::take;

/// O endereço ou o código, como o programa os guarda.
pub fn read_place(text: &str) -> Option<String> {
    read_code(text).or_else(|| Some(text.parse::<Address>().ok()?.to_string()))
}

/// Nenhum amigo começa assim: quem não conhece isto para de ler ali.
pub const KIND: u8 = 0x20;
const GONE: u8 = 0x10;
const HAS_KEY: u8 = 0x40;
const MOST_WORDS: usize = 255;

/// O que se sabe de um servidor, e desde quando.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub at: u64,
    key: Option<PublicKey>,
    address: String,
    /// `None` é um que saiu da lista.
    name: Option<String>,
}

/// O que cada um era da última vez que olhei: o endereço e a chave.
pub type Marks = Vec<(String, String)>;

pub fn marks(settings: &Settings) -> Marks {
    settings.servers.iter().map(|it| (it.address.clone(), it.key.clone())).collect()
}

fn is_same((address, key): (&str, &str), (other, other_key): (&str, &str)) -> bool {
    (!key.is_empty() && key == other_key) || (!address.is_empty() && address == other)
}

/// Este é um dos que saíram.
fn is_it(saved: &SavedServer, gone: &str) -> bool {
    !gone.is_empty() && (saved.key == gone || saved.address == gone)
}

fn words(text: &str) -> &str {
    let end = (0..=MOST_WORDS.min(text.len())).rev().find(|at| text.is_char_boundary(*at));
    &text[..end.unwrap_or(0)]
}

pub fn put(out: &mut Vec<u8>, text: &str) {
    let text = words(text);
    out.push(u8::try_from(text.len()).unwrap_or(0));
    out.extend(text.bytes());
}

pub fn get(from: &mut &[u8]) -> Option<String> {
    let [len] = take(from)?;
    let (text, rest) = from.split_at_checked(len.into())?;
    *from = rest;
    Some(std::str::from_utf8(text).ok()?.to_owned())
}

impl Place {
    fn is(&self, saved: &SavedServer) -> bool {
        let key = self.key.map(|key| key.to_string()).unwrap_or_default();
        is_same((&self.address, &key), (&saved.address, &saved.key))
    }

    fn is_gone(&self, gone: &Gone) -> bool {
        self.key.is_some_and(|key| key.to_string() == gone.code) || self.address == gone.code
    }

    pub fn says_the_same(&self, other: &Self) -> bool {
        // O nome quem diz é o próprio servidor.
        (self.at, self.key, self.name.is_some()) == (other.at, other.key, other.name.is_some())
            && self.address == other.address
    }

    pub fn write(&self) -> Vec<u8> {
        let gone = if self.name.is_some() { 0 } else { GONE };
        let mut out = vec![KIND | gone | if self.key.is_some() { HAS_KEY } else { 0 }];
        out.extend(u32::try_from(self.at).unwrap_or(u32::MAX).to_le_bytes());
        out.extend(self.key.iter().flat_map(|key| key.0));
        put(&mut out, &self.address);
        if let Some(name) = &self.name {
            put(&mut out, name);
        }
        out
    }

    pub fn read(from: &mut &[u8]) -> Option<Self> {
        let [kind] = take(from)?;
        if kind & KIND == 0 || kind & !(KIND | GONE | HAS_KEY) != 0 {
            return None;
        }
        let at = u32::from_le_bytes(take(from)?).into();
        let key = if kind & HAS_KEY == 0 { None } else { Some(PublicKey(take(from)?)) };
        let address = get(from)?;
        let name = if kind & GONE == 0 { Some(clean_name(&get(from)?)) } else { None };
        (key.is_some() || !address.is_empty()).then_some(Self { at, key, address, name })
    }
}

/// Todos os da lista, e os que saíram dela, com o mais novo na frente.
pub fn places(settings: &Settings) -> Vec<Place> {
    // Um criado aqui que ainda não foi hospedado não leva a lugar nenhum.
    let here = settings.servers.iter().filter(|it| !it.address.is_empty()).map(|it| Place {
        at: it.changed,
        key: it.key.parse().ok(),
        address: it.address.clone(),
        name: Some(it.name.clone()),
    });
    let gone = settings.left.iter().map(|it| {
        let key = it.code.parse().ok();
        let address = if key.is_none() { it.code.clone() } else { String::new() };
        Place { at: it.at, key, address, name: None }
    });
    let mut all: Vec<_> = here.chain(gone).collect();
    all.sort_by_key(|it| std::cmp::Reverse(it.at));
    all
}

/// Anota o que mudou aqui desde `old`. Devolve se algo mudou.
pub fn mark(settings: &mut Settings, old: &Marks, now: u64) -> bool {
    let mut is_changed = false;
    for saved in &mut settings.servers {
        let known =
            old.iter().find(|(address, key)| is_same((address, key), (&saved.address, &saved.key)));
        // A chave que se descobre na primeira visita não é uma mudança.
        if known.is_none_or(|(address, _)| *address != saved.address) {
            // No mesmo segundo da mudança que veio de outro, a daqui ainda é a mais nova.
            saved.changed = now.max(saved.changed + 1);
            is_changed = true;
        }
    }
    let servers = &settings.servers;
    for (address, key) in old {
        let is_here = |it: &SavedServer| is_same((address, key), (&it.address, &it.key));
        if !servers.iter().any(is_here) {
            let code = if key.is_empty() { address.clone() } else { key.clone() };
            if !code.is_empty() {
                settings.left.push(Gone { code, at: now + 1 });
                is_changed = true;
            }
        }
    }
    settings.left.retain(|gone| servers.iter().all(|it| !is_it(it, &gone.code)));
    is_changed
}

/// Fica com o mais novo de cada um. Devolve se algo mudou, e os que devem sair da lista, pela chave ou pelo
/// endereço: tirá-los é de quem chama, que pode ter uma ligação aberta com eles.
pub fn merge(settings: &mut Settings, theirs: &[Place]) -> (bool, Vec<String>) {
    let (mut is_new, mut leaves) = (false, Vec::new());
    for it in theirs {
        let known = settings.servers.iter().position(|saved| it.is(saved));
        let left = settings.left.iter().filter(|gone| it.is_gone(gone)).map(|gone| gone.at).max();
        let here = known.map(|at| settings.servers[at].changed).or(left);
        if here.is_some_and(|here| here >= it.at) {
            continue;
        }
        match (&it.name, known) {
            (None, None) => continue,
            (None, Some(at)) => {
                let saved = &settings.servers[at];
                // Hospedado ou criado aqui: só aqui se tira.
                if saved.here || !saved.setup.is_empty() {
                    continue;
                }
                let code =
                    if saved.key.is_empty() { saved.address.clone() } else { saved.key.clone() };
                settings.left.push(Gone { code: code.clone(), at: it.at });
                leaves.push(code);
            }
            (Some(_), Some(at)) => {
                let saved = &mut settings.servers[at];
                saved.changed = it.at;
                // O que fica aqui é alcançado de outro jeito.
                if !saved.here && !it.address.is_empty() {
                    saved.address.clone_from(&it.address);
                }
            }
            (Some(name), None) => {
                if settings.servers.len() >= SavedServer::MOST || it.address.is_empty() {
                    continue;
                }
                settings.left.retain(|gone| !it.is_gone(gone));
                settings.servers.push(SavedServer {
                    address: it.address.clone(),
                    name: if name.is_empty() { it.address.clone() } else { name.clone() },
                    key: it.key.map(|key| key.to_string()).unwrap_or_default(),
                    changed: it.at,
                    ..SavedServer::default()
                });
            }
        }
        is_new = true;
    }
    (is_new, leaves)
}

/// Este servidor é um dos que devem sair.
pub fn leaves(saved: &SavedServer, all: &[String]) -> bool {
    all.iter().any(|gone| is_it(saved, gone))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(name: &str, key: u8, changed: u64) -> SavedServer {
        SavedServer {
            address: format!("{name}.exemplo:47800"),
            name: name.into(),
            key: if key == 0 { String::new() } else { PublicKey([key; 32]).to_string() },
            changed,
            ..SavedServer::default()
        }
    }

    fn names(settings: &Settings) -> Vec<&str> {
        settings.servers.iter().map(|it| it.name.as_str()).collect()
    }

    #[test]
    fn what_is_written_is_read() {
        let servers = vec![saved("Toca", 1, 5), saved("Novo", 0, 9), SavedServer::default()];
        let mut settings = Settings { servers, ..Settings::default() };
        settings.servers[0].name = "Toca dos gatos 🐱".into();
        settings.left = vec![Gone { code: PublicKey([3; 32]).to_string(), at: 7 }];
        settings.left.push(Gone { code: "velho.exemplo:1".into(), at: 2 });
        let all = places(&settings);
        assert_eq!(all.iter().map(|it| it.at).collect::<Vec<_>>(), [9, 7, 5, 2]);
        let bytes: Vec<u8> = all.iter().flat_map(Place::write).collect();
        let (mut from, mut back) = (bytes.as_slice(), Vec::new());
        while let Some(place) = Place::read(&mut from) {
            back.push(place);
        }
        assert_eq!(back, all);
        for cut in 0..bytes.len() {
            let mut from = &bytes[..cut];
            while Place::read(&mut from).is_some() {}
        }
    }

    /// Entrar em um aparelho, conhecer a chave, mudar o endereço, sair em outro e voltar.
    #[test]
    fn servers_follow_the_account() {
        let (mut desk, mut phone) = (Settings::default(), Settings::default());
        desk.servers = vec![saved("Toca", 1, 0)];
        phone.servers = vec![saved("Toca", 1, 0), saved("Outro", 2, 0)];
        let mut seen = marks(&desk);
        assert!(!mark(&mut desk, &seen, 100));
        // Na primeira vez, cada um ganha o que só o outro tem.
        assert_eq!(merge(&mut desk, &places(&phone)), (true, Vec::new()));
        assert_eq!(names(&desk), ["Toca", "Outro"]);
        assert_eq!(merge(&mut phone, &places(&desk)), (false, Vec::new()));

        seen = marks(&desk);
        desk.servers.push(saved("Novo", 0, 0));
        assert!(mark(&mut desk, &seen, 100) && desk.servers[2].changed == 100);
        assert!(merge(&mut phone, &places(&desk)).0);
        assert_eq!(names(&phone), ["Toca", "Outro", "Novo"]);
        // A primeira visita descobre a chave: não é uma mudança, e continua sendo o mesmo.
        seen = marks(&desk);
        desk.servers[2].key = PublicKey([9; 32]).to_string();
        assert!(!mark(&mut desk, &seen, 110));
        assert!(!merge(&mut phone, &places(&desk)).0 && phone.servers.len() == 3);

        // Quem hospeda mudou de endereço.
        seen = marks(&desk);
        desk.servers[0].address = "casa.exemplo:1".into();
        assert!(mark(&mut desk, &seen, 120));
        assert!(merge(&mut phone, &places(&desk)).0);
        assert_eq!(phone.servers[0].address, "casa.exemplo:1");

        // Sai pelo celular, que nem chegou a saber a chave. O computador também sai, e uma lista velha não o
        // traz de volta.
        let old = places(&desk);
        let there = marks(&phone);
        phone.servers.pop();
        assert!(mark(&mut phone, &there, 130));
        let (is_new, gone) = merge(&mut desk, &places(&phone));
        assert!(is_new && leaves(&desk.servers[2], &gone) && !leaves(&desk.servers[0], &gone));
        desk.servers.retain(|it| !leaves(it, &gone));
        let here = marks(&desk);
        assert!(!mark(&mut desk, &here, 140));
        assert_eq!(merge(&mut phone, &old), (false, Vec::new()));
        assert_eq!(names(&phone), names(&desk));
        // E entra de novo.
        let there = marks(&phone);
        phone.servers.push(saved("Novo", 9, 0));
        assert!(mark(&mut phone, &there, 150));
        assert!(merge(&mut desk, &places(&phone)).0 && desk.servers.len() == 3);
        assert!(desk.left.is_empty());
    }

    #[test]
    fn what_is_hosted_here_only_leaves_from_here() {
        let servers = vec![saved("Meu", 1, 10), saved("Criado", 2, 10)];
        let mut desk = Settings { servers, ..Settings::default() };
        desk.servers[0].here = true;
        desk.servers[1].setup = "chave".into();
        let gone = |key: u8| Place {
            at: 99,
            key: Some(PublicKey([key; 32])),
            address: String::new(),
            name: None,
        };
        assert_eq!(merge(&mut desk, &[gone(1), gone(2)]), (false, Vec::new()));
        // Nem o endereço que outro conhece muda como ele é alcançado aqui.
        let servers = vec![saved("Meu", 1, 50)];
        let mut there = Settings { servers, ..Settings::default() };
        there.servers[0].address = "OUTR-OCOD-IGOS".into();
        merge(&mut desk, &places(&there));
        assert_eq!(desk.servers[0].address, "Meu.exemplo:47800");
    }
}
