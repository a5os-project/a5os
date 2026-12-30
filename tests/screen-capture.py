"""Exercise the packaged screenshot picker with private Mutter input."""
from pathlib import Path
import json
import os
import struct
import subprocess
import sys
import time

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
gi.require_version('GdkPixbuf', '2.0')
from gi.repository import Gio, GLib, Gtk, Gdk, GdkPixbuf
from keys import Keys

assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test' and not os.getenv('DISPLAY')
bus = Gio.bus_get_sync(Gio.BusType.SESSION)
owner, = bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
                       'GetConnectionUnixProcessID', GLib.Variant('(s)', ('org.gnome.Mutter.RemoteDesktop',)),
                       None, 0, 3000, None).unpack()
assert owner == int(sys.argv[1])
keys = Keys()
PRINT = 0xff61
folder = Path.home() / 'Pictures/Screenshots'


def move(dx, dy):
    keys._call('NotifyPointerMotionRelative', GLib.Variant('(dd)', (dx, dy)))
    time.sleep(.15)


def button(pressed):
    keys._call('NotifyPointerButton', GLib.Variant('(ib)', (272, pressed)))
    time.sleep(.15)


def output(count, size):
    for _ in range(60):
        files = sorted(folder.glob('screenshot-*.png'), key=lambda p: p.stat().st_mtime_ns)
        if len(files) == count:
            break
        time.sleep(.1)
    assert len(files) == count, files
    png = files[-1].read_bytes()
    assert struct.unpack('>II', png[16:24]) == size, (files, struct.unpack('>II', png[16:24]))
    assert files[-1].stat().st_mode & 0o077 == 0
    return png


def pump(seconds):
    loop = GLib.MainLoop()
    GLib.timeout_add(int(seconds * 1000), loop.quit)
    loop.run()


def clipboard():
    received = []

    def ready(clip, result):
        texture = clip.read_texture_finish(result)
        received.append(texture.save_to_png_bytes().get_data())
    Gdk.Display.get_default().get_clipboard().read_texture_async(None, ready)
    for _ in range(25):
        pump(.1)
        if received:
            return received[0]
    raise AssertionError('No image in the private Wayland clipboard')


def ctrl(letter, shift=False):
    keys.send(0xffe3, True)
    if shift:
        keys.send(0xffe1, True)
    keys.tap(ord(letter))
    if shift:
        keys.send(0xffe1, False)
    keys.send(0xffe3, False)


def black_pixels(png):
    stream = Gio.MemoryInputStream.new_from_bytes(GLib.Bytes.new(png))
    image = GdkPixbuf.Pixbuf.new_from_stream(stream, None)
    data = image.get_pixels()
    channels, stride = image.get_n_channels(), image.get_rowstride()
    black = b'\0\0\0\xff' if image.get_has_alpha() else b'\0\0\0'
    return sum(data[i:i + channels] == black
               for row in range(0, len(data), stride)
               for i in range(row, row + image.get_width() * channels, channels))


def click():
    button(True)
    button(False)


def measure_drags():
    from statistics import median, quantiles

    def receive(name):
        path = Path.home() / name
        deadline = time.monotonic() + 10
        while not path.exists():
            assert time.monotonic() < deadline, name
            time.sleep(.005)
        value = json.loads(path.read_text())
        path.unlink()
        return value

    monitor = Gdk.Display.get_default().get_monitors().get_item(0)
    print(f'Drag display {monitor.get_refresh_rate() / 1000:g} Hz, scale {monitor.get_scale():g}')
    for run in range(4):
        move(1, 1)
        move(-10000, -10000)
        move(120, 100)
        start = GLib.get_monotonic_time()
        keys.tap(PRINT)
        first = receive('first-frame')
        button(True)
        begin = GLib.get_monotonic_time()
        samples = 0
        while GLib.get_monotonic_time() - begin < GLib.USEC_PER_SEC:
            keys._call('NotifyPointerMotionRelative', GLib.Variant('(dd)', (1., .55)))
            samples += 1
            time.sleep(.001)
        button(False)
        frames = [t for t in receive('frames') if begin <= t < begin + GLib.USEC_PER_SEC]
        intervals = [(b - a) / 1000 for a, b in zip(frames, frames[1:])]
        assert len(intervals) > 2
        print(f'Drag {run+1}  first frame {(first-start)/1000:.1f} ms  '
              f'{samples} motions  {len(frames)} updates  median {median(intervals):.2f} ms  '
              f'p95 {quantiles(intervals, n=20)[-1]:.2f} ms')
        pump(.4)


try:
    keys.tap(keys.ESC)
    pump(.6)
    if os.getenv('A5OS_CAPTURE_DRAG_TEST'):
        measure_drags()
        sys.exit(0)
    move(1, 1)
    move(-2000, -2000)
    move(240, 200)
    keys.tap(PRINT)
    pump(1.1)
    button(True)
    move(320, 180)
    button(False)
    original = output(1, (320, 180))
    pump(.6)
    # Hover the real GNOME banner to reveal Open and Edit, then choose Edit.
    x, y = json.loads((Path.home() / 'banner').read_text())
    move(x - 560, y - 380)
    pump(1.1)
    edit_x, edit_y = json.loads((Path.home() / 'edit').read_text())
    move(edit_x - x, edit_y - y)
    click()
    pump(1.6)
    keys.tap(ord('x'))
    move(570 - edit_x, 340 - edit_y)
    button(True)
    move(130, 75)
    button(False)
    ctrl('z')
    ctrl('z', shift=True)
    keys.tap(keys.ENTER)
    annotated = output(2, (320, 180))
    assert black_pixels(annotated) > black_pixels(original) + 1000
    pump(.6)

    # A real focused client reads back the exported clipboard after a5snap exits.
    window = Gtk.Window(title='a5snap test window', decorated=False)
    window.set_default_size(448, 288)
    window.set_child(Gtk.Label(label='Frozen window'))
    window.present()
    pump(1.1)
    data = clipboard()
    assert struct.unpack('>II', data[16:24]) == (320, 180)
    # Shift must keep the full display private until the user exports it.
    keys.tap(PRINT)
    pump(1.1)
    ctrl('a', shift=True)
    pump(1.)
    keys.tap(keys.ESC)
    pump(.6)
    assert len(list(folder.glob('*.png'))) == 2
    assert clipboard() == data

    # Tab selects the topmost window even when the pointer is over the desktop.
    keys.tap(PRINT)
    pump(1.1)
    keys.tap(0xff09)
    keys.tap(keys.ENTER)
    output(3, (448, 288))
    pump(.55)
    window.destroy()
    pump(.4)
    keys.tap(PRINT)
    pump(1.1)
    click()
    output(4, (1280, 720))
    pump(.5)
    keys.tap(PRINT)
    pump(1.1)
    keys.tap(PRINT)
    pump(.4)
    subprocess.run(['a5snap', 'region'], check=True)
    pump(1.1)
    keys.tap(keys.ESC)
    pump(.5)
    assert len(list(folder.glob('*.png'))) == 4

    # Present three known, overlapping views under the live scroll guide.
    win = Gtk.Window(title="Scrolling test")
    area = Gtk.Picture()

    def scroll_to(top):
        data = b''.join(bytes((y * 23 % 251, y * 13 % 71, 100)) * 1280
                        for y in range(top, top + 720))
        texture = Gdk.MemoryTexture.new(1280, 720, Gdk.MemoryFormat.R8G8B8,
                                        GLib.Bytes.new(data), 1280 * 3)
        area.set_paintable(texture)

    scroll_to(0)
    win.set_child(area)
    win.fullscreen()
    win.present()
    pump(1.2)
    move(1, 1)
    move(-2000, -2000)
    move(310, 210)
    keys.tap(PRINT)
    pump(1.2)
    keys.tap(ord('s'))
    button(True)
    move(480, 300)
    button(False)
    pump(1.3)
    scroll_to(90)
    pump(.8)
    scroll_to(220)
    pump(.9)
    keys.tap(PRINT)
    pump(1.5)
    keys.tap(keys.ENTER)
    output(5, (480, 520))
    win.destroy()

    subprocess.run(['gnome-extensions', 'disable', 'screen-capture@a5os'], check=True)
    pump(.5)
    active = subprocess.check_output(['gnome-extensions', 'list', '--active'], text=True)
    assert 'screen-capture@a5os' not in active
    assert subprocess.run(['a5snap'], capture_output=True).returncode != 0
finally:
    keys.stop()
