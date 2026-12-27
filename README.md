# nowplaying

A Rust library and a CLI, `now`, that read and control the media player that
plays now. Each backend uses the native API of its operating system.

| Platform | API | Status |
|---|---|---|
| Windows 10 1809+ | [Global System Media Transport Controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control) | Works |
| macOS | Private MediaRemote, through [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) | Planned |
| Linux and BSD | [MPRIS](https://specifications.freedesktop.org/mpris/latest/) over D-Bus | Planned |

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

Without `--player`, `now` uses the player that the operating system selects.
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

- The player id is the app user model id that Windows reports, for example
  `Spotify.exe`. When an app has more than one session, the later sessions get
  a `#2`, `#3`, ... suffix in the order that Windows lists them.
- Apps report the playback position only now and then. While a player plays,
  the library adds the time since the last report.
- After a seek, some apps report the new position a second or two later.
