#!/usr/bin/env python3
"""A fake MPRIS player for the README demo.

Usage: fakeplayer.py NAME IDENTITY STATE COVER_DIR

It owns org.mpris.MediaPlayer2.NAME on the session bus, plays a short list of
tracks, and answers the playback commands that `now` sends.
"""

import os
import sys
import time

from gi.repository import Gio, GLib

XML = """
<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg direction="in" type="x"/></method>
    <method name="SetPosition">
      <arg direction="in" type="o"/><arg direction="in" type="x"/>
    </method>
    <method name="OpenUri"><arg direction="in" type="s"/></method>
    <signal name="Seeked"><arg type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="Rate" type="d" access="read"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="read"/>
    <property name="Position" type="x" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>
"""

PATH = "/org/mpris/MediaPlayer2"
ROOT = "org.mpris.MediaPlayer2"
PLAYER = "org.mpris.MediaPlayer2.Player"

# (title, artist, album, length in seconds, cover file)
TRACKS = {
    "spotify": [
        ("Bohemian Rhapsody", "Queen", "A Night at the Opera", 355, "opera.jpg"),
        ("Don't Stop Me Now", "Queen", "Jazz", 209, "jazz.jpg"),
        ("Wish You Were Here", "Pink Floyd", "Wish You Were Here", 334, "wywh.jpg"),
    ],
    "vlc": [
        ("Comfortably Numb", "Pink Floyd", "The Wall", 383, "wall.jpg"),
    ],
}


class Player:
    def __init__(self, name, identity, state, covers):
        self.name = name
        self.identity = identity
        self.covers = covers
        self.tracks = TRACKS[name]
        self.index = 0
        self.status = state
        # Start a little way into the first track, as the README example does.
        self.offset = 155_000_000
        self.started = time.monotonic()
        self.conn = None

    def position(self):
        pos = self.offset
        if self.status == "Playing":
            pos += int((time.monotonic() - self.started) * 1_000_000)
        return min(pos, self.tracks[self.index][3] * 1_000_000)

    def set_position(self, pos):
        length = self.tracks[self.index][3] * 1_000_000
        self.offset = max(0, min(pos, length))
        self.started = time.monotonic()

    def metadata(self):
        title, artist, album, length, cover = self.tracks[self.index]
        return {
            "mpris:trackid": GLib.Variant(
                "o", f"/org/mpris/MediaPlayer2/demo/{self.name}/{self.index}"
            ),
            "mpris:length": GLib.Variant("x", length * 1_000_000),
            "xesam:title": GLib.Variant("s", title),
            "xesam:artist": GLib.Variant("as", [artist]),
            "xesam:album": GLib.Variant("s", album),
            "mpris:artUrl": GLib.Variant(
                "s", "file://" + os.path.join(self.covers, cover)
            ),
        }

    def prop(self, iface, name):
        if iface == ROOT:
            return {
                "CanQuit": GLib.Variant("b", False),
                "CanRaise": GLib.Variant("b", False),
                "HasTrackList": GLib.Variant("b", False),
                "Identity": GLib.Variant("s", self.identity),
                "SupportedUriSchemes": GLib.Variant("as", []),
                "SupportedMimeTypes": GLib.Variant("as", []),
            }.get(name)
        return {
            "PlaybackStatus": GLib.Variant("s", self.status),
            "Rate": GLib.Variant("d", 1.0),
            "Metadata": GLib.Variant("a{sv}", self.metadata()),
            "Volume": GLib.Variant("d", 1.0),
            "Position": GLib.Variant("x", self.position()),
            "MinimumRate": GLib.Variant("d", 1.0),
            "MaximumRate": GLib.Variant("d", 1.0),
            "CanGoNext": GLib.Variant("b", True),
            "CanGoPrevious": GLib.Variant("b", True),
            "CanPlay": GLib.Variant("b", True),
            "CanPause": GLib.Variant("b", True),
            "CanSeek": GLib.Variant("b", True),
            "CanControl": GLib.Variant("b", True),
        }.get(name)

    def changed(self, *names):
        props = {n: self.prop(PLAYER, n) for n in names}
        self.conn.emit_signal(
            None,
            PATH,
            "org.freedesktop.DBus.Properties",
            "PropertiesChanged",
            GLib.Variant("(sa{sv}as)", (PLAYER, props, [])),
        )

    def seeked(self):
        self.conn.emit_signal(
            None, PATH, PLAYER, "Seeked", GLib.Variant("(x)", (self.position(),))
        )

    def set_status(self, status):
        if status != self.status:
            self.offset = self.position()
            self.started = time.monotonic()
            self.status = status
            self.changed("PlaybackStatus")

    def skip(self, step):
        self.index = (self.index + step) % len(self.tracks)
        self.set_position(0)
        self.changed("Metadata")

    def call(self, conn, sender, path, iface, method, args, invocation):
        if method in ("Play",):
            self.set_status("Playing")
        elif method == "Pause":
            self.set_status("Paused")
        elif method == "Stop":
            self.set_status("Stopped")
            self.set_position(0)
        elif method == "PlayPause":
            self.set_status("Paused" if self.status == "Playing" else "Playing")
        elif method == "Next":
            self.skip(1)
        elif method == "Previous":
            self.skip(-1)
        elif method == "Seek":
            self.set_position(self.position() + args.unpack()[0])
            self.seeked()
        elif method == "SetPosition":
            self.set_position(args.unpack()[1])
            self.seeked()
        invocation.return_value(None)

    def get(self, conn, sender, path, iface, name):
        return self.prop(iface, name)

    def acquired(self, conn, name):
        self.conn = conn
        for info in Gio.DBusNodeInfo.new_for_xml(XML).interfaces:
            conn.register_object(PATH, info, self.call, self.get, None)


def main():
    name, identity, state, covers = sys.argv[1:5]
    player = Player(name, identity, state, covers)
    Gio.bus_own_name(
        Gio.BusType.SESSION,
        "org.mpris.MediaPlayer2." + name,
        Gio.BusNameOwnerFlags.NONE,
        player.acquired,
        None,
        None,
    )
    GLib.MainLoop().run()


if __name__ == "__main__":
    main()
