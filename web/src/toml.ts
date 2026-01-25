// A TOML subset, enough for plugin.toml: comments, bare/quoted keys,
// [tables], [[arrays of tables]], strings, integers, floats, booleans and
// arrays of those. No inline tables, dates or multi-line strings.

export type TomlValue = string | number | boolean | TomlValue[] | TomlTable;
export interface TomlTable {
  [key: string]: TomlValue;
}

export class TomlError extends Error {
  constructor(line: number, message: string) {
    super(`line ${line}: ${message}`);
  }
}

class Cursor {
  pos = 0;
  constructor(
    readonly src: string,
    readonly line: number,
  ) {}
  peek(): string {
    return this.src[this.pos] ?? "";
  }
  skipWs(): void {
    while (this.peek() === " " || this.peek() === "\t") this.pos++;
  }
  done(): boolean {
    this.skipWs();
    return this.pos >= this.src.length || this.peek() === "#";
  }
  fail(msg: string): never {
    throw new TomlError(this.line, msg);
  }
}

function parseKey(c: Cursor): string[] {
  const parts: string[] = [];
  for (;;) {
    c.skipWs();
    if (c.peek() === '"' || c.peek() === "'") {
      parts.push(parseString(c));
    } else {
      const m = /^[A-Za-z0-9_-]+/.exec(c.src.slice(c.pos));
      if (!m) c.fail("expected a key");
      parts.push(m[0]);
      c.pos += m[0].length;
    }
    c.skipWs();
    if (c.peek() !== ".") return parts;
    c.pos++;
  }
}

function parseString(c: Cursor): string {
  const quote = c.peek();
  c.pos++;
  let out = "";
  for (;;) {
    const ch = c.peek();
    if (ch === "") c.fail("unterminated string");
    c.pos++;
    if (ch === quote) return out;
    if (ch === "\\" && quote === '"') {
      const e = c.peek();
      c.pos++;
      const map: Record<string, string> = { n: "\n", t: "\t", '"': '"', "\\": "\\", r: "\r" };
      if (!(e in map)) c.fail(`unsupported escape \\${e}`);
      out += map[e];
    } else {
      out += ch;
    }
  }
}

function parseValue(c: Cursor, more: () => Cursor | null): TomlValue {
  c.skipWs();
  const ch = c.peek();
  if (ch === '"' || ch === "'") return parseString(c);
  if (ch === "[") {
    c.pos++;
    const arr: TomlValue[] = [];
    // arrays may span lines
    for (;;) {
      while (c.done()) {
        const next = more();
        if (!next) c.fail("unterminated array");
        c = next;
      }
      if (c.peek() === "]") {
        c.pos++;
        return arr;
      }
      arr.push(parseValue(c, more));
      while (c.done()) {
        const next = more();
        if (!next) c.fail("unterminated array");
        c = next;
      }
      if (c.peek() === ",") c.pos++;
      else if (c.peek() !== "]") c.fail("expected , or ]");
    }
  }
  const m = /^[^\s,\]#]+/.exec(c.src.slice(c.pos));
  if (!m) c.fail("expected a value");
  c.pos += m[0].length;
  const word = m[0];
  if (word === "true") return true;
  if (word === "false") return false;
  if (/^[+-]?\d[\d_]*$/.test(word)) return Number(word.replace(/_/g, ""));
  if (/^[+-]?\d[\d_]*(\.\d+)?([eE][+-]?\d+)?$/.test(word)) return Number(word.replace(/_/g, ""));
  c.fail(`can't parse value ${JSON.stringify(word)}`);
}

function descend(root: TomlTable, path: string[], line: number): TomlTable {
  let t = root;
  for (const k of path) {
    let next = t[k];
    if (next === undefined) next = t[k] = {};
    if (Array.isArray(next)) next = next[next.length - 1];
    if (typeof next !== "object" || Array.isArray(next)) {
      throw new TomlError(line, `${k} is not a table`);
    }
    t = next;
  }
  return t;
}

export function parseToml(src: string): TomlTable {
  const root: TomlTable = {};
  let current = root;
  const lines = src.split(/\r?\n/);
  let i = 0;
  const more = (): Cursor | null => (i < lines.length ? new Cursor(lines[i], ++i) : null);
  for (let c = more(); c; c = more()) {
    if (c.done()) continue;
    if (c.src.slice(c.pos).startsWith("[[")) {
      c.pos += 2;
      const path = parseKey(c);
      if (!c.src.slice(c.pos).startsWith("]]")) c.fail("expected ]]");
      c.pos += 2;
      const parent = descend(root, path.slice(0, -1), c.line);
      const last = path[path.length - 1];
      const arr = (parent[last] ??= []);
      if (!Array.isArray(arr)) throw new TomlError(c.line, `${last} is not an array of tables`);
      const fresh: TomlTable = {};
      arr.push(fresh);
      current = fresh;
    } else if (c.peek() === "[") {
      c.pos++;
      const path = parseKey(c);
      if (c.peek() !== "]") c.fail("expected ]");
      c.pos++;
      current = descend(root, path, c.line);
    } else {
      const path = parseKey(c);
      if (c.peek() !== "=") c.fail("expected =");
      c.pos++;
      const value = parseValue(c, more);
      const t = descend(current, path.slice(0, -1), c.line);
      const last = path[path.length - 1];
      if (last in t) c.fail(`duplicate key ${last}`);
      t[last] = value;
    }
    if (!c.done()) c.fail("trailing characters");
  }
  return root;
}
