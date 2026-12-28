"""Exercise the actual Shell actors on the disposable Wayland display."""
import json
import os
from pathlib import Path
import subprocess
import time

from gi.repository import GLib
from keys import Keys
from pinning import button, dock_call, motion


def probe(method, args=None):
    return dock_call(keys, method, args, interface='org.a5os.ControlsTest')


def state():
    snapshot = json.loads(probe('Snapshot')[0])
    assert snapshot['same'], 'Shell button or menu was replaced'
    return snapshot


def until(predicate):
    for _ in range(60):
        current = state()
        if predicate(current):
            return current
        time.sleep(.05)
    raise AssertionError(current)


def capture(name):
    time.sleep(.3)
    probe('Capture', GLib.Variant('(s)', (name,)))


def tab_to(name):
    for _ in range(45):
        keys.tap(0xff09)
        time.sleep(.05)
        if state().get('focused') == name:
            return
    raise AssertionError((name, state()))


def visible(snapshot, name):
    x, y, w, h = snapshot['actors'][name]
    left, top, width, height = snapshot['actors']['Viewport']
    return (w > 0 and h > 0 and left <= x and top <= y
            and x + w <= left + width + 1 and y + h <= top + height + 1)


def click(name, fraction=.5):
    current = state()
    x, y, width, height = current['actors'][name]
    motion(keys, -3000, 3000)
    motion(keys, x + width * fraction, y + height / 2 - current['height'] + 1)
    button(keys, True)
    button(keys, False)
    time.sleep(.15)


def privacy(device):
    return subprocess.check_output([
        'gsettings', 'get', 'org.gnome.desktop.privacy', 'disable-' + device,
    ], text=True).strip()


def stream(name, volume):
    return subprocess.Popen([
        'gst-launch-1.0', '-q', 'audiotestsrc', 'wave=silence', 'is-live=true',
        '!', 'pulsesink', 'client-name=' + name, f'volume={volume}',
    ])


def desktop_menu():
    record = Path.home() / 'action'
    actions = ['Wallpaper', 'Display Settings', 'Terminal', 'Settings']

    def open_menu():
        motion(keys, -3000, -3000)
        motion(keys, 430, 250)
        button(keys, True, 273)
        button(keys, False, 273)
        return until(lambda s: s['desktop'])['desktop']

    for i, route in enumerate(['wallpaper', 'display', 'terminal', '']):
        assert open_menu() == actions
        time.sleep(.25)
        if i == 0:
            capture('desktop-menu')
        for _ in range(i + 1):
            keys.tap(0xff54)
        keys.tap(keys.ENTER)
        until(lambda s: not s['desktop'] and record.exists() and record.read_text().strip() == route)
        record.unlink()
        time.sleep(.2)
    lockdown = ['org.gnome.desktop.lockdown', 'disable-command-line']
    subprocess.run(['gsettings', 'set', *lockdown, 'true'], check=True)
    time.sleep(.2)
    assert open_menu() == ['Wallpaper', 'Display Settings', 'Settings']
    keys.tap(keys.ESC)
    until(lambda s: not s['desktop'])
    subprocess.run(['gsettings', 'reset', *lockdown], check=True)
    for disabled in [True, False]:
        subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions',
                        "['system@a5os']" if disabled else "[]"], check=True)
        time.sleep(.45)
        labels = open_menu()
        assert ('Terminal' in labels) != disabled, labels
        keys.tap(keys.ESC)
        until(lambda s: not s['desktop'])
        time.sleep(.25)
    print('Desktop menu actions, stock restoration and re-enable passed.')


def check():
    global keys
    keys.tap(keys.ESC)
    time.sleep(.4)
    desktop_menu()
    click('Panel')
    until(lambda s: 'System Monitor' in s['actors'])
    time.sleep(.3)
    click('System Monitor')
    record = Path.home() / 'action'
    until(lambda s: not s['open'] and record.exists() and record.read_text().strip() == 'monitor')
    time.sleep(.25)
    click('Panel')
    empty = until(lambda s: 'Camera' in s['actors'])
    assert 'App volume' not in empty['labels']
    assert {'Take Screenshot', 'Settings', 'Lock Screen', 'Power Off Menu'} <= empty['actors'].keys()
    assert '64%' in empty['labels']
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    time.sleep(.3)
    # Short-lived streams should never need a slider in a closed menu.
    apps.extend(stream(f'Temporary {n}', .2) for n in range(4))
    hidden = until(lambda s: len(s['audio']) == 4)
    print(f"Closed menu with four streams created {hidden['rows']} mixer rows.")
    assert hidden['rows'] == 0, hidden
    for process in apps:
        process.terminate()
        process.wait()
    apps.clear()
    until(lambda s: not s['audio'])
    apps.extend([stream('Player', .45), stream('Chromium', .25),
                 subprocess.Popen(['python3', 'tests/controls/player.py'])])
    until(lambda s: len(s['audio']) == 2)
    keys.send(keys.SUPER, True)
    keys.tap(ord('s'))
    keys.send(keys.SUPER, False)
    until(lambda s: 'Camera' in s['actors'])
    opened = until(lambda s: {'Player volume', 'Chromium volume', 'Pause'} <= s['actors'].keys())
    assert opened['rows'] == 2 and 'Evening Light' in opened['labels'], opened
    time.sleep(.3)
    click('Player volume', .4)
    until(lambda s: any(n == 'Player' and 35 < v < 45 for n, v, _ in s['audio']))
    tab_to('Player volume')
    apps.append(stream('Player', .45))
    grouped = until(lambda s: len(s['audio']) == 3 and ['Player', 77, False] in s['audio'])
    assert grouped['labels'].count('Player') == 1
    assert grouped.get('focused') == 'Player volume', grouped
    keys.tap(0xff51)  # Left reduces both streams from the louder one's level.
    until(lambda s: s['audio'].count(['Player', 67, False]) == 2)
    click('Player volume', .4)
    until(lambda s: sum(n == 'Player' and 35 < v < 45 for n, v, _ in s['audio']) == 2)
    if state().get('focused') != 'Player volume':
        tab_to('Player volume')
    extra = apps.pop()
    extra.terminate()
    extra.wait()
    single = until(lambda s: len(s['audio']) == 2)
    assert single.get('focused') == 'Player volume', single
    click('Mute Chromium', .65)  # The app name is part of the button.
    until(lambda s: ['Chromium', 63, True] in s['audio'] and 'Muted' in s['labels'])
    capture('muted')
    click('Unmute Chromium')
    until(lambda s: ['Chromium', 63, False] in s['audio'])
    click('Pause')
    until(lambda s: 'Play' in s['actors'])
    click('Next')
    until(lambda s: 'Northern Skies' in s['labels'])
    click('Previous')
    until(lambda s: 'Evening Light' in s['labels'])
    click('Play')
    until(lambda s: 'Pause' in s['actors'])
    print('App volume, mute and media transport passed.')
    for device in ['Camera', 'Microphone']:
        click(device)
        assert privacy(device.lower()) == 'true'
        click(device)
        assert privacy(device.lower()) == 'false'
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.privacy',
                    'disable-camera', 'true'], check=True)
    until(lambda s: 'Blocked' in s['labels'])
    click('Do Not Disturb')
    motion(keys, -3000, 3000)
    keys.stop()
    capture('controls')
    keys = Keys()
    click('Output', .5)
    assert '0.5' in subprocess.check_output(['wpctl', 'get-volume', '@DEFAULT_AUDIO_SINK@'], text=True)
    click('Power Off Menu')
    until(lambda s: s['power'] and not s['open'])
    capture('power')
    keys.tap(keys.ESC)
    until(lambda s: not s['power'])
    # Changes to existing controls while closed must be visible on reopening.
    subprocess.run(['wpctl', 'set-volume', '@DEFAULT_AUDIO_SINK@', '0.72'], check=True)
    subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.mpris.MediaPlayer2.ControlsTest',
                    '--object-path', '/org/mpris/MediaPlayer2',
                    '--method', 'org.mpris.MediaPlayer2.Player.Next'], check=True)
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', "['power@a5os']"], check=True)
    time.sleep(.5)
    click('Panel')
    until(lambda s: 'Camera' in s['actors'] and {'72%', 'Northern Skies'} <= set(s['labels']))
    time.sleep(.3)
    click('Power Off Menu')
    until(lambda s: 'Camera' not in s['actors'])
    time.sleep(.4)
    keys.tap(keys.ESC)
    until(lambda s: 'Camera' in s['actors'])
    print('Privacy changes in both directions, output and native submenu passed.')
    if state()['height'] <= 600:
        apps.extend(stream(f'App {n}', .2) for n in range(6))
        apps.append(stream('A very long application name for the mixer', .2))
        until(lambda s: len(s['audio']) == 9)
        time.sleep(.25)
        crowded = state()
        x, y, w, h = crowded['actors']['Menu']
        assert 0 <= x and x + w <= crowded['width'] and 0 <= y and y + h <= crowded['height'], crowded
        for actor in ['Microphone', 'Camera', 'Network', 'Displays', 'Sound', 'Privacy', 'Pause']:
            assert visible(crowded, actor), crowded
        last = max((name for name in crowded['actors'] if name.endswith(' volume')),
                   key=lambda name: crowded['actors'][name][1])
        assert not visible(crowded, last), crowded
        tab_to('Privacy')
        tab_to(last)
        until(lambda s: visible(s, last))
        capture('narrow')
        keys.tap(keys.ESC)
        until(lambda s: not s['open'])
        click('Panel')
        until(lambda s: 'Camera' in s['actors'] and visible(s, 'Camera') and visible(s, 'Privacy'))
        print('Overflow mixer, keyboard scrolling and reopening passed.')
    for process in apps:
        process.terminate()
        process.wait()
    until(lambda s: 'App volume' not in s['labels'] and 'Pause' not in s['actors'])
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', "['controls@a5os']"], check=True)
    time.sleep(.5)
    until(lambda s: not s['active'])
    click('Panel')
    stock = until(lambda s: 'Dark Style' in s['actors'])
    assert not {'Control Center', 'Camera', 'App volume'}.intersection(stock['labels'])
    capture('restored')
    keys.tap(keys.ESC)
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', '[]'], check=True)
    time.sleep(.5)
    until(lambda s: s['active'])
    click('Panel')
    restored = until(lambda s: 'Camera' in s['actors'])
    assert restored['labels'].count('Control Center') == 1
    assert 'Blocked' in restored['labels']
    print('Stream cleanup, stock restoration and re-enable passed.')
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.a11y.interface',
                    'high-contrast', 'true'], check=True)
    until(lambda s: not s['themed'])
    capture('contrast')
    subprocess.run(['gsettings', 'reset', 'org.gnome.desktop.a11y.interface',
                    'high-contrast'], check=True)
    until(lambda s: s['themed'])
    click('Dark Style')
    time.sleep(.8)
    capture('light')
    click('Privacy')
    until(lambda s: not s['open'])
    route = Path.home() / 'route'
    until(lambda _: route.exists() and route.read_text().strip() == 'privacy')
    print('Light appearance and Settings route passed.')
    if os.environ.get('CONTROLS_SETTINGS'):
        subprocess.run(['gdbus', 'wait', '--session', '--timeout', '6', 'org.a5os.Settings'], check=True)
        time.sleep(1)
        capture('settings')


assert os.environ['A5OS_CONTROLS_TEST'] == '1'
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
apps = []
keys = Keys()
try:
    check()
finally:
    keys.stop()
    for process in apps:
        if process.poll() is None:
            process.terminate()
            process.wait()
