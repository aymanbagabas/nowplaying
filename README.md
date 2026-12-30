<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/logo-dark.svg">
    <img src="assets/logo-light.svg" alt="|&gt;" width="120">
  </picture>
</p>

<h1 align="center">nowplaying</h1>

<p align="center">
  <a href="https://crates.io/crates/nowplaying-cli"><img src="https://img.shields.io/crates/v/nowplaying-cli.svg" alt="Crates.io"></a>
  <a href="https://docs.rs/nowplaying-rs"><img src="https://img.shields.io/docsrs/nowplaying-rs" alt="docs.rs"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue.svg" alt="License: MIT"></a>
</p>

<p align="center">
Now playing, everywhere you code.
</p>

<p align="center">
  <img src="demo/demo.gif" alt="A terminal that runs now, now list, now artwork, now next, now seek, and now watch" width="800">
</p>

`now` is a small command for Windows, macOS, Linux, and the BSDs. It shows
and controls whatever is playing on your computer: Spotify, a YouTube tab, a
podcast app, VLC, anything that reports to the system media controls. Pause
it, skip it, seek it, save its cover art, or watch it change from a script.
The same features are in a Rust library, [`nowplaying-rs`](#library), for
your own programs.

```console
$ now
Bohemian Rhapsody
Queen - A Night at the Opera
playing  2:41 / 5:55  (Spotify.exe)

$ now next
$ now artwork -o '{artist} - {album}.{ext}'
Queen - A Night at the Opera.jpg
```

It speaks the native media API of each system, so there is nothing to set up
and no plugins to install:

| System | API |
|---|---|
| Windows 10 1809+ | [Global System Media Transport Controls](https://learn.microsoft.com/en-us/uwp/api/windows.media.control) |
| macOS 11+ | MediaRemote, through [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) |
| Linux and BSD | [MPRIS](https://specifications.freedesktop.org/mpris/latest/) over D-Bus |

The same engine is a Rust library, [`nowplaying-rs`](#library), if you want to
build your own.

## Install

### Homebrew (macOS, Linux)

```sh
brew install aymanbagabas/tap/nowplaying
```

### WinGet (Windows)

```sh
winget install AymanBagabas.NowPlaying
```

### Scoop (Windows)

```sh
scoop bucket add aymanbagabas https://github.com/aymanbagabas/scoop-bucket
scoop install nowplaying
```

### Cargo

```sh
cargo install nowplaying-cli
```

Or get the prebuilt binary from the GitHub release instead of compiling:

```sh
cargo binstall nowplaying-cli
```

### Debian / Ubuntu

```sh
echo 'deb [trusted=yes] https://repo.aymanbagabas.com/apt/ /' | sudo tee /etc/apt/sources.list.d/aymanbagabas.list
sudo apt update && sudo apt install nowplaying
```

### Fedora / RHEL

```sh
echo '[aymanbagabas]
name=Ayman Bagabas
baseurl=https://repo.aymanbagabas.com/yum/
enabled=1
gpgcheck=0' | sudo tee /etc/yum.repos.d/aymanbagabas.repo
sudo yum install nowplaying
```

### Arch Linux (AUR)

```sh
yay -S nowplaying-bin
```

### Nix (NUR)

From the [Nix User Repositories](https://github.com/nix-community/NUR), install
`nur.repos.aymanbagabas.nowplaying`. Or run it without setting up NUR:

```sh
nix-shell -p '(import (fetchTarball "https://github.com/aymanbagabas/nur/archive/master.tar.gz") {}).nowplaying'
```

### Prebuilt binaries

Download an archive for your system from the
[latest release](https://github.com/aymanbagabas/nowplaying/releases/latest)
and put the `now` binary on your `PATH`. The Linux binaries are static, so
they run on any distribution.

Every method installs a command called `now`.

### From source

```sh
git clone --recurse-submodules https://github.com/aymanbagabas/nowplaying
cd nowplaying
cargo install --path now
```

On macOS, the build compiles a small Objective-C library, so you need the
Xcode command line tools (`xcode-select --install`).

## Use it

```sh
now                    # what's playing, and where
now list               # every player; * marks the current one
now play               # also: pause, toggle, stop, next, prev
now seek 1:30          # jump to 1:30
now seek +10           # 10 seconds forward (-10 goes back)
now shuffle on         # also: off, or toggle (the default)
now repeat list        # also: off, track, or cycle
now -p spotify next    # talk to a specific player
```

Without `-p`, `now` uses the current player. On Windows and macOS, that is the
player that your system shows in its media controls. Linux and BSD have no
current player, so `now` selects one (see
[How it works on each system](#how-it-works-on-each-system)). `-p` takes a full id from `now list`, or any part of
one that matches only one player, so `-p spot` is enough for Spotify.

`now repeat cycle` goes to the next repeat mode: `off`, then `list`, then
`track`, then `off` again. `now shuffle toggle` and `now repeat cycle` need a
player that reports its current mode.

### Scripts and JSON

Add `--json` to `status`, `list`, `watch`, or `artwork --info` to get output
that a script can read:

```console
$ now status --json
{
  "player": "Spotify.exe",
  "app": "Spotify.exe",
  "status": "playing",
  "title": "Bohemian Rhapsody",
  "artist": "Queen",
  "album": "A Night at the Opera",
  ...
  "position": 161.2,
  "duration": 355.0,
  ...
}
```

A few things to know about the fields:

- Positions and durations are in seconds.
- `status` is `playing`, `paused`, `stopped`, or `unknown`.
- `repeat` is `off`, `track`, or `list`. `media_type` is `audio`, `video`, or
  `image`.
- `rate` is the playback speed, where 1 is normal. Some players report 0 while
  they are paused; `now` shows that as `null`.
- Anything the player doesn't report is `null`, and `genres` and `composers`
  are empty lists.
- `capabilities` tells you which commands the player accepts right now,
  including `shuffle` and `repeat`.

### Watch for changes

`now watch` prints a line every time a player changes, so your status bar or
script doesn't have to poll:

```console
$ now watch
changed  Spotify.exe  playing  Bohemian Rhapsody – Queen
current  Spotify.exe
changed  Spotify.exe  playing  Don't Stop Me Now – Queen
changed  Spotify.exe  paused  Don't Stop Me Now – Queen
removed  Spotify.exe
current  none
```

It starts with one `changed` line for each player and a `current` line, then
prints a line when a player changes, goes away, or becomes the current one. A
track that simply keeps playing prints nothing, but a seek does.

With `--json`, each line is an object with an `event` field. `changed` has
the same fields as `now status --json` (without `app`), and `removed` and
`current` have an `id` (`null` when there is no current player). With `-p`, only the
lines of the matching player are printed.

On Linux, macOS, and BSD, `now watch | head -1` and similar pipes exit as
soon as the reader is done. On Windows, `now` notices at the next line.

### Cover art

```sh
now artwork -o cover.jpg                    # save it
now artwork > cover.jpg                     # same thing, through a pipe
now artwork -o '{artist} - {album}.{ext}'   # name it after the track
now artwork --info                          # type and size, or the address
```

`-o` takes a plain file name or a template. A template can use `{title}`,
`{artist}`, `{album}`, `{id}` (the player), and `{ext}`, the right extension
for the image (`bin` when the type is unknown). Use `{{` and `}}` for literal
braces. With a template, `now` prints the name of the file it wrote.

Values from the track are made safe for a file name: `/` and control
characters become `_`, and on Windows so do `\ : * ? " < > |` and a trailing
dot or space. On Windows, a device name like `NUL` also gets a `_` added
(`NUL_`). A missing value is empty, but `now`
refuses a name where an empty value changes where the path starts, such as
`{album}/cover.jpg` turning into `/cover.jpg`.

`now` won't print image data to your terminal. Give it `-o -` if you really
mean it. When a player only offers an address that `now` can't read, `now artwork`
prints the address on a terminal. With `-o` or in a pipe, it fails.

<details>
<summary>Artwork downloads and proxies (Linux and BSD)</summary>

Some MPRIS players give their artwork as a web address, so on Linux and BSD
`now` downloads it. Downloads use the system certificates, follow up to 10
redirects, and must return an image of at most 32 MiB. To build `now` without
downloads, use `cargo install nowplaying-cli --no-default-features`.

`now` reads proxy settings only when it downloads, through
[ureq](https://docs.rs/ureq):

- It uses the first valid address in `ALL_PROXY`, `HTTPS_PROXY`, or
  `HTTP_PROXY`, uppercase name first. An address that isn't valid is skipped
  silently.
- The proxy can be `http` (the default), `https`, `socks4`, `socks4a`,
  `socks5`, `socks` (same as `socks5`), or `socks5h`, where the proxy resolves
  the host name.
- `NO_PROXY` (or `no_proxy`) lists hosts to reach directly, separated by
  commas. `localhost`, `127.0.0.1`, or `::1` matches only that host;
  `.example.com` and `*.example.com` match subdomains but not `example.com`
  itself; `img*` matches hosts that start with `img`; and `*` matches
  everything. Address ranges like `10.0.0.0/8` and ports are not supported.
  Every redirect is checked again.

</details>

## Library

```sh
cargo add nowplaying-rs
```

The package is `nowplaying-rs` because `nowplaying` was taken on crates.io,
but in code it's just `nowplaying`:

```rust
let client = nowplaying::Client::new()?;
if let Some(player) = client.current()? {
    let status = player.status()?;
    println!("{:?} ({})", status.metadata.title, status.playback);
    player.toggle()?;
}
```

`Player::set_shuffle` and `Player::set_repeat` change the modes, and
`status.capabilities` tells you whether the player accepts them:

```rust
use nowplaying::Repeat;

if status.capabilities.shuffle {
    player.set_shuffle(true)?;
}
if status.capabilities.repeat {
    player.set_repeat(Repeat::List)?;
}
```

`Client::watch` gives you the same events as `now watch`, as an iterator:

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

A player that stops answering gives an error and the stream goes on; a lost
connection gives an error and ends it. `Watch::next_timeout` waits for a
limited time, and dropping the `Watch` stops everything.

`Player::artwork` returns `Artwork::Bytes` with the image and its type, or
`Artwork::Url` with an address. The library reads local files and `data:`
addresses itself, but it never touches the network: download web addresses
with your own HTTP client, as `now` does. Right after a track change, some
players still give no artwork or the previous track's artwork for a moment.

There are runnable examples in [`nowplaying/examples`](nowplaying/examples):

```sh
cargo run -p nowplaying-rs --example status
cargo run -p nowplaying-rs --example watch
cargo run -p nowplaying-rs --example artwork -- cover.jpg
cargo run -p nowplaying-rs --example shuffle_repeat -- on list
```

The full API is on [docs.rs](https://docs.rs/nowplaying-rs).

### C and other languages

The library has a C API too, in [`nowplaying-ffi`](nowplaying-ffi). Build it
from source and you get `libnowplaying`, shared and static, and a header,
`nowplaying.h`. Use it from C, C++, Go, Python, Swift, or anything else that
can call C:

```sh
cargo build --release -p nowplaying-ffi
```

See [nowplaying-ffi/README.md](nowplaying-ffi/README.md) to link it and run
the example.

## How it works on each system

<details>
<summary>Windows</summary>

- The current player is the session that Windows picks for its media flyout.
- A player's id is the app id that Windows reports, such as `Spotify.exe`.
  When one app has several sessions, the later ones get `#2`, `#3`, and so on.
  A watch keeps each session's id until it closes; a new session gets the
  first free id.
- Apps report their position only now and then, so while a track plays the
  library adds the time since the last report. After a seek, some apps take a
  second or two to report the new position.
- Windows gives artwork as image data, and downloads web addresses itself.

</details>

<details>
<summary>macOS</summary>

- Since macOS 15.4, only apps that Apple allows can use the private
  MediaRemote framework, and `/usr/bin/perl` is one of them. So the library
  runs the [mediaremote-adapter](https://github.com/ungive/mediaremote-adapter)
  Perl script with `/usr/bin/perl` for each read and command.
- The script and its helper library are built into `nowplaying`. The first
  time it runs, it writes them to a `nowplaying-<hash>` folder in your private
  cache directory (`getconf DARWIN_USER_CACHE_DIR`), never to a shared
  `$TMPDIR`.
- Every app that shares what it plays is a player, one for each process. The
  current player is the app that macOS considers "now playing", the one in
  Control Center.
- A player's id is the app's bundle id, such as `com.spotify.client`. Apps
  that play through a helper process get the id of the app: Safari plays
  through `com.apple.WebKit.GPU` but shows up as `com.apple.Safari`. A process
  without a bundle uses its name, and it cannot be read. A second process of
  the same app gets `#2`, such as `com.apple.Safari#2`.
- Only the now playing app accepts commands. A command to another player
  returns `Error::Rejected`, and its `capabilities` are all `false`. The
  check and the command are two steps, so an app switch in between sends the
  command to the new app.
- `now watch` and `Client::watch` report only the now playing app, and the
  handoff to the next app is best effort. When the app quits, the watch
  reports the next one, but it can miss the exit of a process without a
  bundle. When another app takes over, the watch can stay silent. `now list`
  always marks the now playing app with `*`.
- A watch runs two small `/usr/bin/perl` processes: the adapter's stream and a
  guard that stops it if your program dies. Dropping the `Watch` stops both.
- macOS only says whether an app is playing, so a stopped app shows as
  `paused`.
- Commands that the app doesn't support or has turned off return
  `Error::Rejected`.
- Shuffle on means track shuffle. An app that shuffles albums also shows as
  shuffle on.

</details>

<details>
<summary>Linux and BSD</summary>

- A player's id is its MPRIS bus name without `org.mpris.MediaPlayer2.`, such
  as `vlc` or `firefox.instance_1_23`, the same as `playerctl -l` shows.
- MPRIS has no idea of a current player, so `now` picks the first one that is
  playing, then the first one that is paused, then the first one, in id order.
- A watch uses its own D-Bus connection and thread, and reads a player again
  when it sends a signal.
- The library checks a player's `Can*` properties before each command and
  returns `Error::Rejected` instead of letting the player ignore it.
- Shuffle and repeat set the `Shuffle` and `LoopStatus` properties. Both are
  optional in MPRIS, so a player that doesn't report one can't set it.
- Seeking uses `SetPosition`, or a relative `Seek` when the player reports no
  track id. A seek past the end of the track is rejected, because players
  handle it in different ways.
- The library has no C dependencies. The TLS code behind artwork downloads in
  `now` does, so to cross-build a Linux binary without a C toolchain, leave
  out downloads:

  ```sh
  rustup target add x86_64-unknown-linux-musl
  CARGO_TARGET_X86_64_UNKNOWN_LINUX_MUSL_LINKER=rust-lld cargo build --target x86_64-unknown-linux-musl --no-default-features
  ```

</details>

## Changelog

See [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE). On macOS, the library builds and embeds
[mediaremote-adapter](https://github.com/ungive/mediaremote-adapter), which is
under the BSD 3-Clause License; see
[its license](https://github.com/ungive/mediaremote-adapter/blob/9e9dcbe4f05e322a35e818c256b3e960c3a74f28/LICENSE).
