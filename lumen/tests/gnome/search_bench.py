"""Measure Super and initial panel expansion on a private GNOME display."""
from pathlib import Path
import math
import statistics
import time

from gi.repository import GLib

from keys import Keys
from stock import until


def sample(keyboard, stream, query):
    start = GLib.get_monotonic_time()
    keyboard.tap(keyboard.SUPER)
    frame, _ = until(stream, 'lumen')
    _, bar = until(stream, 'panel')
    assert int(bar[3]) < 100
    time.sleep(.05)
    typing = GLib.get_monotonic_time()
    keyboard.type(query)
    result, panel = until(stream, 'panel')
    assert int(panel[3]) > int(bar[3])
    keyboard.tap(keyboard.SUPER)
    until(stream, 'unfocused')
    time.sleep(.09)
    return (frame - start) / 1000, (result - typing) / 1000


def report(label, values):
    p95 = sorted(values)[math.ceil(.95 * len(values)) - 1]
    print(f'{label} median {statistics.median(values):.2f} ms, p95 {p95:.2f} ms')


if __name__ == '__main__':
    keyboard = Keys()
    try:
        with (Path.home() / 'shell.log').open() as stream:
            until(stream, 'ready')
            keyboard.tap(keyboard.ESC)
            time.sleep(.5)
            samples = {'e': [], 'ed': []}
            for _ in range(64):
                for query, results in samples.items():
                    results.append(sample(keyboard, stream, query))
            report('Super to paint', [x for results in samples.values() for x, _ in results[4:]])
            for query, results in samples.items():
                # Rapid input can expand the panel before the second key is processed.
                report(f'{query} to first expansion', [y for _, y in results[4:]])
    finally:
        keyboard.stop()
