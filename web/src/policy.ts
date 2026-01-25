// Same idea as crates/plughost/src/policy.rs: a plugin gets what its
// manifest requests AND the embedder allows. In a browser there's no host
// environment or filesystem, so env values are whatever the page offers and
// fs requests can never be granted.

import type { Manifest } from "./manifest.js";

export const DEFAULT_MEMORY = 64 << 20;
export const DEFAULT_MEMORY_CAP = 256 << 20;

export interface Policy {
  /** env vars offered to plugins, name -> value */
  env?: Record<string, string>;
  clock?: boolean;
  maxMemory?: number;
}

export interface Granted {
  env: Record<string, string>;
  clock: boolean;
  maxMemory: number;
}

export class NotGrantedError extends Error {
  constructor(
    readonly plugin: string,
    readonly missing: string[],
  ) {
    super(`plugin '${plugin}' asks for things that were not granted: ${missing.join(", ")}`);
    this.name = "NotGrantedError";
  }
}

export function resolve(manifest: Manifest, policy: Policy = {}): Granted {
  const caps = manifest.capabilities;
  const missing: string[] = [];

  const env: Record<string, string> = {};
  for (const name of caps.env) {
    const v = policy.env?.[name];
    if (v === undefined) missing.push(`env ${name}`);
    else env[name] = v;
  }

  if (caps.clock && !policy.clock) missing.push("clock");

  for (const f of caps.fs) missing.push(`fs ${f.guest} (${f.mode}): no filesystem in this host`);

  const maxMemory = caps.memory ?? DEFAULT_MEMORY;
  if (maxMemory > (policy.maxMemory ?? DEFAULT_MEMORY_CAP)) missing.push(`memory ${maxMemory} bytes`);

  if (missing.length > 0) throw new NotGrantedError(manifest.name, missing);
  return { env, clock: caps.clock, maxMemory };
}
