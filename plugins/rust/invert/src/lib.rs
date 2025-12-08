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

/// RGBA8, in place. Alpha is left alone.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn process(ptr: *mut u8, len: usize, _width: u32, _height: u32) -> i32 {
    let px = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    for p in px.chunks_exact_mut(4) {
        p[0] = 255 - p[0];
        p[1] = 255 - p[1];
        p[2] = 255 - p[2];
    }
    0
}
