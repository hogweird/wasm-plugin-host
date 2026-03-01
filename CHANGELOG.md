# Changelog

## Unreleased

Nothing has been tagged yet. Roughly what exists, as of 2026-03-01:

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
- wasmtime 40.

### Plugins
- grayscale, invert, sepia, boxblur in Rust and AssemblyScript (byte-identical).
- grain (env + clock) and palette (ro directory), Rust only.

### Browser host
- Same ABI, manifests and grant rules in TypeScript. No filesystem, no fuel,
  memory limit checked after the run.
