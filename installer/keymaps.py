#!/usr/bin/python3 -I
"""Build the installer's console maps from the same XKB layouts as the desktop."""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import re
import string
import subprocess
import sys

# Everything the wizard accepts. The console map has to reach each character
# with at most Shift, AltGr or both. Those are its first four columns.
NEEDED = {ord(c) for c in string.printable if c.isprintable()}
# A recovery key consists of these, see src/keys.rs. They need a key of their own,
# without a modifier. Burmese has Latin letters behind AltGr on the console, but
# not at the startup prompt, where nobody could unlock the disk any more.
PLAIN = {ord(c) for c in 'abdefghkmnprstuz-'}
NAMES = {f'dead_{name}': ord(char) for name, char in
         (('grave', '`'), ('circumflex', '^'), ('tilde', '~'))}


def layouts(catalog):
    rows = catalog.split('! layout', 1)[1].split('\n!', 1)[0].splitlines()
    return [row.split()[0] for row in rows if row.strip()]


def typed(console_map):
    """Return what the keys type directly, what needs a dead key and Space, and
    whether setup can use this map."""
    symbols, plain = [], []
    # ckbcomp lists all modifier columns on one line, or one line for each
    # combination when the map has special cases such as Finnish dead keys.
    for modifiers, row in re.findall(r'^([a-z ]*?) *keycode +\d+ = (.*)$', console_map, re.M):
        if not modifiers:
            symbols += row.split()[:4]
            plain += row.split()[:1]
        elif set(modifiers.split()) <= {'plain', 'shift', 'altgr'}:
            symbols.append(row.strip())
            if modifiers == 'plain':
                plain.append(row.strip())
    found, dead = set(), set()
    for symbol in symbols:
        symbol = symbol.lstrip('+')
        if symbol.startswith('U+'):
            found.add(int(symbol[2:], 16))
        elif symbol in NAMES:
            dead.add(NAMES[symbol])
    plain = {int(symbol.lstrip('+')[2:], 16) for symbol in plain if symbol.lstrip('+').startswith('U+')}
    return found, dead - found, NEEDED <= found | dead and PLAIN <= plain


def build(layout, output):
    if not re.fullmatch('[A-Za-z0-9_-]+', layout):
        return False
    result = subprocess.run(['ckbcomp', '-model', 'pc105', '-layout', layout],
                            capture_output=True, text=True)
    _, dead, usable = typed(result.stdout)
    if result.returncode or not usable:
        return False
    # The wizard refuses these in passwords. Setup, the unlock prompt and
    # sign-in each combine dead keys on their own, and a difference between
    # them would lock someone out of the disk.
    (output / f'{layout}.dead').write_text(''.join(map(chr, sorted(dead))) + '\n')
    (output / f'{layout}.kmap').write_text(result.stdout)
    return True


def main():
    catalog, output = Path(sys.argv[1]).read_text(), Path(sys.argv[2])
    names = layouts(catalog)
    with ThreadPoolExecutor(8) as pool:
        done = dict(zip(names, pool.map(lambda name: build(name, output), names)))
    if not done.get('us'):
        sys.exit('Cannot build the US console map')
    print(f'{sum(done.values())} of {len(names)} layouts available during setup. US keys for '
          + ' '.join(sorted(name for name, ok in done.items() if not ok)))


if __name__ == '__main__':
    main()
