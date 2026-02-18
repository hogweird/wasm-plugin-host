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
        for pattern in [
            Pattern::Gradient,
            Pattern::Noise,
            Pattern::Checker,
            Pattern::Bars,
        ] {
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
        assert!(
            rs.process(&g, &mut px, 4, 4).is_err(),
            "rust took radius {bad}"
        );
        assert!(
            asc.process(&g, &mut px, 4, 4).is_err(),
            "AS took radius {bad}"
        );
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

fn granted_with_env(p: &Plugin, policy: &Policy, env: &[(&str, &str)]) -> plughost::Granted {
    plughost::policy::resolve(&p.manifest, &p.base_dir, policy, |k| {
        env.iter()
            .find(|(n, _)| *n == k)
            .map(|(_, v)| v.to_string())
    })
    .unwrap()
}

#[test]
fn grain_seed_from_env_is_reproducible() {
    let Some(p) = load("grain") else { return };
    let policy = Policy {
        grant_requested: true,
        ..Policy::default()
    };
    let run = |seed: &str| {
        let g = granted_with_env(&p, &policy, &[("GRAIN_SEED", seed)]);
        let mut img = synth::render(Pattern::Gradient, 40, 30);
        let stats = p.process(&g, &mut img.rgba, 40, 30).unwrap();
        assert!(stats.stderr.contains("(GRAIN_SEED)"), "{}", stats.stderr);
        img.rgba
    };
    assert_eq!(run("42"), run("42"));
    assert_ne!(run("42"), run("43"));
}

#[test]
fn grain_without_env_or_clock_falls_back_to_a_fixed_seed() {
    let Some(p) = load("grain") else { return };
    let policy = Policy {
        partial: true,
        ..Policy::default()
    };
    let g = granted_with_env(&p, &policy, &[("GRAIN_SEED", "42")]);
    assert!(g.env.is_empty() && !g.clock);
    let mut a = synth::render(Pattern::Gradient, 40, 30).rgba;
    let mut b = a.clone();
    let stats = p.process(&g, &mut a, 40, 30).unwrap();
    p.process(&g, &mut b, 40, 30).unwrap();
    assert!(stats.stderr.contains("(fixed)"), "{}", stats.stderr);
    assert_eq!(a, b);
}

#[test]
fn palette_only_uses_palette_colours() {
    let Some(p) = load("palette") else { return };
    let mut policy = Policy::default();
    policy.allow("fs:/palettes").unwrap();
    let g = p.resolve(&policy).unwrap();
    let mut img = synth::render(Pattern::Noise, 50, 50);
    p.process(&g, &mut img.rgba, 50, 50).unwrap();
    let gameboy = [
        [0x0f, 0x38, 0x0f],
        [0x30, 0x62, 0x30],
        [0x8b, 0xac, 0x0f],
        [0x9b, 0xbc, 0x0f],
    ];
    assert!(
        img.rgba
            .chunks(4)
            .all(|c| gameboy.contains(&[c[0], c[1], c[2]]))
    );
}

#[test]
fn palette_without_its_directory_says_why() {
    let Some(p) = load("palette") else { return };
    let policy = Policy {
        partial: true,
        ..Policy::default()
    };
    let g = p.resolve(&policy).unwrap();
    let mut img = synth::render(Pattern::Noise, 4, 4);
    let err = p.process(&g, &mut img.rgba, 4, 4).unwrap_err();
    let msg = err.to_string();
    assert!(msg.contains("status 16"), "{msg}");
    assert!(msg.contains("cannot read /palettes/gameboy.txt"), "{msg}");
}

#[test]
fn palette_name_cannot_wander_off() {
    let Some(mut p) = load("palette") else { return };
    p.set_param("palette", "../../../etc/passwd").unwrap();
    let mut policy = Policy::default();
    policy.allow("fs:/palettes").unwrap();
    let g = p.resolve(&policy).unwrap();
    let mut img = synth::render(Pattern::Noise, 4, 4);
    let msg = p.process(&g, &mut img.rgba, 4, 4).unwrap_err().to_string();
    assert!(msg.contains("status 2"), "{msg}");
}

fn fnv1a(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811c_9dc5, |h, &b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// The same number is checked in web/test/host.test.ts, so both hosts have
/// to produce the same grain for the same seed.
#[test]
fn grain_matches_the_js_host() {
    let Some(p) = load("grain") else { return };
    let policy = Policy {
        grant_requested: true,
        ..Policy::default()
    };
    let g = granted_with_env(&p, &policy, &[("GRAIN_SEED", "42")]);
    let mut px = [128u8, 128, 128, 255].repeat(16 * 16);
    p.process(&g, &mut px, 16, 16).unwrap();
    assert_eq!(fnv1a(&px), GRAIN_42_FLAT_16);
}

const GRAIN_42_FLAT_16: u32 = 0xabf9_75c8;
