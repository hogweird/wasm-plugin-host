# Filter ABI, version 1

What a module has to look like for `plughost` (and the browser host in `web/`)
to run it. `crates/plugin-abi` (Rust) and `plugins/as/assembly/abi.ts`
(AssemblyScript) implement all of this; anything else that compiles to wasm32
can too.

## Exports

| export | signature | |
|---|---|---|
| `memory` | memory | the module's own linear memory |
| `plugin_abi_version` | `() -> i32` | must return `1` |
| `alloc` | `(len: i32) -> i32` | pointer to `len` fresh bytes, `0` on failure |
| `dealloc` | `(ptr: i32, len: i32)` | free something `alloc` returned |
| `process` | `(ptr: i32, len: i32, width: i32, height: i32) -> i32` | run the filter, return a status |
| `configure` | `(ptr: i32, len: i32) -> i32` | only needed if the manifest has `[params]` |
| `_initialize` | `()` | optional; called first if present (wasi reactors) |

Pointers and lengths are unsigned 32-bit values passed as `i32`. Hosts treat
them as `u32`, so pointers above 2 GiB are fine.

## One run

For every image the host:

1. instantiates the module fresh (nothing survives between runs);
2. calls `_initialize` if it's exported;
3. calls `plugin_abi_version` and refuses anything but `1`;
4. if there are params: `alloc`s room for the params text, writes it,
   calls `configure(ptr, len)`;
5. `alloc(width * height * 4)`, copies the pixels in;
6. calls `process(ptr, len, width, height)`;
7. on status 0, copies `len` bytes back from `ptr` as the result;
8. calls `dealloc(ptr, len)`.

Pixels are RGBA, 8 bits per channel, row major, no padding, not premultiplied.
`len` is always exactly `width * height * 4`; a plugin should return status 1
if it isn't (a hand-written host could get it wrong).

The filter works in place. If it needs scratch space it allocates it itself,
and that counts against its memory limit.

## Status codes

| status | meaning |
|---|---|
| 0 | ok |
| 1 | bad input: null pointer, or `len != width * height * 4` |
| 2 | bad parameter: missing, unparseable, out of range |
| 3-15 | reserved |
| 16+ | plugin-specific; write something to stderr to explain |

## Params

The host sends params as UTF-8 text, one `key=value` per line, each line ending
in `\n`. Keys are the ones the manifest declares under `[params]`; values are
the manifest defaults unless overridden (`--param key=value`). Everything is
text: `radius = 3` arrives as `radius=3`, `mono = true` as `mono=true`.
Values never contain newlines; they may contain `=` (split on the first one).

`configure` is called at most once per instance, before `process`.

## Imports

Only `wasi_snapshot_preview1` functions. A module importing anything else is
refused at load time, before any code runs.

What the WASI calls actually see depends on what was granted:

| | granted | not granted |
|---|---|---|
| `environ_*` | the named variables (if set) | nothing |
| `clock_*` | real clocks | wall clock at 0 (1970), monotonic at 0 |
| `path_*`, `fd_*` on dirs | the preopened directories | no preopens at all |
| `fd_write` to 2 | captured, up to 64 KiB | same |
| `fd_write` to 1 | discarded | same |
| `random_get` | real randomness | same |
| `poll_oneoff` | `ENOSYS` | `ENOSYS` |
| `sock_*` | nothing to operate on | same |

`poll_oneoff` is always `ENOSYS`: sleeping happens on the host side, where fuel
isn't counted, so allowing it would make the CPU budget meaningless.

## Limits

- **memory**: `memory.grow` past the limit fails (returns -1). Most allocators
  then return null or trap; either way the host reports a memory limit error,
  with the size that was asked for.
- **fuel**: roughly one unit per wasm instruction, counted over the whole run
  (`_initialize`, `configure`, `process`, everything). Running out traps.
- one memory, one instance, tables up to 100k elements.

## Versioning

`plugin_abi_version` exists so this can change. Anything that would break an
existing plugin (signatures, the meaning of a status, the pixel format) gets a
new version number; additions that old plugins can ignore (a new optional
export) don't.
