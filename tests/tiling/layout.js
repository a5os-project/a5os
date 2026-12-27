import {fit, frame, layout, nearest, rotate, snap, split, FULL} from
    '../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/layout.js';

function equal(actual, expected) {
    if (JSON.stringify(actual) !== JSON.stringify(expected))
        throw new Error(`Got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
}

const area = {x: -1601, y: 48, width: 1601, height: 953};
const [left, right] = split(FULL, 0);
const [top, bottom] = split(FULL, 1);
equal(rotate(left, right), [top, bottom]);
equal(rotate(bottom, top), [right, left]);
equal(rotate(left, split(right, 1)[0]), null);
equal(layout(3, false), [left, ...split(right, 1)]);
equal(layout(0, false), []);
equal(fit({x: 400, y: -20, width: 500, height: 250}, area),
    {x: -500, y: 48, width: 500, height: 250});

for (const gap of [0, 1, 12, 47, 48]) {
    const [a, b] = [left, right].map(c => frame(c, area, gap));
    equal(a.x, area.x + gap);
    equal(b.x - a.x - a.width, gap);
    equal(b.x + b.width, -gap);
    equal(a.height, area.height - 2 * gap);
    for (const columns of [true, false]) {
        for (let n = 1; n <= 12; n++) {
            const cells = layout(n, columns);
            equal(cells.length, n);
            const frames = cells.map(c => frame(c, area, gap));
            for (const [i, r] of frames.entries()) {
                equal(r.width > 0 && r.height > 0, true);
                for (const s of frames.slice(i + 1)) {
                    equal(r.x + r.width + gap <= s.x || s.x + s.width + gap <= r.x ||
                        r.y + r.height + gap <= s.y || s.y + s.height + gap <= r.y, true);
                }
            }
        }
    }
}

equal(snap(-800, 200, area, () => { throw new Error('Unnecessary window scan'); }), null);
equal(snap(-800, 0, area, () => []).cell, FULL);
equal(snap(-800, 1000, area, () => []).cell, bottom);
equal(snap(-1601, 48, area, () => []).cell, [0, 0, .5, .5]);
equal(snap(-1, 1000, area, () => [[0, 0, .65, 1], [.65, 0, 1, .4]]).cell, [.65, .4, 1, 1]);
equal(snap(-1601, 400, area, () => [[.4, 0, 1, 1]]).cell, [0, 0, .4, 1]);
const origin = frame(left, area, 12);
const aligned = frame(right, area, 12);
const diagonal = {...aligned, x: -900, y: 1100};
equal(nearest(origin, [['diagonal', diagonal], ['aligned', aligned]], 'right'), 'aligned');
equal(nearest(origin, [['aligned', aligned]], 'left'), null);
print('Tiling geometry passed for offset monitors, odd gaps, layouts, snapping and focus.');
