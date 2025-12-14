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

/// byte 0 = errno of path_open(3, path, oflags, rights); if that worked and
/// FD_READ was asked for, byte 1 = first byte read from the file
fn open_probe(path: &str, oflags: i32, rights: i64) -> String {
    let body = format!(
        r#"
        (local $err i32)
        (local.set $err (call $path_open (i32.const 3) (i32.const 0)
            (i32.const 64) (i32.const {len}) (i32.const {oflags})
            (i64.const {rights}) (i64.const 0) (i32.const 0) (i32.const 32)))
        (i32.store8 (local.get $ptr) (local.get $err))
        (if (i32.eqz (local.get $err)) (then
          ;; iovec at 40: buf = 48, len = 1
          (i32.store (i32.const 40) (i32.const 48))
          (i32.store (i32.const 44) (i32.const 1))
          (if (i32.eqz (call $fd_read (i32.load (i32.const 32)) (i32.const 40) (i32.const 1) (i32.const 52)))
            (then (i32.store8 (i32.add (local.get $ptr) (i32.const 1)) (i32.load8_u (i32.const 48)))))))
        (i32.const 0)"#,
        len = path.len()
    );
    wat_plugin(&body).replacen(
        "(module",
        &format!(
            r#"(module
  (import "wasi_snapshot_preview1" "path_open"
    (func $path_open (param i32 i32 i32 i32 i32 i64 i64 i32 i32) (result i32)))
  (import "wasi_snapshot_preview1" "fd_read"
    (func $fd_read (param i32 i32 i32 i32) (result i32)))
  (data (i32.const 64) "{path}")"#
        ),
        1,
    )
}

const FD_READ: i64 = 1 << 1;
const FD_WRITE: i64 = 1 << 6;
const O_CREAT: i32 = 1;

fn fs_plugin(name: &str, mode: &str, probe: String) -> (Plugin, std::path::PathBuf) {
    let dir = tempdir(name);
    let data = dir.join("data");
    std::fs::create_dir_all(&data).unwrap();
    std::fs::write(data.join("hello.txt"), "hi").unwrap();
    std::fs::write(dir.join("secret.txt"), "s").unwrap();
    let m = manifest(&format!(
        "[[capabilities.fs]]\nguest = \"/data\"\nmode = \"{mode}\"\ndefault = \"data\""
    ));
    let mut p = Plugin::from_parts(m, probe.as_bytes()).unwrap();
    p.base_dir = dir.clone();
    (p, dir)
}

#[test]
fn read_inside_a_ro_dir() {
    let (p, _) = fs_plugin("ro-read", "ro", open_probe("hello.txt", 0, FD_READ));
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
    assert_eq!(px[1], b'h');
}

#[test]
fn no_writing_in_a_ro_dir() {
    let (p, dir) = fs_plugin("ro-write", "ro", open_probe("new.txt", O_CREAT, FD_WRITE));
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_ne!(px[0], 0, "create in a ro dir succeeded");
    assert!(!dir.join("data/new.txt").exists());
}

#[test]
fn writing_in_a_rw_dir() {
    let (p, dir) = fs_plugin("rw-write", "rw", open_probe("new.txt", O_CREAT, FD_WRITE));
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_eq!(px[0], 0);
    assert!(dir.join("data/new.txt").exists());
}

#[test]
fn no_climbing_out() {
    let (p, _) = fs_plugin("escape", "rw", open_probe("../secret.txt", 0, FD_READ));
    let mut px = checker(2, 2);
    run(&p, &mut px, 2, 2).unwrap();
    assert_ne!(px[0], 0, "read outside the preopen");
    assert_ne!(px[1], b's');
}

#[test]
fn ungranted_dir_is_an_error_not_a_silent_skip() {
    let (p, _) = fs_plugin("ungranted", "ro", open_probe("hello.txt", 0, FD_READ));
    let err = p.resolve(&plughost::Policy::default()).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("fs /data (ro)"), "{msg}");
    assert!(msg.contains("--allow fs:/data"), "{msg}");
}
