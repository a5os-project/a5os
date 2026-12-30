"""Generate smaller Horizon textures in the package staging tree only."""
from pathlib import Path
import sys

import gi

gi.require_version("GdkPixbuf", "2.0")
from gi.repository import GdkPixbuf

art = Path(sys.argv[1])
# Rocks and trees need more detail than the flat letter designs.
landscapes = {f"horizon-{scene}{style}.jpg" for scene in ("", "ascent-", "beacon-") for style in ("day", "dusk")}
for source in sorted(art.glob("horizon-*.jpg")):
    # The ultrawide artwork extends the scene beyond the 4K frame.
    wide = art / "3440x1440" / source.name
    info, width, height = GdkPixbuf.Pixbuf.get_file_info(str(wide))
    if not info or (width, height) != (3440, 1440):
        raise SystemExit(f"Missing or invalid ultrawide wallpaper: {wide}")
    image = GdkPixbuf.Pixbuf.new_from_file(str(source))
    if (image.get_width(), image.get_height()) != (3840, 2160):
        raise SystemExit(f"Unexpected wallpaper size for {source}")
    for height in (720, 1080, 1440):
        dest = art / str(height) / source.name
        dest.parent.mkdir(exist_ok=True)
        scaled = image.scale_simple(height * 16 // 9, height, GdkPixbuf.InterpType.BILINEAR)
        scaled.savev(str(dest), "jpeg", ["quality"], ["96" if source.name in landscapes else "90"])
