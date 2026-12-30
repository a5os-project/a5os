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
