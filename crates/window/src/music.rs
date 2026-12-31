//! A música que toca no Spotify ou no YT Music (pelo ytm-rs) deste computador, pelo que o próprio
//! sistema já mostra nos controles de mídia.
//!
//! Só desses dois, a pedido do usuário. Outros programas também aparecem ali, como um navegador, com o nome do
//! vídeo ou da página: nada deles é lido.

use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// Os programas que contam.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Player {
    #[default]
    Spotify,
    /// O [ytm-rs](https://github.com/grapedjuice/ytm-rs), que não é do Google. No navegador, o YT Music
    /// não se distingue de qualquer outra página.
    YouTube,
}

/// Uma faixa, tocando ou pausada.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Track {
    pub player: Player,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Em que ponto está, e quanto dura. Zero, o programa não diz.
    pub at: Duration,
    pub length: Duration,
    pub is_paused: bool,
}

/// O que se pede a um deles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Back,
    /// Pausa ou continua.
    Toggle,
    Next,
}

impl Track {
    pub fn is_same(&self, other: &Self) -> bool {
        self.player == other.player
            && (&self.title, &self.artist, &self.album)
                == (&other.title, &other.artist, &other.album)
    }
}

/// Maior que qualquer capa de verdade.
#[cfg(not(target_os = "macos"))]
const MOST_COVER: usize = 4 * 1024 * 1024;

/// Qual deles é, pelo nome que o programa dá ao sistema. O do Spotify muda conforme veio da loja ou do
/// site. O outro não dá nenhum, e o Windows usa o do arquivo, às vezes com a pasta.
#[cfg(any(windows, test))]
fn player_of(id: &str) -> Option<Player> {
    let id = id.to_lowercase();
    if id.starts_with("spotify") {
        return Some(Player::Spotify);
    }
    let file = id.rsplit(['\\', '/']).next()?;
    let name = file.strip_suffix(".exe").unwrap_or(file);
    (name == "ytm-rs").then_some(Player::YouTube)
}

/// Quem toca, do que toca há mais tempo ao último, e o último que já se viu tocar.
#[derive(Default)]
struct Order {
    playing: Vec<Player>,
    last: Option<Player>,
}

impl Order {
    const fn new() -> Self {
        Self { playing: Vec::new(), last: None }
    }
}

/// Com os dois tocando, vale o que começou por último. Com os dois parados, o que parou por último: um que
/// ninguém ouviu desde que o programa abriu não conta.
fn latest(tracks: Vec<Track>, order: &mut Order) -> Option<Track> {
    let is_on = |player: Player| tracks.iter().any(|it| it.player == player && !it.is_paused);
    order.playing.retain(|player| is_on(*player));
    for track in tracks.iter().filter(|it| !it.is_paused) {
        if !order.playing.contains(&track.player) {
            order.playing.push(track.player);
        }
    }
    order.last = order.playing.last().copied().or(order.last);
    tracks.into_iter().find(|it| Some(it.player) == order.last)
}

/// O que toca agora. Leva alguns milésimos: rodar fora da tela.
pub fn track() -> Option<Track> {
    static ORDER: Mutex<Order> = Mutex::new(Order::new());
    latest(system::tracks(), &mut ORDER.lock().unwrap_or_else(PoisonError::into_inner))
}

/// A imagem da capa desta faixa, em JPEG ou PNG. `None` se ela já mudou ou não tem uma.
pub fn cover(of: &Track) -> Option<Vec<u8>> {
    system::cover(of)
}

/// Aperta um botão dele. Leva um instante: rodar fora da tela.
pub fn press(player: Player, what: Press) {
    system::press(player, what);
}

#[cfg(windows)]
mod system {
    use std::time::{Duration, SystemTime, UNIX_EPOCH};

    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};

    use super::{MOST_COVER, Player, Press, Track, player_of};

    /// De 1601 a 1970, em passos de cem nanossegundos.
    const EPOCH: i64 = 116_444_736_000_000_000;

    fn span(ticks: i64) -> Duration {
        Duration::from_nanos(u64::try_from(ticks).unwrap_or(0).saturating_mul(100))
    }

    /// As dos programas que contam, tocando ou pausadas, e se é isso.
    fn sessions() -> Vec<(Player, Session, bool)> {
        let all = || Manager::RequestAsync().ok()?.join().ok()?.GetSessions().ok();
        let ours = |session: Session| {
            let id = session.SourceAppUserModelId().ok()?;
            let player = player_of(&id.to_string_lossy())?;
            let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
            let is_paused = status == Status::Paused;
            (is_paused || status == Status::Playing).then_some((player, session, is_paused))
        };
        all().into_iter().flatten().filter_map(ours).collect()
    }

    fn read(player: Player, session: &Session, is_paused: bool) -> Option<Track> {
        let about = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let text = |it: windows::core::Result<windows::core::HSTRING>| {
            it.map(|it| it.to_string_lossy()).unwrap_or_default()
        };
        let title = text(about.Title());
        if title.is_empty() {
            return None;
        }
        let line = session.GetTimelineProperties().ok()?;
        let start = line.StartTime().ok()?.Duration;
        let length = span(line.EndTime().ok()?.Duration.saturating_sub(start));
        let said = span(line.Position().ok()?.Duration.saturating_sub(start));
        // O programa só diz de vez em quando onde está: conta o que passou desde então.
        let told = line.LastUpdatedTime().ok()?.UniversalTime.saturating_sub(EPOCH);
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let since =
            if told > 0 && !is_paused { now.saturating_sub(span(told)) } else { Duration::ZERO };
        let at = said + since;
        let at = if length.is_zero() { at } else { at.min(length) };
        let (artist, album) = (text(about.Artist()), text(about.AlbumTitle()));
        Some(Track { player, title, artist, album, at, length, is_paused })
    }

    pub fn tracks() -> Vec<Track> {
        let read = |(player, session, is_paused): &(Player, Session, bool)| {
            read(*player, session, *is_paused)
        };
        sessions().iter().filter_map(read).collect()
    }

    pub fn press(player: Player, what: Press) {
        let Some((_, session, _)) = sessions().into_iter().find(|it| it.0 == player) else {
            return;
        };
        let asked = match what {
            Press::Back => session.TrySkipPreviousAsync(),
            Press::Toggle => session.TryTogglePlayPauseAsync(),
            Press::Next => session.TrySkipNextAsync(),
        };
        let _ = asked.and_then(|asked| asked.join());
    }

    pub fn cover(of: &Track) -> Option<Vec<u8>> {
        let (_, session, is_paused) = sessions().into_iter().find(|it| it.0 == of.player)?;
        if !read(of.player, &session, is_paused)?.is_same(of) {
            return None;
        }
        let about = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
        let stream = about.Thumbnail().ok()?.OpenReadAsync().ok()?.join().ok()?;
        let size = u32::try_from(stream.Size().ok()?).ok()?;
        if size == 0 || size as usize > MOST_COVER {
            return None;
        }
        let buffer = Buffer::Create(size).ok()?;
        let read = stream.ReadAsync(&buffer, size, InputStreamOptions::None).ok()?.join().ok()?;
        let mut data = vec![0; read.Length().ok()? as usize];
        DataReader::FromBuffer(&read).ok()?.ReadBytes(&mut data).ok()?;
        Some(data)
    }
}

#[cfg(target_os = "macos")]
mod system {
    use super::{Player, Press, Track};

    /// O ytm-rs não tem como ser ouvido aqui: só o Spotify conta a todos o que toca.
    pub fn tracks() -> Vec<Track> {
        crate::mac::track().into_iter().collect()
    }

    /// O Mac pergunta uma vez à pessoa se o Nekoyobu pode mandar no Spotify.
    pub fn press(player: Player, what: Press) {
        if player != Player::Spotify {
            return;
        }
        let what = match what {
            Press::Back => "previous track",
            Press::Toggle => "playpause",
            Press::Next => "next track",
        };
        let words = format!("tell application \"Spotify\" to {what}");
        let _ = std::process::Command::new("/usr/bin/osascript").args(["-e", &words]).status();
    }

    /// O Spotify só conta o endereço dela na internet, e ele não é visitado.
    pub const fn cover(_: &Track) -> Option<Vec<u8>> {
        None
    }
}

#[cfg(target_os = "linux")]
mod system {
    use std::collections::HashMap;
    use std::time::Duration;

    use zbus::{Connection, OwnedVariant};

    use super::{MOST_COVER, Player, Press, Track};

    type Values = HashMap<String, OwnedVariant>;

    /// Os outros programas têm outros nomes, e nem são perguntados.
    const PLAYERS: [(Player, &str); 2] = [
        (Player::Spotify, "org.mpris.MediaPlayer2.spotify"),
        (Player::YouTube, "org.mpris.MediaPlayer2.ytm_rs"),
    ];

    async fn ask(name: &str) -> Option<Values> {
        let bus = Connection::session().await.ok()?;
        let place = "/org/mpris/MediaPlayer2";
        let (all, get) = (Some("org.freedesktop.DBus.Properties"), "GetAll");
        let what = &("org.mpris.MediaPlayer2.Player",);
        let answer = bus.call_method(Some(name), place, all, get, what).await.ok()?;
        answer.body().deserialize().ok()
    }

    fn take<T: TryFrom<OwnedVariant>>(from: &mut Values, key: &str) -> Option<T> {
        T::try_from(from.remove(key)?).ok()
    }

    /// Uns dizem com sinal, e outros, sem.
    fn number(from: &mut Values, key: &str) -> Duration {
        let Some(value) = from.remove(key) else { return Duration::ZERO };
        let value = u64::try_from(&value).ok().or_else(|| {
            let signed = i64::try_from(&value).ok()?;
            u64::try_from(signed).ok()
        });
        Duration::from_micros(value.unwrap_or(0))
    }

    /// A faixa, e onde está a capa.
    fn read((player, name): (Player, &str)) -> Option<(Track, String)> {
        let mut all = zbus::block_on(ask(name))?;
        let is_paused = match take::<String>(&mut all, "PlaybackStatus")?.as_str() {
            "Playing" => false,
            "Paused" => true,
            _ => return None,
        };
        let at = number(&mut all, "Position");
        let mut about: Values = take(&mut all, "Metadata")?;
        let title: String = take(&mut about, "xesam:title").filter(|it: &String| !it.is_empty())?;
        let artists: Vec<String> = take(&mut about, "xesam:artist").unwrap_or_default();
        let length = number(&mut about, "mpris:length");
        let at = if length.is_zero() { at } else { at.min(length) };
        let album = take(&mut about, "xesam:album").unwrap_or_default();
        let cover = take(&mut about, "mpris:artUrl").unwrap_or_default();
        let artist = artists.join(", ");
        Some((Track { player, title, artist, album, at, length, is_paused }, cover))
    }

    pub fn press(player: Player, what: Press) {
        let Some((_, name)) = PLAYERS.into_iter().find(|it| it.0 == player) else { return };
        let what = match what {
            Press::Back => "Previous",
            Press::Toggle => "PlayPause",
            Press::Next => "Next",
        };
        let place = "/org/mpris/MediaPlayer2";
        let asked = async {
            let bus = Connection::session().await?;
            let of = Some("org.mpris.MediaPlayer2.Player");
            bus.call_method(Some(name), place, of, what, &()).await
        };
        let _ = zbus::block_on(asked);
    }

    pub fn tracks() -> Vec<Track> {
        PLAYERS.into_iter().filter_map(read).map(|(track, _)| track).collect()
    }

    /// Só a que já está neste computador. Buscar uma na internet contaria o meu IP a mais alguém.
    pub fn cover(of: &Track) -> Option<Vec<u8>> {
        let player = PLAYERS.into_iter().find(|(player, _)| *player == of.player)?;
        let (track, place) = read(player)?;
        let place = place.strip_prefix("file://").filter(|_| track.is_same(of))?;
        let size = std::fs::metadata(place).ok()?.len();
        (size <= MOST_COVER as u64).then(|| std::fs::read(place).ok()).flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_two_programs_count() {
        for id in ["Spotify.exe", "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify", "spotify"] {
            assert_eq!(player_of(id), Some(Player::Spotify), "{id}");
        }
        for id in ["ytm-rs.exe", "ytm-rs", r"C:\Programs\ytm-rs\YTM-RS.exe"] {
            assert_eq!(player_of(id), Some(Player::YouTube), "{id}");
        }
        let others =
            ["chrome.exe", "308046B0AF4A39CB", "firefox.instance_1_23", "MSEdge", "vlc", ""];
        for id in others.into_iter().chain([r"C:\ytm-rs\outro.exe", "ytm-rs-falso.exe"]) {
            assert_eq!(player_of(id), None, "{id}");
        }
    }

    #[test]
    fn the_last_one_to_start_is_shown() {
        let playing = |players: &[Player]| -> Vec<Track> {
            players.iter().map(|player| Track { player: *player, ..Track::default() }).collect()
        };
        let mut order = Order::default();
        let mut shown = |players: &[Player]| Some(latest(playing(players), &mut order)?.player);
        let (spotify, youtube) = (Player::Spotify, Player::YouTube);
        assert_eq!(shown(&[youtube]), Some(youtube));
        assert_eq!(shown(&[spotify, youtube]), Some(spotify));
        assert_eq!(shown(&[youtube, spotify]), Some(spotify), "a ordem do sistema não importa");
        assert_eq!(shown(&[youtube]), Some(youtube));
        assert_eq!(shown(&[]), None);
    }

    #[test]
    fn a_paused_one_stays_only_if_it_was_heard() {
        let track = |player, is_paused| Track { player, is_paused, ..Track::default() };
        let (spotify, youtube) = (Player::Spotify, Player::YouTube);
        let mut order = Order::default();
        let mut shown = |tracks: Vec<Track>| Some(latest(tracks, &mut order)?.player);
        assert_eq!(shown(vec![track(spotify, true)]), None, "parado desde antes");
        assert_eq!(shown(vec![track(spotify, false)]), Some(spotify));
        assert_eq!(shown(vec![track(youtube, true), track(spotify, true)]), Some(spotify));
        assert_eq!(shown(vec![track(youtube, false), track(spotify, true)]), Some(youtube));
        assert_eq!(shown(vec![track(youtube, false), track(spotify, false)]), Some(spotify));
        assert_eq!(shown(vec![track(youtube, false), track(spotify, true)]), Some(youtube));
    }

    #[cfg(target_os = "linux")]
    struct Spotify(&'static str);

    #[cfg(target_os = "linux")]
    #[zbus::interface(name = "org.mpris.MediaPlayer2.Player")]
    impl Spotify {
        #[zbus(property)]
        fn playback_status(&self) -> String {
            self.0.to_owned()
        }

        #[zbus(property)]
        fn position(&self) -> i64 {
            61_000_000
        }

        #[zbus(property)]
        fn metadata(&self) -> std::collections::HashMap<String, zbus::OwnedVariant> {
            let own = |value: zbus::Variant<'_>| value.try_to_owned().unwrap();
            [
                ("xesam:title", own("Uma faixa".into())),
                ("xesam:artist", own(vec!["Ana", "Leo"].into())),
                ("xesam:album", own("Um disco".into())),
                ("mpris:length", own(180_000_000_u64.into())),
                ("mpris:artUrl", own("https://exemplo.com/capa".into())),
            ]
            .map(|(key, value)| (key.to_owned(), value))
            .into()
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "precisa de um ambiente só dele: dbus-run-session"]
    fn a_player_on_linux_is_heard_only_while_it_plays() {
        assert_eq!(track(), None, "sem ele aberto");
        let open = |status, name: &'static str| {
            zbus::block_on(async {
                zbus::connection::Builder::session()
                    .name(name)
                    .serve_at("/org/mpris/MediaPlayer2", Spotify(status))
                    .build()
                    .await
            })
            .unwrap()
        };
        let other = open("Playing", "org.mpris.MediaPlayer2.firefox");
        assert_eq!(track(), None, "outro programa não conta");
        let paused = open("Paused", "org.mpris.MediaPlayer2.spotify");
        assert_eq!(track(), None, "parado desde antes");
        drop((other, paused));
        std::thread::sleep(Duration::from_millis(300));
        let _playing = open("Playing", "org.mpris.MediaPlayer2.spotify");
        let track = track().unwrap();
        assert_eq!((&*track.title, &*track.artist), ("Uma faixa", "Ana, Leo"));
        assert_eq!(track.album, "Um disco");
        assert_eq!((track.at.as_secs(), track.length.as_secs()), (61, 180));
        assert_eq!(cover(&track), None, "uma capa da internet não é buscada");
        let _other = open("Playing", "org.mpris.MediaPlayer2.ytm_rs");
        assert_eq!(super::track().unwrap().player, Player::YouTube, "começou depois");
    }

    /// Com uma música tocando. Não mostra qual é.
    #[test]
    #[ignore = "olha o que toca neste computador"]
    fn what_plays_now_is_read() {
        let Some(track) = track() else { return println!("nada toca") };
        let cover = cover(&track).map(|it| it.len());
        let has = |text: &str| !text.is_empty();
        println!(
            "título {}, artista {}, álbum {}, {:?} de {:?}, capa {cover:?}",
            has(&track.title),
            has(&track.artist),
            has(&track.album),
            track.at,
            track.length
        );
        std::thread::sleep(Duration::from_secs(2));
        let later = super::track().expect("parou de tocar");
        if later.is_same(&track) {
            let moved = later.at.saturating_sub(track.at);
            assert!((1000..3200).contains(&moved.as_millis()), "{moved:?}");
        }
    }
}
