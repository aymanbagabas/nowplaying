//! Result codes, the last error message, and the guard that every exported
//! function runs its body in.

use std::any::Any;
use std::cell::RefCell;
use std::ffi::{CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use nowplaying_rs::Error;

use crate::types::c_string;

/// The result of a function that can fail.
///
/// `NOWPLAYING_OK` (0) and the other values that are not negative are
/// success. A negative value is an error. Then `nowplaying_last_error`
/// gives a message. Later versions can add codes, so treat an unknown
/// negative value as an error and an unknown positive value as success.
pub type NowPlayingResult = i32;

/// The function succeeded.
pub const NOWPLAYING_OK: NowPlayingResult = 0;
/// No event came before the timeout of `nowplaying_watch_next`.
pub const NOWPLAYING_TIMEOUT: NowPlayingResult = 1;
/// The watch stopped. Later calls of `nowplaying_watch_next` also return
/// this value.
pub const NOWPLAYING_DONE: NowPlayingResult = 2;
/// No player matches the query.
pub const NOWPLAYING_ERR_NOT_FOUND: NowPlayingResult = -1;
/// More than one player matches the query. The message of
/// `nowplaying_last_error` gives the identifiers that match.
pub const NOWPLAYING_ERR_AMBIGUOUS: NowPlayingResult = -2;
/// The player refused the command. The capabilities of the status tell
/// which commands the player accepts now.
pub const NOWPLAYING_ERR_REJECTED: NowPlayingResult = -3;
/// This operating system has no backend.
pub const NOWPLAYING_ERR_UNSUPPORTED: NowPlayingResult = -4;
/// The API of the operating system failed.
pub const NOWPLAYING_ERR_PLATFORM: NowPlayingResult = -5;
/// The artwork could not be read.
pub const NOWPLAYING_ERR_ARTWORK: NowPlayingResult = -6;
/// An argument is NULL, or a string is not valid UTF-8.
pub const NOWPLAYING_ERR_INVALID_ARGUMENT: NowPlayingResult = -7;
/// The library panicked. This is a bug in the library.
pub const NOWPLAYING_ERR_PANIC: NowPlayingResult = -8;

thread_local! {
    // The initializer is const already, but clippy says that it is not on
    // targets with OS thread locals, such as illumos.
    #[allow(clippy::missing_const_for_thread_local)]
    static LAST_ERROR: RefCell<Option<CString>> = const { RefCell::new(None) };
}

/// Gives the last error message of this thread. The pointer stays valid
/// until the next call of [`set_last_error`] on this thread.
pub(crate) fn last_error() -> *const c_char {
    LAST_ERROR
        .try_with(|last| last.borrow().as_ref().map_or(ptr::null(), |m| m.as_ptr()))
        .unwrap_or(ptr::null())
}

fn set_last_error(message: Option<&str>) {
    // The slot is gone only while the thread exits.
    let _ = LAST_ERROR.try_with(|last| *last.borrow_mut() = message.map(c_string));
}

/// An error that a function returns as a code and a message.
#[derive(Debug)]
pub(crate) struct Failure {
    pub(crate) code: NowPlayingResult,
    pub(crate) message: String,
}

pub(crate) fn invalid(message: &str) -> Failure {
    Failure {
        code: NOWPLAYING_ERR_INVALID_ARGUMENT,
        message: message.to_owned(),
    }
}

pub(crate) fn code(err: &Error) -> NowPlayingResult {
    match err {
        Error::PlayerNotFound(_) => NOWPLAYING_ERR_NOT_FOUND,
        Error::AmbiguousPlayer { .. } => NOWPLAYING_ERR_AMBIGUOUS,
        Error::Rejected(_) => NOWPLAYING_ERR_REJECTED,
        Error::UnsupportedPlatform => NOWPLAYING_ERR_UNSUPPORTED,
        Error::Platform(_) => NOWPLAYING_ERR_PLATFORM,
        Error::Artwork(_) => NOWPLAYING_ERR_ARTWORK,
        _ => NOWPLAYING_ERR_PLATFORM,
    }
}

impl From<Error> for Failure {
    fn from(err: Error) -> Self {
        Failure {
            code: code(&err),
            message: err.to_string(),
        }
    }
}

/// Runs the body of a function that returns a `NowPlayingResult`: it clears
/// the last error, and turns a failure or a panic into a code and a message.
pub(crate) fn call(f: impl FnOnce() -> Result<NowPlayingResult, Failure>) -> NowPlayingResult {
    set_last_error(None);
    let failure = match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(code)) => return code,
        Ok(Err(failure)) => failure,
        Err(payload) => Failure {
            code: NOWPLAYING_ERR_PANIC,
            message: format!("the library panicked: {}", panic_message(&*payload)),
        },
    };
    set_last_error(Some(&failure.message));
    failure.code
}

/// Runs the body of a function that cannot fail. A panic gives `default`.
pub(crate) fn guard<T>(default: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(default)
}

fn panic_message(payload: &(dyn Any + Send)) -> &str {
    if let Some(s) = payload.downcast_ref::<&str>() {
        s
    } else if let Some(s) = payload.downcast_ref::<String>() {
        s
    } else {
        "unknown cause"
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use super::*;

    fn last_error() -> Option<String> {
        let p = super::last_error();
        (!p.is_null()).then(|| unsafe { CStr::from_ptr(p) }.to_str().unwrap().to_owned())
    }

    #[test]
    fn errors_map_to_codes_and_messages() {
        let cases = [
            (
                Error::PlayerNotFound("vlc".into()),
                NOWPLAYING_ERR_NOT_FOUND,
            ),
            (
                Error::AmbiguousPlayer {
                    query: "chr".into(),
                    matches: vec!["chrome".into(), "chromium".into()],
                },
                NOWPLAYING_ERR_AMBIGUOUS,
            ),
            (Error::Rejected("play"), NOWPLAYING_ERR_REJECTED),
            (Error::UnsupportedPlatform, NOWPLAYING_ERR_UNSUPPORTED),
            (Error::Platform("boom".into()), NOWPLAYING_ERR_PLATFORM),
            (Error::Artwork("bad".into()), NOWPLAYING_ERR_ARTWORK),
        ];
        for (err, expected) in cases {
            let message = err.to_string();
            assert_eq!(call(|| Err(err.into())), expected);
            assert_eq!(last_error(), Some(message));
        }
    }

    #[test]
    fn success_clears_the_last_error() {
        call(|| Err(invalid("x is NULL")));
        assert_eq!(last_error().as_deref(), Some("x is NULL"));
        assert_eq!(call(|| Ok(NOWPLAYING_TIMEOUT)), NOWPLAYING_TIMEOUT);
        assert_eq!(last_error(), None);
    }

    #[test]
    fn a_panic_becomes_an_error() {
        assert_eq!(call(|| panic!("oops")), NOWPLAYING_ERR_PANIC);
        assert_eq!(last_error().as_deref(), Some("the library panicked: oops"));
        assert_eq!(guard(7, || panic!("oops")), 7);
    }
}
