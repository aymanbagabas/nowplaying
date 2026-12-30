//! A C ABI for `nowplaying-rs`. The header is `include/nowplaying.h`, which
//! cbindgen makes from this crate. The rules of the API are in the comment at
//! the top of the header, which comes from `cbindgen.toml`.

use std::ffi::{CStr, c_char};
use std::ptr;
use std::time::{Duration, Instant};

use nowplaying_rs::{Client, Player, Watch};

mod error;
mod types;

pub use error::*;
pub use types::*;

use error::{Failure, call, guard, invalid};

/// The major version of the C API. Versions with the same major version
/// are compatible. While the major version is 0, a new minor version can
/// also break compatibility.
pub const NOWPLAYING_VERSION_MAJOR: u32 = 0;
/// The minor version of the C API. A new minor version can add functions,
/// fields at the end of structs, and values of enums.
pub const NOWPLAYING_VERSION_MINOR: u32 = 1;
/// The patch version of the C API.
pub const NOWPLAYING_VERSION_PATCH: u32 = 0;

// Client and Player handles can be shared between threads, and a Watch can
// move to another thread.
const _: fn() = || {
    fn send_sync<T: Send + Sync>() {}
    fn send<T: Send>() {}
    send_sync::<Client>();
    send_sync::<Player>();
    send::<Watch>();
};

/// A connection to the media player service of the operating system.
///
/// Make it with `nowplaying_client_new`, and free it with
/// `nowplaying_client_free`. Several threads can use one client at the same
/// time.
pub struct NowPlayingClient(Client);

/// One media player, or one media session of an app.
///
/// Free it with `nowplaying_player_free`. Several threads can use one player
/// at the same time. A player stays valid after its client is freed.
///
/// On macOS, a player works only while its process is the now playing app.
/// After that, the functions that read or control it return
/// `NOWPLAYING_ERR_PLATFORM`.
pub struct NowPlayingPlayer {
    player: Player,
    id: std::ffi::CString,
    app: std::ffi::CString,
}

/// A listener for changes to the players, from `nowplaying_client_watch`.
///
/// Free it with `nowplaying_watch_free` to stop the listener. Only one
/// thread at a time can use a watch. Do not free it while another thread is
/// in `nowplaying_watch_next`.
pub struct NowPlayingWatch(Watch);

/// Gives the version of the library, such as "0.1.0". The string is static.
#[unsafe(no_mangle)]
pub extern "C" fn nowplaying_version() -> *const c_char {
    concat!(env!("CARGO_PKG_VERSION"), "\0").as_ptr().cast()
}

/// Gives the message of the last error on this thread, or NULL.
///
/// Each function that returns a `NowPlayingResult` clears the message when
/// it starts, and sets it when it returns an error. Thus after
/// `NOWPLAYING_OK`, `NOWPLAYING_TIMEOUT`, or `NOWPLAYING_DONE`, the message
/// is NULL. The other functions do not change it.
///
/// The string is UTF-8 and belongs to the library. It stays valid until the
/// next call of a function that returns a `NowPlayingResult` on this thread.
/// Do not free it.
#[unsafe(no_mangle)]
pub extern "C" fn nowplaying_last_error() -> *const c_char {
    guard(ptr::null(), error::last_error)
}

/// Writes `value` to `out` when `out` is not NULL, and gives `out` back as
/// a reference. The caller's variable can be uninitialized, so the value is
/// written before a reference to it exists.
///
/// # Safety
///
/// `out` must be NULL or valid for writes.
unsafe fn reset<'a, T>(out: *mut T, value: T) -> Option<&'a mut T> {
    if out.is_null() {
        return None;
    }
    unsafe {
        out.write(value);
        Some(&mut *out)
    }
}

fn required<T>(out: Option<T>, name: &str) -> Result<T, Failure> {
    out.ok_or_else(|| invalid(&format!("{name} is NULL")))
}

/// # Safety
///
/// `p` must be NULL or point to a live `T`.
unsafe fn handle<'a, T>(p: *const T, name: &str) -> Result<&'a T, Failure> {
    required(unsafe { p.as_ref() }, name)
}

fn into_raw<T>(value: T) -> *mut T {
    Box::into_raw(Box::new(value))
}

/// # Safety
///
/// `p` must be NULL, or come from `into_raw::<T>` and not be freed yet.
unsafe fn free<T>(p: *mut T) {
    if !p.is_null() {
        drop(unsafe { Box::from_raw(p) });
    }
}

fn player(player: Player) -> *mut NowPlayingPlayer {
    let id = types::c_string(player.id());
    let app = types::c_string(player.app());
    into_raw(NowPlayingPlayer { player, id, app })
}

/// Connects to the media player service of the operating system.
///
/// On success, `*out` is a new client.
///
/// # Safety
///
/// `out` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_new(
    out: *mut *mut NowPlayingClient,
) -> NowPlayingResult {
    call(|| {
        let out = required(unsafe { reset(out, ptr::null_mut()) }, "out")?;
        *out = into_raw(NowPlayingClient(Client::new()?));
        Ok(NOWPLAYING_OK)
    })
}

/// Frees a client. The players and watches of the client stay valid.
///
/// # Safety
///
/// `client` must be NULL, or a client that is not freed yet. No other
/// thread may use it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_free(client: *mut NowPlayingClient) {
    guard((), || unsafe { free(client) })
}

/// Gives all players that the operating system reports. On macOS, this is
/// at most one player: the now playing app.
///
/// On success, `*out` is an array of `*len` players, or NULL when `*len` is
/// 0. Free it with `nowplaying_players_free`.
///
/// # Safety
///
/// `client` must be NULL or a live client. `out` and `len` must be NULL or
/// valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_players(
    client: *mut NowPlayingClient,
    out: *mut *mut *mut NowPlayingPlayer,
    len: *mut usize,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let len = unsafe { reset(len, 0) };
        let client = unsafe { handle(client, "client") }?;
        let (out, len) = (required(out, "out")?, required(len, "len")?);
        let players: Box<[_]> = client.0.players()?.into_iter().map(player).collect();
        if !players.is_empty() {
            *len = players.len();
            *out = Box::into_raw(players).cast();
        }
        Ok(NOWPLAYING_OK)
    })
}

/// Frees an array from `nowplaying_client_players` and the players in it.
///
/// To keep a player, copy its pointer and set its entry in the array to
/// NULL before this call. Then free the player later with
/// `nowplaying_player_free`.
///
/// # Safety
///
/// `players` must be NULL, or an array from `nowplaying_client_players`
/// that is not freed yet, and `len` must be the length that came with it.
/// Each entry must be NULL or a player that is not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_players_free(players: *mut *mut NowPlayingPlayer, len: usize) {
    guard((), || {
        if players.is_null() {
            return;
        }
        let players = unsafe { Box::from_raw(ptr::slice_from_raw_parts_mut(players, len)) };
        for &p in players.iter() {
            unsafe { free(p) };
        }
    })
}

/// Gives the current player. Windows and macOS select it. MPRIS has no
/// current player, so the library selects the first player that plays,
/// else the first one that is paused, else the first one, in id order.
///
/// On success, `*out` is the player, or NULL when there is no player.
///
/// # Safety
///
/// `client` must be NULL or a live client. `out` must be NULL or valid for
/// writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_current(
    client: *mut NowPlayingClient,
    out: *mut *mut NowPlayingPlayer,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let client = unsafe { handle(client, "client") }?;
        let out = required(out, "out")?;
        if let Some(p) = client.0.current()? {
            *out = player(p);
        }
        Ok(NOWPLAYING_OK)
    })
}

/// Finds a player by its identifier.
///
/// An exact match (ignoring case) wins. Otherwise the query must match part
/// of exactly one identifier, so "spotify" finds "Spotify.exe". When no
/// player matches, the function returns `NOWPLAYING_ERR_NOT_FOUND`. When
/// more than one player matches, it returns `NOWPLAYING_ERR_AMBIGUOUS`, and
/// the message of `nowplaying_last_error` gives the identifiers that match.
///
/// # Safety
///
/// `client` must be NULL or a live client. `query` must be NULL or a
/// NUL-terminated string. `out` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_find(
    client: *mut NowPlayingClient,
    query: *const c_char,
    out: *mut *mut NowPlayingPlayer,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let query = required((!query.is_null()).then_some(query), "query")?;
        let query = unsafe { CStr::from_ptr(query) }
            .to_str()
            .map_err(|_| invalid("query is not valid UTF-8"))?;
        let client = unsafe { handle(client, "client") }?;
        let out = required(out, "out")?;
        *out = player(client.0.find(query)?);
        Ok(NOWPLAYING_OK)
    })
}

/// Starts a listener for changes to the players.
///
/// The first events give the state at the start: one
/// `NOWPLAYING_EVENT_CHANGED` for each player, then one
/// `NOWPLAYING_EVENT_CURRENT`. After that, an event comes only when
/// something changes. An identifier stays the same for the life of the
/// watch.
///
/// The listener runs on its own thread. On macOS, it also runs two
/// `/usr/bin/perl` processes. Both stop when the watch is freed.
///
/// # Safety
///
/// `client` must be NULL or a live client. `out` must be NULL or valid for
/// writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_watch(
    client: *mut NowPlayingClient,
    out: *mut *mut NowPlayingWatch,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let client = unsafe { handle(client, "client") }?;
        let out = required(out, "out")?;
        *out = into_raw(NowPlayingWatch(client.0.watch()?));
        Ok(NOWPLAYING_OK)
    })
}

/// Frees a player.
///
/// # Safety
///
/// `player` must be NULL, or a player that is not freed yet. No other
/// thread may use it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_free(player: *mut NowPlayingPlayer) {
    guard((), || unsafe { free(player) })
}

/// Gives the unique identifier of a player, for example "Spotify.exe" or
/// "chrome.exe#2" on Windows, the MPRIS bus name without its prefix, such as
/// "vlc", or the bundle identifier of the app on macOS, such as
/// "com.spotify.client".
///
/// The string belongs to the player, and stays valid until the player is
/// freed. It is NULL when `player` is NULL.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_id(player: *const NowPlayingPlayer) -> *const c_char {
    guard(ptr::null(), || {
        unsafe { player.as_ref() }.map_or(ptr::null(), |p| p.id.as_ptr())
    })
}

/// Gives the identifier of the app of a player, which several players can
/// share. The string belongs to the player, and stays valid until the player
/// is freed. It is NULL when `player` is NULL.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_app(player: *const NowPlayingPlayer) -> *const c_char {
    guard(ptr::null(), || {
        unsafe { player.as_ref() }.map_or(ptr::null(), |p| p.app.as_ptr())
    })
}

/// Tells whether a player is the current one now, with the same rules as
/// `nowplaying_client_current`.
///
/// # Safety
///
/// `client` must be NULL or a live client. `player` must be NULL or a live
/// player. `out` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_client_is_current(
    client: *mut NowPlayingClient,
    player: *mut NowPlayingPlayer,
    out: *mut bool,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, false) };
        let client = unsafe { handle(client, "client") }?;
        let player = unsafe { handle(player, "player") }?;
        let out = required(out, "out")?;
        *out = client.0.is_current(&player.player)?;
        Ok(NOWPLAYING_OK)
    })
}

/// Reads the current state of a player.
///
/// On success, `*out` is the status. Free it with `nowplaying_status_free`.
///
/// # Safety
///
/// `player` must be NULL or a live player. `out` must be NULL or valid for
/// writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_status(
    player: *mut NowPlayingPlayer,
    out: *mut *mut NowPlayingStatus,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let player = unsafe { handle(player, "player") }?;
        let out = required(out, "out")?;
        *out = types::status(&player.player.status()?);
        Ok(NOWPLAYING_OK)
    })
}

/// Frees a status from `nowplaying_player_status`, with all of its strings.
///
/// # Safety
///
/// `status` must be NULL, or a status from `nowplaying_player_status` that
/// is not freed yet. Do not pass the status of an event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_status_free(status: *mut NowPlayingStatus) {
    guard((), || unsafe { types::free_status(status) })
}

/// Reads the artwork of the current track.
///
/// On success, `*out` is the artwork, or NULL when the player gives none.
/// Free it with `nowplaying_artwork_free`.
///
/// MPRIS players give an address. The library reads local files and `data:`
/// addresses, and gives `NOWPLAYING_ARTWORK_BYTES`. It gives other
/// addresses, such as web addresses, as `NOWPLAYING_ARTWORK_URL`. The library
/// does not download them. Just after a track change, some players still
/// give no artwork or the artwork of the previous track.
///
/// # Safety
///
/// `player` must be NULL or a live player. `out` must be NULL or valid for
/// writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_artwork(
    player: *mut NowPlayingPlayer,
    out: *mut *mut NowPlayingArtwork,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let player = unsafe { handle(player, "player") }?;
        let out = required(out, "out")?;
        if let Some(artwork) = player.player.artwork()? {
            *out = types::artwork(artwork).ok_or_else(|| Failure {
                code: NOWPLAYING_ERR_ARTWORK,
                message: "the artwork has a kind that the C API does not know".to_owned(),
            })?;
        }
        Ok(NOWPLAYING_OK)
    })
}

/// Frees an artwork, with its data.
///
/// # Safety
///
/// `artwork` must be NULL, or an artwork that is not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_artwork_free(artwork: *mut NowPlayingArtwork) {
    guard((), || unsafe { types::free_artwork(artwork) })
}

/// # Safety
///
/// `player` must be NULL or a live player.
unsafe fn command(
    player: *mut NowPlayingPlayer,
    f: impl FnOnce(&Player) -> nowplaying_rs::Result<()>,
) -> NowPlayingResult {
    call(|| {
        let player = unsafe { handle(player, "player") }?;
        f(&player.player)?;
        Ok(NOWPLAYING_OK)
    })
}

/// Starts playback.
///
/// The command functions return `NOWPLAYING_ERR_REJECTED` when the player
/// does not accept the command. The capabilities of the status tell which
/// commands the player accepts now.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_play(player: *mut NowPlayingPlayer) -> NowPlayingResult {
    unsafe { command(player, Player::play) }
}

/// Pauses playback.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_pause(
    player: *mut NowPlayingPlayer,
) -> NowPlayingResult {
    unsafe { command(player, Player::pause) }
}

/// Pauses playback when the player plays, else starts it.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_toggle(
    player: *mut NowPlayingPlayer,
) -> NowPlayingResult {
    unsafe { command(player, Player::toggle) }
}

/// Stops playback.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_stop(player: *mut NowPlayingPlayer) -> NowPlayingResult {
    unsafe { command(player, Player::stop) }
}

/// Goes to the next track.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_next(player: *mut NowPlayingPlayer) -> NowPlayingResult {
    unsafe { command(player, Player::next) }
}

/// Goes to the previous track.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_previous(
    player: *mut NowPlayingPlayer,
) -> NowPlayingResult {
    unsafe { command(player, Player::previous) }
}

/// Moves playback to an absolute position from the start of the track, in
/// microseconds.
///
/// # Safety
///
/// `player` must be NULL or a live player.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_player_set_position(
    player: *mut NowPlayingPlayer,
    position_us: u64,
) -> NowPlayingResult {
    unsafe {
        command(player, |p| {
            p.set_position(Duration::from_micros(position_us))
        })
    }
}

/// Waits for the next event of a watch.
///
/// `timeout_ms` is the longest time to wait, in milliseconds. A negative
/// value waits without a limit, and 0 does not wait.
///
/// - `NOWPLAYING_OK`: `*out` is the event. Free it with
///   `nowplaying_event_free`.
/// - `NOWPLAYING_TIMEOUT`: no event came in time, and `*out` is NULL.
/// - `NOWPLAYING_DONE`: the listener stopped, and `*out` is NULL. Later
///   calls also return `NOWPLAYING_DONE`.
/// - A negative value: an error, for example a failed read of one player.
///   The watch goes on, unless a later call returns `NOWPLAYING_DONE`. When
///   the listener stops because of an error, that error comes first.
///
/// # Safety
///
/// `watch` must be NULL or a live watch, and no other thread may use it
/// during the call. `out` must be NULL or valid for writes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_watch_next(
    watch: *mut NowPlayingWatch,
    timeout_ms: i64,
    out: *mut *mut NowPlayingEvent,
) -> NowPlayingResult {
    call(|| {
        let out = unsafe { reset(out, ptr::null_mut()) };
        let watch = &mut required(unsafe { watch.as_mut() }, "watch")?.0;
        let out = required(out, "out")?;
        // A deadline too far away to represent is the same as no limit.
        let deadline = u64::try_from(timeout_ms)
            .ok()
            .and_then(|ms| Instant::now().checked_add(Duration::from_millis(ms)));
        loop {
            let item = match deadline {
                Some(deadline) => {
                    watch.next_timeout(deadline.saturating_duration_since(Instant::now()))
                }
                None => watch.next(),
            };
            match item {
                None if watch.is_finished() => return Ok(NOWPLAYING_DONE),
                None => return Ok(NOWPLAYING_TIMEOUT),
                Some(Err(err)) => return Err(err.into()),
                Some(Ok(event)) => {
                    // An event of a kind that this version does not know is
                    // left out, and the wait goes on.
                    if let Some(event) = types::event(&event) {
                        *out = event;
                        return Ok(NOWPLAYING_OK);
                    }
                }
            }
        }
    })
}

/// Frees an event, with its status.
///
/// # Safety
///
/// `event` must be NULL, or an event that is not freed yet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_event_free(event: *mut NowPlayingEvent) {
    guard((), || unsafe { types::free_event(event) })
}

/// Frees a watch, and stops its listener.
///
/// # Safety
///
/// `watch` must be NULL, or a watch that is not freed yet. No other thread
/// may use it, and no thread may be in `nowplaying_watch_next` with it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn nowplaying_watch_free(watch: *mut NowPlayingWatch) {
    guard((), || unsafe { free(watch) })
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn version_matches_the_package() {
        let version = |s: &str| s.parse::<u32>().unwrap();
        assert_eq!(
            NOWPLAYING_VERSION_MAJOR,
            version(env!("CARGO_PKG_VERSION_MAJOR"))
        );
        assert_eq!(
            NOWPLAYING_VERSION_MINOR,
            version(env!("CARGO_PKG_VERSION_MINOR"))
        );
        assert_eq!(
            NOWPLAYING_VERSION_PATCH,
            version(env!("CARGO_PKG_VERSION_PATCH"))
        );
        let v = unsafe { CStr::from_ptr(nowplaying_version()) };
        assert_eq!(v.to_str().unwrap(), env!("CARGO_PKG_VERSION"));
    }

    fn last_error() -> String {
        let p = nowplaying_last_error();
        assert!(!p.is_null());
        unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned()
    }

    #[test]
    fn null_arguments_are_rejected() {
        // The outputs start as non-NULL, so that the test sees that the
        // functions set them to NULL.
        let mut player: *mut NowPlayingPlayer = ptr::dangling_mut();
        let mut list: *mut *mut NowPlayingPlayer = ptr::dangling_mut();
        let mut len = 9;
        let mut current = true;
        let mut status: *mut NowPlayingStatus = ptr::dangling_mut();
        let mut event: *mut NowPlayingEvent = ptr::dangling_mut();
        let null_client: *mut NowPlayingClient = ptr::null_mut();
        let null_player: *mut NowPlayingPlayer = ptr::null_mut();
        unsafe {
            assert_eq!(
                nowplaying_client_new(ptr::null_mut()),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert_eq!(last_error(), "out is NULL");
            assert_eq!(
                nowplaying_client_players(null_client, &mut list, &mut len),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(list.is_null() && len == 0);
            assert_eq!(last_error(), "client is NULL");
            assert_eq!(
                nowplaying_client_current(null_client, &mut player),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(player.is_null());
            player = ptr::dangling_mut();
            assert_eq!(
                nowplaying_client_find(null_client, c"vlc".as_ptr(), &mut player),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(player.is_null());
            assert_eq!(
                nowplaying_client_is_current(null_client, null_player, &mut current),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(!current);
            assert_eq!(
                nowplaying_player_status(null_player, &mut status),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(status.is_null());
            assert_eq!(
                nowplaying_player_play(null_player),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert_eq!(last_error(), "player is NULL");
            assert_eq!(
                nowplaying_watch_next(ptr::null_mut(), 0, &mut event),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert!(event.is_null());
            assert!(nowplaying_player_id(null_player).is_null());
            assert!(nowplaying_player_app(null_player).is_null());
        }
    }

    #[test]
    fn find_rejects_a_bad_query() {
        // The query is checked before the client, so the client is never
        // read here.
        let client = ptr::dangling_mut::<NowPlayingClient>();
        let mut player: *mut NowPlayingPlayer = ptr::null_mut();
        unsafe {
            assert_eq!(
                nowplaying_client_find(client, ptr::null(), &mut player),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert_eq!(last_error(), "query is NULL");
            assert_eq!(
                nowplaying_client_find(client, c"\xff".as_ptr(), &mut player),
                NOWPLAYING_ERR_INVALID_ARGUMENT
            );
            assert_eq!(last_error(), "query is not valid UTF-8");
        }
    }

    #[test]
    fn free_accepts_null() {
        unsafe {
            nowplaying_client_free(ptr::null_mut());
            nowplaying_players_free(ptr::null_mut(), 3);
            nowplaying_player_free(ptr::null_mut());
            nowplaying_status_free(ptr::null_mut());
            nowplaying_artwork_free(ptr::null_mut());
            nowplaying_event_free(ptr::null_mut());
            nowplaying_watch_free(ptr::null_mut());
        }
    }

    #[test]
    fn header_is_up_to_date() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let config = cbindgen::Config::from_file(dir.join("cbindgen.toml")).unwrap();
        let mut header = Vec::new();
        cbindgen::Builder::new()
            .with_config(config)
            .with_src(dir.join("src/lib.rs"))
            .generate()
            .unwrap()
            .write(&mut header);
        // On Windows, Git can check out the sources and the header with CRLF
        // line ends, and cbindgen copies the CR of the doc comments.
        let header = String::from_utf8(header).unwrap().replace('\r', "");
        let path = dir.join("include/nowplaying.h");
        if std::env::var_os("NOWPLAYING_UPDATE_HEADER").is_some() {
            std::fs::write(&path, header).unwrap();
            return;
        }
        let committed = std::fs::read_to_string(&path)
            .unwrap_or_default()
            .replace('\r', "");
        assert!(
            committed == header,
            "include/nowplaying.h is out of date. Run \
             `NOWPLAYING_UPDATE_HEADER=1 cargo test -p nowplaying-ffi header` to update it."
        );
    }
}
