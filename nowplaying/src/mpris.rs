//! The MPRIS backend, over the D-Bus session bus.
//!
//! See <https://specifications.freedesktop.org/mpris/latest/>.

use std::collections::HashMap;
use std::time::Duration;

use zbus::{Connection, ObjectPath, OwnedVariant, Variant};

use crate::{Capabilities, Command, Error, Metadata, PlaybackStatus, Result, Status};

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

    pub fn current(&self, players: &[Player]) -> Result<Option<usize>> {
        Ok(current(players))
    }
}

fn players(conn: &Connection) -> Result<Vec<Player>> {
    let reply = zbus::block_on(conn.call_method(
        Some("org.freedesktop.DBus"),
        "/org/freedesktop/DBus",
        Some("org.freedesktop.DBus"),
        "ListNames",
        &(),
    ))?;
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
    pub fn app(&self) -> &str {
        &self.app
    }

    pub fn is_current(&self) -> Result<bool> {
        let players = players(&self.conn)?;
        Ok(current(&players).is_some_and(|i| players[i].bus_name == self.bus_name))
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
        let capabilities = Capabilities {
            play: control && flag(&props, "CanPlay"),
            pause: control && flag(&props, "CanPause"),
            toggle: control && flag(&props, "CanPause"),
            stop: control,
            next: control && flag(&props, "CanGoNext"),
            previous: control && flag(&props, "CanGoPrevious"),
            seek: control && flag(&props, "CanSeek"),
        };
        let playback = props
            .get("PlaybackStatus")
            .and_then(|v| String::try_from(&**v).ok())
            .map_or(PlaybackStatus::Unknown, |s| parse_status(&s));
        let (metadata, _) = props
            .remove("Metadata")
            .map(parse_metadata)
            .unwrap_or_default();
        let position = props.get("Position").and_then(|v| micros(v));
        Ok(Status {
            playback,
            metadata,
            position,
            capabilities,
        })
    }

    pub fn command(&self, command: Command) -> Result<()> {
        let (method, capability) = match command {
            Command::Play => ("Play", "CanPlay"),
            Command::Pause => ("Pause", "CanPause"),
            Command::Toggle => ("PlayPause", "CanPause"),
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
        let (metadata, track) = props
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

/// Reads the `Metadata` map, and returns it with the track id.
///
/// Players do not all follow the types of the specification, so this also
/// takes a single string where a list of strings belongs, and any integer or
/// a double where a 64-bit integer belongs.
fn parse_metadata(value: OwnedVariant) -> (Metadata, Option<String>) {
    let Ok(map) = HashMap::<String, OwnedVariant>::try_from(value) else {
        return Default::default();
    };
    let text = |key: &str| {
        map.get(key)
            .and_then(|v| String::try_from(unwrap(v)).ok())
            .filter(|s| !s.trim().is_empty())
    };
    let list = |key: &str| {
        let v = map.get(key)?;
        let items = match unwrap(v) {
            Variant::Array(array) => array
                .inner()
                .iter()
                .filter_map(|item| String::try_from(unwrap(item)).ok())
                .filter(|s| !s.trim().is_empty())
                .collect(),
            other => String::try_from(other).ok().into_iter().collect::<Vec<_>>(),
        };
        (!items.is_empty()).then(|| items.join(", "))
    };
    let track = map.get("mpris:trackid").and_then(|v| match unwrap(v) {
        Variant::ObjectPath(path) => Some(path.as_str().to_owned()),
        Variant::Str(_) => String::try_from(unwrap(v)).ok(),
        _ => None,
    });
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
    };
    let track = track.filter(|t| t != NO_TRACK && ObjectPath::try_from(t.as_str()).is_ok());
    (metadata, track)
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
            .0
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
}
