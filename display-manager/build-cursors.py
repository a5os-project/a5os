"""Embed just the two greeter pointers from the desktop Xcursor renderer."""
import os
from pathlib import Path
import runpy
import sys

art = runpy.run_path(sys.argv[1])
out = Path(os.environ["OUT_DIR"])
# Cargo reuses OUT_DIR. Fail on missing artwork instead of embedding old files.
pointers = {name: (hotspot, frames[0]) for name, hotspot, frames in art["pointers"]()
            if name in ("default", "text")}
for name in ("default", "text"):
    hotspot, frame = pointers[name]
    if not all(0 <= coord < 24 for coord in hotspot):
        raise ValueError(f"Invalid {name} cursor hotspot")
    for size in (24, 48):
        pixels = art["pixels"](frame, size)
        if len(pixels) != size * size * 4:
            raise ValueError(f"Invalid {size}px {name} cursor")
        (out / f"{name}-{size}.bgra").write_bytes(pixels)
    (out / f"{name}.rs").write_text(str(hotspot))
