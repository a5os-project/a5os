"""Exercise the actual Shell actors on the disposable Wayland display."""
import json
import os
from pathlib import Path
import subprocess
import time

from gi.repository import Gio, GLib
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
    viewport = 'Menu' if name in ['Open Settings', 'Settings shortcuts'] else 'Viewport'
    left, top, width, height = snapshot['actors'][viewport]
    return (w > 0 and h > 0 and left <= x and top <= y
            and x + w <= left + width + 1 and y + h <= top + height + 1)


def click(name, fraction=.5, delay=.15):
    current = state()
    x, y, width, height = current['actors'][name]
    motion(keys, -3000, 3000)
    motion(keys, x + width * fraction, y + height / 2 - current['height'] + 1)
    button(keys, True)
    button(keys, False)
    time.sleep(delay)


def stream(name, volume):
    return subprocess.Popen([
        'gst-launch-1.0', '-q', 'audiotestsrc', 'wave=silence', 'is-live=true',
        '!', 'pulsesink', 'client-name=' + name, f'volume={volume}',
    ])


def inhibited():
    return (Path.home() / 'idle-inhibited').exists()


def power_modes():
    service = subprocess.Popen(['python3', 'tests/controls/services.py', 'power'])
    try:
        until(lambda s: 'Power Mode' in s['actors'] and 'Balanced' in s['labels'])
        time.sleep(.35)
        click('Open power profiles menu')
        until(lambda s: 'Performance' in s['actors'] and 'Power Saver' in s['actors'])
        capture('power-mode')
        click('Performance')
        until(lambda s: 'Performance' in s['labels'] and 'Keep Awake' in s['actors'])
        # Two-profile devices still offer explicit selection.
        subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.freedesktop.UPower.PowerProfiles',
                        '--object-path', '/org/freedesktop/UPower/PowerProfiles',
                        '--method', 'org.freedesktop.UPower.PowerProfiles.Limit'], check=True)
        until(lambda s: 'Balanced' in s['labels'] and 'Open power profiles menu' in s['actors'])
        time.sleep(.35)
        click('Open power profiles menu')
        choices = until(lambda s: 'Power Saver' in s['actors'])
        assert 'Performance' not in choices['actors']
        time.sleep(.35)
        click('Power Saver')
        until(lambda s: 'Power Saver' in s['labels'] and 'Keep Awake' in s['actors'])
        probe('Devices', GLib.Variant('(b)', (True,)))
        devices = until(lambda s: all(s['actors'].get(name, [0] * 4)[3]
                                     for name in ['Wi-Fi', 'Bluetooth']))
        assert 'Night Light' not in devices['actors']
        assert devices['actors']['Wi-Fi'][1] < devices['actors']['Bluetooth'][1]
        x, y, w, h = devices['actors']['Menu']
        assert 0 <= x and x + w <= devices['width'], devices
        capture('devices')
        probe('Devices', GLib.Variant('(b)', (False,)))
    finally:
        service.terminate()
        service.wait()
    until(lambda s: 'Power Mode' not in s['actors'])
    time.sleep(.35)
    print('Power Mode profiles, external changes and service removal passed.')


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


def clipboard_history():
    keys.send(0xffe3, True)
    keys.tap(0xffc6)  # Ctrl+F9
    keys.send(0xffe3, False)
    until(lambda s: 'Turn on history' in s['actors'])
    time.sleep(.3)
    click('Settings shortcuts')
    links = until(lambda s: s.get('focused') == 'Network' and s['page'] == [255, 0, False])
    assert 'Turn on history' not in links['actors'] and 'Keep Awake' not in links['actors']
    click('Clipboard history')
    history = until(lambda s: s.get('focused') == 'Turn on history')
    assert 'Network' not in history['actors']
    click('Back to controls')
    until(lambda s: s.get('focused') == 'Clipboard history' and 'Keep Awake' in s['actors'])
    animations = ['org.gnome.desktop.interface', 'enable-animations']
    subprocess.run(['gsettings', 'set', *animations, 'false'], check=True)
    until(lambda s: not s['animations'])
    click('Settings shortcuts', delay=0)
    links = until(lambda s: 'Network' in s['actors'])
    assert links['page'] == [255, 0, False], links
    time.sleep(.15)
    click('Settings shortcuts')
    until(lambda s: s.get('focused') == 'Settings shortcuts' and 'Keep Awake' in s['actors'])
    subprocess.run(['gsettings', 'reset', *animations], check=True)
    print('Exclusive pages, keyboard focus and reduced motion passed.')
    click('Clipboard history')
    click('Turn on history')
    until(lambda s: 'Turn off history' in s['actors'])
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    time.sleep(.35)
    extra = [f'{n} ' + 'Long text ' * 12 for n in range(10)] if state()['height'] <= 600 else []
    for text in [*extra, 'Saturday itinerary', 'Copenhagen Central Station', 'Saturday itinerary']:
        subprocess.run(['wl-copy', '--type', 'text/plain', text], check=True)
        time.sleep(.2)
    click('Panel')
    until(lambda s: 'Clipboard history' in s['actors'])
    time.sleep(.3)
    assert 'Saturday itinerary' not in state()['labels']
    click('Clipboard history')
    current = until(lambda s: 'Copenhagen Central Station' in s['actors'])
    assert current['labels'].count('Saturday itinerary') == 1, current
    capture('clipboard')
    assert visible(state(), 'Back to controls')
    assert visible(state(), 'Clear history')
    click('Copenhagen Central Station')
    until(lambda s: not s['open'])
    assert subprocess.check_output(['wl-paste', '--no-newline'], text=True) == 'Copenhagen Central Station'
    time.sleep(.4)
    click('Panel')
    until(lambda s: 'Clipboard history' in s['actors'])
    time.sleep(.3)
    click('Clipboard history')
    click('Clear history')
    until(lambda s: 'Clear history' not in s['actors'])
    click('Turn off history')
    until(lambda s: 'Turn on history' in s['actors'])
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    time.sleep(.3)
    print('Clipboard opt-in, shortcut, deduplication, selection, clear and opt-out passed.')


def check():
    global keys
    keys.tap(keys.ESC)
    time.sleep(.4)
    desktop_menu()
    clipboard_history()
    capture('desktop')
    click('Panel')
    until(lambda s: 'System Monitor' in s['actors'])
    capture('panel-open')
    # Compare wallpaper clear of the panel, pointer and popup even at 800×600.
    result = subprocess.run([
        'magick', 'compare', '-metric', 'AE', '-crop', '160x240+80+160',
        Path.home() / 'desktop.png', Path.home() / 'panel-open.png', 'null:',
    ], capture_output=True, text=True)
    assert result.returncode == 0, f'Wallpaper changed on opening Control Center: {result.stderr}'
    route = Path.home() / 'route'
    if not os.environ.get('CONTROLS_SETTINGS'):
        click('Open Settings')
        until(lambda s: not s['open'] and route.exists() and not route.read_text().strip())
        route.unlink()
        time.sleep(.3)
        click('Panel')
        until(lambda s: 'System Monitor' in s['actors'])
        time.sleep(.3)
    click('System Monitor')
    record = Path.home() / 'action'
    until(lambda s: not s['open'] and record.exists() and record.read_text().strip() == 'monitor')
    time.sleep(.25)
    probe('Split', GLib.Variant('(b)', (True,)))
    split = until(lambda s: s['gridStyled'] and s['gridControls'])
    assert not split['active'] and not split['themed'], split
    click('Panel')
    until(lambda s: 'Keep Awake' in s['actors'])
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    time.sleep(.3)
    probe('Split', GLib.Variant('(b)', (False,)))
    restored = until(lambda s: s['active'])
    assert not restored['gridStyled'] and not restored['gridControls'], restored
    click('Panel')
    empty = until(lambda s: 'Keep Awake' in s['actors'])
    assert 'App volume' not in empty['labels']
    removed = {'Take Screenshot', 'Settings', 'Lock Screen', 'Power Off Menu'}
    assert removed.isdisjoint(empty['actors']), empty
    assert 'System Monitor' in empty['actors']
    assert empty['statusIcon'] == 'preferences-system-symbolic', empty
    assert '64%' in empty['labels']
    assert {'Camera', 'Microphone', 'Night Light', 'Privacy'}.isdisjoint(empty['actors'])
    header = ['Open Settings', 'Settings shortcuts', 'Do Not Disturb', 'Clipboard history', 'System Monitor']
    assert 'Control Center' not in empty['labels']
    assert [empty['actors'][name][0] for name in header] == sorted(empty['actors'][name][0] for name in header)
    assert len({empty['actors'][name][1] for name in header}) == 1, empty
    assert empty['columns'] == 1
    assert empty['quiet']
    assert empty['labels'].count('Do Not Disturb') == 0
    assert 'Power Mode' not in empty['actors']
    click('Keep Awake')
    until(lambda s: s['awake'] == 'On' and inhibited())
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    time.sleep(.3)
    click('Panel')
    until(lambda s: s['awake'] == 'On' and inhibited())
    click('Keep Awake')
    until(lambda s: s['awake'] == 'Off' and not inhibited())
    print('Keep Awake requested idle only, survived dismissal and released on toggle.')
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
    until(lambda s: 'Keep Awake' in s['actors'])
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
    click('Do Not Disturb')
    until(lambda s: not s['quiet'])
    banners = ['org.gnome.desktop.notifications', 'show-banners']
    assert subprocess.check_output(['gsettings', 'get', *banners], text=True).strip() == 'true'
    subprocess.run(['gsettings', 'set', *banners, 'false'], check=True)
    until(lambda s: s['quiet'])
    click('Do Not Disturb')
    motion(keys, -3000, 3000)
    keys.stop()
    capture('controls')
    keys = Keys()
    click('Output', .5)
    assert '0.5' in subprocess.check_output(['wpctl', 'get-volume', '@DEFAULT_AUDIO_SINK@'], text=True)
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    # Changes to existing controls while closed must be visible on reopening.
    subprocess.run(['wpctl', 'set-volume', '@DEFAULT_AUDIO_SINK@', '0.72'], check=True)
    subprocess.run(['gdbus', 'call', '--session', '--dest', 'org.mpris.MediaPlayer2.ControlsTest',
                    '--object-path', '/org/mpris/MediaPlayer2',
                    '--method', 'org.mpris.MediaPlayer2.Player.Next'], check=True)
    time.sleep(.5)
    click('Panel')
    reopened = until(lambda s: 'Keep Awake' in s['actors'] and {'72%', 'Northern Skies'} <= set(s['labels']))
    assert removed.isdisjoint(reopened['actors']), reopened
    print('Do Not Disturb changes in both directions, output and reopening passed.')
    if state()['height'] <= 600:
        apps.extend(stream(f'App {n}', .2) for n in range(6))
        apps.append(stream('A very long application name for the mixer', .2))
        until(lambda s: len(s['audio']) == 9)
        time.sleep(.25)
        crowded = state()
        x, y, w, h = crowded['actors']['Menu']
        assert 0 <= x and x + w <= crowded['width'] and 0 <= y and y + h <= crowded['height'], crowded
        for actor in ['Keep Awake', 'Open Settings', 'Settings shortcuts', 'Pause']:
            assert visible(crowded, actor), crowded
        last = max((name for name in crowded['actors'] if name.endswith(' volume')),
                   key=lambda name: crowded['actors'][name][1])
        assert not visible(crowded, last), crowded
        tab_to('Keep Awake')
        tab_to(last)
        until(lambda s: visible(s, last))
        capture('narrow')
        keys.tap(keys.ESC)
        until(lambda s: not s['open'])
        click('Panel')
        until(lambda s: 'Keep Awake' in s['actors'] and visible(s, 'Keep Awake') and visible(s, 'Open Settings'))
        print('Overflow mixer, keyboard scrolling and reopening passed.')
    for process in apps:
        process.terminate()
        process.wait()
    until(lambda s: 'App volume' not in s['labels'] and 'Pause' not in s['actors'])
    click('Keep Awake')
    until(lambda s: s['awake'] == 'On' and inhibited())
    keys.tap(keys.ESC)
    until(lambda s: not s['open'])
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', "['controls@a5os']"], check=True)
    # Shell temporarily unexports the observer when rebasing extensions.
    for _ in range(60):
        time.sleep(.1)
        try:
            if not state()['active']:
                break
        except GLib.Error as e:
            if not e.matches(Gio.dbus_error_quark(), Gio.DBusError.UNKNOWN_METHOD):
                raise
    else:
        raise AssertionError('Control Center did not restore the stock menu')
    click('Panel')
    stock = until(lambda s: 'Dark Style' in s['actors'])
    assert not {'Control Center', 'Camera', 'App volume'}.intersection(stock['labels'])
    # Stock GNOME can only lock the screen through GDM, which A5OS replaces.
    assert removed - {'Lock Screen'} <= stock['actors'].keys(), stock
    assert stock['columns'] == 2 and 'Do Not Disturb' in stock['labels'], stock
    assert 'Keep Awake' not in stock['actors'] and not inhibited()
    assert stock['statusIcon'] == 'system-shutdown-symbolic', stock
    capture('restored')
    keys.tap(keys.ESC)
    subprocess.run(['gsettings', 'set', 'org.gnome.shell', 'disabled-extensions', '[]'], check=True)
    time.sleep(.5)
    until(lambda s: s['active'])
    click('Panel')
    restored = until(lambda s: 'Keep Awake' in s['actors'])
    assert 'Control Center' not in restored['labels'] and restored['labels'].count('Settings') == 1
    assert restored['columns'] == 1 and not restored['quiet']
    assert removed.isdisjoint(restored['actors']), restored
    print('Stream cleanup, stock restoration and re-enable passed.')
    subprocess.run(['gsettings', 'set', 'org.gnome.desktop.a11y.interface',
                    'high-contrast', 'true'], check=True)
    until(lambda s: not s['themed'])
    capture('contrast')
    subprocess.run(['gsettings', 'reset', 'org.gnome.desktop.a11y.interface',
                    'high-contrast'], check=True)
    until(lambda s: s['themed'])
    power_modes()
    before = state()
    assert before['dark']
    for dark in [False, True, False]:
        click('Dark Style', delay=0)
        switched = until(lambda s: s['dark'] == dark)
        assert switched['captures'] == before['captures'], 'Theme switch froze the desktop'
        assert switched['open'] and switched['themed']
    capture('light')
    click('Settings shortcuts')
    until(lambda s: {'Network', 'Displays', 'Sound', 'Privacy'} <= s['actors'].keys())
    capture('shortcuts')
    click('Privacy')
    until(lambda s: not s['open'])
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
