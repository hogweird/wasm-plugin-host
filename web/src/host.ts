// Browser (or any JS runtime) host for plughost plugins.

import { asFilter, type Params, PluginError, runFilter } from "./abi.js";
import type { Manifest } from "./manifest.js";
import { type Policy, resolve } from "./policy.js";
import { WASI_MODULE, Wasi } from "./wasi.js";

export { parseManifest, type Manifest } from "./manifest.js";
export { NotGrantedError, type Policy, requests } from "./policy.js";

export interface RunResult {
  stderr: string;
  withheld: string[];
}

export interface ProcessOptions {
  policy?: Policy;
  params?: Params;
}

export interface RgbaImage {
  width: number;
  height: number;
  data: Uint8Array | Uint8ClampedArray;
}

export class Plugin {
  private constructor(
    readonly manifest: Manifest,
    private readonly module: WebAssembly.Module,
  ) {}

  static async load(manifest: Manifest, wasm: BufferSource): Promise<Plugin> {
    const module = await WebAssembly.compile(wasm);
    for (const i of WebAssembly.Module.imports(module)) {
      if (i.module !== WASI_MODULE) {
        throw new PluginError(manifest.name, `imports \`${i.module}::${i.name}\`; only ${WASI_MODULE} is provided`);
      }
    }
    return new Plugin(manifest, module);
  }

  // TODO: no fuel here, so a plugin that spins hangs whatever thread it's
  // on. Running it in a Worker and terminate()-ing on a deadline would do.

  /**
   * Runs the filter on a fresh instance. Modifies `image.data` in place.
   * Throws NotGrantedError before running anything if the manifest asks for
   * more than `policy` allows.
   */
  async process(image: RgbaImage, { policy = {}, params = {} }: ProcessOptions = {}): Promise<RunResult> {
    const granted = resolve(this.manifest, policy);
    const wasi = new Wasi({ env: granted.env, clock: granted.clock });
    const instance = await WebAssembly.instantiate(this.module, wasi.imports(this.module));
    const ex = asFilter(this.manifest.name, instance.exports);
    wasi.memory = ex.memory;
    const merged: Params = {};
    for (const [k, v] of Object.entries(this.manifest.params ?? {})) merged[k] = String(v);
    for (const [k, v] of Object.entries(params)) {
      if (!Object.hasOwn(merged, k)) {
        const known = Object.keys(merged).join(", ") || "none";
        throw new PluginError(this.manifest.name, `has no param '${k}' (it has: ${known})`);
      }
      if (v.includes("\n")) throw new PluginError(this.manifest.name, `param '${k}' can't contain newlines`);
      merged[k] = v;
    }
    try {
      runFilter(this.manifest.name, ex, image.data, image.width, image.height, merged);
      // The plugin exports its own memory, so there's no way to cap
      // memory.grow from out here the way wasmtime's limiter does. Checking
      // afterwards at least means a plugin can't get away with it.
      const used = ex.memory.buffer.byteLength;
      if (used > granted.maxMemory) {
        throw new PluginError(this.manifest.name, `hit its memory limit: grew to ${used} bytes, limit is ${granted.maxMemory}`);
      }
    } catch (e) {
      const err = e instanceof PluginError ? e : new PluginError(this.manifest.name, `trapped: ${e}`);
      err.stderr = wasi.stderr;
      throw err;
    }
    return { stderr: wasi.stderr, withheld: granted.withheld };
  }
}
