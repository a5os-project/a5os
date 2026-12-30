"""Drive real GTK clients through Mutter in a private Wayland session."""
import json
import os
from pathlib import Path
import time
import sys
import commands
import advanced
import lifecycle
import gi
from PIL import Image
gi.require_version('Gtk', '4.0')
from gi.repository import Gio, GLib, Gtk
from keys import Keys
from pinning import button, motion

assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
keys = Keys()
app = Gtk.Application(application_id='org.a5os.TilingFixture')
app.register(None)


def settle(seconds=.22):
    context = GLib.MainContext.default()
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while context.pending():
            context.iteration(False)
        time.sleep(.005)


def call(method, args=None):
    return keys.bus.call_sync('org.gnome.Shell', '/org/a5os/TilingTest',
                              'org.a5os.TilingTest', method, args, None, 0, 3000, None).unpack()


def state():
    return json.loads(call('Geometry')[0])


def capture(label):
    settle()
    call('Capture', GLib.Variant('(s)', (label,)))


def check_border(title, contrast=False):
    s = state()
    assert s['focus'] == title, s
    bounds = [s['windows'][title][key] for key in ('x', 'y', 'width', 'height')]
    assert s['borders'] == [dict(title=title, rect=bounds, reactive=False, contrast=contrast)], s


def border_color(title, label, thickness=2):
    capture(label)
    x, y, width, height = rect(title)
    with Image.open(Path.home() / f'tiling-{label}.png') as image:
        # Sample inwards from every edge, away from rounded corners.
        color = image.getpixel((x, y + height // 2))
        for i in range(thickness + 1):
            for point in [(x + i, y + height // 2), (x + width - 1 - i, y + height // 2),
                          (x + width // 2, y + i), (x + width // 2, y + height - 1 - i)]:
                assert (image.getpixel(point) == color) == (i < thickness), (label, point, color)
        return color


def chord(key, shift=False):
    keys.send(keys.SUPER, True)
    if shift:
        keys.send(0xffe1, True)
    keys.tap(ord(key) if isinstance(key, str) else key)
    if shift:
        keys.send(0xffe1, False)
    keys.send(keys.SUPER, False)
    settle()


def window(title, body):
    win = Gtk.ApplicationWindow(application=app, title=title)
    win.set_default_size(580, 420)
    win.set_titlebar(Gtk.HeaderBar())
    view = Gtk.TextView(left_margin=30, top_margin=26, right_margin=30,
                        wrap_mode=Gtk.WrapMode.WORD, pixels_below_lines=8)
    view.get_buffer().set_text(body)
    win.set_child(view)
    win.present()
    settle(.4)
    assert state()['focus'] == title, state()
    return win


def point(x, y):
    # Mutter can stop a single relative motion on a monitor boundary.
    for _ in range(3):
        px, py, _ = state()['pointer']
        if (px, py) == (x, y):
            return
        motion(keys, x - px, y - py)
    assert state()['pointer'][:2] == [x, y], state()


def drag(title, x, y, offset=24):
    w = state()['windows'][title]
    sx, sy = w['x'] + w['width'] // 2, w['y'] + offset
    point(sx - 20, sy)
    point(sx, sy)
    settle(.2)
    button(keys, True)
    settle(.1)
    motion(keys, 32, 30)
    settle(.12)
    point(x, y)
    settle()


def resize(title, cancel):
    x, y, width, height = rect(title)
    point(x + width - 50, y + height // 2)
    keys.send(keys.SUPER, True)
    keys._call('NotifyPointerButton', GLib.Variant('(ib)', (273, True)))
    settle()
    motion(keys, -80, 0)
    settle()
    assert rect(title)[2] == width - 80 and state()['preview'] is None, state()
    check_border(title)
    if cancel:
        keys.tap(keys.ESC)
        settle()
    keys._call('NotifyPointerButton', GLib.Variant('(ib)', (273, False)))
    keys.send(keys.SUPER, False)
    settle()


def rect(name):
    w = state()['windows'][name]
    return (w['x'], w['y'], w['width'], w['height'])


def drop():
    button(keys, False)
    settle()
    assert state()['preview'] is None, state()


def check_restoration(packing, notes, panel, half):
    left, right = packing.get_title(), notes.get_title()
    packing.maximize()
    settle()
    assert not state()['borders'], state()
    settings = Gio.Settings.new('org.a5os.tiling')
    settings.set_boolean('border-maximized', True)
    Gio.Settings.sync()
    settle()
    check_border(left)
    settings.reset('border-maximized')
    Gio.Settings.sync()
    chord(0xff08, True)
    assert packing.is_maximized() and rect(left) == (0, panel, 1440, 900 - panel), state()
    packing.unmaximize()
    settle()
    assert rect(left) == (0, panel, 720, 900 - panel), state()
    packing.fullscreen()
    settle()
    chord(0xff08, True)
    assert packing.is_fullscreen() and not state()['borders'], state()
    packing.unfullscreen()
    settle()
    assert rect(left) == half, state()
    check_border(left)
    neighbor = rect(right)
    notes.minimize()
    settle()
    chord('=')
    assert rect(left)[2] == 802 and rect(right) == neighbor, state()
    chord(0xff08, True)
    assert rect(right) == neighbor, state()
    call('Unminimize', GLib.Variant('(s)', (right,)))
    settle()
    divider = rect(left)[2]
    assert rect(right) == (divider, panel, 1440 - divider, 900 - panel), state()
    packing.present()
    settle()
    chord(0xff08, True)
    assert rect(right) == (826, panel + 12, 602, half[3]), state()
    chord('-')
    assert rect(left) == half and rect(right) == neighbor, state()
    print('Tiling applied changed gaps on return from maximize, fullscreen and minimize.')


def check_preview(left, right, panel, half):
    # The titlebar stops moving before the pointer reaches the top edge.
    chord(0xff08, True)
    drag(left, 360, panel + 33, offset=36)
    point(360, 5)
    settle()
    assert (state()['preview'] or '').startswith('Fill work area'), state()
    point(360, panel + 33)
    settle()
    assert state()['preview'] is None, state()
    point(360, 5)
    settle()
    assert rect(left) == (0, panel, 720, 900 - panel), state()
    drop()
    assert rect(left) == (0, panel, 1440, 900 - panel), state()
    drag(left, 2, 400)
    drop()
    chord(0xff08, True)
    assert rect(left) == half, state()

    # The sixth step would force the client below its minimum width.
    for _ in range(5):
        chord('-')
    assert rect(left)[2] == 202, state()
    previous = state()['windows']
    chord('-')
    assert state()['windows'] == previous, state()
    settings = Gio.Settings.new('org.a5os.tiling')
    settings.set_boolean('show-dimensions', True)
    Gio.Settings.sync()
    drag(left, 2, 400)
    assert state()['detail'] == f'202 × {half[3]}' and not state()['clipped'], state()
    capture('narrow')
    settings.reset('show-dimensions')
    Gio.Settings.sync()
    drop()
    for _ in range(5):
        chord('=')
    assert rect(left) == half and rect(right)[0] == 726, state()
    print('Tiling tracked a clamped titlebar and kept narrow snap dimensions readable.')


def run():
    keys.tap(keys.ESC)
    settle(.5)
    left, right, third = 'Packing list', 'Field notes', 'Weather'
    notes = window(right, 'North Atlantic  /  Day 03\n\nThe ferry leaves at first light.\n'
                          'Bring a spare battery for the camera.\n\n06:15    Meet at the harbour\n'
                          '07:00    Depart for the islands\n09:30    Walk the headland')
    packing = window(left, 'On deck\n\n☑   Windproof jacket\n☑   Map and compass\n'
                           '☐   Binoculars\n☐   Camera and batteries\n☐   Thermos')
    original = rect(left)
    check_border(left)
    panel = state()['area'][0]['y']
    half = (12, panel + 12, 702, 900 - panel - 24)
    chord('j')
    assert rect(left) == half and rect(right)[0] == 726, state()
    check_border(left)
    interface = Gio.Settings.new('org.gnome.desktop.interface')
    assert interface.set_string('accent-color', 'blue')
    Gio.Settings.sync()
    blue = border_color(left, 'blue')
    assert interface.set_string('accent-color', 'orange')
    Gio.Settings.sync()
    orange = border_color(left, 'early')
    assert blue[2] > blue[0] and orange[0] > orange[2], (blue, orange)
    print('Tiling painted two pixels on all four edges and updated the live accent.')
    check_restoration(packing, notes, panel, half)
    check_preview(left, right, panel, half)
    chord(0xff53)  # Right
    check_border(right)
    capture('focus-right')
    chord(0xff51, True)  # Shift+Left
    assert rect(right) == half and state()['focus'] == right, state()
    chord(0xff53, True)
    chord(0xff51)
    assert rect(left) == half and state()['focus'] == left, state()
    chord(0xff52)  # Up with no neighbor leaves focus alone
    assert state()['focus'] == left, state()
    chord('=')
    assert rect(left)[2] == 802 and rect(right)[2] == 602, state()
    chord('-')
    assert rect(left) == half, state()
    chord('j')
    assert rect(left)[2] == 1416 and rect(right)[1] > 420, state()
    height = rect(left)[3]
    chord('=', True)
    assert rect(left)[3] == height + 100 and rect(right)[3] == height - 100, state()
    chord('-', True)
    chord('j')
    assert rect(left) == half, state()
    print('Tiling split, directional focus, swap and 100 px divider moves passed.')
    chord(0xff08, True)
    assert rect(left) == (0, panel, 720, 900 - panel), state()
    check_border(left)
    chord(0xff08, True)
    settings = Gio.Settings.new('org.a5os.tiling')
    assert settings.set_int('gap-size', 24)
    Gio.Settings.sync()
    settle()
    assert rect(left)[0] == 24 and rect(right)[0] == 732, state()
    settings.reset('gap-size')
    Gio.Settings.sync()
    settle()
    chord('p')
    assert rect(left)[2:] == original[2:] and rect(left)[0] > 12, state()
    # The neighbor fits the full slot but not the centered window's frame.
    notes.set_size_request(640, 200)
    settle()
    chord(0xff53, True)
    assert rect(right) == half and rect(left)[0] > 726, state()
    check_border(left)
    chord(0xff51, True)
    notes.set_size_request(-1, -1)
    settle()
    chord('p')
    assert rect(left) == half, state()
    chord('o')
    assert state()['windows'][left]['sticky'], state()
    chord(0xff08, True)
    assert state()['windows'][left]['sticky'], state()
    chord(0xff08, True)
    chord('o')
    assert not state()['windows'][left]['sticky'] and rect(left) == half, state()
    chord('t')
    assert rect(left) == original, state()
    chord('o')
    chord('p')
    assert not state()['windows'][left]['sticky'] and rect(left)[2:] == original[2:], state()
    chord('p')
    assert rect(right) == half and rect(left)[0] == 726, state()
    chord(0xff51, True)
    chord('t')
    assert rect(left) == original and rect(right)[0] == 726, state()
    print('Tiling gaps, pseudo, pop, unpin and floating restoration passed.')
    drag(left, 2, 400)
    assert state()['preview'] == f'Left   ·   {half[2]} × {half[3]}', state()
    capture('preview')
    drop()
    assert rect(left) == half, state()
    chord('=')
    chord(0xff53)
    drag(right, 1435, 400)
    assert '602 ×' in (state()['preview'] or ''), state()
    drop()
    assert rect(right)[0] == 826 and rect(right)[2] == 602, state()
    drag(right, 1435, 899)
    assert state()['preview'].startswith('Bottom right'), state()
    keys.tap(keys.ESC)
    settle()
    drop()
    assert rect(right)[0] == 826 and rect(right)[2] == 602, state()
    print('Tiling pointer preview, drop, adaptive snap and Escape passed.')
    drag(right, 2718, 798)
    assert 'Bottom right' in (state()['preview'] or ''), state()
    assert state()['outline'] == [2086, 406, 622, 382], state()
    # Leaving an edge clears the target. Escape after crossing the seam
    # must restore the exact original monitor, divider and saved tile.
    point(2050, 410)
    settle()
    assert state()['preview'] is None, state()
    point(2718, 798)
    settle()
    assert state()['outline'] == [2086, 406, 622, 382], state()
    keys.tap(keys.ESC)
    settle()
    drop()
    assert rect(right) == (826, panel + 12, 602, half[3]), state()
    drag(right, 2718, 798)
    drop()
    assert rect(right) == (2086, 406, 622, 382), state()
    check_border(right)
    chord(0xff51)
    check_border(left)
    chord(0xff53, True)
    assert rect(left) == (2086, 406, 622, 382), state()
    chord(0xff51, True)
    assert rect(right) == (2086, 406, 622, 382), state()
    chord(0xff53)
    drag(right, 1435, 450)
    drop()
    assert rect(right)[0] == 826, state()
    print('Tiling second monitor work area, focus and swap passed.')
    weather = window(third, 'Wednesday\n\n08:00    Clear skies\n12:00    Light breeze\n16:00    Cloud cover')
    chord('l')
    assert all(rect(w)[2] == 464 for w in (left, right, third)), state()
    chord('l')
    assert rect(right) == half and rect(left)[1] < rect(third)[1], state()
    capture('nested')
    chord(0xff51)
    assert state()['focus'] == right, state()
    chord('j')
    assert rect(right)[2] == 1416 and rect(left)[1] == rect(third)[1], state()
    chord('j')
    assert rect(right) == half, state()
    chord('=')
    assert rect(left)[0] == rect(third)[0] == 826, state()
    drag(right, 2, 400)
    assert state()['outline'] == [12, panel + 12, 802, half[3]], state()
    drop()
    assert rect(right)[2] == 802, state()
    chord(0xff53)
    if state()['focus'] == left:
        chord(0xff54)
    assert state()['focus'] == third, state()
    chord('=', True)
    drag(third, 1435, 896)
    assert state()['preview'].startswith('Bottom right'), state()
    outline = state()['outline']
    assert outline == [826, 372, 602, 516], state()
    capture('final')
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    a11y.set_boolean('high-contrast', True)
    Gio.Settings.sync()
    settle(.4)
    assert state()['contrast'] and state()['outline'] == outline, state()
    check_border(third, contrast=True)
    capture('contrast')
    a11y.reset('high-contrast')
    Gio.Settings.sync()
    settle(.4)
    assert not state()['contrast'], state()
    drop()
    assert list(rect(third)) == outline, state()
    print('Tiling subdivided edge, resized corner, live high contrast and preview geometry passed.')
    # Fill the primary display, then pull the wide window off the top edge.
    drag(third, 720, 2)
    assert state()['outline'] == [12, panel + 12, 1416, half[3]], state()
    drop()
    drag(third, 720, 320)
    assert state()['preview'] is None, state()
    drop()
    x, y, width, height = rect(third)
    assert (width, height) == original[2:], state()
    assert abs(x + width // 2 - 720) <= 1 and y == 296, state()
    print('Tiling restored the saved size under the titlebar grab.')
    chord('t')
    shell = Gio.Settings.new('org.gnome.shell')
    shell.set_strv('disabled-extensions', ['tiling@a5os'])
    Gio.Settings.sync()
    settle(.4)
    previous = rect(third)
    assert previous[2:] == original[2:], state()
    assert not state()['borders'], state()
    chord('t')
    assert rect(third) == previous, state()
    shell.reset('disabled-extensions')
    Gio.Settings.sync()
    settle(.4)
    check_border(third)
    chord('j')
    assert rect(third) == half, state()
    print('Tiling layouts, corner and extension disable/re-enable passed.')
    resize(third, cancel=True)
    assert rect(third) == half, state()
    chord(0xff08, True)
    assert rect(third) == (0, panel, 720, 900 - panel), state()
    chord(0xff08, True)
    resize(third, cancel=False)
    resized = rect(third)
    assert resized[2] == half[2] - 80, state()
    chord(0xff08, True)
    assert rect(third) == resized, state()
    chord(0xff08, True)
    chord('t')
    assert rect(third)[2] == half[2], state()
    chord('t')
    assert rect(third) == resized, state()
    chord('t')
    print('Tiling cancelled a manual resize and restored a committed resize after retiling.')
    wide = window('Wide', 'Large minimum size')
    wide.set_size_request(750, 200)
    settle(.4)
    previous = state()['windows']
    chord('j')
    assert state()['windows'] == previous, state()
    wide.close()
    settle()
    print('Tiling rejected an undersized split without moving neighbors.')
    check_border(third)
    chord('o')
    weather.set_size_request(950, 200)
    settle()
    popped = state()['windows'][third]
    assert popped['sticky'], state()
    chord('p')
    assert state()['windows'][third] == popped, state()
    chord('o')
    assert not state()['windows'][third]['sticky'] and rect(third)[2] >= 950, state()
    floating = rect(third)
    chord(0xff08, True)
    assert rect(third) == floating, state()
    print('Tiling restored an enlarged pop-out as a floating window when it outgrew its tile.')
    weather.close()
    settle()
    chord(0xff08, True)
    assert third not in state()['windows'], state()
    check_border(state()['focus'])
    print('Tiling handled closing a client and changing the gaps.')
    packing.present()
    settle()
    chord('o')
    assert state()['windows'][left]['sticky'], state()
    packing.set_resizable(False)
    settle()
    chord('o')
    assert not state()['windows'][left]['sticky'], state()
    print('Tiling unpinned a pop-out after its client disabled resizing.')
    packing.close()
    notes.close()
    settle()
    assert not state()['borders'], state()


try:
    run()
    commands.run(sys.modules[__name__])
    keys.tap(keys.ESC)
    settle(.4)
    advanced.run(sys.modules[__name__])
    lifecycle.run(sys.modules[__name__])
finally:
    keys.tap(keys.ESC)
    settle(.2)
    keys.stop()
    settle(.3)
