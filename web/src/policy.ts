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
  /** run anyway with whatever is granted, like plughost --partial */
  partial?: boolean;
}

export interface Granted {
  env: Record<string, string>;
  clock: boolean;
  maxMemory: number;
  /** requested but not granted (only with `partial`) */
  withheld: string[];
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

/** Everything a manifest asks for, in the same words as the errors use. */
export function requests(manifest: Manifest): string[] {
  const caps = manifest.capabilities;
  const out = caps.env.map((e) => `env ${e}`);
  if (caps.clock) out.push("clock");
  for (const f of caps.fs) out.push(`fs ${f.guest} (${f.mode})`);
  if (caps.memory !== undefined) out.push(`memory ${caps.memory} bytes`);
  return out;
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

  const clock = caps.clock && policy.clock === true;
  if (caps.clock && !clock) missing.push("clock");

  for (const f of caps.fs) missing.push(`fs ${f.guest} (${f.mode}): no filesystem in this host`);

  const cap = policy.maxMemory ?? DEFAULT_MEMORY_CAP;
  const wanted = caps.memory ?? DEFAULT_MEMORY;
  if (wanted > cap) missing.push(`memory ${wanted} bytes`);

  if (missing.length > 0 && !policy.partial) throw new NotGrantedError(manifest.name, missing);
  return { env, clock, maxMemory: Math.min(wanted, cap), withheld: missing };
}
