"""Horizon: a glacial peak before the sun, mirrored in a still mountain lake."""
import numpy as np
from PIL import Image, ImageDraw

from .toolkit import (ASPECT, Grove, birds, bloom, clouds, disc, fbm, flood, forest, glitter, glow, lay, mix,
                     paint, ramp, reflect, rgb, scatter, shore, spec, stamp, stars, step, landscape, variants, waves)

SUN = (.608*ASPECT, .403)
RADIUS = .162
SEA = .727
LEFT = [(0, .905), (.10, .885), (.22, .856), (.32, .832), (.385, .816), (.40, .815), (1, .815)]
RIGHT = [(0, .815), (.665, .815), (.69, .818), (.76, .838), (.86, .872), (1, .915)]
FLAT = [(0, SEA+.002), (1, SEA+.002)]

THEMES = {
    'day': dict(
        sky={0: '6ba3b8', .16: 'a9c8c6', .32: 'f4e3c6', .47: 'ffdba6', .62: 'ffb98a', .8: 'ff9f7c'},
        halo=('ffd79a', .55), sun={.24: 'ffa75f', .40: 'ff713f', .57: 'f44b3c'}, spark='ffd9a0',
        cloud=('e9b9a4', 'fffaf0', .85),
        far=dict(body='e9a58c', shadow='d98b7e', key='ffe0b0', haze='ffc79c', air=.30, light=0.42, mist=(.47, .64, .85)),
        range=dict(body='b98287', shadow='9c6a7c', key='ffcf9f', haze='ffc49c', air=.18, light=0.48, mist=(.50, .68, .82)),
        peak=dict(body='77608a', shadow='54486f', key='ffb780', haze='f8bd9e', air=.02, light=0.82, mist=(.52, .72, .80),
                  snow=('9f8fb4', 'ead9dc', .60, 'ffe9d2'), side=-.9, edge=(.06, .46), rim=.5, gather=.8),
        mid=dict(body='5d5579', shadow='3f4163', key='f5a37c', haze='e9ac99', air=.04, light=0.36, mist=(.58, .755, .62)),
        low=dict(body='3f5470', shadow='2a3b57', key='e8987a', haze='c99a98', air=.03, light=0.22, mist=(.62, .775, .46)),
        fore=dict(body='27475c', shadow='173147', key='d98f74', haze='8f8590', air=.0, light=0.16, mist=(.66, .80, .30)),
        near=dict(body='1b3447', shadow='0f2234', key='c9856a', haze='4d6072', air=.0, light=0.16),
        water=dict(deep={0: '7d8ea0', .35: '3f6177', 1: '16304a'}, spark='ffd39a', ember='f4774e', near=.08, far=.62, fall=1., gain=.34),
        glint=('fff0c8', .85), trees=('1f3a4c', '122636', 'd98f6c'), mist='ffdcc0', bird='2a2c42', tint='14293d',
        lamp=.55, bloom=.10),
    'dusk': dict(
        sky={0: '070b20', .16: '191a3c', .32: '51315a', .46: 'b34b5d', .60: 'f58462', .8: 'ffb277'},
        halo=('ff5f3c', .62), sun={.24: 'fff0a4', .40: 'ffb25c', .57: 'ff5f43'}, spark='ffc27a',
        cloud=('5b2f58', 'ff9a70', .80),
        far=dict(body='b4586a', shadow='96465f', key='ffb37a', haze='f27d68', air=.28, light=0.42, mist=(.47, .64, .80)),
        range=dict(body='7c3d61', shadow='5f2f55', key='ff9d6c', haze='e46c66', air=.18, light=0.45, mist=(.50, .68, .72)),
        peak=dict(body='3d2b52', shadow='241c3d', key='ff8a57', haze='c85a64', air=.02, light=0.78, mist=(.53, .73, .66),
                  snow=('54406f', 'a87a96', .60, 'ffb58c'), side=-.9, edge=(.06, .46), rim=.6, gather=.8),
        mid=dict(body='30234a', shadow='1b1735', key='e36a55', haze='9c4760', air=.03, light=0.32, mist=(.59, .76, .55)),
        low=dict(body='1d1f3d', shadow='11132b', key='c95a52', haze='6d3a58', air=.02, light=0.2, mist=(.62, .78, .42)),
        fore=dict(body='121a33', shadow='0a1024', key='b0504c', haze='43304f', air=.0, light=0.15, mist=(.66, .80, .28)),
        near=dict(body='0c1428', shadow='060b1a', key='8d4444', haze='1a1c36', air=.0, light=0.14),
        water=dict(deep={0: '4a3355', .35: '1b1f42', 1: '070c1f'}, spark='ff9d5c', ember='f08a50', fire=.72, near=.08, far=.62, fall=1., gain=.42),
        glint=('ffd08a', .90), trees=('0d1529', '070c1b', 'b0584a'), mist='e87a6e', bird='171529', tint='080d1e',
        lamp=1., bloom=.16),
}


def geometry(frame):
    names = ('far', 'range', 'peak', 'mid', 'low', 'fore', 'left', 'right', 'cloud', 'wave')
    made = landscape(
        frame, SUN, THEMES, names,
        spec(11, [(0,.41),(.06,.455),(.2,.52),(.265,.475),(.30,.448),(.335,.48),(.38,.49),(.51,.55),
                                    (.64,.45),(.7,.5),(.86,.38),(1,.46)], [(0,.70),(1,.70)], scale=9, jag=.011, erosion=.15),
        spec(23, [(0,.35),(.12,.48),(.26,.55),(.33,.535),(.39,.495),(.44,.535),(.49,.585),(.59,.555),
                                    (.7,.51),(.84,.40),(.955,.335),(1,.35)], [(0,.72),(1,.72)], scale=7.5, jag=.009, erosion=.15),
        spec(58, [(0,.5),(.1,.55),(.17,.51),(.22,.485),(.27,.52),(.32,.555),(.41,.605),(.475,.565),
                                    (.52,.525),(.553,.484),(.574,.436),(.590,.412),(.603,.404),(.616,.366),(.628,.337),(.637,.348),
                                    (.650,.392),(.664,.420),(.682,.456),(.71,.49),(.765,.56),(.83,.52),(.9,.40),(1,.335)],
                        [(0,.735),(1,.735)], depth=.8, tilt=.13, scale=5.2, octaves=7, erosion=.17, spur=.5,
                        gamma=1.05, meander=3.1, jag=.004, summit=.22, tight=110),
        spec(31, [(0,.39),(.12,.46),(.27,.575),(.37,.60),(.47,.665),(.58,.69),(.65,.64),(.72,.58),(.9,.49),(1,.40)],
                        [(0,.745),(1,.745)], scale=6.4, jag=.010),
        spec(47, [(0,.405),(.1,.48),(.21,.57),(.34,.645),(.42,.695),(.52,.72),(.62,.70),(.77,.595),(1,.42)],
                        FLAT, scale=5.8, jag=.006, tilt=.06),
        spec(65, [(0,.487),(.14,.6),(.28,.692),(.345,.708),(.382,.727),(.40,.75),(.64,.75),(.67,.724),(.72,.70),(.81,.645),(1,.515)],
                        FLAT, scale=5, tilt=.05),
        spec(74, [(0,.60),(.06,.65),(.12,.707),(.19,.742),(.238,.758),(.30,.785),(.35,.800),(.392,.815),(.41,.84),(1,.84)],
                        LEFT, depth=.5, tilt=.10, scale=5, gamma=.8, erosion=.09),
        spec(86, [(0,.84),(.66,.84),(.685,.817),(.72,.803),(.77,.785),(.82,.740),(.92,.685),(1,.60)],
                        RIGHT, depth=.5, tilt=.10, scale=5, gamma=.8, erosion=.09),
        spec(SUN, 311, make=clouds, cover=.30, bank=[
            (.30, .335, .42, .012, .55), (1.62, .285, .36, .014, .6), (1.42, .455, .30, .008, .55),
            (.74, .463, .22, .007, .5), (.12, .175, .30, .010, .35)]),
        spec(SEA, 700, make=waves))
    unit = frame.h
    return dict(made, wood=Grove(5, [unit*s for s in (.0042, .006, .0085, .012, .017, .024, .034, .048, .068, .095, .13)]))


def cabin(canvas, frame, x, y, size, theme):
    """A lakeside hut, with one lit window, a chimney and a jetty."""
    s = size*frame.h*8
    dark, body, warm = (tuple(int(255*c) for c in rgb(t))+(255,) for t in
                        (theme['trees'][1], theme['near']['body'], theme['near']['key']))
    art = Image.new('RGBA', (int(s*4), int(s*2)))
    pen = ImageDraw.Draw(art)
    ox, oy = s*1.1, s*1.6

    def p(*points):
        return [(ox+u*s, oy-v*s) for u, v in points]
    pen.polygon(p((0, 0), (0, .46), (.33, .80), (.66, .46), (.66, 0)), body)
    pen.polygon(p((.66, 0), (.66, .46), (1.55, .46), (1.55, 0)), dark)
    pen.polygon(p((.33, .86), (.30, .80), (-.10, .40), (-.03, .37), (.33, .74), (.70, .37), (1.66, .37), (1.32, .86)), dark)
    pen.line(p((.33, .86), (1.32, .86)), warm, max(1, int(s*.022)))
    pen.polygon(p((1.02, .78), (1.02, 1.04), (1.15, 1.04), (1.15, .78)), dark)
    window = tuple(int(c) for c in (255, 214, 138, 255))
    pen.polygon(p((.22, .16), (.22, .42), (.45, .42), (.45, .16)), window)
    pen.line(p((.335, .16), (.335, .42)), dark, max(1, int(s*.03)))
    pen.line(p((.22, .29), (.45, .29)), dark, max(1, int(s*.03)))
    pen.polygon(p((.86, .16), (.86, .34), (1.08, .34), (1.08, .16)), window)
    pen.polygon(p((-.05, 0), (-.05, .035), (2.75, -.09), (2.75, -.13)), dark)
    for post in (1.8, 2.1, 2.4, 2.7):
        pen.line(p((post, .06), (post, -.24)), dark, max(1, int(s*.035)))
    stamp(canvas, art, x*ASPECT, y, over=8, anchor=(1.1/4, .8))
    d = np.hypot(frame.x-(x*ASPECT+size*.34), frame.y-(y-size*.29))
    glow(canvas, rgb('ffb45c'), theme['lamp']*(.75*np.exp(-(d/size/.35)**2)+.34*np.exp(-d/size/.8)))


def canoe(canvas, frame, x, y, size, theme):
    s = size*frame.h*8
    art = Image.new('RGBA', (int(s*2.4), int(s*1.2)))
    pen = ImageDraw.Draw(art)
    ink = tuple(int(255*c) for c in rgb(theme['trees'][1])*.9)+(255,)
    warm = tuple(int(255*c) for c in rgb(theme['glint'][0]))+(255,)
    cx, cy = art.width/2, art.height*.72
    hull = [(-1, -.13), (-.9, -.02), (-.55, .10), (.55, .10), (.9, -.02), (1, -.13), (.8, -.045), (-.8, -.045)]
    pen.polygon([(cx+u*s, cy+v*s) for u, v in hull], ink)
    pen.polygon([(cx+u*s, cy+v*s) for u, v in [(-.30, 0), (-.27, -.30), (-.21, -.40), (-.10, -.40), (-.04, -.26), (-.02, 0)]], ink)
    pen.ellipse((cx-.23*s, cy-.56*s, cx-.08*s, cy-.39*s), ink)
    pen.line((cx+.12*s, cy-.38*s, cx-.12*s, cy+.13*s), ink, max(1, int(s*.035)))
    pen.line((cx-.8*s, cy-.055*s, cx+.8*s, cy-.055*s), warm, max(1, int(s*.02)))
    mirrored = art.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
    faded = Image.fromarray((np.asarray(mirrored)*np.array([1, 1, 1, .55])).astype('uint8'), 'RGBA')
    stamp(canvas, faded, x*ASPECT, y+size*.13, over=8, anchor=(.5, .30))
    stamp(canvas, art, x*ASPECT, y, over=8, anchor=(.5, .72))


def render(frame, geo, theme):
    canvas = ramp(frame.y, theme['sky']).repeat(frame.w, 1).copy()
    sun, d = disc(frame, SUN, RADIUS)
    if theme['lamp'] == 1:
        stars(canvas, frame, 42, 620, .40)
    colour, amount = theme['halo']
    glow(canvas, rgb(colour), amount*np.exp(-(d/.36)**1.5)*step(-.12, .34, frame.y))
    dens, light = geo['cloud']
    dark, bright, opacity = theme['cloud']
    near = np.exp(-(d/.75)**2)
    tone = mix(rgb(dark), rgb(bright), np.clip(light*.75+near*.35, 0, 1)[..., None])
    calm = step(-.05, .28, frame.y)*.8 + .2
    paint(canvas, tone, dens*opacity*calm*(.45+.55*near))
    paint(canvas, ramp(frame.y, theme['sun']), sun*(1-dens*.35))
    ring = np.exp(-np.maximum(d-RADIUS, 0)*26)*(1-sun)
    glow(canvas, rgb(theme['spark']), ring*.16)
    hot = sun*(.7+.3*step(.57, .25, frame.y))

    for name in ('far', 'range', 'peak', 'mid'):
        lay(canvas, geo[name]['layers'][theme['name']], hot)
        if name in ('range', 'peak'):
            # Valley fog lies between the ranges, with torn upper edges.
            level, power = (.60, .55) if name == 'range' else (.675, .62)
            veil = step(level-.05, level+.04, frame.y+.030*fbm(frame.x*2.6, frame.y*9, 400+int(level*100), 6))
            veil *= step(.80, level+.02, frame.y)*np.exp(-1.5*(frame.x-SUN[0]+.1)**2)
            paint(canvas, rgb(theme['mist']), veil*power)
    lay(canvas, forest(frame, geo, 'low', theme, 5200, (.0052, .0085), 1,
                       lambda g: lambda r, c, x: step(.15, .6, g['ny'][r, c])*step(1, .5, g['t'][r, c])*.9+.12, .35, SUN), hot)
    lay(canvas, forest(frame, geo, 'fore', theme, 5200, (.0085, .0155), 2,
                       lambda g: lambda r, c, x: .25+.75*step(.2, .7, g['ny'][r, c]), .45, SUN), hot)
    veil = np.exp(-((frame.y-SEA+.006)/.011)**2)*(.55+.45*fbm(frame.x*5, frame.y*30, 440, 4))
    paint(canvas, rgb(theme['mist']), veil*.42*np.exp(-2.2*(frame.x-SUN[0]+.1)**2))

    flood(canvas, hot, frame, geo['wave'], SEA, dict(theme['water'], squash=1.18, swing=.026))
    glitter(canvas, frame, geo['wave'], SEA, SUN[0]-.06, theme['glint'][0], .055, .28, theme['glint'][1], .13)

    # Two wooded banks frame the water and keep the desktop margins quiet.
    edge = lambda g: lambda r, c, x: .35+.65*step(.3, .9, g['t'][r, c])
    veil = step(.70, .80, frame.y)*step(.90, .80, frame.y)*(.6+.5*fbm(frame.x*3, frame.y*16, 470, 5))
    paint(canvas, rgb(theme['fore']['haze']), veil*.42*step(.10, .45, np.abs(frame.x/ASPECT-.53)))
    left = forest(frame, geo, 'left', theme, 1100, (.030, .058), 3, edge, .55, SUN)
    right = forest(frame, geo, 'right', theme, 950, (.030, .058), 4, edge, .55, SUN)
    shore(canvas, frame, geo['wave'], left, LEFT, theme['tint'])
    shore(canvas, frame, geo['wave'], right, RIGHT, theme['tint'])
    cabin(canvas, frame, .345, .826, .024, theme)
    lamp = reflect(np.exp(-((frame.x-.345*ASPECT-.008)/.005)**2-((frame.y-.819)/.006)**2).astype('f'),
                   frame, geo['wave'], .832, .35, .03)
    glow(canvas[geo['wave']['lo']:], rgb('ffb45c'), lamp*1.1*theme['lamp']*step(.832, .836, frame.y[geo['wave']['lo']:]))
    canoe(canvas, frame, .492, .853, .0105, theme)
    birds(canvas, frame, [(.369,.371,.0092,.17),(.395,.343,.0135,-.14),(.419,.373,.0068,.26),(.44,.323,.0084,.1),
                          (.458,.343,.0055,-.18)], theme['bird'])
    bloom(canvas, theme['bloom'])
    return canvas


def run(frame, output):
    geo = geometry(frame)
    return variants(frame, output, 'horizon', lambda theme: render(frame, geo, theme), THEMES)
