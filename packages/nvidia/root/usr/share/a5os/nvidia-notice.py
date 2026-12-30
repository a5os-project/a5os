"""Tell a person once that a kernel waits for its NVIDIA driver.

The message stays in the notification list and goes away together with its
cause. Newer kernels that wait as well do not repeat it.
"""
import os
from pathlib import Path
import re

from gi.repository import Gio, GLib

WAITING = Path('/var/lib/a5os/nvidia-kernels/waiting')
MENU = WAITING.with_name('menu')
FALLBACK = Path('/run/a5os-graphics/reason')
NAME, PATH = 'org.freedesktop.Notifications', '/org/freedesktop/Notifications'


def read(path):
    try:
        return path.read_text().strip()
    except OSError:
        return ''


def message(using, menu):
    if not using:
        return ('The NVIDIA driver needs an update',
                'It does not support an installed Linux version yet. Until an update brings a matching driver, '
                'this computer uses the open graphics driver.')
    text = 'It has no matching NVIDIA driver yet.'
    if menu != 'owner':
        # 7.3.11+deb14-amd64 is 7.3.11 for people. A banner shows only the first line.
        text = f'Linux {re.split("[+-]", using)[0]} keeps starting until an update brings a matching NVIDIA driver.'
    return 'A newer Linux version is waiting', text + ' You do not have to do anything.'


def main():
    seen = Path(os.environ.get('XDG_STATE_HOME') or Path.home() / '.local/state') / 'a5os/nvidia-waiting'
    if not WAITING.exists():
        seen.unlink(missing_ok=True)
        return
    # The open driver has its own message, which names the reason.
    if seen.exists() or FALLBACK.exists():
        return
    bus = Gio.bus_get_sync(Gio.BusType.SESSION)

    def call(method, arguments):
        return bus.call_sync(NAME, PATH, NAME, method, arguments, None, Gio.DBusCallFlags.NONE, 10000, None)

    loop = GLib.MainLoop()
    shown, = call('Notify', GLib.Variant('(susssasa{sv}i)', (
        'A5OS', 0, 'video-display-symbolic', *message(read(WAITING), read(MENU)), [],
        {'urgency': GLib.Variant('y', 1)}, -1))).unpack()
    seen.parent.mkdir(parents=True, exist_ok=True)
    seen.touch()

    def closed(_bus, _sender, _path, _interface, _signal, arguments):
        if arguments[0] == shown:
            loop.quit()

    def changed(*_):
        if not WAITING.exists():
            call('CloseNotification', GLib.Variant('(u)', (shown,)))
            seen.unlink(missing_ok=True)
            loop.quit()

    bus.signal_subscribe(NAME, NAME, 'NotificationClosed', PATH, None, Gio.DBusSignalFlags.NONE, closed)
    monitor = Gio.File.new_for_path(str(WAITING)).monitor_file(Gio.FileMonitorFlags.NONE, None)
    monitor.connect('changed', changed)
    changed()
    loop.run()


if __name__ == '__main__':
    main()
