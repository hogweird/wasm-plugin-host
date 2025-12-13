use serde::Deserialize;

/// plugin.toml
#[derive(Debug, Deserialize)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    /// path to the .wasm, relative to the manifest
    pub entry: String,
    #[serde(default)]
    pub capabilities: Capabilities,
}

#[derive(Debug, Default, Deserialize)]
pub struct Capabilities {
    #[serde(default)]
    pub env: Vec<String>,
    #[serde(default)]
    pub clock: bool,
    /// linear memory cap: bytes, or a string like "16MiB"
    pub memory: Option<ByteSize>,
    pub fuel: Option<u64>,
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
        for name in &self.capabilities.env {
            if name.is_empty() || name.contains('=') || name.contains('\0') {
                anyhow::bail!("invalid env var name {name:?}");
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

    #[test]
    fn bad_env_name() {
        let src = "name = \"x\"\nversion = \"0\"\nentry = \"x.wasm\"\n[capabilities]\nenv = [\"A=B\"]";
        assert!(Manifest::parse(src).is_err());
    }
}
