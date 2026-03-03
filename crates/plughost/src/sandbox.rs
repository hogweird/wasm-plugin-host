//! The wasmtime side of things: engine settings, what the linker provides,
//! and a store set up from a `Granted`.

use std::time::Duration;

use anyhow::{Context, Result};
use wasmtime::{Config, Engine, Linker, ResourceLimiter, Store};
use wasmtime_wasi::p1::WasiP1Ctx;
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{DirPerms, FilePerms, HostMonotonicClock, HostWallClock, WasiCtxBuilder};

use crate::manifest::FsMode;
use crate::policy::Granted;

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

pub(crate) struct HostState {
    pub(crate) limits: Limits,
    wasi: WasiP1Ctx,
}

pub(crate) struct Limits {
    max_memory: usize,
    /// set when a grow was refused, so the error can say why the plugin died
    pub(crate) refused: Option<usize>,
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
pub(crate) const STDERR_CAPACITY: usize = 64 * 1024;

pub(crate) fn engine() -> Result<Engine> {
    let mut config = Config::new();
    config.consume_fuel(true);
    Engine::new(&config)
}

pub(crate) fn linker(engine: &Engine) -> Result<Linker<HostState>> {
    let mut linker = Linker::new(engine);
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
    Ok(linker)
}

/// A store with exactly what was granted: env, clocks, preopens, memory
/// limit, fuel. Also hands back the pipe the plugin's stderr goes to.
pub(crate) fn store(
    engine: &Engine,
    granted: &Granted,
) -> Result<(Store<HostState>, MemoryOutputPipe)> {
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
            max_memory: granted.max_memory as usize,
            refused: None,
        },
        wasi,
    };
    let mut store = Store::new(engine, state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(granted.fuel)?;
    Ok((store, stderr))
}
