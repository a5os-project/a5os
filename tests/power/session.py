"""Input checks for the recording-only Wayland session."""
import json
import os
from pathlib import Path
import subprocess
import time

from gi.repository import Gio, GLib
from keys import Keys
from pinning import button, motion

assert os.environ['DBUS_SYSTEM_BUS_ADDRESS'] != os.environ['DBUS_SESSION_BUS_ADDRESS']
assert '/run/dbus/' not in os.environ['DBUS_SYSTEM_BUS_ADDRESS']
assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
keys = Keys()
LEFT, UP, RIGHT, DOWN = range(0xff51, 0xff55)
TAB, SPACE, SHIFT = 0xff09, 0x20, 0xffe1
HOME, END = 0xff50, 0xff57


def call(method, args=None):
    return keys.bus.call_sync(
        'org.gnome.Shell', '/org/a5os/PowerTest', 'org.a5os.PowerTest',
        method, args, None, 0, 3000, None).unpack()


def state():
    return json.loads(call('State')[0])


def capture(label):
    time.sleep(.25)
    call('Capture', GLib.Variant('(s)', (label,)))


def shortcut(sym=keys.ESC):
    keys.send(keys.SUPER, True)
    keys.tap(sym)
    keys.send(keys.SUPER, False)
    time.sleep(.25)


def tap(sym):
    keys.tap(sym)
    time.sleep(.12)


def check(title='Power', focus='Cancel'):
    current = state()
    assert (current.get('title'), current.get('focus')) == (title, focus), current
    x, y, width, height = current['bounds']
    screen_width, screen_height = current['screen']
    assert 0 < x < x + width < screen_width and 0 < y < y + height < screen_height, current
    actions = {'Lock', 'Suspend', 'Log Out', 'Restart', 'Shut Down'}
    expected_buttons = actions if title == 'Power' else {title[:-1]}
    assert set(current['buttons']) == expected_buttons | {'Cancel'}, current
    for left, top, w, h in current['buttons'].values():
        assert w >= 80 and h >= 32, current
        assert x <= left <= x + width - w and y <= top <= y + height - h, current
    return current


def click(name):
    x, y, width, height = state()['buttons'][name]
    target = [round(x + width / 2), round(y + height / 2)]
    # Mutter can stop a single relative motion on a monitor boundary.
    for _ in range(3):
        px, py = state()['pointer']
        if [px, py] == target:
            break
        motion(keys, target[0] - px, target[1] - py)
    assert state()['pointer'] == target, (state()['pointer'], target)
    button(keys, True)
    button(keys, False)


expected = []


def closed(request=None):
    assert not state(), state()
    if request:
        expected.append(request)
    log = (Path.home() / 'shell.log').read_text().splitlines()
    calls = [line.split()[-1] for line in log if line.startswith('POWER request ')]
    assert calls == expected, (calls, expected)


try:
    tap(keys.ESC)
    time.sleep(.5)
    shortcut()
    check()
    assert 'POWER refresh' in (Path.home() / 'shell.log').read_text()
    assert call('Open')[0]
    capture('power-menu')
    tap(keys.ENTER)
    closed()
    shortcut()
    tap(LEFT)
    check(focus='Shut Down')
    tap(keys.ESC)
    closed()
    shortcut()
    tap(END)
    tap(keys.ENTER)
    closed('power-off')
    shortcut()
    tap(TAB)
    check(focus='Lock')
    keys.send(SHIFT, True)
    tap(TAB)
    keys.send(SHIFT, False)
    check()
    tap(END)
    check(focus='Shut Down')
    tap(HOME)
    check(focus='Lock')
    tap(keys.ESC)
    closed()
    print('Power defaults to Cancel. Tab, Shift+Tab, Home, End, Enter and Escape passed.')

    assert call('Open')[0]
    time.sleep(.25)
    tap(DOWN)
    check(focus='Lock')
    tap(SPACE)
    closed('lock-screen')
    shortcut()
    tap(UP)
    tap(LEFT)
    check(focus='Restart')
    tap(keys.ENTER)
    closed('restart')
    print('Power dispatched lock, restart and shutdown directly from the keyboard.')

    for label, action in [('Restart', 'restart'), ('Shut Down', 'power-off')]:
        shortcut()
        click(label)
        closed(action)
    for label, action in [('Suspend', 'suspend'), ('Log Out', 'logout')]:
        shortcut()
        click(label)
        check(label + '?')
        if action == 'logout':
            capture('power-confirm')
        tap(keys.ESC)
        closed()
        shortcut()
        click(label)
        check(label + '?')
        click(label)
        closed(action)
    shortcut()
    click('Cancel')
    closed()
    print('Power pointer selection, cancellation and recording-only requests passed.')

    shortcut()
    click('Suspend')
    tap(RIGHT)
    check('Suspend?', 'Suspend')
    call('SetSuspend', GLib.Variant('(b)', (False,)))
    tap(RIGHT)
    assert 'no longer available' in check('Suspend?')['description']
    click('Suspend')
    check('Suspend?')
    tap(keys.ESC)
    closed()
    shortcut()
    tap(RIGHT)
    tap(RIGHT)
    check(focus='Log Out')
    call('SetSuspend', GLib.Variant('(b)', (True,)))
    tap(LEFT)
    check(focus='Suspend')
    call('SetSuspend', GLib.Variant('(b)', (False,)))
    check()
    call('SetSuspend', GLib.Variant('(b)', (True,)))
    tap(keys.ESC)
    closed()
    print('Power handles permission changes during confirmation and skips unavailable actions.')

    shortcut()
    subprocess.run(['gnome-extensions', 'disable', 'power@a5os'], check=True)
    time.sleep(.4)
    closed()
    assert not call('Open')[0]
    shortcut()
    closed()
    shortcut(ord('s'))
    assert call('NativeMenu')[0]
    time.sleep(.25)
    tap(keys.ESC)
    tap(keys.ESC)
    time.sleep(.3)
    subprocess.run(['gnome-extensions', 'enable', 'power@a5os'], check=True)
    time.sleep(.4)
    shortcut()
    check()
    tap(keys.ESC)
    closed()
    print('Power disable released the grab, the native power menu opened and re-enable passed.')

    binding = Gio.Settings.new('org.a5os.power')
    binding.set_strv('a5os-open-power-menu', [])
    Gio.Settings.sync()
    time.sleep(.3)
    shortcut()
    closed()
    assert call('Open')[0]
    time.sleep(.2)
    check()
    tap(keys.ESC)
    closed()
    binding.reset('a5os-open-power-menu')
    Gio.Settings.sync()
    print('Clearing the power shortcut leaves the dialog API available.')

    interface = Gio.Settings.new('org.gnome.desktop.interface')
    interface.set_string('color-scheme', 'prefer-light')
    Gio.Settings.sync()
    time.sleep(.6)
    shortcut()
    check()
    capture('power-light')
    click('Suspend')
    check('Suspend?')
    capture('power-light-confirm')
    tap(keys.ESC)
    closed()
    a11y = Gio.Settings.new('org.gnome.desktop.a11y.interface')
    a11y.set_boolean('high-contrast', True)
    Gio.Settings.sync()
    time.sleep(.6)
    shortcut()
    tap(RIGHT)
    check(focus='Lock')
    capture('power-contrast')
    tap(keys.ESC)
    closed()
    print('Power light and high-contrast layouts captured and cancelled.')
finally:
    keys.stop()
