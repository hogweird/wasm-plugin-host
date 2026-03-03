#![allow(dead_code)]

use plughost::plugin::RunStats;
use plughost::{Manifest, Plugin, Policy};

/// A plugin in wat with the standard exports (bump allocator, no-op
/// dealloc) and `process_body` as the body of
/// `process(ptr, len, w, h) -> i32`.
pub fn wat_plugin(process_body: &str) -> String {
    format!(
        r#"(module
  (memory (export "memory") 1)
  (global $heap (mut i32) (i32.const 1024))
  (func (export "plugin_abi_version") (result i32) i32.const 1)
  (func (export "alloc") (param $len i32) (result i32)
    (local $p i32)
    (local.set $p (global.get $heap))
    (if (i32.gt_u (i32.add (local.get $p) (local.get $len))
                  (i32.mul (memory.size) (i32.const 65536)))
      (then
        (if (i32.eq (memory.grow (i32.add (i32.shr_u (local.get $len) (i32.const 16)) (i32.const 1)))
                    (i32.const -1))
          (then (return (i32.const 0))))))
    (global.set $heap (i32.add (local.get $p) (local.get $len)))
    (local.get $p))
  (func (export "dealloc") (param i32 i32))
  (func (export "process") (param $ptr i32) (param $len i32) (param $w i32) (param $h i32) (result i32)
    {process_body}))"#
    )
}

/// Add `wasi_snapshot_preview1` imports to a module from [`wat_plugin`].
/// Each one is (name, signature) and gets `$name` as its function id:
/// `with_wasi(wat, &[("fd_write", "(param i32 i32 i32 i32) (result i32)")])`
pub fn with_wasi(wat: String, imports: &[(&str, &str)]) -> String {
    let decls: String = imports
        .iter()
        .map(|(name, sig)| {
            format!("\n  (import \"wasi_snapshot_preview1\" \"{name}\" (func ${name} {sig}))")
        })
        .collect();
    wat.replacen("(module", &format!("(module{decls}"), 1)
}

pub fn manifest(extra: &str) -> Manifest {
    Manifest::parse(&format!(
        "name = \"test\"\nversion = \"0.0.0\"\nentry = \"test.wasm\"\n{extra}"
    ))
    .unwrap()
}

pub fn plugin(caps: &str, wat: &str) -> Plugin {
    Plugin::from_parts(manifest(caps), wat.as_bytes()).unwrap()
}

/// small rgba test image
pub fn checker(w: u32, h: u32) -> Vec<u8> {
    let mut v = Vec::with_capacity((w * h * 4) as usize);
    for y in 0..h {
        for x in 0..w {
            let c = if (x + y) % 2 == 0 { 255 } else { 0 };
            v.extend_from_slice(&[c, c / 2, 0, 255]);
        }
    }
    v
}

/// fresh empty directory under the system temp dir
pub fn tempdir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("plughost-test-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// run with everything the manifest asks for granted
pub fn run(p: &Plugin, px: &mut [u8], w: u32, h: u32) -> anyhow::Result<RunStats> {
    let policy = Policy {
        grant_requested: true,
        ..Policy::default()
    };
    let granted = p.resolve(&policy)?;
    p.process(&granted, px, w, h)
}
