//! The code that all backends share for [`Client::watch`](crate::Client::watch):
//! the stable ids, the filter that drops unchanged statuses, and the channel
//! to [`Watch`].

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use crate::{Error, PlaybackStatus, Result, Status, platform};

/// The largest difference between the position that a player reports and
/// the position that the last event lets a reader expect, which is not a
/// seek. Players report the position only now and then, and the estimates
/// of the backends can be off by part of a second.
const DRIFT: Duration = Duration::from_secs(1);

/// A change that [`Watch`] reports.
// The design keeps `Status` unboxed, so that a match on an event reads
// simply. Events are few, so their size does not matter.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// A player appeared, or its state changed. `status` is the new state.
    ///
    /// A position that moves on at the playback rate is not a change, so a
    /// track that plays normally gives no events. A seek is a change.
    Changed {
        /// The identifier of the player, as [`Player::id`](crate::Player::id)
        /// gives it.
        id: String,
        /// The new state of the player.
        status: Status,
    },
    /// A player went away.
    Removed {
        /// The identifier of the player.
        id: String,
    },
    /// The current player changed. It is `None` when there is no current
    /// player. [`Client::current`](crate::Client::current) tells how each
    /// operating system selects it.
    Current(Option<String>),
}

/// A listener for changes to the players, from [`Client::watch`](crate::Client::watch).
///
/// It is an iterator of events. The first events give the state at the
/// start: one [`Event::Changed`] for each player, then one
/// [`Event::Current`]. After that, an event comes only when something
/// changes. On macOS, the events tell only about the now playing app, so
/// the start gives at most one [`Event::Changed`]; see
/// [`Client::watch`](crate::Client::watch).
///
/// An identifier stays the same for the life of the `Watch`, even when
/// other players of the same app go away. A player that appears later gets
/// the first free identifier, so it can differ from the identifier that
/// [`Client::players`](crate::Client::players) gives to it. On macOS, a new
/// player gets the identifier that `Client::players` gives, so it can be
/// `app#2` when the watch has no player `app`. When that lookup fails or
/// does not find the process, the player gets the app identifier without a
/// suffix.
///
/// An error with one player, such as a failed read, comes as one `Err`, and
/// the events go on. When the listener stops, for example because the
/// connection to the system service is lost, the last item is an `Err`.
/// After it, the iterator gives `None`.
///
/// Drop the `Watch` to stop the listener.
pub struct Watch {
    rx: Receiver<Message>,
    finished: bool,
    // Dropped after `rx`, so that a backend that sends finds no receiver.
    _backend: platform::Watch,
}

impl Watch {
    pub(crate) fn new(rx: Receiver<Message>, backend: platform::Watch) -> Self {
        Self {
            rx,
            finished: false,
            _backend: backend,
        }
    }

    /// Waits at most `timeout` for the next event.
    ///
    /// It returns `None` when no event comes in time. After the listener
    /// stops, it returns `None` at once; use [`Watch::is_finished`] to tell
    /// this from a timeout.
    pub fn next_timeout(&mut self, timeout: Duration) -> Option<Result<Event>> {
        if self.finished {
            return None;
        }
        match self.rx.recv_timeout(timeout) {
            Ok(message) => Some(self.take(message)),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => Some(self.lost()),
        }
    }

    /// Tells whether the listener stopped. Then the iterator and
    /// [`Watch::next_timeout`] give only `None`.
    pub fn is_finished(&self) -> bool {
        self.finished
    }

    fn take(&mut self, message: Message) -> Result<Event> {
        match message {
            Message::Event(event) => event,
            Message::Fatal(err) => {
                self.finished = true;
                Err(err)
            }
        }
    }

    /// The backend stopped without a fatal error, for example after a panic.
    fn lost(&mut self) -> Result<Event> {
        self.finished = true;
        Err(Error::Platform("the listener stopped".into()))
    }
}

impl Iterator for Watch {
    type Item = Result<Event>;

    fn next(&mut self) -> Option<Self::Item> {
        if self.finished {
            return None;
        }
        Some(match self.rx.recv() {
            Ok(message) => self.take(message),
            Err(_) => self.lost(),
        })
    }
}

#[allow(clippy::large_enum_variant)]
pub(crate) enum Message {
    Event(Result<Event>),
    /// Windows has no fatal error: the system service keeps the handlers.
    #[cfg_attr(windows, allow(dead_code))]
    Fatal(Error),
}

/// The `Watch` was dropped, so the backend can stop.
#[derive(Debug)]
pub(crate) struct Closed;

/// What a backend calls with the sessions that it sees and their statuses.
/// It gives each session its id, drops statuses that did not change, and
/// sends the events. `K` is the key with which a backend tells its sessions
/// apart.
pub(crate) struct Sink<K> {
    tx: Sender<Message>,
    players: Vec<Tracked<K>>,
    /// The last current player that was sent, or `None` before the first.
    current: Option<Option<String>>,
}

struct Tracked<K> {
    key: K,
    id: String,
    /// The last status that was sent, and when.
    last: Option<(Status, Instant)>,
}

impl<K: PartialEq> Sink<K> {
    pub fn new(tx: Sender<Message>) -> Self {
        Self {
            tx,
            players: Vec::new(),
            current: None,
        }
    }

    /// Adds a session, unless it is known already, and gives it an id.
    pub fn add(&mut self, key: K, app: &str) {
        if !self.contains(&key) {
            let id = free_id(self.players.iter().map(|p| p.id.as_str()), app);
            self.players.push(Tracked {
                key,
                id,
                last: None,
            });
        }
    }

    pub fn contains(&self, key: &K) -> bool {
        self.players.iter().any(|p| p.key == *key)
    }

    #[cfg_attr(windows, allow(dead_code))]
    pub fn keys(&self) -> impl Iterator<Item = &K> {
        self.players.iter().map(|p| &p.key)
    }

    /// The last status that was sent for a session.
    #[cfg_attr(not(mpris), allow(dead_code))]
    pub fn last(&self, key: &K) -> Option<&Status> {
        let player = self.players.iter().find(|p| p.key == *key)?;
        player.last.as_ref().map(|(status, _)| status)
    }

    /// Takes a new status of a known session, and sends it when it changed.
    pub fn update(&mut self, key: &K, status: Result<Status>) -> Result<(), Closed> {
        let Some(player) = self.players.iter_mut().find(|p| p.key == *key) else {
            return Ok(());
        };
        let status = match status {
            Ok(status) => status,
            Err(Error::Platform(err)) => {
                let err = Error::Platform(format!("{}: {err}", player.id).into());
                return send(&self.tx, Message::Event(Err(err)));
            }
            Err(err) => return send(&self.tx, Message::Event(Err(err))),
        };
        let now = Instant::now();
        if let Some((last, sent)) = &player.last
            && !changed(last, now.duration_since(*sent), &status)
        {
            return Ok(());
        }
        player.last = Some((status.clone(), now));
        let id = player.id.clone();
        send(&self.tx, Message::Event(Ok(Event::Changed { id, status })))
    }

    /// Forgets a session and sends `Removed`.
    pub fn remove(&mut self, key: &K) -> Result<(), Closed> {
        let Some(index) = self.players.iter().position(|p| p.key == *key) else {
            return Ok(());
        };
        let id = self.players.remove(index).id;
        send(&self.tx, Message::Event(Ok(Event::Removed { id })))
    }

    /// Sends `Current` when the current session changed. An unknown key
    /// counts as no current player.
    pub fn current(&mut self, key: Option<&K>) -> Result<(), Closed> {
        let id = key
            .and_then(|key| self.players.iter().find(|p| p.key == *key))
            .map(|p| p.id.clone());
        if self.current.as_ref() == Some(&id) {
            return Ok(());
        }
        self.current = Some(id.clone());
        send(&self.tx, Message::Event(Ok(Event::Current(id))))
    }

    /// Sends an error after which the events go on.
    #[cfg_attr(mpris, allow(dead_code))]
    pub fn error(&self, err: Error) -> Result<(), Closed> {
        send(&self.tx, Message::Event(Err(err)))
    }

    /// Sends the error that ends the events.
    #[cfg_attr(windows, allow(dead_code))]
    pub fn fatal(self, err: Error) {
        let _ = send(&self.tx, Message::Fatal(err));
    }
}

fn send(tx: &Sender<Message>, message: Message) -> Result<(), Closed> {
    tx.send(message).map_err(|_| Closed)
}

/// Gives the first id that no live session has: the app id, else the app id
/// with `#2`, `#3`, and so on. For sessions that are added in order, this
/// gives the same ids as `unique_ids`.
fn free_id<'a>(live: impl Iterator<Item = &'a str> + Clone, app: &str) -> String {
    (1..)
        .map(|n| {
            if n == 1 {
                app.to_owned()
            } else {
                format!("{app}#{n}")
            }
        })
        .find(|id| !live.clone().any(|live| live == id))
        .expect("an id is free")
}

/// Tells whether `new` differs from `last`, which was sent `elapsed` ago.
///
/// A position that moved on at the playback rate while the player played is
/// no change. A position that is more than [`DRIFT`] away from that is a
/// seek, which is a change.
fn changed(last: &Status, elapsed: Duration, new: &Status) -> bool {
    let Status {
        playback,
        metadata,
        position,
        capabilities,
        shuffle,
        repeat,
        rate,
    } = new;
    if *playback != last.playback
        || *metadata != last.metadata
        || *capabilities != last.capabilities
        || *shuffle != last.shuffle
        || *repeat != last.repeat
        || *rate != last.rate
    {
        return true;
    }
    match (last.position, *position) {
        (Some(old), Some(new)) => {
            let mut expected = old.as_secs_f64();
            if last.playback == PlaybackStatus::Playing {
                expected += elapsed.as_secs_f64() * last.rate.unwrap_or(1.0);
            }
            (new.as_secs_f64() - expected).abs() > DRIFT.as_secs_f64()
        }
        (None, None) => false,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;
    use crate::Metadata;

    fn status(playback: PlaybackStatus, position: f64) -> Status {
        Status {
            playback,
            position: Some(Duration::from_secs_f64(position)),
            ..Default::default()
        }
    }

    fn secs(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    #[test]
    fn position_that_moves_on_while_playing_is_no_change() {
        let last = status(PlaybackStatus::Playing, 10.0);
        assert!(!changed(
            &last,
            secs(5.0),
            &status(PlaybackStatus::Playing, 15.4)
        ));
        assert!(!changed(
            &last,
            secs(5.0),
            &status(PlaybackStatus::Playing, 14.2)
        ));
    }

    #[test]
    fn seek_is_a_change() {
        let last = status(PlaybackStatus::Playing, 10.0);
        assert!(changed(
            &last,
            secs(5.0),
            &status(PlaybackStatus::Playing, 30.0)
        ));
        assert!(changed(
            &last,
            secs(5.0),
            &status(PlaybackStatus::Playing, 2.0)
        ));
        // A paused player is expected to keep its position.
        let paused = status(PlaybackStatus::Paused, 10.0);
        assert!(!changed(
            &paused,
            secs(60.0),
            &status(PlaybackStatus::Paused, 10.5)
        ));
        assert!(changed(
            &paused,
            secs(60.0),
            &status(PlaybackStatus::Paused, 70.0)
        ));
    }

    #[test]
    fn pause_is_a_change() {
        let last = status(PlaybackStatus::Playing, 10.0);
        assert!(changed(
            &last,
            secs(1.0),
            &status(PlaybackStatus::Paused, 11.0)
        ));
    }

    #[test]
    fn metadata_change_is_a_change() {
        let last = status(PlaybackStatus::Playing, 10.0);
        let mut new = last.clone();
        new.metadata = Metadata {
            title: Some("Next".into()),
            ..Default::default()
        };
        assert!(changed(&last, Duration::ZERO, &new));
    }

    #[test]
    fn expected_position_uses_the_rate() {
        let mut last = status(PlaybackStatus::Playing, 10.0);
        last.rate = Some(2.0);
        let mut new = last.clone();
        new.position = Some(secs(20.0));
        assert!(!changed(&last, secs(5.0), &new));
        new.position = Some(secs(15.0));
        assert!(changed(&last, secs(5.0), &new));
    }

    #[test]
    fn position_that_appears_or_goes_is_a_change() {
        let last = status(PlaybackStatus::Playing, 10.0);
        let mut new = last.clone();
        new.position = None;
        assert!(changed(&last, Duration::ZERO, &new));
        assert!(changed(&new, Duration::ZERO, &last));
        assert!(!changed(&new, secs(3.0), &new.clone()));
    }

    fn events(rx: &Receiver<Message>) -> Vec<Event> {
        rx.try_iter()
            .map(|m| match m {
                Message::Event(Ok(event)) => event,
                _ => panic!("not an event"),
            })
            .collect()
    }

    #[test]
    fn ids_stay_stable_while_others_go() {
        let (tx, rx) = mpsc::channel();
        let mut sink = Sink::new(tx);
        for key in 1..=3 {
            sink.add(key, "chrome");
        }
        sink.add(4, "vlc");
        let id = |sink: &Sink<i32>, key| {
            sink.players
                .iter()
                .find(|p| p.key == key)
                .map(|p| p.id.clone())
        };
        assert_eq!(id(&sink, 3).as_deref(), Some("chrome#3"));
        sink.remove(&1).unwrap();
        sink.remove(&3).unwrap();
        // The second session keeps its id, and a new one takes a free one.
        assert_eq!(id(&sink, 2).as_deref(), Some("chrome#2"));
        sink.add(5, "chrome");
        sink.add(6, "chrome");
        assert_eq!(id(&sink, 5).as_deref(), Some("chrome"));
        assert_eq!(id(&sink, 6).as_deref(), Some("chrome#3"));
        // Adding a known session again does not change it.
        sink.add(2, "chrome");
        assert_eq!(id(&sink, 2).as_deref(), Some("chrome#2"));
        assert_eq!(
            events(&rx),
            [
                Event::Removed {
                    id: "chrome".into()
                },
                Event::Removed {
                    id: "chrome#3".into()
                },
            ]
        );
    }

    #[test]
    fn sink_sends_only_changes() {
        let (tx, rx) = mpsc::channel();
        let mut sink = Sink::new(tx);
        sink.add("a", "vlc");
        let paused = status(PlaybackStatus::Paused, 5.0);
        sink.update(&"a", Ok(paused.clone())).unwrap();
        sink.update(&"a", Ok(paused.clone())).unwrap();
        sink.current(Some(&"a")).unwrap();
        sink.current(Some(&"a")).unwrap();
        sink.current(None).unwrap();
        assert_eq!(
            events(&rx),
            [
                Event::Changed {
                    id: "vlc".into(),
                    status: paused
                },
                Event::Current(Some("vlc".into())),
                Event::Current(None),
            ]
        );
    }

    #[test]
    fn watch_is_send() {
        fn send<T: Send>() {}
        send::<Watch>();
    }
}
