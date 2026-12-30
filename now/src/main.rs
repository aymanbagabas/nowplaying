use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf, Prefix};
use std::process::ExitCode;
use std::time::Duration;

use clap::{Parser, Subcommand, ValueEnum};
use nowplaying::{Artwork, Client, Event, Player, Repeat, Status};
use serde::Serialize;

#[cfg(all(feature = "http", mpris))]
mod http;

/// Read and control the media player that is playing now.
#[derive(Parser)]
#[command(name = "now", version, before_help = concat!("|> now ", env!("CARGO_PKG_VERSION")))]
struct Cli {
    /// The player to use (a full or partial id from `now list`).
    #[arg(short, long, global = true)]
    player: Option<String>,

    /// Print JSON (for `status`, `list`, `watch` and `artwork --info`).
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
    /// Turn shuffle on or off. Without a mode, it toggles shuffle.
    Shuffle {
        #[arg(value_enum, default_value_t = ShuffleMode::Toggle)]
        mode: ShuffleMode,
    },
    /// Set what the player plays again at the end.
    Repeat {
        #[arg(value_enum)]
        mode: RepeatMode,
    },
    /// Write the artwork image of the track to a file or a pipe.
    ///
    /// On a terminal, it prints the address of artwork that it cannot read,
    /// and it refuses to write image data unless `-o -` is given. Elsewhere,
    /// an address that it cannot read is an error.
    ///
    /// `-o` takes a template, such as '{artist} - {album}.{ext}'. The fields
    /// are {title}, {artist}, {album}, {id}, and {ext}, the file extension of
    /// the image type (`bin` when the type is not known). A missing field is
    /// empty, and `{{` and `}}` give braces. With a template, `now` prints
    /// the name of the file that it writes.
    Artwork {
        /// The file to write, a template, or `-` for stdout.
        #[arg(short, long, value_name = "FILE")]
        output: Option<PathBuf>,
        /// Print the type and the size of the image, or its address, and
        /// not the image.
        #[arg(long, conflicts_with = "output")]
        info: bool,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum ShuffleMode {
    /// Play the tracks in random order.
    On,
    /// Play the tracks in order.
    Off,
    /// Turn shuffle off when it is on, else on.
    Toggle,
}

#[derive(Clone, Copy, PartialEq, Eq, ValueEnum)]
enum RepeatMode {
    /// Do not repeat.
    Off,
    /// Play the current track again.
    Track,
    /// Play the list, album, or queue again.
    List,
    /// Go to the next mode: off, then list, then track, then off.
    Cycle,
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
        Cmd::Shuffle { mode } => {
            let on = match mode {
                ShuffleMode::On => true,
                ShuffleMode::Off => false,
                ShuffleMode::Toggle => !player
                    .status()?
                    .shuffle
                    .ok_or("the player does not report whether it shuffles")?,
            };
            player.set_shuffle(on)?;
        }
        Cmd::Repeat { mode } => {
            let mode = match mode {
                RepeatMode::Off => Repeat::Off,
                RepeatMode::Track => Repeat::Track,
                RepeatMode::List => Repeat::List,
                RepeatMode::Cycle => cycle(
                    player
                        .status()?
                        .repeat
                        .ok_or("the player does not report its repeat mode")?,
                ),
            };
            player.set_repeat(mode)?;
        }
        Cmd::Artwork { info: true, .. } => artwork_info(&player, cli.json)?,
        Cmd::Artwork { output, .. } => artwork(&player, output.as_deref())?,
    }
    Ok(())
}

/// The repeat mode after `mode` for `now repeat cycle`.
fn cycle(mode: Repeat) -> Repeat {
    match mode {
        Repeat::Off => Repeat::List,
        Repeat::List => Repeat::Track,
        Repeat::Track => Repeat::Off,
    }
}

fn artwork(player: &Player, output: Option<&Path>) -> Result<()> {
    const TERMINAL: &str = "refusing to write image data to a terminal; use -o FILE or -o -";
    // `-o -` asks for image data on stdout, also on a terminal.
    let terminal = output.is_none() && std::io::stdout().is_terminal();
    let output = output.filter(|&output| output != Path::new("-"));
    let template = output
        .and_then(Path::to_str)
        .filter(|output| output.contains(['{', '}']));
    // Read the track before the artwork, because a download can take long
    // enough for the next track to start.
    let meta = template
        .map(|_| player.status())
        .transpose()?
        .map(|status| status.metadata);
    let artwork = player.artwork()?.ok_or("the player has no artwork")?;
    let (mime, data) = match artwork {
        Artwork::Bytes { .. } if terminal => Err(TERMINAL)?,
        Artwork::Bytes { mime, data } => (mime, data),
        // Check the terminal before the download, which can take a while.
        #[cfg(all(feature = "http", mpris))]
        Artwork::Url(url) if http::is_web(&url) => {
            if terminal {
                Err(TERMINAL)?
            }
            let (mime, data) = http::download(&url)?;
            (Some(mime), data)
        }
        // A pipe or a file expects image data, so give the address only to
        // a person.
        Artwork::Url(url) if terminal => return Ok(out!("{url}")?),
        Artwork::Url(url) => Err(format!("the artwork is only available as a URL: {url}"))?,
        _ => Err("unknown artwork kind")?,
    };
    match (template.zip(meta), output) {
        (Some((template, meta)), _) => {
            let ext = extension(mime.as_deref());
            let path = expand(template, |field| match field {
                "title" => Some(clean(meta.title.as_deref())),
                "artist" => Some(clean(meta.artist.as_deref())),
                "album" => Some(clean(meta.album.as_deref())),
                "id" => Some(clean(Some(player.id()))),
                "ext" => Some(ext.to_owned()),
                _ => None,
            })?;
            if !same_start(template, &path) {
                Err(format!(
                    "the template {template:?} gives {path:?}, which starts at another place; a field is empty"
                ))?
            }
            if path.is_empty() {
                Err(format!(
                    "the template {template:?} gives an empty file name"
                ))?
            }
            write_file(Path::new(&path), &data)?;
            out!("{path}")?;
        }
        (None, Some(output)) => write_file(output, &data)?,
        (None, None) => {
            let mut out = std::io::stdout().lock();
            out.write_all(&data)?;
            out.flush()?;
        }
    }
    Ok(())
}

fn write_file(path: &Path, data: &[u8]) -> Result<()> {
    Ok(std::fs::write(path, data).map_err(|err| format!("{}: {err}", path.display()))?)
}

/// Prints what the player gives as artwork, without the image data and
/// without a download.
fn artwork_info(player: &Player, json: bool) -> Result<()> {
    #[derive(Serialize)]
    struct JsonArtwork<'a> {
        mime: Option<&'a str>,
        size: Option<usize>,
        url: Option<&'a str>,
    }
    let artwork = player.artwork()?.ok_or("the player has no artwork")?;
    let info = match &artwork {
        Artwork::Bytes { mime, data } => JsonArtwork {
            mime: mime.as_deref(),
            size: Some(data.len()),
            url: None,
        },
        Artwork::Url(url) => JsonArtwork {
            mime: None,
            size: None,
            url: Some(url),
        },
        _ => Err("unknown artwork kind")?,
    };
    if json {
        out!("{}", serde_json::to_string_pretty(&info)?)?;
    } else if let Some(url) = info.url {
        out!("url: {url}")?;
    } else {
        out!("type: {}", info.mime.unwrap_or("unknown"))?;
        out!("size: {} bytes", info.size.unwrap_or(0))?;
    }
    Ok(())
}

/// Tells whether `path` starts at the same kind of place as `template`. An
/// empty field can make `{album}/x` start at the root, or make `/{artist}/x`
/// a network path on Windows.
fn same_start(template: &str, path: &str) -> bool {
    let start = |path: &str| {
        // Win32 reads `//name` as a network path also when Rust finds no
        // share in it.
        let double = cfg!(windows)
            && path
                .as_bytes()
                .get(..2)
                .is_some_and(|start| start.iter().all(|&b| b == b'/' || b == b'\\'));
        let path = Path::new(path);
        let prefix = match path.components().next() {
            Some(std::path::Component::Prefix(prefix)) => Some(match prefix.kind() {
                Prefix::UNC(..) | Prefix::VerbatimUNC(..) => "network",
                Prefix::Disk(_) | Prefix::VerbatimDisk(_) => "disk",
                Prefix::Verbatim(_) | Prefix::DeviceNS(_) => "device",
            }),
            _ => None,
        };
        (prefix, path.has_root(), double)
    };
    start(template) == start(path)
}

/// Replaces each `{field}` in `template` with `value(field)`, and `{{` and
/// `}}` with one brace.
fn expand(template: &str, value: impl Fn(&str) -> Option<String>) -> Result<String> {
    const FIELDS: &str = "{title}, {artist}, {album}, {id}, or {ext}";
    let mut out = String::new();
    let mut rest = template;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if let Some(tail) = tail.strip_prefix("{{") {
            out.push('{');
            rest = tail;
        } else if let Some(tail) = tail.strip_prefix("}}") {
            out.push('}');
            rest = tail;
        } else if let Some(tail) = tail.strip_prefix('{') {
            let end = tail
                .find('}')
                .ok_or_else(|| format!("a field in {template:?} has no closing brace"))?;
            let field = &tail[..end];
            let field = value(field).ok_or_else(|| {
                format!("unknown field {{{field}}} in {template:?}; use {FIELDS}")
            })?;
            out.push_str(&field);
            rest = &tail[end + 1..];
        } else {
            Err(format!(
                "a closing brace in {template:?} has no field; use }}}} for a brace"
            ))?
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// Makes a metadata value safe for one part of a file name.
fn clean(value: Option<&str>) -> String {
    clean_for(value, cfg!(windows))
}

fn clean_for(value: Option<&str>, windows: bool) -> String {
    let value = value.unwrap_or("");
    // A value of `.` or `..` would name a directory.
    if !value.is_empty() && value.chars().all(|c| c == '.') {
        return value.replace('.', "_");
    }
    let bad = |c: char| c == '/' || c.is_control() || (windows && r#"\:*?"<>|"#.contains(c));
    let mut value: String = value
        .chars()
        .map(|c| if bad(c) { '_' } else { c })
        .collect();
    if windows {
        // Windows drops a final dot or space, so the name would change.
        if value.ends_with(['.', ' ']) {
            value.pop();
            value.push('_');
        }
        // A device name, also with an extension, opens the device.
        let stem = value.split('.').next().unwrap_or("").trim_end();
        let device = ["CON", "PRN", "AUX", "NUL"]
            .iter()
            .any(|name| stem.eq_ignore_ascii_case(name))
            || ["COM", "LPT"].iter().any(|name| {
                // Windows counts the superscripts ¹ ² ³ as digits here too.
                stem.get(..3).is_some_and(|s| s.eq_ignore_ascii_case(name))
                    && matches!(
                        stem[3..].chars().collect::<Vec<_>>()[..],
                        ['1'..='9' | '¹' | '²' | '³']
                    )
            });
        if device {
            value.insert(stem.len(), '_');
        }
    }
    value
}

/// Gives the file extension for an image type, or `bin`.
fn extension(mime: Option<&str>) -> String {
    let mime = mime.unwrap_or("").to_ascii_lowercase();
    match mime.strip_prefix("image/") {
        Some("jpeg") => "jpg".into(),
        Some("svg+xml") => "svg".into(),
        Some("x-icon" | "vnd.microsoft.icon") => "ico".into(),
        Some(sub) if !sub.is_empty() && sub.bytes().all(|b| b.is_ascii_alphanumeric()) => {
            sub.into()
        }
        _ => "bin".into(),
    }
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
    let current = client.current()?;
    // One player that fails to answer must not hide the others.
    let rows: Vec<_> = players
        .iter()
        .map(|p| {
            let status = p.status().unwrap_or_else(|err| {
                warn!("now: {}: {err}", p.id());
                Status::default()
            });
            (p, status, current.as_ref() == Some(p))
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
    shuffle: bool,
    repeat: bool,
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
                shuffle: caps.shuffle,
                repeat: caps.repeat,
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

    #[test]
    fn templates_expand() {
        let value = |field: &str| (field == "ext").then(|| "png".to_owned());
        assert_eq!(expand("cover.{ext}", value).unwrap(), "cover.png");
        assert_eq!(expand("{{a}}.{ext}", value).unwrap(), "{a}.png");
        assert!(expand("{nope}", value).is_err());
        assert!(expand("{ext", value).is_err());
        assert!(expand("a}b", value).is_err());
    }

    #[test]
    fn empty_fields_keep_the_start_of_the_path() {
        assert!(same_start("{album}/x", "Album/x"));
        assert!(!same_start("{album}/x", "/x"));
        assert!(same_start("{title}", "日本"));
        #[cfg(not(windows))]
        assert!(same_start("/{artist}/x", "//x"));
        #[cfg(windows)]
        {
            assert!(!same_start("/{artist}/x", "//x"));
            assert!(!same_start(r"\{artist}\{album}", r"\\Album"));
            assert!(same_start(
                r"\\server\share\{album}",
                r"\\server\share\Album"
            ));
            assert!(!same_start("/{artist}/{album}", "//Album/x"));
            assert!(!same_start(r"\{artist}\{album}", r"\\Album\x"));
            assert!(same_start(r"C:\{artist}", r"C:\Artist"));
        }
    }

    #[test]
    fn values_are_safe_in_file_names() {
        assert_eq!(clean(Some("AC/DC\n")), "AC_DC_");
        assert_eq!(clean(Some("..")), "__");
        assert_eq!(clean(Some("...And Justice")), "...And Justice");
        assert_eq!(clean(None), "");
        assert_eq!(clean_for(Some("a\\b:c"), true), "a_b_c");
        assert_eq!(clean_for(Some("Nul"), true), "Nul_");
        assert_eq!(clean_for(Some("com1.txt"), true), "com1_.txt");
        assert_eq!(clean_for(Some("Console"), true), "Console");
        assert_eq!(clean_for(Some("COM0"), true), "COM0");
        assert_eq!(clean_for(Some("lpt²"), true), "lpt²_");
        assert_eq!(clean_for(Some("COM10"), true), "COM10");
        assert_eq!(clean_for(Some("Cé1"), true), "Cé1");
        assert_eq!(clean_for(Some("Song."), true), "Song_");
        assert_eq!(clean_for(Some("Nul"), false), "Nul");
    }

    #[test]
    fn extensions_follow_the_type() {
        assert_eq!(extension(Some("image/jpeg")), "jpg");
        assert_eq!(extension(Some("Image/PNG")), "png");
        assert_eq!(extension(Some("image/svg+xml")), "svg");
        assert_eq!(extension(Some("image/x-weird")), "bin");
        assert_eq!(extension(Some("text/html")), "bin");
        assert_eq!(extension(None), "bin");
    }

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
    fn repeat_cycles_through_every_mode() {
        assert_eq!(cycle(Repeat::Off), Repeat::List);
        assert_eq!(cycle(Repeat::List), Repeat::Track);
        assert_eq!(cycle(Repeat::Track), Repeat::Off);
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
