//! Window switcher policy. All indices refer to a Shell-owned snapshot.
//! No window objects, images or user text cross the native boundary.
mod ffi;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

const MAX_COLUMNS: i32 = 8;
const MAX_ROWS: i32 = 5;

// Preserve Mutter's MRU order, collapsing attached dialogs into their parent.
// A window moved to this workspace can precede the actual focused window.
fn order(ids: &[u32], focus: i64, backward: bool) -> (Vec<u32>, u32) {
    let mut seen = HashSet::with_capacity(ids.len());
    let mut indices = Vec::with_capacity(ids.len());
    let focused = ids.iter().position(|&id| i64::from(id) == focus);
    if let Some(i) = focused {
        seen.insert(ids[i]);
        indices.push(i as u32);
    }
    for (i, &id) in ids.iter().enumerate() {
        if seen.insert(id) {
            indices.push(i as u32);
        }
    }
    let initial = if backward {
        indices.len().saturating_sub(1) as u32
    } else {
        // With everything minimized the most recent window is already first.
        u32::from(focused.is_some() && indices.len() > 1)
    };
    (indices, initial)
}

#[derive(Debug, PartialEq)]
struct Grid {
    columns: i32,
    rows: i32,
    width: i32,
    height: i32,
    compact: bool,
}

fn layout(width: i32, height: i32, scale: i32, count: i32, counter_height: i32) -> Grid {
    let scale = scale.max(1);
    let logical = |span: i32, fraction: f64| {
        (f64::from(span.max(1)) * fraction / f64::from(scale)).floor() as i32
    };
    let width = logical(width, 0.94);
    let height = logical(height, 0.90);
    // Minimum dimensions include the gap. Bound live clones even on ultrawide displays.
    let max_columns = ((width + 8) / 180).clamp(1, MAX_COLUMNS);
    let max_rows = ((height + 8) / 136).clamp(1, MAX_ROWS);
    let visible = count.clamp(1, max_columns * max_rows);
    // The position counter has 4px of padding on each side. Its text also
    // measures the Shell font for captions at non-default accessibility scales.
    let counter = (counter_height.max(0) as u32).div_ceil(scale as u32) as i32;
    let counter = counter.min(height);
    let line = counter - 8;
    let available = if count > visible {
        height - counter - 8
    } else {
        height
    };
    let limit = if count <= 3.min(max_columns) {
        1
    } else {
        visible.min(max_rows)
    };
    let mut best = Grid {
        columns: 1,
        rows: 1,
        width: 1,
        height: 1,
        compact: true,
    };
    let mut best_score = -1;
    for rows in (visible + max_columns - 1) / max_columns..=limit {
        let columns = (visible + rows - 1) / rows;
        let compact = width < 300 * columns || available < 210 * rows;
        // Match the CSS gap, border, padding and one-line caption.
        let (gap, inset, overhead) = if compact {
            (8, 12, 15 + line.max(18))
        } else {
            (12, 16, 20 + line.max(20))
        };
        let w = ((width + gap) / columns - gap - inset).clamp(1, 320);
        let h = ((available + gap) / rows - gap - overhead).clamp(1, (w * 63 + 50) / 100);
        // Prefer the largest landscape preview, breaking ties in favor of fewer rows.
        let score = (62 * w).min(100 * h);
        if score > best_score {
            best_score = score;
            best = Grid {
                columns,
                rows,
                width: w.saturating_mul(scale),
                height: h.saturating_mul(scale),
                compact,
            };
        }
    }
    best
}

fn preview(w: f64, h: f64, width: i32, height: i32) -> [i32; 2] {
    if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
        return [0, 0];
    }
    let ratio = (f64::from(width) / w).min(f64::from(height) / h).min(1.);
    [
        ((w * ratio).round() as i32).max(1),
        ((h * ratio).round() as i32).max(1),
    ]
}

// Half-open loaded row range followed by the selected row and column.
// Keep the viewport still until the selection crosses a visible edge.
fn viewport(count: i32, index: i32, columns: i32, rows: i32, first: i32) -> [i32; 4] {
    let count = count.max(1);
    let index = index.clamp(0, count - 1);
    let columns = columns.clamp(1, MAX_COLUMNS);
    let rows = rows.clamp(1, MAX_ROWS);
    let row = index / columns;
    let total = (count - 1) / columns + 1;
    let start = first.clamp((row + 1 - rows).max(0), row.min((total - rows).max(0)));
    [start, start + rows.min(total), row, index % columns]
}

fn cycle(count: i32, index: i32, backward: bool) -> i32 {
    let count = count.max(1);
    let index = index.clamp(0, count - 1);
    (if backward { index - 1 } else { index + 1 }).rem_euclid(count)
}

// Clutter and GDK share XKB keysyms. Only constants are used from GDK.
fn navigate(count: i32, index: i32, columns: i32, rows: i32, key: i32, rtl: bool) -> i32 {
    use gdk4_sys as gdk;
    if count <= 0 || !(0..count).contains(&index) {
        return -1;
    }
    let columns = columns.clamp(1, MAX_COLUMNS);
    let page = columns * rows.clamp(1, MAX_ROWS);
    let direction = match key {
        gdk::GDK_KEY_Left | gdk::GDK_KEY_KP_Left => return cycle(count, index, !rtl),
        gdk::GDK_KEY_Right | gdk::GDK_KEY_KP_Right => return cycle(count, index, rtl),
        gdk::GDK_KEY_Up | gdk::GDK_KEY_KP_Up => -1,
        gdk::GDK_KEY_Down | gdk::GDK_KEY_KP_Down => 1,
        gdk::GDK_KEY_Page_Up | gdk::GDK_KEY_KP_Page_Up => return (index - page).max(0),
        gdk::GDK_KEY_Page_Down | gdk::GDK_KEY_KP_Page_Down => {
            return index.saturating_add(page).min(count - 1);
        }
        gdk::GDK_KEY_Home | gdk::GDK_KEY_KP_Home => return 0,
        gdk::GDK_KEY_End | gdk::GDK_KEY_KP_End => return count - 1,
        _ => return -1, // Leave Escape, Enter and other keys to Shell.
    };
    let start = index - index % columns;
    let next = start.saturating_add(direction * columns);
    if !(0..count).contains(&next) {
        return index;
    }
    // A short final row is centered. Round ties toward the logical column.
    let size = columns.min(count - start);
    let target = columns.min(count - next);
    let column = index % columns + (target - size) / 2;
    next + column.clamp(0, target - 1)
}
