"""Render A5OS Horizon wallpapers. Regeneration needs NumPy and Pillow only."""
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

OUTPUT = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share/backgrounds/a5os'
W, H = 3840, 2160
X = np.arange(W, dtype=np.float32)[None, :] / W
Y = np.arange(H, dtype=np.float32)[:, None] / H
SX, SY = .608, .403
SEA = 1570


def rgb(code):
    return np.array(tuple(bytes.fromhex(code)), dtype=np.float32)


def gradient(y, stops):
    return np.stack([np.interp(y, list(stops), values) for values in
                     zip(*(rgb(c) for c in stops.values()))], -1).astype('f')


def paint(canvas, target, alpha):
    canvas += (target - canvas) * np.clip(alpha, 0, 1)[..., None]


def noise(rng, width, height):
    grid = rng.standard_normal((height, width), dtype='f')
    return np.asarray(Image.fromarray(grid).resize((W, H), Image.Resampling.BICUBIC))


def relief(rng, points, amount):
    line = np.interp(X[0], *zip(*points))
    for scale in (24, 55, 120, 270, 560, 1300, 3100):
        line += amount * np.interp(X[0], np.linspace(0, 1, scale), rng.standard_normal(scale))
        amount *= .53
    return line.astype('f')[None, :]


def render(light):
    rng = np.random.default_rng(515)
    sky = ({0: '83b5c8', .28: 'f9e9cf', .48: 'ffdfaf', .72: 'ffad82'} if light else
           {0: '090e24', .2: '242343', .37: '73405a', .49: 'da615c', .66: 'ffac72'})
    canvas = gradient(Y, sky).repeat(W, 1)
    distance = np.hypot((X - SX) * W / H, Y - SY)
    paint(canvas, rgb('ffd28e' if light else 'ff573b'), .52 * np.exp(-10*distance**2))
    if not light:
        stars = np.random.default_rng(42)
        for i in range(330):
            x, y = stars.integers([0, 0], [W, 790])
            canvas[y:y+2, x:x+2] += stars.uniform(10, 115) * (1-y/790)
    # A sharp disc and feathered streaks of high cloud.
    sun = gradient(Y, {.24: 'ff9354' if light else 'ffde83',
                       .41: 'ff5632' if light else 'ff7147', .58: 'f13333'})
    paint(canvas, sun, (.162-distance)*H)
    cloud = noise(rng, 6, 43) + .47 * noise(rng, 12, 118) + .18 * noise(rng, 36, 276)
    paint(canvas, rgb('fffcf1' if light else 'ff976c'),
          (cloud-1.08)*.24*np.exp(-25*(Y-.416)**2))

    # From the distant sunlit range to the two near shores.
    layers = [
        ([(0,.41),(.2,.52),(.32,.44),(.38,.49),(.51,.55),(.64,.45),(.7,.5),(.86,.38),(1,.5)],
         'ea9276', 'ad545b', .013),
        ([(0,.35),(.12,.48),(.26,.55),(.39,.5),(.49,.59),(.59,.55),(.7,.51),(.96,.32),(1,.34)],
         'bb7d72', '753956', .011),
        ([(0,.5),(.1,.55),(.22,.485),(.32,.55),(.41,.6),(.475,.55),(.515,.52),(.53,.49),
          (.565,.47),(.59,.405),(.604,.4),(.628,.345),(.64,.364),(.666,.445),(.7,.48),
          (.765,.56),(.83,.51),(.9,.38),(1,.335)], '675271', '271d3a', .006),
        ([(0,.39),(.12,.46),(.27,.58),(.37,.59),(.47,.655),(.58,.68),(.72,.58),(.9,.49),(1,.4)],
         '504664', '201934', .009),
        ([(0,.405),(.1,.48),(.21,.57),(.34,.645),(.42,.695),(.52,.72),(.62,.694),(.77,.595),(1,.42)],
         '323c56', '13152b', .006),
        ([(0,.487),(.14,.6),(.28,.692),(.375,.713),(.4,.74),(.63,.744),(.81,.645),(1,.515)],
         '1c3046', '0a1021', .004),
    ]
    for i, (points, day, night, rough) in enumerate(layers):
        ridge = relief(rng, points, rough)
        depth = Y - ridge
        paint(canvas, rgb(day if light else night), depth * H)
        if i == 2:
            # Thin lit facets on the western face of the central peak.
            dissolve = noise(rng, 75, 135) + .5 * noise(rng, 180, 364)
            slope = np.interp(X[0], [.45,.545,.59,.63,.69], [.0,.25,.7,1.,0])
            rills = np.interp((X + Y*.39 + dissolve*.001).ravel(),
                              np.linspace(.4, 1.4, 270), rng.random(270)).reshape(H, W)
            paint(canvas, rgb('ff9566' if light else 'ff724b'),
                  (depth>0) * (X < .63-(Y-.347)*.13) * slope *
                  np.clip((rills-.32)*2, 0, 1) * np.exp(-np.maximum(depth, 0)*32))
        if i == 2:
            depth = (Y - .51 + dissolve*.008) * .75
        mist = np.clip(depth*6, 0, 1) * np.exp(-9*(X-.52)**2)
        paint(canvas, rgb('ffcc97' if light else 'fd7470'), mist*(.86-i*.114))

    # Reflect the mountains through increasingly broad ripples.
    water = canvas[SEA:]
    rows, cols = np.indices(water.shape[:2], dtype='f')
    wave = noise(rng, 78, 620)[SEA:] + .6*noise(rng, 29, 330)[SEA:]
    reflected = canvas[(SEA-1-rows*.64 + wave*(2+rows*.08)).astype(int).clip(0, SEA-1),
                       cols.astype(int)].copy()
    water[:] = reflected
    paint(water, rgb('40627a' if light else '111931'), .26+rows*.0008)
    gleam = np.exp(-((X-.56+wave*.017)/(.046+rows*.00014))**2)
    paint(water, rgb('ffe7b0' if light else 'ff975f'),
          gleam * (.46 + wave*.48) * np.exp(-rows/235))
    paint(water, rgb('101d34' if light else '060a17'), (rows/650)**1.4)
    for points in [
        [(0,.58),(.12,.707),(.238,.755),(.32,.781),(.36,.79),(.398,.814),(1,1.8)],
        [(0,2.),(.668,.815),(.71,.81),(.77,.791),(.82,.737),(.92,.69),(1,.59)],
    ]:
        ridge = relief(rng, points, .0028)
        paint(canvas, rgb('152438' if light else '070c19'), (Y-ridge)*H * (Y<.815))
    near = canvas[int(.815*H):]
    shade = (Y[int(.815*H):]-.815)*H
    shore = canvas[int(.815*H)-2-(shade*.81+wave[:len(near)]*10).clip(0,420).astype(int),
                   cols[:len(near)].astype(int)]
    paint(near, shore, .74*np.exp(-shade/150))
    # A small flock in the open sky.
    birds = Image.new('L', (W, H))
    pen = ImageDraw.Draw(birds)
    for x, y, size, tilt in [(.369,.371,20,.17),(.395,.343,29,-.18),(.419,.373,14,.32),
                             (.44,.323,18,.1),(.458,.343,11,-.18)]:
        pen.polygon([(x*W+size*u, y*H+size*(v+tilt*u)) for u, v in
                     [(-1,-.38),(-.42,-.31),(0,-.05),(.48,-.29),(1,-.3),(.46,-.15),(0,.17),(-.5,-.17)]], 255)
    paint(canvas, rgb('191c2d'), np.asarray(birds, dtype='f')/255)
    canvas += rng.normal(0, 2.45, (H, W, 1)).astype('f')
    img = Image.fromarray(canvas.clip(0,255).astype('uint8'))
    img.save(OUTPUT / ('horizon-day.jpg' if light else 'horizon-dusk.jpg'), quality=95, subsampling=0)

    if not light:
        greeter()


def greeter():
    # Keep the ridges and reflection legible around the central login prompt.
    # Work from the packaged dusk JPEG so greeter-only changes are repeatable.
    with Image.open(OUTPUT / 'horizon-dusk.jpg') as image:
        scene = image.resize((2560, 1440), Image.Resampling.LANCZOS)
    scene = np.asarray(scene.filter(ImageFilter.GaussianBlur(2.5)), dtype='f')
    y, x = np.ogrid[-1:1:1440j, -1:1:2560j]
    shade = .86 - .52 * np.exp(-5*x*x - 1.7*y*y) - .18 * y*y
    scene *= shade[..., None] * [1.12, .87, .64]
    Image.fromarray(scene.clip(0, 255).astype('uint8')).save(OUTPUT / 'greeter.jpg', quality=94)


if __name__ == '__main__':
    render(False)
    render(True)
