"""Render Horizon's coastal scenes with the original palette and terrain tools."""
import numpy as np
from PIL import Image, ImageDraw

from horizon import H, W, X, Y, OUTPUT, gradient, noise, paint, relief, rgb

SEA = 1550
PAD = .556


def sky(rng, light, launch):
    if launch:
        stops = ({0: '5694b1', .33: 'ffebce', .58: 'ffc284', .73: 'ff9979'} if light else
                 {0: '070e27', .22: '24264e', .4: '723d63', .6: 'f46a59', .74: 'ffaf62'})
        sx, sy, radius = PAD, .497, .184
    else:
        stops = ({0: '6cacbc', .33: 'd1e5da', .57: 'ffe4b9', .73: 'ffaf87'} if light else
                 {0: '060f21', .3: '163954', .48: '48657a', .63: 'cc797a', .73: 'ffac79'})
        sx, sy, radius = .36, .542, .152
    canvas = gradient(Y, stops).repeat(W, 1)
    distance = np.hypot((X-sx)*W/H, Y-sy)
    paint(canvas, rgb('ffd794' if light else 'ff613f'), .53*np.exp(-12*distance**2))
    if not light:
        stars = np.random.default_rng(16)
        for _ in range(490):
            x, y = stars.integers([0, 0], [W, 900])
            canvas[y:y+2, x:x+2] += stars.uniform(12, 144)*(1-y/900)
    sun = gradient(Y, {sy-radius: 'ff985c' if light else 'ffeb9c',
                       sy: 'ff5835' if light else 'ff9857', sy+radius: 'fa3740'})
    paint(canvas, sun, (radius-distance)*H)
    cloud = noise(rng, 6, 43) + .47*noise(rng, 12, 118) + .18*noise(rng, 36, 276)
    paint(canvas, rgb('fffdf4' if light else 'ffad7b'),
          (cloud-.95)*.25*np.exp(-26*(Y-sy)**2))
    return canvas


def ridge(canvas, rng, points, rough, color, haze, strength):
    depth = Y-relief(rng, points, rough)
    paint(canvas, rgb(color), depth*H)
    paint(canvas, rgb(haze), strength*np.clip(depth*7, 0, 1)*np.exp(-7*(X-.47)**2))


def sea(canvas, rng, light, center):
    water = canvas[SEA:]
    rows = np.arange(len(water), dtype='f')[:, None]
    wave = noise(rng, 62, 740)[SEA:] + .6*noise(rng, 26, 331)[SEA:]
    reflection = SEA-1-rows*.69+wave*(3+rows*.093)
    water[:] = canvas[reflection.astype(int).clip(0, SEA-1), np.arange(W)]
    paint(water, rgb('55869b' if light else '202d50'), .24+rows*.00083)
    gleam = np.exp(-((X-center+wave*.014)/(.026+rows*.00014))**2)
    paint(water, rgb('fff4c0' if light else 'ffba69'), gleam*(.59+wave*.53)*np.exp(-rows/440))
    paint(water, rgb('112740' if light else '070d20'), (rows/637)**1.28)


def sprite(canvas, art, x, y):
    # Draw small silhouettes at four times final size for smooth fine lines.
    art = art.resize((art.width//4, art.height//4), Image.Resampling.LANCZOS)
    x, y = round(x*W)-art.width//2, round(y*H)-art.height//2
    rgba = np.asarray(art, dtype='f')
    paint(canvas[y:y+art.height, x:x+art.width], rgba[:, :, :3], rgba[:, :, 3]/255)


def starship(light):
    # The centre of the sprite anchors the engine bells to the plume.
    art = Image.new('RGBA', (420, 4000))
    pen = ImageDraw.Draw(art)
    ink, steel, rim = '#0c1021', '#59627a', '#fff1c6'
    # Draw rings of brushed steel lit from the left. The ship's windward
    # tiles wrap around the right side, following the taper of the nose.
    metal = gradient(np.linspace(-1, 1, 157), {
        -1: 'ffae62', -.92: 'fff6d0', -.79: 'd2a89c', -.61: 'ffe6c4',
        -.44: 'fff8df', -.30: 'dbd3d0', -.02: '9596a9', .23: '525872',
        .51: '343851', .71: '191e36', .87: '3f465b', 1: '121426'})
    if not light:
        metal *= [1, .92, .91]
    for y in range(10, 1984):
        radius = round(78*np.sqrt(1-max(0, 1-(y-10)/345)**2))
        left, right = 210-radius, 210+radius
        ring = .65 if y % 29 < 3 else 1 + .033*np.sin(y//29*13)
        strip = Image.fromarray((metal*ring).clip(0, 255).astype('uint8')[None])
        art.paste(strip.resize((2*radius+1, 1)), (left, y))
        if y < 821:
            edge = 210-round(radius*(.15+.18*np.exp(-y/170)))
            pen.line((edge, y, right, y), '#15192a' if y % 9 else '#292c3c')
            pen.point((edge, y), ink)
        pen.point((left, y), rim)
        pen.line((right-2, y, right, y), ink)
    # Forward canards, aft body flaps, hinges and two deployed grid fins.
    for sign in (-1, 1):
        for top, length, reach in [(173, 151, 129), (515, 304, 166)]:
            def at(x, dy):
                return 210+sign*x, top+dy
            outline = [at(69, 0), at(reach, .59*length), at(reach, length-19),
                       at(126 if reach > 130 else 98, length), at(70, length)]
            pen.polygon(outline, '#33374d' if sign < 0 else ink, outline=ink, width=5)
            pen.polygon([at(77, 29), at(reach-6, .61*length), at(81, length-19)],
                        steel if sign < 0 else '#212538')
            pen.line(outline[:3], rim if sign < 0 else steel, width=4)
            pen.line([at(73, 7), at(73, length-5)], ink, width=13)
            pen.line([at(70, 7), at(70, length-21)], '#f5bc87' if sign < 0 else steel, width=4)
        x = 210+sign*78
        pen.line((x, 932, x+sign*33, 899), ink, 10)
        for i in range(0, 66, 9):
            pen.line((x+sign*i, 884, x+sign*i, 905), ink, 5)
        for y in (882, 893, 904):
            pen.line((x, y, x+sign*66, y), ink, 5)
    # Vented hot-staging ring and the booster's longitudinal cable covers.
    pen.rectangle((132, 821, 288, 870), ink)
    for x in range(137, 288, 14):
        pen.rectangle((x, 827, x+4, 864), '#ceb5a6' if x < 207 else steel)
    for y in (821, 868, 941, 1320, 1734, 1871):
        pen.line((133, y, 287, y), ink, width=5)
        pen.line((133, y+4, 214, y+4), rim, width=2)
    for x in (154, 224, 273):
        pen.line((x, 908, x, 1932), '#22263e', width=10)
        pen.line((x-3, 909, x-3, 1932), rim if x < 200 else '#a5a2ac', width=4)
    for x in range(139, 283, 13):
        pen.line((x, 1800, x, 1954), ink, 4)
    pen.rectangle((130, 1955, 290, 1982), ink)
    for x in range(140, 282, 20):
        pen.polygon([(x-7, 1978), (x+7, 1978), (x+10, 2000), (x-10, 2000)], ink)
        pen.line((x-8, 1984, x-9, 1999), '#ff8949', 3)
        pen.polygon([(x-9, 1999), (x+9, 1999), (x, 2130)], '#fffef3')
    return art


def rocket(canvas, light):
    engine = .284
    t = np.clip((Y-engine)/(.716-engine), 0, 1)
    # A light crosswind carries older smoke to the west.
    axis = PAD - .013*t**3
    behind = Y-engine
    rng = np.random.default_rng(112)
    billows = noise(rng, 94, 58) + .42*noise(rng, 211, 135) + .21*noise(rng, 450, 253)
    offset = (X-axis)*W/H + billows*.006*t**1.4
    width = .0052 + .048*t**1.7
    profile = offset/width
    trail = np.clip((1-np.abs(profile)+billows*.114)*9, 0, 1)*(behind > 0)
    shade = np.clip(.46 + profile*.57 + .14*billows, 0, 1)
    smoke = rgb('d47c76' if light else '9e4557')
    paint(canvas, smoke, trail)
    paint(canvas, rgb('ffefc2' if light else 'ffbc79'), trail*shade)
    paint(canvas, rgb('fff9da'), trail*np.exp(-t*5))
    # Gold, then white-hot exhaust, brightest just below the nozzles.
    d = np.hypot((X-PAD)*W/H, behind)
    paint(canvas, rgb('ff782e'), .84*np.exp(-32*d))
    flame = np.maximum(0, behind)
    paint(canvas, rgb('ffad37'), np.exp(-(profile*.7)**2)*np.exp(-flame*14)*np.clip(behind*115+.48, 0, 1))
    jets = (.56+.44*np.cos(offset*2*np.pi*795))*np.exp(-flame*140)
    core = np.clip((1.02-np.abs(profile)-flame*10)*6, 0, 1)
    paint(canvas, rgb('ffffed'), core*(1-jets)*(behind > 0))

    ship = starship(light).resize((184, 1760), Image.Resampling.LANCZOS)
    sprite(canvas, ship, PAD, engine)


def launch_clouds(canvas, rng, light):
    # Turbulence breaks up the sunlit edges of the expanding cloud banks.
    band = slice(1160, SEA)
    y = Y[band]
    turbulence = sum(noise(rng, 76*2**i, 42*2**i)[band]*.53**i for i in range(4))
    for count, size, shadow in [(54, .062, 'd97970'), (68, .043, '994962'), (83, .027, '563957')]:
        surface = np.full((len(y), W), -1, dtype='f')
        for _ in range(count):
            x = rng.normal(PAD-.02, .084)
            r = size*rng.uniform(.25, 1)*np.exp(-52*(x-PAD+.02)**2)
            center = .72-r*rng.uniform(.1, 1.26)
            cols = slice(max(0, int((x-r)*W)), int((x+r)*W))
            dome = r - np.hypot((X[:, cols]-x)*1.62, y-center)
            np.maximum(surface[:, cols], dome, out=surface[:, cols])
        depth = surface+.003*turbulence*np.clip(surface*52+.35, 0, 1)
        mask = np.clip(depth*H, 0, 1)
        paint(canvas[band], rgb(shadow), mask)
        paint(canvas[band], rgb('ffe7ad' if light else 'ff9e61'),
              mask*(.12+np.exp(-np.maximum(0, depth)*84))*(1 if light else .68))


def ascent(rng, light):
    canvas = sky(rng, light, True)
    rocket(canvas, light)
    for points, day, dusk in [
        ([(0,.48),(.13,.55),(.19,.52),(.36,.64),(.5,.71),(.68,.57),(.72,.58),(.82,.46),(1,.59)], 'e38c76','aa485a'),
        ([(0,.5),(.12,.59),(.2,.565),(.28,.65),(.49,.74),(.69,.65),(.84,.54),(1,.49)], 'ae7273','6d3554'),
        ([(0,.54),(.14,.66),(.26,.64),(.45,.74),(.68,.67),(.84,.61),(.96,.5),(1,.51)], '705573','392449'),
    ]:
        ridge(canvas, rng, points, .009, day if light else dusk, 'ffad80', .67)
    launch_clouds(canvas, rng, light)
    ridge(canvas, rng, [(0,.61),(.2,.685),(.32,.709),(.55,.702),(.63,.71),(.84,.664),(1,.57)],
          .002, '323450' if light else '16152f', 'fc7660', .75)
    for _ in range(78):
        x = int(rng.uniform(.383, .706)*W)
        y = int(rng.uniform(.709, .716)*H)
        canvas[y:y+2, x:x+3] = rgb('ffbd72')
    sea(canvas, rng, light, PAD)
    for level, points, day, dusk in [
        (.746, [(0,.49),(.13,.6),(.2,.68),(.29,.718),(.35,.746),(.53,.9),(.73,.743),(.83,.695),(1,.55)], '34415c','171730'),
        (.79, [(0,.61),(.12,.728),(.27,.78),(.46,.93),(.695,.818),(.87,.75),(1,.644)], '192e47','090f20'),
    ]:
        depth = Y-relief(rng, points, .005)
        paint(canvas, rgb(day if light else dusk), depth*H*(Y < level))
    return canvas


def lighthouse(canvas, light):
    x, y = .664, .343
    ink = '#161e31' if light else '#091329'
    wall = '#ffe3b0' if light else '#efaf82'
    shade = '#686278' if light else '#30344e'
    red = '#d74c35' if light else '#a63e39'
    art = Image.new('RGBA', (2400, 3600))
    pen = ImageDraw.Draw(art)
    # The lantern room is at the centre, with a gallery, cupola and finial.
    pen.line((1200, 1480, 1200, 1740), ink, 11)
    pen.ellipse((1180, 1550, 1220, 1590), ink)
    pen.polygon([(1050, 1720), (1200, 1570), (1350, 1720)], ink)
    pen.polygon([(1050, 1720), (1200, 1570), (1155, 1720)], red)
    pen.rectangle((1045, 1705, 1355, 1729), ink)
    pen.rectangle((1081, 1730, 1319, 1870), '#fff4af')
    for post in (1078, 1134, 1266, 1322):
        pen.line((post, 1720, post, 1880), ink, 12)
    pen.rectangle((1070, 1868, 1330, 1934), ink)
    for post in range(990, 1411, 42):
        pen.line((post, 1853, post, 1940), ink, 7)
    for level in (1853, 1893, 1940):
        pen.line((983, level, 1417, level), ink, 7)
    pen.polygon([(975, 1932), (1425, 1932), (1347, 2010), (1053, 2010)], ink)
    # Tapered masonry and stripes wrap into shadow on the eastern face.
    for i, top in enumerate(range(2000, 3500, 265)):
        r = 138+i*15
        pen.polygon([(1200-r, top), (1200+r, top), (1215+r, top+265),
                     (1185-r, top+265)], red if i % 2 else wall)
        pen.polygon([(1170, top), (1200+r, top), (1215+r, top+265),
                     (1163, top+265)], '#622e43' if i % 2 else shade)
        pen.polygon([(1145+r, top), (1200+r, top), (1215+r, top+265),
                     (1153+r, top+265)], ink)
        pen.rectangle((1216, top+71, 1246, top+142), ink if light else '#ffba6f')
    # The keeper's cottage.
    pen.rectangle((1450, 3160, 2040, 3460), shade)
    pen.polygon([(1450, 3160), (1580, 3020), (1710, 3160), (1710, 3460),
                 (1450, 3460)], wall)
    pen.rectangle((1870, 2960, 1920, 3100), ink)
    pen.polygon([(1410, 3180), (1580, 2990), (1930, 2990), (2090, 3180),
                 (1710, 3180), (1580, 3040), (1450, 3180)], ink)
    pen.polygon([(1590, 3002), (1922, 3002), (2040, 3141), (1710, 3141)], red)
    for post in (1510, 1600, 1770, 1930):
        pen.rectangle((post, 3210, post+44, 3280), ink if light else '#ffcd80')
    sprite(canvas, art, x, y)
    distance = np.hypot((X-x)*W/H, Y-y)
    if not light:
        beam = np.clip(((x-X)*.15-np.abs(Y-y-(x-X)*.037))*H*.24, 0, 1)
        paint(canvas, rgb('ffd894'), beam*.38*np.exp(-6*(x-X).clip(0)))
    paint(canvas, rgb('ffb540'), np.exp(-distance*34)*(.43 if light else .94))
    paint(canvas, rgb('fffbd9'), np.exp(-distance*147)*1.8)


def beacon(rng, light):
    canvas = sky(rng, light, False)
    for points, day, dusk in [
        ([(0,.52),(.18,.62),(.27,.59),(.38,.67),(.49,.58),(.53,.61),(.69,.57),(.85,.45),(1,.57)], 'ed9375','b85c65'),
        ([(0,.55),(.19,.62),(.31,.7),(.48,.68),(.63,.59),(.83,.465),(1,.43)], 'af7276','643d59'),
        ([(0,.58),(.18,.67),(.31,.74),(.41,.725),(.6,.65),(.8,.56),(1,.51)], '705771','323450'),
        ([(0,.61),(.15,.698),(.26,.75),(.45,.76),(.65,.665),(.88,.592),(1,.5)], '40546b','19263e'),
    ]:
        ridge(canvas, rng, points, .008, day if light else dusk, 'ffb686', .62)
    sea(canvas, rng, light, .36)
    lighthouse(canvas, light)
    cliff = relief(rng, [(0,2.),(.368,1.04),(.417,.878),(.447,.845),(.526,.791),(.545,.735),(.562,.721),
                         (.569,.637),(.606,.601),(.614,.558),(.658,.53),(.71,.535),
                         (.75,.56),(.83,.576),(.91,.514),(1,.46)], .005)
    depth = Y-cliff
    paint(canvas, rgb('273950' if light else '10192d'), depth*H)
    # Narrow illuminated rock faces, broken up by vertical fissures.
    flutes = noise(rng, 151, 15)+.48*noise(rng, 458, 42)
    paint(canvas, rgb('f99062' if light else 'b65349'),
          (depth > 0)*np.clip(flutes+.12, 0, 1)*np.exp(-depth.clip(0)*23-46*(X-.54)**2)*.55)
    ridge(canvas, rng, [(0,.77),(.09,.835),(.18,.94),(.31,1.08),(.44,.983),(.49,.911),
                       (.62,.85),(.69,.75),(.77,.715),(.83,.635),(.95,.603),(1,.57)],
          .008, '14263d' if light else '080f21', '4c6176', .13)
    gulls = Image.new('L', (W, H))
    pen = ImageDraw.Draw(gulls)
    for x, y, size, tilt in [(.427,.407,22,.24),(.462,.38,34,-.16),(.51,.416,18,.18),
                             (.494,.445,12,-.14),(.534,.399,15,-.34)]:
        pen.polygon([(x*W+size*u, y*H+size*(v+tilt*u)) for u, v in
                     [(-1,-.38),(-.42,-.31),(0,-.05),(.48,-.29),(1,-.3),(.46,-.15),(0,.17),(-.5,-.17)]], 255)
    paint(canvas, rgb('141c2c'), np.asarray(gulls, dtype='f')/255)
    return canvas


def render(scene, light):
    rng = np.random.default_rng(733)
    canvas = scene(rng, light)
    canvas += rng.normal(0, 2.45, (H, W, 1)).astype('f')
    image = Image.fromarray(canvas.clip(0, 255).astype('uint8'))
    variant = 'day' if light else 'dusk'
    image.save(OUTPUT / f'horizon-{scene.__name__}-{variant}.jpg', quality=95, subsampling=0)


if __name__ == '__main__':
    for light in (False, True):
        render(ascent, light)
        render(beacon, light)
