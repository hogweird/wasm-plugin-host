use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use std::time::Duration;
use wasmtime::{Config, Engine, Linker, Module, ResourceLimiter, Store, Trap};

use wasmtime_wasi::p1::WasiP1Ctx;
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{DirPerms, FilePerms, HostMonotonicClock, HostWallClock, WasiCtxBuilder};

use crate::error::PluginError;
use crate::manifest::{FsMode, Manifest, param_text};
use crate::policy::{self, Granted, Policy};

pub const ABI_VERSION: i32 = 1;

/// The only import module a plugin may use. Everything in it is wired to a
/// WASI context that starts out empty: no env, no preopens, no stdio.
pub const WASI_MODULE: &str = "wasi_snapshot_preview1";

/// What a plugin without the clock capability sees: 1970-01-01T00:00:00
/// forever, and a monotonic clock that never moves. Plugins still work,
/// they just can't tell the time (or use it as a cheap entropy source).
struct FrozenClock;

impl HostWallClock for FrozenClock {
    fn resolution(&self) -> Duration {
        Duration::from_secs(1)
    }
    fn now(&self) -> Duration {
        Duration::ZERO
    }
}

impl HostMonotonicClock for FrozenClock {
    fn resolution(&self) -> u64 {
        1_000_000_000
    }
    fn now(&self) -> u64 {
        0
    }
}

const ERRNO_NOSYS: i32 = 52;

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
    fn memory_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _max: Option<usize>,
    ) -> Result<bool> {
        if desired > self.max_memory {
            self.refused = Some(desired);
            return Ok(false);
        }
        Ok(true)
    }

    fn table_growing(
        &mut self,
        _current: usize,
        desired: usize,
        _max: Option<usize>,
    ) -> Result<bool> {
        Ok(desired <= 100_000)
    }

    fn instances(&self) -> usize {
        1
    }

    fn memories(&self) -> usize {
        1
    }
}

/// How much plugin stderr we keep. Writes past this fail on the guest side.
const STDERR_CAPACITY: usize = 64 * 1024;

#[derive(Debug)]
pub struct RunStats {
    pub fuel_used: u64,
    /// whatever the plugin wrote to stderr (lossy utf-8)
    pub stderr: String,
}

/// Compiling grain takes ~40ms in a debug build; keep the compiled code
/// around in ~/.cache/plughost keyed by a hash of the module.
/// PLUGHOST_NO_CACHE=1 turns it off.
fn cached_module(engine: &Engine, wasm: &[u8]) -> Result<Module> {
    use std::hash::{DefaultHasher, Hash, Hasher};

    let dir = match std::env::var_os("XDG_CACHE_HOME") {
        Some(d) => PathBuf::from(d),
        None => match std::env::var_os("HOME") {
            Some(h) => PathBuf::from(h).join(".cache"),
            None => return Module::new(engine, wasm),
        },
    }
    .join("plughost");
    if std::env::var_os("PLUGHOST_NO_CACHE").is_some() {
        return Module::new(engine, wasm);
    }
    let mut h = DefaultHasher::new();
    wasm.hash(&mut h);
    let path = dir.join(format!("{:016x}.cwasm", h.finish()));
    if path.exists() {
        // SAFETY: we wrote this file ourselves from Module::serialize
        if let Ok(m) = unsafe { Module::deserialize_file(engine, &path) } {
            return Ok(m);
        }
    }
    let module = Module::new(engine, wasm)?;
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(&path, module.serialize()?);
    }
    Ok(module)
}

pub struct Plugin {
    pub manifest: Manifest,
    pub wasm_path: PathBuf,
    /// directory the manifest lives in; fs defaults are relative to it
    pub base_dir: PathBuf,
    /// manifest defaults, then whatever set_param changed
    params: BTreeMap<String, String>,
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
        plugin.check_bundle_paths()?;
        Ok(plugin)
    }

    /// Manifest plus module bytes (binary or text format).
    pub fn from_parts(manifest: Manifest, wasm: &[u8]) -> Result<Plugin> {
        let mut config = Config::new();
        config.consume_fuel(true);
        let engine = Engine::new(&config)?;
        let module = cached_module(&engine, wasm)?;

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
        // Fuel only counts wasm instructions. poll_oneoff with a clock
        // subscription sleeps on the host side, so a plugin could sit there
        // for as long as it likes on a budget of a few hundred units. Image
        // filters have no business sleeping; stub it out.
        linker.allow_shadowing(true);
        linker.func_wrap(
            WASI_MODULE,
            "poll_oneoff",
            |_in: i32, _out: i32, _n: i32, _nevents: i32| -> i32 { ERRNO_NOSYS },
        )?;
        linker.allow_shadowing(false);

        let params = manifest
            .params
            .iter()
            .filter_map(|(k, v)| Some((k.clone(), param_text(v)?)))
            .collect();
        Ok(Plugin {
            manifest,
            params,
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

        let mut wasi = WasiCtxBuilder::new();
        // p1 has no way to open sockets anyway, this is belt and braces
        wasi.allow_tcp(false).allow_udp(false);
        for (k, v) in &granted.env {
            wasi.env(k, v);
        }
        if !granted.clock {
            wasi.wall_clock(FrozenClock).monotonic_clock(FrozenClock);
        }
        // stdout goes nowhere, stderr is kept so failures can say something
        let stderr = MemoryOutputPipe::new(STDERR_CAPACITY);
        wasi.stderr(stderr.clone());
        for pre in &granted.preopens {
            let (dirs, files) = match pre.mode {
                FsMode::Ro => (DirPerms::READ, FilePerms::READ),
                FsMode::Rw => (DirPerms::all(), FilePerms::all()),
            };
            wasi.preopened_dir(&pre.host, &pre.guest, dirs, files)
                .with_context(|| format!("opening {} for {}", pre.host.display(), pre.guest))?;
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

        let result = self.run(&mut store, rgba, width, height);
        let stderr = String::from_utf8_lossy(&stderr.contents()).into_owned();
        match result {
            Ok(()) => Ok(RunStats {
                fuel_used: budget - store.get_fuel()?,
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
            let len = text.len() as i32;
            let ptr = alloc.call(&mut *store, len)?;
            if ptr == 0 {
                return Err(PluginError::AllocFailed {
                    plugin: self.name(),
                    size: len as u64,
                }
                .into());
            }
            memory.write(&mut *store, ptr as u32 as usize, text.as_bytes())?;
            let rc = configure.call(&mut *store, (ptr, len))?;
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
                stderr: String::new(),
            }
            .into());
        }
        memory.read(&*store, ptr_u, rgba)?;
        dealloc.call(&mut *store, (ptr, len))?;
        Ok(())
    }
}
