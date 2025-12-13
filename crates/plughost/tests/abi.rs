mod common;

use common::{checker, plugin, wat_plugin};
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
    r.unwrap_err().downcast::<PluginError>().expect("a PluginError")
}

#[test]
fn invert_roundtrip() {
    let p = plugin("", &wat_plugin(INVERT));
    let orig = checker(8, 8);
    let mut px = orig.clone();
    p.process(&mut px, 8, 8).unwrap();
    assert_eq!(&px[..4], &[0, 128, 255, 255]);
    p.process(&mut px, 8, 8).unwrap();
    assert_eq!(px, orig);
}

#[test]
fn status_code_is_reported() {
    let p = plugin("", &wat_plugin("(i32.const 17)"));
    let mut px = checker(2, 2);
    match err_of(p.process(&mut px, 2, 2)) {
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
    match err_of(p.process(&mut px, 2, 2)) {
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
    match err_of(p.process(&mut px, 2, 2)) {
        PluginError::MissingExport { export: "alloc", .. } => {}
        e => panic!("unexpected {e}"),
    }
}

#[test]
fn plain_trap() {
    let p = plugin("", &wat_plugin("unreachable"));
    let mut px = checker(2, 2);
    assert!(matches!(err_of(p.process(&mut px, 2, 2)), PluginError::Trap { .. }));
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
    )
    .replacen(
        "(module",
        r#"(module (import "wasi_snapshot_preview1" "environ_sizes_get"
            (func $environ_sizes_get (param i32 i32) (result i32)))"#,
        1,
    );
    let p = plugin("", &wat);
    let mut px = checker(2, 2);
    p.process(&mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
}
