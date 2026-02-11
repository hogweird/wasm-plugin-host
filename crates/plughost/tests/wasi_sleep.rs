mod common;

use std::time::{Duration, Instant};

use common::{checker, plugin, run, wat_plugin};

/// poll_oneoff with one relative clock subscription of `secs` seconds;
/// byte 0 = errno
fn sleep_probe(secs: u64) -> String {
    let body = format!(
        r#"
        ;; subscription at 0: userdata, tag=clock, id=monotonic, timeout, precision, flags=0
        (i64.store (i32.const 0) (i64.const 7))
        (i32.store8 (i32.const 8) (i32.const 0))
        (i32.store (i32.const 16) (i32.const 1))
        (i64.store (i32.const 24) (i64.const {ns}))
        (i64.store (i32.const 32) (i64.const 0))
        (i32.store16 (i32.const 40) (i32.const 0))
        (i32.store8 (local.get $ptr)
          (call $poll_oneoff (i32.const 0) (i32.const 64) (i32.const 1) (i32.const 128)))
        (i32.const 0)"#,
        ns = secs * 1_000_000_000
    );
    wat_plugin(&body).replacen(
        "(module",
        r#"(module (import "wasi_snapshot_preview1" "poll_oneoff"
            (func $poll_oneoff (param i32 i32 i32 i32) (result i32)))"#,
        1,
    )
}

#[test]
fn sleeping_does_not_dodge_the_fuel_budget() {
    // tiny fuel budget, long sleep: must come back fast either way
    let p = plugin("[capabilities]\nfuel = 10000", &sleep_probe(3));
    let mut px = checker(2, 2);
    let t = Instant::now();
    let _ = run(&p, &mut px, 2, 2);
    assert!(
        t.elapsed() < Duration::from_secs(1),
        "slept {:?}",
        t.elapsed()
    );
    assert_eq!(px[0], 52, "expected ENOSYS");
}
