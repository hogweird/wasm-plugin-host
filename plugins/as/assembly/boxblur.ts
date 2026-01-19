import { BAD_INPUT, BAD_PARAM, OK, badInput, paramInt } from "./abi";
export { alloc, configure, dealloc, plugin_abi_version } from "./abi";

const MAX_RADIUS: i32 = 64;

// @ts-ignore: decorator
@inline function clampi(v: i32, lo: i32, hi: i32): i32 {
  return v < lo ? lo : v > hi ? hi : v;
}

// running-sum box filter along rows or columns, edges clamped
function pass(src: usize, dst: usize, w: i32, h: i32, r: i32, horizontal: bool): void {
  const lines = horizontal ? h : w;
  const len = horizontal ? w : h;
  const n = <u32>(2 * r + 1);
  // bytes between neighbours along a line, and between lines
  const step: usize = horizontal ? 4 : <usize>w * 4;
  const lineStep: usize = horizontal ? <usize>w * 4 : 4;
  for (let line = 0; line < lines; line++) {
    const base = <usize>line * lineStep;
    for (let c = 0; c < 4; c++) {
      let acc: u32 = 0;
      for (let k = -r; k <= r; k++) {
        acc += load<u8>(src + base + <usize>clampi(k, 0, len - 1) * step + c);
      }
      for (let i = 0; i < len; i++) {
        store<u8>(dst + base + <usize>i * step + c, <u8>((acc + n / 2) / n));
        acc -= load<u8>(src + base + <usize>clampi(i - r, 0, len - 1) * step + c);
        acc += load<u8>(src + base + <usize>clampi(i + r + 1, 0, len - 1) * step + c);
      }
    }
  }
}

export function process(ptr: usize, len: usize, width: u32, height: u32): i32 {
  if (badInput(ptr, len, width, height)) return BAD_INPUT;
  const r = paramInt("radius", 2);
  if (r < 0 || r > MAX_RADIUS) return BAD_PARAM;
  const tmp = heap.alloc(len);
  pass(ptr, tmp, <i32>width, <i32>height, r, true);
  pass(tmp, ptr, <i32>width, <i32>height, r, false);
  heap.free(tmp);
  return OK;
}
