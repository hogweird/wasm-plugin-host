use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use wasmtime::{Config, Engine, Linker, Module, ResourceLimiter, Store, Trap};
use wasmtime_wasi::{DirPerms, FilePerms, WasiCtxBuilder};
use wasmtime_wasi::p1::WasiP1Ctx;

use crate::error::PluginError;
use crate::manifest::{FsMode, Manifest};

pub const ABI_VERSION: i32 = 1;

/// Fuel for one run when the manifest doesn't say. Roughly one unit per
/// wasm instruction, so this is a couple of seconds of work at most.
pub const DEFAULT_FUEL: u64 = 2_000_000_000;

pub const DEFAULT_MEMORY: u64 = 64 << 20;

/// The only import module a plugin may use. Everything in it is wired to a
/// WASI context that starts out empty: no env, no preopens, no stdio.
pub const WASI_MODULE: &str = "wasi_snapshot_preview1";

struct HostState {
    limits: Limits,
    wasi: WasiP1Ctx,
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

pub struct Plugin {
    pub manifest: Manifest,
    pub wasm_path: PathBuf,
    /// directory the manifest lives in; fs defaults are relative to it
    pub base_dir: PathBuf,
    engine: Engine,
    module: Module,
    linker: Linker<HostState>,
}

impl Plugin {
    pub fn load(manifest_path: &Path) -> Result<Plugin> {
        let src = std::fs::read_to_string(manifest_path)
            .with_context(|| format!("reading {}", manifest_path.display()))?;
        let manifest = Manifest::parse(&src)
            .with_context(|| format!("parsing {}", manifest_path.display()))?;
        let dir = manifest_path.parent().unwrap_or(Path::new("."));
        let wasm_path = dir.join(&manifest.entry);
        let wasm = std::fs::read(&wasm_path)
            .with_context(|| format!("reading {}", wasm_path.display()))?;
        let mut plugin = Plugin::from_parts(manifest, &wasm)
            .with_context(|| format!("loading {}", wasm_path.display()))?;
        plugin.wasm_path = wasm_path;
        plugin.base_dir = dir.to_path_buf();
        Ok(plugin)
    }

    /// Manifest plus module bytes (binary or text format).
    pub fn from_parts(manifest: Manifest, wasm: &[u8]) -> Result<Plugin> {
        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config)?;
        let module = Module::new(&engine, wasm)?;

        for import in module.imports() {
            if import.module() != WASI_MODULE {
                return Err(PluginError::UnsupportedImport {
                    plugin: manifest.name.clone(),
                    module: import.module().to_string(),
                    name: import.name().to_string(),
                }
                .into());
            }
        }

        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p1::add_to_linker_sync(&mut linker, |s: &mut HostState| &mut s.wasi)?;

        Ok(Plugin {
            manifest,
            wasm_path: PathBuf::new(),
            base_dir: PathBuf::from("."),
            engine,
            module,
            linker,
        })
    }

    fn name(&self) -> String {
        self.manifest.name.clone()
    }

    /// Run the filter over an RGBA8 buffer in place.
    pub fn process(&self, rgba: &mut [u8], width: u32, height: u32) -> Result<RunStats> {
        let budget = self.manifest.capabilities.fuel.unwrap_or(DEFAULT_FUEL);
        let max_memory = self.manifest.capabilities.memory.map_or(DEFAULT_MEMORY, |m| m.0);
        let mut wasi = WasiCtxBuilder::new();
        // p1 has no way to open sockets anyway, this is belt and braces
        wasi.allow_tcp(false).allow_udp(false);
        // only the variables the manifest names, and only if they're set
        for name in &self.manifest.capabilities.env {
            if let Ok(value) = std::env::var(name) {
                wasi.env(name, value);
            }
        }
        for req in &self.manifest.capabilities.fs {
            let Some(default) = &req.default else {
                bail!("no host directory for {} (TODO: let the user pick one)", req.guest);
            };
            let host = self.base_dir.join(default);
            let (dirs, files) = match req.mode {
                FsMode::Ro => (DirPerms::READ, FilePerms::READ),
                FsMode::Rw => (DirPerms::all(), FilePerms::all()),
            };
            eprintln!("preopen {} -> {} {:?}", host.display(), req.guest, req.mode);
            wasi.preopened_dir(&host, &req.guest, dirs, files)
                .with_context(|| format!("opening {} for {}", host.display(), req.guest))?;
        }
        let wasi = wasi.build_p1();
        let state = HostState {
            limits: Limits {
                max_memory: max_memory as usize,
                refused: None,
            },
            wasi,
        };
        let mut store = Store::new(&self.engine, state);
        store.limiter(|s| &mut s.limits);
        store.set_fuel(budget)?;

        match self.run(&mut store, rgba, width, height) {
            Ok(()) => Ok(RunStats {
                fuel_used: budget - store.get_fuel()?,
            }),
            Err(e) => {
                // fuel first: a plugin can survive a refused grow and then
                // spin, and blaming memory for that would be confusing
                if e.downcast_ref::<Trap>() == Some(&Trap::OutOfFuel) {
                    return Err(PluginError::OutOfFuel {
                        plugin: self.name(),
                        budget,
                    }
                    .into());
                }
                // a refused grow usually surfaces as an unreachable trap
                // (rust's alloc error handler) or a null from alloc, both
                // of which are less useful than saying it hit the limit
                if let Some(wanted) = store.data().limits.refused {
                    return Err(PluginError::MemoryLimit {
                        plugin: self.name(),
                        wanted: wanted as u64,
                        limit: max_memory,
                    }
                    .into());
                }
                if e.is::<PluginError>() {
                    return Err(e);
                }
                Err(PluginError::Trap {
                    plugin: self.name(),
                    source: e,
                }
                .into())
            }
        }
    }

    fn run(&self, store: &mut Store<HostState>, rgba: &mut [u8], width: u32, height: u32) -> Result<()> {
        let instance = self.linker.instantiate(&mut *store, &self.module)?;
        let missing = |export| PluginError::MissingExport {
            plugin: self.name(),
            export,
        };

        // wasi reactors (rust cdylib on wasm32-wasip1) need their ctors run
        if let Ok(init) = instance.get_typed_func::<(), ()>(&mut *store, "_initialize") {
            init.call(&mut *store, ())?;
        }

        let version = instance
            .get_typed_func::<(), i32>(&mut *store, "plugin_abi_version")
            .map_err(|_| missing("plugin_abi_version"))?
            .call(&mut *store, ())?;
        if version != ABI_VERSION {
            return Err(PluginError::AbiMismatch {
                plugin: self.name(),
                found: version,
                expected: ABI_VERSION,
            }
            .into());
        }

        let memory = instance
            .get_memory(&mut *store, "memory")
            .ok_or_else(|| missing("memory"))?;
        let alloc = instance
            .get_typed_func::<i32, i32>(&mut *store, "alloc")
            .map_err(|_| missing("alloc"))?;
        let dealloc = instance
            .get_typed_func::<(i32, i32), ()>(&mut *store, "dealloc")
            .map_err(|_| missing("dealloc"))?;
        let process = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&mut *store, "process")
            .map_err(|_| missing("process"))?;

        let len = i32::try_from(rgba.len()).context("image too large for a 32-bit plugin")?;
        let ptr = alloc.call(&mut *store, len)?;
        if ptr == 0 {
            return Err(PluginError::AllocFailed {
                plugin: self.name(),
                size: len as u64,
            }
            .into());
        }
        // pointers are u32 on the guest side; `as usize` on the i32 would
        // sign-extend anything above 2 GiB
        let ptr_u = ptr as u32 as usize;
        memory.write(&mut *store, ptr_u, rgba)?;
        let rc = process.call(&mut *store, (ptr, len, width as i32, height as i32))?;
        if rc != 0 {
            return Err(PluginError::Status {
                plugin: self.name(),
                code: rc,
            }
            .into());
        }
        memory.read(&*store, ptr_u, rgba)?;
        dealloc.call(&mut *store, (ptr, len))?;
        Ok(())
    }
}
