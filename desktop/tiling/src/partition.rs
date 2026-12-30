//! Operations on a set of nonoverlapping fractional tiles. The first entry
//! identifies the active window. All output indices refer to the input order.
use super::{Cell, FULL, Placement, halves, layout};

fn row(left: f64, right: f64, index: usize, count: usize) -> Cell {
    let edge = |i| i as f64 / count as f64;
    [left, edge(index), right, edge(index + 1)]
}

// Mode numbers correspond to PRESETS in layout.js. Scrolling is a viewport
// over ordinary columns. Only Shell knows which windows are in the viewport.
pub(super) fn preset(count: usize, mode: u32) -> Vec<Cell> {
    match (mode, count) {
        (0, _) => layout(count, false, false),
        (1 | 6, _) => layout(count, true, false),
        (2..=4, 0 | 1) => vec![FULL; count],
        (2, _) | (3, 2) => std::iter::once([0., 0., 0.6, 1.])
            .chain((0..count - 1).map(|i| row(0.6, 1., i, count - 1)))
            .collect(),
        (3, _) => std::iter::once([0.25, 0., 0.75, 1.])
            .chain((0..count - 1).map(|i| {
                if i % 2 == 0 {
                    row(0., 0.25, i / 2, count / 2)
                } else {
                    row(0.75, 1., i / 2, (count - 1) / 2)
                }
            }))
            .collect(),
        (4, _) => {
            let columns = count.min(3);
            let edge = |i| i as f64 / columns as f64;
            (0..count)
                .map(|i| {
                    let col = i % columns;
                    row(
                        edge(col),
                        edge(col + 1),
                        i / columns,
                        (count - col).div_ceil(columns),
                    )
                })
                .collect()
        }
        (5, _) => vec![FULL; count], // Monocle intentionally stacks all clients.
        _ => Vec::new(),
    }
}

pub(super) fn disjoint(cells: &[Cell]) -> bool {
    cells.iter().enumerate().all(|(i, &[x, y, r, b])| {
        0. <= x
            && x < r
            && r <= 1.
            && 0. <= y
            && y < b
            && b <= 1.
            && cells[..i].iter().all(|&[left, top, right, bottom]| {
                right <= x || r <= left || bottom <= y || b <= top
            })
    })
}

pub(super) fn insert(cells: &[Cell], width: f64, height: f64) -> Vec<Placement> {
    if !width.is_finite() || !height.is_finite() || width <= 0. || height <= 0. || !disjoint(cells)
    {
        return Vec::new();
    }
    if cells.is_empty() {
        return vec![(0, FULL)];
    }

    // Prefer the active tile, then the largest remaining viable one. Match
    // the 100 px divider limit. Shell validates real client minima and gaps.
    let mut best = None;
    let mut largest = 0.;
    for (i, &[x, y, r, b]) in cells.iter().enumerate() {
        let w = (r - x) * width;
        let h = (b - y) * height;
        if w.max(h) >= 200. && w.min(h) >= 100. && w * h > largest {
            best = Some((i, usize::from(w < h)));
            largest = w * h;
            if i == 0 {
                break;
            }
        }
    }
    let Some((i, axis)) = best else {
        return Vec::new();
    };
    let [a, b] = halves(cells[i], axis);
    vec![(i, a), (cells.len(), b)]
}

// Grow the smallest set of neighbors that exactly spans a vacated edge.
// This also handles a wide tile beside a stack with arbitrary row heights.
// Fractional boundaries are shared verbatim, so never close across a gap.
pub(super) fn remove(cells: &[Cell]) -> Vec<Placement> {
    if cells.len() < 2 || !disjoint(cells) {
        return Vec::new();
    }
    let hole = cells[0];
    let mut best = Vec::new();
    for side in [1, 3, 0, 2] {
        let facing = side ^ 2;
        let cross = 1 - side % 2;
        let mut neighbors: Vec<_> = cells
            .iter()
            .copied()
            .enumerate()
            .skip(1)
            .filter(|(_, c)| {
                c[facing] == hole[side]
                    && c[cross] >= hole[cross]
                    && c[cross + 2] <= hole[cross + 2]
            })
            .collect();
        if neighbors.is_empty() || (!best.is_empty() && neighbors.len() >= best.len()) {
            continue;
        }
        neighbors.sort_unstable_by(|(_, a), (_, b)| a[cross].total_cmp(&b[cross]));
        let mut edge = hole[cross];
        for (_, c) in &mut neighbors {
            if c[cross] != edge {
                break;
            }
            edge = c[cross + 2];
            c[facing] = hole[facing];
        }
        if edge == hole[cross + 2] {
            best = neighbors;
            if best.len() == 1 {
                break;
            }
        }
    }
    best
}
