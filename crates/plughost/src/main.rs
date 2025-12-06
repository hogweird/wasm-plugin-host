mod manifest;

use std::path::Path;

use anyhow::{Context, Result, bail};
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

    // TODO read a real image
    let (w, h) = (2u32, 2u32);
    let mut px: Vec<u8> = vec![
        255, 0, 0, 255, /**/ 0, 255, 0, 255, //
        0, 0, 255, 255, /**/ 255, 255, 255, 255,
    ];
    println!("before {px:?}");

    let memory = instance
        .get_memory(&mut store, "memory")
        .context("plugin does not export memory")?;
    let alloc = instance.get_typed_func::<i32, i32>(&mut store, "alloc")?;
    let dealloc = instance.get_typed_func::<(i32, i32), ()>(&mut store, "dealloc")?;
    let process = instance.get_typed_func::<(i32, i32, i32, i32), i32>(&mut store, "process")?;

    let len = px.len() as i32;
    let ptr = alloc.call(&mut store, len)?;
    memory.write(&mut store, ptr as usize, &px)?;
    let rc = process.call(&mut store, (ptr, len, w as i32, h as i32))?;
    if rc != 0 {
        bail!("process returned {rc}");
    }
    memory.read(&store, ptr as usize, &mut px)?;
    dealloc.call(&mut store, (ptr, len))?;

    println!("after  {px:?}");
    Ok(())
}
