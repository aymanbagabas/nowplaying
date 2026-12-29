# nowplaying-ffi

A C API for [`nowplaying-rs`](../nowplaying). Use it to read and control media
players from C, C++, or any language that can call C functions, such as Go
(cgo), Python (ctypes or cffi), Swift, or C#.

The header is [`include/nowplaying.h`](include/nowplaying.h). Read the
comment at the top of the header first. It gives the rules for errors,
memory, strings, and threads.

The C API has its own version, which is not the version of `nowplaying-rs`.
`NOWPLAYING_VERSION_MAJOR`, `NOWPLAYING_VERSION_MINOR`, and
`NOWPLAYING_VERSION_PATCH` in the header give it, and `nowplaying_version()`
gives it at run time.

## Build

Run this command in the root of the repository:

```sh
cargo build --release -p nowplaying-ffi
```

The libraries are in `target/release`:

| System | Shared library | Static library |
|---|---|---|
| Linux and BSD | `libnowplaying.so` | `libnowplaying.a` |
| macOS | `libnowplaying.dylib` | `libnowplaying.a` |
| Windows (MSVC) | `nowplaying.dll`, import library `nowplaying.dll.lib` | `nowplaying.lib` |

On macOS, the build needs the Xcode command line tools
(`xcode-select --install`).

## Use it

```c
#include <stdio.h>
#include "nowplaying.h"

int main(void) {
  NowPlayingClient *client = NULL;
  NowPlayingPlayer *player = NULL;
  NowPlayingStatus *status = NULL;

  if (nowplaying_client_new(&client) != NOWPLAYING_OK ||
      nowplaying_client_current(client, &player) != NOWPLAYING_OK ||
      player == NULL ||
      nowplaying_player_status(player, &status) != NOWPLAYING_OK) {
    const char *error = nowplaying_last_error();
    fprintf(stderr, "%s\n", error ? error : "no player");
  } else {
    printf("%s: %s\n", nowplaying_player_id(player),
           status->metadata->title ? status->metadata->title : "-");
  }

  nowplaying_status_free(status);
  nowplaying_player_free(player);
  nowplaying_client_free(client);
  return 0;
}
```

- A function that can fail returns a `NowPlayingResult`. `NOWPLAYING_OK` is
  0, and an error is negative. Then `nowplaying_last_error()` gives a
  message.
- The library allocates each object and struct that it gives you. Free each
  one with its `nowplaying_*_free` function. The free functions accept NULL.
- `nowplaying_client_watch` and `nowplaying_watch_next` give the events of
  `now watch`.

## Example

[`examples/status.c`](examples/status.c) prints the current player and its
track. It only reads. It does not send a command to the player.

Build the library first, then run these commands in the root of the
repository.

### Linux and BSD

```sh
cc -I nowplaying-ffi/include nowplaying-ffi/examples/status.c \
  -L target/release -lnowplaying -o status
LD_LIBRARY_PATH=target/release ./status
```

### macOS

```sh
cc -I nowplaying-ffi/include nowplaying-ffi/examples/status.c \
  -L target/release -lnowplaying -o status
./status
```

The program finds the library at the path where cargo wrote it. If you move
the library, set `DYLD_LIBRARY_PATH`, or change its install name with
`install_name_tool -id`.

### Windows

Use a Developer Command Prompt for Visual Studio:

```bat
cl /I nowplaying-ffi\include nowplaying-ffi\examples\status.c /Fe:status.exe /link target\release\nowplaying.dll.lib
copy target\release\nowplaying.dll .
status.exe
```

The output is similar to this:

```text
nowplaying 0.1.0
id:           com.spotify.client
app:          com.spotify.client
playback:     playing
title:        Bohemian Rhapsody
artist:       Queen
album:        A Night at the Opera
position:     2:41
duration:     5:55
capabilities: play pause toggle stop next previous seek
```

## Link the static library

A static library needs the system libraries of the Rust standard library and
of `nowplaying-rs`. To get the list for your Rust version and target, run:

```sh
cargo rustc --release -p nowplaying-ffi --crate-type staticlib -- --print native-static-libs
```

Then give the static library and the list to the linker. With Rust 1.98, the
list is:

| Target | Libraries |
|---|---|
| macOS | `-liconv -lSystem -lc -lm` |
| Linux (glibc) | `-lgcc_s -lutil -lrt -lpthread -lm -ldl -lc` |
| Windows (MSVC) | `kernel32.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib /defaultlib:msvcrt` |

Rust 1.101 adds `synchronization.lib` on Windows. On macOS, the compiler
driver adds these libraries already, and no framework is necessary:

```sh
cc -I nowplaying-ffi/include nowplaying-ffi/examples/status.c \
  target/release/libnowplaying.a -o status
```

On Windows, the list has `/defaultlib:msvcrt`, so compile with `/MD`:

```bat
cl /MD /I nowplaying-ffi\include nowplaying-ffi\examples\status.c /Fe:status.exe /link target\release\nowplaying.lib kernel32.lib ntdll.lib userenv.lib ws2_32.lib dbghelp.lib synchronization.lib
```

## Update the header

cbindgen makes the header from the Rust code, with
[`cbindgen.toml`](cbindgen.toml). A test fails when the committed header is
old. After you change the API, run this command to write the header again:

```sh
NOWPLAYING_UPDATE_HEADER=1 cargo test -p nowplaying-ffi header
```
