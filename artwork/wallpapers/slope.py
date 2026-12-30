"""Oversized crops of the A5 mark as broad sheets with soft shadows."""
import numpy as np

from .mark import TALL, bevel, cover, distance, soft_cast
from .toolkit import ASPECT, mix, paint, ramp, rgb, step

def crop(frame, centre, unit):
    """Both letters around a centre on the stage, unit being one step of the mark."""
    return tuple(distance(frame, name, centre, unit*TALL) for name in ('a', 'five'))


def wash(frame, colours, angle):
    """A soft gradient across the stage, along an angle in degrees."""
    t = np.radians(angle)
    along = (frame.x-ASPECT/2)*np.cos(t)+(frame.y-.5)*np.sin(t)
    reach = abs(np.cos(t))*.8+abs(np.sin(t))*.5
    return ramp(along/reach, dict(zip((-1, 0, 1), colours.split())))


def lay_sheet(frame, canvas, d, colour, deep, strength, lamp, lift, rim=.5, light='ffffff'):
    solid = cover(frame, d)
    shadow = soft_cast(frame, solid, lamp, lift)
    canvas = mix(canvas, rgb(deep), (strength*shadow*(1-solid))[..., None])
    nx, ny, edge = bevel(d, .0024)
    lit = np.clip(-(nx*np.cos(lamp)+ny*np.sin(lamp))*edge, 0, 1)
    return mix(canvas, mix(colour, rgb(light), (lit*rim)[..., None]), solid[..., None])


def ground(frame, colours, angle=60):
    return np.broadcast_to(wash(frame, colours, angle), (frame.h, frame.w, 3)).astype('f').copy()


def cobalt(frame, dark):
    canvas = ground(frame, '060a1a 0c1533 142457' if dark else 'f2f6fd dfe9fa c5d7f5')
    looks = ('2f4f9c 1e3576 111d47', 'a6cfff 4f8dff 2647d6') if dark else ('ffffff f1f6ff d5e3fb', '6d9dff 2f66f5 1a3fc9')
    for d, colours, angle in zip(crop(frame, (1.0, .625), 1.42/14), looks, (80, 65)):
        canvas = lay_sheet(frame, canvas, d, wash(frame, colours, angle), '02040c' if dark else '3f568f',
                           .66 if dark else .34, np.radians(125), .10, .35 if dark else .8)
    return canvas


def veil(frame, dark):
    """Translucent letters that overlap and mix like tinted glass."""
    canvas = ground(frame, '071318 0a2029 0f3340' if dark else 'f3faf8 e4f3f0 cfe8e6')
    unit, lamp = .098, np.radians(120)
    a, five = crop(frame, (1.0, .60), unit)[0], crop(frame, (.74, .635), unit)[1]
    sheets_ = (a, '1f7f8f 14606f 0c4250' if dark else '9ee6dc 6cd0cc 43b3ba', .82), (five, '7f6bff 5a45d8 37268f' if dark else 'c3b2ff 9f8af5 7a62e0', .74)
    for d, colours, strength in sheets_:
        solid = cover(frame, d)
        shadow = soft_cast(frame, solid, lamp, .07)
        canvas = mix(canvas, canvas*rgb('0a1524' if dark else '5a7fa0'), (shadow*(1-solid)*(.62 if dark else .40))[..., None])
        tint = wash(frame, colours, 75)
        glass = 1-(1-canvas)*(1-tint*.86) if dark else canvas*mix(rgb('ffffff'), tint, .92)
        nx, ny, edge = bevel(d, .003)
        lit = np.clip(-(nx*np.cos(lamp)+ny*np.sin(lamp))*edge, 0, 1)
        canvas = mix(canvas, mix(glass, rgb('ffffff'), (lit*(.40 if dark else .75))[..., None]), (solid*strength)[..., None])
    return canvas


def terrace(frame, dark):
    """Every letter steps down through a stack of coloured sheets."""
    unit, lamp = .100, np.radians(125)
    letters = crop(frame, (1.0, .575), unit)
    tones = ('0a0b24 171a4e 2b2a86 5438b8 9a4fd8 e878d8 ffc2e4' if dark else 'f8f9ff e8ecff ced8ff afbeff 909eff 7879f2 5648d2').split()
    canvas = ground(frame, f'{tones[0]} {tones[0]} {tones[1]}')
    d = np.minimum(*letters)
    for i, tone in enumerate(tones[1:]):
        grow = unit*(1.55-.52*i)
        canvas = lay_sheet(frame, canvas, d-grow, mix(rgb(tone), rgb(tone)*.90, step(0, 1, frame.y+.2*frame.x)[..., None]),
                           '02020a' if dark else '4a4f96', .58 if dark else .30, lamp, .030, .30 if dark else .7)
    return canvas


def inlay(frame, dark):
    """The letters are cut away, with a bright sky far below."""
    unit, lamp = .1014, np.radians(125)
    d = np.minimum(*crop(frame, (1.0, .625), unit))
    top = ground(frame, '1b1c22 14151a 0e0f13' if dark else 'ffffff f6f6f8 ebecf0')
    x, y = frame.x, frame.y
    under = np.broadcast_to(wash(frame, '1246c8 3f7dff 7de0ff' if dark else '4a8cff 7cc4ff c9f3ff', 35), top.shape).astype('f').copy()
    for px, py, r, tone in ((.35, .85, .5, 'b45cff' if dark else 'c7a5ff'), (1.55, .2, .5, '19e0c0' if dark else '9af5dc'), (1.25, .95, .4, 'ff6ec7' if dark else 'ffb8e6')):
        paint(under, rgb(tone), .85*np.exp(-((x-px)**2+(y-py)**2)/(r*r)))
    solid = cover(frame, -d)
    shadow = soft_cast(frame, solid, lamp, .11)
    under = mix(under, under*rgb('0c1030' if dark else '4b5f9c'), (shadow*(.88 if dark else .62))[..., None])
    nx, ny, edge = bevel(-d, .0024)
    lit = np.clip(-(nx*np.cos(lamp)+ny*np.sin(lamp))*edge, 0, 1)
    return mix(under, mix(top, rgb('ffffff'), (lit*(.30 if dark else .9))[..., None]), solid[..., None])


SCENES = dict(cobalt=cobalt, terrace=terrace, inlay=inlay, veil=veil)
