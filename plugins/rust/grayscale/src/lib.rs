use std::alloc::{Layout, alloc as sys_alloc, dealloc as sys_dealloc};

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    let layout = Layout::from_size_align(len, 1).unwrap();
    unsafe { sys_alloc(layout) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe { sys_dealloc(ptr, Layout::from_size_align_unchecked(len, 1)) }
}

/// RGBA8, in place.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn process(ptr: *mut u8, len: usize, _width: u32, _height: u32) -> i32 {
    let px = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    for p in px.chunks_exact_mut(4) {
        // rec.601 weights scaled by 256
        let y = (77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8;
        p[0] = y as u8;
        p[1] = y as u8;
        p[2] = y as u8;
    }
    0
}
