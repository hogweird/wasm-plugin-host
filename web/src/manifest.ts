// plugin.toml, same rules as crates/plughost/src/manifest.rs.

import { parseToml, type TomlTable, type TomlValue } from "./toml.js";

export type FsMode = "ro" | "rw";

export interface FsRequest {
  guest: string;
  mode: FsMode;
  default?: string;
}

export interface Capabilities {
  env: string[];
  clock: boolean;
  /** bytes */
  memory?: number;
  fuel?: number;
  fs: FsRequest[];
}

export type ParamValue = string | number | boolean;

export interface Manifest {
  name: string;
  version: string;
  entry: string;
  capabilities: Capabilities;
  params: Record<string, ParamValue>;
}

export class ManifestError extends Error {}

const UNITS: Record<string, number> = { "": 1, B: 1, K: 1024, KiB: 1024, M: 1 << 20, MiB: 1 << 20, G: 1 << 30, GiB: 1 << 30 };

export function parseSize(s: string): number | null {
  const m = /^\s*(\d+)\s*([A-Za-z]*)\s*$/.exec(s);
  if (!m || !(m[2] in UNITS)) return null;
  return Number(m[1]) * UNITS[m[2]];
}

function str(t: TomlTable, key: string, required: true): string;
function str(t: TomlTable, key: string, required: false): string | undefined;
function str(t: TomlTable, key: string, required: boolean): string | undefined {
  const v = t[key];
  if (v === undefined && !required) return undefined;
  if (typeof v !== "string") throw new ManifestError(`${key} must be a string`);
  return v;
}

function table(v: TomlValue | undefined, what: string): TomlTable {
  if (v === undefined) return {};
  if (typeof v !== "object" || Array.isArray(v)) throw new ManifestError(`${what} must be a table`);
  return v;
}

export function parseManifest(src: string): Manifest {
  const doc = parseToml(src);
  for (const k of Object.keys(doc)) {
    if (!["name", "version", "entry", "capabilities", "params", "description"].includes(k)) {
      throw new ManifestError(`unknown key ${k}`);
    }
  }
  const caps = table(doc.capabilities, "capabilities");
  if ("net" in caps) throw new ManifestError("network access is not supported (yet)");

  const env = caps.env ?? [];
  if (!Array.isArray(env) || !env.every((e) => typeof e === "string" && e !== "" && !e.includes("="))) {
    throw new ManifestError("capabilities.env must be a list of variable names");
  }

  let memory: number | undefined;
  if (typeof caps.memory === "number") memory = caps.memory;
  else if (typeof caps.memory === "string") {
    const n = parseSize(caps.memory);
    if (n === null) throw new ManifestError(`bad size ${JSON.stringify(caps.memory)}`);
    memory = n;
  } else if (caps.memory !== undefined) throw new ManifestError("capabilities.memory must be a size");

  if (caps.fuel !== undefined && typeof caps.fuel !== "number") throw new ManifestError("capabilities.fuel must be a number");
  if (caps.clock !== undefined && typeof caps.clock !== "boolean") throw new ManifestError("capabilities.clock must be true/false");

  const fsRaw = caps.fs ?? [];
  if (!Array.isArray(fsRaw)) throw new ManifestError("capabilities.fs must be [[capabilities.fs]] tables");
  const fs = fsRaw.map((f): FsRequest => {
    const t = table(f, "capabilities.fs entry");
    const guest = str(t, "guest", true);
    if (!guest.startsWith("/") || guest.includes("..")) throw new ManifestError(`fs guest path must be absolute: ${guest}`);
    const mode = str(t, "mode", false) ?? "ro";
    if (mode !== "ro" && mode !== "rw") throw new ManifestError(`fs mode must be ro or rw, not ${mode}`);
    const def = str(t, "default", false);
    if (def !== undefined && (def.startsWith("/") || def.split("/").includes(".."))) {
      throw new ManifestError(`fs default ${def} must be a relative path inside the bundle`);
    }
    return { guest, mode, default: def };
  });

  const params: Record<string, ParamValue> = {};
  for (const [k, v] of Object.entries(table(doc.params, "params"))) {
    if (typeof v === "object") throw new ManifestError(`param ${k} must be a string, number or bool`);
    params[k] = v;
  }

  return {
    name: str(doc, "name", true),
    version: str(doc, "version", true),
    entry: str(doc, "entry", true),
    capabilities: {
      env: env as string[],
      clock: caps.clock === true,
      memory,
      fuel: caps.fuel as number | undefined,
      fs,
    },
    params,
  };
}
