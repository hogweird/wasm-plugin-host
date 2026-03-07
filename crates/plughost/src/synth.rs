//! Synthetic test images, so nothing has to be downloaded to try a filter.

use crate::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Pattern {
    /// red left to right, green top to bottom, blue the other way
    Gradient,
    /// 8x8 px squares
    Checker,
    /// vertical colour bars
    Bars,
    /// deterministic xorshift noise
    Noise,
}

pub const DEFAULT_SEED: u32 = 0x2545_f491;

pub fn render(pattern: Pattern, width: u32, height: u32) -> Image {
    render_seeded(pattern, width, height, DEFAULT_SEED)
}

/// Same, with a seed for the noise pattern (the others ignore it).
pub fn render_seeded(pattern: Pattern, width: u32, height: u32, seed: u32) -> Image {
    let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
    // xorshift never leaves 0
    let mut rng = seed.max(1);
    for y in 0..height {
        for x in 0..width {
            let px = match pattern {
                Pattern::Gradient => {
                    let fx = x * 255 / width.saturating_sub(1).max(1);
                    let fy = y * 255 / height.saturating_sub(1).max(1);
                    [fx as u8, fy as u8, (255 - fx) as u8, 255]
                }
                Pattern::Checker => {
                    if (x / 8 + y / 8) % 2 == 0 {
                        [235, 235, 235, 255]
                    } else {
                        [20, 20, 20, 255]
                    }
                }
                Pattern::Bars => {
                    const BARS: [[u8; 3]; 7] = [
                        [192, 192, 192],
                        [192, 192, 0],
                        [0, 192, 192],
                        [0, 192, 0],
                        [192, 0, 192],
                        [192, 0, 0],
                        [0, 0, 192],
                    ];
                    let b = BARS[(x * 7 / width) as usize];
                    [b[0], b[1], b[2], 255]
                }
                Pattern::Noise => {
                    rng ^= rng << 13;
                    rng ^= rng >> 17;
                    rng ^= rng << 5;
                    let b = rng.to_le_bytes();
                    [b[0], b[1], b[2], 255]
                }
            };
            rgba.extend_from_slice(&px);
        }
    }
    Image {
        width,
        height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_corners() {
        let img = render(Pattern::Gradient, 16, 4);
        assert_eq!(img.rgba.len(), 16 * 4 * 4);
        assert_eq!(&img.rgba[..4], &[0, 0, 255, 255]);
        let last = img.rgba.len() - 4;
        assert_eq!(&img.rgba[last..], &[255, 255, 0, 255]);
    }

    #[test]
    fn noise_is_deterministic() {
        assert_eq!(
            render(Pattern::Noise, 8, 8).rgba,
            render(Pattern::Noise, 8, 8).rgba
        );
    }

    #[test]
    fn seeds() {
        let a = render_seeded(Pattern::Noise, 8, 8, 1).rgba;
        assert_ne!(a, render_seeded(Pattern::Noise, 8, 8, 2).rgba);
        assert_eq!(render_seeded(Pattern::Noise, 8, 8, 0).rgba, a);
        assert_eq!(
            render(Pattern::Checker, 8, 8).rgba,
            render_seeded(Pattern::Checker, 8, 8, 9).rgba
        );
    }

    #[test]
    fn one_by_one() {
        for p in [
            Pattern::Gradient,
            Pattern::Checker,
            Pattern::Bars,
            Pattern::Noise,
        ] {
            assert_eq!(render(p, 1, 1).rgba.len(), 4);
        }
    }
}
