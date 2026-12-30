"""Note the recovery key that setup shows, like a person with a sheet of paper.

Text recognition mixes up letters in a word that means nothing. On a console every
letter looks exactly the same each time, so learn them from the sentences around
the key and compare cells.
"""
from pathlib import Path
import re
import time

from PIL import Image

# The installer picks one of these cell sizes for the screen.
SOURCE = Path(__file__).resolve().parents[2] / 'installer/src/console.rs'
FONTS = [(int(width), int(height)) for width, height in
         re.findall(r'^    \((\d+), (\d+)\),$', SOURCE.read_text(), re.M)]
TITLE = 'Write down your recovery key'
KNOWN = [TITLE, 'It opens this disk if you forget the passphrase.', 'Small letters and hyphens, exactly as shown.',
         'only time you see it. Setup saves no copy.', 'Next, setup hides it and asks you for a part of it.']
LENGTH = 39


def rows(image, width, height):
    """The screen as rows of cells. An empty cell is an empty string."""
    for top in range(0, image.height - height + 1, height):
        line = image.crop((0, top, image.width, top + height))
        cells = (line.crop((left, 0, left + width, height)).tobytes() for left in range(0, image.width - width + 1, width))
        yield [cell if any(cell) else b'' for cell in cells]


def learn(line, text, start):
    """What each character looks like, if this row can be this text."""
    cells, seen = line[start:start + len(text)], {}
    if len(cells) < len(text) or any(line[:start]) or any(line[start + len(text):]):
        return None
    for char, cell in zip(text, cells):
        if (char == ' ') != (cell == b'') or seen.setdefault(char, cell) != cell:
            return None
    return seen if len(set(seen.values())) == len(seen) else None


def black_and_white(path):
    with Image.open(path) as image:
        red, green, blue = image.convert('RGB').split()
        # The brightest channel, since the key has the accent color.
        bright = [channel.point(lambda level: 255 if level > 110 else 0) for channel in (red, green, blue)]
        return Image.merge('RGB', bright).convert('L').point(lambda level: 1 if level else 0)


def key_rows(screen):
    """Rows with one word as long as a key and hyphens in the right places."""
    for line in screen:
        filled = [i for i, cell in enumerate(line) if cell]
        if len(filled) == LENGTH and filled[-1] - filled[0] == LENGTH - 1:
            word = line[filled[0]:filled[-1] + 1]
            if len(set(word[4::5])) == 1 and word[4] not in [cell for i, cell in enumerate(word) if i % 5 != 4]:
                yield word


def shown(path):
    """The key on this screen, or None while the page is not complete."""
    image = black_and_white(path)
    for width, height in FONTS:
        screen = list(rows(image, width, height))
        for line in screen:
            start = next((i for i, cell in enumerate(line) if cell), None)
            if start is None or not learn(line, TITLE, start):
                continue
            letters = {}
            for text in KNOWN:
                found = [seen for other in screen if (seen := learn(other, text, start))]
                if len(found) != 1:
                    return None
                letters.update(found[0])
            names = {cell: char for char, cell in letters.items()}
            for word in key_rows(screen):
                # No sentence contains b or z. Only b is as tall as a d.
                tall = next(i for i, byte in enumerate(letters['d']) if byte) // width
                key = ''
                for i, cell in enumerate(word):
                    top = next(n for n, byte in enumerate(cell) if byte) // width
                    key += '-' if i % 5 == 4 else names.get(cell) or ('b' if top <= tall else 'z')
                return key
    return None


def missing(path):
    """The first of the two groups that setup asks for."""
    image = black_and_white(path)
    for width, height in FONTS:
        for word in key_rows(rows(image, width, height)):
            groups = [word[i:i + 4] for i in range(0, LENGTH, 5)]
            kinds = [group[0] for group in groups if len(set(group)) == 1]
            asked = [i for i, kind in enumerate(kinds) if kinds.count(kind) == 2]
            if len(kinds) == 8 and len(set(kinds)) == 2 and len(asked) == 2 and asked[1] == asked[0] + 1:
                return asked[0]
    return None


def note(shot, type_keys, hyphen='-', timeout=30):
    """Confirm the key and return the physical keys that type it, as on a US keyboard.

    `hyphen` is the US name of the key that types one on the chosen layout.
    """
    def until(read):
        end = time.monotonic() + timeout
        while (found := read(shot())) is None:
            if time.monotonic() > end:
                raise RuntimeError('Setup shows no recovery key')
            time.sleep(.3)
        return found
    key = until(shown)
    type_keys('\n')
    start = until(missing) * 5
    type_keys(key[start:start + 9].replace('-', hyphen) + '\n')
    return key.replace('-', hyphen)
