import { BAD_INPUT, OK, badInput } from "./abi";
export { alloc, dealloc, plugin_abi_version } from "./abi";

// same fixed-point matrix as plugins/rust/sepia
function mix(r: u32, g: u32, b: u32, x: u32, y: u32, z: u32): u8 {
  const v = (x * r + y * g + z * b) >> 10;
  return <u8>(v > 255 ? 255 : v);
}

export function process(ptr: usize, len: usize, width: u32, height: u32): i32 {
  if (badInput(ptr, len, width, height)) return BAD_INPUT;
  for (let p = ptr; p < ptr + len; p += 4) {
    const r = <u32>load<u8>(p);
    const g = <u32>load<u8>(p, 1);
    const b = <u32>load<u8>(p, 2);
    store<u8>(p, mix(r, g, b, 402, 787, 194));
    store<u8>(p, mix(r, g, b, 357, 702, 172), 1);
    store<u8>(p, mix(r, g, b, 279, 547, 134), 2);
  }
  return OK;
}
