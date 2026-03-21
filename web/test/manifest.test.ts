import { describe, expect, it } from "vitest";
import { parseManifest, parseSize } from "../src/manifest.js";
import { requests } from "../src/policy.js";

const base = 'name = "t"\nversion = "0.1.0"\nentry = "t.wasm"\n';

describe("manifest", () => {
  it("defaults", () => {
    const m = parseManifest(base);
    expect(m.capabilities).toEqual({ env: [], clock: false, memory: undefined, fuel: undefined, fs: [] });
    expect(m.params).toEqual({});
  });

  it("capabilities", () => {
    const m = parseManifest(
      base +
        '[capabilities]\nenv = ["SEED"]\nclock = true\nmemory = "16MiB"\nfuel = 5_000\n' +
        '[[capabilities.fs]]\nguest = "/p"\ndefault = "p"\n',
    );
    expect(m.capabilities.memory).toBe(16 << 20);
    expect(m.capabilities.fs).toEqual([{ guest: "/p", mode: "ro", default: "p" }]);
  });

  it("refuses what the rust side refuses", () => {
    const bad = [
      '[capabilities]\nenv = ["A=B"]',
      '[capabilities]\nmemory = "lots"',
      '[capabilities]\nnet = ["example.com:443"]',
      '[[capabilities.fs]]\nguest = "relative"',
      '[[capabilities.fs]]\nguest = "/x"\ndefault = "../up"',
      '[[capabilities.fs]]\nguest = "/x"\nmode = "rwx"',
      "[params]\nlist = [1]",
      'bogus = "key"',
    ];
    for (const b of bad) expect(() => parseManifest(base + b), b).toThrow();
  });

  it("lists what it asks for", () => {
    const m = parseManifest(
      base + '[capabilities]\nenv = ["A"]\nclock = true\nmemory = 1024\n[[capabilities.fs]]\nguest = "/p"\n',
    );
    expect(requests(m)).toEqual(["env A", "clock", "fs /p (ro)", "memory 1024 bytes"]);
    expect(requests(parseManifest(base))).toEqual([]);
  });

  it("sizes", () => {
    expect(parseSize("512KiB")).toBe(512 * 1024);
    expect(parseSize("1 GiB")).toBe(1 << 30);
    expect(parseSize("12 parsecs")).toBeNull();
  });
});
