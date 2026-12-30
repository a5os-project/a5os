use super::*;
use gdk4_sys::*;

#[test]
fn mru_collapses_dialogs_and_moves_focus_to_front() {
    let ids = [12, 12, 19, 44, 19, 5];
    assert_eq!(order(&ids, 19, false), (vec![2, 0, 3, 5], 1));
    assert_eq!(order(&ids, 19, true), (vec![2, 0, 3, 5], 3));
    assert_eq!(order(&ids, -1, false), (vec![0, 2, 3, 5], 0));
    assert_eq!(order(&ids, 99, true), (vec![0, 2, 3, 5], 3));
    assert_eq!(order(&[12, 12], 12, false), (vec![0], 0));
    assert_eq!(order(&[], -1, true), (vec![], 0));
}

#[test]
fn familiar_grid_shapes_and_large_text() {
    for (width, height, count, columns, rows) in [
        (1440, 900, 3, 3, 1),
        (1440, 900, 11, 4, 3),
        (1440, 900, 20, 5, 4),
        (800, 600, 20, 4, 4),
        (1920, 1080, 45, 8, 5),
        (3440, 1440, 300, 8, 5),
    ] {
        let grid = layout(width, height, 1, count, 25);
        assert_eq!((grid.columns, grid.rows), (columns, rows));
        let scaled = layout(width * 2, height * 2, 2, count, 50);
        assert_eq!(
            scaled,
            Grid {
                width: grid.width * 2,
                height: grid.height * 2,
                ..grid
            }
        );
    }
    let large = layout(800, 600, 1, 20, 48);
    assert_eq!((large.columns, large.rows), (4, 4));
    assert!(large.height < layout(800, 600, 1, 20, 25).height);
}

#[test]
fn selected_card_stays_loaded_and_the_last_page_stays_full() {
    for (width, height) in [(360, 640), (800, 600), (1440, 900), (3840, 2160)] {
        for count in 1..=128 {
            let Grid { columns, rows, .. } = layout(width, height, 1, count, 26);
            assert!((1..=8).contains(&columns) && (1..=5).contains(&rows));
            let total = (count - 1) / columns + 1;
            assert!(rows <= total);
            for index in 0..count {
                for first in [0, total / 2, total + 1] {
                    let [start, end, row, column] = viewport(count, index, columns, rows, first);
                    assert!(start >= 0 && end <= total && end - start == rows);
                    assert!((start..end).contains(&row));
                    assert_eq!(row * columns + column, index);
                    if (first..first + rows).contains(&row) && first + rows <= total {
                        assert_eq!(start, first);
                    }
                }
            }
        }
    }
}

#[test]
fn preview_fits_without_upscaling_or_distortion() {
    assert_eq!(preview(1920., 1080., 320, 202), [320, 180]);
    assert_eq!(preview(360., 675., 320, 202), [108, 202]);
    assert_eq!(preview(48., 32., 320, 202), [48, 32]);
    assert_eq!(preview(1., 4000., 320, 202), [1, 202]);
    assert_eq!(preview(0., 0., 320, 202), [0, 0]);
}

#[test]
fn movement_wraps_horizontally_and_tracks_centered_rows() {
    let step = |i, key| navigate(10, i, 4, 3, key, false);
    assert_eq!(step(0, GDK_KEY_Left), 9);
    assert_eq!(step(9, GDK_KEY_KP_Right), 0);
    assert_eq!(step(0, GDK_KEY_Up), 0);
    assert_eq!(step(4, GDK_KEY_Down), 8);
    assert_eq!(step(6, GDK_KEY_KP_Down), 9);
    assert_eq!(step(9, GDK_KEY_KP_Up), 6);
    assert_eq!(step(9, GDK_KEY_Down), 9);
    assert_eq!(navigate(10, 0, 4, 3, GDK_KEY_Right, true), 9);
    assert_eq!(navigate(10, 9, 4, 3, GDK_KEY_KP_Left, true), 0);
    assert_eq!(cycle(1, 0, false), 0);
    assert_eq!(cycle(1, 0, true), 0);
}

#[test]
fn page_jumps_clamp_and_unhandled_keys_go_to_shell() {
    let step = |i, key| navigate(45, i, 8, 5, key, false);
    assert_eq!(step(1, GDK_KEY_Page_Down), 41);
    assert_eq!(step(41, GDK_KEY_KP_Page_Down), 44);
    assert_eq!(step(44, GDK_KEY_KP_Page_Up), 4);
    assert_eq!(step(4, GDK_KEY_Page_Up), 0);
    assert_eq!(step(5, GDK_KEY_KP_Home), 0);
    assert_eq!(step(5, GDK_KEY_End), 44);
    assert_eq!(step(5, GDK_KEY_Escape), -1);
    assert_eq!(step(5, GDK_KEY_Return), -1);
}

#[test]
fn invalid_geometry_cannot_panic_in_shell() {
    for n in [i32::MIN, -1, 0, 1, i32::MAX] {
        let grid = layout(n, n, 0, n, n);
        assert!(grid.width > 0 && grid.height > 0);
        layout(n, n, n, n, n);
        viewport(n, n, n, n, n);
        cycle(n, n, true);
        navigate(n, n.saturating_sub(1), n, n, GDK_KEY_Down, false);
    }
}
