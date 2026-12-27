// Cells store shared edges as fractions of a monitor's usable rectangle.
// Round each boundary once so odd gaps and odd monitor sizes never drift.
export const FULL = [0, 0, 1, 1];

export function frame(cell, area, gap) {
    const edges = cell.map((value, i) => {
        const size = i % 2 ? area.height : area.width;
        const origin = i % 2 ? area.y : area.x;
        return origin + Math.round(value * (size - gap)) + (i < 2 ? gap : 0);
    });
    const [x, y, right, bottom] = edges;
    return {x, y, width: right - x, height: bottom - y};
}

export function fit(rect, area, center = false) {
    const width = Math.min(rect.width, area.width);
    const height = Math.min(rect.height, area.height);
    const x = center ? area.x + Math.floor((area.width - width) / 2)
        : Math.max(area.x, Math.min(rect.x, area.x + area.width - width));
    const y = center ? area.y + Math.floor((area.height - height) / 2)
        : Math.max(area.y, Math.min(rect.y, area.y + area.height - height));
    return {x, y, width, height};
}

// Keep the grabbed point under the pointer when the floating size returns.
// A titlebar grab should stay on the titlebar even after a large height change.
export function detach(rect, saved, area, x, y) {
    const width = Math.min(saved.width, area.width);
    const height = Math.min(saved.height, area.height);
    const dx = (x - rect.x) * width / rect.width;
    const dy = y - rect.y;
    return fit({width, height, x: Math.round(x - dx),
        y: Math.round(y - (dy <= 48 ? dy : dy * height / rect.height))}, area);
}

export function split(cell, axis) {
    const mid = (cell[axis] + cell[axis + 2]) / 2;
    return [cell.with(axis + 2, mid), cell.with(axis, mid)];
}

export function layout(count, columns) {
    if (!count)
        return [];
    if (columns)
        return Array.from({length: count}, (_, i) => [i / count, 0, (i + 1) / count, 1]);
    const cells = [FULL];
    while (cells.length < count) {
        const area = c => (c[2] - c[0]) * (c[3] - c[1]);
        // Alternate axes, preferring the last of equally sized leaves.
        const leaf = cells.reduce((a, b) => area(a) > area(b) ? a : b);
        const axis = leaf[2] - leaf[0] >= leaf[3] - leaf[1] ? 0 : 1;
        cells.splice(cells.indexOf(leaf), 1, ...split(leaf, axis));
    }
    return cells;
}

// Two leaves can rotate without disturbing any other tile if their union
// is a rectangle. Keep the leading leaf first after the rotation.
export function rotate(a, b) {
    for (const axis of [0, 1]) {
        const cross = 1 - axis;
        if (a[cross] !== b[cross] || a[cross + 2] !== b[cross + 2])
            continue;
        const first = a[axis + 2] === b[axis];
        if (!first && b[axis + 2] !== a[axis])
            continue;
        const whole = first ? a.with(axis + 2, b[axis + 2]) : b.with(axis + 2, a[axis + 2]);
        const pair = split(whole, cross);
        return first ? pair : pair.reverse();
    }
    return null;
}

export function snap(x, y, area, getCells) {
    const dx = x - area.x;
    const dy = y - area.y;
    const {width, height} = area;
    const edge = 24;
    const corner = Math.min(120, width / 6, height / 6);
    if (Math.min(dx, dy, width - dx, height - dy) > edge)
        return null;
    const left = dx < corner;
    const right = dx >= width - corner;
    const top = dy < corner;
    const bottom = dy >= height - corner;
    if (top && !left && !right)
        return {cell: FULL, title: 'Fill work area'};

    // Stop at the first facing divider, including subdivided columns.
    // In a corner only the row and column touching that corner participate.
    const cells = getCells();
    const cell = [...FULL];
    for (const axis of [0, 1]) {
        if (axis === 0 ? !left && !right : !top && !bottom)
            continue;
        const leading = axis === 0 ? left : top;
        const facing = leading ? axis : axis + 2;
        const cross = 1 - axis;
        const near = axis === 0 ? top : left;
        const far = axis === 0 ? bottom : right;
        let boundary = leading ? 1 : 0;
        for (const c of cells) {
            if ((near && c[cross] !== 0) || (far && c[cross + 2] !== 1))
                continue;
            const edge = c[facing];
            if (edge > 0 && edge < 1)
                boundary = leading ? Math.min(boundary, edge) : Math.max(boundary, edge);
        }
        cell[leading ? axis + 2 : axis] = boundary > 0 && boundary < 1 ? boundary : .5;
    }
    const side = left ? 'Left' : 'Right';
    if (!top && !bottom)
        return {cell, title: side};
    const title = top ? 'Top' : 'Bottom';
    return {cell, title: left || right ? title + ' ' + side.toLowerCase() : title};
}

// Follow shared edges through a subdivided branch. Separate dividers that
// happen to line up (for example in a 2 × 2 grid) remain independent.
export function resize(entries, axis, side, boundary) {
    const [window, origin] = entries[0];
    const edge = origin[side];
    const cross = 1 - axis;
    const affected = new Map([[window, origin.with(side, boundary)]]);
    if (edge > 0 && edge < 1) {
        const queue = [[origin, side]];
        for (const [cell, from] of queue) {
            const facing = from === axis ? axis + 2 : axis;
            for (const [w, c] of entries) {
                if (affected.has(w) || c[facing] !== edge ||
                    c[cross] >= cell[cross + 2] || c[cross + 2] <= cell[cross])
                    continue;
                affected.set(w, c.with(facing, boundary));
                queue.push([c, facing]);
            }
        }
    }
    return [...affected];
}

export function nearest(origin, candidates, direction) {
    const horizontal = direction === 'left' || direction === 'right';
    const sign = direction === 'left' || direction === 'up' ? -1 : 1;
    const axes = r => horizontal ? [r.x, r.width, r.y, r.height] : [r.y, r.height, r.x, r.width];
    const [a, w, b, h] = axes(origin);
    let best = Infinity;
    let result = null;
    for (const [window, rect] of candidates) {
        const [x, width, y, height] = axes(rect);
        const distance = sign * (x + width / 2 - a - w / 2);
        if (distance <= 0)
            continue;
        const offset = Math.abs(y + height / 2 - b - h / 2);
        // Prefer neighbors that share part of an edge over diagonal ones.
        const diagonal = offset >= (h + height) / 2;
        const score = (diagonal ? 1e6 : 0) + distance + offset / 2;
        if (score < best) {
            result = window;
            best = score;
        }
    }
    return result;
}
