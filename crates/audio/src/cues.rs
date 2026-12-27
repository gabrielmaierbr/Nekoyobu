//! Sons do programa, tocados só no fone de quem usa. Nunca entram na voz enviada.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use rtrb::{Consumer, Producer, RingBuffer};

use crate::keeper::Keeper;
use crate::platform::{self, Flow};

macro_rules! cues {
    ($($name:ident => $file:literal),+ $(,)?) => {
        /// Um evento com som. Os arquivos são conferidos nos testes.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Cue { $($name),+ }

        impl Cue {
            pub const ALL: &[Self] = &[$(Self::$name),+];

            /// O nome dele nos arquivos da pessoa. Não muda.
            pub const fn name(self) -> &'static str {
                match self { $(Self::$name => $file),+ }
            }

            const fn file(self) -> &'static [u8] {
                match self {
                    $(Self::$name => include_bytes!(concat!("../../../assets/sounds/", $file, ".wav"))),+
                }
            }
        }
    };
}

cues! {
    CallJoinSelf => "call_join_self",
    CallJoinPeer => "call_join_peer",
    CallLeaveSelf => "call_leave_self",
    CallLeavePeer => "call_leave_peer",
    CallEnded => "call_ended",
    FriendCall => "ringing",
    JoinRequest => "join_request",
    FriendRequest => "friend_request",
    MicOn => "mic_on",
    MicOff => "mic_off",
    DeafenOn => "deafen_on",
    DeafenOff => "deafen_off",
    CameraOnSelf => "camera_on_self",
    CameraOffSelf => "camera_off_self",
    CameraOnPeer => "camera_on_peer",
    CameraOffPeer => "camera_off_peer",
    ScreenStopSelf => "screen_stop_self",
    ScreenStartPeer => "screen_start_peer",
    ScreenStopPeer => "screen_stop_peer",
    ScreenAudioOnSelf => "screen_audio_on_self",
    ScreenAudioOffSelf => "screen_audio_off_self",
    MessageGroup => "message_group",
    MessagePrivate => "message_private",
    FileOffer => "file_offer",
    FileComplete => "file_complete",
}

impl Cue {
    /// Amostras mono em 48 kHz. Um arquivo fora do formato vira silêncio, não erro.
    fn samples(self) -> &'static [f32] {
        static SAMPLES: OnceLock<Vec<Vec<f32>>> = OnceLock::new();
        let all = SAMPLES.get_or_init(|| {
            Cue::ALL.iter().map(|cue| parse(cue.file()).unwrap_or_default()).collect()
        });
        &all[self as usize]
    }
}

/// Lê WAV PCM de 16 bits, mono, 48 kHz. `None` para qualquer outro formato.
fn parse(file: &[u8]) -> Option<Vec<f32>> {
    let mut rest = file.strip_prefix(b"RIFF")?.get(4..)?.strip_prefix(b"WAVE")?;
    let mut is_supported = false;
    loop {
        let (name, body) = (rest.get(..4)?, rest.get(8..)?);
        let len = u32::from_le_bytes(rest.get(4..8)?.try_into().ok()?) as usize;
        let chunk = body.get(..len)?;
        match name {
            b"fmt " => {
                let number =
                    |at: usize| Some(u16::from_le_bytes(chunk.get(at..at + 2)?.try_into().ok()?));
                let rate = u32::from_le_bytes(chunk.get(4..8)?.try_into().ok()?);
                is_supported =
                    number(0)? == 1 && number(2)? == 1 && rate == 48_000 && number(14)? == 16;
            }
            b"data" if is_supported => {
                let (samples, _) = chunk.as_chunks::<2>();
                let sample = |bytes: &[u8; 2]| f32::from(i16::from_le_bytes(*bytes)) / 32768.0;
                return Some(samples.iter().map(sample).collect());
            }
            _ => {}
        }
        rest = body.get(len + len % 2..)?;
    }
}

/// Sons tocando ao mesmo tempo. O mais antigo cede a vez.
const VOICES: usize = 4;

/// O que se pede para tocar.
enum Request {
    Cue(Cue),
    /// O som que a pessoa pôs no lugar de um aviso.
    Own(Arc<[f32]>),
    /// O toque de chamada dela, ou o de sempre.
    Ring(Option<Arc<[f32]>>),
    /// Um som do grupo, que tem o volume dele. Quem pede fica com outra cópia: a última nunca acaba
    /// aqui, onde liberar memória atrasaria o som.
    Jingle(Arc<[f32]>),
}

/// Algo tocando.
enum Playing {
    Cue(&'static [f32]),
    Own(Arc<[f32]>),
    Jingle(Arc<[f32]>),
}

struct Mixer {
    requests: Consumer<Request>,
    playing: [Option<(Playing, usize)>; VOICES],
    next: usize,
    /// O toque de chamada, que se repete até alguém responder.
    ringing: Arc<AtomicBool>,
    ring: Option<usize>,
    own_ring: Option<Arc<[f32]>>,
    /// De 0 a 1: parar no meio do toque faria um estalo.
    ring_volume: f32,
}

/// Silêncio entre um toque e outro, e quanto o som desce por amostra ao parar.
const REST: usize = 38_400;
const FADE: f32 = 1.0 / 4_800.0;

impl Mixer {
    fn new(requests: Consumer<Request>, ringing: Arc<AtomicBool>) -> Self {
        let playing = [const { None }; VOICES];
        Self { requests, playing, next: 0, ringing, ring: None, own_ring: None, ring_volume: 0.0 }
    }

    fn ring(&mut self) -> f32 {
        let Some(at) = &mut self.ring else { return 0.0 };
        let samples = self.own_ring.as_deref().unwrap_or_else(|| Cue::FriendCall.samples());
        let sample = samples.get(*at).copied().unwrap_or(0.0) * self.ring_volume;
        *at = if *at + 1 >= samples.len() + REST { 0 } else { *at + 1 };
        if !self.ringing.load(Ordering::Relaxed) {
            self.ring_volume -= FADE;
            if self.ring_volume <= 0.0 {
                self.ring = None;
            }
        }
        sample
    }

    /// `volume` é o dos avisos, e `jingles`, o dos sons do grupo.
    fn fill(&mut self, output: &mut [f32], channels: usize, volume: f32, jingles: f32) {
        if self.ringing.load(Ordering::Relaxed) && self.ring.is_none() {
            (self.ring, self.ring_volume) = (Some(0), 1.0);
        }
        while let Ok(request) = self.requests.pop() {
            let new = match request {
                Request::Cue(cue) => Playing::Cue(cue.samples()),
                Request::Own(samples) => {
                    // Podem ser compridos: ligar e desligar o microfone não os empilha.
                    for slot in &mut self.playing {
                        slot.take_if(|(it, _)| matches!(it, Playing::Own(_)));
                    }
                    Playing::Own(samples)
                }
                Request::Ring(samples) => {
                    self.own_ring = samples;
                    self.ring = self.ring.map(|_| 0);
                    continue;
                }
                Request::Jingle(samples) => Playing::Jingle(samples),
            };
            self.playing[self.next] = Some((new, 0));
            self.next = (self.next + 1) % VOICES;
        }
        for frame in output.chunks_exact_mut(channels) {
            let mut sum = self.ring() * volume;
            for slot in &mut self.playing {
                let Some((playing, position)) = slot else { continue };
                let (samples, volume) = match playing {
                    Playing::Cue(samples) => (*samples, volume),
                    Playing::Own(samples) => (&**samples, volume),
                    Playing::Jingle(samples) => (&**samples, jingles),
                };
                if let Some(sample) = samples.get(*position) {
                    sum += sample * volume;
                    *position += 1;
                } else {
                    *slot = None;
                }
            }
            frame.fill(sum.clamp(-1.0, 1.0));
        }
    }
}

/// Saída própria dos sons, que continua depois que a chamada fecha.
pub struct Cues {
    requests: Producer<Request>,
    volume: Arc<AtomicU8>,
    jingles: Arc<AtomicU8>,
    ringing: Arc<AtomicBool>,
    output: Keeper,
    /// Os que a pessoa trocou, no lugar de cada um.
    own: Vec<Option<Arc<[f32]>>>,
    /// Os que saíram. A última cópia nunca acaba na thread de áudio, onde soltar memória atrasaria o som.
    gone: Vec<Arc<[f32]>>,
}

/// Um som da pessoa é nivelado como os dos servidores, que são mais fortes que os avisos.
const OWN: f32 = 0.7;

impl Cues {
    /// `volume` vai de 0 a 100.
    pub fn open(device: Option<String>, volume: u8) -> Self {
        let (requests, received) = RingBuffer::new(16);
        // Preparar os sons aqui evita trabalho na thread de áudio.
        let _ = Cue::ALL[0].samples();
        let ringing = Arc::new(AtomicBool::new(false));
        let mixer = Mixer::new(received, ringing.clone());
        let mixer = Arc::new(Mutex::new(mixer));
        let volume = Arc::new(AtomicU8::new(volume));
        let jingles = Arc::new(AtomicU8::new(100));
        let loudness = (volume.clone(), jingles.clone());
        let output = Keeper::start(Flow::Output, device, move |device| {
            let (mixer, loudness) = (mixer.clone(), loudness.clone());
            platform::play(
                device,
                2,
                Box::new(move |data, channels, _| {
                    let read = |it: &AtomicU8| f32::from(it.load(Ordering::Relaxed)) / 100.0;
                    let (volume, jingles) = (read(&loudness.0), read(&loudness.1));
                    let mut mixer = mixer.lock().unwrap_or_else(PoisonError::into_inner);
                    mixer.fill(data, channels, volume, jingles);
                }),
            )
        });
        let own = vec![None; Cue::ALL.len()];
        Self { requests, volume, jingles, ringing, output, own, gone: Vec::new() }
    }

    pub fn play(&mut self, cue: Cue) {
        // Fila cheia: melhor perder um aviso que acumular.
        let request = match &self.own[cue as usize] {
            Some(own) => Request::Own(own.clone()),
            None => Request::Cue(cue),
        };
        let _ = self.requests.push(request);
    }

    /// Põe o som da pessoa no lugar deste, ou volta ao de sempre.
    pub fn replace(&mut self, cue: Cue, sound: Option<&[f32]>) {
        let sound: Option<Arc<[f32]>> = sound.map(|all| all.iter().map(|it| it * OWN).collect());
        self.gone.retain(|it| Arc::strong_count(it) > 1);
        self.gone.extend(std::mem::replace(&mut self.own[cue as usize], sound.clone()));
        if cue == Cue::FriendCall {
            let _ = self.requests.push(Request::Ring(sound));
        }
    }

    /// Todos voltam aos de sempre.
    pub fn restore(&mut self) {
        for cue in Cue::ALL {
            if self.own[*cue as usize].is_some() {
                self.replace(*cue, None);
            }
        }
    }

    /// Um som do grupo. Quem chama precisa guardar uma cópia enquanto ele toca.
    pub fn play_jingle(&mut self, samples: &Arc<[f32]>) {
        let _ = self.requests.push(Request::Jingle(samples.clone()));
    }

    /// O volume dos sons do grupo, de 0 a 100.
    pub fn set_jingles(&self, volume: u8) {
        self.jingles.store(volume.min(100), Ordering::Relaxed);
    }

    /// O toque de chamada, até ser desligado.
    pub fn ring(&self, on: bool) {
        self.ringing.store(on, Ordering::Relaxed);
    }

    pub fn set_volume(&self, volume: u8) {
        self.volume.store(volume.min(100), Ordering::Relaxed);
    }

    pub fn choose_output(&self, device: Option<String>) {
        self.output.choose(device);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_valid_short_and_audible() {
        assert_eq!(Cue::ALL.len(), 25);
        for cue in Cue::ALL {
            let samples = parse(cue.file()).unwrap_or_else(|| panic!("{cue:?} fora do formato"));
            // O toque de chamada é o único comprido.
            let most = if *cue == Cue::FriendCall { 240_000 } else { 48_000 };
            assert!((4_800..=most).contains(&samples.len()), "{cue:?}: {}", samples.len());
            let peak = samples.iter().fold(0.0_f32, |peak, sample| peak.max(sample.abs()));
            assert!((0.05..1.0).contains(&peak), "{cue:?}: {peak}");
        }
    }

    #[test]
    fn requests_invites_and_private_messages_have_distinct_sounds() {
        let cues = [Cue::FriendCall, Cue::JoinRequest, Cue::FriendRequest, Cue::MessagePrivate];
        for (index, cue) in cues.iter().enumerate() {
            for other in &cues[..index] {
                assert!(cue.samples() != other.samples(), "{cue:?} e {other:?} usam o mesmo som");
            }
        }
    }

    #[test]
    fn broken_files_are_refused() {
        let good = Cue::MicOn.file();
        assert!(parse(&good[..100]).is_none());
        assert!(parse(b"").is_none());
        let mut stereo = good.to_vec();
        stereo[22] = 2;
        assert!(parse(&stereo).is_none());
    }

    /// O toque se repete até alguém responder, e para sem estalo.
    #[test]
    fn a_call_rings_until_it_is_answered() {
        let (_requests, received) = RingBuffer::new(16);
        let ringing = Arc::new(AtomicBool::new(true));
        let mut mixer = Mixer::new(received, ringing.clone());
        let turn = Cue::FriendCall.samples().len() + REST;
        let mut output = vec![0.0; turn * 2];
        mixer.fill(&mut output, 1, 1.0, 1.0);
        assert!(output[..turn] == output[turn..] && output[..turn] != vec![0.0; turn]);
        ringing.store(false, Ordering::Relaxed);
        let mut output = vec![0.0; 9_600];
        mixer.fill(&mut output, 1, 1.0, 1.0);
        assert!(mixer.ring.is_none() && output[4_900..].iter().all(|it| *it == 0.0));
    }

    #[test]
    fn mixes_overlapping_sounds_then_goes_silent() {
        let (mut requests, received) = RingBuffer::new(16);
        let mut mixer = Mixer::new(received, Arc::default());
        requests.push(Request::Cue(Cue::MicOn)).unwrap();
        requests.push(Request::Cue(Cue::MicOff)).unwrap();
        let mut output = vec![0.0; 960];
        mixer.fill(&mut output, 2, 0.5, 1.0);
        let expected = (Cue::MicOn.samples()[300] + Cue::MicOff.samples()[300]) * 0.5;
        assert!((output[600] - expected).abs() < 1e-6 && (output[601] - expected).abs() < 1e-6);
        for _ in 0..100 {
            mixer.fill(&mut output, 2, 0.5, 1.0);
        }
        assert_eq!(output, vec![0.0; 960]);
        assert!(mixer.playing.iter().all(Option::is_none));
    }

    /// O som da pessoa toca no volume dos avisos, sem se empilhar, e o toque também pode ser dela.
    #[test]
    fn a_sound_of_ones_own_takes_the_place() {
        let (mut requests, received) = RingBuffer::new(16);
        let ringing = Arc::new(AtomicBool::new(false));
        let mut mixer = Mixer::new(received, ringing.clone());
        let sound: Arc<[f32]> = vec![0.5; 100].into();
        for _ in 0..3 {
            requests.push(Request::Own(sound.clone())).unwrap();
        }
        let mut output = vec![0.0; 200];
        mixer.fill(&mut output, 1, 0.5, 0.0);
        assert!(output[..100].iter().all(|it| (it - 0.25).abs() < 1e-6), "um de cada vez");
        assert!(output[100..].iter().all(|it| *it == 0.0));
        requests.push(Request::Ring(Some(sound.clone()))).unwrap();
        ringing.store(true, Ordering::Relaxed);
        mixer.fill(&mut output, 1, 1.0, 0.0);
        assert!(output[..100].iter().all(|it| (it - 0.5).abs() < 1e-6));
        requests.push(Request::Ring(None)).unwrap();
        mixer.fill(&mut output, 1, 1.0, 0.0);
        assert_eq!(output[..200], Cue::FriendCall.samples()[..200], "e volta ao de sempre");
        let mut names: Vec<_> = Cue::ALL.iter().map(|cue| cue.name()).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Cue::ALL.len());
    }

    #[test]
    fn a_jingle_has_its_own_volume_and_ends() {
        let (mut requests, received) = RingBuffer::new(16);
        let mut mixer = Mixer::new(received, Arc::default());
        let sound: Arc<[f32]> = vec![0.5; 100].into();
        requests.push(Request::Jingle(sound.clone())).unwrap();
        let mut output = vec![0.0; 200];
        mixer.fill(&mut output, 1, 0.0, 0.5);
        assert!(output[..100].iter().all(|it| (it - 0.25).abs() < 1e-6));
        assert!(output[100..].iter().all(|it| *it == 0.0) && mixer.playing[0].is_none());
        assert_eq!(Arc::strong_count(&sound), 1);
    }
}
