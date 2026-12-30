"""The A5 mark as exact geometry, plus the light used by the logo scenes.

The outline comes from wordmark.svg, so the wallpapers follow the brand mark.
Distances are fractions of the image height, negative inside a letter.
"""
from pathlib import Path
import re
import xml.etree.ElementTree as ET

import numpy as np
from PIL import Image

from .toolkit import banded, step

SOURCE = Path(__file__).resolve().parents[2] / 'packages/a5os-desktop/usr/share/backgrounds/a5os/wordmark.svg'
CENTRE, TALL = (12, 12), 14     # the mark spans 24 x 14 units
_placed = {}


def outline(name):
    """Read one letter as straight edges and circular arcs."""
    path = ET.parse(SOURCE).find(f".//*[@id='{name}']").get('d')
    lines, arcs, start, at = [], [], None, None
    for command, body in re.findall(r'([MLHVAZ])([^MLHVAZ]*)', path):
        v = [float(n) for n in re.findall(r'-?\d*\.?\d+', body)]
        if command == 'A':
            r, sweep, end = v[0], v[4], (v[5], v[6])
            # Both bowls are half circles, which leaves only one centre.
            if v[0] != v[1] or not np.isclose(np.hypot(end[0]-at[0], end[1]-at[1]), 2*r):
                raise SystemExit(f'{SOURCE.name}: only half circles are supported')
            arcs.append((at, end, ((at[0]+end[0])/2, (at[1]+end[1])/2), r, bool(sweep)))
            at = end
            continue
        if command == 'H':
            points = [(x, at[1]) for x in v]
        elif command == 'V':
            points = [(at[0], y) for y in v]
        elif command == 'Z':
            points = [start]
        else:
            points = list(zip(v[::2], v[1::2]))
            if command == 'M':
                start = at = points.pop(0)
        for point in points:
            if point != at:
                lines.append((at, point))
            at = point
    return lines, arcs


def field(name, x, y):
    """Signed distance to a letter, everything in units of the mark."""
    lines, arcs = outline(name)
    # Chords close the polygon. Each half disc then adds or removes its area.
    edges = lines + [(a, b) for a, b, *_ in arcs]

    def work(x, y):
        near, inside = np.full(x.shape, 1e9, 'f'), np.zeros(x.shape, bool)
        for (ax, ay), (bx, by) in lines:
            dx, dy = bx-ax, by-ay
            t = np.clip(((x-ax)*dx + (y-ay)*dy)/(dx*dx+dy*dy), 0, 1)
            near = np.minimum(near, (x-ax-t*dx)**2 + (y-ay-t*dy)**2)
        near = np.sqrt(near)
        for a, b, c, r, sweep in arcs:
            # The open side of the half circle is closer to its end points.
            nx, ny = (b[1]-a[1])/(2*r), -(b[0]-a[0])/(2*r)
            facing = ((x-c[0])*nx + (y-c[1])*ny)*(1 if sweep else -1) >= 0
            reach = np.hypot(x-c[0], y-c[1])
            near = np.where(facing, np.minimum(near, np.abs(reach-r)), near)
            inside ^= facing & (reach < r)
        for (ax, ay), (bx, by) in edges:
            if ay != by:
                inside ^= ((ay > y) != (by > y)) & (x < (bx-ax)*(y-ay)/(by-ay) + ax)
        return np.where(inside, -near, near)
    return banded(work, *np.broadcast_arrays(x, y))


def units(frame, centre, height):
    """Stage positions in units of a mark with this centre and height."""
    unit = height/TALL
    return (frame.x-centre[0])/unit + CENTRE[0], (frame.y-centre[1])/unit + CENTRE[1]


def distance(frame, name, centre, height):
    """Signed distance to a letter of a mark placed on the stage."""
    # Overlapping sheets reuse the same letters, so keep the latest.
    key = frame.w, frame.h, name, centre, height
    if key not in _placed:
        while len(_placed) > 3:
            _placed.pop(next(iter(_placed)))
        _placed[key] = field(name, *units(frame, centre, height)) * (height/TALL)
        _placed[key].flags.writeable = False
    return _placed[key]


def cover(frame, d):
    """Antialiased coverage of the area inside a distance field."""
    return np.clip(.5 - d*frame.h, 0, 1)


def shift(field, dx, dy):
    """Move a field by whole pixels and repeat its border."""
    h, w = field.shape
    return field[np.clip(np.arange(h)-dy, 0, h-1)[:, None], np.clip(np.arange(w)-dx, 0, w-1)[None]]


def sweep(solid, dx, dy):
    """Union of a shape moved along a straight path, by repeated doubling."""
    levels = max(1, int(np.ceil(np.log2(max(abs(dx), abs(dy), 2)))))
    for level in range(levels):
        part = 2**level/2**levels
        solid = np.maximum(solid, shift(solid, round(dx*part), round(dy*part)))
    return solid


def cast(frame, solid, angle, length, spread=.22, soft=.35, rays=20):
    """Shadow of an extruded shape under a wide lamp.

    angle points from the lamp into the shadow. The average over all rays opens
    a penumbra away from the edge."""
    total = np.zeros_like(solid)
    for i in range(rays):
        u, v = (i+.5)/rays*2-1, (i*.618034) % 1*2-1
        a, reach = angle + spread*u, length*(1+soft*v)*frame.h
        total += sweep(solid, np.cos(a)*reach, np.sin(a)*reach)
    return total/rays


def bevel(d, width):
    """Slope of a rounded edge, as the outward normal (right, down) and its size."""
    gy, gx = np.gradient(d)
    size = np.maximum(np.hypot(gx, gy), 1e-9)
    amount = np.where(d < 0, 1-step(0, width, -d), 0)
    return gx/size, gy/size, amount


def blur(field, sigma):
    """Gaussian-like blur from three box passes, with repeated borders."""
    r = max(1, round(sigma))
    for axis in (0, 1):
        for _ in range(3):
            pad = [(0, 0), (0, 0)]
            pad[axis] = (r+1, r)
            total = np.cumsum(np.pad(field, pad, 'edge'), axis, dtype='d')
            n = field.shape[axis]
            field = ((total.take(range(2*r+1, 2*r+1+n), axis) - total.take(range(n), axis))/(2*r+1)).astype('f')
    return field


def soft_cast(frame, solid, angle, length, spread=.5, soft=.6, rays=32, rows=360):
    """A broad shadow, cast on a small copy because its edges are soft anyway."""
    size = max(1, round(rows*frame.w/frame.h)), rows
    small = np.asarray(Image.fromarray(solid.astype('f')).resize(size, Image.Resampling.BOX))
    shade = blur(cast(type(frame)(*size), small, angle, length, spread, soft, rays), 1)
    return np.asarray(Image.fromarray(shade).resize((frame.w, frame.h), Image.Resampling.BICUBIC)).clip(0, 1)
