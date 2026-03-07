use std::fmt::Write as _;
use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use plughost::manifest::ByteSize;
use plughost::policy::PolicyFile;
use plughost::synth::{self, Pattern};
use plughost::{Plugin, Policy, image};

#[derive(Parser)]
#[command(name = "plughost", version, about = "run wasm image filter plugins")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Run a plugin over a png
    Run {
        manifest: PathBuf,
        input: PathBuf,
        output: PathBuf,
        #[command(flatten)]
        grants: GrantArgs,
        /// Set a filter parameter (see `inspect` for the list)
        #[arg(short, long = "param", value_name = "KEY=VALUE")]
        param: Vec<String>,
        /// Print what the plugin was granted and how much fuel it used
        #[arg(short, long)]
        verbose: bool,
    },
    /// Show what a plugin asks for and what its module looks like
    Inspect {
        manifest: PathBuf,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
    },
    /// Write a synthetic test image
    Gen {
        #[arg(value_enum)]
        pattern: Pattern,
        output: PathBuf,
        /// WIDTHxHEIGHT
        #[arg(long, default_value = "256x256", value_parser = parse_size)]
        size: (u32, u32),
        /// Seed for the noise pattern
        #[arg(long, default_value_t = synth::DEFAULT_SEED)]
        seed: u32,
    },
}

#[derive(clap::Args)]
struct GrantArgs {
    /// Standing grants per plugin name (TOML); flags add to it
    #[arg(long, value_name = "FILE")]
    policy: Option<PathBuf>,
    /// Grant a capability: env:NAME, env:*, clock, fs:/guest[:ro]
    #[arg(long = "allow", value_name = "CAP")]
    allow: Vec<String>,
    /// Back a requested guest dir with a host dir (and grant it)
    #[arg(long = "mount", value_name = "/GUEST=DIR")]
    mount: Vec<String>,
    /// Grant everything the manifest asks for (memory/fuel caps still apply)
    #[arg(short = 'y', long = "yes")]
    yes: bool,
    /// Run with whatever is granted instead of refusing; the rest is withheld
    #[arg(long)]
    partial: bool,
    /// Largest memory limit a manifest may ask for [default: 256MiB]
    #[arg(long, value_parser = parse_bytes)]
    max_memory: Option<u64>,
    /// Largest fuel budget a manifest may ask for [default: 2e10]
    #[arg(long)]
    max_fuel: Option<u64>,
}

impl GrantArgs {
    fn policy(&self, plugin: &str) -> Result<Policy> {
        let mut p = match &self.policy {
            Some(path) => PolicyFile::load(path)?.policy_for(plugin)?,
            None => Policy::default(),
        };
        let mut flags = Policy {
            grant_requested: self.yes,
            partial: self.partial,
            max_memory: self.max_memory,
            max_fuel: self.max_fuel,
            ..Policy::default()
        };
        for a in &self.allow {
            flags.allow(a)?;
        }
        for m in &self.mount {
            flags.mount(m)?;
        }
        p.merge(flags);
        Ok(p)
    }
}

fn parse_bytes(s: &str) -> Result<u64, String> {
    ByteSize::parse(s)
        .map(|b| b.0)
        .ok_or_else(|| format!("bad size {s:?}, expected e.g. 64MiB"))
}

fn parse_size(s: &str) -> Result<(u32, u32), String> {
    let (w, h) = s.split_once('x').ok_or("expected WIDTHxHEIGHT")?;
    let w: u32 = w.parse().map_err(|_| "bad width")?;
    let h: u32 = h.parse().map_err(|_| "bad height")?;
    if w == 0 || h == 0 || w > 16384 || h > 16384 {
        return Err("size must be between 1x1 and 16384x16384".into());
    }
    Ok((w, h))
}

/// Write to stdout; a closed pipe (`| head`) is not an error worth a panic.
fn print(s: &str) -> Result<()> {
    use std::io::Write;
    match std::io::stdout().lock().write_all(s.as_bytes()) {
        Err(e) if e.kind() == std::io::ErrorKind::BrokenPipe => Ok(()),
        r => Ok(r?),
    }
}

/// What the manifest asks for beyond the defaults.
fn requests(plugin: &Plugin) -> Result<Vec<plughost::policy::Request>> {
    // asking an empty policy is the easiest way to list them
    match plugin.resolve(&Policy::default()) {
        Ok(_) => Ok(Vec::new()),
        Err(e) => match e.downcast::<plughost::PluginError>() {
            Ok(plughost::PluginError::NotGranted { missing, .. }) => Ok(missing),
            Ok(other) => Err(other.into()),
            Err(e) => Err(e),
        },
    }
}

fn inspect(path: &std::path::Path, json: bool) -> Result<()> {
    let plugin = Plugin::load(path)?;
    let m = &plugin.manifest;
    let size = std::fs::metadata(&plugin.wasm_path)?.len();
    let mut o = String::new();
    // writing to a String can't fail
    macro_rules! out {
        ($($t:tt)*) => {
            let _ = writeln!(o, $($t)*);
        };
    }
    if json {
        let params: serde_json::Map<_, _> = m
            .params
            .iter()
            .map(|(k, v)| {
                (
                    k.clone(),
                    serde_json::json!(plughost::manifest::param_text(v)),
                )
            })
            .collect();
        let out = serde_json::json!({
            "name": m.name,
            "version": m.version,
            "description": m.description,
            "wasm": plugin.wasm_path,
            "size": size,
            "requests": requests(&plugin)?
                .iter()
                .map(|r| serde_json::json!({ "what": r.to_string(), "flag": r.flag() }))
                .collect::<Vec<_>>(),
            "params": params,
            "imports": plugin.imports(),
            "exports": plugin.exports(),
            "missing_exports": plugin.missing_exports(),
        });
        return print(&format!("{}\n", serde_json::to_string_pretty(&out)?));
    }
    out!(
        "{} {}  ({}, {})",
        m.name,
        m.version,
        plugin.wasm_path.display(),
        plughost::error::Bytes(size)
    );

    if let Some(d) = &m.description {
        out!("{d}");
    }
    out!("requests:");
    let reqs = requests(&plugin)?;
    if reqs.is_empty() {
        out!("  nothing beyond the defaults");
    }
    for r in reqs {
        out!("  {:<40} {}", r.to_string(), r.flag());
    }

    let imports = plugin.imports();
    if imports.is_empty() {
        out!("imports: none");
    } else {
        out!("imports:");
        for i in imports {
            out!("  {i}");
        }
    }
    if !m.params.is_empty() {
        out!("params:");
        for (k, v) in &m.params {
            out!("  {k} = {v}");
        }
    }
    let missing = plugin.missing_exports();
    let abi = if missing.is_empty() {
        "abi ok".to_string()
    } else {
        format!("missing {}", missing.join(", "))
    };
    out!("exports: {}  [{abi}]", plugin.exports().join(", "));
    print(&o)
}

/// Exit codes, so scripts can tell "you didn't allow it" from "it broke".
mod exit {
    /// host-side trouble: bad paths, unreadable png, broken manifest
    pub const ERROR: u8 = 1;
    // 2 is clap's, for usage errors
    /// the manifest asks for something that wasn't granted
    pub const NOT_GRANTED: u8 = 3;
    /// the plugin ran and failed: status code, trap, fuel, memory
    pub const PLUGIN: u8 = 4;
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e:#}");
            let code = match e.downcast_ref::<plughost::PluginError>() {
                Some(plughost::PluginError::NotGranted { .. }) => exit::NOT_GRANTED,
                Some(_) => exit::PLUGIN,
                None => exit::ERROR,
            };
            std::process::ExitCode::from(code)
        }
    }
}

fn run(cli: Cli) -> Result<()> {
    match cli.cmd {
        Cmd::Run {
            manifest,
            input,
            output,
            grants,
            param,
            verbose,
        } => {
            let mut plugin = Plugin::load(&manifest)?;
            for kv in &param {
                let (k, v) = kv
                    .split_once('=')
                    .ok_or_else(|| anyhow::anyhow!("expected KEY=VALUE, got {kv:?}"))?;
                plugin.set_param(k, v)?;
            }
            let granted = plugin.resolve(&grants.policy(&plugin.manifest.name)?)?;
            if verbose {
                eprintln!("granted: {granted}");
            }
            for w in &granted.withheld {
                eprintln!("warning: withholding {w}");
            }
            let mut img = image::load_png(&input)?;
            let stats = plugin.process(&granted, &mut img.rgba, img.width, img.height)?;
            image::save_png(&output, &img)?;
            if verbose {
                for line in stats.stderr.lines() {
                    eprintln!("[{}] {line}", plugin.manifest.name);
                }
                eprintln!(
                    "{} {}: {} -> {}",
                    plugin.manifest.name,
                    plugin.manifest.version,
                    input.display(),
                    output.display()
                );
                eprintln!(
                    "compiled in {:.1?}, ran in {:.1?}, fuel used {}",
                    plugin.compile_time, stats.elapsed, stats.fuel_used
                );
            }
        }
        Cmd::Inspect { manifest, json } => inspect(&manifest, json)?,
        Cmd::Gen {
            pattern,
            output,
            size: (w, h),
            seed,
        } => {
            let img = synth::render_seeded(pattern, w, h, seed);
            image::save_png(&output, &img)?;
        }
    }
    Ok(())
}
