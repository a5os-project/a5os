import Tiling from 'gi://A5Tiling?version=1.0';

// Pass only numeric values through GI. Meta.Window references and the saved
// floating frames remain in Shell, including during a cancelled grab.
export const FULL = [0, 0, 1, 1];

function coords({x = 0, y = 0, width, height}) {
    return [x, y, width, height];
}

function rect([x, y, width, height]) {
    return {x, y, width, height};
}

export function frame(cell, area, gap) {
    return rect(Tiling.frame([...cell, ...coords(area)], gap));
}

export function fit(saved, area, center = false) {
    return rect(Tiling.fit([...coords(saved), ...coords(area)], center));
}

export function detach(current, saved, area, x, y) {
    return rect(Tiling.detach([...coords(current), ...coords(saved), ...coords(area)], x, y));
}

function unpack(cells) {
    const result = [];
    for (let i = 0; i < cells.length; i += 4)
        result.push(cells.slice(i, i + 4));
    return result;
}

export function layout(count, columns, toggle = false) {
    return unpack(Tiling.layout(count, columns, toggle));
}

// Keep these in sync with partition::preset in the Rust geometry helper.
const PRESETS = ['split', 'columns', 'master', 'centered', 'three-column', 'monocle', 'scrolling'];

export function preset(count, name) {
    const mode = PRESETS.indexOf(name);
    return mode < 0 ? [] : unpack(Tiling.preset(count, mode));
}

function cells(entries) {
    return entries.flatMap(([, cell]) => cell);
}

// Edits return only changed windows as [index, left, top, right, bottom].
function placements(entries, changes) {
    const result = [];
    for (let i = 0; i < changes.length; i += 5)
        result.push([entries[changes[i]][0], changes.slice(i + 1, i + 5)]);
    return result;
}

export function split(entries, columns) {
    const cells = entries.flatMap(([, cell]) => cell ?? FULL);
    return placements(entries, Tiling.split(cells, !!entries[0][1], columns));
}

export function resize(entries, axis, delta, span) {
    return placements(entries, Tiling.resize(cells(entries), axis, delta, span));
}

export function resizeEdge(entries, axis, delta, span, leading) {
    return placements(entries, Tiling.resize_edge(cells(entries), axis, delta, span, leading));
}

export function disjoint(entries) {
    return Tiling.disjoint(cells(entries));
}

export function insert(entries, window, area) {
    const changes = Tiling.insert(cells(entries), area.width, area.height);
    return placements([...entries, [window]], changes);
}

export function remove(entries) {
    return placements(entries, Tiling.remove(cells(entries)));
}

export function nearest(origin, candidates, direction) {
    const rects = coords(origin);
    for (const [, r] of candidates)
        rects.push(...coords(r));
    const side = ['left', 'up', 'right', 'down'].indexOf(direction);
    return candidates[Tiling.nearest(rects, side)]?.[0] ?? null;
}

const LEFT = 1, TOP = 2, RIGHT = 4, BOTTOM = 8;
const TITLES = {
    [LEFT]: 'Left', [RIGHT]: 'Right', [TOP]: 'Fill work area', [BOTTOM]: 'Bottom',
    [TOP | LEFT]: 'Top left', [TOP | RIGHT]: 'Top right',
    [BOTTOM | LEFT]: 'Bottom left', [BOTTOM | RIGHT]: 'Bottom right',
};

export function snap(x, y, area, getCells) {
    const zone = Tiling.snap_zone(x - area.x, y - area.y, area.width, area.height);
    if (!zone)
        return null;
    // Interior motion and the fill target never need a scan of other clients.
    const cell = zone === TOP ? FULL : Tiling.snap(getCells().flat(), zone);
    return {cell, title: TITLES[zone]};
}
