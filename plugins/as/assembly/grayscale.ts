import { BAD_INPUT, OK, badInput } from "./abi";
export { alloc, dealloc, plugin_abi_version } from "./abi";

export function process(ptr: usize, len: usize, width: u32, height: u32): i32 {
  if (badInput(ptr, len, width, height)) return BAD_INPUT;
  for (let p = ptr; p < ptr + len; p += 4) {
    const r = <u32>load<u8>(p);
    const g = <u32>load<u8>(p, 1);
    const b = <u32>load<u8>(p, 2);
    // same integer rec.601 weights as the rust one, so output matches
    const y = <u8>((77 * r + 150 * g + 29 * b) >> 8);
    store<u8>(p, y);
    store<u8>(p, y, 1);
    store<u8>(p, y, 2);
  }
  return OK;
}
