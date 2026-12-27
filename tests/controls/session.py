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


def check():
    global keys
    keys.tap(keys.ESC)
    time.sleep(.4)
    click('Panel')
    empty = until(lambda s: 'Camera' in s['actors'])
    assert 'App volume' not in empty['labels']
    assert {'Take Screenshot', 'Settings', 'Lock Screen', 'Power Off Menu'} <= empty['actors'].keys()
    assert '64%' in empty['labels']
    apps.extend([stream('Player', .45), stream('Chromium', .25),
                 subprocess.Popen(['python3', 'tests/controls/player.py'])])
    until(lambda s: {'Player volume', 'Chromium volume', 'Pause'} <= s['actors'].keys())
    time.sleep(.3)
    click('Player volume', .4)
    until(lambda s: any(n == 'Player' and 35 < v < 45 for n, v, _ in s['audio']))
    apps.append(stream('Player', .45))
    until(lambda s: len(s['audio']) == 3)
    click('Player volume', .4)
    grouped = until(lambda s: sum(n == 'Player' and 35 < v < 45 for n, v, _ in s['audio']) == 2)
    assert grouped['labels'].count('Player') == 1
    click('Mute Chromium')
    until(lambda s: ['Chromium', 63, True] in s['audio'])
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
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', "['power@a5os']"], check=True)
    time.sleep(.5)
    click('Panel')
    until(lambda s: 'Camera' in s['actors'])
    time.sleep(.3)
    click('Power Off Menu')
    until(lambda s: 'Camera' not in s['actors'])
    time.sleep(.4)
    keys.tap(keys.ESC)
    until(lambda s: 'Camera' in s['actors'])
    print('Privacy changes in both directions, output and native submenu passed.')
    if state()['height'] <= 600:
        apps.extend(stream(f'App {n}', .2) for n in range(7))
        until(lambda s: len(s['audio']) == 10)
        time.sleep(.25)
        for _ in range(45):
            keys.tap(0xff09)  # Tab through the real menu, including off-screen actors.
            time.sleep(.04)
            if state().get('focused') == 'Privacy':
                break
        time.sleep(.45)
        crowded = state()
        assert crowded.get('focused') == 'Privacy', crowded
        for actor in ['Menu', 'Privacy']:
            x, y, w, h = crowded['actors'][actor]
            assert x >= 0 and y + h <= crowded['height'], crowded
        capture('narrow')
        print('Overflow mixer and keyboard scrolling passed.')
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
