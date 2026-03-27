# wasm-plugin-host

Image filter plugins as WebAssembly modules, each with a manifest saying what it
is allowed to touch. The host (`plughost`, Rust + wasmtime) gives a plugin
exactly what its manifest asks for *and* the user allows, and nothing else.

```
plughost run dist/boxblur/plugin.toml in.png out.png
```

## Building

Needs Rust (1.89+) with the `wasm32-unknown-unknown` and `wasm32-wasip1`
targets, and Node 24 for the AssemblyScript plugins and the browser host.

```sh
rustup target add wasm32-unknown-unknown wasm32-wasip1
```

Then:

```sh
cargo build --release            # the host, target/release/plughost
./scripts/build-plugins.sh       # rust plugins -> dist/<name>/
npm ci && npm run build:as       # assemblyscript plugins -> dist/<name>-as/
cargo test                       # host tests (+ rust/AS parity if dist/ exists)
npm test                         # browser host tests (vitest, runs in node)
```

Each bundle in `dist/` is a directory with a `plugin.toml` and the `.wasm` it
points at.

## Trying it

There are no sample images in the repo; make some:

```sh
plughost gen gradient grad.png --size 320x200
plughost gen checker check.png
plughost run dist/sepia/plugin.toml grad.png sepia.png
plughost run dist/boxblur-as/plugin.toml check.png blurred.png -v
```

Plugins: `grayscale`, `invert`, `sepia`, `boxblur`, each in Rust
(`plugins/rust/`) and AssemblyScript (`plugins/as/`), which produce identical
bytes (there's a test for that). Plus two Rust-only ones that need
capabilities: `grain` (env + clock) and `palette` (a read-only directory).

```sh
GRAIN_SEED=7 plughost run dist/grain/plugin.toml grad.png grainy.png --allow env:GRAIN_SEED --allow clock
plughost run dist/palette/plugin.toml grad.png cga.png --allow fs:/palettes -p palette=cga
plughost inspect dist/grain/plugin.toml     # what it asks for, before you grant it
```

`scripts/demo.sh` runs every bundle over a few synthetic images into
`out/demo/`.

## Manifest

```toml
name = "example"
version = "0.1.0"
description = "optional, shown by inspect"
entry = "example.wasm"        # relative to this file

[capabilities]
env = ["EXAMPLE_SEED"]        # env vars it may read (if set on the host)
clock = true                  # real wall/monotonic clocks
memory = "32MiB"              # linear memory cap (default 64MiB)
fuel = 500_000_000            # CPU budget per run (default 2e9)

[[capabilities.fs]]
guest = "/luts"               # where the plugin sees it
mode = "ro"                   # ro | rw
default = "luts"              # host dir, relative to the manifest, inside the bundle

[params]                      # passed to configure(); override with -p key=value
strength = 3
```

Unknown keys are errors, so a typo'd capability doesn't silently vanish.

## Permissions

Nothing is granted by default. If a manifest asks for something you haven't
allowed, `plughost run` refuses to start and prints the flags that would allow
it:

```
error: plugin 'needy' asks for things that were not granted:
    env GRAIN_SEED                         --allow env:GRAIN_SEED
    clock                                  --allow clock
    fs /luts (ro) from dist/needy/luts     --allow fs:/luts
    fs /out (rw), no host dir given        --mount /out=<dir>
    memory 512 MiB                         --max-memory 512MiB
pass the flags above, or -y to grant everything it asks for
```

Grants you always give can live in a policy file instead (see
[examples/policy.toml](examples/policy.toml)):

```toml
[plugins.grain]
allow = ["env:GRAIN_SEED", "clock"]

[plugins.palette]
allow = ["fs:/palettes"]
mounts = { "/palettes" = "my-palettes" }
```

`--mount` paths are relative to where you run `plughost`; `mounts` in a policy
file are relative to the policy file.

`--partial` runs the plugin anyway with only what was granted, warning about the
rest. Whether that's useful depends on the plugin; `grain` falls back to a fixed
seed, `palette` just fails with a message saying it can't read its palette.

What a plugin gets when something is *not* granted:

| capability | not granted |
|---|---|
| env | variable isn't there |
| clock | wall clock reads 1970-01-01, monotonic clock never moves |
| fs | directory isn't preopened, nothing to resolve paths against |
| memory | `memory.grow` past the cap fails; reported as a memory limit error |
| fuel | trap when it runs out; reported as out of fuel |

Network: there is none, see below.

Some things are always on: stderr (captured, 64 KiB, shown when a plugin fails or
with `-v`) and `random_get`. `poll_oneoff` is stubbed to ENOSYS, because sleeping
happens on the host side where fuel doesn't tick.

Exit codes: 0 fine, 1 host-side error (paths, pngs, manifest), 2 usage,
3 not granted, 4 the plugin failed (status, trap, fuel, memory).

### Network (future work)

Denied, and not just by default: a manifest that mentions `net` is rejected.
Plugins may only import `wasi_snapshot_preview1`, and preview1 can't open
sockets at all (its `sock_*` calls only work on sockets handed in by the host,
and none are).

If it ever happens it would look something like:

```toml
[capabilities]
net = ["tiles.example.org:443"]
```

on top of WASI preview2 sockets, with wasmtime's `socket_addr_check` letting
through only the listed host:port pairs, name lookups resolved by the host, and
`--allow net:tiles.example.org:443` to grant it. The hard part isn't the
plumbing. An image filter with network access can send your pixels anywhere,
and an allowlist doesn't help much once the allowed host is one the plugin
author controls. For filters there's no good reason to have it, so for now
there's no way to ask.

### What this doesn't protect against

- **Bugs in wasmtime or cranelift.** The sandbox is only as good as they are.
  Keep wasmtime current (it's pinned to 40.x here because 41+ wants a newer
  rustc than this builds with).
- **Wall-clock time.** Fuel counts instructions, not seconds. A plugin can't
  sleep (`poll_oneoff` is stubbed) but slow host calls still take real time.
- **The host itself.** A huge image is decoded before the plugin ever runs;
  `plughost` refuses images that can't fit in the plugin's memory limit, but
  the decode has already happened by then.
- **Side channels.** A plugin that's granted the clock can do timing
  experiments. Not a concern for image filters, but nothing stops it.
- **What you grant.** `-y` grants whatever the manifest asks for, and an `rw`
  directory is writable. Read the `inspect` output first.

## Browser host

`web/` is the same thing in TypeScript, for running plugins in a page (or node).
Same ABI, same manifest, same "requested AND allowed" rule:

```ts
import { Plugin, parseManifest } from "./web/dist/host.js";

const manifest = parseManifest(await (await fetch("dist/boxblur/plugin.toml")).text());
const plugin = await Plugin.load(manifest, await (await fetch("dist/boxblur/boxblur.wasm")).arrayBuffer());
await plugin.process(imageData, { params: { radius: "4" }, policy: { clock: false } });
```

Differences from the Rust host:

- there is no filesystem, so a plugin that asks for `fs` can't be granted it;
- env values come from the page (`policy.env`), not from a process environment;
- no fuel. A plugin that loops forever will hang the thread it runs on;
- the memory limit is checked after the run, since the plugin owns its memory.

There's a demo page: `npm run build:web`, serve the repo root
(`python3 -m http.server`) and open `/web/`.

## ABI

A plugin exports `memory`, `plugin_abi_version() -> i32` (1), `alloc(len) -> ptr`,
`dealloc(ptr, len)` and `process(ptr, len, width, height) -> status`. The host
copies RGBA8 pixels into the buffer from `alloc`, calls `process`, and copies
them back. Status 0 is success, 1 is bad input, 2 is a bad param, 16+ is
plugin-specific. The details, including params and what WASI calls see, are in
[docs/abi.md](docs/abi.md).

## Writing a plugin

Rust: a `cdylib` crate depending on `crates/plugin-abi`, which provides the
exports. Copy `plugins/rust/invert` and change the function:

```rust
use plugin_abi::{Image, status};

fn posterize(img: &mut Image) -> Result<(), i32> {
    let levels: u32 = img.params.get_or("levels", 4)?;
    if !(2..=256).contains(&levels) {
        return Err(status::BAD_PARAM);
    }
    let step = 255 / (levels - 1);
    for p in img.pixels() {
        for c in &mut p[..3] {
            *c = ((*c as u32 + step / 2) / step * step).min(255) as u8;
        }
    }
    Ok(())
}

plugin_abi::export_filter!(posterize);
```

with `[params] levels = 4` in its `plugin.toml`. Plugins that use WASI (env,
clock, files) set `target = "wasm32-wasip1"` under `[package.metadata.plughost]`
so the build script picks the right target; see `plugins/rust/grain`.

AssemblyScript: a file in `plugins/as/assembly/` that re-exports the ABI bits
and has a `process`, plus `plugins/as/<name>.toml`:

```ts
import { BAD_INPUT, OK, badInput } from "./abi";
export { alloc, dealloc, plugin_abi_version } from "./abi";

export function process(ptr: usize, len: usize, width: u32, height: u32): i32 {
  if (badInput(ptr, len, width, height)) return BAD_INPUT;
  for (let p = ptr; p < ptr + len; p += 4) store<u8>(p, 0); // no more red
  return OK;
}
```

Anything else that compiles to wasm32 works too if it exports the right things.

## License

MIT
