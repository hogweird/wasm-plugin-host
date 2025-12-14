mod common;

use common::{checker, manifest, wat_plugin};
use plughost::{Plugin, Policy};

/// first byte: 1 if the realtime clock reads anything after the epoch
fn clock_probe() -> String {
    wat_plugin(
        r#"
        (drop (call $clock_time_get (i32.const 0) (i64.const 1) (i32.const 0)))
        (i32.store8 (local.get $ptr) (i64.ne (i64.load (i32.const 0)) (i64.const 0)))
        (i32.const 0)"#,
    )
    .replacen(
        "(module",
        r#"(module (import "wasi_snapshot_preview1" "clock_time_get"
            (func $clock_time_get (param i32 i64 i32) (result i32)))"#,
        1,
    )
}

fn probe(caps: &str, policy: &Policy) -> u8 {
    let p = Plugin::from_parts(manifest(caps), clock_probe().as_bytes()).unwrap();
    let granted = p.resolve(policy).unwrap();
    let mut px = checker(2, 2);
    p.process(&granted, &mut px, 2, 2).unwrap();
    px[0]
}

#[test]
fn frozen_without_the_capability() {
    assert_eq!(probe("", &Policy::default()), 0);
}

#[test]
fn real_time_when_granted() {
    let mut policy = Policy::default();
    policy.allow("clock").unwrap();
    assert_eq!(probe("[capabilities]\nclock = true", &policy), 1);
}

#[test]
fn granting_alone_is_not_enough() {
    // user allows the clock but the manifest never asked for it
    let mut policy = Policy::default();
    policy.allow("clock").unwrap();
    assert_eq!(probe("", &policy), 0);
}
