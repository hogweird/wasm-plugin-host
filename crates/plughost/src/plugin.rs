use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use wasmtime::{Engine, Linker, Module, Store, Trap};

use crate::error::PluginError;
use crate::manifest::{Manifest, param_text};
use crate::policy::{self, Granted, Policy};
use crate::sandbox::{self, HostState};

pub const ABI_VERSION: i32 = 1;

#[derive(Debug)]
pub struct RunStats {
    pub fuel_used: u64,
    /// instantiate + process, wall clock
    pub elapsed: Duration,
    /// whatever the plugin wrote to stderr (lossy utf-8)
    pub stderr: String,
}

pub struct Plugin {
    pub manifest: Manifest,
    pub wasm_path: PathBuf,
    /// directory the manifest lives in; fs defaults are relative to it
    pub base_dir: PathBuf,
    /// manifest defaults, then whatever set_param changed
    params: BTreeMap<String, String>,
    /// how long cranelift took, for -v
    pub compile_time: Duration,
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
        // "plugin.toml".parent() is Some(""), which canonicalize chokes on
        let dir = match manifest_path.parent() {
            Some(d) if !d.as_os_str().is_empty() => d,
            _ => Path::new("."),
        };
        let wasm_path = dir.join(&manifest.entry);
        let wasm = std::fs::read(&wasm_path)
            .with_context(|| format!("reading {}", wasm_path.display()))?;
        let mut plugin = Plugin::from_parts(manifest, &wasm)
            .with_context(|| format!("loading {}", wasm_path.display()))?;
        plugin.wasm_path = wasm_path;
        plugin.base_dir = dir.to_path_buf();
        plugin.check_bundle_paths()?;
        Ok(plugin)
    }

    /// Manifest plus module bytes (binary or text format).
    pub fn from_parts(manifest: Manifest, wasm: &[u8]) -> Result<Plugin> {
        let engine = sandbox::engine()?;
        let started = Instant::now();
        let module = Module::new(&engine, wasm)?;
        let compile_time = started.elapsed();

        for import in module.imports() {
            if import.module() != sandbox::WASI_MODULE {
                return Err(PluginError::UnsupportedImport {
                    plugin: manifest.name.clone(),
                    module: import.module().to_string(),
                    name: import.name().to_string(),
                }
                .into());
            }
        }

        let linker = sandbox::linker(&engine)?;

        let params = manifest
            .params
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), param_text(v)?)))
            .collect();
        Ok(Plugin {
            manifest,
            params,
            compile_time,
            wasm_path: PathBuf::new(),
            base_dir: PathBuf::from("."),
            engine,
            module,
            linker,
        })
    }

    /// The manifest validator already refuses `..` and absolute defaults,
    /// but `default = "data"` can still be a symlink to somewhere else.
    fn check_bundle_paths(&self) -> Result<()> {
        let base = self
            .base_dir
            .canonicalize()
            .with_context(|| format!("resolving {}", self.base_dir.display()))?;
        for req in &self.manifest.capabilities.fs {
            let Some(default) = &req.default else {
                continue;
            };
            // missing dirs fail later, when they're opened
            let Ok(real) = base.join(default).canonicalize() else {
                continue;
            };
            if !real.starts_with(&base) {
                return Err(PluginError::OutsideBundle {
                    plugin: self.name(),
                    guest: req.guest.clone(),
                    path: real,
                }
                .into());
            }
        }
        Ok(())
    }

    /// Override a param. Only names the manifest declares are accepted, so
    /// a typo doesn't silently fall back to the default.
    pub fn set_param(&mut self, key: &str, value: &str) -> Result<()> {
        if value.contains('\n') {
            anyhow::bail!("param values can't contain newlines");
        }
        if let Some(v) = self.params.get_mut(key) {
            *v = value.to_string();
            return Ok(());
        }
        let known: Vec<_> = self.params.keys().map(String::as_str).collect();
        anyhow::bail!(
            "plugin '{}' has no param '{key}' (it has: {})",
            self.manifest.name,
            if known.is_empty() {
                "none".to_string()
            } else {
                known.join(", ")
            }
        )
    }

    /// `module::name` for every import
    pub fn imports(&self) -> Vec<String> {
        self.module
            .imports()
            .map(|i| format!("{}::{}", i.module(), i.name()))
            .collect()
    }

    pub fn exports(&self) -> Vec<String> {
        self.module
            .exports()
            .map(|e| e.name().to_string())
            .collect()
    }

    /// Exports the ABI needs that the module doesn't have.
    pub fn missing_exports(&self) -> Vec<&'static str> {
        let have = self.exports();
        [
            "memory",
            "plugin_abi_version",
            "alloc",
            "dealloc",
            "process",
        ]
        .into_iter()
        .filter(|e| !have.iter().any(|h| h == e))
        .collect()
    }

    fn name(&self) -> String {
        self.manifest.name.clone()
    }

    /// What this plugin would get under `policy`, or the list of things it
    /// asks for that the policy doesn't allow.
    pub fn resolve(&self, policy: &Policy) -> Result<Granted> {
        policy::resolve(&self.manifest, &self.base_dir, policy, |k| {
            std::env::var(k).ok()
        })
        .map_err(|missing| {
            PluginError::NotGranted {
                plugin: self.name(),
                missing,
            }
            .into()
        })
    }

    /// Run the filter over an RGBA8 buffer in place.
    pub fn process(
        &self,
        granted: &Granted,
        rgba: &mut [u8],
        width: u32,
        height: u32,
    ) -> Result<RunStats> {
        let budget = granted.fuel;
        let max_memory = granted.max_memory;
        // the pixels have to fit in the plugin's memory along with everything
        // else; no point starting if they can't even fit on their own
        if rgba.len() as u64 > max_memory {
            return Err(PluginError::ImageTooLarge {
                plugin: self.name(),
                size: rgba.len() as u64,
                limit: max_memory,
            }
            .into());
        }

        let (mut store, stderr) = sandbox::store(&self.engine, granted)?;

        let started = Instant::now();
        let result = self.run(&mut store, rgba, width, height);
        let elapsed = started.elapsed();
        let stderr = String::from_utf8_lossy(&stderr.contents()).into_owned();
        match result {
            Ok(()) => Ok(RunStats {
                fuel_used: budget - store.get_fuel()?,
                elapsed,
                stderr,
            }),
            Err(mut e) => {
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
                if let Some(PluginError::Status { stderr: s, .. }) = e.downcast_mut() {
                    *s = stderr;
                    return Err(e);
                }
                if e.is::<PluginError>() {
                    return Err(e);
                }
                Err(PluginError::Trap {
                    plugin: self.name(),
                    source: e,
                    stderr,
                }
                .into())
            }
        }
    }

    fn run(
        &self,
        store: &mut Store<HostState>,
        rgba: &mut [u8],
        width: u32,
        height: u32,
    ) -> Result<()> {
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

        if !self.params.is_empty() {
            let configure = instance
                .get_typed_func::<(i32, i32), i32>(&mut *store, "configure")
                .map_err(|_| missing("configure"))?;
            let mut text = String::new();
            for (k, v) in &self.params {
                text.push_str(k);
                text.push('=');
                text.push_str(v);
                text.push('\n');
            }
            let ptr = self.copy_in(store, memory, &alloc, text.as_bytes())?;
            let rc = configure.call(&mut *store, (ptr, text.len() as i32))?;
            if rc != 0 {
                return Err(PluginError::Status {
                    plugin: self.name(),
                    code: rc,
                    stderr: String::new(),
                }
                .into());
            }
        }
        let dealloc = instance
            .get_typed_func::<(i32, i32), ()>(&mut *store, "dealloc")
            .map_err(|_| missing("dealloc"))?;
        let process = instance
            .get_typed_func::<(i32, i32, i32, i32), i32>(&mut *store, "process")
            .map_err(|_| missing("process"))?;

        let len = i32::try_from(rgba.len()).context("image too large for a 32-bit plugin")?;
        let ptr = self.copy_in(store, memory, &alloc, rgba)?;
        let rc = process.call(&mut *store, (ptr, len, width as i32, height as i32))?;
        if rc != 0 {
            return Err(PluginError::Status {
                plugin: self.name(),
                code: rc,
                stderr: String::new(),
            }
            .into());
        }
        memory.read(&*store, ptr as u32 as usize, rgba)?;
        dealloc.call(&mut *store, (ptr, len))?;
        Ok(())
    }

    /// alloc() room inside the plugin and copy `bytes` there. Checks the
    /// pointer it hands back actually points into its memory, so a broken
    /// allocator gets blamed by name instead of as a generic trap.
    fn copy_in(
        &self,
        store: &mut Store<HostState>,
        memory: wasmtime::Memory,
        alloc: &wasmtime::TypedFunc<i32, i32>,
        bytes: &[u8],
    ) -> Result<i32> {
        let len = bytes.len() as u64;
        let ptr = alloc.call(&mut *store, len as i32)?;
        if ptr == 0 {
            return Err(PluginError::AllocFailed {
                plugin: self.name(),
                size: len,
            }
            .into());
        }
        // pointers are u32 on the guest side; `as usize` on the i32 would
        // sign-extend anything above 2 GiB
        let start = ptr as u32 as u64;
        let size = memory.data_size(&*store) as u64;
        if start + len > size {
            return Err(PluginError::BadPointer {
                plugin: self.name(),
                ptr: start,
                len,
                memory: size,
            }
            .into());
        }
        memory.write(&mut *store, start as usize, bytes)?;
        Ok(ptr)
    }
}
