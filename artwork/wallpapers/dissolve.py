"""The A5 mark breaking into pieces that the wind carries off."""
import numpy as np

from .mark import blur, field
from .slope import ground
from .toolkit import mix, paint, perlin, ramp, rgb, step

ROOT3 = np.sqrt(3)


def crumble(pitch, wind=180., start=.0, stop=.75, reach=.40, seed=4, focus=(12, 12), at=(1.24, .5), unit=.50/14,
            dust=1.6, clump=.20, spin=1.):
    """Cut the mark into cells and let the wind erode them.

    Erosion runs from start to stop along the wind, measured from the centre of
    the mark. Coherent noise makes chunks break away together."""
    rng = np.random.default_rng(seed)
    i, j = np.meshgrid(np.arange(int(-1.2/pitch), int(3/pitch)), np.arange(int(-.3/pitch), int(1.3/pitch)))
    x, y = (i+.5)*pitch+at[0] % pitch, (j+.5)*pitch+(at[1]+(5-focus[1])*unit) % pitch
    u, v = ((x-at[0])/unit+focus[0]).astype('f'), ((y-at[1])/unit+focus[1]).astype('f')
    a, five = field('a', u, v), field('five', u, v)
    keep = np.minimum(a, five) < 0
    x, y, second = x[keep], y[keep], (five < a)[keep]
    lumps = perlin((x*7)[None].astype('f'), (y*7)[None].astype('f'), seed+1)[0]
    t = np.radians(wind)
    dx, dy = np.cos(t), np.sin(t)
    along = (x-at[0])*dx+(y-at[1])*dy
    worn = step(start, stop, along+clump*lumps+.06*rng.normal(size=x.shape))
    parts = [(x, y, second, worn, np.ones(len(x)))]
    for _ in range(int(np.ceil(dust))):
        more = (rng.random(len(x)) < worn*min(dust, 1)) & (worn > .12)
        n = [f[more] if np.ndim(f) else f for f in (x, y, second, worn)]
        parts.append((*n, rng.uniform(.18, .55, more.sum())))
    x, y, second, worn, small = (np.concatenate(f) for f in zip(*parts))
    travel = worn**1.7*reach*(.15+rng.exponential(.75, len(x)))*(1.7-small)
    aside = worn**1.3*reach*.30*rng.normal(size=len(x))*(.4+travel/reach)
    return dict(x=x+dx*travel-dy*aside, y=y+dy*travel+dx*aside, home=x, second=second, worn=worn, travel=travel,
                size=pitch*.5*small*(1-.62*worn*rng.random(len(x))), turn=spin*worn*rng.uniform(-2.2, 2.2, len(x)), chance=rng.random(len(x)))


def draw(canvas, frame, x, y, size, turn, colour, soft=None, alpha=None, gap=.88, corner=.20, long=None):
    """Paint small antialiased shapes at subpixel positions."""
    for i in range(len(x)):
        cx, cy, r = frame.column(x[i]), y[i]*frame.h, size[i]*frame.h*gap
        blurry = soft[i]*frame.h if soft is not None else 0
        extra = long[i]*frame.h if long is not None else 0
        n = r*1.5+blurry+extra+2
        x0, x1, y0, y1 = max(0, int(cx-n)), min(frame.w, int(cx+n)+1), max(0, int(cy-n)), min(frame.h, int(cy+n)+1)
        if x0 >= x1 or y0 >= y1 or r < .15:
            continue
        px, py = np.arange(x0, x1)[None]+.5-cx, np.arange(y0, y1)[:, None]+.5-cy
        if turn[i]:
            c, s = np.cos(turn[i]), np.sin(turn[i])
            px, py = px*c+py*s, py*c-px*s
        if long is not None:
            d = np.hypot(np.maximum(np.abs(px)-extra, 0), py)-r
        else:
            q = r*corner
            d = np.hypot(np.maximum(np.abs(px)-r+q, 0), np.maximum(np.abs(py)-r+q, 0))-q
            d = np.where((np.abs(px) < r-q) | (np.abs(py) < r-q), np.maximum(np.abs(px), np.abs(py))-r, d)
        mask = step(blurry+.5, -blurry-.5, d) if blurry > .5 else np.clip(.5-d, 0, 1)
        if r < .5:
            mask = mask*(r*2)
        paint(canvas[y0:y1, x0:x1], colour[i], mask*(alpha[i] if alpha is not None else 1.))


def tint(p, first, second, low=.35, high=1.68, jitter=.10):
    """Colour pieces by where they came from. first and second are gradients."""
    t = (p['home']-low)/(high-low)+jitter*(p['chance']-.5)
    pick = lambda stops: ramp(t, dict(zip(np.linspace(0, 1, len(stops.split())), stops.split())))
    return np.where(p['second'][:, None], pick(second), pick(first))


def order(p, by):
    rank = np.argsort(by)
    return {k: v[rank] for k, v in p.items()}


def bokeh(frame, dark):
    """Pieces leave the focal plane as they drift."""
    p = crumble(.0170, wind=172, start=-.02, stop=.62, reach=.46, seed=71, dust=1.4)
    canvas = ground(frame, '070718 0e0d2c 1c1550' if dark else 'f4f3ff e6e6fd d2d6fa')
    far = p['worn']*(p['chance']*2-1)
    p['size'] = p['size']*np.where(far > 0, 1+far*3.6, 1+far*.55)
    p['far'] = far
    p = order(p, far)
    colour = tint(p, '4a5cff 7b7dff e4e6ff' if dark else '7c8cff 4a4fe0 2a2a92', 'ffffff c9b8ff ff8fd8' if dark else '2a2a92 6a3fd0 d04fb8')
    soft = np.abs(p['far'])*np.where(p['far'] > 0, .0125, .0050)
    draw(canvas, frame, p['x'], p['y'], p['size'], p['turn'], colour, soft=soft, alpha=1-.62*np.abs(p['far']))
    return canvas


def streaks(frame, dark, day, dusk, pitch, reach=.62, length=.10, **options):
    """Letters that run off into long horizontal strokes."""
    back, first, second = dusk if dark else day
    p = crumble(pitch, wind=180, reach=reach, spin=0., **options)
    top = (options.get('at', (0, .5))[1]-7*options.get('unit', .5/14)) % pitch
    p['y'] = (np.round((p['y']-top)/pitch-.5)+.5)*pitch+top
    canvas = ground(frame, back)
    long = pitch*.30+p['worn']**1.4*(length*.12+length*p['chance']**3)
    draw(canvas, frame, p['x'], p['y'], pitch*.5*(1-.55*p['worn']), p['turn'], tint(p, first, second),
         alpha=1-.60*p['worn'], gap=.62, long=long)
    return canvas


def stream(frame, dark):
    return streaks(frame, dark, ('f8f9f3 f0f3e6 e4ead3', 'b7d987 5a9a28 24491a', '24491a 3f7a1f 7ab62c'),
                   ('0b0d0c 101412 171d1a', '3f7a2c 9be23c e9ffb0', 'f6ffd8 c8f560 7fcf3a'),
                   .0105, start=-.10, stop=.75, seed=91, dust=1.2, clump=.24)


def comet(frame, dark):
    """Oversized letters in full flight."""
    return streaks(frame, dark, ('fbf7ff f3e9fd e6d6fa', 'ff9ec7 d948c0 6a2fd6', '6a2fd6 3f3fe0 1f7de8'),
                   ('08061a 0f0a2c 1c1048', '7a2bd0 e04fd0 ffc0e6', 'ffd9f2 a78bff 3fb8ff'),
                   .0190, reach=.75, length=.26, at=(1.0, .625), unit=1.42/14, start=-.30, stop=1.15, seed=95, dust=1., clump=.30)


def cubes(frame, dark):
    """Small blocks lift off an isometric plate."""
    edge, unit = .5, .0400
    rng = np.random.default_rng(14)
    u, v = np.meshgrid(np.arange(0, 24, edge)+edge/2, np.arange(5, 19, edge)+edge/2)
    a, five = field('a', u.astype('f'), v.astype('f')), field('five', u.astype('f'), v.astype('f'))
    keep = np.minimum(a, five) < .04
    u, v, second = u[keep], v[keep], (five < a)[keep]
    worn = step(.30, 1.05, (12-u)/14+.55+.34*perlin((u*.23)[None].astype('f'), (v*.23)[None].astype('f'), 15)[0]+.05*rng.normal(size=u.shape))
    away = worn**1.6*(.2+rng.exponential(.8, len(u)))
    z = away*5.5
    u, v = u-away*3.4+worn*rng.normal(0, .5, len(u)), v+worn*rng.normal(0, .9, len(u))
    size = edge*(1-.55*worn*rng.random(len(u)))
    rank = np.argsort(u+v+z*.9)
    canvas = ground(frame, '06141a 0a2029 0f3340' if dark else 'f1f8f9 e2f0f2 cde4e8')
    looks = [[rgb(c) for c in l.split()] for l in (('e9fbff 5f9fb4 2c5a70', '2fe0d0 128f94 0b5c6c') if dark else ('ffffff b9d3da 86aab6', '19b3b0 0d7f8a 095a6a'))]
    cos = ROOT3/2
    X = lambda u, v: 1.06+(u-v)*cos*unit
    Y = lambda u, v: .51+(u+v-24)*.5*unit
    shadow = np.zeros((frame.h, frame.w), 'f')
    for i in rank:
        cx, cy, s = frame.column(X(u[i], v[i])-(.02+z[i]*unit*.55)), (Y(u[i], v[i])+.012+z[i]*unit*.10)*frame.h, size[i]*unit*frame.h*.62
        n = s*1.4+1
        cut = np.s_[max(0, int(cy-n)):max(0, int(cy+n)+1), max(0, int(cx-n)):max(0, int(cx+n)+1)]
        px, py = np.arange(frame.w)[cut[1]][None]+.5-cx, np.arange(frame.h)[cut[0]][:, None]+.5-cy
        shadow[cut] = np.maximum(shadow[cut], np.clip(s*1.15-np.abs(px)/cos*.6-np.abs(py)*1.1, 0, 1)*(1-.65*worn[i]))
    canvas = mix(canvas, rgb('02080b' if dark else '5f8b98'), (blur(shadow, .006*frame.h)*(.75 if dark else .50))[..., None])
    for i in rank:
        cx, cy, s = frame.column(X(u[i], v[i])), (Y(u[i], v[i])-z[i]*unit)*frame.h, size[i]*unit*frame.h*.95
        n = s*1.1+2
        x0, x1, y0, y1 = max(0, int(cx-n)), min(frame.w, int(cx+n)+1), max(0, int(cy-n)), min(frame.h, int(cy+n)+1)
        if x0 >= x1 or y0 >= y1:
            continue
        px, py = np.arange(x0, x1)[None]+.5-cx, np.arange(y0, y1)[:, None]+.5-cy
        body = np.clip(np.minimum(s*cos-np.abs(px), (s-np.abs(py)-np.abs(px)/ROOT3)*cos)+.5, 0, 1)
        roof = np.clip(-py-np.abs(px)/ROOT3+.5, 0, 1)
        top, left, right = looks[int(second[i])]
        tone = mix(mix(left, right, np.clip(px+.5, 0, 1)[..., None]), top, roof[..., None])
        paint(canvas[y0:y1, x0:x1], tone, body)
    return canvas


SCENES = dict(stream=stream, bokeh=bokeh, cubes=cubes, comet=comet)
