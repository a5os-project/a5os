"""Private GNOME idle and system power services for the Control Center fixture."""
import os
from pathlib import Path
import sys

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

SESSION = 'org.a5os.TestSession'
POWER = 'org.freedesktop.UPower.PowerProfiles'
PROPERTIES = 'org.freedesktop.DBus.Properties'


class Idle(dbus.service.Object):
    @dbus.service.method(SESSION, in_signature='susu', out_signature='u', sender_keyword='sender')
    def Inhibit(self, app, window, reason, flags, sender=None):
        assert (app, window, reason, flags) == ('A5OS Control Center', 0, 'Keep Awake', 8)
        path = Path.home() / 'idle-inhibited'
        path.touch(exist_ok=False)
        self.watch = bus.watch_name_owner(sender, lambda owner: None if owner else path.unlink())
        return 42


class Power(dbus.service.Object):
    profiles = ['power-saver', 'balanced', 'performance']
    active = 'balanced'

    @dbus.service.method(PROPERTIES, in_signature='s', out_signature='a{sv}')
    def GetAll(self, interface):
        assert interface == POWER
        return dict(ActiveProfile=self.active, Profiles=dbus.Array(
            [dbus.Dictionary({'Profile': profile}, signature='sv') for profile in self.profiles],
            signature='a{sv}'))

    @dbus.service.signal(PROPERTIES, signature='sa{sv}as')
    def PropertiesChanged(self, interface, changed, invalidated):
        pass

    @dbus.service.method(PROPERTIES, in_signature='ssv')
    def Set(self, interface, name, value):
        assert interface == POWER and name == 'ActiveProfile' and value in self.profiles
        self.active = value
        self.PropertiesChanged(POWER, {'ActiveProfile': value}, [])

    @dbus.service.method(POWER)
    def Limit(self):
        self.profiles = self.profiles[:2]
        self.active = 'balanced'
        self.PropertiesChanged(POWER, self.GetAll(POWER), [])


assert os.environ['A5OS_CONTROLS_TEST'] == '1'
assert os.environ['DBUS_SYSTEM_BUS_ADDRESS'] == os.environ['DBUS_SESSION_BUS_ADDRESS']
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus()
if sys.argv[1] == 'idle':
    service = Idle(dbus.service.BusName(SESSION, bus=bus), '/org/gnome/SessionManager')
else:
    service = Power(dbus.service.BusName(POWER, bus=bus), '/org/freedesktop/UPower/PowerProfiles')
GLib.MainLoop().run()
