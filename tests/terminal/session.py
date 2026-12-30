"""Input on two virtual outputs with real Ghostty clients."""
import json
import os
from pathlib import Path
import subprocess
import time

from gi.repository import GLib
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


def check_regular():
    shells = Path.home() / 'shells'
    prepared = state()
    assert prepared['created'] == 0 and not shells.exists() and not window(prepared, REGULAR), prepared
    pid, = keys.bus.call_sync('org.freedesktop.DBus', '/org/freedesktop/DBus',
                              'org.freedesktop.DBus', 'GetConnectionUnixProcessID',
                              GLib.Variant('(s)', (REGULAR,)), None, 0, 3000, None).unpack()

    def open_window(previous=None):
        started = GLib.get_monotonic_time()
        chord(keys.ENTER)

        def ready(s):
            return next((w for w in s['windows'] if w['app'] == REGULAR and w['id'] != previous
                         and w['id'] == s.get('focus') and w.get('full') and w.get('content')), None)

        active = ready(until(ready))
        assert active['pid'] == pid and active['first'] == active['full'], active
        # Send the command on the first update after map, even during Bash startup.
        keys.type('touch ready')
        keys.tap(keys.ENTER)
        marker = Path.home() / 'Projects/atlas/ready'
        until(lambda _: marker.exists())
        marker.unlink()
        print(f"Terminal Super+Return to full paint {(active['full']-started)/1000:.1f} ms, "
              f"first content update {(active['content']-started)/1000:.1f} ms, "
              f"command completed by {(GLib.get_monotonic_time()-started)/1000:.1f} ms")
        return active['id']

    proc = Path('/proc') / str(pid)
    assert b'MALLOC_MMAP_THRESHOLD_=32768' in (proc / 'environ').read_bytes().split(b'\0')

    def measure_idle(stage):
        idle = int(os.environ.get('A5OS_TERMINAL_IDLE', '0'))
        if not idle:
            return

        def ticks():
            return sum(map(int, (proc / 'stat').read_text().split()[13:15]))

        before = ticks()
        time.sleep(idle)
        used = ticks() - before
        memory = (proc / 'smaps_rollup').read_text().splitlines()
        mib = {line.split()[0]: int(line.split()[1]) / 1024 for line in memory[1:]}
        print(f"Terminal {stage} after {idle} s idle used {mib['Pss:']:.1f} MiB PSS, "
              f"{mib['Pss_Anon:']:.1f} MiB anonymous PSS and {used} CPU ticks")

    measure_idle('before first window')
    first = open_window()
    assert (Path.home() / 'tools-ready').exists(), 'Missing A5OS prompt, shell tools or bindings'
    assert state()['created'] == 1, state()
    open_window(first)
    command('exit')
    until(lambda s: s.get('focus') == first)
    command('exit')
    until(lambda s: not window(s, REGULAR))
    measure_idle('after closing both windows')
    open_window()
    command('exit')
    until(lambda s: not window(s, REGULAR))
    assert shells.read_text().splitlines() == [os.environ['MALLOC_MMAP_THRESHOLD_']] * 3
    shells.unlink()
    print('Terminal prepared without mapping, focusing or starting Bash and opened three separate shells.')

    # A preference change while the Ghostty service is warm must apply immediately.
    directory = Path(os.environ['XDG_DATA_HOME']) / 'applications'
    directory.mkdir(exist_ok=True)
    marker = Path.home() / 'custom'
    (directory / 'custom.desktop').write_text(
        '[Desktop Entry]\nType=Application\nName=Custom\nCategories=TerminalEmulator;\n'
        f'Exec=/usr/bin/touch {marker}\nX-TerminalArgExec=-e\n')
    choice = Path(os.environ['XDG_CONFIG_HOME']) / 'xdg-terminals.list'
    original = choice.read_text()
    choice.write_text('custom.desktop\n')
    chord(keys.ENTER)
    until(lambda _: marker.exists())
    assert not window(state(), REGULAR)
    choice.write_text(original)
    print('Terminal respected a changed XDG terminal preference.')

    # A new window should still receive focus with a different client in
    # front when the compositor requires explicit activation.
    preference = ['org.gnome.desktop.wm.preferences', 'focus-new-windows']
    with subprocess.Popen(['zenity', '--question', '--text=Focus check']) as dialog:
        try:
            until(lambda s: s.get('focus') and s['focus'] == window(s, 'zenity').get('id'))
            subprocess.run(['gsettings', 'set', *preference, 'strict'], check=True)
            until(lambda s: s['strict'])
            open_window()
            command('exit')
            until(lambda s: s.get('focus') == window(s, 'zenity').get('id'))
            shells.unlink()
            print('Terminal received focus under strict policy and returned it on exit.')
        finally:
            subprocess.run(['gsettings', 'reset', *preference], check=True)
            dialog.terminate()

    # Explicit Quit must still work. The next Super+Return in the F12 test
    # then exercises the regular launch path with no application to reuse.
    keys.bus.call_sync(REGULAR, '/com/mitchellh/ghostty', 'org.freedesktop.Application',
                       'ActivateAction', GLib.Variant('(sava{sv})', ('quit', [], {})),
                       None, 0, 3000, None)
    until(lambda _: not keys.bus.call_sync(
        'org.freedesktop.DBus', '/org/freedesktop/DBus', 'org.freedesktop.DBus',
        'NameHasOwner', GLib.Variant('(s)', (REGULAR,)), None, 0, 3000, None).unpack()[0])
    print('Terminal exited on explicit Quit.')


def run():
    keys.tap(keys.ESC)
    time.sleep(.5)
    motion(keys, -3000, -3000)
    motion(keys, 500, 300)
    assert state()['monitor'] == 0
    if state()['overview']:
        keys.tap(keys.ESC)
    until(lambda s: not s['overview'] and s['normal'])
    check_regular()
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
    regular = window(until(lambda s: window(s, REGULAR).get('content') and
                           window(s, REGULAR)['id'] == s.get('focus')), REGULAR)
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
