//! Guest side of the plughost filter ABI.
//!
//! A plugin exports `memory`, `plugin_abi_version`, `alloc`, `dealloc`,
//! `process` and, if its manifest declares params, `configure`. The host
//! allocates a buffer inside the plugin, copies RGBA8 pixels in, calls
//! `process(ptr, len, width, height)` and copies the result back out.
//!
//! ```ignore
//! fn invert(img: &mut plugin_abi::Image) -> Result<(), i32> { ... }
//! plugin_abi::export_filter!(invert);
//! ```

use std::alloc::Layout;
use std::str::FromStr;
use std::sync::OnceLock;

/// Bumped whenever the export signatures change.
pub const ABI_VERSION: i32 = 1;

pub mod status {
    pub const OK: i32 = 0;
    /// len doesn't match width * height * 4, or null pointer
    pub const BAD_INPUT: i32 = 1;
    /// a param is missing, unparseable or out of range
    pub const BAD_PARAM: i32 = 2;
    /// plugin specific failures start here
    pub const PLUGIN_ERROR: i32 = 16;
}

/// `key=value` pairs from the host's `configure` call.
#[derive(Debug, Default)]
pub struct Params(Vec<(String, String)>);

impl Params {
    pub fn parse(text: &str) -> Params {
        Params(
            text.lines()
                .filter_map(|l| l.split_once('='))
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        )
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    }

    /// `key` parsed as T, `default` if absent, BAD_PARAM if it doesn't parse
    pub fn get_or<T: FromStr>(&self, key: &str, default: T) -> Result<T, i32> {
        match self.get(key) {
            None => Ok(default),
            Some(v) => v.parse().map_err(|_| status::BAD_PARAM),
        }
    }
}

static PARAMS: OnceLock<Params> = OnceLock::new();
static NO_PARAMS: Params = Params(Vec::new());

pub struct Image<'a> {
    pub width: u32,
    pub height: u32,
    /// RGBA8, row major, no padding
    pub data: &'a mut [u8],
    pub params: &'a Params,
}

impl<'a> Image<'a> {
    pub fn new(width: u32, height: u32, data: &'a mut [u8]) -> Image<'a> {
        Image {
            width,
            height,
            data,
            params: &NO_PARAMS,
        }
    }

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
        params: PARAMS.get().unwrap_or(&NO_PARAMS),
    };
    match f(&mut img) {
        Ok(()) => status::OK,
        Err(code) => code,
    }
}

/// # Safety
/// `ptr..ptr+len` must be a live allocation from [`alloc`].
pub unsafe fn configure(ptr: *const u8, len: usize) -> i32 {
    if ptr.is_null() {
        return status::BAD_INPUT;
    }
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    let Ok(text) = std::str::from_utf8(bytes) else {
        return status::BAD_PARAM;
    };
    // first call wins; the host only calls it once per instance anyway
    let _ = PARAMS.set(Params::parse(text));
    status::OK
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
        pub unsafe extern "C" fn configure(ptr: *const u8, len: usize) -> i32 {
            unsafe { $crate::configure(ptr, len) }
        }

        #[unsafe(no_mangle)]
        pub unsafe extern "C" fn process(ptr: *mut u8, len: usize, width: u32, height: u32) -> i32 {
            unsafe { $crate::run(ptr, len, width, height, $f) }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn params() {
        let p = Params::parse("radius=4\nname=x=y\njunk\n");
        assert_eq!(p.get("radius"), Some("4"));
        assert_eq!(p.get("name"), Some("x=y"));
        assert_eq!(p.get_or("radius", 1u32), Ok(4));
        assert_eq!(p.get_or("missing", 1u32), Ok(1));
        assert_eq!(p.get_or::<u32>("name", 1), Err(status::BAD_PARAM));
    }
}
