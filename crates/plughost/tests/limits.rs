mod common;

use common::{checker, plugin, run, wat_plugin};
use plughost::PluginError;

#[test]
fn infinite_loop_runs_out_of_fuel() {
    let p = plugin(
        "[capabilities]\nfuel = 100000",
        &wat_plugin("(loop $forever (br $forever)) (i32.const 0)"),
    );
    let mut px = checker(4, 4);
    let err = run(&p, &mut px, 4, 4).unwrap_err();
    match err.downcast_ref::<PluginError>() {
        Some(PluginError::OutOfFuel { budget: 100000, .. }) => {}
        _ => panic!("unexpected {err:#}"),
    }
}

#[test]
fn fuel_used_is_reported() {
    let p = plugin("", &wat_plugin("(i32.const 0)"));
    let mut px = checker(4, 4);
    let stats = run(&p, &mut px, 4, 4).unwrap();
    assert!(stats.fuel_used > 0);
    assert!(stats.fuel_used < 1000, "{}", stats.fuel_used);
}

#[test]
fn growing_past_the_limit() {
    // ask for 64 more pages (4 MiB) with a 1 MiB cap, trap if refused
    let body = r#"
        (if (i32.eq (memory.grow (i32.const 64)) (i32.const -1)) (then unreachable))
        (i32.const 0)"#;
    let p = plugin("[capabilities]\nmemory = \"1MiB\"", &wat_plugin(body));
    let mut px = checker(4, 4);
    let err = run(&p, &mut px, 4, 4).unwrap_err();
    match err.downcast_ref::<PluginError>() {
        Some(PluginError::MemoryLimit { wanted, limit, .. }) => {
            assert_eq!(*limit, 1 << 20);
            assert_eq!(*wanted, 65 * 65536);
        }
        _ => panic!("unexpected {err:#}"),
    }
}

#[test]
fn growing_within_the_limit_is_fine() {
    let body = r#"
        (if (i32.eq (memory.grow (i32.const 8)) (i32.const -1)) (then unreachable))
        (i32.const 0)"#;
    let p = plugin("[capabilities]\nmemory = \"1MiB\"", &wat_plugin(body));
    let mut px = checker(4, 4);
    run(&p, &mut px, 4, 4).unwrap();
}

#[test]
fn initial_memory_over_the_limit() {
    let wat = wat_plugin("(i32.const 0)").replace(
        r#"(memory (export "memory") 1)"#,
        r#"(memory (export "memory") 32)"#,
    );
    let p = plugin("[capabilities]\nmemory = \"1MiB\"", &wat);
    let mut px = checker(4, 4);
    let err = run(&p, &mut px, 4, 4).unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<PluginError>(),
            Some(PluginError::MemoryLimit { .. })
        ),
        "{err:#}"
    );
}

#[test]
fn spinning_after_a_refused_grow_is_still_out_of_fuel() {
    let body = r#"
        (drop (memory.grow (i32.const 64)))
        (loop $forever (br $forever))
        (i32.const 0)"#;
    let p = plugin(
        "[capabilities]\nmemory = \"1MiB\"\nfuel = 50000",
        &wat_plugin(body),
    );
    let mut px = checker(4, 4);
    let err = run(&p, &mut px, 4, 4).unwrap_err();
    assert!(
        matches!(
            err.downcast_ref::<PluginError>(),
            Some(PluginError::OutOfFuel { .. })
        ),
        "{err:#}"
    );
}

#[test]
fn image_bigger_than_the_whole_limit() {
    let p = plugin(
        "[capabilities]\nmemory = \"1MiB\"",
        &wat_plugin("(i32.const 0)"),
    );
    let mut px = checker(600, 600); // 1.4 MiB of pixels
    let err = run(&p, &mut px, 600, 600).unwrap_err();
    match err.downcast_ref::<PluginError>() {
        Some(e @ PluginError::ImageTooLarge { .. }) => {
            assert!(e.to_string().contains("needs 1.4 MiB"), "{e}");
        }
        _ => panic!("unexpected {err:#}"),
    }
}
