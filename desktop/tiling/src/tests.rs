use super::*;

#[test]
fn nested_splits_follow_the_last_largest_leaf() {
    // Reference the previous incremental insertion order, including ties.
    let mut expected = vec![FULL];
    for count in 1..=257 {
        assert_eq!(layout(count, false, false), expected);
        let area = |c: &Cell| (c[2] - c[0]) * (c[3] - c[1]);
        let (index, &cell) = expected
            .iter()
            .enumerate()
            .max_by(|(_, a), (_, b)| area(a).total_cmp(&area(b)))
            .unwrap();
        let axis = usize::from(cell[2] - cell[0] < cell[3] - cell[1]);
        expected.splice(index..=index, halves(cell, axis));
    }
}

#[test]
fn shared_edges_round_once() {
    let area = [-1601., 48., 1601., 953.];
    for gap in [0., 1., 12., 47., 48.] {
        for n in 1..=16 {
            let mut end = area[0];
            for cell in layout(n, true, false) {
                let [x, y, width, height] = frame(cell, area, gap);
                assert_eq!(x, end + gap);
                assert_eq!(y, area[1] + gap);
                assert_eq!(height, area[3] - 2. * gap);
                end = x + width;
            }
            assert_eq!(end, -gap);
        }
    }
}

#[test]
fn negative_monitor_coordinates_and_titlebar_grabs() {
    let area = [-1400., -800., 1400., 800.];
    let saved = [0., 0., 201., 201.];
    assert_eq!(fit(saved, area, true), [-801., -501., 201., 201.]);
    assert_eq!(
        detach(area, saved, area, -700., -776.),
        [-800., -800., 201., 201.]
    );
    assert_eq!(
        detach(area, saved, area, -700., -400.),
        [-800., -500., 201., 201.]
    );
}

#[test]
fn sibling_rotation_is_local_and_reversible() {
    let [left, right] = halves(FULL, 0);
    let [top, bottom] = halves(FULL, 1);
    assert_eq!(rotate(bottom, top), Some([right, left]));
    let [a, b] = halves(right, 1);
    assert_eq!(rotate(left, a), None);
    let [first, second] = halves(right, 0);
    assert_eq!(split(&[b, left, a], true, false), [(0, second), (2, first)]);
    assert_eq!(split(&[second, left, first], true, false), [(0, b), (2, a)]);
}

#[test]
fn shared_divider_traverses_a_branch_but_not_an_aligned_row() {
    let [left, right] = halves(FULL, 0);
    let [tl, bl] = halves(left, 1);
    let [tr, br] = halves(right, 1);
    let changes = |cells: &[Cell]| resize(cells, 0, 100., 1000.);
    assert_eq!(
        changes(&[tl, tr, bl, br]),
        [(0, [0., 0., 0.6, 0.5]), (1, [0.6, 0., 1., 0.5])]
    );
    assert_eq!(
        changes(&[tr, br, left]),
        [
            (0, [0.4, 0., 1., 0.5]),
            (2, [0., 0., 0.4, 1.]),
            (1, [0.4, 0.5, 1., 1.])
        ]
    );
    assert!(resize(&[left], 0, 100., 0.).is_empty());
    assert!(resize(&[left], 2, 100., 500.).is_empty());
}

#[test]
fn adaptive_snap_is_independent_of_window_order() {
    let zone = |x, y| snap_zone(x, y, 1440., 900.);
    assert_eq!(zone(25., 300.), 0);
    assert_eq!(zone(24., 300.), 1);
    assert_eq!(snap(zone(400., -20.), &[]), FULL);
    let a = [0., 0., 0.7, 0.6];
    let b = [0., 0.6, 0.35, 1.];
    for cells in [[a, b], [b, a]] {
        assert_eq!(snap(zone(1439., 899.), &cells), [0.35, 0.5, 1., 1.]);
        assert_eq!(snap(zone(1439., 450.), &cells), [0.7, 0., 1., 1.]);
    }
}

#[test]
fn focus_prefers_shared_edge_then_mru() {
    let origin = [0., 0., 100., 100.];
    let diagonal = [100., 100., 100., 100.];
    let right = [800., 20., 100., 100.];
    let rects = [origin, diagonal, right, right];
    assert_eq!(nearest(&rects, 2), Some(1));
    assert_eq!(nearest(&rects, 0), None);
    assert_eq!(nearest(&[], 3), None);
}

#[test]
fn focus_stops_at_the_first_facing_edge_in_each_direction() {
    // The tall tile's center is farther off the line of travel than the
    // small window behind it, but only the tall tile shares our divider.
    let row = [
        [-544., -200., 300., 200.],
        [0., -200., 200., 200.],
        [-232., -200., 220., 1800.],
    ];
    let column = row.map(|[x, y, w, h]| [y, x, h, w]);
    for (axis, [a, b, middle]) in [row, column].into_iter().enumerate() {
        assert_eq!(nearest(&[a, b, middle], axis as u32 + 2), Some(1));
        assert_eq!(nearest(&[b, a, middle], axis as u32), Some(1));
    }
}

#[test]
fn focus_uses_centers_for_overlapping_and_diagonal_windows() {
    let origin = [0., 0., 500., 400.];
    let near = [40., 20., 500., 400.];
    let far = [200., 100., 500., 400.];
    assert_eq!(nearest(&[origin, far, near], 2), Some(1));
    assert_eq!(nearest(&[origin, far, near], 0), None);
    let below = [501., 1600., 200., 200.];
    let corner = [550., 420., 200., 200.];
    assert_eq!(nearest(&[origin, below, corner], 2), Some(1));
}

#[test]
fn insertion_splits_the_focused_tile_on_its_longer_pixel_axis() {
    let a = [0., 0., 0.3, 1.];
    let b = [0.3, 0., 1., 1.];
    assert_eq!(
        partition::insert(&[a, b], 1600., 900.),
        [(0, [0., 0., 0.3, 0.5]), (2, [0., 0.5, 0.3, 1.])]
    );
    // The preferred tile is too narrow. Only the larger neighbor is split.
    let tiny = [0., 0., 0.05, 1.];
    let other = [0.05, 0., 1., 1.];
    let [first, second] = halves(other, 0);
    assert_eq!(
        partition::insert(&[tiny, other], 1600., 900.),
        [(1, first), (2, second)]
    );
    assert!(partition::insert(&[FULL], 199., 199.).is_empty());
    assert!(partition::insert(&[], 400., f64::NAN).is_empty());
}

#[test]
fn removal_preserves_neighbor_proportions_and_skips_holes() {
    let master = [0., 0., 0.61, 1.];
    let top = [0.61, 0., 1., 0.37];
    let bottom = [0.61, 0.37, 1., 1.];
    assert_eq!(
        partition::remove(&[master, bottom, top]),
        [(2, [0., 0., 1., 0.37]), (1, [0., 0.37, 1., 1.])]
    );
    assert_eq!(
        partition::remove(&[bottom, top, master]),
        [(1, [0.61, 0., 1., 1.])]
    );
    assert!(partition::remove(&[master, top, [0.61, 0.38, 1., 1.]]).is_empty());
    assert!(partition::remove(&[top, master]).is_empty());
}

#[test]
fn pointer_dividers_follow_the_same_direction_from_either_side() {
    let [left, right] = halves(FULL, 0);
    let [tl, bl] = halves(left, 1);
    let [tr, br] = halves(right, 1);
    for delta in [-137., 25., 149.] {
        let mid = 0.5 + delta / 1000.;
        let cells = [tl, right, bl];
        assert_eq!(
            resize_edge(&cells, 0, delta, 1000., false),
            [
                (0, [0., 0., mid, 0.5]),
                (1, [mid, 0., 1., 1.]),
                (2, [0., 0.5, mid, 1.])
            ]
        );
        assert_eq!(
            resize_edge(&[tr, tl, br, bl], 0, delta, 1000., true),
            [(0, [mid, 0., 1., 0.5]), (1, [0., 0., mid, 0.5])]
        );
    }
    for (delta, span) in [
        (0., 1000.),
        (500., 1000.),
        (-501., 1000.),
        (10., f64::NAN),
        (1., 0.),
    ] {
        assert!(resize_edge(&[tl, bl], 1, delta, span, false).is_empty());
    }
    // A diagonal neighbor, an exterior edge, and an isolated tile have no divider.
    for cells in [&[tl, br][..], &[tr, br], &[tr]] {
        assert!(resize_edge(cells, 0, 10., 1000., false).is_empty());
    }
}

#[test]
fn malformed_partitions_cannot_be_edited() {
    let [left, right] = halves(FULL, 0);
    for bad in [
        FULL,
        left,
        [0., 0., 0., 1.],
        [0.3, 0., 0.2, 1.],
        [-0.1, 0., 0., 1.],
        [0., 0., 1., f64::INFINITY],
        [0., 0., f64::NAN, 1.],
    ] {
        let cells = [left, right, bad];
        assert!(!partition::disjoint(&cells));
        assert!(partition::insert(&cells, 1280., 800.).is_empty());
        assert!(partition::remove(&cells).is_empty());
        assert!(resize_edge(&cells, 0, 50., 1000., false).is_empty());
    }
}

// Independently check coverage by scanning the vertical strips between
// every pair of consecutive x boundaries. Within each strip, the ordered
// rows must touch exactly from top to bottom, even after many edits.
fn assert_partition(cells: &[Cell]) {
    assert!(partition::disjoint(cells), "{cells:?}");
    let mut edges: Vec<_> = cells.iter().flat_map(|c| [c[0], c[2]]).collect();
    edges.sort_unstable_by(f64::total_cmp);
    edges.dedup();
    assert_eq!(edges.first(), Some(&0.));
    assert_eq!(edges.last(), Some(&1.));
    for strip in edges.windows(2) {
        let mut rows: Vec<_> = cells
            .iter()
            .filter(|c| c[0] <= strip[0] && c[2] >= strip[1])
            .collect();
        rows.sort_unstable_by(|a, b| a[1].total_cmp(&b[1]));
        let mut y = 0.;
        for c in rows {
            assert_eq!(y, c[1], "{strip:?} in {cells:?}");
            y = c[3];
        }
        assert_eq!(y, 1., "{strip:?} in {cells:?}");
    }
}

#[test]
fn randomized_partitions_retain_exact_coverage() {
    // Fixed seed and no platform RNG so a failed sequence is reproducible.
    let mut state = 0xa5ad_1e5c_cafe_beefu64;
    let mut pick = |limit: usize| {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        (state >> 32) as usize % limit
    };
    for _ in 0..4096 {
        let mut cells = partition::preset(pick(12) + 1, [0, 1, 2, 3, 4, 6][pick(6)]);
        assert_partition(&cells);
        let width = (800 + pick(3000)) as f64;
        let height = (600 + pick(1500)) as f64;
        for _ in 0..8 {
            let n = cells.len();
            cells.swap(0, pick(n));
            match pick(4) {
                0 if n > 1 => {
                    let updates = partition::remove(&cells);
                    assert!(!updates.is_empty(), "{cells:?}");
                    for (i, c) in updates {
                        assert_ne!(i, 0);
                        cells[i] = c;
                    }
                    cells.swap_remove(0);
                }
                1 => {
                    let updates = partition::insert(&cells, width, height);
                    if !updates.is_empty() {
                        assert_eq!(updates.len(), 2);
                        assert_eq!(updates[1].0, cells.len());
                        cells[updates[0].0] = updates[0].1;
                        cells.push(updates[1].1);
                    }
                }
                _ => {
                    let axis = pick(2);
                    let leading = pick(2) == 1;
                    let delta = pick(401) as f64 - 200.;
                    let span = [width, height][axis];
                    let updates = resize_edge(&cells, axis, delta, span, leading);
                    for (i, c) in updates {
                        cells[i] = c;
                    }
                }
            }
            assert_partition(&cells);
        }
    }
}
