"""Input on two virtual outputs with real Ghostty clients."""
import json
import os
from pathlib import Path
import subprocess
import time

from keys import Keys
from pinning import motion

assert os.environ['WAYLAND_DISPLAY'] == 'lumen-test'
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
keys = Keys()
F12 = 0xffc9
QUICK = 'org.a5os.QuickTerminal'
REGULAR = 'com.mitchellh.ghostty'


def call(method):
    return keys.bus.call_sync('org.gnome.Shell', '/org/a5os/TerminalTest',
                              'org.a5os.TerminalTest', method, None, None, 0, 3000, None).unpack()


def state():
    return json.loads(call('State')[0])


def until(predicate):
    end = time.monotonic() + 8
    while time.monotonic() < end:
        snapshot = state()
        if predicate(snapshot):
            return snapshot
        time.sleep(.025)
    raise AssertionError(snapshot)


def window(snapshot, app=QUICK):
    matches = [w for w in snapshot['windows'] if w['app'] == app]
    assert len(matches) <= 1, snapshot
    return matches[0] if matches else {}


def shown(s, monitor=0, workspace=0):
    w = window(s)
    x, y, width, height = s['areas'][monitor]
    return (w and not w['minimized'] and w['id'] == s.get('focus') and
            w['workspace'] == workspace and w['monitor'] == monitor and
            w['rect'] == [x, y, width, (height + 1) // 2])


def chord(key):
    keys.send(keys.SUPER, True)
    keys.tap(key)
    keys.send(keys.SUPER, False)


def command(text):
    keys.type(text)
    keys.tap(keys.ENTER)
    time.sleep(.3)


def run():
    keys.tap(keys.ESC)
    time.sleep(.5)
    motion(keys, -3000, -3000)
    motion(keys, 500, 300)
    assert state()['monitor'] == 0
    if state()['overview']:
        keys.tap(keys.ESC)
    until(lambda s: not s['overview'] and s['normal'])
    keys.tap(F12)
    keys.tap(F12)
    first = window(until(lambda s: window(s).get('minimized')))
    keys.tap(F12)
    assert window(until(shown))['id'] == first['id']
    print('Terminal rapid double press hid one launch. F12 restored the same window.')
    shells = Path.home() / 'shells'
    until(lambda _: shells.exists())
    time.sleep(.4)
    command('git status -sb')
    command('eza -l --git --no-user')
    keys.send(0xffe3, True)  # Ctrl+Shift+D
    keys.send(0xffe1, True)
    keys.tap(ord('d'))
    keys.send(0xffe1, False)
    keys.send(0xffe3, False)
    until(lambda _: len(shells.read_text().splitlines()) == 2)
    time.sleep(.3)
    command('git --no-pager diff')
    time.sleep(.8)  # Wait for Ghostty's split size indicator to fade.
    call('Capture')
    command('exit')
    command('cd src')
    print('Terminal split opened a second Bash shell in the project directory.')

    # Changing the top bar height leaves the display itself untouched.
    original = state()['areas'][0]
    for scale in ['1.5', '1.0']:
        subprocess.run(['gsettings', 'set', 'org.gnome.desktop.interface',
                        'text-scaling-factor', scale], check=True)
        changed = until(lambda s: s['areas'][0] != original and shown(s))
        original = changed['areas'][0]
    print('Terminal remained in the top half after panel height changes.')

    # A regular Ghostty now covers the drop-down. F12 should raise it first.
    chord(keys.ENTER)
    regular = window(until(lambda s: window(s, REGULAR).get('id') == s.get('focus', -1)), REGULAR)
    keys.tap(F12)
    assert window(until(shown))['id'] == first['id']
    keys.tap(F12)
    hidden = until(lambda s: window(s).get('minimized') and s.get('focus') == regular['id'])
    assert window(hidden, REGULAR) == regular
    for _ in range(3):
        keys.tap(F12)
        assert window(until(shown))['id'] == first['id']
        keys.tap(F12)
        until(lambda s: window(s).get('minimized') and s.get('focus') == regular['id'])
    print('Terminal Super+Return, raise from behind another window and focus restoration passed.')

    motion(keys, 1300, 0)
    motion(keys, 300, 0)
    assert state()['monitor'] == 1
    keys.tap(F12)
    assert window(until(lambda s: shown(s, 1)))['id'] == first['id']
    chord(ord('2'))
    time.sleep(.5)
    keys.tap(F12)
    assert window(until(lambda s: shown(s, 1, 1)))['id'] == first['id']
    command('checkdir')
    until(lambda _: (Path.home() / 'continued').exists())
    print('Terminal second monitor, workspace switch and Bash working directory passed.')

    (Path.home() / 'continued').unlink()
    keys.tap(F12)
    until(lambda s: window(s).get('minimized'))
    for action in ['disable', 'enable']:
        subprocess.run(['gnome-extensions', action, 'terminal@a5os'], check=True)
        time.sleep(.3)
        if action == 'disable':
            keys.tap(F12)
            time.sleep(.2)
            assert window(state())['minimized']
    keys.tap(F12)
    assert window(until(lambda s: shown(s, 1, 1)))['id'] == first['id']
    command('checkdir')
    until(lambda _: (Path.home() / 'continued').exists())
    command('exit')
    until(lambda s: not window(s))
    keys.tap(F12)
    assert window(until(lambda s: shown(s, 1, 1)))['id'] != first['id']
    print('Terminal disable, re-enable and fresh launch after shell exit passed.')


try:
    run()
finally:
    keys.stop()
