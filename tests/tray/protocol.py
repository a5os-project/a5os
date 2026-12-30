"""Private bus client for named, combined and path-only registrations."""
import json
import os
import subprocess
import sys

import dbus
import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

assert os.environ['WAYLAND_DISPLAY'] == 'a5os-tray-test'
DBusGMainLoop(set_as_default=True)
bus = dbus.SessionBus(private=True)
bus.set_exit_on_disconnect(False)
service = 'org.kde.StatusNotifierItem-123-1'
watcher = 'org.kde.StatusNotifierWatcher'
interface = 'org.kde.StatusNotifierItem'
props = 'org.freedesktop.DBus.Properties'
loop = GLib.MainLoop()
events = []


class Item(dbus.service.Object):
    state = 'Active'

    @dbus.service.method(props, in_signature='s', out_signature='a{sv}')
    def GetAll(self, name):
        assert name == interface
        return {'Status': self.state, 'Title': 'Electron fixture',
                'IconPixmap': dbus.Array([(1, 1, dbus.ByteArray(b'\xff\x20\x80\xff'))],
                                         signature='(iiay)'),
                'AttentionIconName': 'dialog-warning', 'ItemIsMenu': False}

    @dbus.service.signal(interface, signature='s')
    def NewStatus(self, status):
        self.state = status

    @dbus.service.method(interface, in_signature='ii')
    def Activate(self, x, y):
        assert (x, y) == (42, 16)
        self.NewStatus('NeedsAttention')


def receive(stream, condition):
    event = json.loads(stream.readline())
    events.append(event)
    if len(events) == 1:
        assert event['icon']['png'].startswith('iVBOR') and not event['menuOnly']
        print(json.dumps(dict(id=event['id'], action='activate', x=42, y=16)),
              file=child.stdin, flush=True)
    elif len(events) == 2:
        assert event['attention'] and event['icon']['name'] == 'dialog-warning'
        item.NewStatus('Passive')
    elif len(events) == 3:
        assert event['hidden']
        bus.close()
    else:
        loop.quit()
        return False
    return True


with subprocess.Popen([sys.argv[1]], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                      text=True) as child:
    try:
        subprocess.run(["gdbus", "wait", "--session", "--timeout", "5", watcher], check=True)
        bus.request_name(service)
        item = Item(bus, '/StatusNotifierItem')
        proxy = bus.get_object(watcher, '/StatusNotifierWatcher', introspect=False)
        register = proxy.get_dbus_method('RegisterStatusNotifierItem', watcher)
        for address in [service + '/StatusNotifierItem', service, '/StatusNotifierItem']:
            register(address)
        registered = proxy.get_dbus_method('Get', props)(watcher, 'RegisteredStatusNotifierItems')
        assert registered == [service + '/StatusNotifierItem'], registered
        GLib.io_add_watch(child.stdout, GLib.PRIORITY_DEFAULT, GLib.IO_IN, receive)
        GLib.timeout_add_seconds(8, loop.quit)
        loop.run()
        assert len(events) == 4 and events[-1] == {'id': events[0]['id'], 'remove': True}, events
    finally:
        child.terminate()
print('TRAY named, combined, duplicate registration, pixmap, activation, attention and disconnect verified')
