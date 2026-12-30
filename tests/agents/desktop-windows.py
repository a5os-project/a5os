"""Windows for the desktop checks, one role per process.

person ID     entries that remember what was typed into them. Each file opens a new one
sender ID     sends a file to the app that has this ID, as a second start of it does
viewer ID     an app that shows its file as a window title. Any other word does the same
files ID      a file manager, on the bus like Files
raiser ID     an X11 app that raises itself whenever it is asked for a file
crash ID      a window that opens by itself, like the one for a crashed app
nothing ID    a program that ends without a window
"""
import json
import os
import subprocess
import sys

import gi
gi.require_version('Gtk', '4.0')
from gi.repository import Gio, GLib, Gtk  # noqa: E402

ROLE, NAME = sys.argv[1:3]
FILES = [arg for arg in sys.argv[3:] if arg]
entries = {}


def window(app, title):
    entry = Gtk.Entry()
    # Large enough to overlap. Shell does not mark a window in full view.
    view = Gtk.ApplicationWindow(application=app, title=title, default_width=900, default_height=600, child=entry)
    view.present()
    entry.grab_focus()
    entries[title] = entry
    return view


def command(app):
    """`text`, or a method and the title of a window."""
    word, _, title = sys.stdin.readline().strip().partition(' ')
    if word == 'text':
        print(json.dumps({title: entry.get_text() for title, entry in entries.items()}), flush=True)
    elif word == 'open':
        window(app, title)
    elif word:
        getattr(next(view for view in app.get_windows() if view.get_title() == title), word)()
    return bool(word)


def show(app, title):
    """One window that takes each new file, as most apps do."""
    views = app.get_windows()
    if views:
        views[0].set_title(title)
        views[0].present()
    else:
        window(app, title)
    if ROLE == 'raiser':
        # What Chromium does on X11: raise with the current time.
        GLib.timeout_add(150, lambda: subprocess.Popen(
            ['xdotool', 'search', '--name', f'^{title}$', 'windowactivate']) and False)


def serve(app):
    node = Gio.DBusNodeInfo.new_for_xml(
        '<node><interface name="org.freedesktop.FileManager1"><method name="ShowItems">'
        '<arg type="as"/><arg type="s"/></method></interface></node>')
    bus = app.get_dbus_connection()

    def shown(_bus, _sender, _path, _interface, _method, args, reply):
        show(app, 'Files ' + os.path.basename(args.unpack()[0][0]))
        reply.return_value(None)
    bus.register_object('/org/freedesktop/FileManager1', node.interfaces[0], shown)
    Gio.bus_own_name_on_connection(bus, 'org.freedesktop.FileManager1', 0, None, None)
    app.hold()


def crash(app):
    entry = Gtk.Entry()
    view = Gtk.ApplicationWindow(application=app, title='App Closed', default_width=500, default_height=300, child=entry)
    view.set_focus(entry)
    view.set_visible(True)


if ROLE == 'nothing':
    sys.exit()
app = Gtk.Application(application_id=NAME, flags=Gio.ApplicationFlags.HANDLES_OPEN)
if ROLE == 'crash':
    app.connect('activate', crash)
    app.run([])
elif ROLE == 'person':
    app.connect('activate', lambda app: [window(app, title) for title in FILES])
    app.connect('open', lambda app, files, *_: window(app, f'Mine {files[0].get_basename()}'))
    GLib.io_add_watch(0, GLib.PRIORITY_DEFAULT, GLib.IO_IN, lambda *_: command(app))
    app.run([])
elif ROLE == 'files':
    app.connect('startup', serve)
    app.connect('activate', lambda _app: None)
    app.run([])
else:
    if ROLE == 'viewer' and FILES:
        with open(os.path.expanduser('~/opened'), 'a') as log:
            print(FILES[0], file=log)
    app.connect('activate', lambda app: show(app, ROLE.title()))
    app.connect('open', lambda app, files, *_: show(app, f'{ROLE.title()} {files[0].get_basename()}'))
    app.run([NAME, *(FILES or ['/terminal'] * (ROLE == 'sender'))])
