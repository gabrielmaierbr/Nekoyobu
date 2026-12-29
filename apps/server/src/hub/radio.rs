//! A rádio do grupo. O robô dela é um só, e é o servidor quem guarda a chave: quem liga a rádio toca por ele
//! enquanto estiver no canal, sem nunca vê-la.

use std::fmt::Write as _;

use nekoyobu_hub::{
    Deed, Face, Key, Music, Named, Post, RadioAct, RadioRules, Role, Tell, Trouble, sha256,
};
use nekoyobu_protocol::{PublicKey, clean_text};

use super::{Answer, Hub, broken, lock, now};
use crate::rights::Rights;
use crate::store::Standing;

/// O nome e a foto dele, em qualquer servidor. Os programas só abrem uma foto de perfil em JPEG.
const NAME: &str = "Utaneko";
const PHOTO: &[u8] = include_bytes!("../../assets/utaneko.jpg");
/// O nome que os programas da 0.31.0 davam ao robô que criavam.
const OLD_NAME: &str = "Aeri";
/// A frase de um que cuida da rádio sozinho, como o de `bots/radio-vps`. A segunda é a da 0.31.0.
const KEEPERS: [&str; 2] = ["!radio", "!aeri"];
/// O segredo dele, em hexadecimal, e o que se escolheu.
const SEED: &str = "robo_da_radio";
const RULES: &str = "regras_da_radio";
/// Do que ele escreve, em letras.
const LONGEST: usize = 2000;

type Result<T> = std::result::Result<T, Trouble>;

fn read_seed(text: &str) -> Option<Key> {
    // O mesmo formato de uma chave pública: 32 bytes em hexadecimal.
    Key::from_seed(text.trim().parse::<PublicKey>().ok()?.0)
}

impl Hub {
    pub(super) fn radio_rules(&self) -> RadioRules {
        let rules = lock(&self.store).fact(RULES).ok().flatten();
        rules.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default()
    }

    pub(super) fn set_radio_rules(&self, by: PublicKey, rules: &RadioRules) -> Answer {
        let text = serde_json::to_string(rules).map_err(|_| Trouble::Broken)?;
        lock(&self.store).set_fact(RULES, &text).map_err(broken)?;
        self.note(by, &Deed::RadioRules);
        self.show_rules(|_| true);
        Ok(())
    }

    /// O robô, se já há um e ninguém o apagou.
    fn radio_key(&self) -> Option<Key> {
        let store = lock(&self.store);
        let key = read_seed(&store.fact(SEED).ok()??)?;
        store.is_made(key.public()).ok()?.then_some(key)
    }

    pub(super) fn radio_bot(&self) -> Option<PublicKey> {
        self.radio_key().map(|key| key.public())
    }

    /// Alguém toca por ele agora: ele aparece ligado.
    pub(super) fn radio_is_on(&self) -> bool {
        !lock(&self.booths).is_empty()
    }

    /// O nome e a foto da rádio, em um robô que já é do servidor.
    fn dress(&self, bot: PublicKey) -> Answer {
        let hash = sha256(PHOTO);
        let has = lock(&self.store).has_file(&hash).map_err(broken)?;
        if has.is_none() {
            self.files.put(&hash, PHOTO).map_err(|_| Trouble::Broken)?;
        }
        let store = lock(&self.store);
        let size = u64::try_from(PHOTO.len()).unwrap_or(0);
        store.add_file(&hash, size, now()).map_err(broken)?;
        store.place(bot, NAME, Standing::In(Role::Member), now()).map_err(broken)?;
        store.set_face(bot, Some(&Face { still: hash, motion: None })).map_err(broken)
    }

    /// O robô, criado na primeira vez.
    fn some_radio_key(&self, by: PublicKey) -> Result<Key> {
        if let Some(key) = self.radio_key() {
            let photo = sha256(PHOTO);
            let members = lock(&self.store).members(false).map_err(broken)?;
            let mine = members.iter().find(|it| it.key == key.public());
            let face = mine.and_then(|it| it.face.as_ref());
            if face.is_none_or(|it| it.still != photo) {
                self.dress(key.public())?;
            }
            return Ok(key);
        }
        let seed = Key::random_seed().map_err(|_| Trouble::Broken)?;
        let key = Key::from_seed(seed).ok_or(Trouble::Broken)?;
        let bot = key.public();
        let text = seed.iter().fold(String::new(), |mut all, byte| {
            let _ = write!(all, "{byte:02x}");
            all
        });
        let store = lock(&self.store);
        store.set_fact(SEED, &text).map_err(broken)?;
        store.place(bot, NAME, Standing::In(Role::Member), now()).map_err(broken)?;
        store.make_bot(bot).map_err(broken)?;
        drop(store);
        self.dress(bot)?;
        self.note(by, &Deed::BotNew { who: Named { key: bot, name: NAME.into() } });
        self.show_rules(|_| true);
        Ok(key)
    }

    /// Um bot que a administração criou passa a ser o da rádio, e o de antes sai.
    pub(super) fn use_radio_key(&self, by: PublicKey, seed: &str) -> Answer {
        let key = read_seed(seed).ok_or(Trouble::NotAllowed)?;
        let bot = key.public();
        if !lock(&self.store).is_made(bot).map_err(broken)? {
            return Err(Trouble::Gone);
        }
        let old = self.radio_bot().filter(|old| *old != bot);
        self.end_radio(|_, _| true);
        lock(&self.store).set_fact(SEED, seed.trim()).map_err(broken)?;
        if let Some(old) = old {
            self.drop_bot(by, old)?;
        }
        self.dress(bot)?;
        self.note(by, &Deed::RadioRules);
        self.show_rules(|_| true);
        self.show_members();
        Ok(())
    }

    /// Um robô que o programa desta pessoa criou, na 0.31.0. Quem tem a chave dele pode dispensá-lo.
    pub(super) fn retire_radio(&self, by: PublicKey, seed: &str) -> Answer {
        let bot = read_seed(seed).ok_or(Trouble::NotAllowed)?.public();
        let is_radio = self.radio_bot() == Some(bot);
        if is_radio || !lock(&self.store).is_made(bot).map_err(broken)? {
            return Ok(());
        }
        self.drop_bot(by, bot)
    }

    /// Um robô que cuida da rádio sozinho chegou. O que ainda tem o nome antigo ganha o novo, e a foto.
    pub(super) fn greet_keeper(&self, bot: PublicKey, phrase: &str) {
        let is_keeper = KEEPERS.iter().any(|it| phrase.trim().starts_with(it));
        if is_keeper && self.is_made(bot) && self.named(bot).name == OLD_NAME {
            let _ = self.dress(bot);
        }
    }

    pub(super) fn radio(
        &self,
        (seat, rights): (u64, &Rights),
        voice: i64,
        act: RadioAct,
        reply: &mut dyn FnMut(Tell),
    ) -> Answer {
        if let RadioAct::Take = act {
            let why = self.lend_radio((seat, rights), voice).err();
            reply(Tell::Radio { voice, why });
            return Ok(());
        }
        // Só quem está com ela.
        if lock(&self.booths).get(&voice) != Some(&seat) {
            return Err(Trouble::NotAllowed);
        }
        let key = self.radio_key().ok_or(Trouble::Gone)?;
        let bot = key.public();
        match act {
            RadioAct::Take => Ok(()),
            RadioAct::Leave => {
                self.end_radio(|at, _| at == voice);
                Ok(())
            }
            RadioAct::Play(music) => self.play(bot, Music { voice, live: true, ..*music }),
            RadioAct::Stop => {
                if self.quiet_down(|music| music.voice == voice && music.by == bot) {
                    self.show_musics(|_| true);
                }
                Ok(())
            }
            RadioAct::Sound(piece) => self.sound(bot, voice, piece),
            RadioAct::Say { channel, text } => {
                self.may_speak(rights, true)?;
                let theirs = self.rights_of(bot).ok_or(Trouble::Gone)?;
                let door = lock(&self.store).door(crate::store::Kind::Text, channel);
                let door = door.map_err(broken)?;
                // Nem ele escreve onde não entraria, nem a pessoa por ele.
                if !rights.enters(&door) || !theirs.enters(&door) {
                    return Err(Trouble::Gone);
                }
                let text: String = clean_text(&text).chars().take(LONGEST).collect();
                let post = Post::write(&key, self.key, (channel, now()), text, Vec::new());
                self.say(&theirs, 0, post, &mut |_| {})
            }
        }
    }

    fn lend_radio(&self, (seat, rights): (u64, &Rights), voice: i64) -> Answer {
        if !rights.fits(&self.radio_rules().start) {
            return Err(Trouble::NotAllowed);
        }
        self.may_speak(rights, true)?;
        let is_here = lock(&self.seats).get(&seat).is_some_and(|it| it.voice == Some(voice));
        if !is_here {
            return Err(Trouble::Gone);
        }
        let bot = self.some_radio_key(rights.key)?.public();
        {
            let mut booths = lock(&self.booths);
            // De outra pessoa, ou com a música de outro bot: uma por canal.
            let other = lock(&self.musics).get(&voice).is_some_and(|(it, _)| it.by != bot);
            if other || booths.get(&voice).is_some_and(|it| *it != seat) {
                return Err(Trouble::Full);
            }
            booths.insert(voice, seat);
        }
        self.show_members();
        Ok(())
    }

    /// Devolve o robô, e a música dele para. `ends`: por canal, e por quem está com ele.
    pub(super) fn end_radio(&self, ends: impl Fn(i64, u64) -> bool) {
        let mut over = Vec::new();
        lock(&self.booths).retain(|voice, seat| {
            let is_over = ends(*voice, *seat);
            over.extend(is_over.then_some(*voice));
            !is_over
        });
        if over.is_empty() {
            return;
        }
        let bot = self.radio_bot();
        if self.quiet_down(|music| Some(music.by) == bot && over.contains(&music.voice)) {
            self.show_musics(|_| true);
        }
        self.show_members();
    }
}
