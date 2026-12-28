# Demo

`demo.gif` in the main README comes from `demo.tape`, a
[VHS](https://github.com/charmbracelet/vhs) script. Two fake MPRIS players,
`spotify` and `vlc`, play the tracks. `fakeplayer.py` is the fake player.
It answers the commands of `now` and does not play sound.

To record the GIF again, run this on Linux:

```sh
demo/record.sh
```

The script builds `now`, makes the covers, and runs VHS on a private session
bus, so your own players do not show. It needs Rust, VHS, `dbus-run-session`,
FFmpeg, `jq`, Python 3 with PyGObject, and the JetBrains Mono font. On Fedora:

```sh
sudo dnf install vhs ttyd chromium dbus-daemon ffmpeg-free jq python3-gobject-base jetbrains-mono-fonts-all
```
