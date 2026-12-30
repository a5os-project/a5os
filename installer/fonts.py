#!/usr/bin/python3 -I
"""Give Debian's console fonts the few shapes that the wizard draws.

None of them has half blocks, a light and a heavy line look the same, and the
full block and the line leave gaps between cells in DejaVu. The wizard needs
all of these for its logo, rules and progress bar. A font keeps 256 glyphs, as
Linux drops the bright colors with 512. Symbols nobody types make room."""
import gzip
from pathlib import Path
import struct
import sys

PSF2 = b'\x72\xb5\x4a\x86'
# Cell size and source. Terminus was drawn for these pixels. DejaVu continues
# where it ends. src/console.rs chooses among the same sizes.
FONTS = {
    '64x118': 'DejaVu118x64', '48x89': 'DejaVu89x48', '40x74': 'DejaVu74x40', '32x59': 'DejaVu59x32',
    '28x51': 'DejaVu51x28', '24x43': 'DejaVu43x24', '20x36': 'DejaVu36x20',
    '16x32': 'TerminusBold32x16', '14x28': 'TerminusBold28x14', '12x24': 'TerminusBold24x12',
    '11x22': 'TerminusBold22x11', '10x20': 'TerminusBold20x10', '10x18': 'TerminusBold18x10',
    '8x16': 'TerminusBold16', '6x12': 'Terminus12x6',
}


def load(data):
    """Return the cell size, the glyphs and the characters that each one shows."""
    if data[:4] == PSF2:
        _, start, flags, count, size, height, width = struct.unpack_from('<7I', data, 4)
        rows = data[start + count * size:].split(b'\xff')
        # Combining sequences follow the single characters after 0xFE.
        shown = [row.split(b'\xfe')[0].decode() for row in rows[:count]]
        table = flags & 1
    elif data[:2] == b'\x36\x04':
        mode, size = data[2:4]
        start, count, height, width = 4, 512 if mode & 1 else 256, size, 8
        shown, single = [''], True
        for value, in struct.iter_unpack('<H', data[start + count * size:]):
            if value == 0xffff:
                shown.append('')
                single = True
            elif value == 0xfffe:
                single = False
            elif single:
                shown[-1] += chr(value)
        table = mode & 2
    else:
        raise ValueError('Not a console font')
    if not table or count != 256:
        raise ValueError('Expected 256 glyphs with a character table')
    glyphs = [data[start + i * size:start + (i + 1) * size] for i in range(count)]
    return width, height, glyphs, [set(row) for row in shown[:count]]


def bitmap(width, height, inside):
    stride = (width + 7) // 8
    rows = (sum(inside(x, y) << (stride * 8 - 1 - x) for x in range(width)) for y in range(height))
    return b''.join(row.to_bytes(stride, 'big') for row in rows)


def shapes(width, height):
    half = height // 2
    thick = max(.085, .8 / width)

    def line(size):
        top = (height - size) // 2
        return bitmap(width, height, lambda x, y: top <= y < top + size)

    def tick(x, y):
        # Two strokes that meet low on the left, measured in cell widths.
        px, py = (x + .5) / width, (y + .5 - half) / width
        for (ax, ay), (bx, by) in (((.14, .08), (.38, .34)), ((.38, .34), (.88, -.38))):
            along = ((px - ax) * (bx - ax) + (py - ay) * (by - ay)) / ((bx - ax) ** 2 + (by - ay) ** 2)
            along = min(1, max(0, along))
            if (px - ax - along * (bx - ax)) ** 2 + (py - ay - along * (by - ay)) ** 2 <= thick ** 2:
                return True
        return False

    # Each new shape takes over the slot of the symbol next to it.
    return {
        '█': ('█', bitmap(width, height, lambda x, y: True)),
        '─': ('─', line(max(1, height // 16))),
        '▀': ('¦', bitmap(width, height, lambda x, y: y < half)),
        '▄': ('¨', bitmap(width, height, lambda x, y: y >= half)),
        '━': ('¸', line(max(2, height // 8))),
        '✓': ('³', bitmap(width, height, tick)),
    }


def extend(data):
    width, height, glyphs, shown = load(data)
    drawn = shapes(width, height)
    # Find every slot before the first one changes hands.
    slots = {char: next(i for i, row in enumerate(shown) if spare in row)
             for char, (spare, _) in drawn.items()}
    for row in shown:
        row -= drawn.keys()
    for char, (_, glyph) in drawn.items():
        glyphs[slots[char]], shown[slots[char]] = glyph, {char}
    header = PSF2 + struct.pack('<7I', 0, 32, 1, len(glyphs), len(glyphs[0]), height, width)
    return header + b''.join(glyphs) + b''.join(''.join(sorted(row)).encode() + b'\xff' for row in shown)


def main():
    source, output = Path(sys.argv[1]), Path(sys.argv[2])
    for size, name in FONTS.items():
        font = extend(gzip.decompress((source / f'Lat15-{name}.psf.gz').read_bytes()))
        if '%dx%d' % load(font)[:2] != size:
            sys.exit(f'{name} is not {size}')
        (output / f'{size}.psf').write_bytes(font)


if __name__ == '__main__':
    main()
