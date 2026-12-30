"""Real GTK windows and keyboard input on disposable Wayland outputs."""
import json
import os
from pathlib import Path
import subprocess
import time

import gi
gi.require_version('Gtk', '4.0')
gi.require_version('Gdk', '4.0')
from gi.repository import Gdk, Gio, GLib, Gtk
from keys import Keys
from pinning import button, motion

ALT, SHIFT, TAB = 0xffe9, 0xffe1, 0xff09
ART = Path('packages/a5os-desktop/usr/share/backgrounds/a5os')


def probe(method='State', args=None):
    return keys.bus.call_sync(
        'org.gnome.Shell', '/org/a5os/SwitcherTest', 'org.a5os.SwitcherTest',
        method, args, None, 0, 5000, None).unpack()


def pause(seconds):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        while GLib.MainContext.default().iteration(False):
            pass
        time.sleep(.005)


def expect(**wanted):
    end = time.monotonic() + 4
    while time.monotonic() < end:
        pause(.04)
        state = json.loads(probe()[0])
        if all(state.get(key) == value for key, value in wanted.items()):
            return state
    raise AssertionError((wanted, state))


def fixture(title, icon, child):
    name = 'org.a5os.Test' + icon.replace('-', '')
    app = Gtk.Application(application_id=name)
    app.register(None)
    window = Gtk.ApplicationWindow(application=app, title=title, default_width=690, default_height=420)
    window.set_titlebar(Gtk.HeaderBar())
    window.set_child(child)
    window.present()
    expect(focus=title)
    return window


def folder_view(names):
    folders = Gtk.Box(spacing=34, halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
    for name in names:
        column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        icon = 'folder-' + name.lower() if name in ['Documents', 'Music', 'Pictures', 'Videos'] else 'folder'
        column.append(Gtk.Image(icon_name=icon, pixel_size=68))
        column.append(Gtk.Label(label=name))
        folders.append(column)
    return folders


def run():
    keys.tap(keys.ESC)
    pause(.6)
    calculator = fixture('Other workspace', 'org.a5os.Calculator', Gtk.Label(label='42')).get_application()
    probe('Move', GLib.Variant('(sii)', ('Other workspace', 1, 0)))
    pause(.2)
    notes = Gtk.Label(xalign=0, yalign=0, margin_top=40, margin_start=54)
    notes.set_markup('<span size="xx-large"><b>Weekend in Copenhagen</b></span>\n\n'
                     'Saturday   ·   Cycle along the harbour\n\n'
                     'Sunday      ·   Visit the botanical garden')
    weekend = fixture('Weekend plans', 'org.a5os.Editor', notes)
    picture = Gtk.Picture.new_for_filename(str(ART / 'horizon-day.jpg'))
    day = fixture('Horizon — Day', 'org.a5os.Preview', picture)
    folders = folder_view(['Documents', 'Music', 'Pictures', 'Videos'])
    home = fixture('Home', 'io.github.andershfranzen.Harbor', folders)
    pause(.5)
    keys.send(ALT, True)
    keys.tap(TAB)
    state = expect(popup='Horizon', selected='Horizon — Day', blurred=True, light=False, previews=3)
    assert state['accessible'] == state['highlighted'] == ['Horizon — Day']
    assert state['previewWidth'] == 320, state
    assert state['app'] == 'Image Viewer'
    assert state['previews'] == state['cards'] == 3
    assert state['titles'] == ['Home', 'Horizon — Day', 'Weekend plans']
    print('Switcher showed three windows on workspace 1 and excluded workspace 2')
    pause(.3)
    probe('Capture', GLib.Variant('(s)', ('switcher',)))
    # Resize the live source from landscape to portrait under the grab.
    day.set_default_size(360, 675)
    pause(.4)
    resized = expect(selected='Horizon — Day')
    w, h = resized['source']
    pw, ph = resized['preview']
    assert w < h and abs(pw - ph * w / h) <= 1, resized
    assert resized['bounds'] == state['bounds'], resized
    day.set_default_size(690, 420)
    keys._call('NotifyPointerAxisDiscrete', GLib.Variant('(ui)', (0, 1)))
    expect(selected='Weekend plans', accessible=['Weekend plans'])
    keys._call('NotifyPointerAxisDiscrete', GLib.Variant('(ui)', (0, -1)))
    expect(selected='Horizon — Day')
    print('Switcher preserved preview aspect ratio and handled wheel input')

    # A click over the third card during dismissal used to activate it even
    # after Escape. The pointer is outside all fixture windows here.
    x, y = state['pointer']
    motion(keys, 1200 - x, 445 - y)
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    for pressed in (True, False):
        keys._call('NotifyPointerButton', GLib.Variant('(ib)', (272, pressed)))
    expect(popup=None, focus='Home')
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(selected='Horizon — Day')
    keys.send(ALT, False)
    for pressed in (True, False):
        keys._call('NotifyPointerButton', GLib.Variant('(ib)', (272, pressed)))
    expect(popup=None, focus='Horizon — Day')
    print('Switcher ignored clicks on fading cards after cancel and acceptance')

    keys.send(ALT, True)
    keys.send(SHIFT, True)
    keys.tap(TAB)
    keys.send(SHIFT, False)
    expect(popup='Horizon', selected='Weekend plans', focus='Horizon — Day')
    keys.tap(TAB)
    expect(selected='Horizon — Day')
    keys.send(SHIFT, True)
    keys.tap(TAB)
    keys.send(SHIFT, False)
    expect(selected='Weekend plans')
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Horizon — Day')
    print('Switcher forward, reverse, wrap and cancel passed')

    interface = Gio.Settings.new('org.gnome.desktop.interface')
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(selected='Home', light=False)
    interface.set_string('color-scheme', 'prefer-light')
    for contrast, label in [(False, 'light'), (True, 'contrast'), (False, None)]:
        a11y.set_boolean('high-contrast', contrast)
        Gio.Settings.sync()
        expect(popup='Horizon', selected='Home', accessible=['Home'], previews=3,
               contrast=contrast, blurred=not contrast, light=not contrast)
        if label:
            pause(.3)
            probe('Capture', GLib.Variant('(s)', (label,)))
    interface.set_string('color-scheme', 'prefer-dark')
    Gio.Settings.sync()
    expect(selected='Home', light=False, blurred=True)
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Horizon — Day')
    print('Switcher followed live light and high contrast changes')

    # Move the focused window to the smaller secondary monitor.
    probe('Move', GLib.Variant('(sii)', ('Horizon — Day', 0, 1)))
    pause(.5)
    keys.send(ALT, True)
    keys.tap(TAB)
    state = expect(popup='Horizon', selected='Home', previews=3)
    assert state['monitor'] == 1 and state['accessible'] == ['Home']
    assert 228 <= state['previewWidth'] <= 234, state
    x, y, width, height = state['bounds']
    assert 1440 <= x and x + width <= 2240 and 0 <= y and y + height <= 600, state
    keys.tap(TAB)
    expect(selected='Weekend plans')
    pause(.3)
    probe('Capture', GLib.Variant('(s)', ('narrow',)))
    keys.tap(0xff51)  # Left
    expect(selected='Home', accessible=['Home'])
    keys.tap(0xff53)  # Right
    expect(selected='Weekend plans')
    long_title = 'Weekend plans ' * 25 + 'Copenhagen.md'
    weekend.set_title(long_title)
    renamed = expect(accessible=[long_title], ellipsized=True, app='Text Editor')
    assert renamed['bounds'] == state['bounds']
    probe('Capture', GLib.Variant('(s)', ('long-title',)))
    editor = weekend.get_application()
    weekend.destroy()
    expect(titles=['Horizon — Day', 'Home'], selected='Home')
    keys.send(ALT, False)
    expect(popup=None, focus='Home')
    print('Switcher selected window closed, selection recovered on secondary display')

    # A quick tap must switch without waiting for the popup delay.
    cards = expect(focus='Home')['cards']
    for title in ['Horizon — Day', 'Home']:
        start = GLib.get_monotonic_time()
        keys.send(ALT, True)
        keys.tap(TAB)
        keys.send(ALT, False)
        switched = expect(focus=title, popup=None)
        assert switched['cards'] == cards, switched
        print(f"Switcher quick tap to Shell focus {(switched['focusTime'] - start) / 1000:.1f} ms")
    print('Switcher quick taps toggled the two most recent windows')
    # A key released just before Alt+Tab must not end the selection.
    for title in ['Horizon — Day', 'Home']:
        probe('Overlap', GLib.Variant('(b)', (True,)))
        pause(.4)
        assert json.loads(probe()[0])['popup'] == 'Horizon', probe()
        probe('Overlap', GLib.Variant('(b)', (False,)))
        expect(focus=title, popup=None)
    print('Switcher ignored a key released before it opened')

    day.minimize()
    pause(.4)
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(popup='Horizon', selected='Horizon — Day')
    keys.send(ALT, False)
    expect(popup=None, focus='Horizon — Day')
    assert not day.get_surface().get_state() & Gdk.ToplevelState.MINIMIZED

    # With no focused window the most recent one belongs at index zero.
    home.minimize()
    for held in (True, False):
        day.minimize()
        expect(focus=None, popup=None)
        pause(.3)
        keys.send(ALT, True)
        keys.tap(TAB)
        if held:
            expect(titles=['Horizon — Day', 'Home'], selected='Horizon — Day')
        keys.send(ALT, False)
        expect(popup=None, focus='Horizon — Day')
    home.unminimize()
    pause(.3)
    day.present()
    expect(focus='Horizon — Day')
    print('Switcher restored the MRU window with all windows minimized')

    # Repeated apps with different contents make title and preview mix-ups visible.
    def photo(stem):
        return Gtk.Picture.new_for_filename(str(ART / f'horizon-{stem}.jpg'))

    def document(heading, body):
        label = Gtk.Label(xalign=0, yalign=0, margin_top=32, margin_start=40)
        label.set_markup(f'<span size="xx-large"><b>{heading}</b></span>\n\n{body}')
        return label

    extra = []

    def add_window(app, name, child):
        window = Gtk.ApplicationWindow(application=app, title=name, default_width=540, default_height=320)
        window.set_child(child)
        window.present()
        expect(focus=name)
        extra.append(window)

    viewer = day.get_application()
    files = home.get_application()
    add_window(editor, 'Packing list', document('For the ride', '✓  Lights and helmet\n\n✓  Water bottle\n\n○  Camera'))
    add_window(viewer, 'Beacon — Dusk', photo('beacon-dusk'))
    add_window(files, 'Pictures', folder_view(['Travel', 'Family', 'Outdoors']))
    add_window(editor, 'Meeting notes', document('Design review', '10:00    Typography\n\n10:30    Colour and contrast'))
    add_window(viewer, 'Ascent — Day', photo('ascent-day'))
    add_window(calculator, 'Trip budget', document('1,248 ÷ 4', '<span size="36000">312</span>'))
    add_window(editor, 'Itinerary', document('North Zealand', 'Friday      ·   Ferry to Helsingør\n\nSaturday  ·   The coastal route'))
    add_window(viewer, 'Beacon — Day', photo('beacon-day'))
    add_window(files, 'Projects', folder_view(['Artwork', 'Design', 'Notes']))
    expect(focus='Projects', monitor=0)
    pause(.4)
    keys.send(ALT, True)
    keys.tap(TAB)
    wide = expect(popup='Horizon', previews=11, selected='Beacon — Day')
    assert wide['rows'] == [4, 4, 3] and 0 < wide['captionHeight'] <= 22, wide
    keys.tap(0xff96)  # KP Left
    expect(selected=wide['titles'][0])
    keys.tap(0xff98)  # KP Right
    expect(selected=wide['titles'][1])
    keys.tap(0xff99)  # KP Down
    expect(selected=wide['titles'][5])
    pause(.6)  # Shell ignores pointer motion immediately after keyboard input.
    probe('Capture', GLib.Variant('(s)', ('grid',)))
    x, y = wide['pointer']
    motion(keys, 200 - x, 150 - y)
    expect(selected='Projects', accessible=['Projects'])
    button(keys, True)
    button(keys, False)
    expect(popup=None, focus='Projects')
    keys.send(ALT, False)
    print('Switcher pointer selection and click passed')
    probe('Move', GLib.Variant('(sii)', ('Projects', 0, 1)))
    expect(focus='Projects', monitor=1)
    keys.send(ALT, True)
    keys.send(SHIFT, True)
    keys.tap(TAB)
    keys.send(SHIFT, False)
    last = expect(popup='Horizon', previews=11)
    titles = last['titles']
    assert len(titles) == 11 and last['loaded'] == 11, last
    assert last['rows'] == [4, 4, 3], last
    probe('Capture', GLib.Variant('(s)', ('crowded',)))

    def check_selection(index):
        title = titles[index]
        current = expect(selected=title, accessible=[title], highlighted=[title], previews=len(titles))
        assert title in current['visible'], current

    check_selection(-1)
    keys.tap(TAB)
    check_selection(0)
    keys.tap(0xff54)  # Down
    check_selection(4)
    keys.tap(0xff52)  # Up
    check_selection(0)
    # Closing a neighbour reflows the grid without losing the selection.
    extra.pop(-3).destroy()
    titles.remove('Itinerary')
    expect(titles=titles, visible=titles, previews=len(titles))
    for _ in range(7):
        keys.tap(TAB)
    keys.tap(0xff51)
    check_selection(6)
    # The last two cards are centered under columns two and three.
    keys.tap(0xff54)
    check_selection(9)
    keys.tap(0xff52)
    check_selection(6)
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Projects')
    print('Switcher showed all 11 windows and kept the selection visible after removal')

    # A larger workspace fits on the primary display. The secondary display
    # should only keep live actors for the four rows in view.
    for n in range(10):
        add_window(editor, f'Chapter {n + 1}', Gtk.Label(label=f'Chapter {n + 1}'))
    probe('Move', GLib.Variant('(sii)', ('Chapter 10', 0, 0)))
    expect(focus='Chapter 10', monitor=0)
    keys.send(ALT, True)
    keys.tap(TAB)
    overview = expect(popup='Horizon', previews=20)
    assert overview['rows'] == [5, 5, 5, 5] and 0 < overview['captionHeight'] <= 20, overview
    probe('Capture', GLib.Variant('(s)', ('twenty',)))
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Chapter 10')
    probe('Move', GLib.Variant('(sii)', ('Chapter 10', 0, 1)))
    expect(focus='Chapter 10', monitor=1)
    keys.send(ALT, True)
    keys.tap(TAB)
    keys.tap(0xff9b)  # KP Page Down, before the normal reveal delay.
    expect(popup='Horizon', previews=16, loaded=16, position='18 / 20')
    keys.tap(0xff9a)  # KP Page Up
    initial = expect(popup='Horizon', previews=16, loaded=16, position='2 / 20')
    titles = initial['titles']
    assert initial['visible'] == titles[:16], initial
    interface.set_double('text-scaling-factor', 2.0)
    Gio.Settings.sync()
    pause(.6)
    enlarged = expect(selected=titles[1], previews=16, position='2 / 20')
    x, y, width, height = enlarged['bounds']
    assert enlarged['captionHeight'] > initial['captionHeight'], enlarged
    assert 1440 <= x and x + width <= 2240 and 0 <= y and y + height <= 600, enlarged
    probe('Capture', GLib.Variant('(s)', ('large-text',)))
    interface.reset('text-scaling-factor')
    Gio.Settings.sync()
    expect(captionHeight=initial['captionHeight'], bounds=initial['bounds'])
    print('Switcher fit 16 previews with 200% text and recovered at normal size')
    for key, index, first in [(0xff56, 17, 4), (0xff57, 19, 4), (TAB, 0, 0),
                              (0xff57, 19, 4), (0xff55, 3, 0), (0xff50, 0, 0)]:
        keys.tap(key)
        expect(selected=titles[index], visible=titles[first:first + 16], loaded=16,
               accessible=[titles[index]], position=f'{index + 1} / 20')
    extra.pop(-3).destroy()
    titles.remove('Chapter 8')
    expect(titles=titles, visible=titles[:16], loaded=16, position='1 / 19')
    keys.tap(0xff57)
    end = expect(selected=titles[-1], visible=titles[4:], previews=15, position='19 / 19')
    x, y, width, height = end['bounds']
    assert 1440 <= x and x + width <= 2240 and 0 <= y and y + height <= 600, end
    probe('Capture', GLib.Variant('(s)', ('overflow',)))
    # Close a batch before the selection, leaving the focused window alive.
    closing = extra[:-1]
    extra = extra[-1:]
    for window in closing:
        window.destroy()
    remaining = expect(previews=3, loaded=3, selected=titles[-1], accessible=[titles[-1]])
    assert remaining['cards'] - end['cards'] < 60, remaining
    print('Switcher cards created during burst removal:', remaining['cards'] - end['cards'])
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Chapter 10')
    print('Switcher showed 20 windows, paged, wrapped and replenished visible rows')
    for window in extra:
        window.destroy()
    pause(.3)

    keys.send(ALT, True)
    keys.tap(TAB)
    expect(popup='Horizon', selected='Home')
    subprocess.run(['gdctl', 'set', '-L', '-M', 'Meta-0', '--primary'], check=True)
    expect(popup=None)
    keys.send(ALT, False)
    pause(.5)
    home.present()
    expect(focus='Home')
    print('Switcher restored a minimized window and dismissed on display removal')

    probe('Move', GLib.Variant('(sii)', ('Other workspace', 0, 0)))
    pause(.3)
    keys.send(ALT, True)
    keys.tap(TAB)
    state = expect(popup='Horizon')
    assert state['titles'][0] == 'Home'
    if state['selected'] != 'Other workspace':
        keys.tap(TAB)
    expect(selected='Other workspace')
    probe('Move', GLib.Variant('(sii)', ('Other workspace', 1, 0)))
    expect(titles=['Home', 'Horizon — Day'], selected='Horizon — Day')
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(focus='Home', popup=None)
    print('Switcher dropped a window moved off the current workspace during selection')

    shell = Gio.Settings.new('org.gnome.shell')
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(popup='Horizon')
    shell.set_strv('disabled-extensions', ['switcher@a5os'])
    Gio.Settings.sync()
    expect(popup=None)
    keys.send(ALT, False)
    expect(focus='Home')
    for reverse in [False, True]:
        keys.send(ALT, True)
        if reverse:
            keys.send(SHIFT, True)
        keys.tap(TAB)
        if reverse:
            keys.send(SHIFT, False)
        expect(popup='GNOME')
        keys.tap(keys.ESC)
        keys.send(ALT, False)
        expect(popup=None)
    shell.set_strv('disabled-extensions', [])
    Gio.Settings.sync()
    pause(.4)
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(popup='Horizon')
    day.destroy()
    expect(titles=['Home'], selected='Home')
    home.destroy()
    expect(popup=None, windows=['Other workspace'])
    keys.send(ALT, False)
    keys.send(ALT, True)
    keys.tap(TAB)
    pause(.3)
    expect(popup=None)
    keys.send(ALT, False)
    prefs = Gio.Settings.new('org.gnome.desktop.wm.keybindings')
    assert prefs.get_strv('switch-windows') == ['<Alt>Tab']
    assert prefs.get_strv('switch-windows-backward') == ['<Shift><Alt>Tab']
    assert Gio.Settings.new('org.gnome.shell.window-switcher').get_user_value('current-workspace-only') is None
    print('Switcher disable during grab, stock fallback, re-enable and last window closed passed')


if __name__ == '__main__':
    assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
    assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
    keys = Keys()
    try:
        run()
    finally:
        keys.stop()
