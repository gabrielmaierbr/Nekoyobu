//! A minha tela, enquanto é compartilhada.
//!
//! Só captura e codifica quando alguém assiste. Codifica uma vez, para todos, em um formato que
//! todos consigam ver.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread;
use std::time::{Duration, Instant};

use iced::widget::image::Handle;
use nekoyobu_audio::ScreenSound;
use nekoyobu_network::{Codec, Feed, Lane, PeerId, Person, Room, Snapshot, Stream, Taste};
use nekoyobu_storage::VideoFormat;
use nekoyobu_video::{
    Broadcast, Device, Publisher, Quality, Region, SPLITS, Screen, Source, Stats, measure,
    region_size,
};

use crate::camera::budgets;
use crate::fit::Fit;

/// Intervalo para conferir se a janela mudou de tamanho.
const MEASURE_EVERY: Duration = Duration::from_secs(1);
/// Voz e som da tela para cada pessoa, em bits por segundo.
const SOUND_SHARE: u32 = 200_000;
/// Mudanças menores que isto na taxa não valem incomodar o codificador, em porcentagem.
const NOTICEABLE: u32 = 5;

/// Som que vai junto com a tela.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    Nothing,
    Programs(Vec<u32>),
    Computer,
}

/// O que a pessoa escolheu compartilhar.
#[derive(Debug, Clone)]
pub struct Choice {
    pub source: Source,
    pub region: Option<Region>,
    pub quality: Quality,
    pub format: VideoFormat,
    pub device: Device,
    pub sound: Sound,
    /// Limite de envio, em bits por segundo.
    pub upload: u32,
    /// A taxa desejada para cada pessoa, em bits por segundo.
    pub bitrate: u32,
    /// Imagem parada, para a própria pessoa reconhecer.
    pub picture: Option<Handle>,
    /// A mesma, desfocada.
    pub veil: Option<Handle>,
}

impl Choice {
    fn size(&self) -> (u32, u32) {
        region_size(self.region, self.source.size)
    }

    /// Quantas pessoas cabem no limite de envio.
    pub fn capacity(&self) -> u32 {
        capacity(self.upload, self.bitrate)
    }
}

const fn capacity(upload: u32, bitrate: u32) -> u32 {
    upload / (bitrate + SOUND_SHARE)
}

/// Baixar a de todos faz a imagem parar por um instante: espera quem pediu menos ficar mesmo só entre si.
const LOWER_AFTER: Duration = Duration::from_secs(10);
/// Com a versão mais leve no ar, a de todos demorando tanto a sair quer dizer que a placa não dá conta das duas.
const TOO_SLOW: Duration = Duration::from_millis(60);
const SLOW_FOR: Duration = Duration::from_secs(5);

/// Quanto a captura continua depois que a última pessoa para de assistir.
const LINGER: Duration = Duration::from_secs(15);

/// O que deu errado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Trouble {
    /// A janela fechou ou o monitor foi desligado.
    Gone,
    Failed(String),
    /// A imagem continua, sem o som.
    Silent(String),
}

enum Playing {
    Off,
    /// Abrir o som pode demorar. A tela não espera.
    Opening(Receiver<Result<ScreenSound, String>>),
    On(ScreenSound),
    /// Falhou. Não tenta de novo sozinho.
    Broken,
}

/// A versão mais leve, para quem pediu menos que os outros.
struct Light {
    publisher: Publisher,
    codecs: Vec<Codec>,
    quality: Quality,
    bitrate: u32,
    /// Quanto a de todos demorava a sair antes dela, e desde quando demora demais.
    before: Duration,
    slow: Option<Instant>,
}

pub struct Sharing {
    pub choice: Choice,
    /// A de todos: a escolhida ou, se ninguém quer tanto, a maior que alguém quer.
    base: Quality,
    /// O máximo do servidor em que ela está.
    ceiling: Option<Quality>,
    /// Desde quando todos querem menos que ela.
    lower: Option<Instant>,
    light: Option<Light>,
    /// Quem está na mais leve, e a taxa dela, como a rede já sabe.
    lit: (Vec<PeerId>, u32),
    light_keyframes: Keyframes,
    /// Esta placa não deu conta das duas: até o fim desta transmissão, uma só.
    is_single: bool,
    publisher: Option<(Publisher, Vec<Codec>)>,
    playing: Playing,
    pub muted: bool,
    /// O que os outros já sabem, e a taxa desejada.
    announced: Option<(Stream, u32)>,
    /// Última taxa pedida ao codificador.
    bitrate: u32,
    /// Quanto a qualidade foi reduzida para a conexão acompanhar.
    fit: Fit,
    measured: (Instant, (u32, u32)),
    /// O que está saindo, para a própria pessoa ver.
    pub mirror: Arc<Screen>,
    keyframes: Keyframes,
    /// Já anotei que a placa ignora quem pede uma imagem completa.
    has_noted: bool,
    /// Desde quando ninguém assiste.
    alone: Option<Instant>,
}

/// Quem perdeu algo pede uma imagem completa várias vezes, até ela chegar. Ela é grande e demora a
/// passar: mandar outra antes disso só encheria mais a conexão. O pedido que chega cedo espera a
/// vez, porque pode ser de outra pessoa, que acabou de entrar.
#[derive(Debug, Default)]
pub struct Keyframes {
    last: Option<Instant>,
    is_wanted: bool,
}

impl Keyframes {
    const EVERY: Duration = Duration::from_secs(1);

    pub const fn ask(&mut self) {
        self.is_wanted = true;
    }

    /// Se há um pedido, e já passou tempo bastante desde a última.
    pub fn is_due(&mut self, now: Instant) -> bool {
        let is_early = self.last.is_some_and(|last| now.duration_since(last) < Self::EVERY);
        if is_early || !self.is_wanted {
            return false;
        }
        (self.last, self.is_wanted) = (Some(now), false);
        true
    }
}

impl Sharing {
    pub fn new(choice: Choice) -> Self {
        let measured = (Instant::now(), choice.source.size);
        Self {
            base: choice.quality,
            ceiling: None,
            lower: None,
            light: None,
            lit: (Vec::new(), 0),
            light_keyframes: Keyframes::default(),
            is_single: false,
            choice,
            publisher: None,
            playing: Playing::Off,
            muted: false,
            announced: None,
            bitrate: 0,
            fit: Fit::default(),
            measured,
            mirror: Arc::default(),
            keyframes: Keyframes::default(),
            has_noted: false,
            // Antes da primeira pessoa, não há o que manter.
            alone: Instant::now().checked_sub(LINGER),
        }
    }

    /// A mesma transmissão, para uma chamada nova: os outros ainda não sabem dela, e nada do que saía
    /// para a anterior continua.
    pub fn moved(self) -> Self {
        let new = Self::new(self.choice);
        Self { muted: self.muted, mirror: self.mirror, ..new }
    }

    /// Continua com outra escolha. Só recomeça o que mudou, e a prévia segue com a última imagem até a
    /// próxima chegar.
    pub fn change(&mut self, choice: Choice) {
        let old = std::mem::replace(&mut self.choice, choice);
        let new = &self.choice;
        if old.sound != new.sound {
            self.playing = Playing::Off;
        }
        let looks = |it: &Choice| (it.source.id, it.source.size, it.region, it.quality);
        let is_same = looks(&old) == looks(new);
        if !is_same {
            (self.base, self.lower) = (new.quality, None);
            self.fit = Fit::default();
            self.measured = (Instant::now(), new.source.size);
        }
        if !is_same || (&old.format, &old.device) != (&new.format, &new.device) {
            (self.publisher, self.light) = (None, None);
        }
    }

    /// O que os outros sabem dela.
    pub fn stream(&self) -> Option<Stream> {
        self.announced.map(|(stream, _)| stream)
    }

    /// O que está saindo de verdade, e se foi reduzido por causa da conexão.
    pub fn actual(&self) -> Option<(Stream, bool)> {
        let quality = self.quality();
        let size = quality.output(self.choice.size());
        Some((Stream { size, fps: quality.fps, ..self.stream()? }, self.fit.is_reduced()))
    }

    /// O que a pessoa escolheu, até onde o servidor deixa.
    fn chosen(&self) -> Quality {
        let chosen = self.choice.quality;
        self.ceiling.map_or(chosen, |most| lesser(chosen, most, self.choice.size()))
    }

    /// Até onde vão as telas neste servidor.
    pub const fn set_ceiling(&mut self, most: Option<Quality>) {
        self.ceiling = most;
    }

    fn quality(&self) -> Quality {
        self.fit.quality(self.base, self.choice.size())
    }

    pub fn has_sound(&self) -> bool {
        self.choice.sound != Sound::Nothing && !matches!(self.playing, Playing::Broken)
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        if let Playing::On(sound) = &self.playing {
            sound.set_muted(muted);
        }
    }

    pub fn stats(&self) -> Option<Stats> {
        self.publisher.as_ref().map(|(publisher, _)| publisher.stats())
    }

    pub fn request_keyframe(&mut self) {
        self.keyframes.ask();
        self.send_keyframe();
    }

    pub fn request_light_keyframe(&mut self) {
        self.light_keyframes.ask();
        self.send_keyframe();
    }

    fn send_keyframe(&mut self) {
        if let Some(light) = &self.light
            && self.light_keyframes.is_due(Instant::now())
        {
            light.publisher.request_keyframe();
        }
        if let Some((publisher, _)) = &self.publisher
            && self.keyframes.is_due(Instant::now())
        {
            publisher.request_keyframe();
        }
    }

    /// Acompanha quem assiste, a banda e a janela. `camera` é o que ela já usa do envio. Chamar várias vezes por segundo.
    pub fn tick(&mut self, snapshot: &Snapshot, room: &Room, camera: u32) -> Option<Trouble> {
        let watching: Vec<_> = snapshot.people.iter().filter(|it| it.watches_me.screen).collect();
        if let Some(end) = self.publisher.as_ref().and_then(|(publisher, _)| publisher.ended()) {
            return Some(end.map_or(Trouble::Gone, Trouble::Failed));
        }
        self.follow_size();
        self.send_keyframe();
        let is_stubborn = self.publisher.as_ref().is_some_and(|(it, _)| it.is_stubborn());
        if is_stubborn && !std::mem::replace(&mut self.has_noted, true) {
            nekoyobu_network::trace_line("a placa ignora quem pede imagem completa: contornado");
        }
        let codecs = common(self.choice.format, &watching);
        let on_air = self.stats().and_then(|stats| stats.codec);
        let used = on_air.unwrap_or(codecs[0]);
        let tastes: Vec<_> = watching.iter().map(|it| it.taste).collect();
        let (wanted, lighter) = plan(self.chosen(), self.choice.size(), &tastes);
        if !watching.is_empty() {
            self.follow_base(wanted);
        }
        let target = self.scaled(self.base);
        self.announce(room, target);
        if !watching.is_empty() {
            self.alone = None;
        } else if self.alone.get_or_insert_with(Instant::now).elapsed() < LINGER {
            // Quem caiu ou trocou de versão volta logo, e encontra a imagem pronta.
            return None;
        } else {
            // Ninguém assistindo: nada é captado, codificado nem enviado.
            (self.publisher, self.light) = (None, None);
            if !matches!(self.playing, Playing::Broken) {
                self.playing = Playing::Off;
            }
            return None;
        }
        let upload = budgets(self.choice.upload, true, camera).screen;
        let on_light = self.follow_light(&watching, lighter, upload, snapshot.light_limit, room);
        let on_main = (watching.len() - on_light).max(1);
        let people = u32::try_from(on_light).unwrap_or(0);
        let upload = upload.saturating_sub((self.lit.1 + SOUND_SHARE) * people);
        let available = share(target, upload, on_main, snapshot.video_limit.screen);
        let before = self.quality();
        // Ainda medindo a conexão, não há o que concluir.
        if self.publisher.is_some() {
            let (chosen, size) = (self.base, self.choice.size());
            let now = Instant::now();
            let ideal = chosen.bitrate(size, used);
            let room = in_proportion(available, target, ideal);
            self.fit.follow(chosen, size, used, (room, on_main), now);
        }
        let quality = self.quality();
        if quality != before {
            self.publisher = None;
        }
        // Vale o número da pessoa, a menos que a conexão tenha obrigado a reduzir.
        let most = quality.bitrate(self.choice.size(), used);
        let bitrate = if self.fit.is_reduced() { available.min(most) } else { available };
        match &self.publisher {
            Some((publisher, current))
                if *current == codecs
                    || on_air.is_some_and(|it| still_serves(it, current, &codecs)) =>
            {
                if is_noticeable(self.bitrate, bitrate) {
                    publisher.set_bitrate(bitrate);
                    self.bitrate = bitrate;
                }
            }
            _ => self.publish(codecs, bitrate, room),
        }
        self.play(room)
    }

    /// A taxa escolhida pela pessoa, na proporção de uma qualidade menor.
    fn scaled(&self, quality: Quality) -> u32 {
        let of = |quality: Quality| u64::from(quality.bitrate(self.choice.size(), Codec::H264));
        let rate = u64::from(self.choice.bitrate) * of(quality) / of(self.choice.quality).max(1);
        // Com um teto, também a taxa escolhida à mão: o servidor cortaria o resto.
        let rate = if self.ceiling.is_some() { rate.min(of(quality)) } else { rate };
        u32::try_from(rate).unwrap_or(u32::MAX)
    }

    /// Sobe logo, e só desce quando todos querem menos há um tempo.
    fn follow_base(&mut self, wanted: Quality) {
        let size = self.choice.size();
        let cost = |quality: Quality| quality.bitrate(size, Codec::H264);
        if wanted == self.base {
            self.lower = None;
            return;
        }
        let is_lower = cost(wanted) < cost(self.base);
        let since = *self.lower.get_or_insert_with(Instant::now);
        if is_lower && self.publisher.is_some() && since.elapsed() < LOWER_AFTER {
            return;
        }
        (self.base, self.lower) = (wanted, None);
        self.fit = Fit::default();
        self.publisher = None;
    }

    /// Mantém a versão mais leve no ar enquanto alguém a quer. Devolve quantos a recebem.
    fn follow_light(
        &mut self,
        watching: &[&Person],
        wanted: Option<Quality>,
        upload: u32,
        limit: Option<u32>,
        room: &Room,
    ) -> usize {
        let size = self.choice.size();
        let cost = |quality: Quality| quality.bitrate(size, Codec::H264);
        self.watch_the_card();
        let now = self.quality();
        // Com a de todos já reduzida pela conexão, só vale a pena se ainda for menor que ela.
        let wanted = wanted.map(|it| lesser(it, now, size)).filter(|it| cost(*it) < cost(now));
        // Antes da primeira imagem da de todos, uma coisa de cada vez.
        let is_ready = self.stats().is_some_and(|it| it.codec.is_some());
        let wanted = wanted.filter(|_| !self.is_single && (is_ready || self.light.is_some()));
        let Some(quality) = wanted else {
            if !self.lit.0.is_empty() {
                self.lit = (Vec::new(), 0);
                room.lighten(Vec::new(), 0);
                self.request_keyframe();
            }
            // Até cada um passar para a outra, esta continua.
            if watching.iter().all(|person| !person.is_on_light) {
                self.light = None;
            }
            return 0;
        };
        let top = self.base;
        let is_in = |person: &&&Person| cost(wish(self.chosen(), size, person.taste)) < cost(top);
        let people: Vec<_> = watching.iter().filter(is_in).copied().collect();
        let codecs = common(self.choice.format, &people);
        let bitrate = share(self.scaled(quality), upload, watching.len(), limit);
        let is_same = self.light.as_ref().is_some_and(|light| {
            let on_air = light.publisher.stats().codec;
            let serves = light.codecs == codecs
                || on_air.is_some_and(|it| still_serves(it, &light.codecs, &codecs));
            light.quality == quality && serves
        });
        if !is_same {
            // A anterior termina antes: algumas placas limitam os codificadores abertos.
            self.light = None;
            let before = self.stats().map_or(Duration::ZERO, |it| it.delay);
            let publisher = self.start(quality, codecs.clone(), bitrate, true, room);
            self.light = Some(Light { publisher, codecs, quality, bitrate, before, slow: None });
        }
        let ids: Vec<_> = people.iter().map(|person| person.id).collect();
        let is_new = ids.iter().any(|id| !self.lit.0.contains(id));
        let is_other = self.lit.0 != ids || is_noticeable(self.lit.1, bitrate);
        if let Some(light) = self.light.as_mut().filter(|it| is_noticeable(it.bitrate, bitrate)) {
            light.publisher.set_bitrate(bitrate);
            light.bitrate = bitrate;
        }
        if is_other {
            let has_left = self.lit.0.iter().any(|id| !ids.contains(id));
            room.lighten(ids.clone(), bitrate);
            self.lit = (ids, bitrate);
            if has_left {
                self.request_keyframe();
            }
        }
        if is_new {
            self.request_light_keyframe();
        }
        people.len()
    }

    /// Uma placa que não dá conta das duas volta a fazer só a de todos.
    fn watch_the_card(&mut self) {
        let Some(delay) = self.stats().map(|it| it.delay) else { return };
        let Some(light) = &mut self.light else { return };
        let is_slow = delay > TOO_SLOW.max(light.before * 3);
        light.slow = is_slow.then(|| light.slow.unwrap_or_else(Instant::now));
        let is_too_much = light.slow.is_some_and(|at| at.elapsed() > SLOW_FOR);
        if is_too_much || light.publisher.ended().is_some() {
            nekoyobu_network::trace_line("a placa não dá conta da versão mais leve: uma só");
            self.is_single = true;
        }
    }

    fn start(
        &self,
        quality: Quality,
        codecs: Vec<Codec>,
        bitrate: u32,
        is_light: bool,
        room: &Room,
    ) -> Publisher {
        let wanted = Broadcast {
            source: self.choice.source.clone(),
            region: self.choice.region,
            quality,
            codecs,
            bitrate,
            device: self.choice.device.clone(),
            mirror: (!is_light).then(|| self.mirror.clone()),
        };
        let media = room.media();
        Publisher::start(wanted, move |encoded| {
            let lane = Lane { is_light, is_whole: encoded.is_whole };
            let (at, codec) = (encoded.captured_at, encoded.codec);
            media.picture_in(Feed::Screen, lane, at, codec, encoded.data);
        })
    }

    fn publish(&mut self, codecs: Vec<Codec>, bitrate: u32, room: &Room) {
        // O anterior termina antes: algumas placas limitam os codificadores abertos.
        self.publisher = None;
        self.bitrate = bitrate;
        let publisher = self.start(self.quality(), codecs.clone(), bitrate, false, room);
        self.publisher = Some((publisher, codecs));
    }

    /// A janela mudou de tamanho: recomeça no tamanho novo, depois que ela parar de mudar.
    fn follow_size(&mut self) {
        let (at, before) = self.measured;
        if at.elapsed() < MEASURE_EVERY {
            return;
        }
        let Some(now) = measure(self.choice.source.id) else { return };
        self.measured = (Instant::now(), now);
        if now == before && now != self.choice.source.size {
            let quality = self.quality();
            let output = |size| quality.output(region_size(self.choice.region, size));
            let changed = output(now) != output(self.choice.source.size);
            self.choice.source.size = now;
            if changed {
                (self.publisher, self.light) = (None, None);
            }
        }
    }

    fn announce(&mut self, room: &Room, target: u32) {
        let stream = Stream {
            size: self.chosen().output(self.choice.size()),
            fps: self.chosen().fps,
            has_sound: self.has_sound(),
        };
        if self.announced != Some((stream, target)) {
            self.announced = Some((stream, target));
            room.share(Feed::Screen, Some(stream), target);
        }
    }

    fn play(&mut self, room: &Room) -> Option<Trouble> {
        let trouble = match &self.playing {
            Playing::Off if self.has_sound() => {
                self.playing = Playing::Opening(open(self.choice.sound.clone(), room));
                return None;
            }
            Playing::Opening(answer) => match answer.try_recv() {
                Ok(Ok(sound)) => {
                    sound.set_muted(self.muted);
                    self.playing = Playing::On(sound);
                    return None;
                }
                Ok(Err(reason)) => reason,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => "o som parou".to_owned(),
            },
            Playing::On(sound) if sound.has_failed() => "o som parou".to_owned(),
            _ => return None,
        };
        self.playing = Playing::Broken;
        Some(Trouble::Silent(trouble))
    }
}

fn open(sound: Sound, room: &Room) -> Receiver<Result<ScreenSound, String>> {
    let (answer, received) = channel();
    let media = room.media();
    thread::spawn(move || {
        let send = move |at, packet: &[u8]| media.sound(at, packet);
        let opened = match sound {
            Sound::Programs(processes) => ScreenSound::programs(&processes, send),
            Sound::Computer | Sound::Nothing => ScreenSound::computer(send),
        };
        let _ = answer.send(opened.map_err(|error| error.to_string()));
    });
    received
}

/// O que esta pessoa quer de uma tela com esta qualidade.
fn wish(chosen: Quality, source: (u32, u32), taste: Taste) -> Quality {
    let lines = chosen.output(source).1;
    // Pedir mais do que há é pedir a que há.
    let height = taste.height.filter(|it| *it < lines).or(chosen.height);
    Quality { height, fps: taste.fps.unwrap_or(chosen.fps).clamp(1, chosen.fps) }
}

/// A de todos e a mais leve. A primeira é a maior que alguém quer. Quem quer menos fica com a segunda, que é a maior
/// das outras: mais versões que duas pesariam na placa de quem joga.
fn plan(chosen: Quality, source: (u32, u32), tastes: &[Taste]) -> (Quality, Option<Quality>) {
    let mut all: Vec<_> = tastes.iter().map(|taste| wish(chosen, source, *taste)).collect();
    all.sort_by_key(|quality| std::cmp::Reverse(quality.bitrate(source, Codec::H264)));
    let first = all.first().copied().unwrap_or(chosen);
    let cost = |quality: &Quality| quality.bitrate(source, Codec::H264);
    let second = all.into_iter().find(|quality| cost(quality) < cost(&first));
    (first, second.filter(|_| SPLITS))
}

/// A que não passa de nenhuma das duas.
fn lesser(one: Quality, other: Quality, source: (u32, u32)) -> Quality {
    let is_shorter = one.output(source).1 <= other.output(source).1;
    let height = if is_shorter { one.height } else { other.height };
    Quality { height, fps: one.fps.min(other.fps) }
}

/// Quem escolhe uma taxa baixa quer a resolução assim mesmo. Só a falta de conexão a reduz.
fn in_proportion(available: u32, target: u32, ideal: u32) -> u32 {
    if target >= ideal {
        return available;
    }
    let scaled = u64::from(available) * u64::from(ideal) / u64::from(target.max(1));
    u32::try_from(scaled).unwrap_or(u32::MAX)
}

pub const fn is_noticeable(before: u32, now: u32) -> bool {
    before.abs_diff(now) > before / 100 * NOTICEABLE
}

/// Formatos que todos os que assistem conseguem ver, do preferido ao reserva. Nunca vazio.
pub fn common(format: VideoFormat, watching: &[&Person]) -> Vec<Codec> {
    let mut codecs = match format {
        VideoFormat::Automatic => vec![Codec::Av1, Codec::H264],
        // Se a placa ou alguém não aceitar o escolhido, o outro serve.
        VideoFormat::Av1 => vec![Codec::Av1, Codec::H264],
        VideoFormat::H264 => vec![Codec::H264],
    };
    codecs.retain(|codec| watching.iter().all(|person| person.plays.contains(codec)));
    if codecs.is_empty() { vec![Codec::H264] } else { codecs }
}

/// O formato em uso continua sendo o melhor para quem assiste agora. Recomeçar faria a imagem de todos
/// parar por um instante.
fn still_serves(used: Codec, before: &[Codec], now: &[Codec]) -> bool {
    let better = now.iter().take_while(|codec| **codec != used);
    now.contains(&used) && better.into_iter().all(|codec| before.contains(codec))
}

/// Taxa para cada pessoa: a desejada, se couber no limite de envio e na conexão mais lenta.
pub fn share(target: u32, upload: u32, watching: usize, slowest: Option<u32>) -> u32 {
    let people = u32::try_from(watching).unwrap_or(1).max(1);
    let room = (upload / people).saturating_sub(SOUND_SHARE);
    target.min(room).min(slowest.unwrap_or(target)).max(300_000)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// O servidor diz o máximo, e quem escolheu menos continua com menos.
    #[test]
    fn a_ceiling_only_lowers() {
        let of = |height, fps| Quality { height, fps };
        let (source, most) = ((2560, 1440), of(Some(1080), 60));
        for (chosen, expected) in [
            (of(None, 90), most),
            (of(Some(1440), 30), of(Some(1080), 30)),
            (of(Some(720), 90), of(Some(720), 60)),
            (of(Some(720), 30), of(Some(720), 30)),
        ] {
            assert_eq!(lesser(chosen, most, source), expected);
        }
        // Uma janela menor que o teto fica do tamanho dela.
        assert_eq!(lesser(of(None, 60), most, (1280, 720)).output((1280, 720)), (1280, 720));
    }

    #[test]
    fn repeated_requests_bring_one_picture_and_none_is_forgotten() {
        let (mut keyframes, start) = (Keyframes::default(), Instant::now());
        let mut at = |asks: bool, millis| {
            if asks {
                keyframes.ask();
            }
            keyframes.is_due(start + Duration::from_millis(millis))
        };
        assert!(!at(false, 0) && at(true, 0));
        // Chegou cedo: espera a vez, sem precisar de outro pedido.
        assert!(!at(true, 300) && !at(true, 600) && !at(false, 900));
        assert!(at(false, 1000) && !at(false, 2500) && at(true, 2600));
    }

    #[test]
    fn each_one_gets_at_most_what_they_asked() {
        let (chosen, source) = (Quality { height: Some(1440), fps: 90 }, (2560, 1440));
        let taste = |height, fps| Taste { height, fps };
        let quality = |height, fps| Quality { height: Some(height), fps };
        let plan = |tastes: &[Taste]| plan(chosen, source, tastes);
        let all = Taste::default();
        assert_eq!(plan(&[]), (chosen, None));
        assert_eq!(plan(&[all, all]), (chosen, None));
        // Pedir mais do que há não muda nada.
        assert_eq!(plan(&[taste(Some(2160), Some(144)), all]), (chosen, None));
        let small = taste(Some(720), Some(30));
        let light = SPLITS.then_some(quality(720, 30));
        assert_eq!(plan(&[small, all, small]), (chosen, light));
        // Ninguém quer a maior: ela não é feita.
        assert_eq!(plan(&[small, small]), (quality(720, 30), None));
        // Três gostos, duas versões: a segunda é a maior das menores.
        let middle = taste(Some(1080), None);
        assert_eq!(plan(&[small, all, middle]), (chosen, SPLITS.then_some(quality(1080, 90))));
        assert_eq!(plan(&[small, middle]), (quality(1080, 90), light));
        // A conexão já reduziu a de todos: a mais leve nunca passa dela.
        assert_eq!(lesser(quality(1080, 90), quality(720, 60), source), quality(720, 60));
        assert_eq!(lesser(quality(720, 90), quality(1080, 60), source), quality(720, 60));
    }

    #[test]
    fn whoever_arrives_only_restarts_the_picture_when_needed() {
        const ALL: [Codec; 2] = [Codec::Av1, Codec::H264];
        const LEAST: [Codec; 1] = [Codec::H264];
        assert!(still_serves(Codec::Av1, &ALL, &ALL) && still_serves(Codec::H264, &ALL, &LEAST));
        // A placa não fez AV1: a lista maior não muda nada. Quem chegou não abre o que está no ar.
        assert!(still_serves(Codec::H264, &ALL, &ALL) && !still_serves(Codec::Av1, &ALL, &LEAST));
        // Saiu quem não abria o melhor.
        assert!(!still_serves(Codec::H264, &LEAST, &ALL));
    }

    #[test]
    fn a_low_fixed_rate_is_not_a_bad_connection() {
        // Pediu 3 onde o ideal é 8: com os 3 chegando, nada falta. Com metade, falta metade.
        assert_eq!(in_proportion(3_000_000, 3_000_000, 8_000_000), 8_000_000);
        assert_eq!(in_proportion(1_500_000, 3_000_000, 8_000_000), 4_000_000);
        assert_eq!(in_proportion(10_000_000, 20_000_000, 8_000_000), 10_000_000);
    }

    #[test]
    fn upload_is_split_and_slowest_connection_rules() {
        assert_eq!(share(8_000_000, 40_000_000, 1, None), 8_000_000);
        assert_eq!(share(8_000_000, 40_000_000, 8, None), 4_800_000);
        assert_eq!(share(8_000_000, 40_000_000, 2, Some(3_000_000)), 3_000_000);
        assert_eq!(share(8_000_000, 5_000_000, 9, None), 355_555);
        assert_eq!(share(8_000_000, 1_000_000, 9, None), 300_000);
        assert_eq!(capacity(40_000_000, 5_000_000), 7);
        assert_eq!(capacity(5_000_000, 8_000_000), 0);
    }
}
