// Browser (or any JS runtime) host for plughost plugins.

import { asFilter, type Params, PluginError, runFilter } from "./abi.js";

export interface Manifest {
  name: string;
  version: string;
  entry: string;
  params?: Record<string, string | number | boolean>;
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
    const imports = WebAssembly.Module.imports(module);
    if (imports.length > 0) {
      // TODO wasi
      const i = imports[0];
      throw new PluginError(manifest.name, `imports \`${i.module}::${i.name}\`, not supported yet`);
    }
    return new Plugin(manifest, module);
  }

  /** Runs the filter on a fresh instance. Modifies `image.data` in place. */
  async process(image: RgbaImage, params: Params = {}): Promise<void> {
    const instance = await WebAssembly.instantiate(this.module, {});
    const ex = asFilter(this.manifest.name, instance.exports);
    const merged: Params = {};
    for (const [k, v] of Object.entries(this.manifest.params ?? {})) merged[k] = String(v);
    for (const [k, v] of Object.entries(params)) {
      if (!(k in merged)) throw new PluginError(this.manifest.name, `has no param '${k}'`);
      merged[k] = v;
    }
    runFilter(this.manifest.name, ex, image.data, image.width, image.height, merged);
  }
}
