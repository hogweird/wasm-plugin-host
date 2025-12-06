mod manifest;

use std::path::Path;

use anyhow::{Context, Result};
use manifest::Manifest;
use wasmtime::{Engine, Instance, Module, Store};

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: plughost <plugin.toml> <in> <out>");
        std::process::exit(2);
    }
    let manifest_path = Path::new(&args[1]);
    let src = std::fs::read_to_string(manifest_path).context("reading manifest")?;
    let m = Manifest::parse(&src)?;

    let dir = manifest_path.parent().unwrap_or(Path::new("."));
    let wasm = dir.join(&m.entry);

    let engine = Engine::default();
    let module = Module::from_file(&engine, &wasm)
        .with_context(|| format!("loading {}", wasm.display()))?;
    let mut store = Store::new(&engine, ());
    let instance = Instance::new(&mut store, &module, &[])?;

    for export in module.exports() {
        println!("export {} {:?}", export.name(), export.ty());
    }
    if let Some(f) = instance.get_func(&mut store, "hello") {
        let f = f.typed::<(), i32>(&store)?;
        println!("hello() = {}", f.call(&mut store, ())?);
    }
    Ok(())
}
