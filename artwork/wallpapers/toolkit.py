"""Shared relief, sky, water and foliage tools for the Horizon scenes.

Needs NumPy and Pillow only. Every length is a fraction of the image height, so
all sizes share one geometry. Scenes are composed on a 16:9 stage. Wider frames
keep that stage centred at full height and continue the landscape on both sides. Colours are display-referred
floats between 0 and 1. A scene computes its geometry once and grades it twice.
"""
from concurrent.futures import ThreadPoolExecutor
from multiprocessing import get_context
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

ASPECT = 16 / 9         # the composed stage, x from 0 to ASPECT
TAU = 2 * np.pi
THREADS = 3


def margin(width, height):
    """Landscape added on each side of the stage."""
    return (width/height - ASPECT) / 2


class Frame:
    """Output dimensions and pixel coordinates on the stage."""

    def __init__(self, width, height):
        self.w, self.h = width, height
        self.margin = margin(width, height)
        self.x = ((np.arange(width) + .5) / height - self.margin).astype('f')[None, :]
        self.y = ((np.arange(height) + .5) / height).astype('f')[:, None]

    def column(self, x):
        """Fractional pixel column of a stage position."""
        return (x + self.margin) * self.h


# Colour ---------------------------------------------------------------------

def rgb(code):
    return np.array(tuple(bytes.fromhex(code)), dtype='f') / 255


def mix(a, b, t):
    return a + (b - a) * t


def step(low, high, value):
    t = np.clip((value - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


def paint(canvas, colour, alpha):
    canvas += (colour - canvas) * np.clip(alpha, 0, 1)[..., None]


def glow(canvas, colour, amount):
    """Screen light over the picture without clipping its hue."""
    light = 1 - np.clip(colour * np.maximum(amount, 0)[..., None], 0, 1)
    canvas[:] = 1 - (1 - np.minimum(canvas, 1)) * light


def ramp(value, stops):
    """Smooth monotone gradient through {position: hex}."""
    at = np.array(list(stops), dtype='f')
    colours = np.stack([rgb(c) for c in stops.values()])
    fine = np.linspace(at[0], at[-1], 1024)
    table = np.stack([np.interp(fine, at, c) for c in colours.T], -1)
    # Rounding the corners of the gradient prevents visible Mach bands.
    pad = np.pad(table, ((60, 60), (0, 0)), 'edge')
    kernel = np.hanning(121)
    kernel /= kernel.sum()
    table = np.stack([np.convolve(c, kernel, 'valid') for c in pad.T], -1)
    flat = np.clip((value - at[0]) / (at[-1] - at[0]) * 1023, 0, 1023)
    low = np.floor(flat).astype(int).clip(0, 1022)
    return mix(table[low], table[low + 1], (flat - low)[..., None]).astype('f')


# Noise ----------------------------------------------------------------------

def banded(work, *fields):
    """Evaluate a pointwise function in cache-sized bands on a few threads."""
    shape = np.broadcast_shapes(*(np.shape(f) for f in fields))
    if len(shape) != 2 or shape[0]*shape[1] < 400_000:
        return work(*fields)
    fields = [np.broadcast_to(f, shape) for f in fields]
    out = np.empty(shape, dtype='f')
    rows = max(1, 60_000//shape[1])

    def fill(top):
        band = np.s_[top:top+rows]
        out[band] = work(*(f[band] for f in fields))
    with ThreadPoolExecutor(THREADS) as pool:
        list(pool.map(fill, range(0, shape[0], rows)))
    return out


def perlin(x, y, seed):
    angle = np.random.default_rng(seed).uniform(0, TAU, (256, 256)).astype('f')
    gx, gy = np.cos(angle), np.sin(angle)

    def work(x, y):
        ix, iy = np.floor(x), np.floor(y)
        fx, fy = (x - ix).astype('f'), (y - iy).astype('f')
        ix, iy = ix.astype(np.int32) & 255, iy.astype(np.int32) & 255
        jx, jy = (ix + 1) & 255, (iy + 1) & 255
        u, v = fx*fx*fx * (fx * (fx*6 - 15) + 10), fy*fy*fy * (fy * (fy*6 - 15) + 10)
        top = mix(gx[iy, ix]*fx + gy[iy, ix]*fy, gx[iy, jx]*(fx-1) + gy[iy, jx]*fy, u)
        low = mix(gx[jy, ix]*fx + gy[jy, ix]*(fy-1), gx[jy, jx]*(fx-1) + gy[jy, jx]*(fy-1), u)
        return mix(top, low, v) * 1.5
    return banded(work, x, y)


def fbm(x, y, seed, octaves=5, gain=.5):
    total, amp = 0, 1
    for i in range(octaves):
        total = total + amp * perlin(x * 2**i + i*17.3, y * 2**i + i*9.1, seed + i)
        amp *= gain
    return total


def soften(field, cells):
    """Broad blur by box reduction and bicubic enlargement."""
    h, w = field.shape
    size = (max(4, w // cells), max(4, h // cells))
    small = Image.fromarray(field.astype('f')).resize(size, Image.Resampling.BOX)
    return np.asarray(small.resize((w, h), Image.Resampling.BICUBIC))


# Terrain --------------------------------------------------------------------

def gullies(x, z, dx, dz, seed):
    """Stripes flowing along (dx, dz), blended between jittered cells."""
    rng = np.random.default_rng(seed)
    jitter = rng.uniform(.22, .78, (2, 256, 256)).astype('f')

    def work(x, z, dx, dz):
        ix, iz = np.floor(x), np.floor(z)
        x, z = (x-ix).astype('f'), (z-iz).astype('f')
        ix, iz = ix.astype(np.int32), iz.astype(np.int32)
        dx, dz = (TAU*dx).astype('f'), (TAU*dz).astype('f')
        c = s = 0
        total = np.float32(1e-6)
        for a in (-1, 0, 1):
            for b in (-1, 0, 1):
                px = x - a - jitter[0, (iz+b) & 255, (ix+a) & 255]
                pz = z - b - jitter[1, (iz+b) & 255, (ix+a) & 255]
                w = np.maximum(0, 1 - (px*px + pz*pz) / 1.5)
                w = w*w*w
                phase = px*dx + pz*dz
                c, s, total = c + w*np.cos(phase), s + w*np.sin(phase), total + w
        c, s = c/total, s/total
        cosine = c / np.maximum(np.sqrt(c*c + s*s), .35)
        # Knife-edged spurs above rounded gullies.
        return 1 - 2*np.sqrt(np.clip((1-cosine)/2, 0, 1))
    return banded(work, x, z, dx, dz)


def contour(frame, points, blur=60):
    """Sample a screen polyline per column, rounding its handles."""
    px, py = np.array(points, dtype='f').T
    at = frame.x[0]/ASPECT
    line = np.interp(at, px, py)
    # Beyond the stage each slope carries on, easing toward level.
    for beyond, end, inner in ((np.maximum(-at, 0), 0, .08), (np.maximum(at-1, 0), 1, .92)):
        slope = (np.interp(end, px, py) - np.interp(inner, px, py)) / .08
        line = line + slope * .13 * (1-np.exp(-beyond/.13))
    width = max(3, round(frame.h*ASPECT) // blur) | 1
    kernel = np.hanning(width + 2)[1:-1]
    return np.convolve(np.pad(line, width//2, 'edge'), kernel/kernel.sum(), 'valid').astype('f')


def terrain(frame, seed, crest, base, depth=.6, tilt=.16, gamma=1.25, spur=.35,
            erosion=.13, scale=7., octaves=6, rough=.005, strata=0., meander=2.2,
            jag=.0, cliff=0., summit=.4, tight=60):
    """Rasterise an eroded range and return its geometry buffers.

    crest and base are screen polylines [(x fraction, y fraction)]. The range
    rises from its base contour toward the viewer to the crest behind it.
    """
    w, nz = frame.w, max(260, int(frame.h * .36))
    x = frame.x.astype('f')
    dx = x[0, 1]-x[0, 0]

    foot, sharp, broad = contour(frame, base)[None], contour(frame, crest, tight), contour(frame, crest, 11)
    if jag:
        sharp = sharp - jag * (1 - 2.6*np.abs(perlin(x*6.3, 0*x+.37, seed+70)))[0]
        sharp = sharp - jag * .5 * (1 - 2.6*np.abs(perlin(x*14.1, 0*x+.71, seed+71)))[0]
    z = np.linspace(0, 1.12, nz, dtype='f')[:, None]
    # Spurs wander sideways as they descend. Fine crest detail stays up high.
    drift = x + np.clip(1-z, 0, 1)*(.16*perlin(x*1.9, z*1.7, seed+3) + .06*perlin(x*5.1, z*3.1, seed+4))
    at = np.clip((drift-x[0, 0])/dx, 0, w-1.01)
    low = np.floor(at).astype(int)
    crisp, wide = (mix(c[low], c[low+1], (at-low).astype('f')) for c in (sharp, broad))
    top = mix(wide, crisp, step(.45, 1., z))
    # Headlands thin out to nothing where the crest meets the waterline.
    total = np.maximum(foot-top, 0) * (1-np.exp(-np.maximum(foot-sharp, 0)/.007))
    ground = np.minimum(tilt*depth, total*.4)
    rise = total-ground
    land = step(0, .0016, foot-contour(frame, crest, tight))
    # The watershed wanders toward and away from the viewer.
    shed = 1 + spur*(perlin(x*meander, z*1.3, seed+1) + .5*perlin(x*meander*2.3, z*2.4, seed+2))
    t = z * mix(1., shed, 4*z*np.clip(1-z, 0, 1))
    front = np.clip(t, 0, 1)**gamma
    if cliff:
        lip = step(.02, .36, t + .10*perlin(x*7, z*3, seed+5) + .05*perlin(x*19, z*5, seed+6))
        front = mix(front, .80*lip + .20*np.clip(t, 0, 1), cliff)
    profile = np.where(z < 1, front, 1 - (z-1)*2.4)
    h = rise * profile
    dz = (z[1, 0]-z[0, 0])*depth
    wz = z*depth
    amp, freq = erosion, scale
    bulk = np.clip(rise/.16, 0, 1)
    fade = bulk * np.clip(t*5, 0, 1) * mix(1., summit, step(.70, 1., z))
    for i in range(octaves):
        gz, gx = np.gradient(h, dz, dx)
        raw = soften(np.hypot(gx, gz), max(2, int(frame.h/freq/9)))
        gx, gz = (soften(v, max(2, int(frame.h/freq/9))) for v in (gx, gz))
        steep = np.hypot(gx, gz) + 1e-5
        wx = x + .035*perlin(x*freq*.45, wz*freq*.45, seed+30+i)
        h = h + (amp*rise*.55 + amp*.05) * fade * gullies(wx*freq, wz*freq, -gz/steep, gx/steep, seed+10+i) * step(.45, .95, steep/(raw+1e-5))
        amp, freq = amp*.47, freq*1.95
    h = h + rough * bulk * fbm(x*42, wz*42, seed+50, 5, .58)
    if strata:
        level = h*34 + 1.1*perlin(x*3, wz*4, seed+60)
        h = h + strata * bulk * (np.abs(level % 1 - .5) - .25) * step(0, .1, t)
    gz, gx = np.gradient(h, dz, dx)
    length = np.sqrt(gx*gx + gz*gz + 1)
    normal = [-gx/length, 1/length, gz/length]     # right, up, toward viewer
    cavity = np.clip((h - soften(h, max(4, frame.h//70))) * 26, -1, 1)
    # Sweep the relief from both sides to find cast shadow.
    shade = []
    for flip in (1, -1):
        lift = h[:, ::flip] - np.arange(w, dtype='f')*dx*.5
        peak = np.maximum.accumulate(lift[:, ::-1], 1)[:, ::-1]
        shade.append(np.clip(1 - (peak-lift)[:, ::flip]*40, 0, 1))
    from_right, from_left = shade
    screen = foot - np.minimum(z, 1)*ground - h
    fields = [*normal, np.broadcast_to(t.clip(0, 1), h.shape), cavity, from_left, from_right,
              h/np.maximum(rise.max(), 1e-3), np.broadcast_to(land, h.shape)]
    return raster(frame, screen, fields)


def raster(frame, screen, fields):
    """Hidden-surface pass, one exact sample per column and row of frame."""
    lo = max(0, int(np.floor(screen.min()*frame.h)) - 2) & ~1
    hi = min(frame.h, int(np.ceil(screen[0].max()*frame.h)) + 2 + 1 & ~1)
    rows = np.arange(hi-lo, dtype='f') + .5 + lo
    out = np.zeros((hi-lo, frame.w, len(fields)+1), dtype='f')
    ys = screen*frame.h
    low = np.minimum.accumulate(ys, 0)
    seen = np.ones_like(ys, bool)
    seen[1:] = ys[1:] < low[:-1] - 1e-4
    for c in range(frame.w):
        pick = np.flatnonzero(seen[:, c])[::-1]
        if len(pick) < 2:
            continue
        y = ys[pick, c]
        on = slice(max(0, int(y[0])-lo-1), min(len(rows), int(y[-1])-lo+3))
        q = rows[on]
        k = np.searchsorted(y, q).clip(1, len(y)-1)
        f = np.clip((q-y[k-1])/np.maximum(y[k]-y[k-1], 1e-6), 0, 1)
        for i, field in enumerate(fields):
            line = field[pick, c]
            out[on, c, i] = line[k-1]*(1-f) + line[k]*f
        out[on, c, -1] = np.clip(q - y[0] + .5, 0, 1) * np.clip(y[-1] - q + .5, 0, 1)
    out[..., -1] *= out[..., -2]
    names = ('nx', 'ny', 'nz', 't', 'cavity', 'left', 'right', 'height', 'land', 'alpha')
    return {'y': lo, **{n: out[..., i] for i, n in enumerate(names) if n != 'land'}}


def halve(field, weight=None):
    """Average 2 x 2 samples exactly, optionally weighted by coverage."""
    def mean(v):
        v = v[0::2] + v[1::2]
        return (v[:, 0::2] + v[:, 1::2]) / 4
    if weight is None:
        return mean(field)
    if field.ndim == 3:
        weight = weight[..., None]
    return mean(field*weight) / np.maximum(mean(weight), 1e-4)


def ridge(frame, *args, looks, sun, **options):
    """Build and shade one range at twice the output size, then reduce it."""
    fine = Frame(frame.w*2, frame.h*2)
    g = terrain(fine, *args, **options)
    n = len(g['alpha'])
    made = {'y': g['y']//2, 'layers': {}}
    for name in ('alpha', 't', 'ny'):
        made[name] = halve(g[name], None if name == 'alpha' else g['alpha'])
    for variant, look in looks.items():
        parts = []
        for top in range(0, n, 256):
            band = {k: v+top if k == 'y' else v[top:top+256] for k, v in g.items()}
            layer = shade(fine, band, look, sun)
            parts.append((halve(layer['colour'], layer['alpha']), halve(layer['haze'], layer['alpha'])))
        made['layers'][variant] = {'y': made['y'], 'alpha': made['alpha'],
                                   'colour': np.concatenate([p[0] for p in parts]),
                                   'haze': np.concatenate([p[1] for p in parts])}
    return made


def spec(*args, make=None, **options):
    """Describe one geometry call for landscape(). A range is the default."""
    return make or ridge, args, options


def _build(job):
    frame, make, args, options = job
    return make(frame, *args, **options)


def landscape(frame, sun, themes, names, *jobs):
    """Build named geometry in worker processes. Ranges arrive shaded for each theme."""
    work = []
    for name, (make, args, options) in zip(names, jobs, strict=True):
        if make is ridge:
            looks = {v: theme.get(name, theme['near']) for v, theme in themes.items()}
            options = dict(options, looks=looks, sun=sun)
        work.append((frame, make, args, options))
    # Large frames use fewer processes to bound memory.
    workers = 3 if frame.w*frame.h > 6e6 else 4
    with get_context('fork').Pool(workers, maxtasksperchild=1) as pool:
        return dict(zip(names, pool.map(_build, work, chunksize=1)))


def variants(frame, output, prefix, render, themes, **finishing):
    """Grade day and dusk side by side from the same geometry."""
    context = get_context('fork')
    jobs = [context.Process(target=lambda n=name: finish(render(dict(themes[n], name=n)), frame, f'{prefix}-{n}.jpg', output, **finishing))
            for name in themes]
    for job in jobs:
        job.start()
    for job in jobs:
        job.join()
    if any(job.exitcode for job in jobs):
        raise SystemExit(f'{prefix} failed to render')
    return [Path(output)/f'{prefix}-{name}.jpg' for name in themes]


def shade(frame, g, look, sun):
    """Colour a range. look holds its palette, haze and light response."""
    lo, n = g['y'], g['alpha'].shape[0]
    x, y = frame.x, frame.y[lo:lo+n]
    side = np.clip((sun[0]-x)*look.get('wrap', 3.), -1, 1) if 'side' not in look else look['side']
    lit = np.where(side > 0, g['right'], g['left'])
    facing = g['nx']*side*.86 + g['ny']*.30 - g['nz']*.10
    a, b = look.get('edge', (.10, .66))
    key = step(a, b, facing) * lit
    colour = mix(rgb(look['shadow']), rgb(look['body']), step(.1, .95, g['ny']*.75 + .35 + g['cavity']*.45)[..., None])
    colour = colour * (1 + .22*g['cavity'][..., None])
    turf = look.get('turf')
    if turf:
        green = step(.62, .84, g['ny'] + .10*fbm(x*60, y*60, 89, 4)) * look.get('bare', step(.18, .42, g['height'] + .06*fbm(x*14, y*20, 90, 4)))
        colour = mix(colour, mix(rgb(turf[0]), rgb(turf[1]), step(.7, 1., g['ny']+g['cavity']*.3)[..., None]), green[..., None]*.9)
    snow = look.get('snow')
    if snow:
        line = fbm(x*9, y*11, 88, 4)
        cover = step(.05, .2, g['height'] - snow[2] + line*.13 + (g['ny']-.62)*.55 + g['cavity']*-.12)
        colour = mix(colour, mix(rgb(snow[0]), rgb(snow[1]), step(.25, .85, g['ny'])[..., None]), cover[..., None])
        colour = colour * (1 + .10*g['cavity'][..., None])
    reach = np.exp(-look.get('falloff', 1.2)*np.abs(x-sun[0]))
    strength = look.get('light', .6) * (.25 + .75*reach)
    warm = rgb(look['key'])
    if snow:
        warm = mix(warm, rgb(snow[3]), cover[..., None]*.75)
    # Sunlit rock keeps its form instead of flattening to one colour.
    warm = warm*(.90 + .16*step(.2, .9, g['ny']) + .14*g['cavity'])[..., None]
    colour = mix(colour, warm, (key*strength)[..., None])
    # A narrow warm edge where the crest breaks into the bright sky.
    rim = step(.90, 1., g['t']) * look.get('rim', .3) * reach
    colour = mix(colour, rgb(look['key']), (rim*(.4 + .6*step(-.2, .5, g['nx']*side)))[..., None])
    air = look.get('air', 0.) * g['t']
    low, high, amount = look.get('mist', (1., 1.1, 0))
    drift = .022*fbm(x*3.1, y*13, 210, 4)
    fog = amount * step(low, high, y + drift) * np.exp(-look.get('gather', 1.2)*(x-sun[0])**2)
    haze = 1 - (1-air)*(1-np.clip(fog, 0, 1))
    colour = mix(colour, rgb(look['haze']), haze[..., None])
    return {'y': lo, 'colour': colour.astype('f'), 'alpha': g['alpha'], 'haze': haze.astype('f')}


def lay(canvas, layer, hot=None):
    lo, n = layer['y'], layer['alpha'].shape[0]
    paint(canvas[lo:lo+n], layer['colour'], layer['alpha'])
    if hot is not None:
        hot[lo:lo+n] *= 1 - layer['alpha']


# Sky ------------------------------------------------------------------------

def stars(canvas, frame, seed, count, floor):
    rng = np.random.default_rng(seed)
    unit = frame.h/2160
    tints = [rgb('ffffff'), rgb('cfe0ff'), rgb('ffe2c4')]
    for _ in range(round(count*frame.w/frame.h/ASPECT)):
        x, y = rng.uniform(frame.x[0, 0], frame.x[0, -1]), floor*rng.power(.8)
        size = min(1.7, .62 + .50*rng.pareto(3.2)) * unit
        power = min(.95, .16 + .30*rng.pareto(2.2)) * (1-y/floor)**.7
        cx, cy, r = frame.column(x), y*frame.h, max(2, int(4*size+1.5))
        x0, y0 = max(0, int(cx)-r), max(0, int(cy)-r)
        patch = canvas[y0:int(cy)+r+1, x0:int(cx)+r+1]
        yy, xx = np.indices(patch.shape[:2], dtype='f')
        d = (xx+x0+.5-cx)**2 + (yy+y0+.5-cy)**2
        glow(patch, tints[rng.integers(3)], power*np.exp(-d/(2*max(size, .55)**2)))


def clouds(frame, sun, seed, horizon=.80, cover=.16, stretch=2.4, centre=.9, bank=()):
    """High cloud on a receding plane. Returns density and light toward the sun.

    bank adds long, low bars as (x, y, half length, half height, weight)."""
    x, y = frame.x, frame.y
    q = .24 / (np.maximum(horizon - y, .02) + .10)
    u, v = (x-centre)*q, q*stretch

    def density(ox=0., oy=0.):
        uu, vv = u+ox, v+oy
        warp = fbm(uu*2.1, vv*1.4, seed+40, 3)
        body = fbm(uu*1.7 + warp*.5, vv*2.7 + warp*.34, seed, 6, .53)
        fibre = fbm(uu*2.4 + warp*1.4, vv*13 + uu*2.2, seed+20, 5, .6)
        return step(cover, cover+.75, body + .30*fibre)

    dens = density() * step(horizon, horizon-.22, y)
    ahead = density((sun[0]-centre)*.045, .05)
    light = np.exp(-1.7*ahead)
    for i, (cx, cy, rx, ry, weight) in enumerate(bank):
        px, py = (x-cx)/rx, (y-cy)/ry
        curl = fbm(x*5.5, y*24, seed+90+i*7, 6, .56)
        lift = fbm(x*2.2, 0*x+i*3.7, seed+95+i*7, 4)
        body = 1 - px*px - np.where(py < 0, .8, 2.6)*(py+lift*.8)**2 + curl*.95
        d = step(.0, .85, body) * weight
        light = mix(light, np.clip(.45 + .75*py + curl*.45, 0, 1), step(0, .4, d))
        dens = 1 - (1-dens)*(1-d)
    return dens.astype('f'), light.astype('f')


def disc(frame, sun, radius):
    d = np.hypot(frame.x-sun[0], frame.y-sun[1])
    return np.clip((radius-d)*frame.h + .5, 0, 1), d


# Smoke ----------------------------------------------------------------------

def puffs(frame, spheres, seed, window, ragged=.16):
    """Z-buffer spheres (x, y, z, r, parent x, y, z, r) into a cloud surface.

    Works at twice the output resolution inside window (left, top, right, bottom)."""
    left, right = (int(frame.column(v)) for v in window[::2])
    top, bottom = (int(v*frame.h) for v in window[1::2])
    s, h, w = frame.h*2, (bottom-top)*2, (right-left)*2
    gx = ((np.arange(w, dtype='f')+.5)/2+left)[None]/frame.h - frame.margin
    gy = ((np.arange(h, dtype='f')+.5)/2+top)[:, None]/frame.h
    depth = np.full((h, w), -9, dtype='f')
    normal = np.zeros((h, w, 3), dtype='f')
    tear = fbm(gx*42, gy*42, seed, 5, .6)
    for x, y, z, r, px, py, pz, pr in spheres:
        x0, x1 = max(0, int(frame.column(x-r*1.3)*2)-left*2), min(w, int(frame.column(x+r*1.3)*2)+2-left*2)
        y0, y1 = max(0, int((y-r*1.3)*s)-top*2), min(h, int((y+r*1.3)*s)+2-top*2)
        if x0 >= x1 or y0 >= y1:
            continue
        box = np.s_[y0:y1, x0:x1]
        xx, yy = np.broadcast_arrays(gx[:, x0:x1]-x, gy[y0:y1]-y)
        size = r*(1+.08*np.tanh(tear[box]*ragged/.08))     # bounded, so no flecks detach
        up = size*size-xx*xx-yy*yy
        front = z+np.sqrt(np.maximum(up, 0))
        win = (up > 0) & (front > depth[box])
        depth[box][win] = front[win]
        own = np.stack([xx, yy, front-z], -1)/np.maximum(size, 1e-6)[..., None]
        big = np.stack([xx+x-px, yy+y-py, np.maximum(front-pz, 0)], -1)/pr
        normal[box][win] = (own*.50+big*.50)[win]
    solid = (depth > -9).astype('f')
    # Fine eddies break the smooth billows into vapour.
    normal[..., 0] += .26*fbm(gx*95, gy*95, seed+7, 4, .62)
    normal[..., 1] += .26*fbm(gx*95, gy*95, seed+17, 4, .62)
    normal /= np.maximum(np.linalg.norm(normal, axis=-1, keepdims=True), 1e-4)
    level = np.where(solid > 0, np.maximum(depth, -.2), -.05)
    folds = np.clip((level-soften(level, max(3, s//110)))*46, -1, 1)

    def shrink(field):
        small = (field*solid).reshape(h//2, 2, w//2, 2).mean((1, 3))
        full = np.zeros((frame.h, frame.w), dtype='f')
        full[top:bottom, left:right] = small/np.maximum(cover, 1e-3)
        return full
    cover = solid.reshape(h//2, 2, w//2, 2).mean((1, 3))
    alpha = np.zeros((frame.h, frame.w), dtype='f')
    alpha[top:bottom, left:right] = cover
    return {'normal': np.stack([shrink(normal[..., i]) for i in range(3)], -1), 'alpha': alpha, 'folds': shrink(folds)}


# Water ----------------------------------------------------------------------

def waves(frame, horizon, seed, calm=1.):
    """Perspective wave slopes and the part too fine for a pixel to resolve."""
    lo = int(horizon*frame.h)
    r = frame.y[lo:] - horizon + .0035
    d = .115/r
    u, v = (frame.x - ASPECT/2)*d, d
    footprint = d/r/frame.h
    toward = across = 0
    lost = 0
    for i, (freq, amp) in enumerate([(2.6, .22), (5.7, .34), (12.5, .40), (27., .36), (58., .28), (121., .20)]):
        keep = np.exp(-(freq*footprint*1.15)**2)
        sway = .35*perlin(u*freq*.23, v*freq*.23, seed+40+i)
        toward = toward + amp*keep*perlin(u*freq*.55 + sway, v*freq + sway, seed+i)
        across = across + amp*keep*perlin(u*freq*.60, v*freq*.9, seed+20+i)
        lost = lost + (amp*.5*(1-keep))**2
    gust = .75 + .55*fbm(u*.55, v*.5, seed+60, 3)
    return {'lo': lo, 'toward': toward*gust*calm, 'across': across*gust*calm,
            'lost': np.sqrt(lost)*np.ones_like(u)*calm, 'r': r}


def reflect(source, frame, wave, line, squash, swing, sway=.18):
    """Mirror source about the contact line through the wave slopes."""
    lo = wave['lo']
    y = frame.y[lo:]
    out = 0
    cols = np.arange(frame.w)
    near = np.clip((y-line)*9, 0, 1)**.7
    spread = swing*(.22 + .78*near)
    kernel = [(-1.5, .10), (-.9, .2), (-.3, .2), (.3, .2), (.9, .2), (1.5, .10)]
    at = np.clip(cols + wave['across']*spread*sway*frame.h, 0, frame.w-1.01).astype('f')
    near = np.floor(at).astype(int)
    side = at-near
    flat = source.reshape(source.shape[0]*source.shape[1], -1)
    if source.ndim == 3:
        side = side[..., None]
    for sigma, weight in kernel:
        up = line - (y-line)*squash + spread*(wave['toward'] + sigma*wave['lost'])
        # Never sample the soft contact row itself.
        up = np.minimum(np.minimum(up, 2*line-up), line-2.5/frame.h)
        up = np.clip(up*frame.h - .5, 0, frame.h-1.01)
        low = np.floor(up).astype(int)
        f = (up-low).astype('f')
        if source.ndim == 3:
            f = f[..., None]
        spot = low*frame.w + near
        a, b, c, d = (flat[spot+k].reshape(side.shape[:2]+source.shape[2:]) for k in (0, 1, frame.w, frame.w+1))
        out = out + weight*mix(mix(a, b, side), mix(c, d, side), f)
    return out


def flood(canvas, hot, frame, wave, horizon, look):
    """Fill everything below the horizon with reflecting water."""
    lo = wave['lo']
    r = np.clip((frame.y[lo:]-horizon)/(1-horizon), 0, 1)
    mirrored = reflect(canvas, frame, wave, horizon, look.get('squash', .7), look.get('swing', .05), look.get('sway', .18))
    spark = reflect(hot, frame, wave, horizon, look.get('squash', .7), look.get('swing', .05), look.get('sway', .18))
    tilt = np.clip(wave['toward'], -1, 1)
    # Wave faces turned to the viewer see into the water rather than the sky.
    depth = look.get('near', .3) + (look.get('far', .85)-look.get('near', .3))*r**look.get('fall', 1.1)
    depth = np.clip(depth + tilt*.30*(.3+r), 0, 1)
    deep = ramp(r[:, 0], look['deep'])[:, None]
    # Tinting by multiplication keeps a yellow sun gold over blue water.
    colour = mix(mirrored, deep*(.62+.75*mirrored), depth[..., None])
    colour = colour*(1 + .22*tilt*(.35+r))[..., None]
    colour = 1 - (1-colour.clip(0, 1))*(1-np.clip(rgb(look['spark'])*(spark*look.get('gain', .6)*(1-.7*r))[..., None], 0, 1))
    ember = np.clip(spark, 0, 1)*np.clip(look.get('fire', .55)*(1-.35*r) + .35*tilt*(.3+r), 0, 1)
    canvas[lo:] = mix(colour, rgb(look['ember']), ember[..., None])


def glitter(canvas, frame, wave, horizon, centre, colour, width=.03, open_=.5, power=.8, reach=.55, cut=.12):
    """A path of discrete glints under the light."""
    lo = wave['lo']
    r = frame.y[lo:]-horizon
    band = np.exp(-(np.abs(frame.x-centre)/(width+r*open_))**2)
    crest = step(cut, cut+.22, wave['toward'] + .45*wave['across'] + .55*wave['lost'] - .16*(1-band))
    glow(canvas[lo:], rgb(colour), power*band*crest*np.exp(-r/reach)*step(0, .004, r))


def shore(canvas, frame, wave, layer, base, tint, strength=.85, swing=.03):
    """Mirror a near bank about its own waterline, then place the bank."""
    lo = wave['lo']
    line = contour(frame, base)[None] - 1.5/frame.h
    full = np.zeros((frame.h, frame.w, 4), dtype='f')
    n = layer['alpha'].shape[0]
    a = layer['alpha'][..., None]
    full[layer['y']:layer['y']+n] = np.concatenate([layer['colour']*a, a], -1)
    image = reflect(full, frame, wave, line, 1., swing)
    under = step(-.0045, -.0030, frame.y[lo:]-line)     # tucked beneath the bank
    alpha = image[..., 3]*under
    colour = image[..., :3]/np.maximum(image[..., 3:], 1e-3)
    fade = np.exp(-np.maximum(frame.y[lo:]-line, 0)*2.2)
    paint(canvas[lo:], mix(colour, rgb(tint), .35), alpha*strength*fade)
    lay(canvas, layer)


# Vector sprites and trees -----------------------------------------------------

def stamp(canvas, art, x, y, over=8, anchor=(.5, .5)):
    """Place supersampled RGBA art with its anchor at (x, y).

    The art shifts by whole subsamples, then an exact box reduction follows, so
    placement is accurate to 1/over pixel without resampling blur."""
    h, w = canvas.shape[:2]
    px = round((x+margin(w, h))*h*over - art.width*anchor[0])
    py = round(y*h*over - art.height*anchor[1])
    left, top = px//over, py//over
    dx, dy = px-left*over, py-top*over
    size = (-(-(art.width+dx)//over)*over, -(-(art.height+dy)//over)*over)
    sheet = Image.new('RGBA', size)
    sheet.paste(art, (dx, dy))
    art = sheet.convert('RGBa').reduce(over)
    rgba = np.asarray(art, dtype='f')/255
    x0, y0, x1, y1 = max(left, 0), max(top, 0), min(left+art.width, w), min(top+art.height, h)
    if x0 >= x1 or y0 >= y1:
        return
    part = rgba[y0-top:y1-top, x0-left:x1-left]
    spot = canvas[y0:y1, x0:x1]
    spot[:] = part[..., :3] + spot*(1-part[..., 3:])


def fir(rng, height, slim=.20):
    """A spruce mask with separate tone for its light side, three times size."""
    h = max(12, int(height*3))
    w = int(h*slim*2.4) | 1
    mask, light = Image.new('L', (w, h)), Image.new('L', (w, h))
    pen, lamp = ImageDraw.Draw(mask), ImageDraw.Draw(light)
    mid, lean = w/2, rng.normal(0, .012)*h
    pen.polygon([(mid-h*.010-.6, h), (mid+h*.010+.6, h), (mid+lean+.5, 0), (mid+lean-.5, 0)], 255)
    tiers = int(np.clip(height/3.4, 6, 30))
    for i in range(tiers):
        t = (i+.4)/tiers
        y = h*(.02+.90*t)
        reach = h*slim*(.10+.95*t**.86)*(1-.35*step(.86, 1, t))
        axis = mid+lean*(1-t)
        for sign in (-1, 1):
            r = reach*rng.uniform(.68, 1.12)
            drop = h/tiers*rng.uniform(.85, 1.35)
            notch = rng.uniform(.45, .7)
            shape = [(axis, y-h/tiers*.75), (axis+sign*r*notch, y+drop*.12), (axis+sign*r, y+drop*.62),
                     (axis+sign*r*.70, y+drop*.50), (axis+sign*r*.52, y+drop*.92),
                     (axis+sign*r*.30, y+drop*.62), (axis, y+drop*.95)]
            pen.polygon(shape, 255)
            lamp.polygon([shape[0], shape[1], shape[2], shape[3]], int(255*(.45+.55*rng.random())))
    return mask, light


class Grove:
    """A reusable set of trees, tinted when planted."""

    def __init__(self, seed, sizes, kinds=7, slim=(.13, .22)):
        rng = np.random.default_rng(seed)
        self.sizes = list(sizes)
        self.trees = []
        for size in self.sizes:
            row = []
            for _ in range(kinds):
                mask, light = fir(rng, size, rng.uniform(*slim))
                box = (max(1, mask.width//3), max(1, mask.height//3))
                m = np.asarray(mask.resize(box, Image.Resampling.BOX), dtype='f')/255
                l = np.asarray(light.resize(box, Image.Resampling.BOX), dtype='f')/255
                row.append((m, l))
            self.trees.append(row)

    def plant(self, canvas, unit, rng, x, y, height, dark, key, light, side, haze=None, amount=0.):
        size = height*unit
        row = self.trees[int(np.argmin([abs(np.log(s/size)) for s in self.sizes]))]
        mask, lamp = row[rng.integers(len(row))]
        if rng.random() < .5:
            mask, lamp = mask[:, ::-1], lamp[:, ::-1]
        h, w = mask.shape
        H, W = canvas.shape[:2]
        left, top = int((x+margin(W, unit))*unit-w/2), int(y*unit-h+1)
        x0, y0, x1, y1 = max(left, 0), max(top, 0), min(left+w, W), min(top+h, H)
        if x0 >= x1 or y0 >= y1:
            return
        cut = np.s_[y0-top:y1-top, x0-left:x1-left]
        across = (np.arange(w)/max(1, w-1)*2-1)[None]*side
        tone = lamp*np.clip(.18+across*1.15, 0, 1)*light
        colour = mix(dark, key, tone[..., None])
        if haze is not None:
            colour = mix(colour, haze, amount)
        paint(canvas[y0:y1, x0:x1], colour[cut], mask[cut])


def scatter(rng, frame, g, count, accept):
    """Sample visible ground, far to near, as (x, y, t, haze row, column)."""
    alpha = g['alpha']
    count = round(count*frame.w/frame.h/ASPECT)
    rows = rng.integers(0, alpha.shape[0], count*6)
    cols = rng.integers(0, frame.w, count*6)
    ok = (alpha[rows, cols] > .9) & (rng.random(count*6) < accept(rows, cols, frame.x[0, cols]/ASPECT))
    rows, cols = rows[ok][:count], cols[ok][:count]
    order = np.argsort(-g['t'][rows, cols] + rows/frame.h*.4)
    return rows[order], cols[order]


def forest(frame, geo, name, theme, count, sizes, seed, keep, light, sun):
    """Plant a range into its own colour layer so its reflection includes trees."""
    g, look = geo[name], theme.get(name, theme['near'])
    layer = g['layers'][theme['name']]
    head = int(.16*frame.h)
    lo = max(0, layer['y']-head)
    pad = layer['y']-lo
    colour = np.concatenate([np.repeat(layer['colour'][:1], pad, 0), layer['colour']])
    alpha = np.concatenate([np.zeros((pad, frame.w), 'f'), layer['alpha']])
    mask = np.repeat(alpha[..., None], 3, -1).copy()
    rng = np.random.default_rng(seed)
    rows, cols = scatter(rng, frame, g, count, keep(g))
    top, dark, key = (rgb(c) for c in theme['trees'])
    fog = rgb(look['haze'])
    white = np.ones(3, 'f')
    for r, c in zip(rows, cols):
        t = g['t'][r, c]
        x, y = float(frame.x[0, c]), (r+pad+1.5)/frame.h
        height = mix(sizes[1], sizes[0], t)*rng.lognormal(0, .30)
        side = 1 if x < sun[0] else -1
        tone = mix(dark, top, .3+.7*rng.random())
        if name in ('low', 'fore'):
            tone = mix(tone, rgb(look['shadow']), .5)
        amount = float(layer['haze'][min(r, len(layer['haze'])-1), c])
        state = rng.bit_generator.state
        geo['wood'].plant(colour, frame.h, rng, x, y, height, tone, key, light*np.exp(-1.0*abs(x-sun[0])), side, fog, amount)
        rng.bit_generator.state = state
        geo['wood'].plant(mask, frame.h, rng, x, y, height, white, white, 0, side)
    return {'y': lo, 'colour': colour, 'alpha': mask[..., 0], 'haze': None}


def birds(canvas, frame, flock, colour):
    """Gliding birds with bent, tapering wings."""
    for x, y, size, tilt in flock:
        s = size*frame.h*8
        art = Image.new('RGBA', (int(s*2.4)+8, int(s*1.4)+8))
        pen = ImageDraw.Draw(art)
        cx, cy = art.width/2, art.height/2
        shape = [(-1, -.16), (-.72, -.30), (-.38, -.24), (-.10, -.03), (0, -.07), (.10, -.03), (.40, -.27),
                 (.74, -.34), (1, -.20), (.70, -.23), (.40, -.10), (.13, .09), (.03, .20), (-.05, .19),
                 (-.13, .09), (-.38, -.07), (-.70, -.19)]
        tint = tuple(int(255*c) for c in rgb(colour))+(255,)
        pen.polygon([(cx+s*(u-v*tilt), cy+s*(v+u*tilt)) for u, v in shape], tint)
        stamp(canvas, art, x*ASPECT, y, over=8)


# Finishing ------------------------------------------------------------------

def bloom(canvas, amount, threshold=.72):
    """A restrained wide glow around the brightest areas."""
    h, w = canvas.shape[:2]
    bright = np.maximum(canvas-threshold, 0)/(1-threshold)
    total = 0
    for cells, weight in ((h//270, .5), (h//110, .3), (h//45, .2)):
        total = total + weight*np.stack([soften(bright[..., i], max(2, cells)) for i in range(3)], -1)
    canvas[:] = 1 - (1-canvas.clip(0, 1))*(1-np.clip(total*amount, 0, 1))


def finish(canvas, frame, name, output, grain=.0018, vignette=.10, quality=97):
    x, y = (frame.x-ASPECT/2)/(frame.w/frame.h/2), frame.y*2-1
    canvas *= (1 - vignette*np.clip(x*x*.6+y*y*.5, 0, 1)**1.5)[..., None]
    rng = np.random.default_rng(2610)
    fine = rng.normal(0, grain, (frame.h, frame.w, 1)).astype('f')
    # Triangular dither removes gradient bands even where grain is faint.
    fine = fine + (rng.random((frame.h, frame.w, 3), dtype='f') - rng.random((frame.h, frame.w, 3), dtype='f'))/255
    pixels = ((canvas + fine).clip(0, 1)*255 + .5).astype('uint8')
    image = Image.fromarray(pixels)
    path = Path(output)/name
    master = path.parent/'lossless'/path.with_suffix('.png').name
    master.parent.mkdir(exist_ok=True)
    image.save(master, compress_level=6)
    image.save(path, quality=quality, subsampling=0, optimize=True, progressive=quality < 95)
    return path
