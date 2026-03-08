import { existsSync, readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { Plugin, parseManifest } from "../src/host.js";

const dist = new URL("../../dist/", import.meta.url);

async function bundle(name: string): Promise<Plugin | null> {
  const dir = new URL(`${name}/`, dist);
  if (!existsSync(new URL("plugin.toml", dir))) return null;
  const manifest = parseManifest(readFileSync(new URL("plugin.toml", dir), "utf8"));
  return Plugin.load(manifest, readFileSync(new URL(manifest.entry, dir)));
}

function gradient(w: number, h: number): Uint8Array {
  const px = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++)
    for (let x = 0; x < w; x++) px.set([(x * 255) / (w - 1), (y * 255) / (h - 1), 128, 255], (y * w + x) * 4);
  return px;
}

describe("dist bundles", () => {
  it.each(["grayscale", "invert", "sepia", "boxblur"])("%s: rust and AS agree in the JS host too", async (f) => {
    const [rs, as] = [await bundle(f), await bundle(`${f}-as`)];
    if (!rs || !as) return; // not built
    const a = gradient(37, 23);
    const b = a.slice();
    await rs.process({ width: 37, height: 23, data: a });
    await as.process({ width: 37, height: 23, data: b });
    expect(a).toEqual(b);
  });

  it("refuses unknown params", async () => {
    const p = await bundle("boxblur-as");
    if (!p) return;
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(4) }, { params: { radios: "1" } })).rejects.toThrow(
      "has no param 'radios' (it has: radius)",
    );
    await expect(
      p.process({ width: 1, height: 1, data: new Uint8Array(4) }, { params: { radius: "1\nradius=9" } }),
    ).rejects.toThrow("can't contain newlines");
    // inherited object keys aren't params either
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(4) }, { params: { toString: "1" } })).rejects.toThrow(
      "has no param 'toString'",
    );
  });

  it("reports bad status codes", async () => {
    const p = await bundle("boxblur-as");
    if (!p) return;
    // 3 bytes is not a 1x1 rgba image
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(3) })).rejects.toThrow("status 1");
  });
});

describe("wasi plugins", () => {
  it("grain: same seed, same grain", async () => {
    const p = await bundle("grain");
    if (!p) return;
    const run = async (seed: string) => {
      const data = gradient(30, 20);
      await p.process({ width: 30, height: 20, data }, { policy: { env: { GRAIN_SEED: seed }, clock: true } });
      return data;
    };
    expect(await run("42")).toEqual(await run("42"));
    expect(await run("42")).not.toEqual(await run("7"));
  });

  it("grain: same pixels as the rust host for the same seed", async () => {
    const p = await bundle("grain");
    if (!p) return;
    const data = new Uint8Array(16 * 16 * 4);
    for (let i = 0; i < data.length; i += 4) data.set([128, 128, 128, 255], i);
    await p.process({ width: 16, height: 16, data }, { policy: { env: { GRAIN_SEED: "42" }, clock: true } });
    let h = 0x811c9dc5;
    for (const b of data) h = Math.imul(h ^ b, 0x01000193) >>> 0;
    // same constant as GRAIN_42_FLAT_16 in crates/plughost/tests/bundles.rs
    expect(h).toBe(0xabf975c8);
  });

  it("palette can't run here: there's no filesystem to grant", async () => {
    const p = await bundle("palette");
    if (!p) return;
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(4) })).rejects.toThrow("no filesystem");
  });
});
