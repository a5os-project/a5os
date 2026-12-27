"""A silent MPRIS fixture for the private session bus."""

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

ROOT = 'org.mpris.MediaPlayer2'
PLAYER = ROOT + '.Player'
PROPERTIES = 'org.freedesktop.DBus.Properties'


class Player(dbus.service.Object):
    playing = True
    track = 0

    @dbus.service.method(PROPERTIES, in_signature='s', out_signature='a{sv}')
    def GetAll(self, interface):
        if interface == ROOT:
            return dict(Identity='Player', CanRaise=False)
        return dict(
            PlaybackStatus='Playing' if self.playing else 'Paused',
            Metadata=dbus.Dictionary({
                'xesam:artist': dbus.Array(['Horizon Radio'], signature='s'),
                'xesam:title': ['Evening Light', 'Northern Skies'][self.track],
            }, signature='sv'),
            CanGoNext=True, CanGoPrevious=True, CanPlay=True, CanPause=True,
        )

    @dbus.service.signal(PROPERTIES, signature='sa{sv}as')
    def PropertiesChanged(self, interface, changed, invalidated):
        pass

    @dbus.service.method(PLAYER)
    def PlayPause(self):
        self.playing = not self.playing
        self.PropertiesChanged(PLAYER, self.GetAll(PLAYER), [])

    @dbus.service.method(PLAYER)
    def Next(self):
        self.track = (self.track + 1) % 2
        self.PropertiesChanged(PLAYER, self.GetAll(PLAYER), [])

    @dbus.service.method(PLAYER)
    def Previous(self):
        self.Next()


if __name__ == '__main__':
    DBusGMainLoop(set_as_default=True)
    name = dbus.service.BusName(ROOT + '.ControlsTest', bus=dbus.SessionBus())
    player = Player(name, '/org/mpris/MediaPlayer2')
    GLib.MainLoop().run()
