"""Exercise org.a5os.Agents.Desktop as the broker and as a stranger."""
import os
from pathlib import Path
import subprocess
import sys
import time

from gi.repository import Gio, GLib

from keys import Keys

def connect():
    flags = Gio.DBusConnectionFlags
    return Gio.DBusConnection.new_for_address_sync(
        os.environ['DBUS_SESSION_BUS_ADDRESS'],
        flags.AUTHENTICATION_CLIENT | flags.MESSAGE_BUS_CONNECTION, None, None)


def call(bus, method, *args, path='/org/a5os/Agents/Desktop', interface='org.a5os.Agents.Desktop'):
    signature = ''.join('b' if isinstance(arg, bool) else 's' for arg in args)
    value = GLib.Variant(f'({signature})', args) if args else None
    result = bus.call_sync('org.gnome.Shell', path, interface, method, value, None, 0, 9000, None).unpack()
    return result[0] if result else None


def refused(bus, method, *args, name='AccessDenied'):
    try:
        call(bus, method, *args)
    except GLib.Error as error:
        assert name in (Gio.DBusError.get_remote_error(error) or ''), error.message
    else:
        raise AssertionError(f'{method} answered')


def probe(method):
    return call(stranger, method, path='/org/a5os/AgentsTest', interface='org.a5os.AgentsTest')


def until(check, seconds=8):
    end = time.monotonic() + seconds
    while not (value := check()):
        assert time.monotonic() < end, f'Timed out. Focus is on {probe("Focus")!r} of {list(windows())}'
        time.sleep(.05)
    return value


def windows():
    return {row[3]: row for row in call(broker, 'ListWindows')}


def driver(bus, method, args):
    return bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                         method, args, None, 0, 3000, None).unpack()[0]


def check_callers():
    methods = [('Ready',), ('ListWindows',), ('ActivateWindow', '1'), ('MarkWindow', '1'),
               ('OpenSettings', 'dock', True), ('LaunchApp', 'fixture.desktop', True),
               ('OpenFile', 'file:///x', 'text/plain', True), ('RevealFile', 'file:///x', True)]
    for method in methods:
        refused(broker, *method)        # Nobody owns the name yet
    assert driver(broker, 'RequestName', GLib.Variant('(su)', ('org.a5os.Actions', 4))) == 1
    for method in methods:
        refused(stranger, *method)
    assert call(broker, 'Ready') is True


def check_windows():
    rows = until(lambda: (found := windows()) and len(found) == 3 and found)
    token = {row[0].rpartition('-')[0] for row in rows.values()}
    assert len(token) == 1 and len(token.pop()) == 8, rows
    assert {row[2] for row in rows.values()} == {'org.example.Fixture'}, rows
    # Mutter decides which of the three new windows has focus.
    focused = until(lambda: (title := probe('Focus')) in rows and title)
    assert [title for title, row in windows().items() if row[5]] == [focused]
    # Lumen passes the number alone. Only its plans may switch windows.
    number = {title: row[0].rpartition('-')[2] for title, row in rows.items()}
    switch('Budget')
    assert list(windows())[0] == 'Budget'
    tell('minimize Notes')
    until(lambda: windows()['Notes'][6])
    switch('Notes')
    switch('Budget')
    tell('minimize Notes')
    until(lambda: windows()['Notes'][6])
    probe('Focused')
    assert not call(broker, 'ActivateWindow', rows['Notes'][0]), 'An agent has this ID'
    # An agent can ask for a look at a window, with the ID from its list.
    for _ in range(2):
        assert call(broker, 'MarkWindow', rows['Notes'][0])
    assert probe('Marked') == ['Notes'] and windows()['Notes'][6]
    assert probe('Notices').count('“Notes” is ready') == 1, probe('Notices')
    assert call(broker, 'MarkWindow', rows['Budget'][0]) and probe('Marked') == ['Notes'], 'Budget has the focus'
    assert probe('Focused') == [] and probe('Focus') == 'Budget'
    switch('Notes')
    assert probe('Marked') == [] and '“Notes” is ready' not in probe('Notices')
    switch('Budget')
    tell('close Notes')
    until(lambda: 'Notes' not in windows())
    for method, stale in [('MarkWindow', rows['Notes'][0]), ('MarkWindow', number['Report']), ('MarkWindow', 'Report'),
                          ('MarkWindow', f'deadbeef-{number["Report"]}'), ('ActivateWindow', number['Notes']),
                          ('ActivateWindow', ''), ('ActivateWindow', '-1'), ('ActivateWindow', 'Report')]:
        assert not call(broker, method, stale), (method, stale)
    assert probe('Focus') == 'Budget'
    return rows


def switch(title):
    assert call(broker, 'ActivateWindow', windows()[title][0].rpartition('-')[2])
    until(lambda: probe('Focus') == title)


def check_settings():
    # A window that is already open must come to the front as well.
    for panel in ['bluetooth', 'dock']:
        assert call(broker, 'OpenSettings', panel, True)
        until(lambda: probe('Focus') == 'Settings')
        switch('Budget')


def check_launch():
    """In a plan from Start, all of these come to the front."""
    opened = Path.home() / 'opened'
    assert call(broker, 'LaunchApp', 'fixture-viewer.desktop', True)
    until(lambda: probe('Focus') == 'Viewer')
    for app in ['fixture-hidden.desktop', 'missing.desktop', 'fixture-viewer', '']:
        assert not call(broker, 'LaunchApp', app, True), app
    switch('Budget')
    # The type decides, although the name says something else.
    assert call(broker, 'OpenFile', f'file://{Path.home()}/a%20b.html', 'application/x-a5os-fixture', True)
    until(lambda: opened.exists() and opened.read_text() == f'{Path.home()}/a b.html\n')
    until(lambda: probe('Focus') == 'Viewer a b.html')
    assert not call(broker, 'OpenFile', f'file://{Path.home()}/x', 'application/x-a5os-unknown', True)


def check_lock(rows):
    probe('Lock')
    for method in [('Ready',), ('ListWindows',), ('MarkWindow', rows['Report'][0]), ('OpenSettings', 'dock', True),
                   ('LaunchApp', 'fixture-viewer.desktop', False)]:
        refused(broker, *method, name='Unknown')
    probe('Unlock')
    time.sleep(.3)
    assert call(broker, 'Ready')
    assert windows()['Report'][0] == rows['Report'][0], 'An ID must survive the lock screen'
    subprocess.run(['gnome-extensions', 'disable', 'agents@a5os'], check=True)
    time.sleep(.3)
    refused(broker, 'Ready', name='Unknown')


keys, broker, stranger = Keys(), connect(), connect()
keys.tap(keys.ESC)      # Leave the overview
fixture = subprocess.Popen([sys.executable, os.environ['WINDOWS'], 'person', 'org.example.Fixture',
                            'Budget', 'Notes', 'Report'], stdin=subprocess.PIPE, text=True)


def tell(command):
    print(command, file=fixture.stdin, flush=True)


def loaded():
    try:
        call(stranger, 'Ready')
    except GLib.Error as error:
        return 'UnknownMethod' not in (Gio.DBusError.get_remote_error(error) or '')
    return True


try:
    until(loaded, 30)
    check_callers()
    shown = check_windows()
    check_settings()
    check_launch()
    check_lock(shown)
    print('Desktop bridge PASS callers, windows, attention, Settings, apps, files, lock and disable')
finally:
    fixture.kill()
    keys.stop()
