# nowplaying

A Rust library and a CLI, `now`, that read and control the media player that
plays now. Each backend uses the native API of its operating system.

| Platform | API | Status |
|---|---|---|
| Windows 10 1809+ | [Global System Media Transport Controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control) | Works |
| macOS | Private MediaRemote, through [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) | Planned |
| Linux and BSD | [MPRIS](https://specifications.freedesktop.org/mpris/latest/) over the D-Bus session bus | Works |

On other platforms, `Client::new` returns `Error::UnsupportedPlatform`.

## CLI

```sh
cargo install --path now
```

```text
now                  show the track of the current player
now status --json    the same, as JSON
now list             list all players (* marks the current one)
now play | pause | toggle | stop | next | prev
now seek 1:30        go to 1:30
now seek +10         go 10 seconds forward (-10 goes back)
now -p spotify next  use the player whose id contains "spotify"
```

Without `--player`, `now` uses the current player (see the platform notes).
Positions and durations in the JSON output are in seconds.

## Library

```rust
let client = nowplaying::Client::new()?;
if let Some(player) = client.current()? {
    let status = player.status()?;
    println!("{:?} ({})", status.metadata.title, status.playback);
    player.toggle()?;
}
```

Run the example with `cargo run -p nowplaying --example status`.

## Windows notes

- The current player is the session that Windows selects.
- The player id is the app user model id that Windows reports, for example
  `Spotify.exe`. When an app has more than one session, the later sessions get
  a `#2`, `#3`, ... suffix in the order that Windows lists them.
- Apps report the playback position only now and then. While a player plays,
  the library adds the time since the last report.
- After a seek, some apps report the new position a second or two later.

## Linux and BSD notes

- The player id is the MPRIS bus name without `org.mpris.MediaPlayer2.`, for
  example `vlc` or `firefox.instance_1_23`, as `playerctl -l` shows it.
- MPRIS has no current player. The current player is the first one that plays,
  else the first one that is paused, else the first one, in id order.
- Players ignore commands that they do not support. The library checks the
  `Can*` properties first and returns `Error::Rejected`.
- A seek uses `SetPosition`. When the player reports no track id, it uses a
  relative `Seek` instead. A seek past the end of the track returns
  `Error::Rejected`, because there `SetPosition` does nothing and `Seek` skips
  to the next track.
- The library has no C dependency. To build a Linux binary on Windows, use the
  musl target with the bundled linker:

  ```sh
  rustup target add x86_64-unknown-linux-musl
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --target x86_64-unknown-linux-musl
  ```
