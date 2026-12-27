# mediaremote-adapter

These files come from
[mediaremote-adapter](https://github.com/ungive/mediaremote-adapter) v0.9.1,
commit `9e9dcbe4f05e`. That commit is one commit after the `v0.9.1` tag and
changes only `.gitattributes`. The files are not modified.

The license is in [LICENSE](LICENSE) (BSD 3-Clause).

The files are only the parts that the macOS backend needs: the Perl script,
the public header, and the sources of the adapter dylib. `build.rs` compiles
the dylib. `src/test/NowPlayingTest.h` is necessary because the adapter
sources include it. The test client itself is not included.
