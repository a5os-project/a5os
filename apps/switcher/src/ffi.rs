//! ABI for A5Switcher-1.0.gir. GI owns every returned array (transfer full).
use std::{
    mem::{MaybeUninit, size_of_val},
    ptr, slice,
};

fn export(values: &[i32]) -> *mut i32 {
    // SAFETY: g_memdup2 copies initialized integers. GI releases the copy with g_free.
    unsafe { glib_sys::g_memdup2(values.as_ptr().cast(), size_of_val(values)).cast() }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn a5_switcher_order(
    ids: *const u32,
    len: u32,
    focus: i64,
    backward: i32,
    length: &mut MaybeUninit<u32>,
    initial: &mut MaybeUninit<u32>,
) -> *mut u32 {
    // Bound the allocation even if a caller supplies a malformed length.
    if ids.is_null() || len == 0 || len > 65_536 {
        length.write(0);
        initial.write(0);
        return ptr::null_mut();
    }
    // SAFETY: GI lends len initialized window sequence numbers for this call.
    let ids = unsafe { slice::from_raw_parts(ids, len as usize) };
    let (indices, selected) = super::order(ids, focus, backward != 0);
    length.write(indices.len() as u32);
    initial.write(selected);
    // SAFETY: same ownership as export, with unsigned indices.
    unsafe { glib_sys::g_memdup2(indices.as_ptr().cast(), size_of_val(indices.as_slice())).cast() }
}

#[unsafe(no_mangle)]
extern "C" fn a5_switcher_layout(
    width: i32,
    height: i32,
    scale: i32,
    count: i32,
    counter: i32,
) -> *mut i32 {
    let grid = super::layout(width, height, scale, count, counter);
    export(&[
        grid.columns,
        grid.rows,
        grid.width,
        grid.height,
        i32::from(grid.compact),
    ])
}

#[unsafe(no_mangle)]
extern "C" fn a5_switcher_preview(w: f64, h: f64, width: i32, height: i32) -> *mut i32 {
    export(&super::preview(w, h, width, height))
}

#[unsafe(no_mangle)]
extern "C" fn a5_switcher_viewport(
    count: i32,
    index: i32,
    columns: i32,
    rows: i32,
    first: i32,
) -> *mut i32 {
    export(&super::viewport(count, index, columns, rows, first))
}

#[unsafe(no_mangle)]
extern "C" fn a5_switcher_cycle(count: i32, index: i32, backward: i32) -> i32 {
    super::cycle(count, index, backward != 0)
}

#[unsafe(no_mangle)]
extern "C" fn a5_switcher_navigate(
    count: i32,
    index: i32,
    columns: i32,
    rows: i32,
    key: i32,
    rtl: i32,
) -> i32 {
    super::navigate(count, index, columns, rows, key, rtl != 0)
}
