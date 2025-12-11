mod error;
mod image;
mod manifest;
mod plugin;

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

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
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Run {
            manifest,
            input,
            output,
        } => {
            let plugin = plugin::Plugin::load(&manifest)?;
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
    }
    Ok(())
}
