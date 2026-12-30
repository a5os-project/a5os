"""Render the Start icon, account wordmarks and Plymouth bitmap from one SVG."""
import json
from pathlib import Path
import re
import xml.etree.ElementTree as ET

import gi
gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf
from PIL import Image

root = Path(__file__).resolve().parents[1]
share = root / 'packages/a5os-desktop/usr/share'
theme = share / 'plymouth/themes/a5os'
svg = share / 'backgrounds/a5os/wordmark.svg'
source = svg.read_text()
mark = ET.fromstring(source)
a = mark.find(".//*[@id='a']")
five = mark.find(".//*[@id='five']")
panel = share / 'gnome-shell/extensions/panel@a5os'
(panel / 'start-symbolic.svg').write_text(f'''<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24">
  <path d="{a.get('d')}"/>
  <path d="{five.get('d')}"/>
</svg>
''')

# Shell loads the files asynchronously. No SVG parsing on the compositor thread.
palette = (root / 'a5os-ui/accent/src/palette.rs').read_text()
colors = re.findall(r'\("(\w+)", "(#[0-9a-f]{6})", "(#[0-9a-f]{6})"\)', palette)
# Standalone GTK clients and the icon builder use the same pairs as Settings.
pairs = {name: [day, dusk] for name, day, dusk in colors}
assert pairs['orange'][1] == five.get('fill')
(share / 'a5os/accents.json').write_text(json.dumps(pairs, indent=2) + '\n')
variants = svg.parent / 'wordmarks'
variants.mkdir(exist_ok=True)
for name, _, color in colors:
    (variants / f'{name}.svg').write_text(source.replace(five.get('fill'), color))

logo = GdkPixbuf.Pixbuf.new_from_file_at_scale(str(svg), 416, 288, True)
image = Image.frombytes('RGBA', (logo.get_width(), logo.get_height()), logo.get_pixels())
image.resize((104, 72), Image.Resampling.LANCZOS).save(theme / 'watermark.png')
