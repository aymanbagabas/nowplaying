//! Read and control the media players that the operating system knows about.
//!
//! On macOS, the library sees and controls only the now playing app.
//!
//! The `http` feature downloads artwork that MPRIS players give as a web
//! address, and adds `Proxy` and `ClientBuilder::proxy`. It is off by
//! default.
//!
//! ```no_run
//! let client = nowplaying::Client::new()?;
//! if let Some(player) = client.current()? {
//!     let status = player.status()?;
//!     println!("{}: {:?}", player.id(), status.metadata.title);
//!     player.toggle()?;
//! }
//! # Ok::<(), nowplaying::Error>(())
//! ```

#![cfg_attr(docsrs, feature(doc_cfg))]
// Without a backend, the shared code that backends call is unused.
#![cfg_attr(not(any(windows, mpris, target_os = "macos")), allow(dead_code))]

use std::fmt;
use std::time::Duration;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

#[cfg(mpris)]
#[path = "mpris.rs"]
mod platform;

#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod platform;

#[cfg(not(any(windows, mpris, target_os = "macos")))]
#[path = "unsupported.rs"]
mod platform;

// Only MPRIS players give artwork as a web address, so only they download.
#[cfg(all(feature = "http", mpris))]
mod http;
#[cfg(feature = "http")]
mod proxy;
#[cfg(feature = "http")]
#[cfg_attr(docsrs, doc(cfg(feature = "http")))]
pub use proxy::Proxy;
/// The largest artwork that the library reads, in bytes.
const MAX_ARTWORK: u64 = 32 << 20;

/// A connection to the media player service of the operating system.
pub struct Client {
    inner: platform::Client,
    #[cfg(all(feature = "http", mpris))]
    http: http::Agent,
}

impl Client {
    /// Connects with the default settings. With the `http` feature, artwork
    /// downloads connect directly, without a proxy.
    pub fn new() -> Result<Self> {
        Self::builder().build()
    }

    /// Starts a [`ClientBuilder`] to connect with other settings.
    pub fn builder() -> ClientBuilder {
        ClientBuilder::default()
    }

    /// Returns all players that the operating system reports. On macOS, this
    /// is at most one player: the now playing app.
    pub fn players(&self) -> Result<Vec<Player>> {
        Ok(self.wrap(self.inner.players()?).collect())
    }

    /// Returns the current player. Windows and macOS select it. MPRIS has no
    /// current player, so the library selects the first player that plays,
    /// else the first one that is paused, else the first one, in id order.
    pub fn current(&self) -> Result<Option<Player>> {
        let sessions = self.inner.players()?;
        let current = self.inner.current(&sessions)?;
        Ok(current.and_then(|i| self.wrap(sessions).nth(i)))
    }

    /// Finds a player by its identifier.
    ///
    /// An exact match (ignoring case) wins. Otherwise the query must match
    /// part of exactly one identifier, so `spotify` finds `Spotify.exe`.
    pub fn find(&self, query: &str) -> Result<Player> {
        let mut players = self.players()?;
        let ids: Vec<&str> = players.iter().map(Player::id).collect();
        let index = find_index(&ids, query)?;
        Ok(players.swap_remove(index))
    }

    fn wrap(&self, sessions: Vec<platform::Player>) -> impl Iterator<Item = Player> + use<'_> {
        let ids = unique_ids(sessions.iter().map(platform::Player::app));
        sessions.into_iter().zip(ids).map(|(inner, id)| Player {
            inner,
            id,
            #[cfg(all(feature = "http", mpris))]
            http: self.http.clone(),
        })
    }
}

/// Settings for a [`Client`].
#[derive(Debug, Clone, Default)]
pub struct ClientBuilder {
    #[cfg(feature = "http")]
    proxy: Option<Proxy>,
}

impl ClientBuilder {
    /// Sends artwork downloads through `proxy`. Only MPRIS players give
    /// artwork as a web address, so on Windows and macOS the proxy has no
    /// effect. Needs the `http` feature.
    #[cfg(feature = "http")]
    #[cfg_attr(docsrs, doc(cfg(feature = "http")))]
    pub fn proxy(mut self, proxy: Proxy) -> Self {
        self.proxy = Some(proxy);
        self
    }

    /// Connects to the media player service of the operating system.
    pub fn build(self) -> Result<Client> {
        #[cfg(all(feature = "http", not(mpris)))]
        let _ = self.proxy;
        Ok(Client {
            inner: platform::Client::new()?,
            #[cfg(all(feature = "http", mpris))]
            http: http::Agent::new(self.proxy.as_ref())?,
        })
    }
}

/// One app can have several sessions, so later sessions of an app get a
/// `#2`, `#3`, ... suffix.
fn unique_ids<'a>(apps: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut seen: Vec<&str> = Vec::new();
    apps.map(|app| {
        let n = seen.iter().filter(|&&s| s == app).count() + 1;
        seen.push(app);
        if n == 1 {
            app.to_owned()
        } else {
            format!("{app}#{n}")
        }
    })
    .collect()
}

fn find_index(ids: &[&str], query: &str) -> Result<usize> {
    if let Some(index) = ids.iter().position(|id| id.eq_ignore_ascii_case(query)) {
        return Ok(index);
    }
    let needle = query.to_lowercase();
    let matches: Vec<usize> = (0..ids.len())
        .filter(|&i| ids[i].to_lowercase().contains(&needle))
        .collect();
    match matches[..] {
        [index] => Ok(index),
        [] => Err(Error::PlayerNotFound(query.to_owned())),
        _ => Err(Error::AmbiguousPlayer {
            query: query.to_owned(),
            matches: matches.iter().map(|&i| ids[i].to_owned()).collect(),
        }),
    }
}

/// One media player, or one media session of an app.
///
/// On macOS, a player works only while its process is the now playing app.
/// When another app or no app is the now playing app, or when the app
/// starts again, the calls that read or control the player return
/// [`Error::Platform`]. [`Player::is_current`] then returns `false`.
pub struct Player {
    inner: platform::Player,
    id: String,
    #[cfg(all(feature = "http", mpris))]
    http: http::Agent,
}

impl Player {
    /// A unique identifier, for example `Spotify.exe` or `chrome.exe#2` on
    /// Windows, the MPRIS bus name without its prefix, such as `vlc`, or the
    /// bundle identifier of the app on macOS, such as `com.spotify.client`.
    /// On macOS, an app that plays through a helper process gets the
    /// identifier of the app, and a process without a bundle gets its
    /// process name.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The identifier of the app, which several players can share.
    pub fn app(&self) -> &str {
        self.inner.app()
    }

    /// Tells whether this player is the current one now, with the same rules
    /// as [`Client::current`].
    pub fn is_current(&self) -> Result<bool> {
        self.inner.is_current()
    }

    /// Reads the current state of the player.
    pub fn status(&self) -> Result<Status> {
        self.inner.status()
    }

    /// Reads the artwork of the current track, or `None` when the player
    /// gives none.
    ///
    /// MPRIS players give an address. The library reads local files (absolute
    /// paths, and `file:` addresses with no host or with `localhost`) and
    /// `data:` addresses, and returns [`Artwork::Bytes`]. With the `http`
    /// feature, it also downloads `http` and `https` addresses. It returns
    /// other addresses as [`Artwork::Url`]. Just after a track change, some
    /// players still give no artwork or the artwork of the previous track.
    pub fn artwork(&self) -> Result<Option<Artwork>> {
        let artwork = self.inner.artwork()?;
        #[cfg(all(feature = "http", mpris))]
        if let Some(Artwork::Url(url)) = &artwork
            && http::is_web(url)
        {
            return self.http.download(url).map(Some);
        }
        Ok(artwork)
    }

    /// Starts playback. The command methods return [`Error::Rejected`] when
    /// the player does not accept the command. [`Status::capabilities`]
    /// tells which commands the player accepts now.
    pub fn play(&self) -> Result<()> {
        self.inner.command(Command::Play)
    }

    /// Pauses playback.
    pub fn pause(&self) -> Result<()> {
        self.inner.command(Command::Pause)
    }

    /// Pauses playback when the player plays, else starts it.
    pub fn toggle(&self) -> Result<()> {
        self.inner.command(Command::Toggle)
    }

    /// Stops playback.
    pub fn stop(&self) -> Result<()> {
        self.inner.command(Command::Stop)
    }

    /// Goes to the next track.
    pub fn next(&self) -> Result<()> {
        self.inner.command(Command::Next)
    }

    /// Goes to the previous track.
    pub fn previous(&self) -> Result<()> {
        self.inner.command(Command::Previous)
    }

    /// Moves playback to an absolute position from the start of the track.
    pub fn set_position(&self, position: Duration) -> Result<()> {
        self.inner.set_position(position)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
}

impl Command {
    fn name(self) -> &'static str {
        match self {
            Command::Play => "play",
            Command::Pause => "pause",
            Command::Toggle => "toggle",
            Command::Stop => "stop",
            Command::Next => "next",
            Command::Previous => "previous",
        }
    }
}

/// A snapshot of the state of a player.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Status {
    /// Whether the player plays.
    pub playback: PlaybackStatus,
    /// The current track.
    pub metadata: Metadata,
    /// The playback position, estimated to the time of the read.
    pub position: Option<Duration>,
    /// The commands that the player accepts now.
    pub capabilities: Capabilities,
    /// Whether the player plays the tracks in random order. It is `None`
    /// when the player does not give it. On macOS, album shuffle and track
    /// shuffle both give `true`.
    pub shuffle: Option<bool>,
    /// What the player plays again at the end. It is `None` when the player
    /// does not give it.
    pub repeat: Option<Repeat>,
    /// The playback rate, where 1.0 is normal speed. It is `None` when the
    /// player does not give it, or gives 0, which some players do while
    /// they are paused.
    pub rate: Option<f64>,
}

/// Whether a player plays.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    /// macOS never reports this state. A stopped app shows as paused.
    Stopped,
    /// The player gave no state.
    #[default]
    Unknown,
}

impl fmt::Display for PlaybackStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PlaybackStatus::Playing => "playing",
            PlaybackStatus::Paused => "paused",
            PlaybackStatus::Stopped => "stopped",
            PlaybackStatus::Unknown => "unknown",
        })
    }
}

/// What a player plays again when it gets to the end.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    /// The player does not repeat.
    Off,
    /// The player plays the current track again.
    Track,
    /// The player plays the list, album, or queue again.
    List,
}

impl fmt::Display for Repeat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Repeat::Off => "off",
            Repeat::Track => "track",
            Repeat::List => "list",
        })
    }
}

/// The kind of media that a player plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum MediaType {
    /// Music or other sound.
    Audio,
    /// A video.
    Video,
    /// An image.
    Image,
}

impl fmt::Display for MediaType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            MediaType::Audio => "audio",
            MediaType::Video => "video",
            MediaType::Image => "image",
        })
    }
}

/// The track that a player has now. A field is `None` when the player does
/// not give it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    /// The artist. MPRIS players can give several, which the library joins
    /// with `, `.
    pub artist: Option<String>,
    pub album: Option<String>,
    /// macOS never gives this field.
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    /// The number of tracks on the album. MPRIS never gives this field.
    pub track_count: Option<u32>,
    /// The length of the track. A live stream has none.
    pub duration: Option<Duration>,
    /// The address of the artwork, when the player gives one. Only MPRIS
    /// players give it; `data:` addresses are left out because of their
    /// size. Use [`Player::artwork`] to read the image.
    pub art_url: Option<String>,
    /// The genres of the track. The list is empty when the player does not
    /// give them. macOS gives at most one genre.
    pub genres: Vec<String>,
    /// The composers of the track. The list is empty when the player does
    /// not give them. macOS gives at most one composer, and Windows never
    /// gives them.
    pub composers: Vec<String>,
    /// The kind of media. It is `None` when the player does not give it, or
    /// gives a kind that the library does not know. MPRIS never gives this
    /// field.
    pub media_type: Option<MediaType>,
}

/// The artwork of a track.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Artwork {
    /// The image data. `mime` is the image type, such as `image/png`, when
    /// it is known.
    Bytes { mime: Option<String>, data: Vec<u8> },
    /// An address that the library does not read: a web address without the
    /// `http` feature, a `file:` address on another host, a relative path, or
    /// an address with a scheme that the library does not know.
    Url(String),
}

impl Artwork {
    /// Makes image bytes. The type that the data shows wins over the type
    /// that the source declares, because sources often declare none or a
    /// wrong one.
    pub(crate) fn bytes(data: Vec<u8>, declared: Option<&str>) -> Self {
        let declared = declared
            .map(|m| m.split(';').next().unwrap_or("").trim())
            .filter(|m| !m.is_empty());
        let mime = sniff(&data).or(declared).map(str::to_owned);
        Artwork::Bytes { mime, data }
    }
}

fn sniff(data: &[u8]) -> Option<&'static str> {
    match data {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        [b'B', b'M', ..] => Some("image/bmp"),
        _ => None,
    }
}

/// The commands that the player accepts now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub play: bool,
    pub pause: bool,
    pub toggle: bool,
    pub stop: bool,
    pub next: bool,
    pub previous: bool,
    pub seek: bool,
}

/// The result type of the library.
pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The errors of the library.
#[derive(Debug)]
#[non_exhaustive]
pub enum Error {
    /// No player matches the query.
    PlayerNotFound(String),
    /// More than one player matches the query.
    AmbiguousPlayer { query: String, matches: Vec<String> },
    /// The player refused the command.
    Rejected(&'static str),
    /// This operating system has no backend yet.
    UnsupportedPlatform,
    /// The operating system API failed.
    Platform(Box<dyn std::error::Error + Send + Sync>),
    /// The artwork could not be read or downloaded.
    Artwork(Box<dyn std::error::Error + Send + Sync>),
    /// The proxy address is not valid.
    InvalidProxy(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::PlayerNotFound(query) => write!(f, "no player matches {query:?}"),
            Error::AmbiguousPlayer { query, matches } => {
                write!(
                    f,
                    "{query:?} matches more than one player: {}",
                    matches.join(", ")
                )
            }
            Error::Rejected(command) => write!(f, "the player rejected the {command} command"),
            Error::UnsupportedPlatform => f.write_str("this operating system is not supported yet"),
            Error::Platform(err) => err.fmt(f),
            Error::Artwork(err) => write!(f, "cannot read the artwork: {err}"),
            Error::InvalidProxy(err) => write!(f, "invalid proxy address: {err}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Platform(err) | Error::Artwork(err) => Some(err.as_ref()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: &[&str] = &[
        "Spotify.exe",
        "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic",
        "chrome",
        "chromium",
    ];

    #[test]
    fn artwork_type_comes_from_the_data_first() {
        let png = vec![0x89, b'P', b'N', b'G', 0x0D];
        let mime = |artwork| match artwork {
            Artwork::Bytes { mime, .. } => mime,
            Artwork::Url(_) => unreachable!(),
        };
        assert_eq!(
            mime(Artwork::bytes(png.clone(), Some("image/jpeg"))).as_deref(),
            Some("image/png")
        );
        assert_eq!(
            mime(Artwork::bytes(vec![1, 2], Some(" image/avif; q=1 "))).as_deref(),
            Some("image/avif")
        );
        assert_eq!(mime(Artwork::bytes(vec![1, 2], Some(""))), None);
    }

    #[test]
    fn unique_ids_number_repeated_apps() {
        let ids = unique_ids(["chrome", "Spotify.exe", "chrome", "chrome"].into_iter());
        assert_eq!(ids, ["chrome", "Spotify.exe", "chrome#2", "chrome#3"]);
    }

    #[test]
    fn find_prefers_exact_match_over_substring() {
        assert_eq!(find_index(IDS, "CHROME").unwrap(), 2);
    }

    #[test]
    fn find_accepts_unique_substring() {
        assert_eq!(find_index(IDS, "spotify").unwrap(), 0);
        assert_eq!(find_index(IDS, "zune").unwrap(), 1);
    }

    #[test]
    fn find_reports_ambiguous_and_missing_queries() {
        assert!(matches!(
            find_index(IDS, "chr"),
            Err(Error::AmbiguousPlayer { matches, .. }) if matches == ["chrome", "chromium"]
        ));
        assert!(matches!(
            find_index(IDS, "vlc"),
            Err(Error::PlayerNotFound(_))
        ));
    }
}
