"""Exercise the native GNOME close dialog using only disposable fixtures."""
import json
import os
from pathlib import Path
import subprocess
import time

import gi
gi.require_version('Gtk', '3.0')
from gi.repository import Gio, GLib, Gtk
from keys import Keys

assert os.environ['DBUS_SYSTEM_BUS_ADDRESS'] == os.environ['DBUS_SESSION_BUS_ADDRESS']
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
keys = Keys()


def call(method, args=None):
    return keys.bus.call_sync('org.gnome.Shell', '/org/a5os/ErrorsTest',
                              'org.a5os.ErrorsTest', method, args, None, 0, 3000, None).unpack()


def capture(label):
    call('Capture', GLib.Variant('(s)', (label,)))


def enabled():
    info, = keys.bus.call_sync('org.gnome.Shell', '/org/gnome/Shell', 'org.gnome.Shell.Extensions',
                               'GetExtensionInfo', GLib.Variant('(s)', ('system@a5os',)),
                               None, 0, 3000, None).unpack()
    return info.get('state') == 1


def state():
    return json.loads(call('State')[0])


def pump():
    end = time.monotonic() + 0.4
    while time.monotonic() < end:
        while Gtk.events_pending():
            Gtk.main_iteration_do(False)
        time.sleep(0.01)


def check_close():
    assert enabled()
    keys.tap(keys.ESC)
    GLib.set_prgname('Preview')
    window = Gtk.Window(title='Private document')
    window.set_default_size(710, 440)
    window.show_all()
    pump()
    for key, action in [(keys.ESC, 'wait'), (keys.ENTER, 'quit')]:
        call('Show')
        pump()
        current = state()
        assert current['children'] == 2 and 'error-dark' in current['classes'], current
        assert current['buttons'] == ['Force Quit', 'Wait'], current
        assert current['role'] and current['name'] and 'Private document' not in current['name'], current
        assert current['fits'], current
        if action == 'wait':
            capture('unresponsive')
        keys.tap(key)
        pump()
        assert state()['answers'] == [action], state()
        call('Hide')
        pump()

    call('Show')
    pump()
    interface = Gio.Settings.new('org.gnome.desktop.interface')
    interface.set_string('color-scheme', 'prefer-light')
    pump()
    assert 'error-light' in state()['classes'], state()
    capture('light')
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    a11y.set_boolean('high-contrast', True)
    pump()
    assert 'error-light' not in state()['classes'] and 'error-dark' not in state()['classes']
    capture('contrast')
    a11y.set_boolean('high-contrast', False)
    interface.set_string('color-scheme', 'prefer-dark')
    pump()
    for option in ['disable', 'enable']:
        subprocess.run(['gnome-extensions', option, 'system@a5os'], check=True)
        pump()
        assert enabled() == (option == 'enable')
        assert state()['children'] == 1 and 'a5os-app-error' not in state()['classes'], state()
    call('Hide')
    window.destroy()
    pump()


try:
    check_close()
    print('Errors PASS', Path(os.environ['ERROR_SHOTS']).name, 'GNOME responses and restoration')
finally:
    keys.stop()
