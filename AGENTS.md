# AGENTS.md

Instructions for coding agents that work on this repository.

## Project

A Rust workspace with three packages:

| Directory | Package | What it is |
|---|---|---|
| `nowplaying/` | `nowplaying-rs` (lib name `nowplaying`) | The library that reads and controls media players. |
| `now/` | `nowplaying-cli` (binary `now`) | The CLI. |
| `nowplaying-ffi/` | `nowplaying-ffi` (lib name `nowplaying`) | The C API: `libnowplaying` and `include/nowplaying.h`. |

The library has one backend for each platform, chosen at compile time:

- `nowplaying/src/windows.rs`: Windows, through GSMTC (the `windows` crate).
- `nowplaying/src/mpris.rs`: Linux and the BSDs, through MPRIS over D-Bus
  (`zbus`). `nowplaying/build.rs` sets the `mpris` cfg for these targets.
- `nowplaying/src/macos.rs`: macOS, through the private MediaRemote framework.
  It runs the `mediaremote-adapter` Perl script with `/usr/bin/perl`.
  `build.rs` compiles the adapter's Objective-C sources with `xcrun clang`,
  and the library embeds the result.
- `nowplaying/src/unsupported.rs`: every other target. `Client::new` returns
  `Error::UnsupportedPlatform`.

Shared code is in `nowplaying/src/lib.rs` (the public API) and
`nowplaying/src/watch.rs` (event ids and change detection for
`Client::watch`). The public API is the same on every platform.

The CLI downloads web artwork on Linux and the BSDs only, in `now/src/http.rs`,
behind the default `http` feature. The library does no network I/O.

`nowplaying/mediaremote-adapter` is a git submodule. Run
`git submodule update --init` before you build. It points at the
`aymanbagabas/list` branch of the fork
[aymanbagabas/mediaremote-adapter](https://github.com/aymanbagabas/mediaremote-adapter),
because the macOS backend needs the `list` command of
[ungive/mediaremote-adapter#52](https://github.com/ungive/mediaremote-adapter/pull/52).
When that pull request merges, point the submodule back at
`ungive/mediaremote-adapter` in `.gitmodules`. After the URL changes, run
`git submodule sync` in each clone.

`nowplaying-ffi` has its own version, which is the version of the C API, and
it is not published (`publish = false`). Its dependency on `nowplaying-rs` is
renamed to `nowplaying_rs`, because both libs are named `nowplaying`. For the
same reason, its lib has `doc = false`: rustdoc would write to the directory
of the `nowplaying-rs` docs. cbindgen makes `include/nowplaying.h` from the
crate, with `nowplaying-ffi/cbindgen.toml`. The test `header_is_up_to_date`
fails when the committed header is old. After you change the C API, run:

```sh
NOWPLAYING_UPDATE_HEADER=1 cargo test -p nowplaying-ffi header
```

When you change the version of `nowplaying-ffi`, also change
`NOWPLAYING_VERSION_*` in `nowplaying-ffi/src/lib.rs`. A test checks them.

## Build and test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace --all-targets --no-default-features -- -D warnings
cargo test --workspace
RUSTDOCFLAGS='-D warnings' cargo doc --workspace --no-deps
```

Check the other platforms with cross-target clippy. Install the targets with
`rustup target add` first:

```sh
cargo clippy -p nowplaying-rs --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy -p nowplaying-cli --all-targets --target x86_64-pc-windows-gnu -- -D warnings
cargo clippy -p nowplaying-rs --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy -p nowplaying-cli --all-targets --no-default-features --target x86_64-unknown-linux-gnu -- -D warnings
cargo clippy -p nowplaying-ffi --all-targets --target x86_64-pc-windows-msvc -- -D warnings
cargo clippy -p nowplaying-ffi --all-targets --target x86_64-unknown-linux-gnu -- -D warnings
cargo check -p nowplaying-rs --all-targets --target x86_64-unknown-freebsd
cargo clippy -p nowplaying-rs --all-targets --target x86_64-unknown-illumos -- -D warnings
```

- The `http` feature pulls in `aws-lc-sys`, which needs a C cross compiler.
  That is why the Linux and BSD checks of the CLI use
  `--no-default-features`. Test `http` on a real Linux machine.
- The macOS backend builds only on macOS, because it needs `xcrun`.
- The minimum Rust version is 1.89 (`rust-version` in `Cargo.toml`), because
  `zbus` needs it. Check with `cargo +1.89 check --workspace --all-targets`.
- CI (`.github/workflows/ci.yml`) runs fmt, clippy, and the tests on Linux,
  macOS, and Windows, and builds `nowplaying-ffi/examples/status.c` there. It
  checks FreeBSD and NetBSD, and builds the docs of `nowplaying-rs`. Run the
  MSRV, illumos, and other cross-target checks yourself.

## Live tests

The commands of `now` and `Player` control real media players.

- Never send a playback command (`play`, `pause`, `toggle`, `stop`, `next`,
  `prev`, `seek`, `shuffle`, `repeat`) to a player that a person uses.
  Without `-p`, `now` sends the command to the current player, which can be
  the user's browser or music app. The same rule applies to the command
  functions of the C API, such as `nowplaying_player_play`.
- Start a test player first, and always address it with `-p <id>`. On Linux,
  a small Python or `zbus` program that owns an `org.mpris.MediaPlayer2.*`
  name works. On macOS, a small app that sets `MPNowPlayingInfoCenter` and
  `MPRemoteCommandCenter` works.
- Read-only commands (`now`, `now list`, `now status --json`,
  `now artwork --info`, `now watch`) are safe.
- Windows GSMTC does not work over SSH (error `0x80070424`). Test the Windows
  backend in a desktop session.

## Conventions

- Commits use [Conventional Commits](https://www.conventionalcommits.org/),
  with a scope when one fits: `feat(cli): ...`, `fix(macos): ...`,
  `fix(mpris): ...`, `fix(windows): ...`, `docs: ...`, `build: ...`,
  `ci: ...`. The subject is lowercase and has no final period. The changelog
  is made from these messages.
- Sign off every commit (`git commit -s`).
- Make one logical change in each commit.
- Write American English in code, comments, and docs.
- Add a comment only where the code needs an explanation. Explain why, not
  what.
- A new feature is complete only when a user can see it: update `README.md`
  and, where it fits, an example in `nowplaying/examples/`.
- Mark public enums and structs that can grow as `#[non_exhaustive]`.
- Do not add a dependency for something small that the code can do.

## Docs

- `README.md` is for people who use `now` or the library. Keep it friendly
  and short. Put platform details in its collapsible sections.
- `CHANGELOG.md` follows [Keep a Changelog](https://keepachangelog.com/).
- Rustdoc on public items must stay true for every backend.

## Releases

GoReleaser builds and publishes the CLI. The config is `.goreleaser.yaml`,
and `.github/workflows/release.yml` runs it when a `v*` tag is pushed.

1. Set the new version in `[workspace.package]` of `Cargo.toml`, and in the
   `version` of the `nowplaying` dependency in `now/Cargo.toml`. Then run
   `cargo update --workspace` to update `Cargo.lock`. The release builds use
   `--locked`, so they fail when `Cargo.lock` is old.
2. Update `CHANGELOG.md` with
   [git-cliff](https://git-cliff.org/), which reads `cliff.toml`:

   ```sh
   git cliff --unreleased --tag vX.Y.Z --prepend CHANGELOG.md
   ```

   `--prepend` does not write the links at the end of the file. Add
   `[X.Y.Z]: https://github.com/aymanbagabas/nowplaying/compare/vPREV...vX.Y.Z`
   above the other links. Edit the new entries so that a person can read
   them.

   For the first release, 0.1.0, do not run git-cliff: no tag exists yet, so
   it would also list the commits of the old Go code. Rename `[Unreleased]`
   to `[0.1.0] - YYYY-MM-DD` and point its link to the release tag.
3. Commit `Cargo.toml`, `now/Cargo.toml`, `Cargo.lock`, and `CHANGELOG.md`
   with `chore(release): X.Y.Z`, then tag and push:

   ```sh
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   ```

The workflow builds the binaries on a macOS runner. It publishes the GitHub
release, the Homebrew formula, the Scoop manifest, the Nix package, the AUR
package, and the Linux packages. It pushes the WinGet manifest to the
`nowplaying-X.Y.Z` branch of the `aymanbagabas/winget-pkgs` fork. Open the
pull request to `microsoft/winget-pkgs` from that branch by hand, because
the Microsoft enterprise rejects the long-lived token that CI uses.

The release notes are the `[X.Y.Z]` section of `CHANGELOG.md`, and the
workflow stops when that section is missing. Then the workflow publishes
`nowplaying-rs` and `nowplaying-cli` to crates.io, and skips a version that is
there already. To publish to crates.io again, run the workflow by hand with
the tag.

Two steps of the first release must be done by hand:

- crates.io trusted publishing works only after the first version of each
  crate is published. Before you push the first tag, publish
  `nowplaying-rs`, then `nowplaying-cli`, with a token. The crates job then
  skips both crates. Then add the trusted publisher of each crate on
  crates.io: the `aymanbagabas/nowplaying` repo and `release.yml`.
- GoReleaser writes `pkgs/nowplaying/default.nix` in the
  `aymanbagabas/nur` repo, but the top-level `default.nix` there lists each
  package by name. After the first release, add
  `nowplaying = pkgs.callPackage ./pkgs/nowplaying { };` to it, or the NUR
  install in the README does not work.

To test the GoReleaser config without a release, run:

```sh
goreleaser release --snapshot --clean --skip=before
```
