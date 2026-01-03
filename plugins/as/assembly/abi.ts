// Guest side of the plughost filter ABI, AssemblyScript flavour.
// Same exports as crates/plugin-abi: plugin_abi_version, alloc, dealloc,
// and the plugin's own process(ptr, len, width, height) -> status.

export const ABI_VERSION: i32 = 1;

export const OK: i32 = 0;
export const BAD_INPUT: i32 = 1;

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
