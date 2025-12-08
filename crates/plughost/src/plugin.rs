use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use wasmtime::{Engine, Instance, Module, Store};

use crate::manifest::Manifest;

pub struct Plugin {
    pub manifest: Manifest,
    pub wasm_path: PathBuf,
    engine: Engine,
    module: Module,
}

impl Plugin {
    pub fn load(manifest_path: &Path) -> Result<Plugin> {
        let src = std::fs::read_to_string(manifest_path)
            .with_context(|| format!("reading {}", manifest_path.display()))?;
        let manifest = Manifest::parse(&src)
            .with_context(|| format!("parsing {}", manifest_path.display()))?;
        let dir = manifest_path.parent().unwrap_or(Path::new("."));
        let wasm_path = dir.join(&manifest.entry);

        let engine = Engine::default();
        let module = Module::from_file(&engine, &wasm_path)
            .with_context(|| format!("loading {}", wasm_path.display()))?;
        Ok(Plugin {
            manifest,
            wasm_path,
            engine,
            module,
        })
    }

    /// Run the filter over an RGBA8 buffer in place.
    pub fn process(&self, rgba: &mut [u8], width: u32, height: u32) -> Result<()> {
        let mut store = Store::new(&self.engine, ());
        let instance = Instance::new(&mut store, &self.module, &[])?;

        let memory = instance
            .get_memory(&mut store, "memory")
            .context("plugin does not export memory")?;
        let alloc = instance.get_typed_func::<i32, i32>(&mut store, "alloc")?;
        let dealloc = instance.get_typed_func::<(i32, i32), ()>(&mut store, "dealloc")?;
        let process =
            instance.get_typed_func::<(i32, i32, i32, i32), i32>(&mut store, "process")?;

        let len = rgba.len() as i32;
        let ptr = alloc.call(&mut store, len)?;
        memory.write(&mut store, ptr as usize, rgba)?;
        let rc = process.call(&mut store, (ptr, len, width as i32, height as i32))?;
        if rc != 0 {
            bail!("process returned {rc}");
        }
        memory.read(&store, ptr as usize, rgba)?;
        dealloc.call(&mut store, (ptr, len))?;
        Ok(())
    }
}
