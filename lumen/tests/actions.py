"""Keyboard tests for the release executable. Run only via actions.sh."""
import json
import os
from pathlib import Path
import subprocess
import time

root = Path(os.environ['LUMEN_TEST'])
assert Path.home() == root / 'home' and os.environ['GDK_BACKEND'] == 'x11'

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gdk, Gio, GLib, Gtk

Gtk.init()
clipboard = Gdk.Display.get_default().get_clipboard()
binary = Path('target/release/lumen').resolve()
record = root / 'argv'
# Hide host launchers even when a test query matches their names.
for desktop in Path('/usr/share/applications').glob('*.desktop'):
    (root / 'data/applications' / desktop.name).write_text('[Desktop Entry]\nHidden=true\n')
for name in ['a5os-settings', 'ghostty', 'gnome-session-quit', 'reader']:
    fixture = root / 'bin' / name
    fixture.write_text("""#!/usr/bin/python3 -I
from pathlib import Path
import json, sys
with (Path.home().parent / 'argv').open('a') as f:
    print(json.dumps([Path(sys.argv[0]).name, *sys.argv[1:]]), file=f)
""")
    fixture.chmod(0o700)

for i in range(20):
    (root / f'data/applications/quartz-{i}.desktop').write_text(f"""[Desktop Entry]
Type=Application
Name=Quartz {i:02}
Exec={root}/bin/reader {i}
""")

(root / 'data/applications/reader.desktop').write_text(f"""[Desktop Entry]
Type=Application
Name=Fixture reader
Exec={root}/bin/reader %f
MimeType=text/plain;
""")
(root / 'config/mimeapps.list').write_text('[Default Applications]\ntext/plain=reader.desktop;\n')

# A slow search, reversed metadata and a stale file exercise identity checks.
files = [Path.home() / f'Invoice {n}.txt' for n in range(2)]
for path in files:
    path.write_text('fixture')
shown = []
queries = []
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
harbor = 'io.github.andershfranzen.Harbor'
manager = 'org.freedesktop.FileManager1'
node = Gio.DBusNodeInfo.new_for_xml("""<node>
<interface name="org.gnome.Shell.SearchProvider2">
<method name="GetInitialResultSet"><arg type="as"/><arg type="as" direction="out"/></method>
<method name="GetResultMetas"><arg type="as"/><arg type="aa{sv}" direction="out"/></method>
</interface>
<interface name="org.freedesktop.FileManager1">
<method name="ShowItems"><arg type="as"/><arg type="s"/></method>
</interface></node>""")


def called(_bus, _name, _path, _interface, method, args, reply):
    if method == 'GetInitialResultSet':
        terms = args.unpack()[0]
        queries.append(terms)
        uris = [p.as_uri() for p in files]
        if terms == ['offline']:
            reply.return_dbus_error('org.freedesktop.DBus.Error.ServiceUnknown', 'Fixture offline')
        elif terms == ['slow']:
            GLib.timeout_add(750, reply.return_value, GLib.Variant('(as)', (uris[:1],)))
        else:
            reply.return_value(GLib.Variant('(as)', (uris,)))
    elif method == 'GetResultMetas':
        meta = [{'name': GLib.Variant('s', p.name), 'id': GLib.Variant('s', p.as_uri())}
                for p in reversed(files)]
        reply.return_value(GLib.Variant('(aa{sv})', (meta,)))
    else:
        shown.append(args.unpack()[0])
        reply.return_value(None)


for name, suffix, iface in [(harbor, '/SearchProvider', node.interfaces[0]),
                            (manager, '', node.interfaces[1])]:
    bus.register_object('/' + name.replace('.', '/') + suffix, iface, called)
    Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.NONE, None, None)


def pump(seconds=.15):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        GLib.MainContext.default().iteration(False)
        time.sleep(.002)


def key(*keys):
    subprocess.run(['xdotool', 'key', '--delay', '30', *keys], check=True)
    pump()


def query(text):
    subprocess.run(['xdotool', 'key', 'ctrl+a', 'type', '--delay', '8', text], check=True)
    pump(.24)


def launch(text):
    subprocess.Popen([binary], env={**os.environ, 'PATH': str(root / 'bin'), 'XDG_DATA_DIRS': '/usr/share'})
    subprocess.run(['xdotool', 'search', '--onlyvisible', '--sync', '--name',
                    'App and Window Search', 'windowactivate', '--sync'], timeout=5, check=True)
    pump()
    query(text)


def expect(*args):
    pump()
    assert record.exists() and record.read_text().splitlines() == [json.dumps(args)], args
    record.unlink()


def copied(value):
    values = []
    clipboard.read_text_async(None, lambda cb, result: values.append(cb.read_text_finish(result)))
    pump()
    assert values == [value], values


try:
    # Cross the two initially bound pages before the idle expansion.
    launch('zzzz')
    subprocess.run(['xdotool', 'key', '--delay', '2', 'ctrl+a', 'q',
                    'Page_Down', 'Page_Down', 'Return'], check=True)
    expect('reader', '12')
    print('Immediate Page Down beyond the first two pages passed')
    launch('2+3')
    subprocess.run(['xdotool', 'getactivewindow', 'mousemove', '--window', '%1',
                    '170', '108', 'click', '1'], check=True)
    pump()
    copied('5')
    for text, expected in [('restart', ['gnome-session-quit', '--reboot']),
                           ('>docker ps', ['ghostty', '--wait-after-command=true',
                                           '-e', '/bin/sh', '-c', 'docker ps'])]:
        launch(text)
        key('Return')
        # Put the pointer over the second row, where a growing window
        # previously selected the command without a deliberate choice.
        subprocess.run(['xdotool', 'getactivewindow', 'mousemove', '--window', '%1',
                        '200', '150'], check=True)
        pump()
        key('Return')  # Repeated Enter must cancel.
        assert not record.exists(), record.read_text()
        query(text)
        key('Return', 'Down', 'Escape')
        assert not record.exists(), record.read_text()
        query(text)
        key('Return', 'Down')
        assert not record.exists(), record.read_text()
        key('Return')
        expect(*expected)
    print('Power and terminal review, cancellation and explicit submission passed')
    for text, argv in [('bluetooth', ('a5os-settings', 'bluetooth')), ('vpn', ('a5os-settings', 'vpn')),
                       ('printers', ('a5os-settings', 'printers')), ('update', ('a5os-settings', 'updates')),
                       ('wallpaper', ('a5os-settings', 'wallpaper'))]:
        launch(text)
        assert not record.exists(), record.read_text()
        key('Return')
        expect(*argv)
    launch('check for updates')
    key('Return')
    expect('a5os-settings', 'updates')
    print('Settings and updater argument checks passed')
    launch('42 * 19')
    key('Return')
    copied('798')
    launch('1920px to rem')
    key('Tab', 'Return')
    copied('1920px to rem = 120 rem')
    launch('clip')
    clipboard.set('Manually saved')
    pump()
    key('Return')
    clipboard.set('Never imported')
    pump()
    query('clip never')
    key('Return')
    query('clip manually')
    key('Return')
    copied('Manually saved')
    launch('clip')
    key('Down', 'Down', 'Return')  # Clear all
    clipboard.set('Unchanged')
    query('clip manually')
    key('Return')
    copied('Unchanged')
    print('Result copy, manual clip save, search and clear passed')
    query('clip')
    clipboard.set_content(Gdk.ContentProvider.new_union([
        Gdk.ContentProvider.new_for_bytes('text/plain', GLib.Bytes.new(b'private fixture')),
        Gdk.ContentProvider.new_for_bytes('application/x-kde-passwordmanagerhint',
                                          GLib.Bytes.new(b'secret'))]))
    pump()
    key('Return')
    clipboard.set('Unchanged')
    query('clip private')
    key('Return')
    copied('Unchanged')
    print('Marked private clipboard content excluded')
    query('/slow')
    query('/invoice')
    key('Down')
    pump(.5)
    key('Tab', 'Return')
    assert shown == [[files[1].as_uri()]], shown
    assert queries == [['slow'], ['invoice']], queries
    launch('/invoice')
    files[0].unlink()
    key('Return')
    assert not record.exists(), record.read_text()
    key('Down', 'Return')
    expect('reader', str(files[1]))
    print('Stale replies, Show in Files, missing file and default open passed')
    launch('/offline')
    key('Return')
    assert not record.exists()
    query('clip')
    clipboard.set('Only this process')
    pump()
    key('Return')
    subprocess.run([binary, 'quit'], check=True)
    pump(.3)
    clipboard.set('New process')
    launch('clip only')
    key('Return')
    copied('New process')
    query('2*20')
    key('Return')
    copied('40')
    print('Provider failure recovery and disposal on quit passed')
finally:
    subprocess.run([binary, 'quit'], check=True)
