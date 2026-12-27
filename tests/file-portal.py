"""Issue a public FileChooser request and verify the returned file grant."""
from pathlib import Path
import sys
from urllib.parse import unquote, urlsplit

from gi.repository import Gio, GLib

method, title, source = sys.argv[1:]
sandbox = Path('/.flatpak-info').exists()
file = Path(source)
if sandbox:
    assert not file.exists()
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
loop = GLib.MainLoop()
result = []


def response(connection, sender, path, interface, signal, parameters):
    if path == handle:
        result.extend(parameters.unpack())
        loop.quit()


bus.signal_subscribe('org.freedesktop.portal.Desktop', 'org.freedesktop.portal.Request',
                     'Response', None, None, Gio.DBusSignalFlags.NONE, response)
handle, = bus.call_sync('org.freedesktop.portal.Desktop', '/org/freedesktop/portal/desktop',
                        'org.freedesktop.portal.FileChooser', method,
                        GLib.Variant('(ssa{sv})', ('', title, {})), None,
                        Gio.DBusCallFlags.NONE, 15000).unpack()
GLib.timeout_add_seconds(15, loop.quit)
loop.run()
if title == 'Cancel':
    assert result[0] == 1, result
else:
    assert result[0] == 0, result
    uri, = result[1]['uris']
    path = Path(unquote(urlsplit(uri).path))
    if sandbox:
        assert '/doc/' in str(path) and file != path, path
    else:
        assert file == path, path
    if method == 'SaveFile':
        path.write_text('saved')
    else:
        assert path.read_text() == 'opened'
    print(title, path)
