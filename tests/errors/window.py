"""Exercise the crash window with a fixture app in the private session."""
import json
import os
from pathlib import Path
import runpy
import sys
import time

import gi
gi.require_version('Gdk', '4.0')
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, Gio, GioUnix, GLib, Gtk
from keys import Keys

assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
helper = runpy.run_path(sys.argv[1], run_name='crash_dialog')
keys = Keys()
reopened = []
entry = {'PID': '4242', 'EXE': '/usr/bin/a5os-preview', 'SIGNAL_NAME': 'SIGSEGV', 'CGROUP': '',
         'TIMESTAMP': '1798578785000000', 'PACKAGE_NAME': 'a5os-apps', 'PACKAGE_VERSION': '0.19.0',
         'FILENAME': '/var/lib/systemd/coredump/core.a5os-preview.1000.fixture.4242.zst',
         'MESSAGE': 'Process 4242 (a5os-preview) of user 1000 dumped core.\n\nStack trace of thread 4242:\n'
                    + '\n'.join(f'#{n}  0x00007f8e96ce05{n:02x} function_{n} (a5os-preview + 0x{n:04x})'
                                for n in range(12))}
folder = Path(os.environ['XDG_DATA_HOME']) / 'applications'
folder.mkdir(parents=True, exist_ok=True)
(folder / 'org.a5os.Preview.desktop').write_text(
    '[Desktop Entry]\nType=Application\nName=Preview\nExec=/usr/bin/true\nIcon=org.a5os.Preview\n')
info = GioUnix.DesktopAppInfo.new_from_filename(str(folder / 'org.a5os.Preview.desktop'))
Crash = helper['Crash']


def call(method, args=None):
    return keys.bus.call_sync('org.gnome.Shell', '/org/a5os/ErrorsTest',
                              'org.a5os.ErrorsTest', method, args, None, 0, 3000, None).unpack()


def capture(label):
    call('Capture', GLib.Variant('(s)', (label,)))


def pump(seconds=0.5):
    context, end = GLib.MainContext.default(), time.monotonic() + seconds
    while time.monotonic() < end:
        while context.pending():
            context.iteration(False)
        time.sleep(0.01)


def focus(target):
    call('Focus')
    for _ in range(20):
        pump(.25)
        if target.is_active():
            break
    assert target.is_active(), 'The crash window did not get keyboard focus'


def window(application, title):
    found = [w for w in application.get_windows() if w.heading.get_label() == title]
    assert len(application.get_windows()) == 1 and found, [w.heading.get_label() for w in application.get_windows()]
    return found[0]


def letter():
    """Someone writes in another app when the crash window appears."""
    app = Gtk.Application(application_id='org.a5os.ErrorsLetter')
    app.register(None)
    window = Gtk.ApplicationWindow(application=app, title='Letter')
    window.entry = Gtk.Entry()
    window.set_child(window.entry)
    window.present()
    # The private session has no keyboard until the first key.
    keys.tap(0xffe1)  # Shift
    for _ in range(20):
        pump(.25)
        if window.is_active():
            break
    assert window.is_active(), 'The other app did not get keyboard focus'
    window.entry.grab_focus()
    keys.type('dear')
    pump()
    assert window.entry.get_text() == 'dear', window.entry.get_text()
    return window


def check():
    other = letter()
    environment = helper['main'].__globals__
    environment['reopen'] = lambda app, context: reopened.append(app.get_id())
    environment['records'] = lambda: []
    application, _ = helper['show']([Crash(info, 1, entry), Crash(info, 3, entry), Crash(info, 1, dict(entry, SIGNAL_NAME='SIGABRT'))])
    application.register(None)
    application.activate()
    pump(1.2)

    first = window(application, 'Preview closed unexpectedly')
    assert first.get_focus() == first.dismiss, first.get_focus()
    assert 'memory' in first.message.get_label() and not first.reveal.get_visible()
    x, y, width, height = json.loads(call('Bounds')[0])
    size = [int(value) for value in Path(os.environ['ERROR_SHOTS']).name.split('x')]
    assert x >= 0 and y >= 0 and x + width <= size[0] and y + height <= size[1], (x, y, width, height)
    capture('crash')
    first.toggle.set_active(True)
    pump()
    assert first.reveal.get_visible() and first.toggle.get_label() == 'Hide Details'
    x, y, width, height = json.loads(call('Bounds')[0])
    assert y >= 0 and y + height <= size[1], (x, y, width, height)
    capture('crash-details')
    interface = Gio.Settings.new('org.gnome.desktop.interface')
    interface.set_string('color-scheme', 'prefer-light')
    pump()
    capture('crash-light')
    interface.set_string('color-scheme', 'prefer-dark')
    # An unexpected window must not catch keys meant for another one.
    keys.type(' reader')
    pump()
    assert other.entry.get_text() == 'dear reader', other.entry.get_text()
    assert not first.is_active() and other.is_active()
    other.close()
    focus(first)
    keys.tap(keys.ESC)
    pump(1)

    # The next crash follows. Enter on the default button only closes.
    second = window(application, 'Preview closed unexpectedly 3 times')
    assert second.get_focus() == second.dismiss and not reopened
    focus(second)
    keys.tap(keys.ENTER)
    pump(1)
    third = window(application, 'Preview closed unexpectedly')
    assert 'internal error' in third.message.get_label() and not reopened
    third.again.emit('clicked')
    pump(1)
    assert reopened == ['org.a5os.Preview.desktop'] and not application.get_windows()


try:
    check()
    print('Errors PASS', Path(os.environ['ERROR_SHOTS']).name, 'crash window, details, Escape and reopen')
finally:
    keys.stop()
