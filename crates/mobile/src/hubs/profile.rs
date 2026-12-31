//! O meu perfil igual em todos os dispositivos da conta, como no computador: cada parte leva a hora em que mudou, e
//! quem a leva de um a outro são os servidores em que estou, sem saber o que há dentro.

use std::sync::{Mutex, PoisonError};

use nekoyobu_core::looks::{self, Known, PHOTO};
use nekoyobu_hub::Likeness;

use super::{
    Account, Arc, Ask, Client, Duration, Face, Hub, Hubs, Instant, Mood, Phase, Pictures,
    PublicKey, clean_name, clean_phrase, upload_bytes,
};

/// Espera para mandar de novo uma foto que não foi.
const AGAIN: Duration = Duration::from_secs(20);

/// O que um servidor tem do meu perfil.
#[derive(Default)]
pub struct Mirror {
    /// Já o vi, até esta hora.
    looked: u64,
    known: Known,
    /// A foto que mandei por último, e quando.
    sent: Option<(String, Instant)>,
    /// A que já está lá, inteira.
    ready: Arc<Mutex<Option<Face>>>,
}

/// O que se escreve sobre mim.
fn tell(client: &Client, account: &Account) {
    let me = &account.settings.interface;
    client.set_name(&clean_name(&me.nickname));
    client.set_phrase(&clean_phrase(&me.phrase));
    client.set_mood(Mood::from_code(&me.mood));
}

impl Hub {
    fn my_face(&self, me: PublicKey) -> Option<&Face> {
        self.state.members.iter().find(|it| it.key == me)?.face.as_ref()
    }

    /// Fica com o que lá é mais novo, e conta o que é daqui. Verdadeiro quando há algo para salvar.
    pub(super) fn follow_profile(
        &mut self,
        account: &mut Account,
        pictures: &mut Pictures,
    ) -> bool {
        if self.state.phase != Phase::Open {
            return false;
        }
        let Some(client) = &self.client else { return false };
        if !self.state.keeps {
            tell(client, account);
            return false;
        }
        let mut has_changed = false;
        let at = self.state.kept.as_ref().map_or(0, |kept| kept.at);
        if at > self.mirror.looked || self.state.is_behind {
            self.mirror.looked = at;
            let known = self.state.kept.as_ref().and_then(|kept| looks::read(&account.seed, kept));
            self.mirror.known = known.unwrap_or_default();
            let me = &mut account.settings.interface;
            has_changed |= looks::catch_up(me, &self.mirror.known);
            if at > me.look_at {
                me.look_at = at;
                has_changed = true;
            }
        }
        tell(client, account);
        // Sem isto, o servidor não me mostra a ninguém.
        client.catch_up(at);
        has_changed |= self.take_photo(account, pictures);
        self.send_photo(account);
        self.send_profile(account) || has_changed
    }

    /// A foto mudou em outro dispositivo.
    fn take_photo(&self, account: &mut Account, pictures: &mut Pictures) -> bool {
        let Some((at, value)) = self.mirror.known.get(PHOTO) else { return false };
        if !account.lacks_photo(*at, value) {
            return false;
        }
        let Ok(face) = serde_json::from_str::<Option<Face>>(value) else { return false };
        let Some(face) = face else { return account.wear_photo(None, None, *at, pictures) };
        // Lá pode já estar outra.
        let Some(from) =
            self.source(account).filter(|_| self.my_face(account.key()) == Some(&face))
        else {
            return false;
        };
        let motion = face.motion.as_ref().map(|it| (it.as_str(), Face::MOST_MOTION));
        let parts = std::iter::once((face.still.as_str(), Face::MOST_STILL)).chain(motion);
        let mut all = parts.map(|(hash, most)| {
            pictures.want(&from, hash, most);
            pictures.whole(hash, most)
        });
        let (still, motion) = (all.next().flatten(), all.next());
        match (still, motion) {
            (Some(still), None) => account.wear_photo(Some(still), None, *at, pictures),
            (Some(still), Some(Some(motion))) => {
                account.wear_photo(Some(still), Some(motion), *at, pictures)
            }
            _ => false,
        }
    }

    /// A daqui é mais nova que a de lá.
    fn send_photo(&mut self, account: &Account) {
        let theirs = self.mirror.known.get(PHOTO).map_or(0, |(at, _)| *at);
        if account.photo_at().is_none_or(|at| at <= theirs) {
            return;
        }
        let (Some(client), Some(from)) = (&self.client, self.source(account)) else { return };
        let ready = self.mirror.ready.lock().unwrap_or_else(PoisonError::into_inner).take();
        let mine = account.face();
        if let Some(face) = ready.filter(|it| Some(it) == mine.as_ref()) {
            client.ask(Ask::Face(Some(face)));
            return;
        }
        if self.my_face(account.key()) == mine.as_ref() {
            return;
        }
        let name = mine.as_ref().map(|it| it.still.clone()).unwrap_or_default();
        if self.mirror.sent.as_ref().is_some_and(|(it, at)| *it == name && at.elapsed() < AGAIN) {
            return;
        }
        self.mirror.sent = Some((name, Instant::now()));
        let Some(face) = mine else { return client.ask(Ask::Face(None)) };
        let (photo, ready) = (account.photo.clone(), self.mirror.ready.clone());
        std::thread::spawn(move || {
            for part in [photo.still, photo.motion].into_iter().flatten() {
                upload_bytes((&from.address, &from.me, from.server), &part).ok()?;
            }
            *ready.lock().ok()? = Some(face);
            Some(())
        });
    }

    /// Se há algo aqui mais novo que o que este servidor tem, manda, junto com o resto que ele já tinha.
    fn send_profile(&mut self, account: &mut Account) -> bool {
        let known = &self.mirror.known;
        let theirs = |part: &str| known.get(part).map_or(0, |(at, _)| *at);
        let mut all = known.clone();
        for (part, value) in looks::words(&account.settings.interface) {
            let at = account.settings.interface.looks.get(part).map_or(0, |it| it.at);
            if at > theirs(part) {
                all.insert(part.to_owned(), (at, value));
            }
        }
        // Ela só se anuncia depois de estar lá, para o outro poder buscá-la.
        if let Some(at) = account.photo_at().filter(|at| *at > theirs(PHOTO))
            && self.my_face(account.key()) == account.face().as_ref()
        {
            all.insert(PHOTO.to_owned(), (at, looks::photo_value(account.face().as_ref())));
        }
        if all == *known {
            return false;
        }
        let at = nekoyobu_core::journal::seconds().max(self.mirror.looked + 1);
        let Some((client, likeness)) =
            self.client.as_ref().zip(looks::seal(&account.seed, &all, at).filter(Likeness::fits))
        else {
            return false;
        };
        client.keep(likeness);
        (self.mirror.looked, self.mirror.known) = (at, all);
        account.settings.interface.look_at = account.settings.interface.look_at.max(at);
        true
    }
}

impl Hubs {
    /// A lista de dispositivos da conta mudou.
    pub fn tell_links(&self, account: &Account) {
        let clients = self.all.iter().filter_map(|hub| hub.client.as_ref());
        clients.for_each(|client| client.set_linked(account.linked()));
    }

    /// Os servidores na ordem da conta. O que saiu da lista fecha a ligação.
    pub fn arrange(&mut self, account: &Account) {
        // Os que estão no computador de quem os hospeda têm outro endereço lá.
        let saved: Vec<_> = account.settings.servers.iter().filter(|it| !it.here).collect();
        if saved.iter().map(|it| &it.address).eq(self.all.iter().map(|it| &it.address)) {
            return;
        }
        let mut old = std::mem::take(&mut self.all);
        self.all.extend(saved.into_iter().map(|saved| {
            let found = old.iter().position(|hub| hub.address == saved.address);
            found.map_or_else(|| Self::new_hub(&saved.address), |at| old.swap_remove(at))
        }));
    }

    fn new_hub(address: &str) -> Hub {
        Hub { address: address.to_owned(), ..Hub::default() }
    }
}
