"""Drag a fixture app from a real GTK result to the native A5OS dock."""
from pathlib import Path
import json
import os
import subprocess
import time

from gi.repository import Gio, GLib
from stock import until


def check_pinning(keys, log):
    assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
    assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'

    def favorites():
        return subprocess.check_output(
            ['gsettings', 'get', 'org.gnome.shell', 'favorite-apps'], text=True)

    def drag(x, y, cancel=False):
        # The private display is fixed at 1280x720. Move to the first row
        # and allow the dock time to reveal after crossing GTK's threshold.
        motion(keys, -2000, -2000)
        motion(keys, 480, 288)
        button(keys, True)
        try:
            motion(keys, -80, 20)
            time.sleep(.35)
            motion(keys, x - 400, y - 308)
            time.sleep(.25)
            if cancel:
                capture(keys, 'dock-drag')
                keys.tap(keys.ESC)
                time.sleep(.2)
        finally:
            button(keys, False)
        time.sleep(.25)
        assert not (Path.home() / 'launched').exists()

    before = favorites()
    keys.tap(keys.SUPER)
    until(log, 'lumen')
    time.sleep(.35)
    keys.type('smoke')
    time.sleep(.35)
    running, focused, length = snapshot(keys)
    assert length > 0 and not any(
        name.startswith(('io.github.lumen.Launcher', 'org.a5os.Dock'))
        for name in [*running, focused]), (running, focused)
    print('Lumen and the dock are absent from the running app list.')
    drag(200, 300)
    assert favorites() == before, 'Off-dock release pinned an app'
    drag(23, 355, cancel=True)
    assert favorites() == before, 'Escape pinned an app'
    # GTK normally consumes Escape during drag. Restore a known query.
    keys.send(0xffe3, True)
    keys.tap(ord('a'))
    keys.send(0xffe3, False)
    keys.type('smoke')
    time.sleep(.35)
    drag(23, 355)
    assert favorites().count('lumen-proof.desktop') == 1, favorites()
    assert favorites().count('io.github.lumen.Paperclip.desktop') == 1
    drag(23, 355)
    assert favorites().count('lumen-proof.desktop') == 1, 'Duplicate favorite'
    assert favorites().count('io.github.lumen.Paperclip.desktop') == 1
    keys.tap(keys.SUPER)
    until(log, 'unfocused')
    print('Dragging a result to the dock pinned it. Cancellation and outside drops left favorites alone.')


def dock_call(keys, method, args=None, interface='org.a5os.DockTest'):
    return keys.bus.call_sync(
        'org.gnome.Shell', '/' + interface.replace('.', '/'), interface,
        method, args, None, 0, 3000, None).unpack()


def geometry(keys):
    return json.loads(dock_call(keys, 'Geometry')[0])


def capture(keys, label):
    dock_call(keys, 'Capture', GLib.Variant('(s)', (label,)))


def snapshot(keys):
    return dock_call(keys, 'Snapshot', interface='org.a5os.Dock')


def motion(keys, dx, dy):
    keys._call('NotifyPointerMotionRelative', GLib.Variant('(dd)', (dx, dy)))
    time.sleep(.1)


def button(keys, pressed):
    keys._call('NotifyPointerButton', GLib.Variant('(ib)', (272, pressed)))
    time.sleep(.1)


def check_dock(keys, app):
    from windows import wait_for, make_window
    capture(keys, "dock-after-pin")
    wait_for(lambda: "lumen-proof.desktop" in Gio.Settings.new("org.gnome.shell").get_strv("favorite-apps"), "No pin update")
    settings = Gio.Settings.new('org.gnome.shell.extensions.dash-to-dock')
    settings.set_boolean('dock-fixed', True)
    settings.set_boolean('intellihide', False)
    settings.set_boolean('autohide', False)

    def position(side):
        settings.set_string('dock-position', side)
        Gio.Settings.sync()
        time.sleep(.5)
        docks = geometry(keys)
        capture(keys, 'dock-' + side.lower())
        assert len(docks) == 1, docks
        w = docks[0]
        assert w['dock'] and w['sticky'] and w['skip'] and not w['focused'], w
        assert w['visible'] and w['width'] > 0 and w['height'] > 0, w
        assert (w['width'] > w['height']) == (side in ('TOP', 'BOTTOM')), (side, w)
        distance = dict(LEFT=w['x'], TOP=w['y'], RIGHT=1280-w['x']-w['width'],
                        BOTTOM=720-w['y']-w['height'])[side]
        assert 0 <= distance < 64, (side, w)
        return w

    for side in ['BOTTOM', 'RIGHT', 'TOP', 'LEFT']:
        position(side)
    print('One non-focusable dock followed all four position settings.')
    shell = Gio.Settings.new('org.gnome.shell')
    shell.set_strv('favorite-apps', ['io.github.lumen.Paperclip.desktop'])
    Gio.Settings.sync()
    w = position('LEFT')
    motion(keys, -2000, -2000)
    motion(keys, w['x'] + w['width'] // 2, w['y'] + w['height'] // 2)
    button(keys, True)
    button(keys, False)
    proof = Path.home() / 'ordinary'
    wait_for(proof.exists, 'Clicking a pinned app did not launch it')
    proof.unlink()
    window = make_window(app, 'A5OS dock fixture')
    try:
        wait_for(lambda: 'io.github.lumen.Paperclip.desktop' in snapshot(keys)[0],
                 'Window missing from running apps')
        time.sleep(.3)
        capture(keys, 'dock-running')
        button(keys, True)
        button(keys, False)
        wait_for(lambda: not window.is_active(), 'Click did not minimize the active window')
        time.sleep(.3)
        button(keys, True)
        button(keys, False)
        wait_for(window.is_active, 'Click did not restore the minimized window')
        assert not proof.exists(), 'Click launched a duplicate'
        motion(keys, 400, 0)
        for key in ('dock-fixed', 'intellihide', 'autohide'):
            settings.reset(key)
        Gio.Settings.sync()
        window.maximize()
        wait_for(lambda: not geometry(keys)[0]['visible'], 'Maximized window did not hide dock')
        motion(keys, -2000, 0)
        wait_for(lambda: geometry(keys)[0]['visible'], 'Edge did not reveal dock')
        motion(keys, 400, 0)
        wait_for(lambda: not geometry(keys)[0]['visible'], 'Dock stayed over the maximized window')
        window.unmaximize()
        wait_for(lambda: geometry(keys)[0]['visible'], 'Dock did not return after unmaximizing')
        print('Intelligent hiding and edge reveal passed.')
    finally:
        window.destroy()
        window.get_display().sync()
        for key in ('dock-fixed', 'intellihide', 'autohide', 'dock-position'):
            settings.reset(key)
        Gio.Settings.sync()
    print('Click launched a favorite, minimized its window and restored it.')
