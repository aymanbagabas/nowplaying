//! The Windows backend, over the Global System Media Transport Controls.
//!
//! A watch registers event handlers. They only send a note to a worker
//! thread, which reads the statuses, so no read runs inside a WinRT
//! callback.

use std::borrow::Borrow;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Foundation::{DateTime, TypedEventHandler};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as WinStatus,
};
use windows::Media::MediaPlaybackAutoRepeatMode as WinRepeat;
use windows::Media::MediaPlaybackType as WinMediaType;
use windows::Storage::Streams::DataReader;
use windows::core::{HSTRING, RuntimeType};

use crate::watch::{Closed, Sink};
use crate::{
    Artwork, Capabilities, Command, Error, MAX_ARTWORK, MediaType, Metadata, PlaybackStatus,
    Repeat, Result, Status,
};

/// WinRT time values count 100 ns ticks.
const TICKS_PER_SECOND: i64 = 10_000_000;

impl From<windows::core::Error> for Error {
    fn from(err: windows::core::Error) -> Self {
        Error::Platform(Box::new(err))
    }
}

/// WinRT methods that can return null report it as an error with a success code.
fn optional<T>(result: windows::core::Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.code().is_ok() => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub(crate) struct Client {
    manager: Manager,
}

impl Client {
    pub fn new() -> Result<Self> {
        Ok(Self {
            manager: Manager::RequestAsync()?.join()?,
        })
    }

    pub fn players(&self) -> Result<Vec<Player>> {
        sessions(&self.manager)
    }

    pub fn current(&self, players: &[Player]) -> Result<Option<usize>> {
        match optional(self.manager.GetCurrentSession())? {
            Some(current) => locate(&current, None, players),
            None => Ok(None),
        }
    }

    /// The sessions get keys from a counter, because WinRT gives no id.
    pub fn watch(&self, sink: Sink<u64>) -> Result<Watch> {
        let (tx, rx) = mpsc::channel();
        let mut watch = Watch {
            handlers: Some(ManagerHandlers {
                manager: self.manager.clone(),
                sessions: None,
                current: None,
            }),
            tx: tx.clone(),
            thread: None,
        };
        // A drop of `watch` removes the handlers that are registered when a
        // later step fails.
        let handlers = watch.handlers.as_mut().expect("handlers are set");
        handlers.sessions = Some(
            self.manager
                .SessionsChanged(&notify(&tx, Dirty::Sessions))?,
        );
        handlers.current = Some(
            self.manager
                .CurrentSessionChanged(&notify(&tx, Dirty::Current))?,
        );
        let worker = Worker {
            manager: self.manager.clone(),
            sink,
            tx,
            sessions: Vec::new(),
            next_key: 0,
        };
        watch.thread = Some(std::thread::spawn(move || worker.run(rx)));
        Ok(watch)
    }
}

/// What a WinRT event tells the worker thread to read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dirty {
    Sessions,
    Current,
    Session(u64),
    /// The `Watch` was dropped.
    Stop,
}

/// Makes an event handler that only sends `dirty` to the worker.
fn notify<S, A>(tx: &Sender<Dirty>, dirty: Dirty) -> TypedEventHandler<S, A>
where
    S: RuntimeType + 'static,
    A: RuntimeType + 'static,
{
    let tx = tx.clone();
    TypedEventHandler::new(move |_, _| {
        let _ = tx.send(dirty);
        Ok(())
    })
}

/// The event handlers and the worker thread, which stop on drop.
pub(crate) struct Watch {
    handlers: Option<ManagerHandlers>,
    tx: Sender<Dirty>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.handlers = None;
        let _ = self.tx.send(Dirty::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The handlers on the session manager, which are removed on drop.
struct ManagerHandlers {
    manager: Manager,
    sessions: Option<i64>,
    current: Option<i64>,
}

impl Drop for ManagerHandlers {
    fn drop(&mut self) {
        if let Some(token) = self.sessions {
            let _ = self.manager.RemoveSessionsChanged(token);
        }
        if let Some(token) = self.current {
            let _ = self.manager.RemoveCurrentSessionChanged(token);
        }
    }
}

/// A session that the worker tracks, with its handlers, which are removed
/// on drop.
struct Tracked {
    key: u64,
    player: Player,
    media: Option<i64>,
    playback: Option<i64>,
    timeline: Option<i64>,
}

impl Tracked {
    fn new(key: u64, player: Player) -> Self {
        Self {
            key,
            player,
            media: None,
            playback: None,
            timeline: None,
        }
    }

    fn listen(&mut self, tx: &Sender<Dirty>) -> Result<()> {
        let session = &self.player.session;
        let dirty = Dirty::Session(self.key);
        self.media = Some(session.MediaPropertiesChanged(&notify(tx, dirty))?);
        self.playback = Some(session.PlaybackInfoChanged(&notify(tx, dirty))?);
        self.timeline = Some(session.TimelinePropertiesChanged(&notify(tx, dirty))?);
        Ok(())
    }
}

impl Drop for Tracked {
    fn drop(&mut self) {
        let session = &self.player.session;
        if let Some(token) = self.media {
            let _ = session.RemoveMediaPropertiesChanged(token);
        }
        if let Some(token) = self.playback {
            let _ = session.RemovePlaybackInfoChanged(token);
        }
        if let Some(token) = self.timeline {
            let _ = session.RemoveTimelinePropertiesChanged(token);
        }
    }
}

/// The thread that reads the sessions after the events.
struct Worker {
    manager: Manager,
    sink: Sink<u64>,
    /// For the handlers of new sessions.
    tx: Sender<Dirty>,
    sessions: Vec<Tracked>,
    next_key: u64,
}

impl Worker {
    fn run(mut self, rx: Receiver<Dirty>) {
        let mut dirty = vec![Dirty::Sessions];
        loop {
            // Several events often come together, so read once for all of
            // them.
            dirty.extend(rx.try_iter());
            if dirty.contains(&Dirty::Stop) || self.read(&dirty).is_err() {
                return;
            }
            dirty.clear();
            match rx.recv() {
                Ok(first) => dirty.push(first),
                Err(_) => return,
            }
        }
    }

    fn read(&mut self, dirty: &[Dirty]) -> Result<(), Closed> {
        if dirty.contains(&Dirty::Sessions) {
            self.sync()?;
        } else {
            // One change fires several events, so read each session once.
            let mut keys: Vec<u64> = dirty
                .iter()
                .filter_map(|d| match d {
                    Dirty::Session(key) => Some(*key),
                    _ => None,
                })
                .collect();
            keys.sort_unstable();
            keys.dedup();
            for key in keys {
                if let Some(tracked) = self.sessions.iter().find(|t| t.key == key) {
                    self.sink.update(&key, tracked.player.status())?;
                }
            }
        }
        self.current()
    }

    /// Reads the list of sessions again, and every status.
    ///
    /// A session keeps its key while WinRT gives the same object for it.
    /// WinRT can give a new object for the same session, so then a session
    /// takes the key of an old session of its app with the same state, as in
    /// `locate`, and a session that closed matches no live one. Only when
    /// the states tie or match nothing do the keys go in order.
    fn sync(&mut self) -> Result<(), Closed> {
        let players = match sessions(&self.manager) {
            Ok(players) => players,
            Err(err) => return self.sink.error(err),
        };
        let mut old: Vec<Option<Tracked>> = std::mem::take(&mut self.sessions)
            .into_iter()
            .map(Some)
            .collect();
        let mut keys: Vec<Option<u64>> = players
            .iter()
            .map(|p| take(&mut old, |t| t.player.session == p.session))
            .collect();
        // Match every session on state before any falls back to the order,
        // so that a new session cannot take the key of a live one.
        for (key, player) in keys.iter_mut().zip(&players) {
            if key.is_none()
                && let Ok(wanted) = fingerprint(&player.session)
            {
                *key = take(&mut old, |t| {
                    t.player.app == player.app
                        && fingerprint(&t.player.session).is_ok_and(|f| f == wanted)
                });
            }
        }
        for (key, player) in keys.iter_mut().zip(&players) {
            if key.is_none() {
                *key = take(&mut old, |t| t.player.app == player.app);
            }
        }
        for tracked in old.into_iter().flatten() {
            self.sink.remove(&tracked.key)?;
        }
        for (key, player) in keys.into_iter().zip(players) {
            let key = key.unwrap_or_else(|| {
                self.next_key += 1;
                self.next_key
            });
            self.sink.add(key, &player.app);
            let mut tracked = Tracked::new(key, player);
            let listened = tracked.listen(&self.tx);
            self.sessions.push(tracked);
            if let Err(err) = listened {
                self.sink.error(err)?;
            }
        }
        for tracked in &self.sessions {
            self.sink.update(&tracked.key, tracked.player.status())?;
        }
        Ok(())
    }

    fn current(&mut self) -> Result<(), Closed> {
        let players: Vec<&Player> = self.sessions.iter().map(|t| &t.player).collect();
        let current =
            optional(self.manager.GetCurrentSession()).and_then(|current| match current {
                Some(current) => locate(&current, None, &players),
                None => Ok(None),
            });
        match current {
            Ok(index) => self.sink.current(index.map(|i| &self.sessions[i].key)),
            Err(err) => self.sink.error(err),
        }
    }
}

/// Takes the key of the first tracked session in `old` that `matches`.
fn take(old: &mut [Option<Tracked>], matches: impl Fn(&Tracked) -> bool) -> Option<u64> {
    // The drop removes the old handlers. `sync` reads every status after it
    // registers the new ones, so it misses no change in between.
    let slot = old.iter_mut().find(|t| t.as_ref().is_some_and(&matches))?;
    slot.take().map(|t| t.key)
}

fn sessions(manager: &Manager) -> Result<Vec<Player>> {
    let sessions = manager.GetSessions()?;
    let mut players: Vec<Player> = Vec::new();
    for i in 0..sessions.Size()? {
        let session = sessions.GetAt(i)?;
        let app = session.SourceAppUserModelId()?.to_string_lossy();
        let ordinal = players.iter().filter(|p| p.app == app).count();
        players.push(Player {
            app,
            ordinal,
            session,
            manager: manager.clone(),
        });
    }
    Ok(players)
}

/// Returns the index of `session` in `players`.
///
/// WinRT hands out a new object for each call, so the sessions cannot be
/// compared by identity. Match on the app first; when an app has several
/// sessions, match on the state that both objects read from the system.
/// When that state ties, or matches nothing, prefer the session at
/// `ordinal` among the app's sessions, and else the first one.
fn locate<P: Borrow<Player>>(
    session: &Session,
    ordinal: Option<usize>,
    players: &[P],
) -> Result<Option<usize>> {
    let players: Vec<&Player> = players.iter().map(Borrow::borrow).collect();
    let app = session.SourceAppUserModelId()?.to_string_lossy();
    let candidates: Vec<usize> = (0..players.len())
        .filter(|&i| players[i].app == app)
        .collect();
    if candidates.len() <= 1 {
        return Ok(candidates.first().copied());
    }
    let preferred = ordinal.and_then(|n| candidates.get(n).copied());
    let wanted = fingerprint(session)?;
    let mut matches = Vec::new();
    for &i in &candidates {
        if fingerprint(&players[i].session)? == wanted {
            matches.push(i);
        }
    }
    Ok(Some(pick(&candidates, &matches, preferred)))
}

/// Picks among an app's `candidates` given the ones whose state `matches`.
fn pick(candidates: &[usize], matches: &[usize], preferred: Option<usize>) -> usize {
    match (matches.first(), preferred) {
        (Some(_), Some(p)) if matches.contains(&p) => p,
        (Some(&first), _) => first,
        (None, p) => p.unwrap_or(candidates[0]),
    }
}

fn fingerprint(session: &Session) -> Result<(WinStatus, i64, i64)> {
    let timeline = session.GetTimelineProperties()?;
    Ok((
        session.GetPlaybackInfo()?.PlaybackStatus()?,
        timeline.LastUpdatedTime()?.universal_time,
        timeline.Position()?.duration,
    ))
}

pub(crate) struct Player {
    app: String,
    /// The position of this session among the sessions of its app.
    ordinal: usize,
    session: Session,
    manager: Manager,
}

impl Player {
    pub fn app(&self) -> &str {
        &self.app
    }

    /// Asks the system now, with the same matching as `Client::current`.
    pub fn is_current(&self) -> Result<bool> {
        let Some(current) = optional(self.manager.GetCurrentSession())? else {
            return Ok(false);
        };
        if current.SourceAppUserModelId()?.to_string_lossy() != self.app {
            return Ok(false);
        }
        let players = sessions(&self.manager)?;
        let current = locate(&current, None, &players)?;
        Ok(current.is_some() && locate(&self.session, Some(self.ordinal), &players)? == current)
    }

    pub fn status(&self) -> Result<Status> {
        let info = self.session.GetPlaybackInfo()?;
        let controls = info.Controls()?;
        let playback = match info.PlaybackStatus()? {
            WinStatus::Playing => PlaybackStatus::Playing,
            WinStatus::Paused => PlaybackStatus::Paused,
            WinStatus::Stopped => PlaybackStatus::Stopped,
            _ => PlaybackStatus::Unknown,
        };
        let reported_rate = optional(info.PlaybackRate())?
            .map(|r| r.Value())
            .transpose()?;
        let rate = reported_rate.filter(|r| r.is_finite()).unwrap_or(1.0);
        let shuffle = optional(info.IsShuffleActive())?
            .map(|s| s.Value())
            .transpose()?;
        let repeat = optional(info.AutoRepeatMode())?
            .map(|m| m.Value())
            .transpose()?
            .and_then(repeat);

        let timeline = self.session.GetTimelineProperties()?;
        let timeline = Timeline {
            start: timeline.StartTime()?.duration,
            end: timeline.EndTime()?.duration,
            position: timeline.Position()?.duration,
            updated: timeline.LastUpdatedTime()?.universal_time,
        };

        let props = self.session.TryGetMediaPropertiesAsync()?.join()?;
        let metadata = Metadata {
            title: non_empty(props.Title()?),
            artist: non_empty(props.Artist()?),
            album: non_empty(props.AlbumTitle()?),
            album_artist: non_empty(props.AlbumArtist()?),
            track_number: u32::try_from(props.TrackNumber()?).ok().filter(|&n| n > 0),
            track_count: u32::try_from(props.AlbumTrackCount()?)
                .ok()
                .filter(|&n| n > 0),
            duration: timeline.duration(),
            art_url: None,
            genres: props.Genres()?.into_iter().filter_map(non_empty).collect(),
            composers: Vec::new(),
            media_type: optional(props.PlaybackType())?
                .map(|t| t.Value())
                .transpose()?
                .and_then(media_type),
        };

        Ok(Status {
            playback,
            position: timeline.position(
                playback == PlaybackStatus::Playing,
                rate,
                DateTime::now().universal_time,
            ),
            metadata,
            capabilities: Capabilities {
                play: controls.IsPlayEnabled()?,
                pause: controls.IsPauseEnabled()?,
                toggle: controls.IsPlayPauseToggleEnabled()?,
                stop: controls.IsStopEnabled()?,
                next: controls.IsNextEnabled()?,
                previous: controls.IsPreviousEnabled()?,
                seek: controls.IsPlaybackPositionEnabled()?,
            },
            shuffle,
            repeat,
            rate: reported_rate.filter(|r| r.is_finite() && *r != 0.0),
        })
    }

    /// Windows gives the thumbnail as a stream with its content type.
    pub fn artwork(&self) -> Result<Option<Artwork>> {
        let props = self.session.TryGetMediaPropertiesAsync()?.join()?;
        let Some(thumbnail) = optional(props.Thumbnail())? else {
            return Ok(None);
        };
        let stream = thumbnail.OpenReadAsync()?.join()?;
        let size = stream.Size()?;
        if size == 0 {
            return Ok(None);
        }
        if size > MAX_ARTWORK {
            return Err(Error::Artwork(
                format!("the thumbnail is too large ({size} bytes)").into(),
            ));
        }
        let reader = DataReader::CreateDataReader(&stream)?;
        let loaded = reader.LoadAsync(size as u32)?.join()?;
        let mut data = vec![0; loaded as usize];
        reader.ReadBytes(&mut data)?;
        let declared = stream.ContentType()?.to_string_lossy();
        Ok(Some(Artwork::bytes(data, Some(&declared))))
    }

    pub fn command(&self, command: Command) -> Result<()> {
        let s = &self.session;
        let op = match command {
            Command::Play => s.TryPlayAsync()?,
            Command::Pause => s.TryPauseAsync()?,
            Command::Toggle => s.TryTogglePlayPauseAsync()?,
            Command::Stop => s.TryStopAsync()?,
            Command::Next => s.TrySkipNextAsync()?,
            Command::Previous => s.TrySkipPreviousAsync()?,
        };
        accepted(op.join()?, command.name())
    }

    pub fn set_position(&self, position: Duration) -> Result<()> {
        let start = self.session.GetTimelineProperties()?.StartTime()?.duration;
        let ticks = i64::try_from(position.as_nanos() / 100).unwrap_or(i64::MAX);
        let op = self
            .session
            .TryChangePlaybackPositionAsync(start.saturating_add(ticks))?;
        accepted(op.join()?, "seek")
    }
}

fn accepted(ok: bool, command: &'static str) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::Rejected(command))
    }
}

fn repeat(mode: WinRepeat) -> Option<Repeat> {
    match mode {
        WinRepeat::None => Some(Repeat::Off),
        WinRepeat::Track => Some(Repeat::Track),
        WinRepeat::List => Some(Repeat::List),
        _ => None,
    }
}

fn media_type(kind: WinMediaType) -> Option<MediaType> {
    match kind {
        WinMediaType::Music => Some(MediaType::Audio),
        WinMediaType::Video => Some(MediaType::Video),
        WinMediaType::Image => Some(MediaType::Image),
        _ => None,
    }
}

fn non_empty(s: HSTRING) -> Option<String> {
    let s = s.to_string_lossy();
    (!s.trim().is_empty()).then_some(s)
}

fn ticks_to_duration(ticks: u64) -> Duration {
    Duration::new(
        ticks / TICKS_PER_SECOND as u64,
        (ticks % TICKS_PER_SECOND as u64 * 100) as u32,
    )
}

/// The timeline of a session, in WinRT ticks.
struct Timeline {
    start: i64,
    end: i64,
    position: i64,
    updated: i64,
}

impl Timeline {
    fn duration(&self) -> Option<Duration> {
        (self.end > self.start).then(|| ticks_to_duration(self.end.abs_diff(self.start)))
    }

    /// Apps report the position only now and then, so while the player plays
    /// the position moves on from the last report at the playback rate.
    fn position(&self, playing: bool, rate: f64, now: i64) -> Option<Duration> {
        if self.end <= self.start {
            return None;
        }
        let mut position = self.position;
        if playing && self.updated > 0 && now > self.updated {
            position = position.saturating_add(((now - self.updated) as f64 * rate) as i64);
        }
        Some(ticks_to_duration(
            position.clamp(self.start, self.end).abs_diff(self.start),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: i64 = TICKS_PER_SECOND;

    fn timeline() -> Timeline {
        Timeline {
            start: 0,
            end: 180 * SECOND,
            position: 60 * SECOND,
            updated: 1_000 * SECOND,
        }
    }

    #[test]
    fn position_moves_on_only_while_playing() {
        let now = 1_010 * SECOND;
        assert_eq!(
            timeline().position(true, 1.0, now),
            Some(Duration::from_secs(70))
        );
        assert_eq!(
            timeline().position(false, 1.0, now),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            timeline().position(true, 2.0, now),
            Some(Duration::from_secs(80))
        );
    }

    #[test]
    fn position_stops_at_the_end_of_the_track() {
        let now = 2_000 * SECOND;
        assert_eq!(
            timeline().position(true, 1.0, now),
            Some(Duration::from_secs(180))
        );
        // An app can publish any rate or timeline. Extreme values must not
        // overflow.
        let wide = Timeline {
            start: i64::MIN,
            end: i64::MAX,
            position: 0,
            updated: 0,
        };
        assert_eq!(wide.duration(), Some(ticks_to_duration(u64::MAX)));
        assert_eq!(
            wide.position(false, 1.0, now),
            Some(ticks_to_duration(1 << 63))
        );
        assert_eq!(
            timeline().position(true, 1e300, now),
            Some(Duration::from_secs(180))
        );
    }

    #[test]
    fn pick_breaks_state_ties_by_ordinal() {
        let candidates = [1, 3, 4];
        // Sessions 1 and 3 report the same state.
        assert_eq!(pick(&candidates, &[1, 3], None), 1);
        assert_eq!(pick(&candidates, &[1, 3], Some(1)), 1);
        assert_eq!(pick(&candidates, &[1, 3], Some(3)), 3);
        // The preferred session does not match, so the state wins.
        assert_eq!(pick(&candidates, &[4], Some(1)), 4);
        // Nothing matches (the state changed between reads).
        assert_eq!(pick(&candidates, &[], Some(3)), 3);
        assert_eq!(pick(&candidates, &[], None), 1);
    }

    #[test]
    fn empty_timeline_has_no_position_or_duration() {
        let empty = Timeline {
            start: 0,
            end: 0,
            position: 0,
            updated: 0,
        };
        assert_eq!(empty.position(true, 1.0, SECOND), None);
        assert_eq!(empty.duration(), None);
    }
}
