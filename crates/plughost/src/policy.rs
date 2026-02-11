//! What the user allows, and how that meets what a manifest asks for.
//!
//! A plugin gets the intersection: requested in its manifest AND allowed
//! here. Anything requested but not allowed is reported back as a list of
//! flags that would allow it, instead of letting the plugin find out by
//! failing halfway through.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

use crate::error::Bytes;
use crate::manifest::{ByteSize, FsMode, Manifest};

pub const DEFAULT_MEMORY: u64 = 64 << 20;
pub const DEFAULT_MEMORY_CAP: u64 = 256 << 20;
/// Fuel for one run when the manifest doesn't say. Roughly one unit per
/// wasm instruction, so this is a couple of seconds of work at most.
pub const DEFAULT_FUEL: u64 = 2_000_000_000;
pub const DEFAULT_FUEL_CAP: u64 = 20_000_000_000;

#[derive(Debug, Default, Clone)]
pub struct Policy {
    pub env: BTreeSet<String>,
    /// `env:*`
    pub any_env: bool,
    pub clock: bool,
    /// guest path -> optional mode cap (`fs:/out:ro` turns an rw request into ro)
    pub fs: BTreeMap<String, Option<FsMode>>,
    /// guest path -> host dir chosen by the user; also grants it
    pub mounts: BTreeMap<String, PathBuf>,
    pub max_memory: Option<u64>,
    pub max_fuel: Option<u64>,
    /// `-y`: allow whatever the manifest asks for (limits still apply)
    pub grant_requested: bool,
    /// run anyway with whatever is granted; the rest is withheld (env var
    /// missing, frozen clock, dir not there, limits clamped to the caps)
    pub partial: bool,
}

impl Policy {
    /// Parse one `--allow` value: `env:NAME`, `env:*`, `clock`, `fs:/guest`,
    /// `fs:/guest:ro`.
    pub fn allow(&mut self, spec: &str) -> Result<()> {
        if spec == "clock" {
            self.clock = true;
        } else if let Some(name) = spec.strip_prefix("env:") {
            match name {
                "" => bail!("empty env var name in {spec:?}"),
                "*" => self.any_env = true,
                _ => {
                    self.env.insert(name.to_string());
                }
            }
        } else if let Some(rest) = spec.strip_prefix("fs:") {
            let (guest, cap) = match rest.rsplit_once(':') {
                Some((g, "ro")) => (g, Some(FsMode::Ro)),
                Some((g, "rw")) => (g, Some(FsMode::Rw)),
                _ => (rest, None),
            };
            if !guest.starts_with('/') {
                bail!("fs grant needs an absolute guest path, got {guest:?}");
            }
            self.fs.insert(guest.to_string(), cap);
        } else if spec.starts_with("net") {
            bail!("network access is not supported (yet)");
        } else {
            bail!("unknown capability {spec:?} (expected env:NAME, clock or fs:/path)");
        }
        Ok(())
    }

    /// Parse one `--mount /guest=hostdir`.
    pub fn mount(&mut self, spec: &str) -> Result<()> {
        let Some((guest, host)) = spec.split_once('=') else {
            bail!("expected /guest=hostdir, got {spec:?}");
        };
        if !guest.starts_with('/') || host.is_empty() {
            bail!("expected /guest=hostdir, got {spec:?}");
        }
        self.mounts.insert(guest.to_string(), PathBuf::from(host));
        Ok(())
    }
}

impl Policy {
    /// Everything `other` allows, on top of what this allows. Limits take
    /// the later value.
    pub fn merge(&mut self, other: Policy) {
        self.env.extend(other.env);
        self.any_env |= other.any_env;
        self.clock |= other.clock;
        self.fs.extend(other.fs);
        self.mounts.extend(other.mounts);
        self.max_memory = other.max_memory.or(self.max_memory);
        self.max_fuel = other.max_fuel.or(self.max_fuel);
        self.grant_requested |= other.grant_requested;
        self.partial |= other.partial;
    }
}

/// Standing grants, so you don't have to retype --allow every time:
///
/// ```toml
/// [defaults]
/// max_memory = "128MiB"
///
/// [plugins.grain]
/// allow = ["env:GRAIN_SEED", "clock"]
///
/// [plugins.palette]
/// allow = ["fs:/palettes"]
/// mounts = { "/palettes" = "palettes" }   # relative to this file
/// ```
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyFile {
    #[serde(default)]
    pub defaults: PolicyEntry,
    #[serde(default)]
    pub plugins: BTreeMap<String, PolicyEntry>,
    #[serde(skip)]
    dir: PathBuf,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PolicyEntry {
    #[serde(default)]
    pub allow: Vec<String>,
    #[serde(default)]
    pub mounts: BTreeMap<String, PathBuf>,
    pub max_memory: Option<ByteSize>,
    pub max_fuel: Option<u64>,
}

impl PolicyFile {
    pub fn load(path: &Path) -> Result<PolicyFile> {
        let src =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let mut file: PolicyFile =
            toml::from_str(&src).with_context(|| format!("parsing {}", path.display()))?;
        file.dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        Ok(file)
    }

    /// `[defaults]` plus `[plugins.<name>]`.
    pub fn policy_for(&self, plugin: &str) -> Result<Policy> {
        let mut policy = Policy::default();
        for entry in std::iter::once(&self.defaults).chain(self.plugins.get(plugin)) {
            for a in &entry.allow {
                policy.allow(a)?;
            }
            for (guest, host) in &entry.mounts {
                if !guest.starts_with('/') {
                    bail!("mount guest path must be absolute: {guest:?}");
                }
                policy.mounts.insert(guest.clone(), self.dir.join(host));
            }
            if let Some(ByteSize(n)) = entry.max_memory {
                policy.max_memory = Some(n);
            }
            if entry.max_fuel.is_some() {
                policy.max_fuel = entry.max_fuel;
            }
        }
        Ok(policy)
    }
}

/// One thing a manifest asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Env(String),
    Clock,
    Fs {
        guest: String,
        mode: FsMode,
        host: Option<PathBuf>,
    },
    Memory(u64),
    Fuel(u64),
}

impl Request {
    /// The flag that would grant this.
    pub fn flag(&self) -> String {
        match self {
            Request::Env(name) => format!("--allow env:{name}"),
            Request::Clock => "--allow clock".into(),
            Request::Fs {
                guest, host: None, ..
            } => format!("--mount {guest}=<dir>"),
            Request::Fs { guest, .. } => format!("--allow fs:{guest}"),
            Request::Memory(n) => {
                format!("--max-memory {}", Bytes(*n).to_string().replace(' ', ""))
            }
            Request::Fuel(n) => format!("--max-fuel {n}"),
        }
    }
}

impl fmt::Display for Request {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Request::Env(name) => write!(f, "env {name}"),
            Request::Clock => write!(f, "clock"),
            Request::Fs { guest, mode, host } => {
                let mode = match mode {
                    FsMode::Ro => "ro",
                    FsMode::Rw => "rw",
                };
                match host {
                    Some(h) => write!(f, "fs {guest} ({mode}) from {}", h.display()),
                    None => write!(f, "fs {guest} ({mode}), no host dir given"),
                }
            }
            Request::Memory(n) => write!(f, "memory {}", Bytes(*n)),
            Request::Fuel(n) => write!(f, "fuel {n}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preopen {
    pub host: PathBuf,
    pub guest: String,
    pub mode: FsMode,
}

/// The outcome: exactly what the plugin will get.
#[derive(Debug, Clone)]
pub struct Granted {
    pub env: Vec<(String, String)>,
    pub clock: bool,
    pub preopens: Vec<Preopen>,
    pub max_memory: u64,
    pub fuel: u64,
    /// requested but not granted; only non-empty with `partial`
    pub withheld: Vec<Request>,
}

impl fmt::Display for Granted {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut parts = Vec::new();
        for (k, _) in &self.env {
            parts.push(format!("env {k}"));
        }
        if self.clock {
            parts.push("clock".into());
        }
        for p in &self.preopens {
            let mode = if p.mode == FsMode::Rw { "rw" } else { "ro" };
            parts.push(format!("fs {} ({mode}) <- {}", p.guest, p.host.display()));
        }
        parts.push(format!("memory {}", Bytes(self.max_memory)));
        parts.push(format!("fuel {}", self.fuel));
        write!(f, "{}", parts.join(", "))
    }
}

/// Work out the grants. `lookup` reads host env vars (a parameter so tests
/// don't have to touch the real environment).
pub fn resolve(
    manifest: &Manifest,
    base_dir: &Path,
    policy: &Policy,
    lookup: impl Fn(&str) -> Option<String>,
) -> Result<Granted, Vec<Request>> {
    let caps = &manifest.capabilities;
    let mut denied = Vec::new();

    let mut env = Vec::new();
    for name in &caps.env {
        if policy.grant_requested || policy.any_env || policy.env.contains(name) {
            if let Some(v) = lookup(name) {
                env.push((name.clone(), v));
            }
        } else {
            denied.push(Request::Env(name.clone()));
        }
    }

    let clock = caps.clock && (policy.grant_requested || policy.clock);
    if caps.clock && !clock {
        denied.push(Request::Clock);
    }

    let mut preopens = Vec::new();
    for req in &caps.fs {
        let host = match policy.mounts.get(&req.guest) {
            Some(h) => Some(h.clone()),
            None => req.default.as_ref().map(|d| base_dir.join(d)),
        };
        let allowed = policy.grant_requested
            || policy.mounts.contains_key(&req.guest)
            || policy.fs.contains_key(&req.guest);
        match host {
            Some(host) if allowed => {
                let mode = match policy.fs.get(&req.guest) {
                    Some(Some(FsMode::Ro)) => FsMode::Ro,
                    _ => req.mode,
                };
                preopens.push(Preopen {
                    host,
                    guest: req.guest.clone(),
                    mode,
                });
            }
            host => denied.push(Request::Fs {
                guest: req.guest.clone(),
                mode: req.mode,
                host,
            }),
        }
    }

    let want_memory = caps.memory.map_or(DEFAULT_MEMORY, |ByteSize(n)| n);
    let memory_cap = policy.max_memory.unwrap_or(DEFAULT_MEMORY_CAP);
    if want_memory > memory_cap {
        denied.push(Request::Memory(want_memory));
    }
    let want_fuel = caps.fuel.unwrap_or(DEFAULT_FUEL);
    let fuel_cap = policy.max_fuel.unwrap_or(DEFAULT_FUEL_CAP);
    if want_fuel > fuel_cap {
        denied.push(Request::Fuel(want_fuel));
    }

    if !denied.is_empty() && !policy.partial {
        return Err(denied);
    }
    Ok(Granted {
        env,
        clock,
        preopens,
        max_memory: want_memory.min(memory_cap),
        fuel: want_fuel.min(fuel_cap),
        withheld: denied,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(caps: &str) -> Manifest {
        Manifest::parse(&format!(
            "name = \"t\"\nversion = \"0\"\nentry = \"t.wasm\"\n[capabilities]\n{caps}"
        ))
        .unwrap()
    }

    fn env(k: &str) -> Option<String> {
        (k != "UNSET").then(|| format!("{k}-value"))
    }

    fn policy(allows: &[&str]) -> Policy {
        let mut p = Policy::default();
        for a in allows {
            p.allow(a).unwrap();
        }
        p
    }

    #[test]
    fn nothing_requested_nothing_needed() {
        let g = resolve(&manifest(""), Path::new("."), &Policy::default(), env).unwrap();
        assert!(g.env.is_empty() && !g.clock && g.preopens.is_empty());
        assert_eq!(g.max_memory, DEFAULT_MEMORY);
        assert_eq!(g.fuel, DEFAULT_FUEL);
    }

    #[test]
    fn ungranted_requests_are_listed() {
        let m = manifest("env = [\"A\", \"B\"]\nclock = true");
        let denied = resolve(&m, Path::new("."), &policy(&["env:A"]), env).unwrap_err();
        assert_eq!(denied, vec![Request::Env("B".into()), Request::Clock]);
        assert_eq!(denied[0].flag(), "--allow env:B");
    }

    #[test]
    fn granted_env_only_passes_set_vars() {
        let m = manifest("env = [\"A\", \"UNSET\"]");
        let g = resolve(&m, Path::new("."), &policy(&["env:*"]), env).unwrap();
        assert_eq!(g.env, vec![("A".to_string(), "A-value".to_string())]);
    }

    #[test]
    fn fs_needs_a_grant_and_a_host_dir() {
        let m = manifest(
            "[[capabilities.fs]]\nguest = \"/in\"\ndefault = \"data\"\n\
             [[capabilities.fs]]\nguest = \"/out\"\nmode = \"rw\"",
        );
        let denied =
            resolve(&m, Path::new("/b"), &policy(&["fs:/in", "fs:/out"]), env).unwrap_err();
        assert_eq!(denied.len(), 1);
        assert_eq!(denied[0].flag(), "--mount /out=<dir>");

        let mut p = policy(&["fs:/in"]);
        p.mount("/out=/tmp/x").unwrap();
        let g = resolve(&m, Path::new("/b"), &p, env).unwrap();
        assert_eq!(g.preopens[0].host, Path::new("/b/data"));
        assert_eq!(g.preopens[1].host, Path::new("/tmp/x"));
        assert_eq!(g.preopens[1].mode, FsMode::Rw);
    }

    #[test]
    fn user_can_downgrade_rw_to_ro() {
        let m = manifest("[[capabilities.fs]]\nguest = \"/out\"\nmode = \"rw\"\ndefault = \"o\"");
        let g = resolve(&m, Path::new("."), &policy(&["fs:/out:ro"]), env).unwrap();
        assert_eq!(g.preopens[0].mode, FsMode::Ro);
    }

    #[test]
    fn limits_over_the_cap() {
        let m = manifest("memory = \"1GiB\"\nfuel = 99999999999");
        let denied = resolve(&m, Path::new("."), &Policy::default(), env).unwrap_err();
        assert_eq!(
            denied,
            vec![Request::Memory(1 << 30), Request::Fuel(99999999999)]
        );
        assert_eq!(denied[0].flag(), "--max-memory 1GiB");

        let p = Policy {
            max_memory: Some(1 << 30),
            max_fuel: Some(u64::MAX),
            ..Policy::default()
        };
        assert!(resolve(&m, Path::new("."), &p, env).is_ok());
    }

    #[test]
    fn grant_requested_still_respects_limits() {
        let m = manifest("env = [\"A\"]\nclock = true\nmemory = \"1GiB\"");
        let p = Policy {
            grant_requested: true,
            ..Policy::default()
        };
        let denied = resolve(&m, Path::new("."), &p, env).unwrap_err();
        assert_eq!(denied, vec![Request::Memory(1 << 30)]);
    }

    #[test]
    fn partial_withholds_instead_of_failing() {
        let m = manifest("env = [\"A\", \"B\"]\nclock = true\nmemory = \"1GiB\"");
        let mut p = policy(&["env:A"]);
        p.partial = true;
        let g = resolve(&m, Path::new("."), &p, env).unwrap();
        assert_eq!(g.env, vec![("A".to_string(), "A-value".to_string())]);
        assert!(!g.clock);
        assert_eq!(g.max_memory, DEFAULT_MEMORY_CAP);
        assert_eq!(
            g.withheld,
            vec![
                Request::Env("B".into()),
                Request::Clock,
                Request::Memory(1 << 30)
            ]
        );
    }

    #[test]
    fn policy_file() {
        let mut file: PolicyFile = toml::from_str(
            r#"
            [defaults]
            max_memory = "128MiB"

            [plugins.grain]
            allow = ["env:GRAIN_SEED", "clock"]

            [plugins.palette]
            allow = ["fs:/palettes:ro"]
            mounts = { "/palettes" = "pal" }
            max_memory = "32MiB"
            "#,
        )
        .unwrap();
        file.dir = PathBuf::from("/etc/plughost");

        let grain = file.policy_for("grain").unwrap();
        assert!(grain.clock && grain.env.contains("GRAIN_SEED"));
        assert_eq!(grain.max_memory, Some(128 << 20));

        let palette = file.policy_for("palette").unwrap();
        assert_eq!(palette.mounts["/palettes"], Path::new("/etc/plughost/pal"));
        assert_eq!(palette.max_memory, Some(32 << 20));

        let other = file.policy_for("someone-else").unwrap();
        assert!(!other.clock && other.env.is_empty());
    }

    #[test]
    fn policy_file_typos_are_errors() {
        assert!(
            toml::from_str::<PolicyFile>(
                "[plugins.x]
alow = []"
            )
            .is_err()
        );
    }

    #[test]
    fn allow_specs() {
        let mut p = Policy::default();
        assert!(p.allow("net:example.com:443").is_err());
        assert!(p.allow("fs:relative").is_err());
        assert!(p.allow("env:").is_err());
        assert!(p.allow("bogus").is_err());
        assert!(p.mount("nope").is_err());
    }
}
