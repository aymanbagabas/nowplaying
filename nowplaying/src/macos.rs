//! The macOS backend, over the private MediaRemote framework.
//!
//! Since macOS 15.4, only entitled processes can use MediaRemote. One of them
//! is `/usr/bin/perl`, so this backend runs the
//! [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) Perl
//! script, which loads the adapter dylib into Perl and prints JSON.
//!
//! The adapter's `list` function gives every app that gives now playing
//! information, and each one is a player. `get --bundle-id` reads any of
//! them, but `send` and `seek` go only to the app that the system selects as
//! the now playing app, so only that player accepts commands.
//!
//! A watch runs the adapter's `stream` function, which prints the now
//! playing information of the now playing app each time that it changes.
//! MediaRemote does not always tell it when another app becomes the now
//! playing app, so the watch can miss a switch.

use std::io::{BufRead, BufReader, Read};
use std::os::unix::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as Process, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::watch::{Closed, Sink};
use crate::{
    Artwork, Capabilities, Command, Error, MAX_ARTWORK, MediaType, Metadata, PlaybackStatus,
    Repeat, Result, Status,
};

const DYLIB: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/MediaRemoteAdapter"));
const SCRIPT: &str = include_str!("../mediaremote-adapter/bin/mediaremote-adapter.pl");
/// A hash of `DYLIB` and `SCRIPT`, from build.rs.
const HASH: &str = env!("NOWPLAYING_ADAPTER_HASH");

/// The `MRCommand` ids that the adapter's `send` takes and that
/// `supportedCommands` reports.
const PLAY: i64 = 0;
const PAUSE: i64 = 1;
const TOGGLE: i64 = 2;
const STOP: i64 = 3;
const NEXT: i64 = 4;
const PREVIOUS: i64 = 5;
const SEEK: i64 = 24;
const SET_REPEAT: i64 = 25;
const SET_SHUFFLE: i64 = 26;

pub(crate) struct Client {
    adapter: Arc<Adapter>,
}

impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            adapter: Arc::new(Adapter::install(&cache_dir()?)?),
        })
    }

    pub fn players(&self) -> Result<Vec<Player>> {
        Ok(self
            .adapter
            .list()?
            .into_iter()
            .map(|entry| Player {
                app: entry.app,
                bundle: entry.bundle,
                pid: entry.pid,
                adapter: self.adapter.clone(),
            })
            .collect())
    }

    /// The current player is the now playing app now. A plain `get` gives
    /// its process with one adapter call.
    pub fn current(&self, players: &[Player]) -> Result<Option<usize>> {
        let Some(pid) = self.adapter.now_playing()? else {
            return Ok(None);
        };
        Ok(players.iter().position(|player| player.pid == pid))
    }

    /// The sessions are the processes of the now playing apps.
    pub fn watch(&self, sink: Sink<i64>) -> Result<Watch> {
        self.adapter.repair()?;
        let mut child = Process::new("/usr/bin/perl")
            .args(["-e", ORPHAN_GUARD, "--"])
            .arg(&self.adapter.script)
            .arg(&self.adapter.framework)
            .args(["stream", "--micros", "--no-diff"])
            .args(["--no-artwork", "--allow-missing-title"])
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|err| Error::Platform(format!("cannot run /usr/bin/perl: {err}").into()))?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let stderr = child.stderr.take().expect("stderr is piped");
        // Read stderr all the time, so that a full pipe never blocks the
        // adapter.
        let errors = std::thread::spawn(move || tail(stderr));
        let adapter = self.adapter.clone();
        let reader = std::thread::spawn(move || {
            stream(BufReader::new(stdout), sink, errors, |info| {
                adapter.id(info)
            })
        });
        Ok(Watch {
            child,
            reader: Some(reader),
        })
    }
}

/// Runs the adapter script, given as the first argument, in a process that
/// stops when the stdin pipe closes. The kernel closes the pipe when this
/// process ends, even when a signal ends it and `Watch::drop` never runs.
/// A forked watcher waits for the end of stdin, then stops the adapter. It
/// closes its copies of stdout and stderr, so that the stream still ends
/// when the adapter ends by itself.
const ORPHAN_GUARD: &str = r#"
my $adapter = $$;
my $watcher = fork() // die "fork: $!";
if ($watcher == 0) {
    close STDOUT;
    close STDERR;
    1 while sysread(STDIN, my $buf, 4096);
    kill "KILL", $adapter if getppid() == $adapter;
    exit 0;
}
close STDIN;
$0 = shift @ARGV;
do $0;
die $@ if $@;
"#;

/// The adapter `stream` process, which stops on drop.
pub(crate) struct Watch {
    child: Child,
    reader: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        // The output pipes close when the process ends, so the reader
        // thread ends too.
        drop(self.child.stdin.take());
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

/// Reads the lines of the adapter `stream` function until it ends. `id`
/// gives the id of a new now playing app.
fn stream(
    lines: impl BufRead,
    mut sink: Sink<i64>,
    errors: JoinHandle<String>,
    mut id: impl FnMut(&Info) -> String,
) {
    for line in lines.lines() {
        let line = match line {
            Ok(line) => line,
            Err(err) => {
                return sink.fatal(Error::Platform(
                    format!("cannot read the mediaremote-adapter stream: {err}").into(),
                ));
            }
        };
        if !line.trim().is_empty() && on_line(&mut sink, &line, now_micros(), &mut id).is_err() {
            return;
        }
    }
    let stderr = errors.join().unwrap_or_default();
    sink.fatal(Error::Platform(
        format!("the mediaremote-adapter stream stopped: {}", stderr.trim()).into(),
    ));
}

/// Handles one line of the stream. A new process is a new player, even for
/// the same app.
fn on_line(
    sink: &mut Sink<i64>,
    line: &str,
    now: i64,
    id: &mut impl FnMut(&Info) -> String,
) -> Result<(), Closed> {
    let info = match parse_stream(line) {
        Ok(info) => info,
        Err(err) => return sink.error(err),
    };
    let pid = info.as_ref().map(|info| info.pid);
    let old = sink.keys().next().copied();
    if let Some(old) = old
        && Some(old) != pid
    {
        sink.remove(&old)?;
    }
    if let Some(info) = info {
        if !sink.contains(&info.pid) {
            // The sink has no other player now, so it gives the player this
            // id unchanged.
            sink.add(info.pid, &id(&info));
        }
        sink.update(&info.pid, Ok(info.status(now)))?;
    }
    sink.current(pid.as_ref())
}

/// Reads a line of `stream --no-diff`, which has the form
/// `{"type":"data","diff":false,"payload":{...}}`. The payload is what `get`
/// prints, or an empty object when there is no now playing app.
fn parse_stream(line: &str) -> Result<Option<Info>> {
    let invalid = |what: &str| {
        Error::Platform(format!("mediaremote-adapter printed {what}: {}", line.trim()).into())
    };
    let mut value: Value = serde_json::from_str(line).map_err(|_| invalid("invalid JSON"))?;
    match value.get_mut("payload").map(Value::take) {
        Some(Value::Object(map)) if map.is_empty() => Ok(None),
        Some(payload) => Info::new(payload, line),
        None => Err(invalid("no payload")),
    }
}

/// Keeps the last 4 KiB that `reader` gives, until it ends.
fn tail(mut reader: impl Read) -> String {
    const MAX: usize = 4096;
    let mut buf = [0; MAX];
    let mut tail = Vec::new();
    while let Ok(n @ 1..) = reader.read(&mut buf) {
        tail.extend_from_slice(&buf[..n]);
        if tail.len() > MAX {
            tail.drain(..tail.len() - MAX);
        }
    }
    String::from_utf8_lossy(&tail).into_owned()
}

pub(crate) struct Player {
    app: String,
    /// The bundle identifier, with which `get --bundle-id` reads the player.
    bundle: Option<String>,
    /// The process of the app. It tells this player from the other
    /// processes of the same app, and from a later process of it.
    pid: i64,
    adapter: Arc<Adapter>,
}

impl Player {
    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn is_current(&self) -> Result<bool> {
        Ok(self.adapter.now_playing()? == Some(self.pid))
    }

    pub fn status(&self) -> Result<Status> {
        let (info, current) = self.read()?;
        Ok(info.player_status(current, now_micros()))
    }

    pub fn artwork(&self) -> Result<Option<Artwork>> {
        self.own(true)?.artwork()
    }

    pub fn command(&self, command: Command) -> Result<()> {
        let info = self.current(command.name())?;
        let id = match command {
            Command::Play => PLAY,
            Command::Pause => PAUSE,
            Command::Toggle => info.toggle(),
            Command::Stop => STOP,
            Command::Next => NEXT,
            Command::Previous => PREVIOUS,
        };
        // The adapter checks that the app supports the command.
        self.adapter
            .run(&["send", &id.to_string()], command.name())?;
        Ok(())
    }

    pub fn set_position(&self, position: Duration) -> Result<()> {
        // The adapter sends a seek without a check, so check here.
        if !self.current("seek")?.status(now_micros()).capabilities.seek {
            return Err(Error::Rejected("seek"));
        }
        let micros = position.as_micros().min(i64::MAX as u128).to_string();
        self.adapter.run(&["seek", &micros], "seek")?;
        Ok(())
    }

    /// Reads the player, which must be the now playing app: the adapter
    /// sends commands only to the now playing app, and a command must not go
    /// to another app. `command` is the command that `Error::Rejected`
    /// reports.
    fn current(&self, command: &'static str) -> Result<Info> {
        match self.read()? {
            (info, true) => Ok(info),
            (_, false) => Err(Error::Rejected(command)),
        }
    }

    /// Reads the player without artwork, and tells whether it is the now
    /// playing app. A plain `get` reads the now playing app, so one adapter
    /// call is enough for it.
    fn read(&self) -> Result<(Info, bool)> {
        match self.adapter.get(false)? {
            Some(info) if info.pid == self.pid => Ok((info, true)),
            _ => Ok((self.own(false)?, false)),
        }
    }

    /// Reads the player by its bundle identifier, even when it is not the
    /// now playing app. A process without a bundle can only be read while it
    /// is the now playing app.
    fn own(&self, artwork: bool) -> Result<Info> {
        let infos = match &self.bundle {
            Some(bundle) => self.adapter.get_bundle(bundle, artwork)?,
            None => self.adapter.get(artwork)?.into_iter().collect(),
        };
        infos
            .into_iter()
            .find(|info| info.pid == self.pid)
            .ok_or_else(|| {
                Error::Platform(
                    format!("{} no longer gives now playing information", self.app).into(),
                )
            })
    }
}

/// An app that gives now playing information, from the adapter's `list`.
struct Entry {
    pid: i64,
    bundle: Option<String>,
    app: String,
}

impl Entry {
    /// Reads the output of `list`. The adapter gives the apps in no fixed
    /// order, so they are sorted by process, which keeps the ids of the
    /// processes of one app stable.
    fn parse(json: &str) -> Result<Vec<Self>> {
        let Value::Array(items) = parse_json(json)? else {
            return Err(Error::Platform(
                format!(
                    "mediaremote-adapter printed unexpected JSON: {}",
                    json.trim()
                )
                .into(),
            ));
        };
        let mut entries: Vec<Self> = items
            .iter()
            .filter_map(|item| {
                // An app without a process cannot be told from the others.
                let pid = item.get("processIdentifier")?.as_i64()?;
                let bundle = text(item, "bundleIdentifier");
                Some(Self {
                    pid,
                    app: app_id(
                        text(item, "parentApplicationBundleIdentifier"),
                        bundle.clone(),
                        pid,
                    ),
                    bundle,
                })
            })
            .collect();
        entries.sort_by_key(|entry| entry.pid);
        Ok(entries)
    }
}

/// The extracted adapter.
struct Adapter {
    script: PathBuf,
    framework: PathBuf,
}

impl Adapter {
    /// Writes the adapter to `dir`, unless an earlier client did so. The
    /// hash in the directory name keeps versions of the library apart.
    fn install(dir: &Path) -> Result<Self> {
        let dir = dir.join(format!("nowplaying-{HASH}"));
        let adapter = Self {
            framework: dir.join("MediaRemoteAdapter.framework"),
            script: dir.join("mediaremote-adapter.pl"),
        };
        adapter.write()?;
        Ok(adapter)
    }

    fn write(&self) -> Result<()> {
        write_once(&self.framework.join("MediaRemoteAdapter"), DYLIB)?;
        write_once(&self.script, SCRIPT.as_bytes())
    }

    /// Writes the adapter again when a file is gone or has the wrong size,
    /// for example after a cleanup tool emptied the cache directory. The
    /// size check is cheap, so it runs before each call.
    fn repair(&self) -> Result<()> {
        let size = |path: &Path| std::fs::metadata(path).map(|m| m.len()).ok();
        if size(&self.framework.join("MediaRemoteAdapter")) != Some(DYLIB.len() as u64)
            || size(&self.script) != Some(SCRIPT.len() as u64)
        {
            self.write()?;
        }
        Ok(())
    }

    /// Reads the now playing app, or `None` when there is none.
    fn get(&self, artwork: bool) -> Result<Option<Info>> {
        let mut args = vec!["get", "--micros", "--allow-missing-title"];
        if !artwork {
            args.push("--no-artwork");
        }
        Info::parse(&self.run(&args, "get")?)
    }

    /// Reads every app with the bundle identifier `bundle`, or with a parent
    /// app that has it.
    fn get_bundle(&self, bundle: &str, artwork: bool) -> Result<Vec<Info>> {
        let option = format!("--bundle-id={bundle}");
        let mut args = vec!["get", "--micros", "--allow-missing-title", &option];
        if !artwork {
            args.push("--no-artwork");
        }
        Info::parse_list(&self.run(&args, "get")?)
    }

    /// The process of the now playing app, or `None` when there is none.
    fn now_playing(&self) -> Result<Option<i64>> {
        Ok(self.get(false)?.map(|info| info.pid))
    }

    fn list(&self) -> Result<Vec<Entry>> {
        Entry::parse(&self.run(&["list"], "list")?)
    }

    /// The id that `Client::players` gives to the process of `info`, or the
    /// app when the process is not in the list.
    fn id(&self, info: &Info) -> String {
        let Ok(entries) = self.list() else {
            return info.app();
        };
        let ids = crate::unique_ids(entries.iter().map(|entry| entry.app.as_str()));
        entries
            .iter()
            .zip(ids)
            .find(|(entry, _)| entry.pid == info.pid)
            .map_or_else(|| info.app(), |(_, id)| id)
    }

    /// The Perl command that runs an adapter function, which comes as more
    /// arguments.
    fn command(&self) -> Process {
        let mut command = Process::new("/usr/bin/perl");
        command
            .arg(&self.script)
            .arg(&self.framework)
            // The adapter takes its options from the environment, and Perl
            // reads settings such as PERL5OPT from it, so give it none.
            .env_clear();
        command
    }

    /// Runs an adapter function and returns its output. `name` is the
    /// command that `Error::Rejected` reports.
    fn run(&self, args: &[&str], name: &'static str) -> Result<String> {
        self.repair()?;
        let output =
            self.command().args(args).output().map_err(|err| {
                Error::Platform(format!("cannot run /usr/bin/perl: {err}").into())
            })?;
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !output.status.success() {
            if stderr.contains("is not supported by") || stderr.contains("is disabled with") {
                return Err(Error::Rejected(name));
            }
            return Err(Error::Platform(
                format!(
                    "mediaremote-adapter {} failed ({}): {}",
                    args[0],
                    output.status,
                    stderr.trim()
                )
                .into(),
            ));
        }
        let stdout =
            String::from_utf8(output.stdout).map_err(|err| Error::Platform(Box::new(err)))?;
        // When MediaRemote does not answer in time, `get` prints `null`, as
        // it does when no app plays, and exits with success.
        if stdout.trim() == "null" && stderr.contains("timed out") {
            return Err(Error::Platform(
                format!("mediaremote-adapter {}: {}", args[0], stderr.trim()).into(),
            ));
        }
        Ok(stdout)
    }
}

/// Writes `data` to `path` when the file does not already hold it. The data
/// goes to a temporary file first, so another process or thread never sees a
/// partial file.
fn write_once(path: &Path, data: &[u8]) -> Result<()> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    if std::fs::read(path).is_ok_and(|old| old == data) {
        return Ok(());
    }
    let failed = |err: std::io::Error| Error::Platform(format!("{}: {err}", path.display()).into());
    std::fs::create_dir_all(path.parent().expect("path has a parent")).map_err(failed)?;
    let name = path.file_name().expect("path has a name").to_string_lossy();
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let temp = path.with_file_name(format!(".{name}.{}.{id}.tmp", std::process::id()));
    std::fs::write(&temp, data)
        .and_then(|()| std::fs::rename(&temp, path))
        .inspect_err(|_| {
            let _ = std::fs::remove_file(&temp);
        })
        .map_err(failed)
}

fn parse_json(json: &str) -> Result<Value> {
    serde_json::from_str(json).map_err(|_| {
        Error::Platform(format!("mediaremote-adapter printed invalid JSON: {}", json.trim()).into())
    })
}

/// A string value, unless it is empty or blank.
fn text_value(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(str::to_owned)
}

fn text(object: &Value, key: &str) -> Option<String> {
    text_value(object.get(key)?)
}

/// The app of a process: its bundle identifier, such as
/// `com.spotify.client`. An app that plays through a helper, such as Safari
/// through `com.apple.WebKit.GPU`, gets the identifier of the app. A process
/// without a bundle, such as a command line tool, gets its process name.
fn app_id(parent: Option<String>, bundle: Option<String>, pid: i64) -> String {
    parent
        .or(bundle)
        .or_else(|| process_name(pid))
        .unwrap_or_else(|| format!("pid {pid}"))
}

fn now_micros() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_micros() as i64)
}

/// The now playing information that `get --micros` prints.
struct Info {
    pid: i64,
    map: Map<String, Value>,
}

impl Info {
    fn parse(json: &str) -> Result<Option<Self>> {
        Self::new(parse_json(json)?, json)
    }

    /// Reads the list that `get --bundle-id` prints.
    fn parse_list(json: &str) -> Result<Vec<Self>> {
        let Value::Array(items) = parse_json(json)? else {
            return Err(Error::Platform(
                format!(
                    "mediaremote-adapter printed unexpected JSON: {}",
                    json.trim()
                )
                .into(),
            ));
        };
        let mut infos = Vec::new();
        for item in items {
            infos.extend(Self::new(item, json)?);
        }
        Ok(infos)
    }

    /// Reads a `get` dictionary. `json` is the text that it came from, for
    /// the errors.
    fn new(value: Value, json: &str) -> Result<Option<Self>> {
        let invalid = |what: &str| {
            Error::Platform(format!("mediaremote-adapter printed {what}: {}", json.trim()).into())
        };
        let map = match value {
            Value::Null => return Ok(None),
            Value::Object(map) => map,
            _ => return Err(invalid("unexpected JSON")),
        };
        let pid = map
            .get("processIdentifier")
            .and_then(Value::as_i64)
            .ok_or_else(|| invalid("no process identifier"))?;
        Ok(Some(Self { pid, map }))
    }

    fn text(&self, key: &str) -> Option<String> {
        text_value(self.map.get(key)?)
    }

    fn number(&self, key: &str) -> Option<f64> {
        self.map.get(key).and_then(Value::as_f64)
    }

    /// Reads a shuffle or repeat mode. Apps that use `MPRemoteCommandCenter`
    /// do not give `key`. They give the mode as an option of the enabled
    /// command that sets it.
    fn mode(&self, key: &str, command: i64, option: &str) -> Option<i64> {
        self.map.get(key).and_then(Value::as_i64).or_else(|| {
            self.commands()
                .find(|c| c.get("id").and_then(Value::as_i64) == Some(command))
                .filter(|c| c.get("enabled").and_then(Value::as_bool) == Some(true))?
                .get("options")?
                .get(format!("kMRMediaRemoteCommandInfo{option}"))?
                .as_i64()
        })
    }

    fn commands(&self) -> impl Iterator<Item = &Value> {
        self.map
            .get("supportedCommands")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
    }

    fn micros(&self, key: &str) -> Option<i64> {
        self.number(key).map(|n| n as i64)
    }

    fn app(&self) -> String {
        app_id(
            self.text("parentApplicationBundleIdentifier"),
            self.text("bundleIdentifier"),
            self.pid,
        )
    }

    /// MediaRemote has a stopped state, but the adapter reports only whether
    /// the app plays, so a stopped app shows as paused.
    fn status(&self, now: i64) -> Status {
        let playing = self.playing();
        let duration = self
            .micros("durationMicros")
            .filter(|&n| n > 0)
            .map(|n| Duration::from_micros(n as u64));
        let metadata = Metadata {
            title: self.text("title"),
            artist: self.text("artist"),
            album: self.text("album"),
            album_artist: None,
            track_number: self
                .number("trackNumber")
                .map(|n| n as u32)
                .filter(|&n| n > 0),
            track_count: self
                .number("totalTrackCount")
                .map(|n| n as u32)
                .filter(|&n| n > 0),
            duration,
            art_url: None,
            genres: self.text("genre").into_iter().collect(),
            composers: self.text("composer").into_iter().collect(),
            media_type: self.text("mediaType").and_then(|t| media_type(&t)),
        };
        // Apps report the position only now and then, so while the app plays
        // the position moves on from the last report at the playback rate.
        let position = self.micros("elapsedTimeMicros").map(|elapsed| {
            let mut position = elapsed;
            let updated = self.micros("timestampEpochMicros").unwrap_or(0);
            if playing && updated > 0 && now > updated {
                let rate = self.number("playbackRate").unwrap_or(1.0);
                position = position.saturating_add(((now - updated) as f64 * rate) as i64);
            }
            let position = Duration::from_micros(position.max(0) as u64);
            duration.map_or(position, |d| position.min(d))
        });
        Status {
            playback: if playing {
                PlaybackStatus::Playing
            } else {
                PlaybackStatus::Paused
            },
            metadata,
            position,
            capabilities: self.capabilities(),
            // The raw MediaRemote modes: 1 is off, 2 and 3 are on.
            shuffle: match self.mode("shuffleMode", SET_SHUFFLE, "ShuffleMode") {
                Some(1) => Some(false),
                Some(2 | 3) => Some(true),
                _ => None,
            },
            repeat: match self.mode("repeatMode", SET_REPEAT, "RepeatMode") {
                Some(1) => Some(Repeat::Off),
                Some(2) => Some(Repeat::Track),
                Some(3) => Some(Repeat::List),
                _ => None,
            },
            // Apps give a rate of 0 while they are paused.
            rate: self
                .number("playbackRate")
                .filter(|r| r.is_finite() && *r != 0.0),
        }
    }

    /// The status of a player. Only the now playing app accepts commands,
    /// so the other players have no capabilities.
    fn player_status(&self, current: bool, now: i64) -> Status {
        let mut status = self.status(now);
        if !current {
            status.capabilities = Capabilities::default();
        }
        status
    }

    fn playing(&self) -> bool {
        self.map.get("playing").and_then(Value::as_bool) == Some(true)
    }

    fn can(&self, id: i64) -> bool {
        self.commands().any(|command| {
            command.get("enabled").and_then(Value::as_bool) == Some(true)
                && command.get("id").and_then(Value::as_i64) == Some(id)
        })
    }

    /// The command that toggles playback. Some apps, such as Safari, accept
    /// play and pause but not toggle, so then it is play or pause.
    fn toggle(&self) -> i64 {
        if self.can(TOGGLE) {
            TOGGLE
        } else if self.playing() {
            PAUSE
        } else {
            PLAY
        }
    }

    fn capabilities(&self) -> Capabilities {
        let can = |id| self.can(id);
        Capabilities {
            play: can(PLAY),
            pause: can(PAUSE),
            toggle: can(self.toggle()),
            stop: can(STOP),
            next: can(NEXT),
            previous: can(PREVIOUS),
            seek: can(SEEK),
        }
    }

    fn artwork(&self) -> Result<Option<Artwork>> {
        use base64::Engine;

        let Some(encoded) = self.text("artworkData") else {
            return Ok(None);
        };
        if encoded.len() as u64 / 4 * 3 > MAX_ARTWORK {
            return Err(Error::Artwork(
                format!("the artwork is too large ({} base64 bytes)", encoded.len()).into(),
            ));
        }
        let data = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|err| Error::Artwork(Box::new(err)))?;
        if data.is_empty() {
            return Ok(None);
        }
        let declared = self.text("artworkMimeType");
        Ok(Some(Artwork::bytes(data, declared.as_deref())))
    }
}

/// The private cache directory of the user, which macOS makes with mode 0700.
/// The library does not use `$TMPDIR`, because that can be a shared
/// directory where another user can replace the adapter.
fn cache_dir() -> Result<PathBuf> {
    let mut buf = vec![0u8; 1024];
    // SAFETY: `confstr` writes at most `buf.len()` bytes to `buf`.
    let len = unsafe {
        libc::confstr(
            libc::_CS_DARWIN_USER_CACHE_DIR,
            buf.as_mut_ptr().cast(),
            buf.len(),
        )
    };
    if len == 0 || len > buf.len() {
        return Err(Error::Platform(
            format!(
                "cannot find the cache directory: {}",
                std::io::Error::last_os_error()
            )
            .into(),
        ));
    }
    buf.truncate(len - 1);
    Ok(PathBuf::from(std::ffi::OsString::from_vec(buf)))
}

fn process_name(pid: i64) -> Option<String> {
    let pid = i32::try_from(pid).ok()?;
    let mut buf = [0u8; 256];
    // SAFETY: `proc_name` writes at most `buf.len()` bytes to `buf`.
    let len = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    let name = String::from_utf8_lossy(buf.get(..usize::try_from(len).ok()?)?);
    (!name.is_empty()).then(|| name.into_owned())
}

/// Maps the `mediaType` string. MediaRemote does not document its values;
/// the adapter has seen `MRMediaRemoteMediaTypeMusic` and
/// `kMRMediaRemoteNowPlayingInfoTypeAudio`.
fn media_type(kind: &str) -> Option<MediaType> {
    if kind.contains("Music") || kind.contains("Audio") {
        Some(MediaType::Audio)
    } else if kind.contains("Video") {
        Some(MediaType::Video)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = 1_000_000;

    fn parse(json: &str) -> Info {
        Info::parse(json).unwrap().unwrap()
    }

    #[test]
    fn threads_install_the_same_file() {
        let dir = std::env::temp_dir().join(format!("nowplaying-test-{}", std::process::id()));
        let path = dir.join("file");
        let threads: Vec<_> = (0..16)
            .map(|_| {
                let path = path.clone();
                std::thread::spawn(move || write_once(&path, b"data"))
            })
            .collect();
        for thread in threads {
            thread.join().unwrap().unwrap();
        }
        assert_eq!(std::fs::read(&path).unwrap(), b"data");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn deleted_files_are_written_again() {
        let dir = std::env::temp_dir().join(format!("nowplaying-repair-{}", std::process::id()));
        let adapter = Adapter::install(&dir).unwrap();
        std::fs::remove_file(&adapter.script).unwrap();
        std::fs::write(adapter.framework.join("MediaRemoteAdapter"), b"").unwrap();
        adapter.repair().unwrap();
        assert_eq!(std::fs::read(&adapter.script).unwrap(), SCRIPT.as_bytes());
        assert_eq!(
            std::fs::read(adapter.framework.join("MediaRemoteAdapter")).unwrap(),
            DYLIB
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn list_gives_one_entry_for_each_process() {
        let entries = Entry::parse(
            r#"[{"nowPlaying":false,"processIdentifier":9,"displayName":"Safari",
                "bundleIdentifier":"com.apple.WebKit.GPU",
                "parentApplicationBundleIdentifier":"com.apple.Safari"},
                {"nowPlaying":true,"processIdentifier":7,
                "bundleIdentifier":"com.example.player",
                "parentApplicationBundleIdentifier":null},
                {"nowPlaying":false,"bundleIdentifier":"com.example.nopid",
                "parentApplicationBundleIdentifier":null},
                {"nowPlaying":false,"processIdentifier":2147483000,
                "parentApplicationBundleIdentifier":null}]"#,
        )
        .unwrap();
        let summary: Vec<_> = entries
            .iter()
            .map(|e| (e.pid, e.app.as_str(), e.bundle.as_deref()))
            .collect();
        // Sorted by process, without the entry that has no process.
        assert_eq!(
            summary,
            [
                (7, "com.example.player", Some("com.example.player")),
                (9, "com.apple.Safari", Some("com.apple.WebKit.GPU")),
                (2147483000, "pid 2147483000", None),
            ]
        );
        assert!(Entry::parse("[]").unwrap().is_empty());
        assert!(Entry::parse("null").is_err());
    }

    #[test]
    fn get_bundle_gives_each_process() {
        let infos = Info::parse_list(
            r#"[{"processIdentifier":7,"title":"A"},{"processIdentifier":8,"title":"B"}]"#,
        )
        .unwrap();
        let titles: Vec<_> = infos
            .iter()
            .map(|info| (info.pid, info.text("title")))
            .collect();
        assert_eq!(titles, [(7, Some("A".into())), (8, Some("B".into()))]);
        assert!(Info::parse_list("[]").unwrap().is_empty());
        assert!(Info::parse_list(r#"{"processIdentifier":7}"#).is_err());
    }

    #[test]
    fn only_the_now_playing_app_has_capabilities() {
        let info = parse(
            r#"{"processIdentifier":7,"playing":true,
                "supportedCommands":[{"id":0,"enabled":true},{"id":24,"enabled":true}]}"#,
        );
        let current = info.player_status(true, 0).capabilities;
        assert!(current.play && current.seek);
        let other = info.player_status(false, 0);
        assert_eq!(other.capabilities, Capabilities::default());
        assert_eq!(other.playback, PlaybackStatus::Playing);
    }

    #[test]
    fn null_means_no_player() {
        assert!(Info::parse("null\n").unwrap().is_none());
        assert!(Info::parse("{}").is_err());
    }

    #[test]
    fn status_moves_the_position_on_while_playing() {
        let info = parse(
            r#"{"processIdentifier":7,"bundleIdentifier":"com.example.player",
                "title":"Song","artist":"Artist","album":"","trackNumber":3,
                "durationMicros":180000000,"elapsedTimeMicros":60000000,
                "timestampEpochMicros":1000000000,"playbackRate":2,"playing":true,
                "supportedCommands":[{"id":0,"name":"Play","enabled":true},
                    {"id":1,"name":"Pause","enabled":false},
                    {"id":24,"name":"SeekToPlaybackPosition","enabled":true,"options":{}}]}"#,
        );
        assert_eq!(info.app(), "com.example.player");
        let helper = parse(
            r#"{"processIdentifier":7,"bundleIdentifier":"com.apple.WebKit.GPU",
                "parentApplicationBundleIdentifier":"com.apple.Safari"}"#,
        );
        assert_eq!(helper.app(), "com.apple.Safari");
        let status = info.status(1_000 * SECOND + 10 * SECOND);
        assert_eq!(status.playback, PlaybackStatus::Playing);
        assert_eq!(status.position, Some(Duration::from_secs(80)));
        assert_eq!(status.metadata.title.as_deref(), Some("Song"));
        assert_eq!(status.metadata.album, None);
        assert_eq!(status.metadata.track_number, Some(3));
        assert_eq!(status.metadata.duration, Some(Duration::from_secs(180)));
        assert_eq!(
            status.capabilities,
            Capabilities {
                play: true,
                seek: true,
                ..Default::default()
            }
        );
        // The position stops at the end of the track.
        let late = info.status(2_000 * SECOND);
        assert_eq!(late.position, Some(Duration::from_secs(180)));
        // An absurd rate or position from the app does not overflow.
        let absurd = parse(
            r#"{"processIdentifier":7,"playing":true,"durationMicros":180000000,
                "elapsedTimeMicros":1e19,"timestampEpochMicros":1000000000,"playbackRate":1e300}"#,
        );
        assert_eq!(
            absurd.status(2_000 * SECOND).position,
            Some(Duration::from_secs(180))
        );
    }

    #[test]
    fn status_reads_genre_shuffle_repeat_and_rate() {
        let status = |json: &str| parse(json).status(0);
        let full = status(
            r#"{"processIdentifier":7,"genre":"Jazz","shuffleMode":3,
                "repeatMode":2,"playbackRate":0.5}"#,
        );
        assert_eq!(full.metadata.genres, ["Jazz"]);
        assert_eq!(full.shuffle, Some(true));
        assert_eq!(full.repeat, Some(Repeat::Track));
        assert_eq!(full.rate, Some(0.5));
        let off = status(r#"{"processIdentifier":7,"genre":"","shuffleMode":1,"repeatMode":1}"#);
        assert!(off.metadata.genres.is_empty());
        assert_eq!(off.shuffle, Some(false));
        assert_eq!(off.repeat, Some(Repeat::Off));
        assert_eq!(off.rate, None);
        let paused = status(r#"{"processIdentifier":7,"playbackRate":0}"#);
        assert_eq!(paused.rate, None);
        let albums = status(r#"{"processIdentifier":7,"shuffleMode":2,"repeatMode":3}"#);
        assert_eq!(albums.shuffle, Some(true));
        assert_eq!(albums.repeat, Some(Repeat::List));
        let unknown = status(r#"{"processIdentifier":7,"shuffleMode":0,"repeatMode":9}"#);
        assert_eq!(unknown.shuffle, None);
        assert_eq!(unknown.repeat, None);
        // Apps that use MPRemoteCommandCenter give the modes as command
        // options, and only an enabled command counts.
        let commands = status(
            r#"{"processIdentifier":7,"supportedCommands":[
                {"id":25,"enabled":true,"options":{"kMRMediaRemoteCommandInfoRepeatMode":3}},
                {"id":26,"enabled":false,"options":{"kMRMediaRemoteCommandInfoShuffleMode":1}}]}"#,
        );
        assert_eq!(commands.repeat, Some(Repeat::List));
        assert_eq!(commands.shuffle, None);
    }

    #[test]
    fn status_reads_track_count_media_type_and_composer() {
        let meta = |json: &str| parse(json).status(0).metadata;
        let full = meta(
            r#"{"processIdentifier":7,"totalTrackCount":12,"composer":"Bach",
                "mediaType":"MRMediaRemoteMediaTypeMusic"}"#,
        );
        assert_eq!(full.track_count, Some(12));
        assert_eq!(full.composers, ["Bach"]);
        assert_eq!(full.media_type, Some(MediaType::Audio));
        let audio =
            meta(r#"{"processIdentifier":7,"mediaType":"kMRMediaRemoteNowPlayingInfoTypeAudio"}"#);
        assert_eq!(audio.media_type, Some(MediaType::Audio));
        let video =
            meta(r#"{"processIdentifier":7,"mediaType":"kMRMediaRemoteNowPlayingInfoTypeVideo"}"#);
        assert_eq!(video.media_type, Some(MediaType::Video));
        let empty = meta(
            r#"{"processIdentifier":7,"totalTrackCount":0,"composer":" ",
                "mediaType":"MRMediaRemoteMediaTypeUnknown"}"#,
        );
        assert_eq!(empty.track_count, None);
        assert!(empty.composers.is_empty());
        assert_eq!(empty.media_type, None);
        assert_eq!(
            meta(r#"{"processIdentifier":7,"totalTrackCount":-1}"#).track_count,
            None
        );
    }

    #[test]
    fn toggle_falls_back_to_play_or_pause() {
        let info = |playing: bool, ids: &[i64]| {
            let commands: Vec<String> = ids
                .iter()
                .map(|id| format!(r#"{{"id":{id},"enabled":true}}"#))
                .collect();
            parse(&format!(
                r#"{{"processIdentifier":7,"playing":{playing},"supportedCommands":[{}]}}"#,
                commands.join(",")
            ))
        };
        assert_eq!(info(true, &[PLAY, PAUSE, TOGGLE]).toggle(), TOGGLE);
        assert_eq!(info(true, &[PLAY, PAUSE]).toggle(), PAUSE);
        assert_eq!(info(false, &[PLAY, PAUSE]).toggle(), PLAY);
        assert!(info(false, &[PLAY, PAUSE]).status(0).capabilities.toggle);
        assert!(!info(false, &[PAUSE]).status(0).capabilities.toggle);
    }

    #[test]
    fn paused_status_keeps_the_reported_position() {
        let info = parse(
            r#"{"processIdentifier":7,"playing":false,"elapsedTimeMicros":5000000,
                "timestampEpochMicros":1000000000}"#,
        );
        let status = info.status(2_000 * SECOND);
        assert_eq!(status.playback, PlaybackStatus::Paused);
        assert_eq!(status.position, Some(Duration::from_secs(5)));
        assert_eq!(status.capabilities, Capabilities::default());
    }

    fn events(rx: &std::sync::mpsc::Receiver<crate::watch::Message>) -> Vec<String> {
        rx.try_iter()
            .map(|message| match message {
                crate::watch::Message::Event(Ok(event)) => match event {
                    crate::Event::Changed { id, status } => format!(
                        "changed {id} {} {:?}",
                        status.playback,
                        status.metadata.title.as_deref()
                    ),
                    crate::Event::Removed { id } => format!("removed {id}"),
                    crate::Event::Current(id) => format!("current {id:?}"),
                },
                crate::watch::Message::Event(Err(_)) => "error".into(),
                crate::watch::Message::Fatal(_) => "fatal".into(),
            })
            .collect()
    }

    #[test]
    fn stream_lines_give_events() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(tx);
        let line = |pid: i64, title: &str, playing: bool| {
            format!(
                r#"{{"type":"data","diff":false,"payload":{{"playbackRate":1,
                "timestampEpochMicros":1000000000,"elapsedTimeMicros":5000000,
                "playing":{playing},"processIdentifier":{pid},
                "bundleIdentifier":"com.apple.WebKit.GPU",
                "parentApplicationBundleIdentifier":"com.apple.Safari","title":"{title}"}}}}"#
            )
        };
        let now = 1_000 * SECOND;
        for line in [
            line(7, "A", true),
            // Only the time moved on.
            line(7, "A", true),
            line(7, "A", false),
            // Another process of the same app is another player.
            line(8, "B", false),
            r#"{"type":"data","diff":false,"payload":{}}"#.into(),
            "not json".into(),
        ] {
            on_line(&mut sink, &line, now, &mut |info: &Info| info.app()).unwrap();
        }
        assert_eq!(
            events(&rx),
            [
                r#"changed com.apple.Safari playing Some("A")"#,
                r#"current Some("com.apple.Safari")"#,
                r#"changed com.apple.Safari paused Some("A")"#,
                "removed com.apple.Safari",
                r#"changed com.apple.Safari paused Some("B")"#,
                "removed com.apple.Safari",
                "current None",
                "error",
            ]
        );
    }

    #[test]
    fn stream_gives_a_new_process_the_id_from_the_list() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(tx);
        let mut calls = 0;
        let mut id = |info: &Info| {
            calls += 1;
            format!("{}#2", info.app())
        };
        let line = r#"{"type":"data","diff":false,"payload":{"processIdentifier":8,
            "bundleIdentifier":"com.example.player","title":"A","playing":true}}"#;
        on_line(&mut sink, line, 0, &mut id).unwrap();
        on_line(&mut sink, line, 0, &mut id).unwrap();
        assert_eq!(calls, 1);
        assert_eq!(
            events(&rx),
            [
                r#"changed com.example.player#2 playing Some("A")"#,
                r#"current Some("com.example.player#2")"#,
            ]
        );
    }

    #[test]
    fn stream_with_no_app_gives_no_current_player() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(tx);
        on_line(
            &mut sink,
            r#"{"type":"data","diff":false,"payload":{}}"#,
            0,
            &mut |info: &Info| info.app(),
        )
        .unwrap();
        assert!(parse_stream(r#"{"type":"data"}"#).is_err());
        assert_eq!(events(&rx), ["current None"]);
    }

    #[test]
    fn artwork_comes_from_base64_data() {
        let info = parse(
            r#"{"processIdentifier":7,"playing":true,
                "artworkData":"iVBORw0=","artworkMimeType":"image/jpeg"}"#,
        );
        assert_eq!(
            info.artwork().unwrap(),
            Some(Artwork::Bytes {
                mime: Some("image/png".into()),
                data: vec![0x89, b'P', b'N', b'G', 0x0D],
            })
        );
        assert_eq!(parse(r#"{"processIdentifier":7}"#).artwork().unwrap(), None);
        assert!(
            parse(r#"{"processIdentifier":7,"artworkData":"%%%"}"#)
                .artwork()
                .is_err()
        );
    }
}
