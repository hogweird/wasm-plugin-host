mod common;

use common::{checker, plugin, run, wat_plugin, with_wasi};
use plughost::PluginError;

const INVERT: &str = r#"
    (local $i i32)
    (block $done
      (loop $next
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        ;; leave every 4th byte (alpha) alone
        (if (i32.ne (i32.and (local.get $i) (i32.const 3)) (i32.const 3))
          (then
            (i32.store8 (i32.add (local.get $ptr) (local.get $i))
              (i32.sub (i32.const 255)
                (i32.load8_u (i32.add (local.get $ptr) (local.get $i)))))))
        (local.set $i (i32.add (local.get $i) (i32.const 1)))
        (br $next)))
    (i32.const 0)"#;

fn err_of(r: anyhow::Result<plughost::plugin::RunStats>) -> PluginError {
    r.unwrap_err()
        .downcast::<PluginError>()
        .expect("a PluginError")
}

#[test]
fn invert_roundtrip() {
    let p = plugin("", &wat_plugin(INVERT));
    let orig = checker(8, 8);
    let mut px = orig.clone();
    run(&p, &mut px, 8, 8).unwrap();
    assert_eq!(&px[..4], &[0, 128, 255, 255]);
    run(&p, &mut px, 8, 8).unwrap();
    assert_eq!(px, orig);
}

#[test]
fn status_code_is_reported() {
    let p = plugin("", &wat_plugin("(i32.const 17)"));
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        PluginError::Status { code: 17, .. } => {}
        e => panic!("unexpected {e}"),
    }
}

#[test]
fn wrong_abi_version() {
    let wat = wat_plugin("(i32.const 0)").replace(
        r#"(func (export "plugin_abi_version") (result i32) i32.const 1)"#,
        r#"(func (export "plugin_abi_version") (result i32) i32.const 7)"#,
    );
    let p = plugin("", &wat);
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        PluginError::AbiMismatch { found: 7, .. } => {}
        e => panic!("unexpected {e}"),
    }
}

#[test]
fn missing_export() {
    let wat = r#"(module (memory (export "memory") 1)
        (func (export "plugin_abi_version") (result i32) i32.const 1))"#;
    let p = plugin("", wat);
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        PluginError::MissingExport {
            export: "alloc", ..
        } => {}
        e => panic!("unexpected {e}"),
    }
}

#[test]
fn plain_trap() {
    let p = plugin("", &wat_plugin("unreachable"));
    let mut px = checker(2, 2);
    assert!(matches!(
        err_of(run(&p, &mut px, 2, 2)),
        PluginError::Trap { .. }
    ));
}

#[test]
fn non_wasi_imports_are_rejected_up_front() {
    let wat = wat_plugin("(i32.const 0)").replacen(
        "(module",
        r#"(module (import "env" "steal_keys" (func (param i32)))"#,
        1,
    );
    let err = plughost::Plugin::from_parts(common::manifest(""), wat.as_bytes())
        .err()
        .expect("should refuse to load");
    match err.downcast_ref::<PluginError>() {
        Some(PluginError::UnsupportedImport { module, name, .. }) => {
            assert_eq!(module, "env");
            assert_eq!(name, "steal_keys");
        }
        _ => panic!("unexpected {err:#}"),
    }
}

#[test]
fn wasi_imports_link() {
    // environ_sizes_get with nothing granted reports zero variables
    let wat = wat_plugin(
        r#"
        (drop (call $environ_sizes_get (i32.const 0) (i32.const 4)))
        (i32.store8 (local.get $ptr) (i32.load (i32.const 0)))
        (i32.const 0)"#,
    );
    let wat = with_wasi(
        wat,
        &[("environ_sizes_get", "(param i32 i32) (result i32)")],
    );
    let p = plugin("", &wat);
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
}

#[test]
fn stderr_is_captured() {
    // fd_write(2, iovec{ptr=16, len=5}) where 16.. holds "oops\n", then fail
    let wat = wat_plugin(
        r#"
        (i32.store (i32.const 0) (i32.const 16))
        (i32.store (i32.const 4) (i32.const 5))
        (drop (call $fd_write (i32.const 2) (i32.const 0) (i32.const 1) (i32.const 8)))
        (i32.const 20)"#,
    )
    .replacen(
        "(module",
        r#"(module (import "wasi_snapshot_preview1" "fd_write"
            (func $fd_write (param i32 i32 i32 i32) (result i32)))
          (data (i32.const 16) "oops\n")"#,
        1,
    );
    let p = plugin("", &wat);
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        e @ PluginError::Status { code: 20, .. } => {
            let msg = e.to_string();
            assert!(msg.ends_with("plugin stderr:\n  | oops"), "{msg}");
        }
        e => panic!("unexpected {e}"),
    }
}

const CONFIGURE: &str = r#"
  (global $cfg_ptr (mut i32) (i32.const 0))
  (global $cfg_len (mut i32) (i32.const 0))
  (func (export "configure") (param i32 i32) (result i32)
    (global.set $cfg_ptr (local.get 0))
    (global.set $cfg_len (local.get 1))
    (i32.const 0))"#;

#[test]
fn params_reach_configure() {
    // process copies the first bytes of the configure text into the image
    let wat = wat_plugin(
        r#"
        (memory.copy (local.get $ptr) (global.get $cfg_ptr) (i32.const 8))
        (i32.const 0)"#,
    )
    .replacen("(module", &format!("(module {CONFIGURE}"), 1);
    let m = common::manifest("[params]\nradius = 2");
    let mut p = plughost::Plugin::from_parts(m, wat.as_bytes()).unwrap();
    let mut px = checker(4, 4);
    run(&p, &mut px, 4, 4).unwrap();
    assert_eq!(&px[..8], b"radius=2");

    p.set_param("radius", "9").unwrap();
    run(&p, &mut px, 4, 4).unwrap();
    assert_eq!(&px[..8], b"radius=9");

    let err = p.set_param("raduis", "9").unwrap_err().to_string();
    assert!(
        err.contains("has no param 'raduis' (it has: radius)"),
        "{err}"
    );
}

#[test]
fn params_without_configure_export() {
    let m = common::manifest("[params]\nradius = 2");
    let p = plughost::Plugin::from_parts(m, wat_plugin("(i32.const 0)").as_bytes()).unwrap();
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        PluginError::MissingExport {
            export: "configure",
            ..
        } => {}
        e => panic!("unexpected {e}"),
    }
}

#[test]
fn alloc_pointing_outside_memory() {
    // a "bump allocator" that hands out an address past the end of memory
    let wat = wat_plugin("(i32.const 0)").replace(
        "(global $heap (mut i32) (i32.const 1024))",
        "(global $heap (mut i32) (i32.const 0x7fff0000))",
    );
    let p = plugin("", &wat);
    let mut px = checker(2, 2);
    match err_of(run(&p, &mut px, 2, 2)) {
        e @ PluginError::BadPointer { .. } => {
            assert!(e.to_string().contains("alloc returned 0x7fff0000"), "{e}");
        }
        e => panic!("unexpected {e}"),
    }
}
