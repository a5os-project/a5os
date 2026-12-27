"""Generate Plymouth's bitmap wordmark from source."""
from pathlib import Path

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
from PIL import Image

share = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share'
theme = share / 'plymouth/themes/a5os'
svg = share / 'backgrounds/a5os/wordmark.svg'
logo = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(svg), 688, 224, True)
image = Image.frombytes('RGBA', (logo.get_width(), logo.get_height()), logo.get_pixels())
image.resize((215, 70), Image.Resampling.LANCZOS).save(theme / 'watermark.png')
