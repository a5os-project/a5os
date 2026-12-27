"""Exercise the overview in a disposable GNOME session using real input."""
import json
import os
from pathlib import Path
import subprocess
import time

from gi.repository import Gio, GLib
from keys import Keys
from pinning import button, dock_call, motion
from windows import Gtk, wait_for
from gi.repository import Gdk, GdkPixbuf

SHIFT, RIGHT, TAB = 0xffe1, 0xff53, 0xff09


def snapshot():
    return json.loads(dock_call(keys, 'Snapshot', interface='org.a5os.OverviewTest')[0])


def capture(label):
    dock_call(keys, 'Capture', GLib.Variant('(s)', ('overview-' + label,)), 'org.a5os.OverviewTest')


def pause(seconds=.4):
    end = time.monotonic() + seconds
    wait_for(lambda: time.monotonic() >= end, 'GTK event timeout')


def open_view():
    keys.send(keys.SUPER, True)
    keys.send(0xffe9, True)
    start = GLib.get_monotonic_time()
    keys.tap(0xff52)
    keys.send(0xffe9, False)
    keys.send(keys.SUPER, False)
    pause()
    state = snapshot()
    assert state['open'] and state['frame'] > start, state
    print(f"Overview first visible frame {(state['frame'] - start) / 1000:.1f} ms")


def window(title, text):
    win = Gtk.ApplicationWindow(application=app, title=title)
    win.set_default_size(710, 470)
    if text is None:
        view = Gtk.Picture.new_for_filename(
            'packages/a5os-desktop/usr/share/backgrounds/a5os/horizon-day.jpg')
        view.set_content_fit(Gtk.ContentFit.COVER)
    else:
        view = Gtk.TextView(left_margin=28, top_margin=24, monospace=True)
        view.get_buffer().set_text(text)
    win.set_child(view)
    win.present()
    wait_for(win.is_active, title)
    pause()
    return win


def center(bounds):
    return (bounds['x'] + bounds['width'] // 2, bounds['y'] + bounds['height'] // 2)


def point(x, y):
    for _ in range(4):
        px, py = snapshot()['pointer']
        if (px, py) == (x, y):
            return
        motion(keys, x - px, y - py)
    assert snapshot()['pointer'] == [x, y], snapshot()


def click(x, y):
    point(x, y)
    button(keys, True)
    button(keys, False)
    pause()


def real(title):
    return next(w for w in snapshot()['windows'] if w['title'] == title)


def drag(title, destination, during=None):
    state = snapshot()
    item = next(i for c in state['cards'] for i in c['items'] if i['title'] == title)
    x, y = center(item['bounds'])
    point(x, y)
    button(keys, True)
    try:
        dx, dy = center(state['cards'][destination-1]['bounds']) if destination else (20, 20)
        motion(keys, dx-x, dy-y)
        assert snapshot()['drag'], snapshot()
        if during:
            during()
            pause(.2)
    finally:
        button(keys, False)
    pause()


def disable():
    settings = Gio.Settings.new('org.gnome.shell')
    assert settings.set_strv('disabled-extensions', ['overview@a5os'])
    Gio.Settings.sync()
    wait_for(lambda: snapshot()['normal'], 'Disabling did not release modal')


def enable():
    settings = Gio.Settings.new('org.gnome.shell')
    assert settings.set_strv('disabled-extensions', [])
    Gio.Settings.sync()
    pause()


def sample(label):
    capture(label)
    rect = snapshot()['cards'][0]['items'][0]['bounds']
    x, y = center(rect)
    image = GdkPixbuf.Pixbuf.new_from_file(str(Path.home() / f'overview-{label}.png'))
    return image.new_subpixbuf(x, y, 4, 4).get_pixels()


def check():
    keys.tap(keys.ESC)
    pause()
    one = window('Field notes', 'Coastal trail\n\n  Harbor\n  Lighthouse\n  North overlook')
    open_view()
    assert len(snapshot()['cards']) == 5 and snapshot()['selected'] == 1
    before = sample('before')
    one.get_child().add_css_class('night')
    pause()
    assert before != sample('after'), 'Repaint did not reach the live clone'
    drag('Field notes', 2, lambda: keys.tap(keys.ESC))
    assert snapshot()['open'] and real('Field notes')['workspace'] == 1
    drag('Field notes', None)
    assert real('Field notes')['workspace'] == 1
    drag('Field notes', 2)
    assert real('Field notes')['workspace'] == 2 and snapshot()['active'] == 1, snapshot()
    capture('early')
    print('Overview live repaint, Escape, outside release and drag to workspace 2 passed')
    keys.tap(keys.ESC)
    pause()
    assert snapshot()['normal'], snapshot()
    click(16, 14)
    assert snapshot()['open'], snapshot()
    keys.tap(RIGHT)
    keys.tap(TAB)
    keys.send(SHIFT, True)
    keys.tap(RIGHT)
    keys.send(SHIFT, False)
    pause()
    assert real('Field notes')['workspace'] == 3, snapshot()
    keys.tap(TAB)
    keys.tap(keys.ENTER)
    pause(.6)
    assert snapshot()['active'] == 3 and real('Field notes')['focus'], snapshot()
    print('Overview Activities button, keyboard move and window activation passed')

    photo = window('Horizon — Day', None)
    code = window('route.py', 'from pathlib import Path\n\n\ndef waypoints(route):\n'
                  '    for line in Path(route).read_text().splitlines():\n'
                  '        yield line.split(",")\n\n\nfor location, time in waypoints("coast.csv"):\n'
                  '    print(time, location)')
    open_view()
    drag('Horizon — Day', 1)
    drag('Field notes', 4)
    point(30, 30)
    pause()
    capture('final')
    drag('route.py', 2, code.close)
    assert snapshot()['open'] and not snapshot()['drag']
    assert not snapshot()['cards'][2]['items'], snapshot()
    click(*center(snapshot()['cards'][0]['items'][0]['bounds']))
    assert snapshot()['active'] == 1 and real('Horizon — Day')['focus'], snapshot()
    open_view()
    click(*center(snapshot()['cards'][4]['bounds']))
    assert snapshot()['active'] == 5, snapshot()
    open_view()
    keys.tap(ord('1'))
    pause(.6)
    assert snapshot()['active'] == 1
    print('Overview source close during drag, window click, workspace click and number key passed')
    open_view()
    drag('Horizon — Day', 2, disable)
    assert real('Horizon — Day')['workspace'] == 1
    click(16, 14)
    assert snapshot()['stock'], snapshot()
    keys.tap(keys.ESC)
    pause(.6)
    enable()
    open_view()
    print('Overview disable during drag, stock Activities restoration and re-enable passed')
    subprocess.run(['gdctl', 'set', '-L', '-M', 'Meta-0', '--primary',
                    '-L', '-M', 'Meta-1', '--right-of', 'Meta-0'], check=True)
    pause(.7)
    assert snapshot()['normal'] and not snapshot()['open'], snapshot()
    keys.send(keys.SUPER, True)
    keys.send(SHIFT, True)
    keys.tap(RIGHT)
    keys.send(SHIFT, False)
    keys.send(keys.SUPER, False)
    pause(.6)
    assert real('Horizon — Day')['monitor'] == 1, snapshot()
    open_view()
    assert not snapshot()['cards'][0]['items'], snapshot()
    drag('Field notes', 5)
    assert real('Field notes')['monitor'] == 0 and real('Field notes')['workspace'] == 5
    assert real('Horizon — Day')['monitor'] == 1
    keys.tap(keys.ESC)
    pause()
    print('Overview display change, secondary display exclusion and monitor preservation passed')
    subprocess.run(['gdctl', 'set', '-L', '-M', 'Meta-1', '--primary',
                    '--transform', '90'], check=True)
    pause(.7)
    open_view()
    capture('portrait')
    keys.tap(keys.ESC)
    pause()
    photo.close()
    one.close()


assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
app = Gtk.Application(application_id='org.a5os.OverviewFixture')
app.register(None)
css = Gtk.CssProvider()
css.load_from_string('textview { font-size: 19px; } textview.night { color: #b6e4ff; } textview.night text { background: #17213a; }')
Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, 600)
keys = Keys()
try:
    check()
finally:
    keys.stop()
