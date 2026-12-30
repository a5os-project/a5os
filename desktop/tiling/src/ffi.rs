//! ABI for A5Tiling-1.0.gir. GI lends length-delimited arrays for one call
//! and supplies the out lengths. Never retain pointers or return Rust-owned
//! memory to GJS. Only numbers cross this boundary, never window handles.

use std::{
    mem::{MaybeUninit, size_of_val},
    ptr, slice,
};

// Keep work and allocation bounded even for a malformed request from GJS.
const MAX_WINDOWS: usize = 16_384;

// SAFETY: GI passes a readable array of len doubles, possibly NULL if empty.
// Borrow it only for the duration of the incoming call.
unsafe fn rows<'a>(data: *const f64, len: u32) -> &'a [[f64; 4]] {
    if data.is_null() || !len.is_multiple_of(4) || len as usize > MAX_WINDOWS * 4 {
        return &[];
    }
    unsafe { slice::from_raw_parts(data.cast(), len as usize / 4) }
}

fn export(values: &[f64]) -> *mut f64 {
    // SAFETY: g_memdup2 copies the initialized bytes of the slice. GI owns
    // the copy (transfer full), and releases it with g_free.
    unsafe { glib_sys::g_memdup2(values.as_ptr().cast(), size_of_val(values)).cast() }
}

// Each changed window is addressed by index in the borrowed input, so Shell
// can validate only the affected clients before committing the entire change.
fn placements(changes: Vec<super::Placement>, length: &mut MaybeUninit<u32>) -> *mut f64 {
    let values: Vec<_> = changes
        .into_iter()
        .flat_map(|(i, [x, y, r, b])| [i as f64, x, y, r, b])
        .collect();
    length.write(values.len() as u32);
    export(&values)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_frame(data: *const f64, len: u32, gap: f64) -> *mut f64 {
    match unsafe { rows(data, len) } {
        &[cell, area] => export(&super::frame(cell, area, gap)),
        _ => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_fit(data: *const f64, len: u32, center: i32) -> *mut f64 {
    match unsafe { rows(data, len) } {
        &[rect, area] => export(&super::fit(rect, area, center != 0)),
        _ => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_detach(data: *const f64, len: u32, x: f64, y: f64) -> *mut f64 {
    match unsafe { rows(data, len) } {
        &[rect, saved, area] => export(&super::detach(rect, saved, area, x, y)),
        _ => ptr::null_mut(),
    }
}

#[unsafe(no_mangle)]
extern "C" fn a5_tiling_layout(
    count: u32,
    columns: i32,
    toggle: i32,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    if count as usize > MAX_WINDOWS {
        length.write(0);
        return ptr::null_mut();
    }
    let cells = super::layout(count as usize, columns != 0, toggle != 0);
    length.write(count * 4);
    export(cells.as_flattened())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_split(
    data: *const f64,
    len: u32,
    tiled: i32,
    columns: i32,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    placements(super::split(cells, tiled != 0, columns != 0), length)
}

#[unsafe(no_mangle)]
extern "C" fn a5_tiling_snap_zone(x: f64, y: f64, width: f64, height: f64) -> u32 {
    super::snap_zone(x, y, width, height)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_snap(data: *const f64, len: u32, zone: u32) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    export(&super::snap(zone, cells))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_resize(
    data: *const f64,
    len: u32,
    axis: u32,
    delta: f64,
    span: f64,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    placements(super::resize(cells, axis as usize, delta, span), length)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_nearest(data: *const f64, len: u32, direction: u32) -> i32 {
    let rects = unsafe { rows(data, len) };
    super::nearest(rects, direction).map_or(-1, |i| i as i32)
}

#[unsafe(no_mangle)]
extern "C" fn a5_tiling_preset(count: u32, mode: u32, length: &mut MaybeUninit<u32>) -> *mut f64 {
    if count as usize > MAX_WINDOWS {
        length.write(0);
        return ptr::null_mut();
    }
    let cells = super::partition::preset(count as usize, mode);
    length.write(cells.len() as u32 * 4);
    export(cells.as_flattened())
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_disjoint(data: *const f64, len: u32) -> i32 {
    let cells = unsafe { rows(data, len) };
    i32::from(cells.len() * 4 == len as usize && super::partition::disjoint(cells))
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_insert(
    data: *const f64,
    len: u32,
    width: f64,
    height: f64,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    if cells.len() * 4 != len as usize || cells.len() >= MAX_WINDOWS {
        length.write(0);
        return ptr::null_mut();
    }
    placements(super::partition::insert(cells, width, height), length)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_remove(
    data: *const f64,
    len: u32,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    placements(super::partition::remove(cells), length)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_tiling_resize_edge(
    data: *const f64,
    len: u32,
    axis: u32,
    delta: f64,
    span: f64,
    leading: i32,
    length: &mut MaybeUninit<u32>,
) -> *mut f64 {
    let cells = unsafe { rows(data, len) };
    placements(
        super::resize_edge(cells, axis as usize, delta, span, leading != 0),
        length,
    )
}
