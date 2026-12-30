#!/usr/bin/python3 -I
# SPDX-License-Identifier: MIT
"""Type a recovery key and a passphrase on every keyboard that setup offers.

Setup reads the keys through a console map from ckbcomp. The startup prompt reads
them through libxkbcommon, with the same calls as here and the first layout of
/etc/default/keyboard. Recovery mode uses the console map again. In all of them,
the same keys have to give the same letters. Needs console-setup, xkb-data and
libxkbcommon0. Opens no device and changes nothing.
"""
from concurrent.futures import ThreadPoolExecutor
import ctypes
from pathlib import Path
import re
import runpy
import subprocess
import sys

HERE = Path(__file__).resolve().parent
KEYMAPS = runpy.run_path(str(HERE.parent / 'keymaps.py'))
CATALOG = Path('/usr/share/X11/xkb/rules/base.lst')
# Modifiers in the order of the console map's first four columns.
COLUMNS = [(), ('shift',), ('altgr',), ('shift', 'altgr')]
KEYS = {'shift': 42, 'altgr': 100}
# A placeholder without a file. Neither side can load it, so both keep US keys.
PLACEHOLDER = {'custom'}


class Names(ctypes.Structure):
    _fields_ = [(name, ctypes.c_char_p) for name in ('rules', 'model', 'layout', 'variant', 'options')]


xkb = ctypes.CDLL('libxkbcommon.so.0')
for name in ('xkb_context_new', 'xkb_keymap_new_from_names', 'xkb_state_new'):
    getattr(xkb, name).restype = ctypes.c_void_p
context = ctypes.c_void_p(xkb.xkb_context_new(0))


def prompt(layout, variant='', options=''):
    """What each key and modifier types at the startup prompt."""
    names = Names(None, b'pc105', *(text.encode() for text in (layout, variant, options)))
    keymap = ctypes.c_void_p(xkb.xkb_keymap_new_from_names(context, ctypes.byref(names), 0))
    if not keymap:
        raise SystemExit(f'{layout} has no keymap')
    found = {}
    for column, modifiers in enumerate(COLUMNS):
        state = ctypes.c_void_p(xkb.xkb_state_new(keymap))
        for modifier in modifiers:
            xkb.xkb_state_update_key(state, KEYS[modifier] + 8, 1)
        for code in range(1, 128):
            text = ctypes.create_string_buffer(8)
            xkb.xkb_state_key_get_utf8(state, code + 8, text, 8)
            found.setdefault(text.value.decode(), set()).add((code, column))
        xkb.xkb_state_unref(state)
    xkb.xkb_keymap_unref(keymap)
    return found


def console(text):
    """The same for the text console."""
    found = {}
    for code, row in re.findall(r'^keycode +(\d+) = (.*)$', text, re.M):
        for column, symbol in enumerate(row.split()[:4]):
            if match := re.fullmatch(r'\+?U\+([0-9a-f]{4})', symbol):
                found.setdefault(chr(int(match[1], 16)), set()).add((int(code), column))
    # Layouts with special cases have one line for each combination.
    for modifiers, code, symbol in re.findall(
            r'^((?:plain|shift|altgr)(?: (?:shift|altgr))*) +keycode +(\d+) = (\S+)', text, re.M):
        pressed = tuple(name for name in ('shift', 'altgr') if name in modifiers.split())
        if match := re.fullmatch(r'\+?U\+([0-9a-f]{4})', symbol):
            found.setdefault(chr(int(match[1], 16)), set()).add((int(code), COLUMNS.index(pressed)))
    return found


def console_map(layout):
    result = subprocess.run(['ckbcomp', '-model', 'pc105', '-layout', layout], capture_output=True, text=True)
    # The decision that keymaps.py makes for the image.
    return result.stdout, not result.returncode and KEYMAPS['typed'](result.stdout)[2]


def main():
    source = (HERE.parent / 'src/keys.rs').read_text()
    letters = re.search(r'const LETTERS: .* = b"([a-z]+)";', source)[1]
    if len(set(letters)) != 16 or {ord(c) for c in letters + '-'} != KEYMAPS['PLAIN']:
        raise SystemExit('The key needs the 16 letters that keymaps.py requires of a layout')
    layouts = [name for name in KEYMAPS['layouts'](CATALOG.read_text()) if name not in PLACEHOLDER]
    with ThreadPoolExecutor(8) as pool:
        maps = dict(zip(layouts, pool.map(console_map, layouts)))
    us, problems, own = maps['us'][0], [], 0
    for layout in layouts:
        text, usable = maps[layout]
        own += usable
        # What the engine writes to /etc/default/keyboard for each kind.
        startup = prompt(layout) if usable else prompt(f'us,{layout}', ',', 'grp:alt_shift_toggle')
        setup, dead = console(text if usable else us), KEYMAPS['typed'](text if usable else us)[1]
        for letter in letters + '-':
            if not any(column == 0 for _, column in setup.get(letter, set()) & startup.get(letter, set())):
                problems.append(f'{layout}: {letter!r} is not on the same key in setup and at startup')
        # The same holds for whatever a passphrase can contain.
        for code in KEYMAPS['NEEDED'] - dead:
            if not setup.get(chr(code), set()) & startup.get(chr(code), set()):
                problems.append(f'{layout}: {chr(code)!r} in a passphrase cannot be typed at startup')
    if problems:
        sys.exit('\n'.join(problems))
    print(f'A recovery key can be typed on {len(layouts)} layouts, {own} with their own keys and '
          f'{len(layouts) - own} with US keys first. Setup and startup agree on every key.')


if __name__ == '__main__':
    main()
