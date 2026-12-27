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


def run():
    keys.tap(keys.ESC)
    pause(.6)
    fixture('Other workspace', 'org.a5os.Calculator', Gtk.Label(label='42'))
    probe('Move', GLib.Variant('(sii)', ('Other workspace', 1, 0)))
    pause(.2)
    notes = Gtk.Label(xalign=0, yalign=0, margin_top=40, margin_start=54)
    notes.set_markup('<span size="xx-large"><b>Weekend in Copenhagen</b></span>\n\n'
                     'Saturday   ·   Cycle along the harbour\n\n'
                     'Sunday      ·   Visit the botanical garden')
    weekend = fixture('Weekend plans', 'org.a5os.Editor', notes)
    picture = Gtk.Picture.new_for_filename(str(ART / 'horizon-day.jpg'))
    day = fixture('Horizon — Day', 'org.a5os.Preview', picture)
    folders = Gtk.Box(spacing=34, halign=Gtk.Align.CENTER, valign=Gtk.Align.CENTER)
    for name in ['Documents', 'Music', 'Pictures', 'Videos']:
        column = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=8)
        column.append(Gtk.Image(icon_name='folder-' + name.lower(), pixel_size=68))
        column.append(Gtk.Label(label=name))
        folders.append(column)
    home = fixture('Home', 'io.github.andershfranzen.Harbor', folders)
    pause(.5)
    keys.send(ALT, True)
    keys.tap(TAB)
    state = expect(popup='Horizon', selected='Horizon — Day')
    assert state['accessible'] == state['highlighted'] == ['Horizon — Day']
    assert state['previewWidth'] == 320, state
    assert state['app'] == 'Image Viewer'
    assert state['previews'] == state['cards'] == 3
    assert state['titles'] == ['Home', 'Horizon — Day', 'Weekend plans']
    print('Switcher showed three windows on workspace 1 and excluded workspace 2')
    pause(.3)
    probe('Capture', GLib.Variant('(s)', ('switcher',)))
    keys.send(ALT, False)
    expect(focus='Horizon — Day', popup=None)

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

    # Move the focused window to the smaller secondary monitor.
    probe('Move', GLib.Variant('(sii)', ('Horizon — Day', 0, 1)))
    pause(.5)
    keys.send(ALT, True)
    keys.tap(TAB)
    state = expect(popup='Horizon', selected='Home')
    assert state['monitor'] == 1 and state['accessible'] == ['Home']
    assert state['previewWidth'] == 220, state
    x, y, width, height = state['bounds']
    assert 1440 <= x and x + width <= 2240 and 0 <= y and y + height <= 600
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

    day.minimize()
    pause(.4)
    keys.send(ALT, True)
    keys.tap(TAB)
    expect(popup='Horizon', selected='Horizon — Day')
    keys.send(ALT, False)
    expect(popup=None, focus='Horizon — Day')
    assert not day.get_surface().get_state() & Gdk.ToplevelState.MINIMIZED

    # Exercise overflow and rapid direction changes on the small display.
    extra = []
    for n in range(9):
        name = f'Chapter {n + 1}'
        window = Gtk.ApplicationWindow(application=home.get_application(), title=name,
                                       default_width=460, default_height=290)
        window.set_child(Gtk.Label(label=name))
        window.present()
        expect(focus=name)
        extra.append(window)
    probe('Move', GLib.Variant('(sii)', ('Chapter 9', 0, 1)))
    expect(focus='Chapter 9', monitor=1)
    keys.send(ALT, True)
    keys.send(SHIFT, True)
    keys.tap(TAB)
    keys.send(SHIFT, False)
    last = expect(popup='Horizon')
    titles = last['titles']
    assert len(titles) == 11 and last['loaded'] == 3, last

    def check_selection(index):
        title = titles[index]
        current = expect(selected=title, accessible=[title], highlighted=[title], previews=3)
        assert title in current['visible'], current

    check_selection(-1)
    keys.tap(TAB)
    check_selection(0)
    # Closing a neighbour exposes a previously offscreen preview.
    extra.pop(-3).destroy()
    titles.remove('Chapter 7')
    expect(titles=titles, visible=titles[:3], previews=3)
    for _ in range(7):
        keys.tap(TAB)
    keys.tap(0xff51)
    check_selection(6)
    probe('Capture', GLib.Variant('(s)', ('crowded',)))
    keys.tap(keys.ESC)
    keys.send(ALT, False)
    expect(popup=None, focus='Chapter 9')
    for window in extra:
        window.destroy()
    pause(.3)
    print('Switcher kept three previews and one visible selection across 11 windows')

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
