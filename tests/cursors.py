"""Load staged pointers through the same Xcursor API used by desktop clients."""
import ctypes as c
import os
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory


class Image(c.Structure):
    _fields_ = [(key, c.c_uint32) for key in ('version', 'size', 'width', 'height', 'xhot', 'yhot', 'delay')]
    _fields_ += [('pixels', c.POINTER(c.c_uint32))]


class Images(c.Structure):
    _fields_ = [('count', c.c_int), ('frames', c.POINTER(c.POINTER(Image)))]


with TemporaryDirectory() as tmp:
    root = Path(tmp) / 'A5OS/cursors'
    subprocess.run(['/usr/bin/python3', '-I', 'packages/a5os-desktop/icons/cursors.py', root], check=True)
    os.environ['XCURSOR_PATH'] = tmp
    lib = c.CDLL('libXcursor.so.1')
    lib.XcursorLibraryLoadImages.restype = c.POINTER(Images)
    lib.XcursorLibraryLoadImages.argtypes = [c.c_char_p, c.c_char_p, c.c_int]
    lib.XcursorImagesDestroy.argtypes = [c.POINTER(Images)]
    lib.XcursorImagesDestroy.restype = None
    required = set('''default left_ptr arrow pointer hand2 grab grabbing text xterm vertical-text
        wait watch progress left_ptr_watch help context-menu zoom-in zoom-out no-drop not-allowed
        alias copy dnd-copy dnd-link dnd-move crosshair cell all-scroll move all-resize
        e-resize w-resize n-resize s-resize se-resize nw-resize sw-resize ne-resize
        ns-resize ew-resize nwse-resize nesw-resize col-resize row-resize'''.split())
    assert required <= {p.name for p in root.iterdir()}
    for path in root.iterdir():
        name = path.resolve(strict=True).name
        assert path.resolve().parent == root, path
        for size in (16, 24, 32, 48, 64, 96, 128):
            images = lib.XcursorLibraryLoadImages(path.name.encode(), b'A5OS', size)
            assert images, path
            try:
                animated = name in ('wait', 'progress')
                count = images.contents.count
                assert count == (12 if animated else 1), (name, count)
                pixels = set()
                for frame in images.contents.frames[:count]:
                    image = frame.contents
                    assert image.width == image.height == image.size == size
                    assert image.delay == (70 if animated else 0)
                    assert image.xhot < size and image.yhot < size
                    if name in ('default', 'progress', 'copy', 'alias', 'context-menu', 'help'):
                        assert (image.xhot, image.yhot) == (round(size/8), round(size/12))
                    buf = c.string_at(image.pixels, size*size*4)
                    assert max(buf[3::4]) == 255 and min(buf[3::4]) == 0
                    if name == 'default' and size in (24, 48):
                        # Measure the silhouette above half opacity, excluding the shadow.
                        rows, cols = zip(*(divmod(i, size) for i, a in enumerate(buf[3::4]) if a >= 128))
                        assert (min(cols), min(rows)) == (image.xhot, image.yhot)
                        assert max(cols) - min(cols) + 1 == 13 * size // 24
                        assert max(rows) - min(rows) + 1 == {24: 21, 48: 41}[size]
                    pixels.add(buf)
                assert len(pixels) == count, (name, size)
            finally:
                lib.XcursorImagesDestroy(images)
    print(f'Loaded {len(list(root.iterdir()))} cursor names, including both animations.')
