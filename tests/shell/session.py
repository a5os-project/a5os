"""Exercise the packaged desktop and its fallback using real Mutter key input."""
import os
from pathlib import Path
import subprocess
import time

from gi.repository import Gio, GLib
from keys import Keys
from pinning import capture


COMPONENTS = {'panel@a5os', 'controls@a5os', 'calendar@a5os'}
REQUIRED = {'lumen@local', 'dock@a5os', 'shell-test@local', 'lumen-test-observer@local'}


def wait_for(predicate, message):
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        if predicate():
            return
        time.sleep(.1)
    raise AssertionError(message)


def active(expected):
    def check():
        lines = subprocess.check_output(['gnome-extensions', 'list', '--active'], text=True)
        enabled = set(lines.splitlines())
        return REQUIRED <= enabled and (enabled & COMPONENTS) == expected
    wait_for(check, f'Unexpected extensions, expected {expected} alongside {REQUIRED}')


def chord(keys, letter):
    keys.send(keys.SUPER, True)
    try:
        keys.tap(ord(letter))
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
