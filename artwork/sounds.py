"""Render original Horizon event sounds. Run with system Python, NumPy and FFmpeg.

Every cue is a small physical model. A mallet excites the resonant modes of
glass, metal bars, wood or strings, noise supplies the contact, and one short
shared room places the family in the same space. Notes come from E flat major.
Good news rises and rings. Problems fall, sit lower and stop sooner.
"""
from pathlib import Path
import subprocess

import numpy as np

RATE = 48000
THEME = Path(__file__).resolve().parents[1] / 'packages/a5os-desktop/usr/share/sounds/A5OS/stereo'

# Mode ratio, gain and relative ring time. Upper modes carry the material
# and vanish early, leaving a clean fundamental.
GLASS = ((1, 1, 1), (2.003, .15, .7), (2.74, .30, .42), (5.21, .19, .2), (8.36, .10, .09))
BAR = ((1, 1, 1), (2, .10, .6), (3.984, .30, .27), (9.61, .13, .07))
WOOD = ((1, 1, 1), (2.43, .48, .52), (4.12, .27, .33), (6.38, .13, .2))
STRING = ((1, 1, 1), (2.001, .52, .8), (3.004, .27, .62), (4.01, .15, .47),
          (5.02, .08, .35), (6.035, .05, .26), (7.06, .025, .2))

NOTES = {'C': -9, 'D': -7, 'Eb': -6, 'F': -4, 'Gb': -3, 'G': -2, 'Ab': -1, 'A': 0, 'Bb': 1}


def note(name):
    """Equal-tempered frequency of a note such as Eb4."""
    return 440 * 2 ** (NOTES[name[:-1]] / 12 + int(name[-1]) - 4)


def strike(pitch, ring, voice=GLASS, contact=.0003, attack=.0015, drop=0.0, split=.7):
    """Strike a resonator. Ring is the e-folding time of its fundamental.

    A longer contact models a softer mallet, which cannot excite high modes.
    Drop is the initial pitch excess. Split is the beat rate in Hz between the
    paired modes of an imperfectly round object, heard as slow shimmer.
    """
    hz = note(pitch) if isinstance(pitch, str) else pitch
    t = np.arange(round(RATE * ring * 7.5)) / RATE
    settle = min(.012, ring / 2)
    warp = t + drop * settle * (1 - np.exp(-t / settle))
    out = np.zeros((len(t), 2))
    for i, (ratio, gain, sustain) in enumerate(voice):
        f = hz * ratio
        if f > 15000:
            continue
        gain *= np.exp(-(f * contact) ** 2) / np.exp(-(hz * contact) ** 2)
        envelope = gain * np.exp(-t / (ring * sustain))
        lean = 0 if i == 0 else .22 * (-1) ** i
        for channel, side in enumerate((-1, 1)):
            beat = 1 - .16 * (1 - np.cos(2 * np.pi * split * (1 + .37 * i) * t + side * .5 * i))
            out[:, channel] += (1 + side * lean) * beat * envelope * np.sin(2 * np.pi * f * warp)
    return out * onset(len(t), attack)[:, None]


def onset(n, seconds):
    ramp = np.clip(np.arange(n) / (seconds * RATE), 0, 1)
    return .5 - .5 * np.cos(np.pi * ramp)


def drop(low, high, ring):
    """A closing air bubble. Its pitch rises as the cavity shrinks."""
    t = np.arange(round(RATE * ring * 7.5)) / RATE
    f = low + (high - low) * (1 - np.exp(-t / (ring * .8)))
    phase = 2 * np.pi * np.cumsum(f) / RATE
    mono = (np.sin(phase) + .13 * np.sin(2 * phase) * np.exp(-t / (ring * .4)))
    mono *= np.exp(-t / ring) * onset(len(t), .003)
    return np.column_stack((mono, mono))


def noise(seconds, centre, octaves, seed, rise=.12, width=.25):
    """Band-limited friction with a fast rise and a curved release."""
    rng = np.random.default_rng(seed)
    n = round(seconds * RATE)
    f = np.maximum(np.fft.rfftfreq(n, 1 / RATE), 1)
    band = np.exp(-.5 * (np.log2(f / centre) / octaves) ** 2)
    middle, sides = (np.fft.irfft(np.fft.rfft(rng.standard_normal(n)) * band, n)
                     for _ in range(2))
    out = np.column_stack((middle + width * sides, middle - width * sides))
    x = np.arange(n) / n
    envelope = np.where(x < rise, np.sin(np.pi * x / (2 * rise)) ** 2,
                        np.cos(np.pi * (x - rise) / (2 * (1 - rise))) ** 3)
    return out / np.max(abs(out)) * envelope[:, None]


def tick(seed, centre=3600):
    """The fingertip-sized contact at the start of a mechanical sound."""
    return noise(.009, centre, .55, seed, .08, .1)


def mix(*layers):
    """Sum (start time, gain, stereo signal) layers."""
    offsets = [round(start * RATE) for start, _, _ in layers]
    out = np.zeros((max(i + len(s) for i, (_, _, s) in zip(offsets, layers)), 2))
    for i, (_, gain, signal) in zip(offsets, layers):
        out[i:i + len(signal)] += gain * signal
    return out


def latch(seed, body=330):
    """A small spring catch: contact, then the housing answers."""
    return mix((0, .34, tick(seed, 4200)), (.001, .7, strike(body, .013, WOOD, .0002, .0008, .3)),
               (.017, .2, tick(seed + 1, 2900)))


def shutter(gap):
    """Two curtains of different mass, with the blades sliding between them."""
    return mix((0, .8, tick(61, 4600)), (0, .5, strike(610, .009, WOOD, .00012, .0006, .4)),
               (.004, .34, noise(gap, 5200, .5, 62, .3)),
               (gap, .95, tick(63, 3100)), (gap + .001, .55, strike(388, .013, WOOD, .00018, .0006, .35)),
               (gap + .008, .3, noise(.045, 2300, .7, 64)))


def crumple():
    """Paper gathers, collapses in uneven folds and lands in the bin."""
    rng = np.random.default_rng(42)
    folds = []
    for i, at in enumerate(np.sort(rng.beta(1.5, 1.9, 46)) * .32):
        size = rng.uniform(.006, .026)
        folds.append((at, rng.uniform(.12, .55) * (1 - at),
                      noise(size, rng.uniform(1700, 5200), .45, 100 + i, .1, .5)))
    return mix(*folds, (0, .3, noise(.36, 1900, .8, 40, .35, .5)),
               (.335, .36, strike(215, .026, WOOD, .0004, .002, .3)),
               (.337, .22, noise(.06, 900, .7, 41)))


def login():
    """An open E flat chord, rolled gently over strings, with glass above."""
    chord = (('Eb3', 0, .78, .62), ('Bb3', .014, .62, .56), ('F4', .03, .40, .50),
             ('G4', .046, .52, .50), ('D5', .066, .24, .42))
    layers = [(at, gain, strike(p, ring, STRING, .0007, .009, 0, .55))
              for p, at, gain, ring in chord]
    # The same harmony breathes in underneath, so the chord blooms after contact.
    layers += [(0, .20 * gain, strike(p, .7, STRING, .0012, .26, 0, .9))
               for p, _, gain, _ in chord]
    layers += [(.10, .15, strike('Bb5', .34, GLASS, .0002, .004)),
               (.19, .10, strike('F6', .27, GLASS, .00016, .004))]
    return mix(*layers)


def events():
    # Levels are the loudest 80 ms after A-weighting, in dBFS. Equal numbers
    # sound about equally loud, whatever the pitch. The last value is room gain.
    soft, hard = .0006, .00016

    # Frequent feedback: short, dry and quiet.
    yield 'audio-volume-change', -31, .05, mix(
        (0, 1, strike(note('G4'), .017, WOOD, .0005, .0015, .28)), (0, .07, tick(11, 2600)))
    yield 'window-attention', -26, .10, mix(
        (0, .72, strike('Bb4', .03, WOOD, .0003, .001, .06)),
        (.105, 1, strike('Bb4', .036, WOOD, .0003, .001, .06)))
    yield 'bell', -25, .14, mix(
        (0, 1, strike('Eb5', .085, BAR, .0002, .0012, .03)),
        (0, .34, strike('Eb4', .03, WOOD, .0004, .0012, .12)))

    # Messages: touched glass, a water drop, and a letter sliding in.
    yield 'message', -24, .20, mix(
        (0, .42, strike('F5', .07, GLASS, .0002)), (.062, 1, strike('Bb5', .16, GLASS, .0002)),
        (.062, .30, strike('Bb4', .10, BAR, soft)))
    yield 'message-new-instant', -25, .16, mix(
        (0, .62, drop(520, 900, .026)), (.078, 1, drop(690, 1290, .036)),
        (.082, .14, strike('Eb6', .09, GLASS, .0002)))
    yield 'message-new-email', -24, .22, mix(
        (0, .30, noise(.15, 2500, .7, 21, .7, .5)),
        (.112, .9, strike('G5', .13, GLASS, .00024)), (.112, .34, strike('G4', .09, BAR, soft)),
        (.205, .62, strike('D6', .17, GLASS, .0002)))

    # Dialogs: a statement, a rising question, a repeated caution, a dead stop.
    yield 'dialog-information', -25, .18, mix(
        (0, 1, strike('G4', .13, BAR, .0004, .002)), (.004, .30, strike('D5', .15, GLASS, .0004)))
    yield 'dialog-question', -25, .18, mix(
        (0, .72, strike('Bb4', .075, BAR, .00035)), (.115, 1, strike('F5', .14, BAR, .00035)),
        (.115, .20, strike('C6', .12, GLASS, .0003)))
    yield 'dialog-warning', -23, .15, mix(*(
        layer for at, gain, ring in ((0, .82, .055), (.15, 1, .13)) for layer in (
            (at, gain, strike('Ab4', ring, BAR, .00025, .0012)),
            (at, .42 * gain, strike('Gb4', ring, GLASS, .0003, .0012)))))
    yield 'dialog-error', -23, .12, mix(
        (0, .8, strike('C4', .062, WOOD, .0002, .003, .08)),
        (0, .62, strike('Gb4', .06, BAR, .0002, .003)), (0, .12, tick(31, 1900)),
        (.1, .8, strike('A3', .085, WOOD, .0002, .003, .06)),
        (.1, .34, strike('Eb4', .06, BAR, .0002, .003)))

    # Battery: two slow steps down, or three quicker ones that end lower.
    yield 'battery-low', -24, .18, mix(
        (0, .85, strike('G4', .11, BAR, .0004, .002)), (.19, 1, strike('Eb4', .17, BAR, .0004, .002)))
    yield 'battery-caution', -22, .15, mix(
        (0, .85, strike('Ab4', .06, BAR, .00025)), (.12, .92, strike('F4', .06, BAR, .00025)),
        (.24, 1, strike('D4', .15, BAR, .00025)), (.24, .30, strike('Ab4', .10, GLASS, .0003)))

    # Hardware: a catch closes before the note, or opens after it.
    yield 'device-added', -25, .14, mix(
        (0, .72, latch(51)), (.045, .62, strike('Eb5', .05, BAR, .00025)),
        (.115, 1, strike('Bb5', .095, BAR, .00025)))
    yield 'device-removed', -26, .14, mix(
        (0, .8, strike('Bb5', .045, BAR, .00025)), (.07, .9, strike('Eb5', .075, BAR, .0003)),
        (.128, .62, latch(53, 270)))
    yield 'power-plug', -24, .20, mix(
        (0, .85, latch(55, 240)), (.03, .75, strike('Eb4', .17, STRING, soft, .022)),
        (.055, .55, strike('Bb4', .19, STRING, soft, .03)), (.085, .28, strike('G5', .17, GLASS, .0003, .02)))
    yield 'power-unplug', -26, .14, mix(
        (0, .8, latch(57, 290)), (.018, .75, strike('Bb4', .06, STRING, soft, .004)),
        (.085, .8, strike('Eb4', .10, STRING, .0008, .006)))
    yield 'network-connectivity-established', -28, .24, mix(
        (0, .6, strike('F6', .05, GLASS, hard, .003)), (.066, 1, strike('G6', .11, GLASS, hard, .003)))
    yield 'network-connectivity-lost', -28, .16, mix(
        (0, .8, strike('G6', .04, GLASS, .0002, .003)), (.08, 1, strike('C6', .07, GLASS, .0003, .003)))

    # Actions with a real-world counterpart.
    yield 'screen-capture', -26, .08, shutter(.046)
    yield 'camera-shutter', -25, .12, mix(
        (0, 1, shutter(.074)), (.135, .34, noise(.07, 2700, .5, 66, .4)),
        (.196, .4, strike(300, .016, WOOD, .0004, .001, .2)))
    yield 'trash-empty', -25, .10, crumple()
    yield 'complete', -23, .24, mix(
        (0, .58, strike('Eb5', .13, GLASS, .00028)), (.082, .70, strike('G5', .15, GLASS, .00025)),
        (.164, 1, strike('Eb6', .24, GLASS, .0002)), (.164, .42, strike('Bb4', .24, STRING, soft, .006)))

    # The session: ready, welcome and goodbye share the login harmony.
    yield 'system-ready', -26, .24, mix(
        (0, .9, strike('Eb4', .24, STRING, .0008, .03)), (.03, .55, strike('Bb4', .24, STRING, .0008, .04)),
        (.09, .22, strike('F5', .22, GLASS, .0004, .012)))
    yield 'desktop-login', -22, .26, login()
    yield 'desktop-logoff', -25, .24, mix(
        (0, .42, strike('F5', .15, GLASS, .0004, .004)), (.10, .62, strike('Bb4', .22, STRING, soft, .008)),
        (.22, .85, strike('Eb4', .28, STRING, .0008, .012)), (.235, .55, strike('Eb3', .30, STRING, .0008, .014)))


def filtered(signal, response):
    """Apply a frequency response, padded so nothing wraps around."""
    n = 2 * len(signal) + RATE
    f = np.fft.rfftfreq(n, 1 / RATE)
    return np.fft.irfft(np.fft.rfft(signal, n, axis=0) * response(f)[:, None], n, axis=0)[:len(signal)]


def room(dry, amount):
    """A small furnished room. High frequencies are absorbed first."""
    rng = np.random.default_rng(9)
    n = round(.32 * RATE)
    t = np.arange(n) / RATE
    tail = np.zeros((n, 2))
    for centre, decay in ((350, .065), (900, .058), (2200, .042), (5000, .024)):
        band = np.fft.rfft(rng.standard_normal((n, 2)), axis=0)
        f = np.maximum(np.fft.rfftfreq(n, 1 / RATE), 1)
        band *= np.exp(-.5 * (np.log2(f / centre) / .6) ** 2)[:, None]
        layer = np.fft.irfft(band, n, axis=0)
        tail += layer / np.std(layer) * np.exp(-t / decay)[:, None]
    # Keep some common signal, so the room survives a mono speaker.
    tail = .8 * tail + .2 * tail[:, ::-1]
    tail *= onset(n, .006)[:, None]
    tail /= np.sqrt(np.sum(tail ** 2, axis=0))
    size = len(dry) + n + round(.007 * RATE)
    wet = np.fft.irfft(np.fft.rfft(dry, 2 * size, axis=0) * np.fft.rfft(tail, 2 * size, axis=0),
                       2 * size, axis=0)[:size]
    out = np.zeros((size, 2))
    out[:len(dry)] = dry
    out[-len(wet) + round(.007 * RATE):] += amount * wet[:size - round(.007 * RATE)]
    return out


def loudness(signal):
    """Loudest 80 ms after A-weighting, in dBFS."""
    def weight(f):
        f = f ** 2
        return 1.2589 * 12194 ** 2 * f ** 2 / (
            (f + 20.6 ** 2) * np.sqrt((f + 107.7 ** 2) * (f + 737.9 ** 2)) * (f + 12194 ** 2))
    window = round(.08 * RATE)
    power = np.pad(np.mean(filtered(signal, weight) ** 2, axis=1), window)
    total = np.concatenate(([0], np.cumsum(power)))
    return 10 * np.log10(np.max(total[window:] - total[:-window]) / window)


def master(dry, level, amount):
    out = filtered(room(dry, amount), lambda f: f ** 2 / (f ** 2 + 70 ** 2))
    out *= 10 ** ((level - loudness(out)) / 20)
    # Leave true headroom for the Vorbis encoder and desktop mixing.
    out *= min(1, 10 ** (-7.5 / 20) / np.max(abs(out)))
    audible = np.flatnonzero(np.max(abs(out), axis=1) > 10 ** (-68 / 20))
    out = out[:min(audible[-1] + 1, round(1.95 * RATE))]
    fade = min(len(out) // 3, round(.5 * RATE))
    out[-fade:] *= (np.cos(np.linspace(0, np.pi / 2, fade)) ** 2)[:, None]
    return np.concatenate((out, np.zeros((round(.012 * RATE), 2))))


def render():
    THEME.mkdir(exist_ok=True, parents=True)
    for name, level, amount, sound in events():
        samples = master(sound, level, amount)
        subprocess.run(['ffmpeg', '-v', 'error', '-y', '-f', 'f32le', '-ar', str(RATE),
                        '-ac', '2', '-i', 'pipe:0', '-bitexact', '-c:a', 'libvorbis',
                        '-q:a', '6', str(THEME / (name + '.oga'))],
                       input=samples.astype('<f4').tobytes(), check=True)
    # Ubuntu callers also use this historical event name for the login sound.
    alias = THEME / 'warty-startup.oga'
    if not alias.is_symlink():
        alias.symlink_to('desktop-login.oga')


if __name__ == '__main__':
    render()
