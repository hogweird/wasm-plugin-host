// Same patterns as `plughost gen`, for the demo page.

export type Pattern = "gradient" | "checker" | "bars" | "noise";

export function render(pattern: Pattern, w: number, h: number): Uint8ClampedArray<ArrayBuffer> {
  const px = new Uint8ClampedArray(w * h * 4);
  const bars = [
    [192, 192, 192],
    [192, 192, 0],
    [0, 192, 192],
    [0, 192, 0],
    [192, 0, 192],
    [192, 0, 0],
    [0, 0, 192],
  ];
  let rng = 0x2545f491;
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      let c: number[];
      switch (pattern) {
        case "gradient": {
          const fx = Math.floor((x * 255) / Math.max(w - 1, 1));
          const fy = Math.floor((y * 255) / Math.max(h - 1, 1));
          c = [fx, fy, 255 - fx];
          break;
        }
        case "checker":
          c = ((x >> 3) + (y >> 3)) % 2 === 0 ? [235, 235, 235] : [20, 20, 20];
          break;
        case "bars":
          c = bars[Math.floor((x * 7) / w)];
          break;
        case "noise":
          rng ^= rng << 13;
          rng ^= rng >>> 17;
          rng ^= rng << 5;
          c = [rng & 255, (rng >>> 8) & 255, (rng >>> 16) & 255];
          break;
      }
      px.set([c[0], c[1], c[2], 255], (y * w + x) * 4);
    }
  }
  return px;
}
