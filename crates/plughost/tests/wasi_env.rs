mod common;

use common::{checker, plugin, run, wat_plugin, with_wasi};

/// writes the number of visible env vars into the first byte
fn env_count_probe() -> String {
    let wat = wat_plugin(
        r#"
        (drop (call $environ_sizes_get (i32.const 0) (i32.const 4)))
        (i32.store8 (local.get $ptr) (i32.load (i32.const 0)))
        (i32.const 0)"#,
    );
    with_wasi(
        wat,
        &[("environ_sizes_get", "(param i32 i32) (result i32)")],
    )
}

#[test]
fn no_env_unless_asked() {
    let p = plugin("", &env_count_probe());
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
}

#[test]
fn only_named_vars() {
    // PATH is set pretty much everywhere tests run
    let p = plugin(
        "[capabilities]\nenv = [\"PATH\", \"PLUGHOST_SURELY_NOT_SET\"]",
        &env_count_probe(),
    );
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 1);
}
