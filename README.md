# nowplaying

A Rust library and a CLI, `now`, that read and control the media player that
plays now. Each backend uses the native API of its operating system.

| Platform | API | Status |
|---|---|---|
| Windows 10 1809+ | [Global System Media Transport Controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control) | Works |
| macOS 11+ | Private MediaRemote, through [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) | Works |
| Linux and BSD | [MPRIS](https://specifications.freedesktop.org/mpris/latest/) over the D-Bus session bus | Works |

On other platforms, `Client::new` returns `Error::UnsupportedPlatform`.

## CLI

```sh
cargo install nowplaying-cli
```

The package installs the `now` command. To build it from a clone, run
`cargo install --path now`.

```text
now                  show the track of the current player
now status --json    the same, as JSON
now list             list all players (* marks the current one)
now play | pause | toggle | stop | next | prev
now seek 1:30        go to 1:30
now seek +10         go 10 seconds forward (-10 goes back)
now -p spotify next  use the player whose id contains "spotify"
now artwork -o cover.jpg   save the artwork of the track
now artwork > cover.jpg    the same, through a pipe
now artwork -o '{artist} - {album}.{ext}'   name the file from the track
now artwork --info   print the type and the size of the artwork
now watch            print a line for each change, until Ctrl-C
now watch --json     the same, one JSON object for each line
```

Without `--player`, `now` uses the current player (see the platform notes).
Positions and durations in the JSON output are in seconds. `repeat` is
`off`, `track` or `list`, `media_type` is `audio`, `video` or `image`, and
`rate` is the playback speed, where 1 is normal speed. `track_count` is the
number of tracks on the album. A value that the player does not give is
`null`, and `genres` and `composers` are empty lists. `rate` is also `null`
when the player gives 0, which some players do while they are paused.

`now watch` prints a `changed` line for each player and a `current` line
first. Then it prints a line when a player changes, closes, or becomes the
current player. A track that plays normally prints nothing. With `--json`,
each line is an object with an `event` field: `changed` has the fields of
`now status --json` without `app`, and `removed` and `current` have an `id`
(`null` when there is no current player). With `-p`, `now watch` prints only
the lines of the player that the query selects when the line arrives.

`now artwork` writes the image to the file of `-o`, or to stdout when stdout
is not a terminal. On a terminal, it refuses to write image data unless you
give `-o -`. When the player gives an address that `now` cannot read, it
prints the address on a terminal, and fails otherwise.

`-o` takes a template. `{title}`, `{artist}`, `{album}` and `{id}` give the
values of the track and the player, and `{ext}` gives the file extension of
the image type, or `bin` when the type is not known. A missing value is
empty, and `{{` and `}}` give braces. In a value, `/` and control characters
become `_`, and on Windows `\ : * ? " < > |` do too. On Windows, a final
`.` or space becomes `_`, and a device name such as `NUL` gets a `_`. When an
empty value changes where the path starts, for example from a relative path
to `/` or to a network path on Windows, `now` fails. With a
template, `now` prints the name of the file that it writes. A name without
braces is used as it is.

`now artwork --info` prints the type and the size of the image, or the
address that the player gives, without the image and without a download.
With `--json`, it prints an object with `mime`, `size` and `url`, and a
value that is not known is `null`.

On Linux and BSD, `now` downloads artwork that a player gives as a web
address. The `http` feature of `now` does the download, and it is on by
default. Downloads use the certificates of the system, follow up to 10
redirects, and must return an image of at most 32 MiB. To build `now`
without downloads, run `cargo install --path now --no-default-features`.

`now` reads the proxy settings only when it downloads, through
[ureq](https://docs.rs/ureq). It uses the first valid address in
`ALL_PROXY`, `HTTPS_PROXY` or `HTTP_PROXY`. For each variable, it reads the
uppercase name first, then the lowercase name. It ignores an address that is
not valid, and it gives no warning. The proxy can be `http` (the default),
`https`, `socks4`, `socks4a`, `socks5`, `socks` (the same as `socks5`) or
`socks5h`. With `socks5h`, the proxy finds the IP address of the host.

`now` connects directly to the hosts in `NO_PROXY` (or `no_proxy`), a list
with commas between the entries. Each redirect gets the same check.

- `localhost`, `127.0.0.1` or `::1` matches only that host.
- `.example.com` and `*.example.com` match the subdomains of `example.com`,
  but not `example.com`.
- `img*` matches the hosts that start with `img`.
- `*` matches all hosts.

`NO_PROXY` does not accept address ranges, such as `10.0.0.0/8`, or ports.

## Library

```sh
cargo add nowplaying-rs
```

The package is `nowplaying-rs`, because `nowplaying` is taken on crates.io.
The code uses the name `nowplaying`.

```rust
let client = nowplaying::Client::new()?;
if let Some(player) = client.current()? {
    let status = player.status()?;
    println!("{:?} ({})", status.metadata.title, status.playback);
    player.toggle()?;
}
```

Run the example with `cargo run -p nowplaying-rs --example status`.

### Events

`Client::watch` returns a `Watch`, an iterator of events. It gives a
`Changed` event for each player and a `Current` event first. Then it gives an
event when a player changes, closes, or becomes the current player. A
position that moves as expected while a track plays gives no event. A drop
of the `Watch` stops it.

```rust
for event in client.watch()? {
    match event? {
        nowplaying::Event::Changed { id, status } => println!("{id}: {}", status.playback),
        nowplaying::Event::Removed { id } => println!("{id} closed"),
        nowplaying::Event::Current(id) => println!("current: {id:?}"),
        _ => {}
    }
}
```

An ordinary error, such as one player that does not answer, does not stop
the events. After a fatal error, such as a lost connection, the iterator
ends. `Watch::next_timeout` waits for an event for a limited time. See
`cargo run -p nowplaying-rs --example watch`.

### Artwork

`Player::artwork` returns `Artwork::Bytes` with the image data and its type,
or `Artwork::Url` with an address that the library cannot read. Windows and
macOS give the image data. MPRIS players give an address: the library reads
local files and `data:` addresses. A local file is an absolute path, or a
`file:` address with no host (`file:/path` or `file:///path`) or with
`localhost`. `Metadata::art_url` shows the address, but not a `data:`
address.

The library reads only the native API of each operating system, and it does
no network I/O. Thus it returns a web address as `Artwork::Url`. To get the
image, download the address with an HTTP client, as `now` does. See
`cargo run -p nowplaying-rs --example artwork -- cover.jpg`.

Just after a track change, some players still give no artwork or the artwork
of the previous track, because they load the image after the title.

## Windows notes

- The current player is the session that Windows selects.
- The player id is the app user model id that Windows reports, for example
  `Spotify.exe`. When an app has more than one session, the later sessions get
  a `#2`, `#3`, ... suffix in the order that Windows lists them.
- Apps report the playback position only now and then. While a player plays,
  the library adds the time since the last report.
- After a seek, some apps report the new position a second or two later.
- A watch keeps the id of a session until the session closes. A new session
  gets the first free id.
- Windows gives the artwork as image data. When an app gives a web address,
  Windows downloads it itself.

## macOS notes

- Since macOS 15.4, only apps that Apple allows can use the private
  MediaRemote framework. `/usr/bin/perl` is one of them. The library runs the
  [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) Perl
  script with `/usr/bin/perl` for each read and each command.
- The library contains the script and the adapter library. `Client::new`
  writes them to a `nowplaying-<hash>` directory in the private cache
  directory of the user (`getconf DARWIN_USER_CACHE_DIR`), when they are not
  there already. The library does not use `$TMPDIR`, because it can be a
  shared directory.
- To build the library, you must have the Xcode command line tools
  (`xcode-select --install`). The build compiles the adapter with
  `xcrun clang`.
- The adapter source is a git submodule in `nowplaying/mediaremote-adapter`.
  Clone the repository with `git clone --recurse-submodules`, or run
  `git submodule update --init` in a clone that you have already.
- The adapter sees and controls only the now playing app that macOS selects.
  Thus there is at most one player, and it is the current player.
- The player id is the bundle identifier of the app, for example
  `com.spotify.client`. A process without a bundle, such as a command line
  tool, uses its process name. An app that plays through a helper process
  uses the id of the app. For example, Safari plays through
  `com.apple.WebKit.GPU`, and its id is `com.apple.Safari`.
- Before each read and each command, the library makes sure that the app is
  still the now playing app (the same process). When another app or no app
  is the now playing app, the library returns an error. The library also
  returns an error when the app starts again. The check and the command
  run in two steps. If the app changes between them, the command goes to the
  new app.
- A watch runs two `/usr/bin/perl` processes: the `stream` process of the
  adapter and a small guard process. The guard stops the adapter if `now`
  dies. The drop of the `Watch` stops both. When the now playing app changes, the watch removes the
  old app and adds the new one.
- The adapter tells only whether the app plays. Thus a stopped app shows as
  `paused`, and the library never reports `stopped`.
- The adapter refuses a command that the app does not support or that it
  disabled, and the library returns `Error::Rejected`. A seek that the app
  does not support also returns `Error::Rejected`.
- The adapter is licensed under the BSD 3-Clause License. See
  `nowplaying/mediaremote-adapter/LICENSE`.

## Linux and BSD notes

- The player id is the MPRIS bus name without `org.mpris.MediaPlayer2.`, for
  example `vlc` or `firefox.instance_1_23`, as `playerctl -l` shows it.
- MPRIS has no current player. The current player is the first one that plays,
  else the first one that is paused, else the first one, in id order.
- A watch uses its own D-Bus connection and a thread. It reads a player again
  when the player sends a signal.
- Players ignore commands that they do not support. The library checks the
  `Can*` properties first and returns `Error::Rejected`.
- A seek uses `SetPosition`. When the player reports no track id, it uses a
  relative `Seek` instead. A seek past the end of the track returns
  `Error::Rejected`, because there `SetPosition` does nothing and `Seek` skips
  to the next track.
- The library has no C dependency. The TLS code of the `http` feature of
  `now` needs a C compiler. To build a Linux binary on Windows, use the musl
  target with the bundled linker, and leave out the `http` feature:

  ```sh
  rustup target add x86_64-unknown-linux-musl
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --target x86_64-unknown-linux-musl --no-default-features
  ```

## License

Apache License 2.0. See [LICENSE](LICENSE). On macOS, the library builds and
embeds mediaremote-adapter, which has the BSD 3-Clause License. See
`nowplaying/mediaremote-adapter/LICENSE`.
