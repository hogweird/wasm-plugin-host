mod common;

use common::{run, checker, manifest, tempdir, wat_plugin};
use plughost::Plugin;

const IMPORTS: &str = r#"(module
  (import "wasi_snapshot_preview1" "fd_prestat_get"
    (func $fd_prestat_get (param i32 i32) (result i32)))"#;

/// first byte = errno of fd_prestat_get(3): 0 if something is preopened
fn prestat_probe() -> String {
    wat_plugin(
        r#"
        (i32.store8 (local.get $ptr) (call $fd_prestat_get (i32.const 3) (i32.const 0)))
        (i32.const 0)"#,
    )
    .replacen("(module", IMPORTS, 1)
}

#[test]
fn nothing_preopened_by_default() {
    let p = Plugin::from_parts(manifest(""), prestat_probe().as_bytes()).unwrap();
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 8, "expected EBADF");
}

#[test]
fn requested_dir_is_preopened() {
    let dir = tempdir("preopen");
    std::fs::create_dir_all(dir.join("data")).unwrap();
    let m = manifest("[[capabilities.fs]]\nguest = \"/data\"\ndefault = \"data\"");
    let mut p = Plugin::from_parts(m, prestat_probe().as_bytes()).unwrap();
    p.base_dir = dir;
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
}
