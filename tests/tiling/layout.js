import Tiling from 'gi://A5Tiling?version=1.0';
import {detach, disjoint, fit, frame, insert, layout, nearest, preset, remove, resize,
    resizeEdge, snap, split, FULL} from
    '../../packages/a5os-desktop/usr/share/gnome-shell/extensions/tiling@a5os/layout.js';

function equal(actual, expected) {
    if (JSON.stringify(actual) !== JSON.stringify(expected))
        throw new Error(`Got ${JSON.stringify(actual)}, expected ${JSON.stringify(expected)}`);
}

// Exercise the typelib's array lengths and malformed-input handling directly.
equal(Tiling.frame([0, 0, 1, 1], 12), null);
equal(Tiling.split([0, 0, 1], true, false), []);
equal(Tiling.resize([], 0, 100, 800), []);
equal(Tiling.layout(0xffffffff, true, false), []);
equal(Tiling.nearest([], 0), -1);
equal(Tiling.preset(0xffffffff, 2), []);
equal(Tiling.preset(3, 7), []);
equal(Tiling.disjoint([0, 0, 1]), false);
equal(Tiling.insert([0], 1600, 900), []);
equal(Tiling.remove([]), []);
equal(Tiling.resize_edge([0], 0, 20, 1000, true), []);

const area = {x: -1601, y: 48, width: 1601, height: 953};
const left = [0, 0, .5, 1], right = [.5, 0, 1, 1];
const top = [0, 0, 1, .5], bottom = [0, .5, 1, 1];
const tl = [0, 0, .5, .5], bl = [0, .5, .5, 1];
const tr = [.5, 0, 1, .5], br = [.5, .5, 1, 1];
equal(split([[1, left], [2, right]], false), [[1, top], [2, bottom]]);
equal(split([[1, bottom], [2, top]], false), [[1, right], [2, left]]);
equal(split([[1, left], [2, tr], [3, br]], false), [[1, top], [2, bl], [3, br]]);
equal(split([[1, tr], [2, left], [3, br]], true),
    [[1, [.5, 0, .75, 1]], [3, [.75, 0, 1, 1]]]);
equal(split([[1, null], [2, left], [3, right]], false), [[1, left], [2, tr], [3, br]]);
equal(split([[1, null]], false), [[1, left]]);
equal(layout(2, false), [left, right]);
equal(layout(2, false, true), [top, bottom]);
equal(layout(3, false), [left, tr, br]);
equal(layout(0, false), []);
equal(preset(3, 'split'), [left, tr, br]);
equal(preset(2, 'columns'), [left, right]);
equal(preset(3, 'master'), [[0, 0, .6, 1], [.6, 0, 1, .5], [.6, .5, 1, 1]]);
equal(preset(4, 'centered'), [[.25, 0, .75, 1], [0, 0, .25, .5], [.75, 0, 1, 1], [0, .5, .25, 1]]);
equal(preset(4, 'three-column'), [[0, 0, 1 / 3, .5], [1 / 3, 0, 2 / 3, 1],
    [2 / 3, 0, 1, 1], [0, .5, 1 / 3, 1]]);
equal(preset(2, 'monocle'), [FULL, FULL]);
equal(preset(3, 'scrolling'), layout(3, true));
equal(preset(3, 'unknown'), []);

const pair = [['a', left], ['b', right]];
equal(disjoint(pair), true);
equal(disjoint([['a', left], ['c', tl]]), false);
equal(insert([], 'a', area), [['a', FULL]]);
equal(insert(pair, 'c', area), [['a', tl], ['c', bl]]);
equal(insert(pair, 'c', {width: 350, height: 190}), []);
equal(remove([['a', left], ['b', br], ['c', tr]]), [['c', top], ['b', bottom]]);
equal(remove([['a', left], ['b', br]]), []);
equal(resizeEdge(pair, 0, 100, 1000, false), [['a', [0, 0, .6, 1]], ['b', [.6, 0, 1, 1]]]);
equal(resizeEdge([...pair].reverse(), 0, 100, 1000, true),
    [['b', [.6, 0, 1, 1]], ['a', [0, 0, .6, 1]]]);
equal(resizeEdge(pair, 0, 100, 1000, true), []);
equal(resizeEdge(pair, 0, 500, 1000, false), []);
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
equal(snap(-800, 0, area, () => { throw new Error('Unnecessary window scan'); }),
    {cell: FULL, title: 'Fill work area'});
equal(snap(-800, 1000, area, () => []).cell, bottom);
equal(snap(-1601, 48, area, () => []).cell, [0, 0, .5, .5]);
equal(snap(-1, 1000, area, () => [[0, 0, .65, 1], [.65, 0, 1, .4]]).cell, [.65, .4, 1, 1]);
equal(snap(-1601, 400, area, () => [[.4, 0, 1, 1]]).cell, [0, 0, .4, 1]);
// Facing branches and columns must not be covered by a half-width fallback.
const stacked = [[.38, 0, 1, .6], [.38, .6, 1, 1]];
equal(snap(-1601, 400, area, () => stacked).cell, [0, 0, .38, 1]);
equal(snap(-1601, 400, area, () => layout(3, true).reverse()).cell, [0, 0, 1 / 3, 1]);
equal(snap(-1, 48, area, () => [[0, 0, .65, .4], [0, .4, 1, 1]]).cell, [.65, 0, 1, .4]);
equal(snap(-1, 1000, area, () => [[0, 0, .7, .6], [0, .6, .35, 1]]).cell, [.35, .5, 1, 1]);

// Aligned dividers in separate rows move independently. A spanning tile
// connects both rows, even when the resize starts on the smaller side.
equal(resize([[1, tl], [2, tr], [3, bl], [4, br]], 0, 100, 1000),
    [[1, [0, 0, .6, .5]], [2, [.6, 0, 1, .5]]]);
equal(resize([[1, br], [2, tr], [3, left]], 0, -100, 1000),
    [[1, [.6, .5, 1, 1]], [3, [0, 0, .6, 1]], [2, [.6, 0, 1, .5]]]);
equal(resize([[1, top], [2, bottom]], 1, 100, 500),
    [[1, [0, 0, 1, .7]], [2, [0, .7, 1, 1]]]);

const saved = {width: 600, height: 400};
const wide = {x: -1500, y: 200, width: 1200, height: 800};
equal(detach(wide, saved, area, -600, 224), {x: -1050, y: 200, ...saved});
equal(detach(wide, saved, area, -900, 600), {x: -1200, y: 400, ...saved});
equal(detach(wide, {width: 1800, height: 1000}, area, -900, 600), area);

const origin = frame(left, area, 12);
const aligned = frame(right, area, 12);
const diagonal = {...aligned, x: -900, y: 1100};
equal(nearest(origin, [['diagonal', diagonal], ['aligned', aligned]], 'right'), 'aligned');
equal(nearest(origin, [['aligned', aligned]], 'left'), null);
// A narrow tile on the left monitor comes before the next monitor's window.
const narrow = {x: -232, y: -200, width: 220, height: 1800};
const primary = {x: 0, y: -200, width: 200, height: 200};
const other = {x: -544, y: -200, width: 300, height: 200};
equal(nearest(other, [['primary', primary], ['narrow', narrow]], 'right'), 'narrow');
equal(nearest(primary, [['other', other], ['narrow', narrow]], 'left'), 'narrow');
print('Tiling geometry passed for offset monitors, odd gaps, layouts, snapping and focus.');
