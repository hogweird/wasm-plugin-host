// The plughost filter ABI, from the JS side. Mirrors crates/plughost/src/plugin.rs.

export const ABI_VERSION = 1;

export const Status = {
  OK: 0,
  BAD_INPUT: 1,
  BAD_PARAM: 2,
  PLUGIN_ERROR: 16,
} as const;

export function describeStatus(code: number): string {
  if (code === Status.BAD_INPUT) return "bad input (buffer length does not match width*height*4)";
  if (code === Status.BAD_PARAM) return "bad parameter";
  if (code >= Status.PLUGIN_ERROR) return "plugin specific error";
  return "unknown status";
}

export interface FilterExports {
  memory: WebAssembly.Memory;
  plugin_abi_version(): number;
  alloc(len: number): number;
  dealloc(ptr: number, len: number): void;
  process(ptr: number, len: number, width: number, height: number): number;
  configure?(ptr: number, len: number): number;
  _initialize?(): void;
}

export class PluginError extends Error {
  /** whatever the plugin wrote to stderr before failing */
  stderr = "";

  constructor(
    readonly plugin: string,
    message: string,
  ) {
    super(`plugin '${plugin}' ${message}`);
    this.name = "PluginError";
  }
}

const REQUIRED = ["memory", "plugin_abi_version", "alloc", "dealloc", "process"] as const;

export function asFilter(plugin: string, exports: WebAssembly.Exports): FilterExports {
  for (const name of REQUIRED) {
    if (!(name in exports)) throw new PluginError(plugin, `does not export \`${name}\``);
  }
  return exports as unknown as FilterExports;
}

export type Params = Record<string, string>;

/** Copy pixels in, run process(), copy them back. `rgba` is modified in place. */
export function runFilter(
  plugin: string,
  ex: FilterExports,
  rgba: Uint8Array | Uint8ClampedArray,
  width: number,
  height: number,
  params: Params = {},
): void {
  // wasi reactors need their constructors run before anything else
  ex._initialize?.();
  const version = ex.plugin_abi_version();
  if (version !== ABI_VERSION) {
    throw new PluginError(plugin, `speaks ABI v${version}, this host speaks v${ABI_VERSION}`);
  }

  const keys = Object.keys(params);
  if (keys.length > 0) {
    if (!ex.configure) throw new PluginError(plugin, "does not export `configure`");
    const text = new TextEncoder().encode(keys.map((k) => `${k}=${params[k]}\n`).join(""));
    const p = ex.alloc(text.length) >>> 0;
    if (p === 0) throw new PluginError(plugin, `could not allocate ${text.length} bytes`);
    new Uint8Array(ex.memory.buffer, p, text.length).set(text);
    const rc = ex.configure(p, text.length);
    if (rc !== 0) throw new PluginError(plugin, `failed with status ${rc}: ${describeStatus(rc)}`);
  }

  const len = rgba.length;
  const ptr = ex.alloc(len) >>> 0;
  if (ptr === 0) throw new PluginError(plugin, `could not allocate ${len} bytes for the image`);
  // memory.buffer is replaced whenever the plugin grows memory, so take a
  // fresh view after every call that might have allocated
  new Uint8Array(ex.memory.buffer, ptr, len).set(rgba);
  const rc = ex.process(ptr, len, width, height);
  if (rc !== 0) throw new PluginError(plugin, `failed with status ${rc}: ${describeStatus(rc)}`);
  rgba.set(new Uint8Array(ex.memory.buffer, ptr, len));
  ex.dealloc(ptr, len);
}
