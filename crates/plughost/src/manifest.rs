use std::collections::BTreeMap;
use std::path::{Component, Path};

use serde::Deserialize;

/// plugin.toml
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    #[serde(default)]
    pub description: Option<String>,
    /// path to the .wasm, relative to the manifest
    pub entry: String,
    #[serde(default)]
    pub capabilities: Capabilities,
    /// filter parameters and their defaults, overridable with --param
    #[serde(default)]
    pub params: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capabilities {
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub clock: bool,
    /// linear memory cap: bytes, or a string like "16MiB"
    pub memory: Option<ByteSize>,
    pub fuel: Option<u64>,
    #[serde(default)]
    pub fs: Vec<FsRequest>,
    /// Not supported. Only here so asking for it gets a clear "no" instead
    /// of an "unknown field" error.
    #[serde(default)]
    pub net: Option<toml::Value>,
}

/// A directory the plugin wants to see.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FsRequest {
    /// where it shows up inside the plugin, e.g. "/palettes"
    pub guest: String,
    #[serde(default)]
    pub mode: FsMode,
    /// host directory relative to the manifest. Has to stay inside the
    /// plugin's own bundle: a manifest doesn't get to pick ~/.ssh.
    pub default: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FsMode {
    #[default]
    Ro,
    Rw,
}

/// How a param value is passed to the plugin (everything travels as text).
pub fn param_text(v: &toml::Value) -> Option<String> {
    match v {
        toml::Value::String(s) if !s.contains('\n') => Some(s.clone()),
        toml::Value::Integer(i) => Some(i.to_string()),
        toml::Value::Float(f) => Some(f.to_string()),
        toml::Value::Boolean(b) => Some(b.to_string()),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteSize(pub u64);

impl ByteSize {
    pub fn parse(s: &str) -> Option<ByteSize> {
        let s = s.trim();
        let split = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let (num, unit) = s.split_at(split);
        let n: u64 = num.parse().ok()?;
        let mul = match unit.trim() {
            "" | "B" => 1,
            "KiB" | "K" => 1 << 10,
            "MiB" | "M" => 1 << 20,
            "GiB" | "G" => 1 << 30,
            _ => return None,
        };
        n.checked_mul(mul).map(ByteSize)
    }
}

impl<'de> Deserialize<'de> for ByteSize {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Int(u64),
            Str(String),
        }
        match Raw::deserialize(d)? {
            Raw::Int(n) => Ok(ByteSize(n)),
            Raw::Str(s) => ByteSize::parse(&s).ok_or_else(|| {
                serde::de::Error::custom(format!("bad size {s:?}, expected e.g. \"16MiB\""))
            }),
        }
    }
}

impl Manifest {
    pub fn parse(src: &str) -> anyhow::Result<Manifest> {
        let m: Manifest = toml::from_str(src)?;
        m.validate()?;
        Ok(m)
    }

    fn validate(&self) -> anyhow::Result<()> {
        if self.capabilities.net.is_some() {
            anyhow::bail!(
                "plugin '{}' asks for network access, which this host does not support (yet)",
                self.name
            );
        }
        for name in &self.capabilities.env {
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                anyhow::bail!("invalid env var name {name:?}");
            }
        }
        for (k, v) in &self.params {
            if k.is_empty() || k.contains(['=', '\n']) {
                anyhow::bail!("invalid param name {k:?}");
            }
            if param_text(v).is_none() {
                anyhow::bail!("param {k:?} must be a string, number or bool");
            }
        }
        let mut seen = std::collections::HashSet::new();
        for fs in &self.capabilities.fs {
            if !fs.guest.starts_with('/') || fs.guest.contains("..") {
                anyhow::bail!("fs guest path must be absolute and plain: {:?}", fs.guest);
            }
            if !seen.insert(fs.guest.as_str()) {
                anyhow::bail!("fs guest path {:?} listed twice", fs.guest);
            }
            if let Some(d) = &fs.default {
                let inside = Path::new(d)
                    .components()
                    .all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
                if !inside {
                    anyhow::bail!("fs default {d:?} must be a relative path inside the bundle");
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal() {
        let m = Manifest::parse(
            r#"
            name = "grayscale"
            version = "0.1.0"
            entry = "grayscale.wasm"
            "#,
        )
        .unwrap();
        assert_eq!(m.name, "grayscale");
        assert!(m.capabilities.env.is_empty());
        assert!(!m.capabilities.clock);
    }

    #[test]
    fn with_caps() {
        let m = Manifest::parse(
            r#"
            name = "x"
            version = "0.1.0"
            entry = "x.wasm"

            [capabilities]
            env = ["HOME"]
            clock = true
            memory = 1048576
            "#,
        )
        .unwrap();
        assert_eq!(m.capabilities.env, vec!["HOME"]);
        assert_eq!(m.capabilities.memory, Some(ByteSize(1 << 20)));
    }

    #[test]
    fn sizes() {
        assert_eq!(ByteSize::parse("16MiB"), Some(ByteSize(16 << 20)));
        assert_eq!(ByteSize::parse("512 KiB"), Some(ByteSize(512 << 10)));
        assert_eq!(ByteSize::parse("4096"), Some(ByteSize(4096)));
        assert_eq!(ByteSize::parse("1GiB"), Some(ByteSize(1 << 30)));
        assert_eq!(ByteSize::parse("lots"), None);
        assert_eq!(ByteSize::parse("12 parsecs"), None);
    }

    fn caps(extra: &str) -> anyhow::Result<Manifest> {
        Manifest::parse(&format!(
            "name = \"x\"\nversion = \"0\"\nentry = \"x.wasm\"\n{extra}"
        ))
    }

    #[test]
    fn fs_requests() {
        let m = caps(
            "[[capabilities.fs]]\nguest = \"/in\"\ndefault = \"data\"\n\
             [[capabilities.fs]]\nguest = \"/out\"\nmode = \"rw\"",
        )
        .unwrap();
        let fs = &m.capabilities.fs;
        assert_eq!(fs.len(), 2);
        assert_eq!(fs[0].mode, FsMode::Ro);
        assert_eq!(fs[0].default.as_deref(), Some("data"));
        assert_eq!(fs[1].mode, FsMode::Rw);
    }

    #[test]
    fn fs_default_cannot_escape() {
        for bad in ["/etc", "../x", "a/../../b"] {
            let r = caps(&format!(
                "[[capabilities.fs]]\nguest = \"/in\"\ndefault = \"{bad}\""
            ));
            assert!(r.is_err(), "{bad} accepted");
        }
    }

    #[test]
    fn fs_guest_must_be_absolute() {
        assert!(caps("[[capabilities.fs]]\nguest = \"in\"").is_err());
        assert!(caps("[[capabilities.fs]]\nguest = \"/in\"\nmode = \"rwx\"").is_err());
    }

    #[test]
    fn params() {
        let m = caps("[params]\nradius = 3\nmode = \"fast\"\nstrength = 0.5").unwrap();
        assert_eq!(m.params.len(), 3);
        assert_eq!(param_text(&m.params["radius"]).unwrap(), "3");
        assert_eq!(param_text(&m.params["strength"]).unwrap(), "0.5");
        assert!(caps("[params]\nlist = [1, 2]").is_err());
    }

    #[test]
    fn unknown_keys_are_errors() {
        // a typo'd capability used to be dropped on the floor
        assert!(caps("[capabilities]\nclok = true").is_err());
        assert!(caps("autor = \"me\"").is_err());
        assert!(caps("description = \"fine\"").is_ok());
    }

    #[test]
    fn net_is_refused_clearly() {
        let err = caps("[capabilities]\nnet = [\"example.com:443\"]").unwrap_err();
        assert!(err.to_string().contains("network access"), "{err}");
    }

    #[test]
    fn bad_env_name() {
        let src =
            "name = \"x\"\nversion = \"0\"\nentry = \"x.wasm\"\n[capabilities]\nenv = [\"A=B\"]";
        assert!(Manifest::parse(src).is_err());
    }
}
