import { BAD_INPUT, OK, badInput } from "./abi";
export { alloc, dealloc, plugin_abi_version } from "./abi";

export function process(ptr: usize, len: usize, width: u32, height: u32): i32 {
  if (badInput(ptr, len, width, height)) return BAD_INPUT;
  for (let p = ptr; p < ptr + len; p += 4) {
    // xor the rgb bytes in one go, alpha (the high byte) stays
    store<u32>(p, load<u32>(p) ^ 0x00ffffff);
  }
  return OK;
}
