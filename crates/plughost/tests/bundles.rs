//! Runs the real plugin bundles from dist/ (scripts/build-plugins.sh and
//! `npm run build:as`). Skipped when they haven't been built.

use std::path::PathBuf;

use plughost::synth::{self, Pattern};
use plughost::{Plugin, Policy};

const FILTERS: [&str; 4] = ["grayscale", "invert", "sepia", "boxblur"];

fn dist() -> PathBuf {
    match std::env::var_os("PLUGHOST_DIST") {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../dist"),
    }
}

fn load(name: &str) -> Option<Plugin> {
    let manifest = dist().join(name).join("plugin.toml");
    if !manifest.exists() {
        eprintln!("skipping: {} not built", manifest.display());
        return None;
    }
    Some(Plugin::load(&manifest).unwrap())
}

fn apply(p: &Plugin, pattern: Pattern, w: u32, h: u32) -> Vec<u8> {
    let mut img = synth::render(pattern, w, h);
    let granted = p.resolve(&Policy::default()).unwrap();
    p.process(&granted, &mut img.rgba, w, h).unwrap();
    img.rgba
}

#[test]
fn rust_and_assemblyscript_agree() {
    for f in FILTERS {
        let (Some(rs), Some(asc)) = (load(f), load(&format!("{f}-as"))) else {
            continue;
        };
        for pattern in [Pattern::Gradient, Pattern::Noise, Pattern::Checker, Pattern::Bars] {
            for (w, h) in [(97, 61), (1, 1), (3, 40), (40, 3)] {
                let a = apply(&rs, pattern, w, h);
                let b = apply(&asc, pattern, w, h);
                if a != b {
                    let i = a.iter().zip(&b).position(|(x, y)| x != y).unwrap();
                    let px = i / 4;
                    panic!(
                        "{f}: rust and AS differ on {pattern:?} {w}x{h} at pixel ({}, {}): {:?} vs {:?}",
                        px as u32 % w,
                        px as u32 / w,
                        &a[px * 4..px * 4 + 4],
                        &b[px * 4..px * 4 + 4]
                    );
                }
            }
        }
    }
}

#[test]
fn boxblur_radius_agrees_too() {
    let (Some(mut rs), Some(mut asc)) = (load("boxblur"), load("boxblur-as")) else {
        return;
    };
    for r in ["0", "1", "5", "40"] {
        rs.set_param("radius", r).unwrap();
        asc.set_param("radius", r).unwrap();
        assert_eq!(
            apply(&rs, Pattern::Noise, 53, 29),
            apply(&asc, Pattern::Noise, 53, 29),
            "radius {r}"
        );
    }
    for bad in ["65", "-1", "two"] {
        rs.set_param("radius", bad).unwrap();
        asc.set_param("radius", bad).unwrap();
        let mut px = synth::render(Pattern::Noise, 4, 4).rgba;
        let g = rs.resolve(&Policy::default()).unwrap();
        assert!(rs.process(&g, &mut px, 4, 4).is_err(), "rust took radius {bad}");
        assert!(asc.process(&g, &mut px, 4, 4).is_err(), "AS took radius {bad}");
    }
}

#[test]
fn grayscale_is_gray() {
    let Some(p) = load("grayscale") else { return };
    let out = apply(&p, Pattern::Noise, 31, 17);
    assert!(out.chunks(4).all(|c| c[0] == c[1] && c[1] == c[2]));
}

#[test]
fn invert_twice_is_identity() {
    let Some(p) = load("invert") else { return };
    let granted = p.resolve(&Policy::default()).unwrap();
    let orig = synth::render(Pattern::Bars, 50, 20).rgba;
    let mut px = orig.clone();
    p.process(&granted, &mut px, 50, 20).unwrap();
    assert_ne!(px, orig);
    p.process(&granted, &mut px, 50, 20).unwrap();
    assert_eq!(px, orig);
}
