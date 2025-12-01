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
    /// bytes
    pub memory: Option<u64>,
    pub fuel: Option<u64>,
}

impl Manifest {
    pub fn parse(src: &str) -> Result<Manifest, toml::de::Error> {
        toml::from_str(src)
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
        assert_eq!(m.capabilities.memory, Some(1 << 20));
    }
}
