//! Read and control the media players that the operating system knows about.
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

use std::fmt;
use std::time::Duration;

#[cfg(windows)]
#[path = "windows.rs"]
mod platform;

#[cfg(any(
    target_os = "linux",
    target_os = "freebsd",
    target_os = "openbsd",
    target_os = "netbsd",
    target_os = "dragonfly"
))]
#[path = "mpris.rs"]
mod platform;

#[cfg(not(any(
    windows,
    any(
        target_os = "linux",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    )
)))]
#[path = "unsupported.rs"]
mod platform;

/// A connection to the media player service of the operating system.
pub struct Client {
    inner: platform::Client,
}

impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            inner: platform::Client::new()?,
        })
    }

    /// Returns all players that the operating system reports.
    pub fn players(&self) -> Result<Vec<Player>> {
        Ok(wrap(self.inner.players()?).collect())
    }

    /// Returns the player that the operating system selects as current.
    pub fn current(&self) -> Result<Option<Player>> {
        let sessions = self.inner.players()?;
        let current = self.inner.current(&sessions)?;
        Ok(current.and_then(|i| wrap(sessions).nth(i)))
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
}

fn wrap(sessions: Vec<platform::Player>) -> impl Iterator<Item = Player> {
    let ids = unique_ids(sessions.iter().map(platform::Player::app));
    sessions
        .into_iter()
        .zip(ids)
        .map(|(inner, id)| Player { inner, id })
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
pub struct Player {
    inner: platform::Player,
    id: String,
}

impl Player {
    /// A unique identifier, for example `Spotify.exe` or `chrome.exe#2` on
    /// Windows, or the MPRIS bus name without its prefix, such as `vlc`.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The identifier of the app, which several players can share.
    pub fn app(&self) -> &str {
        self.inner.app()
    }

    /// Asks the operating system whether this player is the current one now.
    pub fn is_current(&self) -> Result<bool> {
        self.inner.is_current()
    }

    /// Reads the current state of the player.
    pub fn status(&self) -> Result<Status> {
        self.inner.status()
    }

    pub fn play(&self) -> Result<()> {
        self.inner.command(Command::Play)
    }

    pub fn pause(&self) -> Result<()> {
        self.inner.command(Command::Pause)
    }

    pub fn toggle(&self) -> Result<()> {
        self.inner.command(Command::Toggle)
    }

    pub fn stop(&self) -> Result<()> {
        self.inner.command(Command::Stop)
    }

    pub fn next(&self) -> Result<()> {
        self.inner.command(Command::Next)
    }

    pub fn previous(&self) -> Result<()> {
        self.inner.command(Command::Previous)
    }

    /// Moves playback to an absolute position from the start of the track.
    pub fn set_position(&self, position: Duration) -> Result<()> {
        self.inner.set_position(position)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(any(
        windows,
        any(
            target_os = "linux",
            target_os = "freebsd",
            target_os = "openbsd",
            target_os = "netbsd",
            target_os = "dragonfly"
        )
    )),
    allow(dead_code)
)]
pub(crate) enum Command {
    Play,
    Pause,
    Toggle,
    Stop,
    Next,
    Previous,
}

impl Command {
    #[cfg_attr(
        not(any(
            windows,
            any(
                target_os = "linux",
                target_os = "freebsd",
                target_os = "openbsd",
                target_os = "netbsd",
                target_os = "dragonfly"
            )
        )),
        allow(dead_code)
    )]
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
    pub playback: PlaybackStatus,
    pub metadata: Metadata,
    /// The playback position, estimated to the time of the read.
    pub position: Option<Duration>,
    pub capabilities: Capabilities,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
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

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track_number: Option<u32>,
    pub duration: Option<Duration>,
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

pub type Result<T, E = Error> = std::result::Result<T, E>;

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
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Error::Platform(err) => Some(err.as_ref()),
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
