"""Beacon: a lighthouse on a sea cliff, facing the last of the sun."""
import numpy as np
from PIL import Image, ImageDraw

from .toolkit import (ASPECT, Grove, birds, bloom, clouds, contour, disc, fbm, flood, forest, glitter, glow, lay, mix,
                     paint, ramp, rgb, shore, spec, stamp, stars, step, landscape, variants, waves)

SUN = (.36*ASPECT, .542)
RADIUS = .152
SEA = .7176
LAMP = (.664*ASPECT, .343)
CLIFF = [(0, .930), (.38, .930), (.43, .926), (.50, .938), (.60, .975), (.75, 1.05), (1, 1.16)]
SOUTH = [(0, 1.16), (1, 1.16)]

THEMES = {
    'day': dict(
        sky={0: '5fa0b2', .20: '9ccbc8', .40: 'e3e6cc', .55: 'ffdfaa', .67: 'ffbf90', .8: 'ffa37f'},
        halo=('ffd79a', .52), sun={.39: 'ffa75f', .54: 'ff713f', .69: 'f44b3c'}, spark='ffd9a0',
        cloud=('e6bba6', 'fffaf0', .85),
        far=dict(body='eb9f85', shadow='d98b7b', key='ffdcae', haze='ffc09a', air=.25, light=0.42, mist=(.56, .71, .75)),
        range=dict(body='b77f82', shadow='98687b', key='ffc596', haze='ffb996', air=.15, light=0.48, mist=(.58, .72, .72)),
        mid=dict(body='745f82', shadow='544e70', key='ffa87e', haze='e8a596', air=.04, light=0.36, mist=(.61, .73, .60)),
        coast=dict(body='4b5f7c', shadow='34496a', key='f0987a', haze='b4949a', air=.02, light=0.24, mist=(.64, .74, .45)),
        cliff=dict(body='4a5270', shadow='26344f', key='ffae80', haze='c49a98', air=.0, light=.95, side=-1., edge=(.10, .50),
                   rim=.35, falloff=.55, mist=(.80, 1.02, .16), turf=('2f5058', '5d7a6c')),
        near=dict(body='1d3a4a', shadow='102536', key='d08a6c', haze='4d6072', air=.0, light=0.26, turf=('1b3a47', '2d5257'), bare=1.),
        water=dict(deep={0: '7f97a6', .35: '3f6c80', 1: '17394f'}, spark='ffd39a', ember='f4774e', near=.10, far=.70, fall=.9, gain=.40),
        glint=('fff0c8', .9), trees=('1f3f4c', '112635', 'd98f6c'), mist='ffd9bd', ink='172236', tint='152c40',
        foam=('fff3e2', .70), bird='22283a', red=('ef6a48', '6d2f45'), wall=('fff0d2', '6d6a86'), pane='fff3c4',
        lit=.45, lamp=.45, beam=0., bloom=.10),
    'dusk': dict(
        sky={0: '050d1e', .20: '10304a', .38: '3a4c68', .53: '9c6076', .65: 'f0826c', .8: 'ffb07a'},
        halo=('ff6a48', .55), sun={.39: 'fff0a4', .54: 'ffb05a', .69: 'ff5743'}, spark='ffc27a',
        cloud=('4a3558', 'ff9f7c', .80),
        far=dict(body='b05a6b', shadow='934a62', key='ffab75', haze='ef7f6e', air=.24, light=0.42, mist=(.56, .71, .70)),
        range=dict(body='74405f', shadow='593256', key='ff9669', haze='d96a68', air=.14, light=0.45, mist=(.58, .72, .65)),
        mid=dict(body='3a3052', shadow='252442', key='ee7257', haze='a85566', air=.03, light=0.32, mist=(.61, .73, .55)),
        coast=dict(body='1f2a44', shadow='131c34', key='d0604f', haze='6b4360', air=.02, light=0.22, mist=(.64, .74, .40)),
        cliff=dict(body='20263f', shadow='0d1429', key='f07a58', haze='6b4360', air=.0, light=.80, side=-1., edge=(.10, .50),
                   rim=.35, falloff=.55, mist=(.80, 1.02, .12), turf=('12262f', '2a3a40')),
        near=dict(body='0c1a2a', shadow='060d1a', key='914747', haze='1a1c36', air=.0, light=0.2, turf=('0a1824', '142a34'), bare=1.),
        water=dict(deep={0: '4a4462', .35: '1b2c4a', 1: '071223'}, spark='ff9d5c', ember='f08a50', fire=.72, near=.10, far=.70, fall=.9, gain=.44),
        glint=('ffd08a', .95), trees=('0c1a28', '060d18', 'b0584a'), mist='e58073', ink='070d1a', tint='07111f',
        foam=('e8b0a4', .50), bird='10182a', red=('d2523f', '43203a'), wall=('ffc79c', '34385a'), pane='ffe3a0',
        lit=1., lamp=1., beam=.50, bloom=.16),
}


def geometry(frame):
    flat = [(0, SEA+.003), (1, SEA+.003)]
    names = ('far', 'range', 'mid', 'coast', 'cliff', 'left', 'right', 'cloud', 'wave')
    made = landscape(
        frame, SUN, THEMES, names,
        spec(212, [(0,.52),(.05,.535),(.11,.575),(.18,.62),(.225,.605),(.27,.59),(.31,.615),(.38,.665),(.44,.615),(.49,.58),(.515,.592),
                   (.55,.60),(.69,.57),(.80,.49),(.845,.445),(.87,.46),(1,.55)], [(0,.71),(1,.71)], scale=8, jag=.010, erosion=.16),
        spec(224, [(0,.55),(.08,.575),(.14,.59),(.19,.62),(.31,.70),(.48,.69),(.545,.645),(.63,.59),(.83,.465),(1,.43)],
             [(0,.715),(1,.715)], scale=7, jag=.008, erosion=.15),
        spec(233, [(0,.58),(.08,.615),(.18,.67),(.24,.708),(.29,.7178),(.33,.7178),(.375,.704),(.41,.694),(.44,.699),(.475,.7178),
                   (.51,.7178),(.60,.65),(.8,.56),(1,.51)], flat, scale=6.5, jag=.004, erosion=.14, tilt=.08),
        spec(246, [(0,.61),(.05,.635),(.10,.665),(.15,.70),(.172,.7178),(.19,.73),(.52,.73),(.55,.7178),(.60,.69),(.65,.665),(.88,.592),(1,.5)],
             flat, scale=6, jag=.003, erosion=.13, tilt=.05),
        spec(258, [(0,1.),(.372,.945),(.384,.921),(.398,.914),(.413,.886),(.430,.878),(.447,.850),(.470,.846),(.492,.812),(.522,.792),(.536,.752),(.552,.728),
                   (.566,.712),(.574,.655),(.584,.622),(.606,.592),(.618,.556),(.636,.541),(.66,.536),(.71,.537),(.75,.556),(.83,.576),
                   (.91,.514),(1,.46)],
             CLIFF, depth=.62, tilt=.22, scale=8.5, octaves=7, erosion=.13, cliff=.92, strata=.0055, spur=.5, meander=4.2, tight=170,
             rough=.005, summit=.35),
        spec(271, [(0,.765),(.04,.79),(.09,.840),(.135,.892),(.18,.948),(.215,1.0),(.25,1.17),(1,1.2)],
             SOUTH, depth=.5, tilt=.14, scale=6, erosion=.055, gamma=.8, rough=.005),
        spec(283, [(0,1.2),(.44,1.17),(.50,1.02),(.56,.975),(.63,.925),(.69,.870),(.745,.815),(.785,.775),(.83,.742),(.89,.700),(.95,.655),(1,.625)],
             SOUTH, depth=.6, tilt=.16, scale=6, erosion=.055, gamma=.8, rough=.005),
        spec(SUN, 613, make=clouds, cover=.42, centre=.7, bank=[
            (.24, .30, .34, .010, .5), (.18, .445, .42, .012, .6), (.92, .47, .26, .008, .45),
            (1.52, .385, .30, .010, .5), (.62, .585, .20, .006, .5), (1.30, .19, .30, .009, .3)]),
        spec(SEA, 760, make=waves, calm=1.25))
    unit = frame.h
    return dict(made, wood=Grove(6, [unit*s for s in (.0042, .006, .0085, .012, .017, .024, .034, .048, .068, .095)],
                                            slim=(.15, .25)))


def tint(code, alpha=255):
    return tuple(int(255*c) for c in rgb(code))+(alpha,)


def station(frame, theme):
    """Tower and keeper's cottage, in 4K pixels around the lantern centre."""
    over = 8
    s = frame.h/2160*over
    left, top, wide, tall = -170, -110, 470, 580
    y, x = np.mgrid[0:int(tall*s), 0:int(wide*s)].astype('f')
    y, x = (y+.5)/s+top, (x+.5)/s+left
    t = np.clip((y-46)/384, 0, 1)
    r = 30+18*t+4*step(.88, 1, t)
    u = np.clip(x/r, -1, 1)
    # A white and red tower, rounded from full sun into cool shadow.
    band = np.floor((y-46)/64).astype(int) % 2 == 1
    sunlit = step(.62, -.80, u)[..., None]
    wall = mix(rgb(theme['wall'][1]), rgb(theme['wall'][0]), sunlit)
    coat = mix(rgb(theme['red'][1]), rgb(theme['red'][0]), sunlit)
    band = band | (y > 366)
    tower = np.where(band[..., None], coat, wall)
    tower = tower*(1-.16*step(.55, 1, u)-.10*step(-.86, -1, u))[..., None]
    course = np.abs(y % 8-.4) < .5
    joint = np.abs((u*5.2+.5*(np.floor(y/8) % 2)) % 1-.05) < .035
    tower = tower*(1-.055*(course | joint)-.05*fbm(x*.09, y*.05, 31, 4))[..., None]
    # The gallery throws a soft shadow over the first courses.
    tower = tower*(1-.45*step(74, 46, y))[..., None]
    mask = (np.abs(x) < r) & (y > 44) & (y < 440)
    art = Image.fromarray((np.dstack([tower.clip(0, 1), mask])*255).astype('uint8'), 'RGBA')
    pen = ImageDraw.Draw(art)

    def p(*points):
        return [((a-left)*s, (b-top)*s) for a, b in points]

    def line(a, b, c, d, w, colour):
        # Rails and glazing bars never fall below nine tenths of an output pixel.
        pen.line(p((a, b), (c, d)), colour, max(7, round(w*s)))

    dusk = theme['lamp'] == 1
    ink, pane, warm = tint(theme['ink']), tint(theme['pane']), tint(theme['wall'][0])
    glass = pane if dusk else tint('32405a')
    red, deep = tint(theme['red'][0]), tint(theme['red'][1])
    for i, b in enumerate((78, 142, 206, 270, 334)):
        a = 3+(i % 2)*6
        pen.rectangle(p((a-1.6, b-1.6), (a+8.6, b+17.6)), ink)
        pen.rectangle(p((a, b), (a+7, b+16)), glass)
        line(a+3.5, b, a+3.5, b+16, 1, ink)
        line(a, b+8, a+7, b+8, 1, ink)
        line(a-2.5, b+18.5, a+9.5, b+18.5, 1.6, warm)
    pen.pieslice(p((-11, 380), (15, 408)), 180, 360, ink)
    pen.rectangle(p((-11, 394), (15, 438)), ink)
    pen.rectangle(p((-8, 396), (12, 438)), deep)
    # Gallery: corbels, deck, balusters and handrails.
    pen.polygon(p((-52, 32), (52, 32), (34, 50), (-34, 50)), ink)
    pen.polygon(p((-52, 32), (-20, 32), (-16, 50), (-34, 50)), deep)
    line(-55, 31, 55, 31, 4, ink)
    line(-55, 29.4, -4, 29.4, 1.1, warm)
    for a in np.linspace(-54, 54, 15):
        line(a, 9, a, 31, 1.1, ink)
    for b in (9, 16, 23):
        line(-54, b, 54, b, 1.2 if b > 9 else 2, ink)
    # Lantern: glowing glass behind astragals, then the cupola and vane.
    pen.rectangle(p((-29, -30), (29, 18)), pane)
    pen.ellipse(p((-10, -20), (10, 10)), tint('fffef0'))
    for a in (-29, -15, 0, 15, 29):
        line(a, -31, a, 18, 2.2 if abs(a) == 29 else 1.2, ink)
    for b in (-14, 2):
        line(-29, b, 29, b, 1.1, ink)
    pen.rectangle(p((-31, 15), (31, 30)), ink)
    pen.rectangle(p((-31, 17), (-12, 28)), red)
    pen.polygon(p((-38, -31), (-30, -44), (-17, -56), (0, -63), (17, -56), (30, -44), (38, -31)), deep)
    pen.polygon(p((-38, -31), (-30, -44), (-17, -56), (0, -63), (-5, -48), (-9, -31)), red)
    line(-39, -31, 39, -31, 3.2, ink)
    pen.ellipse(p((-5.5, -72), (5.5, -61)), ink)
    line(0, -100, 0, -66, 1.8, ink)
    line(-11, -88, 11, -88, 1.4, ink)
    pen.polygon(p((-11, -91.5), (-17, -88), (-11, -84.5)), ink)
    # Cottage: sunlit gable, shaded long wall, slate roof and a lean-to.
    dim, base = tint(theme['wall'][1]), 438
    pen.polygon(p((66, base), (66, 353), (98, 318), (130, 353), (130, base)), warm)
    pen.polygon(p((130, base), (130, 353), (212, 353), (212, base)), dim)
    pen.polygon(p((212, base), (212, 378), (244, 392), (244, base)), dim)
    pen.polygon(p((208, 370), (249, 388), (249, 393), (208, 376)), ink)
    pen.rectangle(p((184, 288), (199, 326)), dim)
    pen.rectangle(p((184, 288), (189, 322)), warm)
    pen.rectangle(p((181, 284), (202, 290)), ink)
    pen.polygon(p((98, 306), (192, 306), (224, 355), (136, 355)), deep)
    for q in np.arange(1, 7)/7:
        line(98+38*q, 306+49*q, 192+32*q, 306+49*q, .8, ink)
    line(98, 306, 193, 306, 2.2, red)
    pen.polygon(p((98, 304), (57, 352), (62, 357), (98, 315), (134, 358), (140, 354)), ink)
    line(98, 304, 57, 352, 1.4, red)
    for a, b, w, h in ((78, 372, 13, 18), (103, 372, 13, 18), (143, 374, 14, 18), (188, 374, 14, 18), (222, 402, 11, 12)):
        pen.rectangle(p((a-1.8, b-1.8), (a+w+1.8, b+h+1.8)), ink)
        pen.rectangle(p((a, b), (a+w, b+h)), glass)
        line(a+w/2, b, a+w/2, b+h, 1.1, ink)
        line(a, b+h/2, a+w, b+h/2, 1.1, ink)
    pen.rectangle(p((165, 372), (181, base)), ink)
    pen.rectangle(p((167, 374), (179, base)), red)
    # A low rail follows the cliff edge west of the tower.
    for a in np.arange(-96, -50, 15):
        line(a, 424-.02*(a+52), a, 440, 1.8, ink)
    line(-99, 426, -50, 425, 1.1, ink)
    line(-99, 432, -50, 431, 1.1, ink)
    line(-99, 425.2, -50, 424.2, .6, warm)
    return art, over, (-left/wide, -top/tall)


def beam(canvas, frame, strength):
    """The rotating beam, scattered by thin sea haze."""
    x, y = frame.x-LAMP[0], frame.y-LAMP[1]
    haze = .80+.35*fbm(frame.x*2.2, frame.y*5, 990, 5)
    for heading, power, reach in ((-1, 1., .95), (1, .55, .55)):
        along = np.maximum(heading*x, 0)
        across = np.abs(y+along*.030*heading)
        cone = np.exp(-(across/(.0055+along*.066))**2.6)
        shaft = cone*step(0, .02, along)*np.exp(-along/reach)*(.55+.45*np.exp(-along*5))
        glow(canvas, rgb('ffdca0'), shaft*haze*strength*power)


def skerry(canvas, frame, theme, x, y, w, h, seed):
    """One weathered rock awash near the point, with its reflection."""
    x *= ASPECT
    rows = slice(int((y-h*1.7)*frame.h), int((y+h*1.4)*frame.h))
    cols = slice(int(frame.column(x-w*1.4)), int(frame.column(x+w*1.4)))
    fx, fy = frame.x[:, cols], frame.y[rows]
    xx, yy = np.broadcast_arrays((fx-x)/w, (y-fy)/h)
    grit = fbm(fx*90, fy*70, seed, 4, .6)
    top = (1-np.abs(xx+.12)**1.6)*(.85+.42*fbm(fx*70, 0*fx+.37, seed+9, 4))
    look, spot = theme['cliff'], canvas[rows, cols]
    body = mix(rgb(look['shadow']), rgb(look['key']), (step(.35, -.55, xx+grit*.55)*.62*step(0, .3, yy))[..., None])
    under = np.clip((top+yy)*h*frame.h, 0, 1)*(yy < 0)
    paint(spot, rgb(theme['tint']), under*.62*np.clip(.72+.55*fbm(fx*16, fy*330, seed+5, 3), 0, 1))
    paint(spot, body, np.clip((top-yy)*h*frame.h, 0, 1)*(yy >= 0))
    foam = np.exp(-(yy*h/.0011)**2)*step(1.3, .85, np.abs(xx))*(.55+.6*grit)
    paint(spot, rgb(theme['foam'][0]), foam*theme['foam'][1])


def sailboat(canvas, frame, x, y, size, theme):
    over, s = 8, size*frame.h*8
    art = Image.new('RGBA', (int(s*1.4), int(s*2.2)))
    pen = ImageDraw.Draw(art)
    ox, oy = .7*s, 1.15*s
    for sign, alpha in ((-1, 95), (1, 255)):
        def p(*points):
            return [(ox+a*s, oy-sign*b*s) for a, b in points]
        ink = tint(theme['ink'], alpha)
        pen.polygon(p((.03, .12), (.03, 1.02), (.15, .62), (.40, .14)), tint(theme['wall'][1], alpha))
        pen.polygon(p((-.02, .14), (.0, .94), (-.16, .52), (-.36, .13)), tint(theme['wall'][0], alpha))
        pen.line(p((.012, 0), (.012, 1.06)), ink, max(1, int(.018*s)))
        pen.polygon(p((-.42, .10), (.48, .10), (.36, 0), (-.30, 0)), ink)
    stamp(canvas, art, x*ASPECT, y, over=over, anchor=(.5, 1.15/2.2))


def grass(canvas, frame, theme):
    """Turf laps over the foundations."""
    rng, s = np.random.default_rng(12), frame.h/2160*8
    art = Image.new('RGBA', (int(480*s), int(40*s)))
    pen, look = ImageDraw.Draw(art), theme['cliff']
    for _ in range(1500):
        a, b = rng.uniform(108, 436), rng.uniform(18, 34)
        reach, lean = rng.uniform(4, 12), rng.normal(2, 2.5)
        c = mix(rgb(look['turf'][0]), rgb(look['turf'][1]), rng.random()*.8)
        c = mix(c, rgb(look['key']), rng.random()**3*.6)
        pen.line((a*s, b*s, (a+lean)*s, (b-reach)*s), tuple(int(255*v) for v in c)+(255,), max(1, int(.9*s)))
    stamp(canvas, art, LAMP[0]+38/2160, LAMP[1]+441/2160, over=8, anchor=(.5, .62))


def surf(canvas, frame, theme):
    """Broken white water where the swell meets the rock."""
    off = frame.y-contour(frame, CLIFF)[None]-.0030*fbm(frame.x*17, 0*frame.x+.3, 55, 4)
    lace = fbm(frame.x*30, frame.y*150, 57, 5, .6)
    foam = np.exp(-((off+.0005)/.0021)**2)*(.75+.5*lace)
    foam = foam+.55*step(.10, .5, lace)*step(.024, .002, off)*(off > 0)
    paint(canvas, rgb(theme['foam'][0]), foam*theme['foam'][1]*step(.375, .392, frame.x/ASPECT)*(off > -.006))


def render(frame, geo, theme):
    canvas = ramp(frame.y, theme['sky']).repeat(frame.w, 1).copy()
    sun, d = disc(frame, SUN, RADIUS)
    if theme['lamp'] == 1:
        stars(canvas, frame, 16, 640, .44)
    colour, amount = theme['halo']
    glow(canvas, rgb(colour), amount*np.exp(-(d/.34)**1.5)*step(-.12, .34, frame.y))
    dens, lit = geo['cloud']
    dark, bright, opacity = theme['cloud']
    near = np.exp(-(d/.75)**2)
    tone = mix(rgb(dark), rgb(bright), np.clip(lit*.75+near*.35, 0, 1)[..., None])
    calm = step(-.05, .28, frame.y)*.8+.2
    paint(canvas, tone, dens*opacity*calm*(.45+.55*near))
    paint(canvas, ramp(frame.y, theme['sun']), sun*(1-dens*.35))
    glow(canvas, rgb(theme['spark']), np.exp(-np.maximum(d-RADIUS, 0)*26)*(1-sun)*.16)
    hot = sun*(.7+.3*step(.69, .39, frame.y))

    for name in ('far', 'range', 'mid', 'coast'):
        lay(canvas, geo[name]['layers'][theme['name']], hot)
        veil = step(.63, .71, frame.y+.022*fbm(frame.x*2.6, frame.y*9, 900, 6))*np.exp(-1.0*(frame.x-SUN[0])**2)
        paint(canvas, rgb(theme['mist']), veil*.26)
    flood(canvas, hot, frame, geo['wave'], SEA, dict(theme['water'], squash=1.15, swing=.080, sway=.34))
    glitter(canvas, frame, geo['wave'], SEA, SUN[0], theme['glint'][0], .040, .30, theme['glint'][1], .15, .8)
    sailboat(canvas, frame, .267, .765, .034, theme)

    if theme['beam']:
        beam(canvas, frame, theme['beam'])
    shore(canvas, frame, geo['wave'], geo['cliff']['layers'][theme['name']], CLIFF, theme['tint'], .94, .045)
    surf(canvas, frame, theme)
    for i, rock in enumerate([(.352, .938, .017, .020), (.336, .946, .008, .008), (.365, .957, .011, .010),
                              (.318, .925, .006, .005), (.300, .934, .0035, .003), (.452, .955, .009, .010)]):
        skerry(canvas, frame, theme, *rock, 140+i*20)

    art, over, anchor = station(frame, theme)
    stamp(canvas, art, *LAMP, over=over, anchor=anchor)
    grass(canvas, frame, theme)
    d = np.hypot(frame.x-LAMP[0], frame.y-LAMP[1]+.002)
    glow(canvas, rgb('ffb650'), theme['lamp']*(.62*np.exp(-d/.030)+.16*np.exp(-d/.10)))
    glow(canvas, rgb('fff4cf'), theme['lit']*np.exp(-(d/.0095)**2))
    if theme['lamp'] == 1:
        for a, b in ((97, 381), (173, 383)):
            e = np.hypot(frame.x-LAMP[0]-a/2160, frame.y-LAMP[1]-b/2160)
            glow(canvas, rgb('ffb04e'), .30*np.exp(-e/.013))
        glow(canvas, rgb('ff9d48'), .20*np.exp(-((frame.x-LAMP[0]-.045)/.05)**2-((frame.y-.549)/.007)**2))

    # Wind-shaped spruces hold the lower corners and leave the sea open.
    edge = lambda g: lambda r, c, x: .04+.96*step(.55, .98, g['t'][r, c])*step(.02, .30, np.abs(x-.5)-.12)
    lay(canvas, forest(frame, geo, 'left', theme, 300, (.030, .060), 3, edge, .6, SUN))
    lay(canvas, forest(frame, geo, 'right', theme, 640, (.028, .060), 4, edge, .6, SUN))
    birds(canvas, frame, [(.427,.407,.0098,.20),(.462,.38,.0150,-.14),(.51,.416,.0080,.16),(.494,.445,.0056,-.14),
                          (.534,.399,.0068,-.26)], theme['bird'])
    bloom(canvas, theme['bloom'])
    return canvas


def run(frame, output):
    geo = geometry(frame)
    return variants(frame, output, 'horizon-beacon', lambda theme: render(frame, geo, theme), THEMES)
