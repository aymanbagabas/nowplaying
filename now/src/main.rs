use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand};
use nowplaying::{Artwork, Client, Player, Status};
use serde::Serialize;

/// Read and control the media player that is playing now.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// The player to use (a full or partial id from `now list`).
    #[arg(short, long, global = true)]
    player: Option<String>,

    /// Print JSON (for `status` and `list`).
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
    let client = client()?;
    let command = cli.command.unwrap_or(Cmd::Status);
    if let Cmd::List = command {
        return list(&client, cli.json);
    }

    let player = match &cli.player {
        Some(query) => client.find(query)?,
        None => client.current()?.ok_or("no media player is active")?,
    };
    match command {
        Cmd::Status => status(&player, cli.json)?,
        Cmd::List => unreachable!(),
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

fn client() -> Result<Client> {
    #[allow(unused_mut)]
    let mut builder = Client::builder();
    #[cfg(feature = "http")]
    if let Some(proxy) = env_proxy() {
        builder = builder.proxy(proxy);
    }
    Ok(builder.build()?)
}

/// Reads the proxy from the environment. A bad address only gives a
/// warning, because most commands never use the proxy.
#[cfg(feature = "http")]
fn env_proxy() -> Option<nowplaying::Proxy> {
    // Read one name of each pair, because names ignore case on Windows.
    let var = |upper: &str| {
        std::env::var(upper)
            .or_else(|_| std::env::var(upper.to_lowercase()))
            .ok()
    };
    let mut proxy = ["ALL_PROXY", "HTTPS_PROXY", "HTTP_PROXY"]
        .into_iter()
        .find_map(|name| {
            let url = var(name)?;
            let url = url.trim();
            if url.is_empty() {
                return None;
            }
            nowplaying::Proxy::new(url)
                .inspect_err(|err| {
                    warn!("now: ignoring {name}: {err}");
                })
                .ok()
        })?;
    let no_proxy = var("NO_PROXY").unwrap_or_default();
    for pattern in no_proxy.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        proxy = proxy.no_proxy(pattern);
    }
    Some(proxy)
}

fn artwork(player: &Player, output: Option<&Path>) -> Result<()> {
    let artwork = player.artwork()?.ok_or("the player has no artwork")?;
    let terminal = std::io::stdout().is_terminal();
    let to_stdout = output.is_none_or(|path| path == Path::new("-"));
    match artwork {
        // A pipe or a file expects image data, so give the address only to
        // a person.
        Artwork::Url(url) if output.is_none() && terminal => out!("{url}")?,
        Artwork::Url(url) => Err(format!("the artwork is only available as a URL: {url}"))?,
        Artwork::Bytes { .. } if output.is_none() && terminal => {
            Err("refusing to write image data to a terminal; use -o FILE or -o -")?
        }
        Artwork::Bytes { data, .. } if to_stdout => {
            let mut out = std::io::stdout().lock();
            out.write_all(&data)?;
            out.flush()?;
        }
        Artwork::Bytes { data, .. } => {
            let path = output.expect("checked above");
            std::fs::write(path, data).map_err(|err| format!("{}: {err}", path.display()))?;
        }
        _ => Err("unknown artwork kind")?,
    }
    Ok(())
}

fn status(player: &Player, json: bool) -> Result<()> {
    let status = player.status()?;
    if json {
        out!(
            "{}",
            serde_json::to_string_pretty(&JsonStatus::new(player, &status, None))?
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
            .map(|(player, status, current)| JsonStatus::new(player, status, Some(*current)))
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

fn clock(d: Duration) -> String {
    let s = d.as_secs();
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

#[derive(Serialize)]
struct JsonStatus<'a> {
    player: &'a str,
    app: &'a str,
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
    fn new(player: &'a Player, status: &'a Status, current: Option<bool>) -> Self {
        let meta = &status.metadata;
        let caps = status.capabilities;
        Self {
            player: player.id(),
            app: player.app(),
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
