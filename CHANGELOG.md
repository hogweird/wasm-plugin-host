# Changelog

## Unreleased

- web: the demo page shows what a plugin asks for before you run it.
- web: plugin stderr kept as byte chunks (was a `number[]`).
- Looked at vitest 4.1: it brings a different bundler with its own native
  binaries. Staying on 4.0.x for now.

## 0.1.0 (2026-03-15)

First version worth a number.

### Host (`plughost`)
- `run`, `inspect` (with `--json`) and `gen` (synthetic test images).
- Manifests: env vars, clock, preopened directories (ro/rw), memory limit,
  fuel budget, params. Unknown keys are errors; `net` is refused.
- Grants: `--allow`, `--mount`, `-y`, `--max-memory`, `--max-fuel`,
  `--policy` files, `--partial`. Anything requested and not granted stops the
  run with the flags that would grant it.
- Fuel and memory limits with errors that say which one was hit.
- Only `wasi_snapshot_preview1` imports; `poll_oneoff` stubbed out.
- Plugin stderr captured and shown on failure.
- Exit codes: 3 not granted, 4 plugin failed.
- Images that can't fit in the plugin's memory limit are refused up front;
  a bogus pointer from `alloc` is reported as such.
- `gen --seed` for the noise pattern.
- wasmtime 40.0.4.

### Plugins
- grayscale, invert, sepia, boxblur in Rust and AssemblyScript (byte-identical).
- grain (env + clock) and palette (ro directory, `#rgb` or `#rrggbb` lines),
  Rust only.

### Browser host
- Same ABI, manifests and grant rules in TypeScript. No filesystem, no fuel,
  memory limit checked after the run.
