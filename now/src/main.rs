use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use nowplaying::{Artwork, Client, Event, Player, Status};
use serde::Serialize;

#[cfg(all(feature = "http", mpris))]
mod http;

/// Read and control the media player that is playing now.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The player to use (a full or partial id from `now list`).
    #[arg(short, long, global = true)]
    player: Option<String>,

    /// Print JSON (for `status`, `list` and `watch`).
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the track and state of the player (the default command).
    Status,
    /// List all players.
    List,
    /// Print a line for each change to the players, until Ctrl-C.
    ///
    /// It starts with a `changed` line for each player and a `current` line.
    /// Then it prints `changed ID STATE TITLE`, `removed ID`, or
    /// `current ID` when something changes. A track that plays normally
    /// prints nothing. With `-p`, it prints only the lines of the player
    /// that the query matches at the time of the line.
    Watch,
    /// Start playback.
    Play,
    /// Pause playback.
    Pause,
    /// Toggle between play and pause.
    Toggle,
    /// Stop playback.
    Stop,
    /// Skip to the next track.
    Next,
    /// Go back to the previous track.
    #[command(alias = "previous")]
    Prev,
    /// Move playback to a position: 90, 1:30, +10 or -10 (seconds).
    Seek {
        #[arg(allow_hyphen_values = true)]
        position: Seek,
    },
    /// Write the artwork image of the track to a file or a pipe.
    ///
    /// On a terminal, it prints the address of artwork that it cannot read,
    /// and it refuses to write image data unless `-o -` is given. Elsewhere,
    /// an address that it cannot read is an error.
    Artwork {
        /// The file to write, or `-` for stdout.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
}

/// Prints a line to stdout. Unlike `println!`, it returns an error, rather
/// than a panic, when stdout is closed.
macro_rules! out {
    ($($arg:tt)*) => {
        writeln!(std::io::stdout(), $($arg)*)
    };
}

/// Prints a line to stderr. Unlike `eprintln!`, it does not panic when
/// stderr is closed; the message is lost, as it would be anyway.
macro_rules! warn {
    ($($arg:tt)*) => {
        let _ = writeln!(std::io::stderr(), $($arg)*);
    };
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => ExitCode::SUCCESS,
        // The reader of stdout stopped early, as `head` does.
        Err(err)
            if err
                .downcast_ref::<std::io::Error>()
                .is_some_and(|err| err.kind() == std::io::ErrorKind::BrokenPipe) =>
        {
            ExitCode::SUCCESS
        }
        Err(err) => {
            warn!("now: {err}");
            ExitCode::FAILURE
        }
    }
}

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn run(cli: Cli) -> Result<()> {
    let client = Client::new()?;
    let command = cli.command.unwrap_or(Cmd::Status);
    match command {
        Cmd::List => return list(&client, cli.json),
        Cmd::Watch => return watch(&client, cli.player.as_deref(), cli.json),
        _ => (),
    }

    let player = match &cli.player {
        Some(query) => client.find(query)?,
        None => client.current()?.ok_or("no media player is active")?,
    };
    match command {
        Cmd::Status => status(&player, cli.json)?,
        Cmd::List | Cmd::Watch => unreachable!(),
        Cmd::Play => player.play()?,
        Cmd::Pause => player.pause()?,
        Cmd::Toggle => player.toggle()?,
        Cmd::Stop => player.stop()?,
        Cmd::Next => player.next()?,
        Cmd::Prev => player.previous()?,
        Cmd::Seek { position } => {
            let target = match position {
                Seek::To(to) => to,
                relative => {
                    let now = player
                        .status()?
                        .position
                        .ok_or("the player does not report a position")?;
                    relative.from(now)
                }
            };
            player.set_position(target)?;
        }
        Cmd::Artwork { output } => artwork(&player, output.as_deref())?,
    }
    Ok(())
}

fn artwork(player: &Player, output: Option<&Path>) -> Result<()> {
    const TERMINAL: &str = "refusing to write image data to a terminal; use -o FILE or -o -";
    let artwork = player.artwork()?.ok_or("the player has no artwork")?;
    let terminal = output.is_none() && std::io::stdout().is_terminal();
    let data = match artwork {
        Artwork::Bytes { .. } if terminal => Err(TERMINAL)?,
        Artwork::Bytes { data, .. } => data,
        // Check the terminal before the download, which can take a while.
        #[cfg(all(feature = "http", mpris))]
        Artwork::Url(url) if http::is_web(&url) => {
            if terminal {
                Err(TERMINAL)?
            }
            http::download(&url)?
        }
        // A pipe or a file expects image data, so give the address only to
        // a person.
        Artwork::Url(url) if terminal => return Ok(out!("{url}")?),
        Artwork::Url(url) => Err(format!("the artwork is only available as a URL: {url}"))?,
        _ => Err("unknown artwork kind")?,
    };
    match output.filter(|&path| path != Path::new("-")) {
        Some(path) => {
            std::fs::write(path, data).map_err(|err| format!("{}: {err}", path.display()))?
        }
        None => {
            let mut out = std::io::stdout().lock();
            out.write_all(&data)?;
            out.flush()?;
        }
    }
    Ok(())
}

fn status(player: &Player, json: bool) -> Result<()> {
    let status = player.status()?;
    if json {
        out!(
            "{}",
            serde_json::to_string_pretty(&JsonStatus::new(
                player.id(),
                Some(player.app()),
                &status,
                None
            ))?
        )?;
        return Ok(());
    }
    let meta = &status.metadata;
    out!("{}", meta.title.as_deref().unwrap_or("(no title)"))?;
    let byline: Vec<&str> = [meta.artist.as_deref(), meta.album.as_deref()]
        .into_iter()
        .flatten()
        .collect();
    if !byline.is_empty() {
        out!("{}", byline.join(" - "))?;
    }
    let mut state = status.playback.to_string();
    if let Some(position) = status.position {
        state += &format!("  {}", clock(position));
        if let Some(duration) = meta.duration {
            state += &format!(" / {}", clock(duration));
        }
    }
    out!("{state}  ({})", player.id())?;
    if let Some(number) = meta.track_number {
        match meta.track_count {
            Some(count) => out!("track: {number}/{count}")?,
            None => out!("track: {number}")?,
        }
    }
    if !meta.genres.is_empty() {
        out!("genres: {}", meta.genres.join(", "))?;
    }
    if !meta.composers.is_empty() {
        out!("composers: {}", meta.composers.join(", "))?;
    }
    let mut modes = Vec::new();
    if let Some(shuffle) = status.shuffle {
        modes.push(format!("shuffle: {}", if shuffle { "on" } else { "off" }));
    }
    if let Some(repeat) = status.repeat {
        modes.push(format!("repeat: {repeat}"));
    }
    if let Some(rate) = status.rate.filter(|&r| r != 1.0) {
        modes.push(format!("rate: {rate}x"));
    }
    if !modes.is_empty() {
        out!("{}", modes.join("  "))?;
    }
    if let Some(url) = &meta.art_url {
        out!("art: {url}")?;
    }
    Ok(())
}

fn list(client: &Client, json: bool) -> Result<()> {
    let players = client.players()?;
    let current = client.current()?.map(|p| p.id().to_owned());
    // One player that fails to answer must not hide the others.
    let rows: Vec<_> = players
        .iter()
        .map(|p| {
            let status = p.status().unwrap_or_else(|err| {
                warn!("now: {}: {err}", p.id());
                Status::default()
            });
            (p, status, current.as_deref() == Some(p.id()))
        })
        .collect();
    if json {
        let rows: Vec<_> = rows
            .iter()
            .map(|(player, status, current)| {
                JsonStatus::new(player.id(), Some(player.app()), status, Some(*current))
            })
            .collect();
        out!("{}", serde_json::to_string_pretty(&rows)?)?;
        return Ok(());
    }
    for (player, status, current) in &rows {
        let title = status.metadata.title.as_deref().unwrap_or("");
        let mark = if *current { '*' } else { ' ' };
        out!(
            "{mark} {:<40} {:<8} {title}",
            player.id(),
            status.playback.to_string()
        )?;
    }
    Ok(())
}

fn watch(client: &Client, query: Option<&str>, json: bool) -> Result<()> {
    let mut watch = client.watch()?;
    // The players that are there now, for the `-p` query.
    let mut live: Vec<String> = Vec::new();
    loop {
        // Events can stop for a long time, so look for a closed stdout
        // between them. Else `now watch | head -1` waits for the next event.
        let Some(event) = watch.next_timeout(Duration::from_millis(500)) else {
            if watch.is_finished() || stdout_closed() {
                break;
            }
            continue;
        };
        let event = match event {
            Ok(event) => event,
            Err(err) if watch.is_finished() => return Err(err.into()),
            Err(err) => {
                warn!("now: {err}");
                continue;
            }
        };
        if let Event::Changed { id, .. } = &event
            && !live.contains(id)
        {
            live.push(id.clone());
        }
        let shown = match (&event, query) {
            (_, None) => true,
            (
                Event::Changed { id, .. } | Event::Removed { id } | Event::Current(Some(id)),
                Some(query),
            ) => matches(&live, id, query),
            _ => false,
        };
        if let Event::Removed { id } = &event {
            live.retain(|live| live != id);
        }
        if !shown {
            continue;
        }
        if json {
            out!("{}", serde_json::to_string(&JsonEvent::new(&event))?)?;
        } else {
            out!("{}", event_line(&event))?;
        }
        std::io::stdout().flush()?;
    }
    Ok(())
}

/// Tells whether the reader of stdout went away, for example when stdout
/// is a pipe to `head` that exited.
#[cfg(unix)]
fn stdout_closed() -> bool {
    // A socket gives POLLHUP when only its read side is shut down, and its
    // reader can still be there. So look only at pipes, and let the next
    // write find a closed reader of anything else.
    // SAFETY: `stat` is plain data, and fstat fills it.
    let mut stat: libc::stat = unsafe { std::mem::zeroed() };
    // SAFETY: `stat` is a valid buffer for fstat.
    if unsafe { libc::fstat(libc::STDOUT_FILENO, &mut stat) } != 0
        || stat.st_mode & libc::S_IFMT != libc::S_IFIFO
    {
        return false;
    }
    // macOS gives POLLHUP for a closed pipe only when POLLIN is asked for.
    let mut fd = libc::pollfd {
        fd: libc::STDOUT_FILENO,
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `fd` is one valid pollfd, and the timeout is 0.
    let ready = unsafe { libc::poll(&mut fd, 1, 0) };
    ready > 0 && fd.revents & (libc::POLLHUP | libc::POLLERR) != 0
}

// Windows has no cheap check for a closed pipe, so the next write finds it.
#[cfg(not(unix))]
fn stdout_closed() -> bool {
    false
}

/// Tells whether `query` selects `id` among the `live` ids, with the rules
/// of `Client::find`: an exact match (ignoring case) wins, else the query
/// must match part of exactly one id.
fn matches(live: &[String], id: &str, query: &str) -> bool {
    if let Some(exact) = live.iter().find(|live| live.eq_ignore_ascii_case(query)) {
        return exact == id;
    }
    let needle = query.to_lowercase();
    let mut found = live
        .iter()
        .filter(|live| live.to_lowercase().contains(&needle));
    matches!((found.next(), found.next()), (Some(only), None) if only == id)
}

fn event_line(event: &Event) -> String {
    match event {
        Event::Changed { id, status } => {
            let meta = &status.metadata;
            let mut track = meta.title.clone().unwrap_or_else(|| "(no title)".into());
            if let Some(artist) = &meta.artist {
                track += &format!(" – {artist}");
            }
            format!("changed  {id}  {}  {track}", status.playback)
        }
        Event::Removed { id } => format!("removed  {id}"),
        Event::Current(id) => format!("current  {}", id.as_deref().unwrap_or("none")),
        _ => format!("{event:?}"),
    }
}

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// One line of `now watch --json`.
#[derive(Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum JsonEvent<'a> {
    Changed(Box<JsonStatus<'a>>),
    Removed { id: &'a str },
    Current { id: Option<&'a str> },
    Unknown,
}

impl<'a> JsonEvent<'a> {
    fn new(event: &'a Event) -> Self {
        match event {
            Event::Changed { id, status } => {
                JsonEvent::Changed(Box::new(JsonStatus::new(id, None, status, None)))
            }
            Event::Removed { id } => JsonEvent::Removed { id },
            Event::Current(id) => JsonEvent::Current { id: id.as_deref() },
            _ => JsonEvent::Unknown,
        }
    }
}

#[derive(Serialize)]
struct JsonStatus<'a> {
    player: &'a str,
    /// Left out by `watch`, whose events do not give it.
    #[serde(skip_serializing_if = "Option::is_none")]
    app: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    current: Option<bool>,
    status: String,
    title: Option<&'a str>,
    artist: Option<&'a str>,
    album: Option<&'a str>,
    album_artist: Option<&'a str>,
    track_number: Option<u32>,
    track_count: Option<u32>,
    /// `audio`, `video` or `image`.
    media_type: Option<String>,
    genres: &'a [String],
    composers: &'a [String],
    /// Seconds.
    position: Option<f64>,
    /// Seconds.
    duration: Option<f64>,
    art_url: Option<&'a str>,
    shuffle: Option<bool>,
    /// `off`, `track` or `list`.
    repeat: Option<String>,
    rate: Option<f64>,
    capabilities: JsonCapabilities,
}

#[derive(Serialize)]
struct JsonCapabilities {
    play: bool,
    pause: bool,
    toggle: bool,
    stop: bool,
    next: bool,
    previous: bool,
    seek: bool,
}

impl<'a> JsonStatus<'a> {
    fn new(
        player: &'a str,
        app: Option<&'a str>,
        status: &'a Status,
        current: Option<bool>,
    ) -> Self {
        let meta = &status.metadata;
        let caps = status.capabilities;
        Self {
            player,
            app,
            current,
            status: status.playback.to_string(),
            title: meta.title.as_deref(),
            artist: meta.artist.as_deref(),
            album: meta.album.as_deref(),
            album_artist: meta.album_artist.as_deref(),
            track_number: meta.track_number,
            track_count: meta.track_count,
            media_type: meta.media_type.map(|t| t.to_string()),
            genres: &meta.genres,
            composers: &meta.composers,
            position: status.position.map(|d| d.as_secs_f64()),
            duration: meta.duration.map(|d| d.as_secs_f64()),
            art_url: meta.art_url.as_deref(),
            shuffle: status.shuffle,
            repeat: status.repeat.map(|r| r.to_string()),
            rate: status.rate,
            capabilities: JsonCapabilities {
                play: caps.play,
                pause: caps.pause,
                toggle: caps.toggle,
                stop: caps.stop,
                next: caps.next,
                previous: caps.previous,
                seek: caps.seek,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Seek {
    To(Duration),
    Forward(Duration),
    Back(Duration),
}

impl Seek {
    fn from(self, now: Duration) -> Duration {
        match self {
            Seek::To(to) => to,
            Seek::Forward(by) => now.saturating_add(by),
            Seek::Back(by) => now.saturating_sub(by),
        }
    }
}

impl std::str::FromStr for Seek {
    type Err = String;

    fn from_str(s: &str) -> std::result::Result<Self, String> {
        let (make, rest): (fn(Duration) -> Seek, &str) = match s.as_bytes().first() {
            Some(b'+') => (Seek::Forward, &s[1..]),
            Some(b'-') => (Seek::Back, &s[1..]),
            _ => (Seek::To, s),
        };
        let invalid = || format!("invalid position {s:?}: use 90, 1:30, +10 or -10");
        let mut seconds = 0.0;
        for (i, part) in rest.split(':').enumerate() {
            let value: f64 = part.parse().map_err(|_| invalid())?;
            if i > 2 || !value.is_finite() || value < 0.0 {
                return Err(invalid());
            }
            seconds = seconds * 60.0 + value;
        }
        Duration::try_from_secs_f64(seconds)
            .map(make)
            .map_err(|_| invalid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn seek_parses_absolute_and_relative_positions() {
        assert_eq!("90".parse(), Ok(Seek::To(secs(90.0))));
        assert_eq!("1:30".parse(), Ok(Seek::To(secs(90.0))));
        assert_eq!("1:02:03".parse(), Ok(Seek::To(secs(3723.0))));
        assert_eq!("+2.5".parse(), Ok(Seek::Forward(secs(2.5))));
        assert_eq!("-10".parse(), Ok(Seek::Back(secs(10.0))));
    }

    #[test]
    fn seek_rejects_malformed_positions() {
        for bad in ["", "+", "abc", "1:-2", "1:2:3:4", "inf", "--5", "1e30"] {
            assert!(bad.parse::<Seek>().is_err(), "{bad:?} parsed");
        }
    }

    #[test]
    fn relative_seek_saturates_at_both_ends() {
        assert_eq!(Seek::Back(secs(30.0)).from(secs(10.0)), Duration::ZERO);
        assert_eq!(Seek::Forward(secs(5.0)).from(secs(10.0)), secs(15.0));
        assert_eq!(Seek::Forward(Duration::MAX).from(secs(10.0)), Duration::MAX);
    }

    #[test]
    fn watch_query_selects_one_live_player() {
        let live = ["chrome".to_owned(), "chromium".to_owned(), "vlc".to_owned()];
        assert!(matches(&live, "chrome", "CHROME"));
        assert!(!matches(&live, "chromium", "chrome"));
        assert!(matches(&live, "vlc", "vl"));
        // An ambiguous query selects nothing.
        assert!(!matches(&live, "chrome", "chr"));
        assert!(!matches(&live, "vlc", "spotify"));
    }

    #[test]
    fn negative_seek_is_not_a_flag() {
        for arg in ["-10", "-1:30"] {
            let cli = Cli::try_parse_from(["now", "seek", arg]).unwrap();
            assert!(matches!(
                cli.command,
                Some(Cmd::Seek {
                    position: Seek::Back(_)
                })
            ));
        }
    }
}
