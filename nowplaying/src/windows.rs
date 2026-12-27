use std::time::Duration;

use windows::Foundation::DateTime;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as WinStatus,
};
use windows::core::HSTRING;

use crate::{Capabilities, Command, Error, Metadata, PlaybackStatus, Result, Status};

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
            Some(current) => locate(&current, players),
            None => Ok(None),
        }
    }
}

fn sessions(manager: &Manager) -> Result<Vec<Player>> {
    let sessions = manager.GetSessions()?;
    (0..sessions.Size()?)
        .map(|i| Player::new(sessions.GetAt(i)?, manager.clone()))
        .collect()
}

/// Returns the index of the `current` session in `players`.
///
/// WinRT hands out a new object for each call, so the sessions cannot be
/// compared by identity. Match on the app first; when an app has several
/// sessions, match on the state that both objects read from the system.
fn locate(current: &Session, players: &[Player]) -> Result<Option<usize>> {
    let app = current.SourceAppUserModelId()?.to_string_lossy();
    let candidates: Vec<usize> = (0..players.len())
        .filter(|&i| players[i].app == app)
        .collect();
    if candidates.len() <= 1 {
        return Ok(candidates.first().copied());
    }
    let wanted = fingerprint(current)?;
    for &i in &candidates {
        if fingerprint(&players[i].session)? == wanted {
            return Ok(Some(i));
        }
    }
    Ok(Some(candidates[0]))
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
    session: Session,
    manager: Manager,
}

impl Player {
    fn new(session: Session, manager: Manager) -> Result<Self> {
        Ok(Self {
            app: session.SourceAppUserModelId()?.to_string_lossy(),
            session,
            manager,
        })
    }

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
        let same_app = players.iter().filter(|p| p.app == self.app).count();
        if same_app <= 1 {
            return Ok(true);
        }
        Ok(match locate(&current, &players)? {
            Some(i) => fingerprint(&players[i].session)? == fingerprint(&self.session)?,
            None => false,
        })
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
        let rate = match optional(info.PlaybackRate())? {
            Some(rate) => rate.Value()?,
            None => 1.0,
        };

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
            duration: timeline.duration(),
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
        })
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

fn non_empty(s: HSTRING) -> Option<String> {
    let s = s.to_string_lossy();
    (!s.trim().is_empty()).then_some(s)
}

fn ticks_to_duration(ticks: i64) -> Duration {
    let ticks = ticks.max(0) as u64;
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
        (self.end > self.start).then(|| ticks_to_duration(self.end - self.start))
    }

    /// Apps report the position only now and then, so while the player plays
    /// the position moves on from the last report at the playback rate.
    fn position(&self, playing: bool, rate: f64, now: i64) -> Option<Duration> {
        if self.end <= self.start {
            return None;
        }
        let mut position = self.position;
        if playing && self.updated > 0 && now > self.updated {
            position += ((now - self.updated) as f64 * rate) as i64;
        }
        Some(ticks_to_duration(
            position.clamp(self.start, self.end) - self.start,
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
