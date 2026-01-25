import { describe, expect, it } from "vitest";
import { parseToml } from "../src/toml.js";

describe("toml subset", () => {
  it("parses keys, tables and arrays of tables", () => {
    const doc = parseToml(`
      # comment
      name = "x"   # trailing comment
      n = 1_000
      f = -0.5
      ok = true
      list = ["a", 'b']

      [caps]
      clock = false

      [[caps.fs]]
      guest = "/a"
      [[caps.fs]]
      guest = "/b"
    `);
    expect(doc).toEqual({
      name: "x",
      n: 1000,
      f: -0.5,
      ok: true,
      list: ["a", "b"],
      caps: { clock: false, fs: [{ guest: "/a" }, { guest: "/b" }] },
    });
  });

  it("handles arrays over several lines", () => {
    expect(parseToml('a = [\n  1, # one\n  2,\n]\nb = 3').a).toEqual([1, 2]);
  });

  it("escapes in basic strings, none in literal strings", () => {
    expect(parseToml(String.raw`a = "q\"\n"`).a).toBe('q"\n');
    expect(parseToml(String.raw`a = 'q\n'`).a).toBe("q\\n");
  });

  it("says where it went wrong", () => {
    expect(() => parseToml("a = 1\na = 2")).toThrow("line 2: duplicate key a");
    expect(() => parseToml('a = "open')).toThrow("line 1: unterminated string");
    expect(() => parseToml("a = [1,")).toThrow("unterminated array");
    expect(() => parseToml("a = 1 2")).toThrow("trailing characters");
    expect(() => parseToml("a = 1979-05-27")).toThrow("can't parse value");
  });
});
