// Guest side of the plughost filter ABI, AssemblyScript flavour.
// Same exports as crates/plugin-abi: plugin_abi_version, alloc, dealloc,
// and the plugin's own process(ptr, len, width, height) -> status.

export const ABI_VERSION: i32 = 1;

export const OK: i32 = 0;
export const BAD_INPUT: i32 = 1;
export const BAD_PARAM: i32 = 2;

// "key=value\n" lines from the host's configure() call
let params: string = "";

export function plugin_abi_version(): i32 {
  return ABI_VERSION;
}

export function alloc(len: usize): usize {
  return heap.alloc(len);
}

export function dealloc(ptr: usize, len: usize): void {
  heap.free(ptr);
}

export function badInput(ptr: usize, len: usize, width: u32, height: u32): bool {
  return ptr == 0 || <u64>len != <u64>width * <u64>height * 4;
}

export function configure(ptr: usize, len: usize): i32 {
  if (ptr == 0) return BAD_INPUT;
  params = String.UTF8.decodeUnsafe(ptr, len);
  return OK;
}

function paramText(key: string): string | null {
  const lines = params.split("\n");
  for (let i = 0; i < lines.length; i++) {
    const eq = lines[i].indexOf("=");
    if (eq > 0 && lines[i].substring(0, eq) == key) return lines[i].substring(eq + 1);
  }
  return null;
}

// Non-negative integer param. -1 if it's there but not a number, so the
// caller can return BAD_PARAM.
export function paramInt(key: string, fallback: i32): i32 {
  const v = paramText(key);
  if (v === null) return fallback;
  const s = changetype<string>(v);
  if (s.length == 0 || s.length > 9) return -1;
  let n = 0;
  for (let i = 0; i < s.length; i++) {
    const c = s.charCodeAt(i) - 48;
    if (c < 0 || c > 9) return -1;
    n = n * 10 + c;
  }
  return n;
}
