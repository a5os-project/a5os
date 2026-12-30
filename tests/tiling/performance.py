"""Time real key submissions through the matching paint in a private Shell."""
import math
import os
from statistics import median
import subprocess
import sys

from gi.repository import Gio, GLib
from keys import Keys

assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'


def client(title):
    import gi
    gi.require_version('Gtk', '4.0')
    from gi.repository import Gtk

    def activate(app):
        win = Gtk.ApplicationWindow(application=app, title=title)
        win.set_default_size(580, 420)
        win.set_titlebar(Gtk.HeaderBar())
        view = Gtk.TextView(left_margin=24, top_margin=18, monospace=True)
        view.get_buffer().set_text(''.join(f'{title} document, line {i}\n' for i in range(200)))
        win.set_child(Gtk.ScrolledWindow(child=view))
        win.present()

    app = Gtk.Application(application_id=f'org.a5os.TilingTiming.{title}')
    app.connect('activate', activate)
    return app.run([])


if len(sys.argv) == 2:
    raise SystemExit(client(sys.argv[1]))


LEFT, RIGHT = 0xff51, 0xff53
keys = Keys()
loop = GLib.MainLoop()
frames = []


def settle(ms):
    delay = GLib.MainLoop()
    GLib.timeout_add(ms, delay.quit)
    delay.run()


def painted(_bus, _name, _path, _interface, _member, args):
    frames.append(args.unpack())
    loop.quit()


def wait_for_frame(start, title, left=None):
    # The split has three 12 px gaps across 1440 logical pixels.
    widths = None if left is None else (left, 1440 - 3 * 12 - left)
    timer = GLib.timeout_add(5000, loop.quit)
    while True:
        count = len(frames)
        loop.run()
        if len(frames) == count or GLib.get_monotonic_time() >= start + 5_000_000:
            raise AssertionError((title, widths, frames[-5:]))
        for paint, focus, a, b, border in frames[count:]:
            if paint >= start and focus == title and border and (widths is None or widths == (a, b)):
                GLib.source_remove(timer)
                return (paint - start) / 1000


def submit(key, title, left):
    # The modifier is already held. Only one operation is in flight.
    start = GLib.get_monotonic_time()
    keys.tap(key)
    return wait_for_frame(start, title, left)


def report(label, first, second):
    cold = submit(*first)
    for action in (second, first) * 3:
        submit(*action)
    begin = GLib.get_monotonic_time()
    samples = [submit(*action) for action in (second, first) * 20]
    paints = [f[0] for f in frames if f[0] >= begin]
    intervals = [(b - a) / 1000 for a, b in zip(paints, paints[1:])]

    def summary(values):
        p95 = sorted(values)[math.ceil(len(values) * .95) - 1]
        return f'n={len(values)} median={median(values):.2f} p95={p95:.2f} max={max(values):.2f}'

    print(f'Tiling {label} latency ms first={cold:.2f} warm {summary(samples)}')
    print(f'Tiling {label} warm paint intervals ms {summary(intervals)}')


subscription = keys.bus.signal_subscribe('org.gnome.Shell', 'org.a5os.TilingTiming', 'Paint',
                                         '/org/a5os/TilingTiming', None, Gio.DBusSignalFlags.NONE,
                                         painted)
clients = []
try:
    keys.tap(keys.ESC)
    settle(500)
    for side in ('Right', 'Left'):
        launch = GLib.get_monotonic_time()
        clients.append(subprocess.Popen([sys.executable, __file__, side]))
        wait_for_frame(launch, side)
        settle(400)
    keys.send(keys.SUPER, True)
    try:
        submit(ord('j'), 'Left', 702)
        report('focus', (RIGHT, 'Right', 702), (LEFT, 'Left', 702))
        submit(LEFT, 'Left', 702)
        report('resize', (ord('='), 'Left', 802), (ord('-'), 'Left', 702))
    finally:
        keys.send(keys.SUPER, False)
finally:
    keys.tap(keys.ESC)
    settle(200)
    keys.stop()
    keys.bus.signal_unsubscribe(subscription)
    for process in clients:
        process.terminate()
        process.wait(timeout=3)
    settle(300)
