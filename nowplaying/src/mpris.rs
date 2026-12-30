//! The MPRIS backend, over the D-Bus session bus.
//!
//! See <https://specifications.freedesktop.org/mpris/latest/>.
//!
//! A watch reads the signals of the players on a thread with its own
//! connection, and reads the status of a player again after each signal.

use std::collections::HashMap;
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use zbus::export::futures_core::Stream;
use zbus::message::Type;
use zbus::{Connection, Message, MessageStream, ObjectPath, OwnedVariant, Variant};

use crate::watch::{Closed, Sink};
use crate::{
    Artwork, Capabilities, Command, Error, MAX_ARTWORK, Metadata, PlaybackStatus, Repeat, Result,
    Status,
};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
/// The track id that a player reports when it has no track.
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";

/// The longest wait for a player to answer. Without a limit, one frozen
/// player blocks every lookup of the current player.
const TIMEOUT: Duration = Duration::from_secs(3);

impl From<zbus::Error> for Error {
    fn from(err: zbus::Error) -> Self {
        Error::Platform(Box::new(err))
    }
}

pub(crate) struct Client {
    conn: Connection,
}

impl Client {
    pub fn new() -> Result<Self> {
        let builder = zbus::connection::Builder::session().method_timeout(TIMEOUT);
        Ok(Self {
            conn: zbus::block_on(builder.build())?,
        })
    }

    pub fn players(&self) -> Result<Vec<Player>> {
        players(&self.conn)
    }

    pub fn current(&self) -> Result<Option<Player>> {
        let mut players = players(&self.conn)?;
        Ok(current(&players).map(|i| players.swap_remove(i)))
    }

    /// The sessions are the bus names of the players.
    pub fn watch(&self, sink: Sink<String>) -> Result<Watch> {
        // The signals come on a connection of their own. When the watch
        // falls behind, a full signal queue then stops only that connection,
        // and the reads on the other connection go on.
        let signals = zbus::block_on(zbus::connection::Builder::session().build())?;
        // Made before the match rules, so that it misses no signal.
        let stream = MessageStream::from(&signals);
        for rule in [
            "type='signal',sender='org.freedesktop.DBus',interface='org.freedesktop.DBus',\
             member='NameOwnerChanged',arg0namespace='org.mpris.MediaPlayer2'",
            "type='signal',interface='org.freedesktop.DBus.Properties',\
             member='PropertiesChanged',path='/org/mpris/MediaPlayer2',\
             arg0='org.mpris.MediaPlayer2.Player'",
            "type='signal',interface='org.mpris.MediaPlayer2.Player',member='Seeked',\
             path='/org/mpris/MediaPlayer2'",
        ] {
            bus(&signals, "AddMatch", &(rule,))?;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let listener = Listener {
            conn: self.conn.clone(),
            sink,
            owners: Vec::new(),
        };
        let thread = {
            let stop = stop.clone();
            std::thread::spawn(move || listener.run(stream, &stop))
        };
        Ok(Watch {
            signals,
            stop,
            thread: Some(thread),
        })
    }
}

/// The thread that reads the signals, which stops on drop.
pub(crate) struct Watch {
    signals: Connection,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        // The signal stream ends when its connection closes.
        let _ = zbus::block_on(self.signals.clone().close());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Listener {
    /// The connection for the reads.
    conn: Connection,
    sink: Sink<String>,
    /// The bus names of the players and the unique names that own them.
    /// Signals come from the unique name.
    owners: Vec<(String, String)>,
}

impl Listener {
    fn run(mut self, mut stream: MessageStream, stop: &AtomicBool) {
        let end = match self.start() {
            Ok(()) => loop {
                let message = zbus::block_on(std::future::poll_fn(|cx| {
                    Pin::new(&mut stream).poll_next(cx)
                }));
                if stop.load(Ordering::Acquire) {
                    return;
                }
                let result = match message {
                    Some(Ok(message)) => self.handle(&message),
                    Some(Err(err)) => break err.into(),
                    None => break Error::Platform("the D-Bus connection closed".into()),
                };
                if result.is_err() {
                    return;
                }
            },
            Err(err) => err,
        };
        self.sink.fatal(end);
    }

    /// Reads the players that are there at the start.
    fn start(&mut self) -> Result<()> {
        for player in players(&self.conn)? {
            // A player that went away since the list is gone.
            if let Ok(owner) = owner(&self.conn, &player.bus_name) {
                self.add(player.bus_name, owner);
            }
        }
        let names: Vec<String> = self.owners.iter().map(|(name, _)| name.clone()).collect();
        // A send fails only after the `Watch` is dropped. Then stop at once,
        // because each read of a player that does not answer takes 3 s and
        // the drop waits for this thread. The drop also ends the signal
        // stream, which ends the thread.
        for name in &names {
            if self.refresh(name).is_err() {
                return Ok(());
            }
        }
        let _ = self.current();
        Ok(())
    }

    fn handle(&mut self, message: &Message) -> Result<(), Closed> {
        let header = message.header();
        if message.message_type() != Type::Signal {
            return Ok(());
        }
        match header.member().map(|m| m.as_str()) {
            Some("NameOwnerChanged") => {
                let Ok((name, old, new)) = message.body().deserialize::<(String, String, String)>()
                else {
                    return Ok(());
                };
                if !name.starts_with(PREFIX) {
                    return Ok(());
                }
                if !old.is_empty() || self.owners.iter().any(|(n, o)| *n == name && *o != new) {
                    self.owners.retain(|(n, _)| *n != name);
                    self.sink.remove(&name)?;
                }
                if !new.is_empty() && !self.owners.iter().any(|(n, _)| *n == name) {
                    self.add(name.clone(), new);
                    self.refresh(&name)?;
                }
            }
            Some("PropertiesChanged" | "Seeked") => {
                let Some(sender) = header.sender() else {
                    return Ok(());
                };
                let names: Vec<String> = self
                    .owners
                    .iter()
                    .filter(|(_, owner)| owner == sender.as_str())
                    .map(|(name, _)| name.clone())
                    .collect();
                for name in &names {
                    self.refresh(name)?;
                }
            }
            _ => return Ok(()),
        }
        self.current()
    }

    fn add(&mut self, name: String, owner: String) {
        self.sink.add(name.clone(), &name[PREFIX.len()..]);
        self.owners.push((name, owner));
    }

    fn refresh(&mut self, name: &str) -> Result<(), Closed> {
        let player = Player {
            app: name[PREFIX.len()..].to_owned(),
            bus_name: name.to_owned(),
            conn: self.conn.clone(),
        };
        self.sink.update(&name.to_owned(), player.status())
    }

    /// Selects the current player as `Client::current` does, from the last
    /// statuses that were sent.
    fn current(&mut self) -> Result<(), Closed> {
        let mut names: Vec<&String> = self.sink.keys().collect();
        names.sort();
        let statuses: Vec<PlaybackStatus> = names
            .iter()
            .map(|name| {
                self.sink
                    .last(name)
                    .map_or_else(Default::default, |s| s.playback)
            })
            .collect();
        let current = choose(&statuses).map(|i| names[i].clone());
        self.sink.current(current.as_ref())
    }
}

fn owner(conn: &Connection, name: &str) -> Result<String> {
    Ok(bus(conn, "GetNameOwner", &(name,))?.body().deserialize()?)
}

/// Calls a method of the bus itself.
fn bus<B>(conn: &Connection, method: &str, body: &B) -> Result<Message>
where
    B: zbus::export::serde::Serialize + zbus::DynamicType,
{
    Ok(zbus::block_on(conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        method,
        body,
    ))?)
}

fn players(conn: &Connection) -> Result<Vec<Player>> {
    let reply = bus(conn, "ListNames", &())?;
    let mut names: Vec<String> = reply.body().deserialize()?;
    names.retain(|name| name.starts_with(PREFIX));
    names.sort();
    Ok(names
        .into_iter()
        .map(|bus_name| Player {
            app: bus_name[PREFIX.len()..].to_owned(),
            bus_name,
            conn: conn.clone(),
        })
        .collect())
}

/// MPRIS has no current player, so pick the first one that plays, else the
/// first one that is paused, else the first one.
fn current(players: &[Player]) -> Option<usize> {
    // A player that does not answer must not hide the others.
    let statuses: Vec<PlaybackStatus> = players
        .iter()
        .map(|p| p.playback().unwrap_or_default())
        .collect();
    choose(&statuses)
}

fn choose(statuses: &[PlaybackStatus]) -> Option<usize> {
    let find = |wanted| statuses.iter().position(|&s| s == wanted);
    find(PlaybackStatus::Playing)
        .or_else(|| find(PlaybackStatus::Paused))
        .or(if statuses.is_empty() { None } else { Some(0) })
}

pub(crate) struct Player {
    /// The bus name without the `org.mpris.MediaPlayer2.` prefix, for
    /// example `vlc` or `firefox.instance_1_23`. Bus names are unique.
    app: String,
    bus_name: String,
    conn: Connection,
}

impl Player {
    /// Bus names are unique, so the id is the app.
    pub fn id(&self) -> &str {
        &self.app
    }

    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn same(&self, other: &Self) -> bool {
        self.bus_name == other.bus_name
    }

    pub fn status(&self) -> Result<Status> {
        let mut props = self.properties()?;
        let flag = |props: &HashMap<String, OwnedVariant>, name: &str| {
            props
                .get(name)
                .and_then(|v| bool::try_from(&**v).ok())
                .unwrap_or(false)
        };
        let control = flag(&props, "CanControl");
        let playback = props
            .get("PlaybackStatus")
            .and_then(|v| String::try_from(&**v).ok())
            .map_or(PlaybackStatus::Unknown, |s| parse_status(&s));
        let capabilities = Capabilities {
            play: control && flag(&props, "CanPlay"),
            pause: control && flag(&props, "CanPause"),
            toggle: control && flag(&props, toggle(playback).1),
            stop: control,
            next: control && flag(&props, "CanGoNext"),
            previous: control && flag(&props, "CanGoPrevious"),
            seek: control && flag(&props, "CanSeek"),
            shuffle: settable(&props, "Shuffle"),
            repeat: settable(&props, "LoopStatus"),
        };
        let metadata = props
            .remove("Metadata")
            .map(parse_metadata)
            .unwrap_or_default()
            .metadata;
        let position = props.get("Position").and_then(|v| micros(v));
        // Shuffle, LoopStatus and Rate are optional in the specification.
        let shuffle = props.get("Shuffle").and_then(|v| bool::try_from(&**v).ok());
        let repeat = props
            .get("LoopStatus")
            .and_then(|v| String::try_from(&**v).ok())
            .and_then(|s| parse_loop(&s));
        let rate = props
            .get("Rate")
            .and_then(|v| f64::try_from(&**v).ok())
            .filter(|r| r.is_finite() && *r != 0.0);
        Ok(Status {
            playback,
            metadata,
            position,
            capabilities,
            shuffle,
            repeat,
            rate,
        })
    }

    pub fn command(&self, command: Command) -> Result<()> {
        let (method, capability) = match command {
            Command::Play => ("Play", "CanPlay"),
            Command::Pause => ("Pause", "CanPause"),
            Command::Toggle => toggle(self.playback()?),
            Command::Stop => ("Stop", "CanControl"),
            Command::Next => ("Next", "CanGoNext"),
            Command::Previous => ("Previous", "CanGoPrevious"),
        };
        // Players ignore a command that they do not support, so check first
        // to report it.
        if !self.flag(capability)? || !self.flag("CanControl")? {
            return Err(Error::Rejected(command.name()));
        }
        self.call(method, &())
    }

    pub fn set_position(&self, position: Duration) -> Result<()> {
        let mut props = self.properties()?;
        let can_seek = ["CanControl", "CanSeek"]
            .iter()
            .all(|name| props.get(*name).and_then(|v| bool::try_from(&**v).ok()) == Some(true));
        if !can_seek {
            return Err(Error::Rejected("seek"));
        }
        let target = i64::try_from(position.as_micros()).unwrap_or(i64::MAX);
        let Parsed {
            metadata, track, ..
        } = props
            .remove("Metadata")
            .map(parse_metadata)
            .unwrap_or_default();
        // Past the end, SetPosition does nothing and Seek skips to the next
        // track, so refuse it on both paths.
        if metadata.duration.is_some_and(|length| position > length) {
            return Err(Error::Rejected("seek"));
        }
        match track {
            Some(track) => {
                let track = ObjectPath::try_from(track.as_str())?;
                self.call("SetPosition", &(track, target))
            }
            // Without a track id, SetPosition cannot be used, so move by the
            // difference from the current position, which must be known.
            None => {
                let now = props
                    .get("Position")
                    .and_then(|v| number(v))
                    .ok_or(Error::Rejected("seek"))?;
                self.call("Seek", &(target.saturating_sub(now),))
            }
        }
    }

    pub fn set_shuffle(&self, on: bool) -> Result<()> {
        self.set("Shuffle", Variant::from(on), "shuffle")
    }

    pub fn set_repeat(&self, mode: Repeat) -> Result<()> {
        self.set("LoopStatus", Variant::from(loop_status(mode)), "repeat")
    }

    /// Sets a property of the player. `command` is the name that
    /// `Error::Rejected` reports.
    fn set(&self, property: &str, value: Variant<'_>, command: &'static str) -> Result<()> {
        if !settable(&self.properties()?, property) {
            return Err(Error::Rejected(command));
        }
        zbus::block_on(self.conn.call_method(
            Some(self.bus_name.as_str()),
            PATH,
            Some(PROPERTIES),
            "Set",
            &(PLAYER, property, value),
        ))?;
        Ok(())
    }

    pub fn artwork(&self) -> Result<Option<Artwork>> {
        match parse_metadata(self.property("Metadata")?).art {
            Some(url) => load(&url),
            None => Ok(None),
        }
    }

    fn playback(&self) -> Result<PlaybackStatus> {
        let value = self.property("PlaybackStatus")?;
        Ok(parse_status(&String::try_from(&*value)?))
    }

    fn flag(&self, name: &str) -> Result<bool> {
        Ok(bool::try_from(&*self.property(name)?)?)
    }

    fn property(&self, name: &str) -> Result<OwnedVariant> {
        let reply = zbus::block_on(self.conn.call_method(
            Some(self.bus_name.as_str()),
            PATH,
            Some(PROPERTIES),
            "Get",
            &(PLAYER, name),
        ))?;
        Ok(reply.body().deserialize()?)
    }

    fn properties(&self) -> Result<HashMap<String, OwnedVariant>> {
        let reply = zbus::block_on(self.conn.call_method(
            Some(self.bus_name.as_str()),
            PATH,
            Some(PROPERTIES),
            "GetAll",
            &(PLAYER,),
        ))?;
        Ok(reply.body().deserialize()?)
    }

    fn call<B>(&self, method: &str, body: &B) -> Result<()>
    where
        B: zbus::export::serde::Serialize + zbus::DynamicType,
    {
        zbus::block_on(self.conn.call_method(
            Some(self.bus_name.as_str()),
            PATH,
            Some(PLAYER),
            method,
            body,
        ))?;
        Ok(())
    }
}

fn parse_status(status: &str) -> PlaybackStatus {
    match status {
        "Playing" => PlaybackStatus::Playing,
        "Paused" => PlaybackStatus::Paused,
        "Stopped" => PlaybackStatus::Stopped,
        _ => PlaybackStatus::Unknown,
    }
}

/// The method and capability that toggle playback. PlayPause fails when
/// CanPause is false, even for a player that can start to play, so send
/// Pause or Play instead.
fn toggle(playback: PlaybackStatus) -> (&'static str, &'static str) {
    match playback {
        PlaybackStatus::Playing => ("Pause", "CanPause"),
        _ => ("Play", "CanPlay"),
    }
}

/// Shuffle and LoopStatus are optional in the specification, so a player
/// that does not give one cannot set it.
fn settable(props: &HashMap<String, OwnedVariant>, property: &str) -> bool {
    props.contains_key(property)
        && props
            .get("CanControl")
            .and_then(|v| bool::try_from(&**v).ok())
            == Some(true)
}

fn loop_status(mode: Repeat) -> &'static str {
    match mode {
        Repeat::Off => "None",
        Repeat::Track => "Track",
        Repeat::List => "Playlist",
    }
}

fn parse_loop(status: &str) -> Option<Repeat> {
    match status {
        "None" => Some(Repeat::Off),
        "Track" => Some(Repeat::Track),
        "Playlist" => Some(Repeat::List),
        _ => None,
    }
}

#[derive(Default)]
struct Parsed {
    metadata: Metadata,
    /// The track id, when it is a valid object path and not `NoTrack`.
    track: Option<String>,
    /// `mpris:artUrl`, with `data:` addresses that `metadata` leaves out.
    art: Option<String>,
}

/// Reads the `Metadata` map.
///
/// Players do not all follow the types of the specification, so this also
/// takes a single string where a list of strings belongs, and any integer or
/// a double where a 64-bit integer belongs.
fn parse_metadata(value: OwnedVariant) -> Parsed {
    let Ok(map) = HashMap::<String, OwnedVariant>::try_from(value) else {
        return Default::default();
    };
    let text = |key: &str| {
        map.get(key)
            .and_then(|v| String::try_from(unwrap(v)).ok())
            .filter(|s| !s.trim().is_empty())
    };
    let items = |key: &str| -> Vec<String> {
        let Some(v) = map.get(key) else {
            return Vec::new();
        };
        let items: Vec<String> = match unwrap(v) {
            Variant::Array(array) => array
                .inner()
                .iter()
                .filter_map(|item| String::try_from(unwrap(item)).ok())
                .collect(),
            other => String::try_from(other).ok().into_iter().collect(),
        };
        items.into_iter().filter(|s| !s.trim().is_empty()).collect()
    };
    let list = |key: &str| {
        let items = items(key);
        (!items.is_empty()).then(|| items.join(", "))
    };
    let track = map.get("mpris:trackid").and_then(|v| match unwrap(v) {
        Variant::ObjectPath(path) => Some(path.as_str().to_owned()),
        Variant::Str(_) => String::try_from(unwrap(v)).ok(),
        _ => None,
    });
    let art = text("mpris:artUrl").map(|s| s.trim().to_owned());
    let metadata = Metadata {
        title: text("xesam:title"),
        artist: list("xesam:artist"),
        album: text("xesam:album"),
        album_artist: list("xesam:albumArtist"),
        track_number: map
            .get("xesam:trackNumber")
            .and_then(|v| number(v))
            .and_then(|n| u32::try_from(n).ok())
            .filter(|&n| n > 0),
        // Chromium reports a live stream with the largest i64 as its length.
        duration: map
            .get("mpris:length")
            .and_then(|v| number(v))
            .filter(|&n| n > 0 && n < i64::MAX)
            .map(|n| Duration::from_micros(n as u64)),
        art_url: art
            .clone()
            .filter(|url| strip_prefix(url, "data:").is_none()),
        genres: items("xesam:genre"),
        composers: items("xesam:composer"),
        // MPRIS has no standard key for the track count or the media type.
        track_count: None,
        media_type: None,
    };
    let track = track.filter(|t| t != NO_TRACK && ObjectPath::try_from(t.as_str()).is_ok());
    Parsed {
        metadata,
        track,
        art,
    }
}

/// Strips `prefix` from `s`, ignoring ASCII case.
fn strip_prefix<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let head = s.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &s[prefix.len()..])
}

/// Reads local artwork: a `file:` address, a plain path, or a `data:`
/// address. Other addresses, such as web ones, are returned as they are.
fn load(url: &str) -> Result<Option<Artwork>> {
    if let Some(rest) = strip_prefix(url, "data:") {
        return data_url(rest).map(Some);
    }
    let path = match strip_prefix(url, "file:") {
        Some(rest) => match file_path(rest) {
            Some(Ok(path)) => path,
            Some(Err(())) => {
                return Err(Error::Artwork(
                    format!("invalid file address: {url}").into(),
                ));
            }
            None => return Ok(Some(Artwork::Url(url.to_owned()))),
        },
        // A plain path is not an address, so it has no percent escapes.
        None if url.starts_with('/') => url.as_bytes().to_vec(),
        None => return Ok(Some(Artwork::Url(url.to_owned()))),
    };
    read_file(&path)
}

/// Gives the path of the part of a `file:` address after the scheme, as
/// GLib does: `/path`, `///path` and `//localhost/path` are local, and the
/// query and fragment are not part of the path. Returns `None` for another
/// host, and an error for an escape that is not valid in a path.
fn file_path(rest: &str) -> Option<Result<Vec<u8>, ()>> {
    let path = match rest.strip_prefix("//") {
        Some(after) => {
            let slash = after.find('/')?;
            let host = &after[..slash];
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
                return None;
            }
            &after[slash..]
        }
        None if rest.starts_with('/') => rest,
        None => return None,
    };
    let path = &path[..path.find(['?', '#']).unwrap_or(path.len())];
    Some(decode_path(path).ok_or(()))
}

/// Percent-decodes a path. Like GLib, it refuses an incomplete escape, and
/// an escape that gives `/` or NUL.
fn decode_path(path: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(path.len());
    let mut bytes = path.bytes();
    while let Some(b) = bytes.next() {
        if b != b'%' {
            out.push(b);
            continue;
        }
        let hex = |b: Option<u8>| (b? as char).to_digit(16);
        let byte = (hex(bytes.next())? * 16 + hex(bytes.next())?) as u8;
        if byte == b'/' || byte == 0 {
            return None;
        }
        out.push(byte);
    }
    Some(out)
}

fn read_file(path: &[u8]) -> Result<Option<Artwork>> {
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::OpenOptionsExt;

    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(path));
    let failed = |err: std::io::Error| Error::Artwork(format!("{}: {err}", path.display()).into());
    // Opening a FIFO waits for a writer, unless the open does not block. On
    // a regular file, the flag has no effect.
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .map_err(failed)?;
    if !file.metadata().map_err(failed)?.is_file() {
        return Err(Error::Artwork(
            format!("{}: not a regular file", path.display()).into(),
        ));
    }
    let mut data = Vec::new();
    file.take(MAX_ARTWORK + 1)
        .read_to_end(&mut data)
        .map_err(failed)?;
    if data.len() as u64 > MAX_ARTWORK {
        return Err(Error::Artwork(
            format!("{}: the file is too large", path.display()).into(),
        ));
    }
    Ok((!data.is_empty()).then(|| Artwork::bytes(data, None)))
}

/// Decodes the part of a `data:` address after the scheme:
/// `[type][;base64],payload`.
fn data_url(rest: &str) -> Result<Artwork> {
    use base64::Engine;
    use base64::engine::{DecodePaddingMode, GeneralPurpose, GeneralPurposeConfig};

    let invalid = || Error::Artwork("invalid data: address".into());
    let (header, payload) = rest.split_once(',').ok_or_else(invalid)?;
    let mut params = header.split(';').map(str::trim);
    let declared = params.next().filter(|m| m.contains('/'));
    let payload = percent_decode(payload);
    let data = if params.any(|p| p.eq_ignore_ascii_case("base64")) {
        let engine = GeneralPurpose::new(
            &base64::alphabet::STANDARD,
            GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
        );
        let text: Vec<u8> = payload
            .into_iter()
            .filter(|b| !b.is_ascii_whitespace())
            .collect();
        engine.decode(text).map_err(|_| invalid())?
    } else {
        payload
    };
    Ok(Artwork::bytes(data, declared))
}

fn percent_decode(s: &str) -> Vec<u8> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = |b: u8| (b as char).to_digit(16);
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex(bytes[i + 1]), hex(bytes[i + 2]))
        {
            out.push((hi * 16 + lo) as u8);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    out
}

fn unwrap<'a>(value: &'a Variant<'a>) -> &'a Variant<'a> {
    match value {
        Variant::Variant(inner) => unwrap(inner),
        other => other,
    }
}

fn number(value: &Variant<'_>) -> Option<i64> {
    match unwrap(value) {
        Variant::I64(n) => Some(*n),
        Variant::U64(n) => i64::try_from(*n).ok(),
        Variant::I32(n) => Some(i64::from(*n)),
        Variant::U32(n) => Some(i64::from(*n)),
        Variant::I16(n) => Some(i64::from(*n)),
        Variant::U16(n) => Some(i64::from(*n)),
        Variant::U8(n) => Some(i64::from(*n)),
        Variant::F64(n) if n.is_finite() => Some(*n as i64),
        _ => None,
    }
}

fn micros(value: &Variant<'_>) -> Option<Duration> {
    number(value).map(|n| Duration::from_micros(n.max(0) as u64))
}

#[cfg(test)]
mod tests {
    use super::*;
    use PlaybackStatus::*;

    #[test]
    fn choose_prefers_playing_then_paused_then_first() {
        assert_eq!(choose(&[Stopped, Paused, Playing, Playing]), Some(2));
        assert_eq!(choose(&[Stopped, Unknown, Paused]), Some(2));
        assert_eq!(choose(&[Stopped, Unknown]), Some(0));
        assert_eq!(choose(&[]), None);
    }

    fn length(value: Variant<'static>) -> Option<Duration> {
        let map = HashMap::from([("mpris:length".to_owned(), value)]);
        parse_metadata(OwnedVariant::try_from(Variant::from(map)).unwrap())
            .metadata
            .duration
    }

    #[test]
    fn live_stream_has_no_length() {
        assert_eq!(
            length(Variant::from(180_000_000i64)),
            Some(Duration::from_secs(180))
        );
        assert_eq!(length(Variant::from(i64::MAX)), None);
        assert_eq!(length(Variant::from(0i64)), None);
    }

    fn bytes(artwork: Option<Artwork>) -> (Option<String>, Vec<u8>) {
        match artwork {
            Some(Artwork::Bytes { mime, data }) => (mime, data),
            other => panic!("not bytes: {other:?}"),
        }
    }

    #[test]
    fn load_decodes_data_addresses() {
        let png = "data:image/png;base64,iVBORw0KGgo";
        assert_eq!(bytes(load(png).unwrap()).0.as_deref(), Some("image/png"));
        // Unpadded, wrapped and percent-encoded base64 also work.
        assert_eq!(bytes(load("DATA:;BASE64,aGk%3D\n").unwrap()).1, b"hi");
        assert_eq!(bytes(load("data:,a%20b").unwrap()).1, b"a b");
        assert!(load("data:image/png;base64,!!").is_err());
        assert!(load("data:no-comma").is_err());
    }

    #[test]
    fn load_reads_local_files_only() {
        let dir = std::env::temp_dir().join(format!("nowplaying test {}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("cover.jpg");
        std::fs::write(&file, [0xFF, 0xD8, 0xFF, 0xE0]).unwrap();
        let path = file.to_str().unwrap();
        let encoded = path.replace(' ', "%20");
        for url in [
            format!("file://{encoded}"),
            format!("FILE://localhost{encoded}"),
            path.to_owned(),
        ] {
            let (mime, data) = bytes(load(&url).unwrap());
            assert_eq!(mime.as_deref(), Some("image/jpeg"), "{url}");
            assert_eq!(data.len(), 4);
        }
        std::fs::write(&file, []).unwrap();
        assert_eq!(load(path).unwrap(), None);
        // A plain path keeps its percent signs.
        let literal = dir.join("100%41.png");
        std::fs::write(&literal, [0x89, b'P', b'N', b'G']).unwrap();
        assert_eq!(bytes(load(literal.to_str().unwrap()).unwrap()).1.len(), 4);
        // A FIFO must not block, and a directory is not an image.
        let fifo = dir.join("fifo");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&fifo)
                .status()
                .unwrap()
                .success()
        );
        assert!(load(fifo.to_str().unwrap()).is_err());
        assert!(load(dir.to_str().unwrap()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(matches!(load(path), Err(Error::Artwork(_))));

        for url in ["file://server/cover.jpg", "https://example.com/a.jpg"] {
            assert_eq!(load(url).unwrap(), Some(Artwork::Url(url.to_owned())));
        }
    }

    #[test]
    fn file_addresses_follow_glib() {
        let path = |rest: &str| file_path(rest).map(|r| r.map(|p| String::from_utf8(p).unwrap()));
        assert_eq!(path("/tmp/a.jpg"), Some(Ok("/tmp/a.jpg".into())));
        assert_eq!(
            path("///tmp/a%20b.jpg?v=2"),
            Some(Ok("/tmp/a b.jpg".into()))
        );
        assert_eq!(
            path("//LocalHost/tmp/a.jpg#f"),
            Some(Ok("/tmp/a.jpg".into()))
        );
        assert_eq!(path("//server/a.jpg"), None);
        assert_eq!(path("a.jpg"), None);
        for bad in ["/a%2Fb", "/a%00", "/a%4", "/a%zz"] {
            assert_eq!(path(bad), Some(Err(())), "{bad}");
        }
    }

    #[test]
    fn genres_take_a_list_or_a_single_string() {
        let genres = |value: Variant<'static>| {
            let map = HashMap::from([("xesam:genre".to_owned(), value)]);
            parse_metadata(OwnedVariant::try_from(Variant::from(map)).unwrap())
                .metadata
                .genres
        };
        assert_eq!(
            genres(Variant::from(vec!["Rock", " ", "Jazz"])),
            ["Rock", "Jazz"]
        );
        assert_eq!(genres(Variant::from("Pop")), ["Pop"]);
        assert!(genres(Variant::from("")).is_empty());
        assert!(genres(Variant::from(1i32)).is_empty());
    }

    #[test]
    fn composers_take_a_list_or_a_single_string() {
        let composers = |value: Variant<'static>| {
            let map = HashMap::from([("xesam:composer".to_owned(), value)]);
            parse_metadata(OwnedVariant::try_from(Variant::from(map)).unwrap())
                .metadata
                .composers
        };
        assert_eq!(
            composers(Variant::from(vec!["Bach", "", "Handel"])),
            ["Bach", "Handel"]
        );
        assert_eq!(composers(Variant::from("Bach")), ["Bach"]);
        assert!(composers(Variant::from(" ")).is_empty());
    }

    #[test]
    fn loop_status_maps_to_repeat() {
        assert_eq!(parse_loop("None"), Some(Repeat::Off));
        assert_eq!(parse_loop("Track"), Some(Repeat::Track));
        assert_eq!(parse_loop("Playlist"), Some(Repeat::List));
        assert_eq!(parse_loop("playlist"), None);
        for mode in [Repeat::Off, Repeat::Track, Repeat::List] {
            assert_eq!(parse_loop(loop_status(mode)), Some(mode));
        }
    }

    #[test]
    fn only_a_controllable_player_with_the_property_can_set_it() {
        let props = |control: bool| {
            HashMap::from([
                ("CanControl".to_owned(), Variant::from(control)),
                ("Shuffle".to_owned(), Variant::from(false)),
            ])
            .into_iter()
            .map(|(k, v)| (k, OwnedVariant::try_from(v).unwrap()))
            .collect::<HashMap<_, _>>()
        };
        assert!(settable(&props(true), "Shuffle"));
        assert!(!settable(&props(true), "LoopStatus"));
        assert!(!settable(&props(false), "Shuffle"));
    }

    #[test]
    fn art_url_leaves_out_data_addresses() {
        let art = |url: &str| {
            let map = HashMap::from([("mpris:artUrl".to_owned(), Variant::from(url.to_owned()))]);
            let parsed = parse_metadata(OwnedVariant::try_from(Variant::from(map)).unwrap());
            (parsed.metadata.art_url, parsed.art)
        };
        let web = "https://i.scdn.co/image/1".to_owned();
        assert_eq!(art(&web), (Some(web.clone()), Some(web)));
        let data = "data:image/png;base64,AAAA".to_owned();
        assert_eq!(art(&data), (None, Some(data)));
    }
}
