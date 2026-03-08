import asc from "assemblyscript/asc";
import { beforeAll, describe, expect, it } from "vitest";
import { parseManifest, Plugin, NotGrantedError } from "../src/host.js";

// A probe plugin: writes what it can see into the first pixel.
//   px[0] = number of env vars, px[1] = 1 if the wall clock moved past 1970,
//   px[2] = errno of fd_prestat_get(3) (8 = nothing preopened)
const PROBE = `
@external("wasi_snapshot_preview1", "environ_sizes_get")
declare function environ_sizes_get(count: usize, size: usize): u16;
@external("wasi_snapshot_preview1", "clock_time_get")
declare function clock_time_get(id: u32, precision: u64, out: usize): u16;
@external("wasi_snapshot_preview1", "fd_prestat_get")
declare function fd_prestat_get(fd: u32, out: usize): u16;

export function plugin_abi_version(): i32 { return 1; }
export function alloc(len: usize): usize { return heap.alloc(len); }
export function dealloc(ptr: usize, len: usize): void {}
export function process(ptr: usize, len: usize, w: u32, h: u32): i32 {
  const s = heap.alloc(32);
  environ_sizes_get(s, s + 4);
  store<u8>(ptr, <u8>load<u32>(s));
  clock_time_get(0, 1, s + 8);
  store<u8>(ptr, load<u64>(s + 8) > 0 ? 1 : 0, 1);
  store<u8>(ptr, <u8>fd_prestat_get(3, s + 16), 2);
  return 0;
}
`;

let wasm: Uint8Array;

beforeAll(async () => {
  const out = await asc.compileString(PROBE, { runtime: "stub", use: ["abort="] });
  if (out.error || !out.binary) throw new Error(out.stderr.toString());
  wasm = out.binary;
});

const manifest = (caps: string) =>
  parseManifest(`name = "probe"\nversion = "0"\nentry = "probe.wasm"\n[capabilities]\n${caps}`);

async function probe(caps: string, policy = {}): Promise<number[]> {
  const p = await Plugin.load(manifest(caps), wasm);
  const data = new Uint8Array(4);
  await p.process({ width: 1, height: 1, data }, { policy });
  return Array.from(data.subarray(0, 3));
}

describe("wasi shim", () => {
  it("shows nothing by default", async () => {
    expect(await probe("")).toEqual([0, 0, 8]);
  });

  it("env and clock when requested and granted", async () => {
    const got = await probe('env = ["A", "B"]\nclock = true', { env: { A: "1", B: "2", C: "3" }, clock: true });
    expect(got).toEqual([2, 1, 8]);
  });

  it("offering more than was asked for changes nothing", async () => {
    expect(await probe("", { env: { A: "1" }, clock: true })).toEqual([0, 0, 8]);
  });

  it("lists what was not granted", async () => {
    const err = await probe('env = ["SEED"]\nclock = true\n[[capabilities.fs]]\nguest = "/x"').catch((e) => e);
    expect(err).toBeInstanceOf(NotGrantedError);
    expect(err.missing).toEqual(["env SEED", "clock", "fs /x (ro): no filesystem in this host"]);
  });

  it("partial runs with what it has", async () => {
    const p = await Plugin.load(manifest('env = ["SEED"]\nclock = true'), wasm);
    const data = new Uint8Array(4);
    const res = await p.process({ width: 1, height: 1, data }, { policy: { partial: true, clock: true } });
    expect(res.withheld).toEqual(["env SEED"]);
    expect(Array.from(data.subarray(0, 2))).toEqual([0, 1]);
  });

  it("refuses non-wasi imports", async () => {
    const out = await asc.compileString(
      `@external("env", "steal") declare function steal(): void;\nexport function process(): void { steal(); }`,
      { runtime: "stub", use: ["abort="] },
    );
    await expect(Plugin.load(manifest(""), out.binary!)).rejects.toThrow("imports `env::steal`");
  });
});

describe("stderr", () => {
  it("is captured and capped at 64k", async () => {
    const out = await asc.compileString(
      `
@external("wasi_snapshot_preview1", "fd_write")
declare function fd_write(fd: u32, iovs: usize, n: u32, written: usize): u16;
export function plugin_abi_version(): i32 { return 1; }
export function alloc(len: usize): usize { return heap.alloc(len); }
export function dealloc(ptr: usize, len: usize): void {}
export function process(ptr: usize, len: usize, w: u32, h: u32): i32 {
  // one 100k write of 'x'
  const n: u32 = 100_000;
  const buf = heap.alloc(n);
  memory.fill(buf, 0x78, n);
  const iov = heap.alloc(16);
  store<u32>(iov, <u32>buf);
  store<u32>(iov, n, 4);
  fd_write(2, iov, 1, iov + 8);
  return 20;
}`,
      { runtime: "stub", use: ["abort="] },
    );
    const p = await Plugin.load(manifest(""), out.binary!);
    const err = await p.process({ width: 1, height: 1, data: new Uint8Array(4) }).catch((e) => e);
    expect(String(err)).toContain("status 20");
    expect(err.stderr.length).toBe(64 * 1024);
  });
});

describe("memory", () => {
  const GROW = `
export function plugin_abi_version(): i32 { return 1; }
export function alloc(len: usize): usize { return heap.alloc(len); }
export function dealloc(ptr: usize, len: usize): void {}
export function process(ptr: usize, len: usize, w: u32, h: u32): i32 {
  memory.grow(100); // 6.25 MiB
  return 0;
}`;

  it("growing past the manifest's limit is an error", async () => {
    const out = await asc.compileString(GROW, { runtime: "stub", use: ["abort="] });
    const p = await Plugin.load(manifest('memory = "4MiB"'), out.binary!);
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(4) })).rejects.toThrow("hit its memory limit");
  });

  it("within the limit is fine", async () => {
    const out = await asc.compileString(GROW, { runtime: "stub", use: ["abort="] });
    const p = await Plugin.load(manifest('memory = "8MiB"'), out.binary!);
    await p.process({ width: 1, height: 1, data: new Uint8Array(4) });
  });
});

describe("lifecycle", () => {
  it("_initialize runs before anything else", async () => {
    // plugin_abi_version only says 1 once _initialize has run
    const out = await asc.compileString(
      `
let ready: i32 = 0;
export function _initialize(): void { ready = 1; }
export function plugin_abi_version(): i32 { return ready; }
export function alloc(len: usize): usize { return heap.alloc(len); }
export function dealloc(ptr: usize, len: usize): void {}
export function process(ptr: usize, len: usize, w: u32, h: u32): i32 { return 0; }`,
      { runtime: "stub", use: ["abort="] },
    );
    const p = await Plugin.load(manifest(""), out.binary!);
    await p.process({ width: 1, height: 1, data: new Uint8Array(4) });
  });
});
