# Changelog

All notable changes to this project are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project
uses [Semantic Versioning](https://semver.org/).

## [0.1.1] - 2026-12-29

### Added

- Windows arm64 binaries: a release archive, the Scoop and WinGet
  manifests, and cargo-binstall support.
- The `|>` logo at the start of `now --help`.

### Changed

- `now --version` prints `now 0.1.1`. It printed the package name,
  `nowplaying-cli`, before.

## [0.1.0] - 2026-12-29

The first release of the Rust rewrite.

### Added

- A library, `nowplaying-rs`, that reads and controls media players with the
  native API of each platform: GSMTC on Windows, MediaRemote on macOS, and
  MPRIS on Linux and the BSDs.
- Playback state, position, rate, shuffle, repeat, and capabilities for each
  player.
- Track metadata: title, artist, album, album artist, track number and count,
  duration, genres, composers, media type, and artwork.
- Play, pause, toggle, stop, next, previous, and seek commands.
- `Client::watch`, a stream of events when a player changes, goes away, or
  becomes the current player.
- `now`, a CLI with `status`, `list`, `watch`, playback commands, `seek`, and
  `artwork`, with JSON output for scripts.
- `now artwork -o TEMPLATE` names the file from the track, for example
  `'{artist} - {album}.{ext}'`, and `now artwork --info` prints the image type
  and size.
- Artwork downloads for MPRIS players that give a web address, with the proxy
  settings of the environment.

[0.1.1]: https://github.com/aymanbagabas/nowplaying/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/aymanbagabas/nowplaying/releases/tag/v0.1.0
