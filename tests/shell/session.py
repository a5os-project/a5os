"""Exercise the packaged desktop and its fallback using real Mutter key input."""
import os
from pathlib import Path
import shlex
import subprocess
import time

from gi.repository import Gio, GLib
from keys import Keys
from pinning import button, capture, motion, place
from stock import until
from windows import Gtk, make_window, switched, wait_for as gtk_wait


COMPONENTS = {'panel@a5os', 'controls@a5os', 'calendar@a5os'}
REQUIRED = {'lumen@local', 'dock@a5os', 'tray@a5os', 'dictation@a5os', 'shell-test@local', 'lumen-test-observer@local',
            'shortcuts@a5os', 'screensaver@a5os', 'backdrop@a5os', 'power@a5os', 'system@a5os', 'osd@a5os', 'switcher@a5os', 'tiling@a5os', 'overview@a5os', 'agents@a5os'}


def wait_for(predicate, message):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.1)
    raise AssertionError(message)


def active(expected):
    def check():
        try:
            lines = subprocess.check_output(['gnome-extensions', 'list', '--active'], text=True)
        except subprocess.CalledProcessError as error:
            # During a mode reload the CLI can observe an empty active list.
            if error.returncode == 2 and not error.output:
                return False
            raise
        enabled = set(lines.splitlines())
        return REQUIRED <= enabled and (enabled & COMPONENTS) == expected
    wait_for(check, f'Unexpected extensions, expected {expected} alongside {REQUIRED}')


def chord(keys, letter, *modifiers):
    keys.send(keys.SUPER, True)
    try:
        for key in modifiers:
            keys.send(key, True)
        keys.tap(ord(letter) if isinstance(letter, str) else letter)
        for key in reversed(modifiers):
            keys.send(key, False)
    finally:
        keys.send(keys.SUPER, False)


def menus(keys, log, enabled, save=False):
    for letter, name, label in [('s', 'quickSettings', 'controls'), ('m', 'dateMenu', 'calendar')]:
        log.seek(0, 2)
        start = GLib.get_monotonic_time()
        chord(keys, letter)
        expected = f"{'panel@a5os' in enabled} {label+'@a5os' in enabled}".lower()
        lines = []

        def painted():
            lines.extend(log.readlines())
            return any(line.startswith(f'A5OS-FRAME {name} ') for line in lines)

        wait_for(painted, f'Super+{letter} did not paint a menu')
        assert any(f'A5OS-MENU {name} open {expected}' in line for line in lines), lines
        stamp = next(int(line.split()[-1]) for line in lines
                     if line.startswith(f'A5OS-FRAME {name} '))
        print(f'{label} first visible frame {(stamp-start)/1000:.1f} ms ({expected})')
        time.sleep(.7 if save else .4)
        if save:
            capture(keys, label)
        keys.tap(keys.ESC)
        wait_for(lambda: f'A5OS-MENU {name} closed' in log.read(), f'Escape failed in {name}')
        time.sleep(.3)


def editor_dialog(keys, log):
    # Exercise the actual editor over another window to see both shadow states.
    note = Path.home() / 'Itinerary.md'
    original = '# Saturday\n\n- Meet at the landing at nine.\n- Take the ferry across the bay.\n'
    note.write_text(original)
    log.seek(0, 2)
    editor = subprocess.Popen(['a5os-editor', str(note)])
    wait_for(lambda: 'A5OS-Editor focused' in log.read(), 'Editor did not receive focus')
    time.sleep(.6)
    capture(keys, 'windows')
    keys.send(0xffe3, True)  # Ctrl+End
    keys.tap(0xff57)
    keys.send(0xffe3, False)
    time.sleep(.15)
    keys.type('return by dusk')
    time.sleep(.3)
    keys.tap(0xffc7)  # F10
    time.sleep(.4)
    capture(keys, 'actions')
    keys.tap(keys.ESC)
    time.sleep(.3)
    # Right-click in the text view on the disposable 1440 × 900 output.
    place(keys, 508, 297)
    button(keys, True, 273)
    button(keys, False, 273)
    time.sleep(.4)
    capture(keys, 'context')
    keys.tap(keys.ESC)
    time.sleep(.3)

    def close_document():
        keys.send(0xffe3, True)  # Ctrl+W invokes Editor's Close Window action.
        keys.tap(ord('w'))
        keys.send(0xffe3, False)
        time.sleep(.6)

    close_document()
    capture(keys, 'confirm')
    keys.tap(keys.ESC)
    time.sleep(.4)
    assert editor.poll() is None and note.read_text() == original
    # Cancel must leave the unsaved buffer intact. Enter on the next prompt saves.
    close_document()
    keys.tap(keys.ENTER)
    editor.wait(timeout=6)
    assert editor.returncode == 0 and 'return by dusk' in note.read_text(), (editor.returncode, note.read_text())
    print('Editor menu, cancel and default Save verified')


def shortcuts(keys, log):
    shift, ctrl, alt, tab = 0xffe1, 0xffe3, 0xffe9, 0xff09
    log.seek(0, 2)
    for mods, target in [((), '4'), ((shift,), '3'), ((ctrl,), '4'), ((ctrl,), '3')]:
        chord(keys, tab, *mods)
        switched(log, target)
    chord(keys, ' ')
    until(log, 'lumen')
    keys.tap(keys.ESC)
    until(log, 'unfocused')
    app = Gtk.Application(application_id='org.a5os.ShortcutTest')
    app.register(None)
    neighbor = make_window(app, 'Second window')
    window = make_window(app, 'Workspace transfer')
    initial = window.get_width()
    chord(keys, 'j')
    gtk_wait(lambda: window.get_width() == neighbor.get_width() and
             window.get_width() > initial, 'Super+J failed to split the work area')
    keys.send(alt, True)
    keys.tap(tab)
    keys.send(alt, False)
    gtk_wait(neighbor.is_active, 'Alt+Tab failed to focus the other tile')
    chord(keys, 'w')
    gtk_wait(window.is_active, 'Closing a tile lost focus')
    chord(keys, 't')
    gtk_wait(lambda: window.get_width() == initial, 'Super+T failed to restore floating size')
    chord(keys, '1', shift)
    switched(log, '1')
    gtk_wait(window.is_active, 'Move and follow lost the focused window')
    chord(keys, '3', shift, alt)
    gtk_wait(lambda: not window.is_active(), 'Silent move left the window behind')
    chord(keys, '3')
    switched(log, '3')
    gtk_wait(window.is_active, 'Silent move did not reach workspace 3')
    chord(keys, 'f')
    gtk_wait(window.is_fullscreen, 'Fullscreen shortcut failed')
    chord(keys, 'f')
    gtk_wait(lambda: not window.is_fullscreen(), 'Fullscreen was not reversible')
    chord(keys, 'w')
    gtk_wait(lambda: not window.get_visible(), 'Window close failed')
    log.seek(0, 2)
    chord(keys, 't', ctrl)
    wait_for(lambda: 'A5OS-Monitor focused' in log.read(), 'Super+Ctrl+T did not open System Monitor')
    keys.send(ctrl, True)
    keys.tap(ord('m'))
    keys.send(ctrl, False)
    wait_for(lambda: 'A5OS-Mini pinned true' in log.read(), 'Mini Monitor did not stay on top')
    chord(keys, 'w')
    time.sleep(.3)
    chord(keys, 'w')
    time.sleep(.35)
    keys.tap(0x1008ff1d)  # XF86Calculator
    wait_for(lambda: 'A5OS-Calculator focused' in log.read(), 'Calculator key did not open A5OS Calculator')
    chord(keys, 'w')
    time.sleep(.3)
    background = Gio.Settings.new('org.gnome.desktop.background')
    original = background.get_string('picture-uri-dark')
    chord(keys, ' ', ctrl)
    wait_for(lambda: 'A5OS-Wallpaper focused' in log.read(), 'Wallpaper picker did not open')
    keys.tap(0xff54)  # Down
    keys.tap(keys.ESC)
    def picker_registered():
        names, = keys.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus',
                                    'org.freedesktop.DBus', 'ListNames', None, None,
                                    Gio.DBusCallFlags.NONE, 3000, None).unpack()
        return 'org.a5os.Wallpaper' in names
    wait_for(lambda: not picker_registered(), 'Escape left the wallpaper picker open')
    assert background.get_string('picture-uri-dark') == original
    # The login instance owns the application name even while no window
    # exists. Observe actual windows for two activations of the same process.
    log.seek(0, 2)
    # Exercise the staged service's renderer and allocator settings without
    # importing them into the test desktop or the on-demand activation.
    unit = Path(os.environ['tmp']) / 'usr/lib/systemd/user/a5os-wallpaper.service'
    env = os.environ.copy()
    for line in unit.read_text().splitlines():
        if line.startswith('Environment='):
            for setting in shlex.split(line.removeprefix('Environment=')):
                name, value = setting.split('=', 1)
                env[name] = value
    picker = subprocess.Popen(['a5os-settings', 'wallpaper', '--prepare'], env=env)
    try:
        wait_for(picker_registered, 'Wallpaper preparation did not register')
        time.sleep(.6)
        assert 'A5OS-Wallpaper focused' not in log.read(), 'Preparation opened a window'
        for _ in range(2):
            chord(keys, ' ', ctrl)
            wait_for(lambda: 'A5OS-Wallpaper focused' in log.read(), 'Prepared picker did not open')
            keys.type('dusk')
            keys.tap(0xff54)
            keys.tap(keys.ESC)
            wait_for(lambda: 'A5OS-Wallpaper closed' in log.read(), 'Prepared picker stayed open')
            assert picker.poll() is None and picker_registered()
            assert background.get_string('picture-uri-dark') == original
    finally:
        picker.terminate()
        picker.wait(timeout=5)
    chord(keys, 'k')
    subprocess.run(['gdbus', 'wait', '--session', '--timeout', '6', 'org.a5os.Settings'], check=True)
    time.sleep(1)
    capture(keys, 'shortcuts')
    editor_dialog(keys, log)
    log.seek(0, 2)
    chord(keys, 0xff52, alt)
    wait_for(lambda: 'A5OS-OVERVIEW open' in log.read(), 'Workspace overview did not open')
    time.sleep(.65)
    capture(keys, 'overview')
    keys.tap(keys.ESC)
    wait_for(lambda: 'A5OS-OVERVIEW closed' in log.read(), 'Workspace overview did not close')
    time.sleep(.5)
    log.seek(0, 2)
    chord(keys, keys.ESC)
    wait_for(lambda: 'POWER refresh' in log.read(), 'Power menu failed to open')
    time.sleep(.45)
    capture(keys, 'power')
    keys.tap(keys.ESC)
    time.sleep(.4)
    chord(keys, 'w')
    time.sleep(.55)
    print('Tiling, Alt+Tab, workspace cycling, moves, Lumen, fullscreen, close, Settings and power passed')


def run():
    assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
    assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
    root = Path(os.environ['tmp'])
    assert Path.home() == root / 'home'
    settings = Gio.Settings.new('org.gnome.shell')
    assert settings.get_user_value('enabled-extensions') is None
    active(COMPONENTS)
    keys = Keys()
    try:
        with (root / 'shell.log').open() as log:
            keys.tap(keys.ESC)
            time.sleep(.5)
            log.seek(0, 2)
            chord(keys, '3')
            wait_for(lambda: 'workspace 3' in log.read(), 'Super+3 failed')
            time.sleep(.6)
            capture(keys, 'desktop')
            menus(keys, log, COMPONENTS, save=True)
            if os.environ.get('A5OS_SHELL_BENCH') == '1':
                for _ in range(3):
                    menus(keys, log, COMPONENTS)
            # Restore stock menus in the same process, then put the A5OS
            # components back and check for stale grabs or lost bindings.
            for expected in [COMPONENTS - {'controls@a5os'}, set(), COMPONENTS]:
                assert settings.set_strv('disabled-extensions', sorted(COMPONENTS - expected))
                Gio.Settings.sync()
                active(expected)
                menus(keys, log, expected)
            assert settings.get_user_value('enabled-extensions') is None
            shortcuts(keys, log)
    finally:
        keys.stop()
    # Capture the desktop after Mutter's test input indicator has gone.
    # The observer's screenshot method runs independently of the input session.
    interface = Gio.Settings.new('org.gnome.desktop.interface')
    for scheme in ['light', 'dark']:
        assert interface.set_string('color-scheme', f'prefer-{scheme}')
        Gio.Settings.sync()
        time.sleep(1.2)
        capture(keys, scheme)


if __name__ == '__main__':
    run()
