"""Build the optional native Spotify bar against the public CEF 146 C API."""
import hashlib
from io import BytesIO
from pathlib import Path
import subprocess
import sys
import tempfile

import gi
gi.require_version('GdkPixbuf', '2.0')
from gi.repository import GdkPixbuf
from PIL import Image, ImageDraw


def symbols(directory):
    # Match the GTK 4 control glyphs, hover radius and pressed state at both scales.
    for name in ('minimize', 'maximize', 'restore', 'close'):
        path = directory / f'window-{name}-symbolic.svg'
        pixbuf = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(path), 96, 96, True)
        mask = Image.frombytes('RGBA', (96, 96), pixbuf.get_pixels()).getchannel('A')
        for state in range(3):
            image = Image.new('RGBA', (192, 192))
            if state:
                fill = ('#cf4841', '#b63832') if name == 'close' else ('#3d3d45', '#505058')
                ImageDraw.Draw(image).rounded_rectangle((8, 8, 183, 183), 48, fill[state - 1])
            color = '#fff' if state else '#d3d3da'
            image.paste(color, (48, 48, 144, 144), mask)
            for scale in (1, 2):
                out = BytesIO()
                image.resize((24 * scale,) * 2, Image.Resampling.LANCZOS).save(out, 'PNG')
                yield out.getvalue()


def build(sdk, icons, output):
    digest = hashlib.sha256()
    for path in sorted((sdk / 'include').rglob('*')):
        if path.is_file():
            digest.update(str(path.relative_to(sdk)).encode() + b'\0' + hashlib.sha256(path.read_bytes()).digest())
    if digest.hexdigest() != '852569bb92d3134d7fe4503d14fa5ead77aa125b23fc04c2c2288f815bac3db7':
        sys.exit('Expected the original Linux x64 CEF 146.0.10+g8219561 SDK headers.')
    with tempfile.TemporaryDirectory() as tmp:
        with (Path(tmp) / 'symbols.h').open('w') as stream:
            for i, data in enumerate(symbols(icons)):
                print(f'static const unsigned char png{i}[] = {{' + ','.join(map(str, data)) + '};', file=stream)
            print('static const struct { const unsigned char *data; size_t length; } symbols[] = {', file=stream)
            for i in range(24):
                print(f'    {{png{i}, sizeof(png{i})}},', file=stream)
            print('};', file=stream)
        subprocess.run(['cc', '-std=gnu11', '-O2', '-Wall', '-Werror', '-fPIC', '-shared',
                        '-I', sdk, '-I', tmp, Path(__file__).with_name('bar.c'),
                        '-Wl,-z,relro', '-ldl', '-o', output], check=True)


if __name__ == '__main__':
    if len(sys.argv) != 4:
        sys.exit('Usage: build.py SDK_ROOT A5OS_SYMBOLIC_ACTIONS OUTPUT')
    build(*map(Path, sys.argv[1:]))
