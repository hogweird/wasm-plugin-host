use std::fmt::{self, Write};

use crate::policy::Request;

/// Things a plugin can do wrong at runtime. Host-side failures (bad paths,
/// unreadable pngs) stay as plain anyhow errors.
#[derive(Debug, thiserror::Error)]
pub enum PluginError {
    #[error("{}", not_granted(plugin, missing))]
    NotGranted {
        plugin: String,
        missing: Vec<Request>,
    },

    #[error("plugin '{plugin}' ran out of fuel (budget {budget}); raise `fuel` in the manifest")]
    OutOfFuel { plugin: String, budget: u64 },

    #[error(
        "plugin '{plugin}' hit its memory limit: tried to grow to {}, limit is {}",
        Bytes(*wanted),
        Bytes(*limit)
    )]
    MemoryLimit {
        plugin: String,
        wanted: u64,
        limit: u64,
    },

    #[error("plugin '{plugin}' does not export `{export}` (is it built against plugin-abi?)")]
    MissingExport {
        plugin: String,
        export: &'static str,
    },

    #[error(
        "plugin '{plugin}': default dir for {guest} resolves to {}, outside the plugin bundle",
        path.display()
    )]
    OutsideBundle {
        plugin: String,
        guest: String,
        path: std::path::PathBuf,
    },

    #[error(
        "plugin '{plugin}' imports `{module}::{name}`; only wasi_snapshot_preview1 is provided"
    )]
    UnsupportedImport {
        plugin: String,
        module: String,
        name: String,
    },

    #[error("plugin '{plugin}' speaks ABI v{found}, this host speaks v{expected}")]
    AbiMismatch {
        plugin: String,
        found: i32,
        expected: i32,
    },

    #[error(
        "the image needs {} but plugin '{plugin}' may only use {} in total; raise its memory limit",
        Bytes(*size),
        Bytes(*limit)
    )]
    ImageTooLarge {
        plugin: String,
        size: u64,
        limit: u64,
    },

    #[error("plugin '{plugin}' could not allocate {} for the image", Bytes(*size))]
    AllocFailed { plugin: String, size: u64 },

    #[error(
        "plugin '{plugin}': alloc returned {ptr:#x} for {len} bytes, but its memory is only {}",
        Bytes(*memory)
    )]
    BadPointer {
        plugin: String,
        ptr: u64,
        len: u64,
        memory: u64,
    },

    #[error("plugin '{plugin}' failed with status {code}: {}{}", describe_status(*code), said(stderr))]
    Status {
        plugin: String,
        code: i32,
        stderr: String,
    },

    #[error("plugin '{plugin}' trapped{}", said(stderr))]
    Trap {
        plugin: String,
        #[source]
        source: anyhow::Error,
        stderr: String,
    },
}

/// plugin stderr, indented under the error
fn said(stderr: &str) -> String {
    let stderr = stderr.trim_end();
    if stderr.is_empty() {
        return String::new();
    }
    let mut s = String::from("\nplugin stderr:");
    for line in stderr.lines() {
        s += "\n  | ";
        s += line;
    }
    s
}

fn not_granted(plugin: &str, missing: &[Request]) -> String {
    let mut s = format!("plugin '{plugin}' asks for things that were not granted:\n");
    let width = missing
        .iter()
        .map(|r| r.to_string().len())
        .max()
        .unwrap_or(0);
    for r in missing {
        let _ = writeln!(s, "    {:width$}   {}", r.to_string(), r.flag());
    }
    s += "pass the flags above, or -y to grant everything it asks for";
    s
}

pub fn describe_status(code: i32) -> &'static str {
    match code {
        1 => "bad input (buffer length does not match width*height*4)",
        2 => "bad parameter",
        16.. => "plugin specific error",
        _ => "unknown status",
    }
}

/// 1258291 -> "1.2 MiB"
pub struct Bytes(pub u64);

impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        const UNITS: [&str; 4] = ["B", "KiB", "MiB", "GiB"];
        let mut v = self.0 as f64;
        let mut u = 0;
        while v >= 1024.0 && u < UNITS.len() - 1 {
            v /= 1024.0;
            u += 1;
        }
        if u == 0 {
            write!(f, "{} B", self.0)
        } else if v.fract() == 0.0 {
            write!(f, "{v} {}", UNITS[u])
        } else {
            write!(f, "{v:.1} {}", UNITS[u])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Bytes;

    #[test]
    fn bytes() {
        assert_eq!(Bytes(12).to_string(), "12 B");
        assert_eq!(Bytes(16 << 20).to_string(), "16 MiB");
        assert_eq!(Bytes(1245184).to_string(), "1.2 MiB");
    }
}
