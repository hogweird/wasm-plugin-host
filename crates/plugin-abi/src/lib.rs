//! Guest side of the plughost filter ABI.
//!
//! A plugin exports `memory`, `plugin_abi_version`, `alloc`, `dealloc` and
//! `process`. The host
//! allocates a buffer inside the plugin, copies RGBA8 pixels in, calls
//! `process(ptr, len, width, height)` and copies the result back out.
//!
//! ```ignore
//! fn invert(img: &mut plugin_abi::Image) -> Result<(), i32> { ... }
//! plugin_abi::export_filter!(invert);
//! ```

use std::alloc::Layout;

/// Bumped whenever the export signatures change.
pub const ABI_VERSION: i32 = 1;

pub mod status {
    pub const OK: i32 = 0;
    /// len doesn't match width * height * 4, or null pointer
    pub const BAD_INPUT: i32 = 1;
    /// plugin specific failures start here
    pub const PLUGIN_ERROR: i32 = 16;
}

pub struct Image<'a> {
    pub width: u32,
    pub height: u32,
    /// RGBA8, row major, no padding
    pub data: &'a mut [u8],
}

impl Image<'_> {
    pub fn pixels(&mut self) -> std::slice::ChunksExactMut<'_, u8> {
        self.data.chunks_exact_mut(4)
    }
}

pub fn alloc(len: usize) -> *mut u8 {
    if len == 0 {
        return std::ptr::null_mut();
    }
    match Layout::from_size_align(len, 1) {
        Ok(layout) => unsafe { std::alloc::alloc(layout) },
        Err(_) => std::ptr::null_mut(),
    }
}

/// # Safety
/// `ptr` must come from [`alloc`] with the same `len`.
pub unsafe fn dealloc(ptr: *mut u8, len: usize) {
    if ptr.is_null() || len == 0 {
        return;
    }
    unsafe { std::alloc::dealloc(ptr, Layout::from_size_align_unchecked(len, 1)) }
}

/// # Safety
/// `ptr..ptr+len` must be a live allocation from [`alloc`].
pub unsafe fn run(
    ptr: *mut u8,
    len: usize,
    width: u32,
    height: u32,
    f: fn(&mut Image) -> Result<(), i32>,
) -> i32 {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4));
    if ptr.is_null() || expected != Some(len) {
        return status::BAD_INPUT;
    }
    let data = unsafe { std::slice::from_raw_parts_mut(ptr, len) };
    let mut img = Image {
        width,
        height,
        data,
    };
    match f(&mut img) {
        Ok(()) => status::OK,
        Err(code) => code,
    }
}

#[macro_export]
macro_rules! export_filter {
    ($f:path) => {
        #[unsafe(no_mangle)]
        pub extern "C" fn plugin_abi_version() -> i32 {
            $crate::ABI_VERSION
        }

        #[unsafe(no_mangle)]
        pub extern "C" fn alloc(len: usize) -> *mut u8 {
            $crate::alloc(len)
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn dealloc(ptr: *mut u8, len: usize) {
            unsafe { $crate::dealloc(ptr, len) }
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn process(ptr: *mut u8, len: usize, width: u32, height: u32) -> i32 {
            unsafe { $crate::run(ptr, len, width, height, $f) }
        }
    };
}
