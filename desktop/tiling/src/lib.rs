//! Stateless tiling policy. Shell keeps Meta.Window objects and supplies only
//! the eligible windows on each workspace/monitor, in stable or MRU order.
mod ffi;
mod partition;

#[cfg(test)]
mod tests;

// Cells hold fractional [left, top, right, bottom] edges. Rectangles hold
// logical [x, y, width, height] values, including negative monitor origins.
type Cell = [f64; 4];
type Rect = [f64; 4];
type Placement = (usize, Cell);
const FULL: Cell = [0., 0., 1., 1.];

// Match Math.round, including half-pixel ties on a display left of primary.
fn round(value: f64) -> f64 {
    if value.fract() == -0.5 {
        value.ceil()
    } else {
        value.round()
    }
}

fn frame(cell: Cell, area: Rect, gap: f64) -> Rect {
    let mut rect = area;
    for axis in 0..2 {
        // Both neighbors round the same boundary before the gap is applied.
        let span = area[axis + 2] - gap;
        let start = round(cell[axis] * span) + gap;
        rect[axis] += start;
        rect[axis + 2] = round(cell[axis + 2] * span) - start;
    }
    rect
}

fn fit(mut rect: Rect, area: Rect, center: bool) -> Rect {
    for axis in 0..2 {
        rect[axis + 2] = rect[axis + 2].min(area[axis + 2]);
        let spare = area[axis + 2] - rect[axis + 2];
        rect[axis] = if center {
            area[axis] + (spare / 2.).floor()
        } else {
            rect[axis].min(area[axis] + spare).max(area[axis])
        };
    }
    rect
}

fn detach(rect: Rect, saved: Rect, area: Rect, x: f64, y: f64) -> Rect {
    let width = saved[2].min(area[2]);
    let height = saved[3].min(area[3]);
    let dx = (x - rect[0]) * width / rect[2];
    let dy = y - rect[1];
    // Keep a titlebar grab on the titlebar even after a large height change.
    let dy = if dy <= 48. { dy } else { dy * height / rect[3] };
    fit([round(x - dx), round(y - dy), width, height], area, false)
}

fn halves(cell: Cell, axis: usize) -> [Cell; 2] {
    let mut pair = [cell; 2];
    let mid = (cell[axis] + cell[axis + 2]) / 2.;
    pair[0][axis + 2] = mid;
    pair[1][axis] = mid;
    pair
}

fn nested(cell: Cell, count: usize, cells: &mut Vec<Cell>) {
    if count == 1 {
        cells.push(cell);
        return;
    }
    // Complete each level, then split the last of the largest leaves first.
    // Calculate subtree sizes directly instead of rescanning all the leaves.
    let capacity = count.next_power_of_two() / 2;
    let first = (capacity / 2).max(count - capacity);
    let axis = usize::from(cell[2] - cell[0] < cell[3] - cell[1]);
    let [a, b] = halves(cell, axis);
    nested(a, first, cells);
    nested(b, count - first, cells);
}

fn layout(count: usize, columns: bool, toggle: bool) -> Vec<Cell> {
    if columns {
        let edge = |i| i as f64 / count as f64;
        return (0..count).map(|i| [edge(i), 0., edge(i + 1), 1.]).collect();
    }
    if toggle && count == 2 {
        return halves(FULL, 1).into();
    }
    let mut cells = Vec::with_capacity(count);
    if count > 0 {
        nested(FULL, count, &mut cells);
    }
    cells
}

// Rotate adjacent leaves only when their union is rectangular. Keep the
// leading window first, regardless of which one currently has focus.
fn rotate(a: Cell, b: Cell) -> Option<[Cell; 2]> {
    for axis in 0..2 {
        let cross = 1 - axis;
        if a[cross] != b[cross] || a[cross + 2] != b[cross + 2] {
            continue;
        }
        let first = a[axis + 2] == b[axis];
        if !first && b[axis + 2] != a[axis] {
            continue;
        }
        let (mut whole, last) = if first { (a, b) } else { (b, a) };
        whole[axis + 2] = last[axis + 2];
        let mut pair = halves(whole, cross);
        if !first {
            pair.reverse();
        }
        return Some(pair);
    }
    None
}

fn split(cells: &[Cell], tiled: bool, columns: bool) -> Vec<Placement> {
    let Some((&active, peers)) = cells.split_first() else {
        return Vec::new();
    };
    if tiled {
        for (i, &peer) in peers.iter().enumerate() {
            if let Some([a, b]) = rotate(active, peer) {
                return vec![(0, a), (i + 1, b)];
            }
        }
    }
    if peers.len() >= 2 {
        // A large leaf facing a subdivided branch has no single sibling.
        // Transpose the full partition so the branch stays intact.
        if tiled {
            return cells
                .iter()
                .map(|&[x, y, r, b]| [y, x, b, r])
                .enumerate()
                .collect();
        }
        return layout(cells.len(), columns, false)
            .into_iter()
            .enumerate()
            .collect();
    }
    halves(FULL, usize::from(active[2] == 0.5))
        .into_iter()
        .take(cells.len())
        .enumerate()
        .collect()
}

// The low four bits correspond to the left, top, right and bottom edges.
fn snap_zone(x: f64, y: f64, width: f64, height: f64) -> u32 {
    if x.min(y).min(width - x).min(height - y) > 24. {
        return 0;
    }
    let corner = 120_f64.min(width / 6.).min(height / 6.);
    u32::from(x < corner)
        | (u32::from(y < corner) << 1)
        | (u32::from(x >= width - corner) << 2)
        | (u32::from(y >= height - corner) << 3)
}

fn snap(zone: u32, cells: &[Cell]) -> Cell {
    let mut target = FULL;
    if zone == 2 {
        return FULL;
    }
    for axis in 0..2 {
        let touches = |edge: usize| zone & (1 << edge) != 0;
        let leading = touches(axis);
        if !leading && !touches(axis + 2) {
            continue;
        }
        let facing = if leading { axis } else { axis + 2 };
        let cross = 1 - axis;
        let mut boundary: Option<f64> = None;
        for cell in cells {
            // At a corner only the row and column touching it participate.
            if (touches(cross) && cell[cross] != 0.)
                || (touches(cross + 2) && cell[cross + 2] != 1.)
            {
                continue;
            }
            let edge = cell[facing];
            if edge > 0. && edge < 1. {
                boundary = Some(match boundary {
                    Some(b) if leading => b.min(edge),
                    Some(b) => b.max(edge),
                    None => edge,
                });
            }
        }
        target[facing ^ 2] = boundary.unwrap_or(0.5);
    }
    target
}

fn resize(cells: &[Cell], axis: usize, delta: f64, span: f64) -> Vec<Placement> {
    let Some(origin) = cells.first() else {
        return Vec::new();
    };
    if axis > 1 || span <= 0. {
        return Vec::new();
    }
    let trailing = origin[axis + 2] < 1. || origin[axis] == 0.;
    let side = if trailing { axis + 2 } else { axis };
    let change = if trailing { delta } else { -delta };
    move_edge(cells, side, change / span)
}

// Pointer motion is a signed coordinate change, independent of which side
// of the divider was grabbed. Only a genuine interior divider can be dragged.
fn resize_edge(
    cells: &[Cell],
    axis: usize,
    delta: f64,
    span: f64,
    leading: bool,
) -> Vec<Placement> {
    if cells.len() < 2
        || axis > 1
        || span <= 0.
        || !span.is_finite()
        || !delta.is_finite()
        || !partition::disjoint(cells)
    {
        return Vec::new();
    }
    let side = if leading { axis } else { axis + 2 };
    let changes = move_edge(cells, side, delta / span);
    if changes.len() < 2 || changes[0].1 == cells[0] {
        return Vec::new();
    }
    let mut updated = cells.to_vec();
    for &(i, cell) in &changes {
        updated[i] = cell;
    }
    if !partition::disjoint(&updated) {
        return Vec::new();
    }
    changes
}

fn move_edge(cells: &[Cell], side: usize, change: f64) -> Vec<Placement> {
    let edge = cells[0][side];
    let boundary = (edge + change).clamp(0., 1.);
    let cross = 1 - side % 2;
    // Follow overlapping shared edges through a subdivided branch. Separate
    // dividers that merely line up in a grid stay independent.
    let mut queue = vec![(0, side)];
    if edge > 0. && edge < 1. {
        let mut seen = vec![false; cells.len()];
        seen[0] = true;
        let mut next = 0;
        while next < queue.len() {
            let (index, from) = queue[next];
            next += 1;
            let source = cells[index];
            let facing = from ^ 2;
            for (i, cell) in cells.iter().enumerate() {
                if !seen[i]
                    && cell[facing] == edge
                    && cell[cross] < source[cross + 2]
                    && cell[cross + 2] > source[cross]
                {
                    seen[i] = true;
                    queue.push((i, facing));
                }
            }
        }
    }
    queue
        .into_iter()
        .map(|(i, side)| {
            let mut cell = cells[i];
            cell[side] = boundary;
            (i, cell)
        })
        .collect()
}

fn nearest(rects: &[Rect], direction: u32) -> Option<usize> {
    let (origin, candidates) = rects.split_first()?;
    let axis = (direction % 2) as usize;
    let cross = 1 - axis;
    let sign = if direction < 2 { -1. } else { 1. };
    let mut best = (true, f64::INFINITY, f64::INFINITY);
    let mut result = None;
    for (i, r) in candidates.iter().enumerate() {
        let distance = |j: usize| r[j] + r[j + 2] / 2. - origin[j] - origin[j + 2] / 2.;
        let forward = sign * distance(axis);
        if forward <= 0. {
            continue;
        }
        let offset = distance(cross).abs();
        let diagonal = offset >= (r[cross + 2] + origin[cross + 2]) / 2.;
        // Compare facing edges first so a tall tile's distant center cannot
        // send focus past it. Overlapping windows and diagonal fallbacks use
        // center distances. Equal scores keep the first (most recent) window.
        let gap = if diagonal {
            0.
        } else {
            (forward - (r[axis + 2] + origin[axis + 2]) / 2.).max(0.)
        };
        let score = (diagonal, gap, forward + offset / 2.);
        if score < best {
            result = Some(i);
            best = score;
        }
    }
    result
}
