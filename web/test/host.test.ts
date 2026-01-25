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
      "has no param 'radios'",
    );
  });

  it("reports bad status codes", async () => {
    const p = await bundle("boxblur-as");
    if (!p) return;
    // 3 bytes is not a 1x1 rgba image
    await expect(p.process({ width: 1, height: 1, data: new Uint8Array(3) })).rejects.toThrow("status 1");
  });
});
