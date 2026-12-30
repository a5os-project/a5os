"""Render every A5OS wallpaper for standard and ultrawide displays.

The default run updates the packaged JPEGs. Use --output DIR for a separate
copy, with lossless masters in a lossless subdirectory of each size.
"""
import argparse
from contextlib import nullcontext
from pathlib import Path
from shutil import copyfile
from tempfile import TemporaryDirectory

import numpy as np
from PIL import Image, ImageFilter

from wallpapers import ascent, beacon, dissolve, horizon, slope
from wallpapers.toolkit import Frame, variants

OUTPUT = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share/backgrounds/a5os'
LANDSCAPES = {'horizon': horizon, 'ascent': ascent, 'beacon': beacon}
LETTERS = {**slope.SCENES, **dissolve.SCENES}      # drawn from the A5 mark
SCENES = [*LANDSCAPES, *LETTERS]
SIZES = ((3840, 2160), (3440, 1440))


def greeter(directory):
    # Keep the ridges and reflection legible around the central login prompt.
    with Image.open(directory / 'horizon-dusk.jpg') as image:
        scene = image.resize((2560, 1440), Image.Resampling.LANCZOS)
    scene = np.asarray(scene.filter(ImageFilter.GaussianBlur(2.5)), dtype='f')
    y, x = np.ogrid[-1:1:1440j, -1:1:2560j]
    shade = .86 - .52 * np.exp(-5*x*x - 1.7*y*y) - .18 * y*y
    scene *= shade[..., None] * [1.12, .87, .64]
    Image.fromarray(scene.clip(0, 255).astype('uint8')).save(directory / 'greeter.jpg', quality=94)


def render(name, frame, folder):
    if name in LANDSCAPES:
        return LANDSCAPES[name].run(frame, folder)
    # Flat colour needs neither film grain nor darker corners, and compresses
    # to half the size before any difference shows.
    return variants(frame, folder, f'horizon-{name}', lambda theme: LETTERS[name](frame, theme['name'] == 'dusk'),
                    {'day': {}, 'dusk': {}}, grain=0, vignette=0, quality=90)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('scenes', nargs='*', default=SCENES, help=', '.join(SCENES))
    parser.add_argument('--output', type=Path, help='export both sizes and PNG masters outside the package')
    args = parser.parse_args()
    for name in args.scenes:
        if name not in SCENES:
            parser.error(f'unknown scene {name}')

    # Keep the lossless masters outside the Debian payload. A failed render
    # should never leave a partial image in the package source tree.
    with nullcontext(args.output) if args.output else TemporaryDirectory() as root:
        for name in args.scenes:
            for width, height in SIZES:
                size = f'{width}x{height}'
                folder = Path(root) / size
                folder.mkdir(parents=True, exist_ok=True)
                images = render(name, Frame(width, height), folder)
                if name == 'horizon' and height == 2160:
                    greeter(folder)
                    images.append(folder / 'greeter.jpg')
                for image in images:
                    if not args.output:
                        destination = OUTPUT if height == 2160 else OUTPUT / size
                        destination.mkdir(parents=True, exist_ok=True)
                        image = copyfile(image, destination / image.name)
                    print(image, flush=True)


if __name__ == '__main__':
    main()
