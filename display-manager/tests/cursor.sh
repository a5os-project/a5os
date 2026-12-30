#!/usr/bin/env bash
# Exercise the release greeter on a private nested Wayland display.
set -euo pipefail
cd "$(dirname "$(realpath "$0")")"/..
binary=$(realpath "${GREETER_BIN:-${CARGO_TARGET_DIR:-target}/release/a5os-greeter}")
art=$(realpath ../packages/a5os-desktop/icons/cursors.py)
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
cd "$tmp"
env -i PATH=/usr/bin:/bin LANG=C.UTF-8 HOME="$tmp" XDG_RUNTIME_DIR="$tmp" \
    XDG_CONFIG_HOME="$tmp/config" XDG_CACHE_HOME="$tmp/cache" XDG_DATA_HOME="$tmp/data" \
    XDG_STATE_HOME="$tmp/state" GSETTINGS_BACKEND=memory GIO_USE_VFS=local GTK_A11Y=none \
    GDK_BACKEND=wayland GTK_THEME=Empty GDK_DEBUG=no-portals GSK_RENDERER=cairo \
    WLR_BACKENDS=x11 WLR_RENDERER=pixman \
    timeout 25 xvfb-run -a -s '-screen 0 1280x800x24 -nolisten tcp' \
    dbus-run-session -- python3 -I - "$binary" "$art" <<'PY'
import ctypes as c
import os
import runpy
import struct
import subprocess as sp
import sys
import time

# Read the cursor composited by Cage on the private X server. Screenshots omit it.
x = c.CDLL("libX11.so.6")
x.XOpenDisplay.restype = c.c_void_p
display = c.c_void_p(x.XOpenDisplay(None))
if not display:
    sys.exit("Cannot connect to Xvfb")
fixes = c.CDLL("libXfixes.so.3")


class CursorImage(c.Structure):
    _fields_ = [(name, c.c_ushort) for name in ("x", "y", "w", "h", "hx", "hy")]
    _fields_ += [("serial", c.c_ulong), ("pixels", c.POINTER(c.c_ulong))]


fixes.XFixesGetCursorImage.restype = c.POINTER(CursorImage)
# Render fresh references independently of Cargo's cached build outputs.
art = runpy.run_path(sys.argv[2])
reference = {
    (name, size): struct.unpack(f"<{size*size}I", art["pixels"](frames[0], size))
    for name, _, frames in art["pointers"]() if name in ("default", "text")
    for size in (24, 48)
}


def check(scale, text, target=None):
    # Default targets are inside Cage's default 1024x768 output at either scale.
    target = target or ((500, 450) if text else (250, 250))
    name = "text" if text else "default"
    size = scale * 24
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        sp.run(["xdotool", "mousemove", *map(str, target)], check=True)
        time.sleep(0.03)
        image = fixes.XFixesGetCursorImage(display)
        if not image:
            sys.exit("XFixes returned no cursor")
        cur = image.contents
        w, h, hx, hy = cur.w, cur.h, cur.hx, cur.hy
        pixels = tuple(pixel & 0xffffffff for pixel in cur.pixels[:w*h])
        x.XFree(image)
        expected = (12 * scale, 12 * scale) if text else (3 * scale, 2 * scale)
        if w == h == size and (hx, hy) == expected:
            # On scale changes Cage can resize the previous texture for a
            # frame before GTK supplies the native-resolution replacement.
            if pixels != reference[name, size]:
                continue
            print(f"{scale}x {'text' if text else 'arrow'}: {w}x{h}, hotspot {hx},{hy}")
            return
    if w == h == size and (hx, hy) == expected:
        sys.exit(f"{name} artwork differs from the {size}px desktop cursor at {target}")
    sys.exit(f"At {target} expected {size}px {'text' if text else 'arrow'}, got {w}x{h}, hotspot {hx},{hy}")


def key(*keys):
    sp.run(["xdotool", "key", *keys], check=True)


def emoji_search():
    key("ctrl+period")
    check(1, True, (545, 510))
    sp.run(["xdotool", "type", "face"], check=True)
    check(1, True, (550, 510))
    key("Escape")
    check(1, False, (545, 510))


with sp.Popen(["cage", "-m", "extend", "--", sys.argv[1], "--preview"]) as cage:
    try:
        check(1, True)
        sp.run(["xdotool", "type", "sample"], check=True)
        check(1, False)
        check(1, True)
        emoji_search()
        # The submit button moves from left to right on the username page.
        check(1, False, (380, 450))
        key("68")  # F2
        check(1, True, (380, 450))
        check(1, False, (645, 450))
        check(1, True)
        emoji_search()
        key("Escape")
        check(1, True, (645, 450))
        # Sample over the underlying password field so a missing popup fails.
        check(1, True, (455, 420))
        sp.run(["xdotool", "click", "3"], check=True)
        check(1, False, (530, 450))
        key("Escape")
        check(1, True, (530, 450))
        key("67", "space")  # F1, open layout choices
        check(1, False, (510, 450))
        key("Escape")
        check(1, False, (510, 450))  # Options still open
        key("Escape")
        check(1, True)
        os.environ["WAYLAND_DISPLAY"] = "wayland-0"
        for scale in (2, 1):
            sp.run(["wlr-randr", "--output", "X11-1", "--scale", str(scale)], check=True)
            check(scale, True)
            check(scale, False)
        key("Escape")
        if cage.wait(timeout=3):
            sys.exit("Cage exited unsuccessfully")
    finally:
        if cage.poll() is None:
            cage.terminate()
PY
