"""Generate Plymouth's bitmap wordmark and progress frames from source."""
import math
from pathlib import Path

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
from PIL import Image, ImageDraw

share = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share'
theme = share / 'plymouth/themes/a5os'
svg = share / 'backgrounds/a5os/wordmark.svg'
logo = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(svg), 688, 224, True)
image = Image.frombytes('RGBA', (logo.get_width(), logo.get_height()), logo.get_pixels())
image.resize((215, 70), Image.Resampling.LANCZOS).save(theme / 'watermark.png')
for frame in range(48):
    strip = Image.new('RGBA', (384, 64))
    draw = ImageDraw.Draw(strip)
    for dot in range(5):
        phase = frame / 48 - dot / 9
        intensity = ((1 + math.cos(2 * math.pi * phase)) / 2) ** 3
        x = 48 + dot * 72
        draw.ellipse((x-12, 20, x+12, 44), fill=(255, 135, 88, int(60+195*intensity)))
    strip.resize((96, 16), Image.Resampling.LANCZOS).save(theme / f'throbber-{frame+1:04}.png')
