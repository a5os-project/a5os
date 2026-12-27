"""Check on-demand startup and real idle expiry in the private Wayland session."""
from pathlib import Path
import time

from gi.repository import Gio, GLib

from keys import Keys
from launch import wait_for_proof
from selector import type_ahead
from stock import until


def running(bus):
    return bus.call_sync(
        'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
        'NameHasOwner', GLib.Variant('(s)', ('io.github.lumen.Launcher',)),
        None, 0, 3000, None).unpack()[0]


def launch(keys, log):
    start = GLib.get_monotonic_time()
    keys.tap(keys.SUPER)
    type_ahead(keys, 'smoke')
    keys.tap(keys.ENTER)
    wait_for_proof()
    frame, _ = until(log, 'lumen')
    until(log, 'unfocused')
    print(f'Cold launch accepted immediate input, GTK frame at {(frame - start) / 1000:.1f} ms',
          flush=True)


if __name__ == '__main__':
    keyboard = Keys()
    try:
        with (Path.home() / 'shell.log').open() as stream:
            until(stream, 'ready')
            keyboard.tap(keyboard.ESC)
            time.sleep(.6)
            assert not running(keyboard.bus), 'Lumen started at login'
            launch(keyboard, stream)
            time.sleep(2)
            assert running(keyboard.bus), 'Lumen did not stay warm'
            time.sleep(122)
            assert not running(keyboard.bus), 'Hidden launcher did not exit'
            launch(keyboard, stream)
    finally:
        keyboard.stop()
