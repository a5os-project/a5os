"""Render Horizon pointers directly into the multi-size Xcursor file format."""
from pathlib import Path
import struct
import sys

import gi
gi.require_version('GdkPixbuf', '2.0')
from gi.repository import GdkPixbuf

INK = '#101014'
SIZES = (16, 20, 24, 28, 32, 36, 40, 44, 48, 56, 64, 72, 80, 96, 128)
IMAGE = 0xfffd0002
ARROW = 'M3.5 2.5V19L7 15.5L10 22L13.1 20.6L10.3 14.5H15.5Z'
ARROW_SHADOW = f'''<filter id="shadow" x="-50%" y="-50%" width="200%" height="200%">
    <feGaussianBlur stdDeviation="0.7"/>
    </filter>
    <g filter="url(#shadow)" opacity="0.4">
    <path transform="translate(0 0.6)" d="{ARROW}" fill="black" stroke="black" stroke-width="1"/>
    </g>'''


def shape(path, fill=INK, stroke='white', width=1.5):
    return f'<path d="{path}" fill="{fill}" stroke="{stroke}" stroke-width="{width}"/>'


def line(path, width=1.5, color=INK):
    return shape(path, 'none', color, width)


def rotate(svg, degrees):
    return f'<g transform="rotate({degrees} 12 12)">{svg}</g>'


def spinner(frame, small=False):
    # A stationary ring with a rotating highlight. No moving hotspot.
    transform = 'translate(11 10) scale(.5)' if small else ''
    body = '<circle cx="12" cy="12" r="9.5" fill="#22232d" stroke="white" stroke-width="1.3"/>'
    for i in range(12):
        bar = line('M12 5V8', 2, '#ffb28b' if i == 0 else 'white')
        body += f'<g opacity="{1-i*.069:.3f}">{rotate(bar, (frame-i)*30)}</g>'
    return f'<g transform="{transform}">{body}</g>'


def pointers():
    # Coordinates are in the 24 px design grid. The hand points at its fingertip.
    arrow = ARROW_SHADOW + shape(ARROW, 'black', 'white', 1)
    yield 'default', (3, 2), [arrow]
    yield 'progress', (3, 2), [arrow + spinner(i, True) for i in range(12)]
    yield 'wait', (12, 12), [spinner(i) for i in range(12)]
    for name, symbol in {
        'copy': 'M17.5 13.8v6.4M14.3 17h6.4',
        'alias': 'M14.3 20Q14 15 20.5 16M18 13.5l2.5 2.5-2.5 2.5',
        'context-menu': 'M14.5 14.7h6m-6 2.3h6m-6 2.3h6',
        'help': 'M15.4 15a2.1 2.1 0 1 1 3.2 1.7q-1.1.5-1.1 1.2m0 2v.1',
    }.items():
        badge = '<circle cx="17.5" cy="17" r="5.6" fill="#22232d" stroke="white" stroke-width="1.25"/>'
        yield name, (3, 2), [arrow + badge + line(symbol, 1.3, 'white')]

    for name, path, finger in [
        ('pointer', 'M8 13V4a1.6 1.6 0 0 1 3.2 0v5a1.6 1.6 0 0 1 3.2 0v.8a1.6 1.6 0 0 1 3.2 0v1a1.5 1.5 0 0 1 3 .3V15q0 2-2.5 6H10l-6-8q-1.4-3 1.5-2.4Z', 'M11.2 9v3m3.2-2.4v2.8m3.2-1.6v2.3'),
        ('grab', 'M6.5 13 4.7 6.8a1.55 1.55 0 0 1 3-1L9 10 8.5 4a1.6 1.6 0 0 1 3.2-.3l.6 6 .4-5.3a1.55 1.55 0 0 1 3.1.3l-.2 6 1.6-4a1.55 1.55 0 0 1 3 1l-1.1 6.8q0 3-2.5 6.5H9l-6-8q-1.1-3 1.4-2Z', ''),
        ('grabbing', 'M5.5 12V8a2 2 0 0 1 3.8-.8 2 2 0 0 1 3.9-.5 2 2 0 0 1 3.7 1.1 1.8 1.8 0 0 1 3.3 1.3l-.6 5q0 2-3 6H9l-5.3-6q-1-2.4 1.8-2Z', 'M9.3 7v3m3.9-3.3V10m3.7-2.2V11M5.5 12h5q1 0 1 1.5'),
    ]:
        hand = shape(path, 'white', INK, 1.45) + (line(finger, 1.15) if finger else '')
        yield name, (9, 3) if name == 'pointer' else (12, 12), [hand]

    for name, path in {
        'text': 'M8 3Q12 3 12 5Q12 3 16 3M12 5V19M8 21Q12 21 12 19Q12 21 16 21',
        'crosshair': 'M12 2V9M12 15V22M2 12H9M15 12H22M12 12h.01',
        'cell': 'M12 5V19M5 12H19',
        'X_cursor': 'M5 5 19 19M5 19 19 5',
    }.items():
        width = 3 if name == 'X_cursor' else 1.65
        glyph = line(path, width+2, 'white') + line(path, width)
        yield name, (12, 12), [glyph]
        if name == 'text':
            yield 'vertical-text', (12, 12), [rotate(glyph, 90)]
    for name, mark in [('zoom-in', 'M10 6.8V13.2'), ('zoom-out', '')]:
        lens = '<circle cx="10" cy="10" r="7" stroke="white" stroke-width="1.4" fill="#14151b"/>'
        yield name, (10, 10), [shape('M13 16 16 13 22 19 19 22Z') + lens + line('M7 10H13'+mark, 1.5, 'white')]
    stop = '<circle cx="12" cy="12" r="9" fill="#c13444" stroke="white" stroke-width="1.4"/>'
    yield 'not-allowed', (12, 12), [stop + line('M7.5 7.5l9 9', 2.8, 'white')]

    double = shape('M2 12 8 6.5V10.5H16V6.5L22 12 16 17.5V13.5H8V17.5Z')
    for i, axis in enumerate(('ew', 'nwse', 'ns', 'nesw')):
        yield axis+'-resize', (12, 12), [rotate(double, i*45)]
    for i, axis in enumerate(('e', 'se', 's', 'sw', 'w', 'nw', 'n', 'ne')):
        single = shape('M5 10H14V5L21 12 14 19V14H5Z')
        yield axis+'-resize', (12, 12), [rotate(single, i*45)]
    split = shape('M1.5 12 8 6.5V17.5ZM22.5 12 16 6.5V17.5ZM10.5 3H13.5V21H10.5Z')
    yield 'col-resize', (12, 12), [split]
    yield 'row-resize', (12, 12), [rotate(split, 90)]
    yield 'all-resize', (12, 12), [shape(
        'M12 1 16.5 6H13.5V10.5H18V7.5L23 12 18 16.5V13.5H13.5V18H16.5L12 23 '
        '7.5 18H10.5V13.5H6V16.5L1 12 6 7.5V10.5H10.5V6H7.5Z')]


ALIASES = {
    'default': 'left_ptr arrow top_left_arrow right_ptr',
    'pointer': 'hand2 hand pointing_hand 9d800788f1b08800ae810202380a0822',
    'grab': 'hand1 openhand', 'grabbing': 'closedhand',
    'all-resize': 'move all-scroll fleur dnd-move size_all',
    'copy': 'dnd-copy', 'alias': 'dnd-link link', 'context-menu': 'dnd-ask',
    'wait': 'watch', 'progress': 'left_ptr_watch half-busy',
    'help': 'question_arrow whats_this', 'not-allowed': 'no-drop forbidden dnd-none crossed_circle',
    'text': 'xterm ibeam', 'crosshair': 'cross cross_reverse diamond_cross tcross',
    'ew-resize': 'sb_h_double_arrow size_hor h_double_arrow',
    'ns-resize': 'sb_v_double_arrow size_ver v_double_arrow',
    'nwse-resize': 'bd_double_arrow size_fdiag', 'nesw-resize': 'fd_double_arrow size_bdiag',
    'n-resize': 'top_side', 's-resize': 'bottom_side', 'e-resize': 'right_side', 'w-resize': 'left_side',
    'ne-resize': 'top_right_corner', 'nw-resize': 'top_left_corner',
    'sw-resize': 'bottom_left_corner', 'se-resize': 'bottom_right_corner',
    'col-resize': 'split_h', 'row-resize': 'split_v',
}


def pixels(body, size):
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="{size}" height="{size}"
        viewBox="0 0 24 24" stroke-linejoin="round" stroke-linecap="round">
        {body}
        </svg>'''
    loader = GdkPixbuf.PixbufLoader.new_with_type('svg')
    loader.write(svg.encode())
    loader.close()
    pix = loader.get_pixbuf()
    # The arrow already has a scale-independent SVG shadow. Keep the existing
    # pixel shadow for the other shapes when premultiplying for Xcursor.
    pixel_shadow = not body.startswith(ARROW_SHADOW)
    data = pix.get_pixels()
    out = bytearray(len(data))
    offset = max(1, round(size / 24)) * 4
    for i in range(0, len(data), 4):
        r, g, b, a = data[i:i+4]
        shadow = 0
        if pixel_shadow and i >= offset*size + offset and offset <= i % (size*4) < size*4-offset:
            above = i-offset*size+3
            shadow = (data[above-offset]+2*data[above]+data[above+offset]) // 15
        out[i:i+4] = bytes(((b*a+127)//255, (g*a+127)//255, (r*a+127)//255,
                            a + shadow*(255-a)//255))
    return out


def build(root):
    root.mkdir(exist_ok=True, parents=True)
    for name, (x, y), frames in pointers():
        count = len(frames)*len(SIZES)
        with (root/name).open('wb') as file:
            file.write(struct.pack('<4sIII', b'Xcur', 16, 0x10000, count))
            start = 16 + 12*count
            for size in SIZES:
                for _ in frames:
                    file.write(struct.pack('<III', IMAGE, size, start))
                    start += 36 + size*size*4
            for size in SIZES:
                for frame in frames:
                    file.write(struct.pack('<9I', 36, IMAGE, size, 1, size, size,
                                           round(x*size/24), round(y*size/24),
                                           70 if len(frames) > 1 else 0))
                    file.write(pixels(frame, size))
        for alias in ALIASES.get(name, '').split():
            link = root/alias
            if not link.is_symlink() or link.readlink() != Path(name):
                link.symlink_to(name)


if __name__ == '__main__':
    build(Path(sys.argv[1]))
