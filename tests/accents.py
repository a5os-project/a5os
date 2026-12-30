"""Check rendered pixels after live accent changes in a private X11 session."""
from pathlib import Path
import os
import subprocess
import sys
import time

import gi
from PIL import Image, ImageColor

gi.require_version('Atspi', '2.0')
from gi.repository import Atspi, GLib

assert os.environ['GSETTINGS_BACKEND'] == 'keyfile'
assert os.environ['AT_SPI_BUS_ADDRESS'] == os.environ['DBUS_SESSION_BUS_ADDRESS']
mode, output = sys.argv[1:]
shots = Path(output)
shots.mkdir(parents=True, exist_ok=True)
Atspi.init()


def children(node):
    if node is None:
        return
    yield node
    for i in range(node.get_child_count()):
        yield from children(node.get_child_at_index(i))


def swatch(name):
    for _ in range(40):
        try:
            for node in children(Atspi.get_desktop(0)):
                if node.get_role() == Atspi.Role.TOGGLE_BUTTON and node.get_name() == name:
                    return node
        except GLib.Error:
            pass
        time.sleep(.1)
    raise AssertionError(name)


def x(*args):
    return subprocess.check_output(['xdotool', *args], text=True, timeout=6).splitlines()


def activate(title):
    window = x('search', '--sync', '--onlyvisible', '--name', title)[0]
    x('windowactivate', '--sync', window)
    return window


def check(window, title, color, minimum):
    path = shots / f'{mode}-{title}.png'
    time.sleep(.45)
    subprocess.run(['import', '-window', window, path], check=True, timeout=4)
    with Image.open(path) as image:
        pixels = image.convert('RGB')
        colors = {rgb: n for n, rgb in pixels.getcolors(pixels.width * pixels.height)}
        count = colors.get(ImageColor.getrgb(color), 0)
        assert count >= minimum, (path, color, count)
        return pixels


purple, green, orange = [swatch(name) for name in ('Purple', 'Green', 'Orange')]
files = subprocess.Popen(['harbor', Path.home()])
try:
    window = activate('Home — Files')
    x('key', 'ctrl+1')
    check(window, 'original', '#ffa36c', 5000)
    assert purple.do_action(0)
    grid = check(window, 'grid', '#c5a5ff', 5000)
    colors = grid.get_flattened_data()
    assert (255, 163, 108) not in colors
    assert (109, 218, 213) in colors  # personal Videos override
    ink = '#7243b8' if mode == 'light' else '#c5a5ff'
    assert ImageColor.getrgb(ink) in grid.crop((0, 0, 175, grid.height)).get_flattened_data()
    x('key', 'ctrl+2')
    x('windowsize', window, '650', '520')
    check(window, 'list', '#c5a5ff', 300)
    x('key', 'ctrl+l')
    x('type', str(Path.home() / 'Vacation'))
    x('key', 'Return')
    check(window, 'empty', '#c5a5ff', 400)
    assert green.do_action(0)
    check(window, 'empty-green', '#91dca2', 400)
    lumen = subprocess.Popen(['lumen'])
    try:
        launcher = activate('App and Window Search')
        x('type', 'Files')
        before = check(launcher, 'launcher-green', '#91dca2', 75)
        assert purple.do_action(0)
        after = check(launcher, 'launcher-purple', '#c5a5ff', 75)
        assert ImageColor.getrgb(ink) in after.crop((0, 0, after.width, 48)).get_flattened_data()
        # A large area must change with the selected row, beyond the icon itself.
        changed = sum(a != b for a, b in zip(before.get_flattened_data(), after.get_flattened_data()))
        assert changed > 10000, changed
        x('key', 'Escape')
    finally:
        lumen.terminate()
        lumen.wait(timeout=4)
    x('windowactivate', '--sync', window, 'key', 'alt+Up')
    x('key', 'ctrl+1')
    assert orange.do_action(0)
    check(window, 'restored', '#ffa36c', 2000)
    print(f'{mode} accent changes reached Files and Lumen.')
finally:
    files.terminate()
    files.wait(timeout=4)
