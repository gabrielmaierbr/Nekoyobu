//! As denúncias, e o que foi dito em volta de cada uma: quem denuncia marca, e quem junta o resto é o servidor.

use nekoyobu_hub::{Evidence, Named, Power, Report, Scene, Tell};
use nekoyobu_protocol::PublicKey;

use super::{Answer, Hub, Kind, Trouble, broken, clean_text, lock, now};
use crate::store::{Eyes, Store};

type Result<T> = std::result::Result<T, Trouble>;

/// Uma hora antes e uma depois de cada marcada.
fn around(store: &Store, channel: i64, scene: &mut Scene, eyes: Eyes) -> Result<()> {
    let marked = scene.marked.iter().filter_map(|id| scene.said.iter().find(|it| it.id == *id));
    let times: Vec<_> = marked.map(|it| it.post.at).collect();
    for at in times {
        let span = (at.saturating_sub(Scene::AROUND), at.saturating_add(Scene::AROUND));
        scene.gather(store.between(channel, span, eyes).map_err(broken)?);
    }
    Ok(())
}

impl Hub {
    /// Devolve o número da denúncia.
    pub(super) fn accuse(&self, key: PublicKey, marked: &[i64], reason: &str) -> Result<i64> {
        let mut marked = marked.to_vec();
        marked.sort_unstable();
        marked.dedup();
        marked.truncate(Scene::MOST_MARKS);
        let rights = self.rights_of(key).ok_or(Trouble::NotAllowed)?;
        let store = lock(&self.store);
        let said = marked.iter().map(|id| store.said(*id)).collect::<rusqlite::Result<Vec<_>>>();
        let said: Vec<_> = said.map_err(broken)?.into_iter().flatten().collect();
        let first = said.first().ok_or(Trouble::Gone)?.clone();
        let (channel, author) = (first.post.channel, first.author);
        let door = store.door(Kind::Text, channel).map_err(broken)?;
        let open = store.reports().map_err(broken)?;
        drop(store);
        let eyes = rights.eyes();
        let is_same = said.iter().all(|it| it.post.channel == channel && it.author == author);
        let sees = rights.enters(&door) && said.iter().all(|it| eyes.see(it.whose));
        if !is_same || !sees || author == key {
            return Err(Trouble::NotAllowed);
        }
        let mine = || open.iter().filter(|it| it.by.key == key);
        // A mesma pessoa, sobre a mesma mensagem: uma basta.
        if let Some(old) = mine().find(|it| it.message == first.id) {
            return Ok(old.id);
        }
        if mine().count() >= Report::MOST_EACH {
            return Err(Trouble::TooFast);
        }
        let reason: String = clean_text(reason).chars().take(Report::LONGEST).collect();
        let (by, about) = (self.named(key), Named { key: author, name: first.name.clone() });
        let report = Report {
            id: 0,
            at: now(),
            by: by.clone(),
            about: about.clone(),
            place: self.place(channel),
            message: first.id,
            text: first.text().to_owned(),
            files: first.post.files.len(),
            reason: reason.clone(),
        };
        let last = said.iter().map(|it| it.post.at).max().unwrap_or_default();
        let mut scene = Scene {
            server: self.name(),
            place: report.place.clone(),
            by,
            about,
            reason,
            at: report.at,
            until: last.saturating_add(Scene::AROUND),
            is_whole: false,
            marked: said.iter().map(|it| it.id).collect(),
            said: Vec::new(),
        };
        scene.gather(said);
        let store = lock(&self.store);
        around(&store, channel, &mut scene, eyes)?;
        scene.is_whole = scene.until <= scene.at;
        let id = store.add_report(&report).map_err(broken)?;
        store.set_case(id, channel, &scene).map_err(broken)?;
        drop(store);
        self.show_reports();
        Ok(id)
    }

    /// O contexto, a quem denunciou ou cuida das mensagens. Nunca a quem foi denunciado.
    pub(super) fn case(&self, key: PublicKey, id: i64) -> Result<Tell> {
        let scene = lock(&self.store).case(id).map_err(broken)?.ok_or(Trouble::Gone)?;
        let is_staff = self.rights_of(key).is_some_and(|it| it.can(Power::Messages));
        if scene.about.key == key || !(scene.by.key == key || is_staff) {
            return Err(Trouble::NotAllowed);
        }
        let evidence = self.setup.key().and_then(|key| Evidence::seal(&key, &scene));
        let evidence = evidence.ok_or(Trouble::Gone)?;
        Ok(Tell::Case(id, Box::new(evidence)))
    }

    /// Passou a hora seguinte: completa o que faltava, com o que quem denunciou podia ver.
    pub(super) fn ripen(&self) -> Answer {
        let ripe = lock(&self.store).ripe_cases(now()).map_err(broken)?;
        for (id, channel) in ripe {
            let Some(mut scene) = lock(&self.store).case(id).map_err(broken)? else { continue };
            let eyes = self.rights_of(scene.by.key).map(|it| it.eyes());
            let store = lock(&self.store);
            if let Some(eyes) = eyes {
                around(&store, channel, &mut scene, eyes)?;
            }
            scene.is_whole = true;
            store.set_case(id, channel, &scene).map_err(broken)?;
        }
        Ok(())
    }
}
