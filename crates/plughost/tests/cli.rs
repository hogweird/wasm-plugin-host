//! The binary itself: gen, run, inspect, exit codes.

mod common;

use std::path::Path;
use std::process::{Command, Output};

use common::{tempdir, wat_plugin};

fn plughost(args: &[&str], cwd: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_plughost"))
        .args(args)
        .current_dir(cwd)
        .env_remove("PLUGHOST_SECRET")
        .output()
        .unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

const INVERT_RED: &str = r#"
    (local $i i32)
    (block $done
      (loop $next
        (br_if $done (i32.ge_u (local.get $i) (local.get $len)))
        (i32.store8 (i32.add (local.get $ptr) (local.get $i))
          (i32.sub (i32.const 255) (i32.load8_u (i32.add (local.get $ptr) (local.get $i)))))
        (local.set $i (i32.add (local.get $i) (i32.const 4)))
        (br $next)))
    (i32.const 0)"#;

fn bundle(name: &str, caps: &str, body: &str) -> std::path::PathBuf {
    let dir = tempdir(name);
    std::fs::write(dir.join("p.wasm"), wat_plugin(body)).unwrap();
    std::fs::write(
        dir.join("plugin.toml"),
        format!("name = \"{name}\"\nversion = \"0.1.0\"\nentry = \"p.wasm\"\n{caps}"),
    )
    .unwrap();
    dir
}

#[test]
fn gen_then_run() {
    let dir = bundle("cli-ok", "", INVERT_RED);
    let o = plughost(&["gen", "bars", "in.png", "--size", "21x9"], &dir);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = plughost(&["run", "plugin.toml", "in.png", "out.png", "-v"], &dir);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stderr(&o).contains("fuel used"));

    let before = plughost::image::load_png(&dir.join("in.png")).unwrap();
    let after = plughost::image::load_png(&dir.join("out.png")).unwrap();
    assert_eq!((after.width, after.height), (21, 9));
    assert_eq!(after.rgba[0], 255 - before.rgba[0]);
    assert_eq!(after.rgba[1], before.rgba[1]);
}

#[test]
fn not_granted_exits_3_and_lists_flags() {
    let dir = bundle(
        "cli-needy",
        "[capabilities]\nenv = [\"PLUGHOST_SECRET\"]\nclock = true",
        INVERT_RED,
    );
    plughost(&["gen", "checker", "in.png", "--size", "8x8"], &dir);
    let o = plughost(&["run", "plugin.toml", "in.png", "out.png"], &dir);
    assert_eq!(o.status.code(), Some(3));
    let err = stderr(&o);
    assert!(err.contains("--allow env:PLUGHOST_SECRET"), "{err}");
    assert!(err.contains("--allow clock"), "{err}");
    assert!(!dir.join("out.png").exists());

    let o = plughost(
        &[
            "run",
            "plugin.toml",
            "in.png",
            "out.png",
            "--allow",
            "env:PLUGHOST_SECRET",
            "--allow",
            "clock",
        ],
        &dir,
    );
    assert!(o.status.success(), "{}", stderr(&o));
}

#[test]
fn plugin_failure_exits_4() {
    let dir = bundle(
        "cli-fuel",
        "[capabilities]\nfuel = 1000",
        "(loop $l (br $l)) (i32.const 0)",
    );
    plughost(&["gen", "noise", "in.png", "--size", "4x4"], &dir);
    let o = plughost(&["run", "plugin.toml", "in.png", "out.png"], &dir);
    assert_eq!(o.status.code(), Some(4));
    assert!(stderr(&o).contains("ran out of fuel"), "{}", stderr(&o));
}

#[test]
fn host_errors_exit_1() {
    let dir = bundle("cli-missing", "", INVERT_RED);
    let o = plughost(&["run", "plugin.toml", "nope.png", "out.png"], &dir);
    assert_eq!(o.status.code(), Some(1));
}

#[test]
fn inspect_lists_requests() {
    let dir = bundle(
        "cli-inspect",
        "[capabilities]\nclock = true\n[params]\nradius = 3",
        INVERT_RED,
    );
    let o = plughost(&["inspect", "plugin.toml"], &dir);
    assert!(o.status.success(), "{}", stderr(&o));
    let out = String::from_utf8_lossy(&o.stdout);
    assert!(out.contains("--allow clock"), "{out}");
    assert!(out.contains("radius = 3"), "{out}");
    assert!(
        out.contains("[missing configure]") || out.contains("abi ok"),
        "{out}"
    );
}

#[test]
fn inspect_json() {
    let dir = bundle("cli-json", "[capabilities]\nenv = [\"A\"]", INVERT_RED);
    let o = plughost(&["inspect", "plugin.toml", "--json"], &dir);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["name"], "cli-json");
    assert_eq!(v["requests"][0]["flag"], "--allow env:A");
    assert_eq!(v["missing_exports"].as_array().unwrap().len(), 0);
}

#[test]
fn mount_overrides_the_bundled_dir() {
    let bundle = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dist/palette");
    if !bundle.join("plugin.toml").exists() {
        eprintln!("skipping: palette not built");
        return;
    }
    let dir = tempdir("cli-mount");
    std::fs::create_dir(dir.join("mine")).unwrap();
    // a one-colour palette that only exists in the user's dir
    std::fs::write(dir.join("mine/red.txt"), "#f00\n").unwrap();
    plughost(&["gen", "noise", "in.png", "--size", "8x8"], &dir);
    let manifest = bundle.join("plugin.toml");
    let manifest = manifest.to_str().unwrap();

    // the bundled dir has no red.txt
    let o = plughost(
        &[
            "run",
            manifest,
            "in.png",
            "out.png",
            "--allow",
            "fs:/palettes",
            "-p",
            "palette=red",
        ],
        &dir,
    );
    assert_eq!(o.status.code(), Some(4), "{}", stderr(&o));
    assert!(
        stderr(&o).contains("cannot read /palettes/red.txt"),
        "{}",
        stderr(&o)
    );

    let o = plughost(
        &[
            "run",
            manifest,
            "in.png",
            "out.png",
            "--mount",
            "/palettes=mine",
            "-p",
            "palette=red",
        ],
        &dir,
    );
    assert!(o.status.success(), "{}", stderr(&o));
    let out = plughost::image::load_png(&dir.join("out.png")).unwrap();
    assert!(out.rgba.chunks(4).all(|p| p[..3] == [255, 0, 0]));
}
