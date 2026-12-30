//! The macOS backend, over the private MediaRemote framework.
//!
//! Since macOS 15.4, only entitled processes can use MediaRemote. One of them
//! is `/usr/bin/perl`, so this backend runs the
//! [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) Perl
//! script, which loads the adapter dylib into Perl and prints JSON.
//!
//! The adapter's `list` function gives every app that gives now playing
//! information, and each one is a player. `get --bundle-id` reads any of
//! them, but `send`, `seek`, `shuffle`, and `repeat` go only to the app that the system selects as
//! the now playing app, so only that player accepts commands. `list` marks
//! that app, and a plain `get` reads only that app.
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

/// The MediaRemote shuffle and repeat modes. Shuffle mode 2 shuffles
/// albums, which also counts as shuffle on.
const SHUFFLE_OFF: i64 = 1;
const SHUFFLE_TRACKS: i64 = 3;
const REPEAT_OFF: i64 = 1;
const REPEAT_TRACK: i64 = 2;
const REPEAT_LIST: i64 = 3;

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
        let players = identify(self.adapter.list()?);
        Ok(players
            .into_iter()
            .map(|(id, info)| self.player(id, &info))
            .collect())
    }

    pub fn current(&self) -> Result<Option<Player>> {
        let current = find_now_playing(self.adapter.list()?);
        Ok(current.map(|(id, info)| self.player(id, &info)))
    }

    fn player(&self, id: String, info: &Info) -> Player {
        Player {
            id,
            app: info.app(),
            bundle: info
                .text("parentApplicationBundleIdentifier")
                .or_else(|| info.text("bundleIdentifier")),
            pid: info.pid,
            adapter: self.adapter.clone(),
        }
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
/// gives the id of a new player.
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
        if !line.trim().is_empty() && on_line(&mut sink, &line, now_micros, &mut id).is_err() {
            return;
        }
    }
    let stderr = errors.join().unwrap_or_default();
    sink.fatal(Error::Platform(
        format!("the mediaremote-adapter stream stopped: {}", stderr.trim()).into(),
    ));
}

/// Handles one line of the stream. A new process is a new player, even for
/// the same app. `now` gives the time after `id`, which can block.
fn on_line(
    sink: &mut Sink<i64>,
    line: &str,
    now: impl FnOnce() -> i64,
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
            sink.add(info.pid, &id(&info));
        }
        sink.update(&info.pid, Ok(info.status(now())))?;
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
        Some(payload) => Info::new(payload, line).map(Some),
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
    id: String,
    app: String,
    /// With it, `get --bundle-id` reads the player. It is the bundle of the
    /// parent app when there is one, because a helper such as
    /// `com.apple.WebKit.GPU` also plays for other apps, and `get` reads each
    /// app that matches.
    bundle: Option<String>,
    /// The process tells this player from the other processes of the same
    /// app, and from a later process of it.
    pid: i64,
    adapter: Arc<Adapter>,
}

impl Player {
    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn same(&self, other: &Self) -> bool {
        self.pid == other.pid
    }

    /// Only the now playing app accepts commands, so the other players have
    /// no capabilities. When the read of the now playing app fails, the
    /// player counts as another player, so that a slow app does not stop the
    /// read of this one. The position is estimated after the check, so a
    /// slow check does not make it old.
    pub fn status(&self) -> Result<Status> {
        let info = self.read(false)?;
        let current = self.is_now_playing().unwrap_or(false);
        let mut status = info.status(now_micros());
        if !current {
            status.capabilities = Capabilities::default();
        }
        Ok(status)
    }

    pub fn artwork(&self) -> Result<Option<Artwork>> {
        self.read(true)?.artwork()
    }

    /// A failed read is kept until after the check, so that a player that
    /// is not the now playing app reports `Error::Rejected`.
    pub fn command(&self, command: Command) -> Result<()> {
        let id = match command {
            Command::Play => Ok(PLAY),
            Command::Pause => Ok(PAUSE),
            Command::Toggle => self.read(false).map(|info| info.toggle()),
            Command::Stop => Ok(STOP),
            Command::Next => Ok(NEXT),
            Command::Previous => Ok(PREVIOUS),
        };
        if !self.is_now_playing()? {
            return Err(Error::Rejected(command.name()));
        }
        let id = id?;
        // The adapter checks that the app supports the command.
        self.adapter
            .run(&["send", &id.to_string()], command.name())?;
        Ok(())
    }

    pub fn set_position(&self, position: Duration) -> Result<()> {
        // The adapter sends a seek without a check, so check here. A failed
        // read is kept until after the now playing check, as in `command`.
        let seekable = self.read(false).map(|info| info.can(SEEK));
        if !self.is_now_playing()? || !seekable? {
            return Err(Error::Rejected("seek"));
        }
        let micros = position.as_micros().min(i64::MAX as u128).to_string();
        self.adapter.run(&["seek", &micros], "seek")?;
        Ok(())
    }

    pub fn set_shuffle(&self, on: bool) -> Result<()> {
        let mode = if on { SHUFFLE_TRACKS } else { SHUFFLE_OFF };
        self.set_mode("shuffle", SET_SHUFFLE, mode)
    }

    pub fn set_repeat(&self, mode: Repeat) -> Result<()> {
        self.set_mode("repeat", SET_REPEAT, repeat_mode(mode))
    }

    /// Runs the adapter's `shuffle` or `repeat` function, which is also the
    /// name that `Error::Rejected` reports. The adapter sets a mode without
    /// a check, so check here. A failed read is kept until after the now
    /// playing check, as in `command`.
    fn set_mode(&self, function: &'static str, command: i64, mode: i64) -> Result<()> {
        let settable = self.read(false).map(|info| info.can(command));
        if !self.is_now_playing()? || !settable? {
            return Err(Error::Rejected(function));
        }
        self.adapter.run(&[function, &mode.to_string()], function)?;
        Ok(())
    }

    /// The adapter sends commands only to the now playing app, so a command
    /// must not go out when another app is. Call it after the other reads,
    /// right before the send, so that another app has the least time to
    /// take over.
    fn is_now_playing(&self) -> Result<bool> {
        Ok(self.adapter.now_playing_pid()? == Some(self.pid))
    }

    fn read(&self, artwork: bool) -> Result<Info> {
        let Some(bundle) = &self.bundle else {
            return Err(Error::Platform(
                format!("{} has no bundle, so it cannot be read", self.app).into(),
            ));
        };
        self.adapter
            .get(bundle, artwork)?
            .into_iter()
            .find(|info| info.pid == self.pid)
            .ok_or_else(|| {
                Error::Platform(
                    format!("{} no longer gives now playing information", self.app).into(),
                )
            })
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

    /// Reads every app with the bundle identifier `bundle` or with a parent
    /// app that has it.
    fn get(&self, bundle: &str, artwork: bool) -> Result<Vec<Info>> {
        let bundle = format!("--bundle-id={bundle}");
        let mut args = vec!["get", "--micros", "--allow-missing-title", &bundle];
        if !artwork {
            args.push("--no-artwork");
        }
        Info::parse(&self.run(&args, "get")?)
    }

    /// The process of the now playing app. A plain `get` reads only that
    /// app, so it is much faster than `list`, which reads every app.
    fn now_playing_pid(&self) -> Result<Option<i64>> {
        let json = self.run(&["get", "--no-artwork", "--allow-missing-title"], "get")?;
        Ok(Info::parse(&json)?.pop().map(|info| info.pid))
    }

    /// Reads every app that gives now playing information.
    fn list(&self) -> Result<Vec<Info>> {
        Info::parse(&self.run(&["list"], "list")?)
    }

    /// The id that `Client::players` gives to the process of `info`.
    fn id(&self, info: &Info) -> String {
        identify(self.list().unwrap_or_default())
            .into_iter()
            .find(|(_, other)| other.pid == info.pid)
            .map_or_else(|| info.app(), |(id, _)| id)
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
        // When MediaRemote does not answer in time, a plain `get` prints
        // `null`, as it does when no app plays, and exits with success.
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

/// Gives each process of one `list` output its id: the app, and for a later
/// process of the same app, a `#2`, `#3`, ... suffix. The adapter gives the
/// apps in no fixed order, so they are sorted by process, which keeps the
/// ids of the processes of one app stable.
fn identify(mut infos: Vec<Info>) -> Vec<(String, Info)> {
    infos.sort_by_key(|info| info.pid);
    let apps: Vec<String> = infos.iter().map(Info::app).collect();
    let ids = crate::unique_ids(apps.iter().map(String::as_str));
    ids.into_iter().zip(infos).collect()
}

/// Finds the now playing app in one `list` output. Its id comes from the
/// same output, so it is the id that `Client::players` gives it.
fn find_now_playing(infos: Vec<Info>) -> Option<(String, Info)> {
    identify(infos)
        .into_iter()
        .find(|(_, info)| info.now_playing())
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
    /// Reads what `get` or `list` prints: `null`, one dictionary, or a list
    /// of them.
    fn parse(json: &str) -> Result<Vec<Self>> {
        let value = serde_json::from_str(json).map_err(|_| {
            Error::Platform(
                format!("mediaremote-adapter printed invalid JSON: {}", json.trim()).into(),
            )
        })?;
        match value {
            Value::Null => Ok(Vec::new()),
            // An app without a process cannot be told from the others.
            Value::Array(items) => Ok(items
                .into_iter()
                .filter_map(|item| Self::new(item, json).ok())
                .collect()),
            value => Ok(vec![Self::new(value, json)?]),
        }
    }

    /// Reads a `get` dictionary. `json` is the text that it came from, for
    /// the errors.
    fn new(value: Value, json: &str) -> Result<Self> {
        let invalid = |what: &str| {
            Error::Platform(format!("mediaremote-adapter printed {what}: {}", json.trim()).into())
        };
        let Value::Object(map) = value else {
            return Err(invalid("unexpected JSON"));
        };
        let pid = map
            .get("processIdentifier")
            .and_then(Value::as_i64)
            .ok_or_else(|| invalid("no process identifier"))?;
        Ok(Self { pid, map })
    }

    fn text(&self, key: &str) -> Option<String> {
        self.map
            .get(key)
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(str::to_owned)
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

    /// The bundle identifier, such as `com.spotify.client`. An app that
    /// plays through a helper, such as Safari through `com.apple.WebKit.GPU`,
    /// gets the identifier of the app. A process without a bundle, such as a
    /// command line tool, gets its process name.
    fn app(&self) -> String {
        self.text("parentApplicationBundleIdentifier")
            .or_else(|| self.text("bundleIdentifier"))
            .or_else(|| process_name(self.pid))
            .unwrap_or_else(|| format!("pid {}", self.pid))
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
            shuffle: match self.mode("shuffleMode", SET_SHUFFLE, "ShuffleMode") {
                Some(SHUFFLE_OFF) => Some(false),
                Some(2 | SHUFFLE_TRACKS) => Some(true),
                _ => None,
            },
            repeat: self
                .mode("repeatMode", SET_REPEAT, "RepeatMode")
                .and_then(repeat),
            // Apps give a rate of 0 while they are paused.
            rate: self
                .number("playbackRate")
                .filter(|r| r.is_finite() && *r != 0.0),
        }
    }

    /// Whether `list` marks this app as the now playing app.
    fn now_playing(&self) -> bool {
        self.map.get("nowPlaying").and_then(Value::as_bool) == Some(true)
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
            shuffle: can(SET_SHUFFLE),
            repeat: can(SET_REPEAT),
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

fn repeat(mode: i64) -> Option<Repeat> {
    match mode {
        REPEAT_OFF => Some(Repeat::Off),
        REPEAT_TRACK => Some(Repeat::Track),
        REPEAT_LIST => Some(Repeat::List),
        _ => None,
    }
}

fn repeat_mode(mode: Repeat) -> i64 {
    match mode {
        Repeat::Off => REPEAT_OFF,
        Repeat::Track => REPEAT_TRACK,
        Repeat::List => REPEAT_LIST,
    }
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
        Info::new(serde_json::from_str(json).unwrap(), json).unwrap()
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
    fn a_list_skips_entries_without_a_process() {
        let infos = Info::parse(
            r#"[{"processIdentifier":9,"bundleIdentifier":"com.apple.WebKit.GPU",
                "parentApplicationBundleIdentifier":"com.apple.Safari"},
                {"bundleIdentifier":"com.example.nopid"},
                {"processIdentifier":7,"bundleIdentifier":"com.example.player",
                "parentApplicationBundleIdentifier":null}]"#,
        )
        .unwrap();
        let apps: Vec<_> = infos.iter().map(|info| (info.pid, info.app())).collect();
        assert_eq!(
            apps,
            [
                (9, "com.apple.Safari".into()),
                (7, "com.example.player".into())
            ]
        );
        assert!(Info::parse("[]").unwrap().is_empty());
    }

    #[test]
    fn current_is_the_now_playing_entry_with_its_list_id() {
        let list = || {
            Info::parse(
                r#"[{"processIdentifier":9,"bundleIdentifier":"com.example.player",
                    "parentApplicationBundleIdentifier":null,"nowPlaying":true},
                    {"processIdentifier":4,"bundleIdentifier":"com.apple.Music",
                    "parentApplicationBundleIdentifier":null,"nowPlaying":false},
                    {"processIdentifier":7,"bundleIdentifier":"com.example.player",
                    "parentApplicationBundleIdentifier":null,"nowPlaying":false}]"#,
            )
            .unwrap()
        };
        let ids: Vec<(String, i64)> = identify(list())
            .into_iter()
            .map(|(id, info)| (id, info.pid))
            .collect();
        assert_eq!(
            ids,
            [
                ("com.apple.Music".into(), 4),
                ("com.example.player".into(), 7),
                ("com.example.player#2".into(), 9),
            ]
        );
        let (id, info) = find_now_playing(list()).unwrap();
        assert_eq!((id.as_str(), info.pid), ("com.example.player#2", 9));
        let idle = Info::parse(
            r#"[{"processIdentifier":7,"bundleIdentifier":"com.example.player",
                "nowPlaying":false}]"#,
        )
        .unwrap();
        assert!(find_now_playing(idle).is_none());
    }

    #[test]
    fn null_means_no_player() {
        assert!(Info::parse("null\n").unwrap().is_empty());
        assert!(Info::parse("{}").is_err());
        assert_eq!(Info::parse(r#"{"processIdentifier":7}"#).unwrap()[0].pid, 7);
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
        for mode in [Repeat::Off, Repeat::Track, Repeat::List] {
            assert_eq!(repeat(repeat_mode(mode)), Some(mode));
        }
    }

    #[test]
    fn only_enabled_mode_commands_are_capabilities() {
        let caps = parse(
            r#"{"processIdentifier":7,"supportedCommands":[
                {"id":25,"enabled":false,"options":{"kMRMediaRemoteCommandInfoRepeatMode":1}},
                {"id":26,"enabled":true,"options":{"kMRMediaRemoteCommandInfoShuffleMode":1}}]}"#,
        )
        .status(0)
        .capabilities;
        assert!(caps.shuffle);
        assert!(!caps.repeat);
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
            on_line(&mut sink, &line, || now, &mut |info: &Info| info.app()).unwrap();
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
        on_line(&mut sink, line, || 0, &mut id).unwrap();
        on_line(&mut sink, line, || 0, &mut id).unwrap();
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
    fn stream_reads_the_time_after_the_id_of_a_new_process() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(tx);
        let clock = std::cell::Cell::new(1_000 * SECOND);
        let line = r#"{"type":"data","diff":false,"payload":{"processIdentifier":8,
            "playbackRate":1,"timestampEpochMicros":1000000000,
            "elapsedTimeMicros":5000000,"playing":true}}"#;
        let mut id = |info: &Info| {
            clock.set(clock.get() + 3 * SECOND);
            info.app()
        };
        on_line(&mut sink, line, || clock.get(), &mut id).unwrap();
        let position = rx.try_iter().find_map(|message| match message {
            crate::watch::Message::Event(Ok(crate::Event::Changed { status, .. })) => {
                status.position
            }
            _ => None,
        });
        assert_eq!(position, Some(Duration::from_secs(8)));
    }

    #[test]
    fn stream_with_no_app_gives_no_current_player() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(tx);
        on_line(
            &mut sink,
            r#"{"type":"data","diff":false,"payload":{}}"#,
            || 0,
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
