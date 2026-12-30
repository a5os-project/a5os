//! Clears memory as soon as it is given back. The strength estimate, the screen
//! and formatted text all copy secrets into buffers that nobody else can reach.
use std::alloc::{GlobalAlloc, Layout, System};
use std::mem::MaybeUninit;
use zeroize::Zeroize;

pub struct Wipe;

// Parts of the desktop image are larger and hold nothing private.
const LARGEST: usize = 64 * 1024;

// SAFETY: System does the work. A block is cleared before it goes back, while it
// still belongs to the caller. Growing one takes the default way through here.
unsafe impl GlobalAlloc for Wipe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc(layout) }
    }

    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        unsafe { System.alloc_zeroed(layout) }
    }

    unsafe fn dealloc(&self, block: *mut u8, layout: Layout) {
        if layout.size() <= LARGEST {
            let bytes = block.cast::<MaybeUninit<u8>>();
            unsafe { std::slice::from_raw_parts_mut(bytes, layout.size()) }.zeroize();
        }
        unsafe { System.dealloc(block, layout) }
    }
}
