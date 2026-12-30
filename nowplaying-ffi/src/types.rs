//! The C structs, and their conversion from the types of `nowplaying-rs`.

use std::ffi::{CString, c_char};
use std::ptr;
use std::time::Duration;

use nowplaying_rs::{Artwork, Event, MediaType, Metadata, PlaybackStatus, Repeat, Status};

/// Whether a player plays. Later versions can add values; treat an unknown
/// value as `NOWPLAYING_PLAYBACK_UNKNOWN`.
pub type NowPlayingPlayback = u32;
/// The player gave no state.
pub const NOWPLAYING_PLAYBACK_UNKNOWN: NowPlayingPlayback = 0;
pub const NOWPLAYING_PLAYBACK_PLAYING: NowPlayingPlayback = 1;
pub const NOWPLAYING_PLAYBACK_PAUSED: NowPlayingPlayback = 2;
/// macOS never reports this state. A stopped app shows as paused.
pub const NOWPLAYING_PLAYBACK_STOPPED: NowPlayingPlayback = 3;

/// What a player plays again when it gets to the end. Later versions can
/// add values; treat an unknown value as `NOWPLAYING_REPEAT_UNKNOWN`.
pub type NowPlayingRepeat = u32;
/// The player does not give the repeat mode.
pub const NOWPLAYING_REPEAT_UNKNOWN: NowPlayingRepeat = 0;
/// The player does not repeat.
pub const NOWPLAYING_REPEAT_OFF: NowPlayingRepeat = 1;
/// The player plays the current track again.
pub const NOWPLAYING_REPEAT_TRACK: NowPlayingRepeat = 2;
/// The player plays the list, album, or queue again.
pub const NOWPLAYING_REPEAT_LIST: NowPlayingRepeat = 3;

/// The kind of media that a player plays. Later versions can add values;
/// treat an unknown value as `NOWPLAYING_MEDIA_UNKNOWN`.
pub type NowPlayingMediaType = u32;
/// The player does not give the kind, or gives a kind that the library does
/// not know.
pub const NOWPLAYING_MEDIA_UNKNOWN: NowPlayingMediaType = 0;
/// Music or other sound.
pub const NOWPLAYING_MEDIA_AUDIO: NowPlayingMediaType = 1;
pub const NOWPLAYING_MEDIA_VIDEO: NowPlayingMediaType = 2;
pub const NOWPLAYING_MEDIA_IMAGE: NowPlayingMediaType = 3;

/// The commands that a player accepts now, as a set of `NOWPLAYING_CAN_*`
/// bits. Later versions can add bits.
pub type NowPlayingCapabilities = u32;
pub const NOWPLAYING_CAN_PLAY: NowPlayingCapabilities = 1 << 0;
pub const NOWPLAYING_CAN_PAUSE: NowPlayingCapabilities = 1 << 1;
pub const NOWPLAYING_CAN_TOGGLE: NowPlayingCapabilities = 1 << 2;
pub const NOWPLAYING_CAN_STOP: NowPlayingCapabilities = 1 << 3;
pub const NOWPLAYING_CAN_NEXT: NowPlayingCapabilities = 1 << 4;
pub const NOWPLAYING_CAN_PREVIOUS: NowPlayingCapabilities = 1 << 5;
/// The player accepts `nowplaying_player_set_position`.
pub const NOWPLAYING_CAN_SEEK: NowPlayingCapabilities = 1 << 6;

/// The kind of a `NowPlayingArtwork`. Later versions can add values.
pub type NowPlayingArtworkKind = u32;
/// The image data is in `mime`, `data`, and `len`.
pub const NOWPLAYING_ARTWORK_BYTES: NowPlayingArtworkKind = 0;
/// An address that the library does not read is in `url`, for example a
/// web address. To get the image, download it with an HTTP client.
pub const NOWPLAYING_ARTWORK_URL: NowPlayingArtworkKind = 1;

/// The kind of a `NowPlayingEvent`. Later versions can add values; ignore
/// an event of a kind that you do not know.
pub type NowPlayingEventKind = u32;
/// A player appeared, or its state changed. A position that moves on at
/// the playback rate is not a change. A seek is a change.
pub const NOWPLAYING_EVENT_CHANGED: NowPlayingEventKind = 0;
/// A player went away.
pub const NOWPLAYING_EVENT_REMOVED: NowPlayingEventKind = 1;
/// The current player changed.
pub const NOWPLAYING_EVENT_CURRENT: NowPlayingEventKind = 2;

/// The track that a player has now. The strings are UTF-8, and NULL when
/// the player does not give them. The struct belongs to its
/// `NowPlayingStatus`, and `nowplaying_status_free` frees it.
#[repr(C)]
pub struct NowPlayingMetadata {
    pub title: *const c_char,
    /// The artist. MPRIS players can give several, which the library joins
    /// with ", ".
    pub artist: *const c_char,
    pub album: *const c_char,
    /// macOS never gives this field.
    pub album_artist: *const c_char,
    /// The address of the artwork. Only MPRIS players give it, and `data:`
    /// addresses are left out because of their size. Use
    /// `nowplaying_player_artwork` to read the image.
    pub art_url: *const c_char,
    pub has_track_number: bool,
    pub track_number: u32,
    /// The number of tracks on the album. MPRIS never gives this field.
    pub has_track_count: bool,
    pub track_count: u32,
    /// The length of the track. A live stream has none.
    pub has_duration: bool,
    pub duration_us: u64,
    /// The genres of the track. It is NULL when `genres_len` is 0.
    pub genres: *const *const c_char,
    pub genres_len: usize,
    /// The composers of the track. It is NULL when `composers_len` is 0.
    /// Windows never gives them.
    pub composers: *const *const c_char,
    pub composers_len: usize,
    /// MPRIS never gives this field.
    pub media_type: NowPlayingMediaType,
}

/// A snapshot of the state of a player. Free it with
/// `nowplaying_status_free`, which frees all of its strings too.
#[repr(C)]
pub struct NowPlayingStatus {
    pub playback: NowPlayingPlayback,
    /// The current track. It is never NULL. It is a pointer, so that a later
    /// version can add fields to `NowPlayingMetadata` and the fields of this
    /// struct stay at the same offsets.
    pub metadata: *const NowPlayingMetadata,
    /// The playback position, estimated to the time of the read.
    pub has_position: bool,
    pub position_us: u64,
    pub capabilities: NowPlayingCapabilities,
    /// Whether the player plays the tracks in random order. On macOS, album
    /// shuffle and track shuffle both give true.
    pub has_shuffle: bool,
    pub shuffle: bool,
    pub repeat: NowPlayingRepeat,
    /// The playback rate, where 1.0 is normal speed. The player does not give
    /// it, or gives 0, which some players do while they are paused, when
    /// `has_rate` is false.
    pub has_rate: bool,
    pub rate: f64,
}

/// The artwork of a track. Free it with `nowplaying_artwork_free`.
///
/// The fields that `kind` does not use are NULL or 0.
#[repr(C)]
pub struct NowPlayingArtwork {
    pub kind: NowPlayingArtworkKind,
    /// The image type, such as "image/png", or NULL when it is not known.
    pub mime: *const c_char,
    /// The image data. It is NULL when `len` is 0.
    pub data: *const u8,
    pub len: usize,
    /// The address, for `NOWPLAYING_ARTWORK_URL`.
    pub url: *const c_char,
}

/// A change that a watch reports. Free it with `nowplaying_event_free`.
#[repr(C)]
pub struct NowPlayingEvent {
    pub kind: NowPlayingEventKind,
    /// The identifier of the player for `NOWPLAYING_EVENT_CHANGED` and
    /// `NOWPLAYING_EVENT_REMOVED`. For `NOWPLAYING_EVENT_CURRENT`, the
    /// identifier of the new current player, or NULL when there is no current
    /// player.
    pub id: *const c_char,
    /// The new state of the player for `NOWPLAYING_EVENT_CHANGED`, else NULL.
    /// It belongs to the event. Do not free it with `nowplaying_status_free`.
    pub status: *const NowPlayingStatus,
}

/// A C struct together with the memory that its pointers point to. The C
/// caller gets a pointer to `value`, which is at offset 0, and one free
/// releases all.
#[repr(C)]
struct Owned<T, S> {
    value: T,
    storage: S,
}

fn into_raw<T, S>(value: T, storage: S) -> *mut T {
    Box::into_raw(Box::new(Owned { value, storage })).cast()
}

/// # Safety
///
/// `ptr` must be NULL, or come from `into_raw::<T, S>` and not be freed yet.
unsafe fn free_raw<T, S>(ptr: *mut T) {
    if !ptr.is_null() {
        drop(unsafe { Box::from_raw(ptr.cast::<Owned<T, S>>()) });
    }
}

/// The strings and string arrays of a C struct. The strings are kept as raw
/// pointers, so that moves of the storage never touch the memory that C
/// reads.
#[derive(Default)]
struct Strings {
    owned: Vec<*mut c_char>,
    lists: Vec<Vec<*const c_char>>,
}

impl Strings {
    fn add(&mut self, s: &str) -> *const c_char {
        let p = c_string(s).into_raw();
        self.owned.push(p);
        p
    }

    fn opt(&mut self, s: Option<&str>) -> *const c_char {
        s.map_or(ptr::null(), |s| self.add(s))
    }

    fn list(&mut self, items: &[String]) -> (*const *const c_char, usize) {
        if items.is_empty() {
            return (ptr::null(), 0);
        }
        let list: Vec<_> = items.iter().map(|s| self.add(s)).collect();
        let p = list.as_ptr();
        self.lists.push(list);
        (p, items.len())
    }
}

impl Drop for Strings {
    fn drop(&mut self) {
        for p in self.owned.drain(..) {
            drop(unsafe { CString::from_raw(p) });
        }
    }
}

/// Makes a C string. A string with a NUL in it is cut at the first NUL.
pub(crate) fn c_string(s: &str) -> CString {
    let end = s.find('\0').unwrap_or(s.len());
    CString::new(&s[..end]).unwrap_or_default()
}

/// Converts a time to microseconds, and gives `u64::MAX` when it is too
/// large.
fn micros(d: Duration) -> u64 {
    u64::try_from(d.as_micros()).unwrap_or(u64::MAX)
}

fn playback(p: PlaybackStatus) -> NowPlayingPlayback {
    match p {
        PlaybackStatus::Playing => NOWPLAYING_PLAYBACK_PLAYING,
        PlaybackStatus::Paused => NOWPLAYING_PLAYBACK_PAUSED,
        PlaybackStatus::Stopped => NOWPLAYING_PLAYBACK_STOPPED,
        PlaybackStatus::Unknown => NOWPLAYING_PLAYBACK_UNKNOWN,
    }
}

fn repeat(r: Option<Repeat>) -> NowPlayingRepeat {
    match r {
        Some(Repeat::Off) => NOWPLAYING_REPEAT_OFF,
        Some(Repeat::Track) => NOWPLAYING_REPEAT_TRACK,
        Some(Repeat::List) => NOWPLAYING_REPEAT_LIST,
        None => NOWPLAYING_REPEAT_UNKNOWN,
    }
}

fn media_type(m: Option<MediaType>) -> NowPlayingMediaType {
    match m {
        Some(MediaType::Audio) => NOWPLAYING_MEDIA_AUDIO,
        Some(MediaType::Video) => NOWPLAYING_MEDIA_VIDEO,
        Some(MediaType::Image) => NOWPLAYING_MEDIA_IMAGE,
        _ => NOWPLAYING_MEDIA_UNKNOWN,
    }
}

fn metadata(m: &Metadata, strings: &mut Strings) -> NowPlayingMetadata {
    let (genres, genres_len) = strings.list(&m.genres);
    let (composers, composers_len) = strings.list(&m.composers);
    NowPlayingMetadata {
        title: strings.opt(m.title.as_deref()),
        artist: strings.opt(m.artist.as_deref()),
        album: strings.opt(m.album.as_deref()),
        album_artist: strings.opt(m.album_artist.as_deref()),
        art_url: strings.opt(m.art_url.as_deref()),
        has_track_number: m.track_number.is_some(),
        track_number: m.track_number.unwrap_or(0),
        has_track_count: m.track_count.is_some(),
        track_count: m.track_count.unwrap_or(0),
        has_duration: m.duration.is_some(),
        duration_us: m.duration.map_or(0, micros),
        genres,
        genres_len,
        composers,
        composers_len,
        media_type: media_type(m.media_type),
    }
}

/// The memory of a C status: its strings, and its metadata, which is kept
/// as a raw pointer for the same reason as the strings.
struct StatusStorage {
    _strings: Strings,
    metadata: *mut NowPlayingMetadata,
}

impl Drop for StatusStorage {
    fn drop(&mut self) {
        drop(unsafe { Box::from_raw(self.metadata) });
    }
}

/// Allocates a C status. Free it with [`free_status`].
pub(crate) fn status(s: &Status) -> *mut NowPlayingStatus {
    let mut strings = Strings::default();
    let metadata = Box::into_raw(Box::new(metadata(&s.metadata, &mut strings)));
    let c = s.capabilities;
    let capabilities = [
        (c.play, NOWPLAYING_CAN_PLAY),
        (c.pause, NOWPLAYING_CAN_PAUSE),
        (c.toggle, NOWPLAYING_CAN_TOGGLE),
        (c.stop, NOWPLAYING_CAN_STOP),
        (c.next, NOWPLAYING_CAN_NEXT),
        (c.previous, NOWPLAYING_CAN_PREVIOUS),
        (c.seek, NOWPLAYING_CAN_SEEK),
    ]
    .into_iter()
    .filter(|&(on, _)| on)
    .fold(0, |bits, (_, bit)| bits | bit);
    let value = NowPlayingStatus {
        playback: playback(s.playback),
        metadata,
        has_position: s.position.is_some(),
        position_us: s.position.map_or(0, micros),
        capabilities,
        has_shuffle: s.shuffle.is_some(),
        shuffle: s.shuffle.unwrap_or(false),
        repeat: repeat(s.repeat),
        has_rate: s.rate.is_some(),
        rate: s.rate.unwrap_or(0.0),
    };
    into_raw(
        value,
        StatusStorage {
            _strings: strings,
            metadata,
        },
    )
}

/// # Safety
///
/// `p` must be NULL, or come from [`status`] and not be freed yet.
pub(crate) unsafe fn free_status(p: *mut NowPlayingStatus) {
    unsafe { free_raw::<NowPlayingStatus, StatusStorage>(p) }
}

/// Allocates a C artwork, or gives `None` for a kind of artwork that this
/// version of the C API does not know. Free it with [`free_artwork`].
pub(crate) fn artwork(a: Artwork) -> Option<*mut NowPlayingArtwork> {
    let mut strings = Strings::default();
    let mut value = NowPlayingArtwork {
        kind: NOWPLAYING_ARTWORK_BYTES,
        mime: ptr::null(),
        data: ptr::null(),
        len: 0,
        url: ptr::null(),
    };
    let data = match a {
        Artwork::Bytes { mime, data } => {
            value.mime = strings.opt(mime.as_deref());
            if !data.is_empty() {
                value.data = data.as_ptr();
                value.len = data.len();
            }
            data
        }
        Artwork::Url(url) => {
            value.kind = NOWPLAYING_ARTWORK_URL;
            value.url = strings.add(&url);
            Vec::new()
        }
        _ => return None,
    };
    Some(into_raw(value, (strings, data)))
}

/// # Safety
///
/// `p` must be NULL, or come from [`artwork`] and not be freed yet.
pub(crate) unsafe fn free_artwork(p: *mut NowPlayingArtwork) {
    unsafe { free_raw::<NowPlayingArtwork, (Strings, Vec<u8>)>(p) }
}

/// The storage of an event: its id, and its status, which it owns.
struct EventStorage {
    _strings: Strings,
    status: *mut NowPlayingStatus,
}

impl Drop for EventStorage {
    fn drop(&mut self) {
        unsafe { free_status(self.status) }
    }
}

/// Allocates a C event, or gives `None` for a kind of event that this
/// version of the C API does not know. Free it with [`free_event`].
pub(crate) fn event(e: &Event) -> Option<*mut NowPlayingEvent> {
    let mut strings = Strings::default();
    let (kind, id, status) = match e {
        Event::Changed { id, status: s } => (NOWPLAYING_EVENT_CHANGED, strings.add(id), status(s)),
        Event::Removed { id } => (NOWPLAYING_EVENT_REMOVED, strings.add(id), ptr::null_mut()),
        Event::Current(id) => (
            NOWPLAYING_EVENT_CURRENT,
            strings.opt(id.as_deref()),
            ptr::null_mut(),
        ),
        _ => return None,
    };
    let value = NowPlayingEvent { kind, id, status };
    let storage = EventStorage {
        _strings: strings,
        status,
    };
    Some(into_raw(value, storage))
}

/// # Safety
///
/// `p` must be NULL, or come from [`event`] and not be freed yet.
pub(crate) unsafe fn free_event(p: *mut NowPlayingEvent) {
    unsafe { free_raw::<NowPlayingEvent, EventStorage>(p) }
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;
    use std::slice;

    use nowplaying_rs::Capabilities;

    use super::*;

    fn text(p: *const c_char) -> Option<&'static str> {
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_str().unwrap())
    }

    fn texts(p: *const *const c_char, len: usize) -> Vec<&'static str> {
        if p.is_null() {
            assert_eq!(len, 0);
            return Vec::new();
        }
        unsafe { slice::from_raw_parts(p, len) }
            .iter()
            .map(|&s| text(s).unwrap())
            .collect()
    }

    #[test]
    fn status_with_every_field() {
        let s = Status {
            playback: PlaybackStatus::Playing,
            metadata: Metadata {
                title: Some("Song\0hidden".into()),
                artist: Some("Artist".into()),
                album: Some("Album".into()),
                album_artist: None,
                track_number: Some(3),
                track_count: Some(12),
                duration: Some(Duration::from_millis(215_500)),
                art_url: Some("https://example.com/a.png".into()),
                genres: vec!["Rock".into(), "Pop".into()],
                composers: vec!["Composer".into()],
                media_type: Some(MediaType::Video),
            },
            position: Some(Duration::from_nanos(1_500_999)),
            capabilities: Capabilities {
                play: true,
                seek: true,
                ..Default::default()
            },
            shuffle: Some(false),
            repeat: Some(Repeat::List),
            rate: Some(1.5),
        };
        let p = status(&s);
        let c = unsafe { &*p };
        let m = unsafe { &*c.metadata };
        assert_eq!(c.playback, NOWPLAYING_PLAYBACK_PLAYING);
        assert_eq!(text(m.title), Some("Song"));
        assert_eq!(text(m.artist), Some("Artist"));
        assert_eq!(text(m.album), Some("Album"));
        assert_eq!(text(m.album_artist), None);
        assert_eq!(text(m.art_url), Some("https://example.com/a.png"));
        assert!(m.has_track_number && m.track_number == 3);
        assert!(m.has_track_count && m.track_count == 12);
        assert!(m.has_duration && m.duration_us == 215_500_000);
        assert_eq!(texts(m.genres, m.genres_len), ["Rock", "Pop"]);
        assert_eq!(texts(m.composers, m.composers_len), ["Composer"]);
        assert_eq!(m.media_type, NOWPLAYING_MEDIA_VIDEO);
        assert!(c.has_position && c.position_us == 1_500);
        assert_eq!(c.capabilities, NOWPLAYING_CAN_PLAY | NOWPLAYING_CAN_SEEK);
        assert!(c.has_shuffle && !c.shuffle);
        assert_eq!(c.repeat, NOWPLAYING_REPEAT_LIST);
        assert!(c.has_rate && c.rate == 1.5);
        unsafe { free_status(p) };
    }

    #[test]
    fn status_without_optional_fields() {
        let p = status(&Status::default());
        let c = unsafe { &*p };
        let m = unsafe { &*c.metadata };
        assert_eq!(c.playback, NOWPLAYING_PLAYBACK_UNKNOWN);
        assert!(m.title.is_null() && m.artist.is_null() && m.art_url.is_null());
        assert!(!m.has_track_number && !m.has_track_count && !m.has_duration);
        assert!(m.genres.is_null() && m.genres_len == 0);
        assert!(m.composers.is_null() && m.composers_len == 0);
        assert_eq!(m.media_type, NOWPLAYING_MEDIA_UNKNOWN);
        assert!(!c.has_position && !c.has_shuffle && !c.has_rate);
        assert_eq!(c.capabilities, 0);
        assert_eq!(c.repeat, NOWPLAYING_REPEAT_UNKNOWN);
        unsafe { free_status(p) };
    }

    #[test]
    fn times_saturate() {
        assert_eq!(micros(Duration::MAX), u64::MAX);
    }

    #[test]
    fn artwork_bytes_and_url() {
        let p = artwork(Artwork::Bytes {
            mime: Some("image/png".into()),
            data: vec![1, 2, 3],
        })
        .unwrap();
        let a = unsafe { &*p };
        assert_eq!(a.kind, NOWPLAYING_ARTWORK_BYTES);
        assert_eq!(text(a.mime), Some("image/png"));
        assert_eq!(unsafe { slice::from_raw_parts(a.data, a.len) }, [1, 2, 3]);
        assert!(a.url.is_null());
        unsafe { free_artwork(p) };

        let p = artwork(Artwork::Bytes {
            mime: None,
            data: Vec::new(),
        })
        .unwrap();
        let a = unsafe { &*p };
        assert!(a.mime.is_null() && a.data.is_null() && a.len == 0);
        unsafe { free_artwork(p) };

        let p = artwork(Artwork::Url("https://example.com/a.png".into())).unwrap();
        let a = unsafe { &*p };
        assert_eq!(a.kind, NOWPLAYING_ARTWORK_URL);
        assert_eq!(text(a.url), Some("https://example.com/a.png"));
        assert!(a.mime.is_null() && a.data.is_null() && a.len == 0);
        unsafe { free_artwork(p) };
    }

    #[test]
    fn events_of_each_kind() {
        let changed = Event::Changed {
            id: "vlc".into(),
            status: Status {
                playback: PlaybackStatus::Paused,
                ..Default::default()
            },
        };
        let p = event(&changed).unwrap();
        let e = unsafe { &*p };
        assert_eq!(e.kind, NOWPLAYING_EVENT_CHANGED);
        assert_eq!(text(e.id), Some("vlc"));
        assert_eq!(unsafe { &*e.status }.playback, NOWPLAYING_PLAYBACK_PAUSED);
        unsafe { free_event(p) };

        let p = event(&Event::Removed { id: "vlc".into() }).unwrap();
        let e = unsafe { &*p };
        assert_eq!(e.kind, NOWPLAYING_EVENT_REMOVED);
        assert_eq!(text(e.id), Some("vlc"));
        assert!(e.status.is_null());
        unsafe { free_event(p) };

        for id in [Some("spotify"), None] {
            let p = event(&Event::Current(id.map(str::to_owned))).unwrap();
            let e = unsafe { &*p };
            assert_eq!(e.kind, NOWPLAYING_EVENT_CURRENT);
            assert_eq!(text(e.id), id);
            assert!(e.status.is_null());
            unsafe { free_event(p) };
        }
    }
}
