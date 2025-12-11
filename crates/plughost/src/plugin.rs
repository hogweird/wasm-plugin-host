use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use wasmtime::{Config, Engine, Instance, Module, ResourceLimiter, Store, Trap};

use crate::manifest::Manifest;

pub const ABI_VERSION: i32 = 1;

/// Fuel for one run when the manifest doesn't say. Roughly one unit per
/// wasm instruction, so this is a couple of seconds of work at most.
pub const DEFAULT_FUEL: u64 = 2_000_000_000;

pub const DEFAULT_MEMORY: u64 = 64 << 20;

/// Store data. Only limits for now.
struct HostState {
    limits: Limits,
}

struct Limits {
    max_memory: usize,
    /// set when a grow was refused, so the error can say why the plugin died
    refused: Option<usize>,
}

impl ResourceLimiter for Limits {
    fn memory_growing(&mut self, _current: usize, desired: usize, _max: Option<usize>) -> Result<bool> {
        if desired > self.max_memory {
            self.refused = Some(desired);
            return Ok(false);
        }
        Ok(true)
    }

    fn table_growing(&mut self, _current: usize, desired: usize, _max: Option<usize>) -> Result<bool> {
        Ok(desired <= 100_000)
    }

    fn instances(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }
}

#[derive(Debug)]
pub struct RunStats {
    pub fuel_used: u64,
}

fn describe_status(rc: i32) -> &'static str {
    match rc {
        1 => "bad input (buffer length does not match width*height*4)",
        16.. => "plugin specific error",
        _ => "unknown error",
    }
}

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

        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config)?;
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
    pub fn process(&self, rgba: &mut [u8], width: u32, height: u32) -> Result<RunStats> {
        let budget = self.manifest.capabilities.fuel.unwrap_or(DEFAULT_FUEL);
        let max_memory = self.manifest.capabilities.memory.map_or(DEFAULT_MEMORY, |m| m.0);
        let state = HostState {
            limits: Limits {
                max_memory: max_memory as usize,
                refused: None,
            },
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(budget)?;
        match self.run(&mut store, rgba, width, height) {
            Ok(()) => Ok(RunStats {
                fuel_used: budget - store.get_fuel()?,
            }),
            Err(e) if e.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) => {
                bail!(
                    "plugin '{}' ran out of fuel (budget {budget}); raise `fuel` in the manifest",
                    self.manifest.name
                )
            }
            Err(e) => match store.data().limits.refused {
                Some(wanted) => bail!(
                    "plugin '{}' hit its memory limit: tried to grow to {wanted} bytes, limit is {max_memory}",
                    self.manifest.name
                ),
                None => Err(e),
            },
        }
    }

    fn run(&self, store: &mut Store<HostState>, rgba: &mut [u8], width: u32, height: u32) -> Result<()> {
        let instance = Instance::new(&mut *store, &self.module, &[])?;

        let version = instance
            .get_typed_func::<(), i32>(&mut *store, "plugin_abi_version")
            .context("not a plughost plugin (no plugin_abi_version export)")?
            .call(&mut *store, ())?;
        if version != ABI_VERSION {
            bail!("plugin speaks ABI v{version}, host speaks v{ABI_VERSION}");
        }

        let memory = instance
            .get_memory(&mut *store, "memory")
            .context("plugin does not export memory")?;
        let alloc = instance.get_typed_func::<i32, i32>(&mut *store, "alloc")?;
        let dealloc = instance.get_typed_func::<(i32, i32), ()>(&mut *store, "dealloc")?;
        let process =
            instance.get_typed_func::<(i32, i32, i32, i32), i32>(&mut *store, "process")?;

        let len = i32::try_from(rgba.len()).context("image too large for a 32-bit plugin")?;
        let ptr = alloc.call(&mut *store, len)?;
        if ptr == 0 {
            bail!("plugin could not allocate {len} bytes");
        }
        memory.write(&mut *store, ptr as usize, rgba)?;
        let rc = process.call(&mut *store, (ptr, len, width as i32, height as i32))?;
        if rc != 0 {
            bail!("process() failed with code {rc}: {}", describe_status(rc));
        }
        memory.read(&*store, ptr as usize, rgba)?;
        dealloc.call(&mut *store, (ptr, len))?;
        Ok(())
    }
}
