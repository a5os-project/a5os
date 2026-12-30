"""Ascent: a launch climbing from a quiet coastal range into the evening."""
import numpy as np
from PIL import Image, ImageDraw

from .toolkit import (ASPECT, Grove, TAU, bloom, clouds, disc, fbm, flood, forest, glitter, glow, lay, mix,
                     paint, puffs, ramp, rgb, shore, spec, stamp, stars, step, landscape, variants, waves)

PAD = .5*ASPECT          # the vehicle's axis: exactly half the canvas width
SUN = (PAD, .497)
RADIUS = .184
SEA = .7176
ENGINE = .284
LEFT = [(0, .868), (.10, .846), (.18, .822), (.245, .796), (.262, .790), (1, .790)]
RIGHT = [(0, .790), (.752, .790), (.79, .797), (.88, .822), (1, .856)]

THEMES = {
    'day': dict(
        sky={0: '4f90b0', .17: '92bfc8', .34: 'f6e6c8', .50: 'ffd49e', .64: 'ffb186', .8: 'ff9a7a'},
        halo=('ffd79a', .50), sun={.31: 'ffa861', .50: 'ff703f', .69: 'f24540'}, spark='ffd9a0',
        cloud=('e9b9a4', 'fffaf0', .85),
        far=dict(body='e79d84', shadow='d58877', key='ffdcae', haze='ffbf98', air=.25, light=0.42, mist=(.54, .70, .75)),
        range=dict(body='b27c80', shadow='946579', key='ffc596', haze='ffb996', air=.15, light=0.48, mist=(.56, .72, .75)),
        mid=dict(body='6f5a7e', shadow='504a6b', key='ffa87e', haze='eba493', air=.04, light=0.36, mist=(.60, .73, .65)),
        coast=dict(body='46476a', shadow='30365a', key='f0987a', haze='d98f85', air=.02, light=0.3, mist=(.67, .73, .35)),
        fore=dict(body='33506a', shadow='213a54', key='e2957a', haze='9a8792', air=.0, light=0.18, mist=(.66, .80, .25)),
        near=dict(body='1b3447', shadow='0f2234', key='d08a6c', haze='4d6072', air=.0, light=0.16),
        water=dict(deep={0: '8d90a4', .35: '46687f', 1: '17334e'}, spark='ffd39a', ember='f4774e', near=.10, far=.78, fall=.8, gain=.36),
        glint=('fff0c8', .85), trees=('1f3a4c', '122636', 'd98f6c'), mist='ffd6bb', ink='14202f', tint='14293d',
        smoke={0: '96658a', .25: 'c08591', .5: 'eeb39d', .75: 'ffdfb8', 1: 'fff8e4'}, lamp=.6, bloom=.10),
    'dusk': dict(
        sky={0: '060b20', .18: '1b1c42', .36: '56325f', .50: 'b8495f', .64: 'f77f60', .8: 'ffb072'},
        halo=('ff5f3c', .60), sun={.31: 'fff0a4', .50: 'ffb05a', .69: 'ff5743'}, spark='ffc27a',
        cloud=('5b2f58', 'ff9a70', .80),
        far=dict(body='ad5167', shadow='90415d', key='ffab75', haze='ee7566', air=.24, light=0.42, mist=(.54, .70, .72)),
        range=dict(body='743a60', shadow='592d53', key='ff9669', haze='dc6464', air=.14, light=0.45, mist=(.56, .72, .68)),
        mid=dict(body='3a294f', shadow='251d40', key='ee7257', haze='b05062', air=.03, light=0.32, mist=(.60, .73, .58)),
        coast=dict(body='1f1a38', shadow='14122b', key='d0604f', haze='84405a', air=.02, light=0.3, mist=(.67, .73, .30)),
        fore=dict(body='171d3a', shadow='0d1229', key='b9564e', haze='4a3352', air=.0, light=0.18, mist=(.66, .80, .25)),
        near=dict(body='0c1428', shadow='060b1a', key='914747', haze='1a1c36', air=.0, light=0.14),
        water=dict(deep={0: '55395c', .35: '1f2248', 1: '070c20'}, spark='ff9d5c', ember='f08a50', fire=.72, near=.10, far=.78, fall=.8, gain=.42),
        glint=('ffd08a', .95), trees=('0d1529', '070c1b', 'b0584a'), mist='e87a6e', ink='080b19', tint='080d1e',
        smoke={0: '4c2c55', .25: '833f62', .5: 'cd6a65', .75: 'ffad78', 1: 'ffe9bd'}, lamp=1., bloom=.16),
}


def column(t):
    """Centre and radius of the exhaust column, t from nozzle to ground."""
    wind = -.016*t**2.2 + .0042*np.sin(t*9.5+.4)*t + .0016*np.sin(t*24)*t
    return PAD+wind, .0050 + .0245*t**1.25


def plume(frame):
    """Turbulent smoke: large volumes carrying two generations of billows."""
    rng = np.random.default_rng(88)
    trail, bank = [], []

    def grow(out, x, y, z, r, count, small):
        out.append((x, y, z, r, x, y, z, r))
        for _ in range(count):
            a, lift = rng.uniform(0, TAU), rng.uniform(.05, .95)
            flat = np.sqrt(1-lift*lift)
            q = r*rng.uniform(.26, .46)
            cx, cy, cz = x+flat*np.cos(a)*r*.86, y+flat*np.sin(a)*r*.86, z+lift*r*.80
            out.append((cx, cy, cz, q, x, y, z, r))
            for _ in range(small):
                a2, l2 = rng.uniform(0, TAU), rng.uniform(.1, .95)
                f2 = np.sqrt(1-l2*l2)
                out.append((cx+f2*np.cos(a2)*q*.85, cy+f2*np.sin(a2)*q*.85, cz+l2*q*.8, q*rng.uniform(.25, .46), x, y, z, r))
    t = .085
    while t < 1:
        x, r = column(t)
        y = ENGINE+t*(.712-ENGINE)
        grow(trail, x+rng.normal(0, .16)*r, y, rng.normal(0, .15)*r, r*rng.uniform(.82, 1.12), 15, 5)
        t += r*.62/(.712-ENGINE)
    # The bank rolls outward along the ground, highest beside the column.
    for _ in range(96):
        u = rng.normal(-.01, .42)
        if abs(u) > .90:
            continue
        reach = .205
        r = .046*np.exp(-1.5*u*u)*rng.uniform(.50, 1.08)+.004
        ceiling = .083*np.exp(-2.6*u*u)
        y = .7165-rng.uniform(.15, 1)*ceiling*(1-.35*rng.random())
        grow(bank, PAD-.012+u*reach, min(y, .7165-r*.3), (y-.68)*.9+rng.normal(0, .008), r, 24, 5)
    return (puffs(frame, trail, 61, (PAD-.10, .29, PAD+.10, .76)),
            puffs(frame, bank, 63, (PAD-.30, .56, PAD+.30, .73)))


def geometry(frame):
    flat = [(0, SEA+.003), (1, SEA+.003)]
    names = ('far', 'range', 'mid', 'coast', 'fore', 'left', 'right', 'cloud', 'wave', 'plume')
    made = landscape(
        frame, SUN, THEMES, names,
        spec(112, [(0,.48),(.05,.50),(.13,.55),(.165,.53),(.19,.522),(.23,.555),(.36,.64),(.45,.69),(.62,.66),(.68,.575),(.72,.56),
                   (.775,.50),(.815,.462),(.835,.458),(.87,.49),(.92,.515),(1,.55)], [(0,.71),(1,.71)], scale=8, jag=.010, erosion=.16),
        spec(124, [(0,.5),(.12,.59),(.165,.565),(.2,.558),(.235,.59),(.28,.65),(.40,.70),(.60,.705),(.69,.65),(.76,.59),(.80,.565),(.84,.54),(.90,.525),(1,.49)],
             [(0,.715),(1,.715)], scale=7, jag=.008, erosion=.15),
        spec(133, [(0,.54),(.14,.66),(.20,.665),(.26,.632),(.30,.648),(.36,.70),(.62,.705),(.68,.675),(.745,.625),(.80,.632),(.84,.605),(.90,.545),(.96,.505),(1,.51)],
             flat, scale=6.5, jag=.007, erosion=.15),
        spec(146, [(0,.63),(.2,.688),(.32,.706),(.45,.711),(.55,.710),(.63,.711),(.74,.698),(.84,.675),(1,.60)],
             flat, scale=9, tilt=.03, erosion=.08),
        spec(158, [(0,.485),(.06,.535),(.13,.60),(.2,.672),(.29,.712),(.35,.7175),(.36,.725),(.725,.725),(.74,.7175),(.83,.688),(.92,.625),(1,.56)],
             flat, scale=5.4, tilt=.05),
        spec(171, [(0,.615),(.06,.665),(.12,.724),(.19,.757),(.235,.779),(.262,.795),(1,.80)], LEFT, depth=.5, tilt=.10, scale=5, gamma=.8, erosion=.09),
        spec(183, [(0,.80),(.752,.794),(.775,.781),(.83,.762),(.89,.730),(1,.655)], RIGHT, depth=.5, tilt=.10, scale=5, gamma=.8, erosion=.09),
        spec(SUN, 512, make=clouds, cover=.62, bank=[
            (.22, .27, .34, .010, .5), (.26, .415, .44, .013, .6), (.66, .515, .24, .008, .5),
            (1.42, .405, .30, .010, .55), (1.68, .475, .26, .008, .5), (1.50, .20, .30, .009, .3)]),
        spec(SEA, 730, make=waves),
        spec(make=plume))
    unit = frame.h
    return dict(made, wood=Grove(5, [unit*s for s in (.0042, .006, .0085, .012, .017, .024, .034, .048, .068)]))


def ship(frame, light):
    """The two-stage vehicle, lit by the low sun on its left flank."""
    over = 8
    s = frame.h/2160*over          # one design unit is a 4K pixel
    w, h = int(76*s), int(250*s)
    y, x = np.mgrid[0:h, 0:w].astype('f')
    y, x = (y+.5)/s, (x+.5)/s-38
    r = 10.2*np.sqrt(np.clip(1-np.clip(1-(y-4)/44, 0, 1)**2.1, 0, 1))
    r = np.where(y < 4, 0, r)
    u = np.clip(x/np.maximum(r, .01), -1, 1)
    steel = ramp(u, {-1: 'ffb673', -.9: 'fff2cf', -.68: 'f3d9c2', -.42: 'fffbef', -.18: 'c9c0c6', .12: '7f839a',
                     .45: '4a506b', .72: '2b3049', .9: '4f5672', 1: '20243a'})
    steel = steel*(1+.05*np.sin(y*1.9)*np.sin(y*.37))[..., None]
    seams = (y % 9.2 < .5)
    steel = np.where(seams[..., None], steel*.74, steel)
    stage = y < 103
    edge = -.02-.38*step(26, 6, y)
    tiles = stage & (u > edge)
    pattern = .86+.14*(((x*1.3).astype(int)+(y*1.3).astype(int)) % 2)
    dark = mix(rgb('2a3046'), rgb('0c0f1e'), step(-.05, .8, u)[..., None])*pattern[..., None]
    steel = np.where(tiles[..., None], dark, steel)
    ring = (y > 103) & (y < 109)
    steel = np.where(ring[..., None], np.where((np.abs(u*9 % 1.6) < .7)[..., None], steel*.25, steel*.9), steel)
    skirt = y > 231
    steel = np.where(skirt[..., None], steel*mix(1, .45, step(231, 246, y))[..., None], steel)
    # Exhaust glare warms the lowest barrel sections.
    steel = mix(steel, rgb('ffb166'), (.55*step(205, 247, y)*(.4+.6*(1-np.abs(u))))[..., None])
    if not light:
        steel = steel*np.array([1, .91, .90], 'f')
    mask = (np.abs(x) < r) & (y > 4) & (y < 247)
    art = np.dstack([steel.clip(0, 1), mask]).astype('f')
    image = Image.fromarray((art*255).astype('uint8'), 'RGBA')
    pen = ImageDraw.Draw(image)

    def p(*points):
        return [((a+38)*s, b*s) for a, b in points]
    lit, dim, ink, rim = (208, 190, 190, 255), (47, 52, 74, 255), (13, 16, 30, 255), (255, 226, 178, 255)
    for sign, face in ((-1, lit), (1, dim)):
        pen.polygon(p((sign*8.6, 24), (sign*16.5, 36), (sign*16.5, 43), (sign*9.8, 46)), ink)
        pen.polygon(p((sign*9.6, 27), (sign*15.4, 36.5), (sign*15.2, 41), (sign*10, 43.5)), face)
        pen.polygon(p((sign*9.4, 66), (sign*20.5, 84), (sign*20.5, 101), (sign*9.8, 103)), ink)
        pen.polygon(p((sign*10.4, 70), (sign*19.2, 85), (sign*19.2, 98.5), (sign*10.4, 100.5)), face)
        for a, b, c, d in ((8.6, 24, 16.5, 36), (9.4, 66, 20.5, 84)):
            pen.line(p((sign*a, b), (sign*c, d)), rim if sign < 0 else (120, 118, 140, 255), max(1, int(.9*s)))
        # Grid fins, with open lattice, below the interstage.
        for row in np.linspace(114, 119, 4):
            pen.line(p((sign*10, row), (sign*19.5, row)), ink if sign > 0 else (92, 78, 92, 255), max(1, int(.7*s)))
        for col in np.linspace(11, 19.5, 6):
            pen.line(p((sign*col, 113.6), (sign*col, 119.4)), ink if sign > 0 else (92, 78, 92, 255), max(1, int(.7*s)))
        pen.rectangle([*p((min(sign*10, sign*12.2), 205))[0], *p((max(sign*10, sign*12.2), 242))[0]], ink if sign > 0 else (160, 132, 128, 255))
    for a in (-5.6, 3.4):
        pen.line(p((a, 122), (a, 228)), (30, 34, 54, 255), max(1, int(1.1*s)))
        pen.line(p((a-.9, 122), (a-.9, 228)), (236, 214, 200, 255) if a < 0 else (110, 112, 134, 255), max(1, int(.5*s)))
    for row in (121, 160, 199, 229):
        pen.line(p((-10.2, row), (10.2, row)), (24, 27, 46, 255), max(1, int(.8*s)))
    for a in (-7, -3.5, 0, 3.5, 7):
        pen.polygon(p((a-1.1, 245), (a+1.1, 245), (a+1.7, 249.5), (a-1.7, 249.5)), (52, 38, 48, 255))
    return image, over


def smoke(canvas, frame, cloud, theme, fire, body=1.):
    n = cloud['normal']
    x, y = frame.x, frame.y
    # Light wraps in from the west and above; the lee side falls to violet.
    n = n/np.maximum(np.linalg.norm(n, axis=-1, keepdims=True), 1e-4)
    value = .35 + .33*-n[..., 1] - .32*n[..., 0] + .22*cloud['folds'] + .12*step(.6, .1, n[..., 2])
    value = value - .16*np.clip((x-PAD)/.12, -1, 1)*step(.60, .66, y)
    value = value + fire + .035*fbm(x*70, y*70, 620, 3)
    value = value - .30*step(.655, .722, y)
    colour = ramp(np.clip(value, 0, 1), theme['smoke'])
    paint(canvas, colour, cloud['alpha']*body)


def flame(canvas, frame, hot):
    x, y = frame.x-PAD, frame.y-ENGINE
    t = np.clip(y/(.712-ENGINE), 0, 1)
    d = np.hypot(x, y*.8)
    glow(canvas, rgb('ff7a34'), .62*np.exp(-d/.032)+.20*np.exp(-d/.11))
    width = .0046+.0040*np.sqrt(np.clip(y/.10, 0, 1))
    width = width*(1+.05*np.sin(y*900)*np.exp(-y*30))
    inside = np.abs(x)/width
    on = step(-.001, .0008, y)
    fade = np.exp(-(np.maximum(y, 0)/.075)**2)
    sheath = step(1.28, .74, inside)*fade*on
    paint(canvas, rgb('ff9a3e'), sheath*.95)
    core = step(1.0, .25, inside+np.maximum(y, 0)*7)*on
    paint(canvas, rgb('fff3cf'), core)
    beads = np.exp(-(np.abs((y+.001) % .0098-.0049)/.0019)**2)*step(.9, .1, inside*1.4)*np.exp(-y*34)*on
    paint(canvas, rgb('ffffff'), beads)
    hot[:] = np.maximum(hot, np.clip(sheath+core, 0, 1))


def spaceport(canvas, frame, theme):
    """Tower, masts, tanks and shoreline lights, about 90 pixels tall at 4K."""
    over, s = 8, frame.h/2160*8
    art = Image.new('RGBA', (int(1500*s), int(130*s)))
    pen = ImageDraw.Draw(art)
    ink = tuple(int(255*c) for c in mix(rgb(theme['ink']), rgb(theme['coast']['shadow']), .45))+(255,)
    rim = tuple(int(255*c) for c in rgb(theme['coast']['key']))+(255,)

    def line(a, b, c, d, width=1., colour=ink):
        pen.line((a*s, (120-b)*s, c*s, (120-d)*s), colour, max(5, round(width*s)))

    def box(a, b, c, d, colour=ink):
        pen.rectangle((a*s, (120-d)*s, c*s, (120-b)*s), colour)

    def tower(x, height, wide):
        for a in (x, x+wide):
            line(a, 0, a, height, 1.5)
        for i in range(int(height/wide)+1):
            b, c = i*wide, min(height, (i+1)*wide)
            line(x, b, x+wide, c, .8)
            line(x+wide, b, x, c, .8)
            line(x, b, x+wide, b, .9)
        line(x, 0, x, height, .5, rim)
    tower(1012, 104, 9)
    line(1016, 104, 1016, 118, .9)
    box(985, 70, 1014, 73)
    box(988, 48, 1014, 50)
    line(988, 73, 1014, 86, .8)
    for x, height in ((925, 82), (1092, 82), (1148, 64)):
        line(x-3, 0, x, height, .9)
        line(x+3, 0, x, height, .9)
        line(x, height, x, height+12, .6)
        for b in range(6, height, 9):
            line(x-3*(1-b/height), b, x+3*(1-b/height), b, .5)
    for x, r in ((1190, 9), (1214, 9), (1238, 9), (380, 7), (400, 7)):
        pen.ellipse(((x-r)*s, (120-2*r-3)*s, (x+r)*s, 117*s), ink)
        pen.arc(((x-r)*s, (120-2*r-3)*s, (x+r)*s, 117*s), 190, 290, rim, max(1, int(.8*s)))
        line(x-r*.6, 0, x-r*.6, 8, 1)
        line(x+r*.6, 0, x+r*.6, 8, 1)
    for a, b, height in ((280, 350, 24), (300, 330, 34), (1270, 1330, 19), (1342, 1372, 27), (440, 520, 12), (1390, 1450, 10)):
        box(a, 0, b, height)
        line(a, height, b, height, .7, rim)
        line(a, 0, a, height, .7, rim)
        for c in np.arange(a+9, b-3, 9):            # cladding and roof plant
            line(c, 2, c, height-3, .4, rim[:3]+(70,))
        box(a+(b-a)*.62, height, a+(b-a)*.76, height+4)
        line(a+(b-a)*.2, height, a+(b-a)*.2, height+9, .6)
    rng = np.random.default_rng(9)
    for _ in range(120):
        x = rng.uniform(150, 1480)
        b = rng.uniform(1, 9)
        amber = (255, int(rng.uniform(176, 232)), int(rng.uniform(100, 178)), int(130+125*theme['lamp']*rng.random()))
        box(x, b, x+rng.uniform(.8, 1.7), b+1.3, amber)
    red = (255, 74, 56, 255)
    for x, b in ((1016, 118), (925, 94), (1092, 94), (1148, 76)):
        pen.ellipse(((x-1.5)*s, (118.5-b)*s, (x+1.5)*s, (121.5-b)*s), red)
    stamp(canvas, art, PAD, SEA+.0006, over=over, anchor=(935/1500, 120/130))
    for x, b in ((1016, 118), (925, 94), (1092, 94), (1148, 76)):
        d = np.hypot(frame.x-(PAD+(x-935)/2160), frame.y-(SEA-b/2160))
        glow(canvas, rgb('ff4b38'), .5*theme['lamp']*np.exp(-(d/.0032)**2))


def watchers(canvas, frame, theme, bank):
    """Two people and a telescope on the right-hand spit."""
    over, s = 8, frame.h/2160*8
    art = Image.new('RGBA', (int(90*s), int(50*s)))
    pen = ImageDraw.Draw(art)
    ink = tuple(int(255*c) for c in rgb(theme['ink'])*.8)+(255,)
    rim = tuple(int(255*c) for c in rgb(theme['near']['key']))+(255,)
    for x, tall in ((16, 25), (27, 22)):
        pen.polygon([(a*s, (46-b*tall)*s) for a, b in ((x-3, 0), (x-3.4, .5), (x-3.2, .80), (x+3.2, .80), (x+3.4, .5), (x+3, 0), (x+.7, 0), (x, .4), (x-.7, 0))], ink)
        pen.ellipse(((x-2.2)*s, (46-tall*1.04)*s, (x+2.2)*s, (46-tall*.84)*s), ink)
        pen.line([((x-3.3)*s, (46-.78*tall)*s), ((x-3.2)*s, (46-.4*tall)*s)], rim, max(1, int(.7*s)))
    for foot in (43, 49, 55):
        pen.line((49*s, 32*s, foot*s, 46*s), ink, max(1, int(1.0*s)))
    pen.line((55*s, 34*s, 40*s, 22*s), ink, max(1, int(3.2*s)))
    pen.line((53*s, 31.4*s, 40*s, 21*s), rim, max(1, int(.6*s)))
    # Seat the group on the crest below the nearer figure.
    x = .786*ASPECT
    column = bank['alpha'][:, int(frame.column(x-29/2160))]
    ground = (bank['y']+int(np.argmax(column > .5))+1.5)/frame.h
    stamp(canvas, art, x, ground, over=over, anchor=(.5, .92))


def render(frame, geo, theme):
    canvas = ramp(frame.y, theme['sky']).repeat(frame.w, 1).copy()
    sun, d = disc(frame, SUN, RADIUS)
    if theme['lamp'] == 1:
        stars(canvas, frame, 16, 640, .42)
    colour, amount = theme['halo']
    glow(canvas, rgb(colour), amount*np.exp(-(d/.38)**1.5)*step(-.12, .34, frame.y))
    dens, light = geo['cloud']
    dark, bright, opacity = theme['cloud']
    near = np.exp(-(d/.75)**2)
    tone = mix(rgb(dark), rgb(bright), np.clip(light*.75+near*.35, 0, 1)[..., None])
    calm = step(-.05, .28, frame.y)*.8+.2
    paint(canvas, tone, dens*opacity*calm*(.45+.55*near))
    paint(canvas, ramp(frame.y, theme['sun']), sun*(1-dens*.35))
    glow(canvas, rgb(theme['spark']), np.exp(-np.maximum(d-RADIUS, 0)*26)*(1-sun)*.16)
    hot = sun*(.7+.3*step(.69, .32, frame.y))

    for name in ('far', 'range', 'mid'):
        lay(canvas, geo[name]['layers'][theme['name']], hot)
        veil = step(.62, .70, frame.y+.022*fbm(frame.x*2.6, frame.y*9, 900, 6))*np.exp(-1.2*(frame.x-SUN[0])**2)
        paint(canvas, rgb(theme['mist']), veil*.30)

    flame(canvas, frame, hot)
    trail, bank = geo['plume']
    t = np.clip((frame.y-ENGINE)/(.712-ENGINE), 0, 1)
    smoke(canvas, frame, trail, theme, .62*np.exp(-t*6.5), step(.06, .15, t))
    axis = np.exp(-((frame.x-PAD+.012)/.040)**2)*step(.62, .70, frame.y)
    smoke(canvas, frame, bank, theme, .26*axis)
    hot *= 1-np.maximum(trail['alpha']*step(.06, .15, t), bank['alpha'])
    hot += .34*bank['alpha']*axis
    # Fire stays visible through the youngest smoke.
    young = np.exp(-((frame.x-PAD)/.0062)**2)*step(.05, .09, t)*step(.30, .08, t)
    glow(canvas, rgb('ffc873'), young*.75)
    art, over = ship(frame, theme['lamp'] != 1)
    stamp(canvas, art, PAD, ENGINE+.0006, over=over, anchor=(.5, 247/250))

    lay(canvas, geo['coast']['layers'][theme['name']], hot)
    spaceport(canvas, frame, theme)
    lay(canvas, forest(frame, geo, 'fore', theme, 5200, (.0070, .0130), 2,
                       lambda g: lambda r, c, x: .15+.85*step(.2, .8, g['ny'][r, c])*step(1.1, .4, g['t'][r, c]), .45, SUN), hot)

    flood(canvas, hot, frame, geo['wave'], SEA, dict(theme['water'], squash=1.28, swing=.075, sway=.34))
    glitter(canvas, frame, geo['wave'], SEA, PAD, theme['glint'][0], .034, .24, theme['glint'][1], .20)
    veil = step(.70, .79, frame.y)*step(.88, .79, frame.y)*(.6+.5*fbm(frame.x*3, frame.y*16, 470, 5))
    paint(canvas, rgb(theme['fore']['haze']), veil*.36*step(.16, .5, np.abs(frame.x/ASPECT-.52)))
    edge = lambda g: lambda r, c, x: .06+.94*step(.40, .95, g['t'][r, c])*step(.0, .16, np.abs(x-.507)-.250)
    shore(canvas, frame, geo['wave'], forest(frame, geo, 'left', theme, 900, (.024, .046), 3, edge, .55, SUN), LEFT, theme['tint'])
    shore(canvas, frame, geo['wave'], forest(frame, geo, 'right', theme, 760, (.024, .046), 4, edge, .55, SUN), RIGHT, theme['tint'])
    watchers(canvas, frame, theme, geo['right']['layers'][theme['name']])
    bloom(canvas, theme['bloom'])
    return canvas


def run(frame, output):
    geo = geometry(frame)
    return variants(frame, output, 'horizon-ascent', lambda theme: render(frame, geo, theme), THEMES)
