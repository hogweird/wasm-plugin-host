use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};
use plughost::synth::{self, Pattern};
use plughost::{Plugin, image};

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
    },
    /// Write a synthetic test image
    Gen {
        #[arg(value_enum)]
        pattern: Pattern,
        output: PathBuf,
        /// WIDTHxHEIGHT
        #[arg(long, default_value = "256x256", value_parser = parse_size)]
        size: (u32, u32),
    },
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

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Run {
            manifest,
            input,
            output,
        } => {
            let plugin = Plugin::load(&manifest)?;
            let mut img = image::load_png(&input)?;
            let stats = plugin.process(&mut img.rgba, img.width, img.height)?;
            image::save_png(&output, &img)?;
            eprintln!(
                "{} {}: {} -> {} (fuel used: {})",
                plugin.manifest.name,
                plugin.manifest.version,
                input.display(),
                output.display(),
                stats.fuel_used
            );
        }
        Cmd::Gen {
            pattern,
            output,
            size: (w, h),
        } => {
            let img = synth::render(pattern, w, h);
            image::save_png(&output, &img)?;
        }
    }
    Ok(())
}
