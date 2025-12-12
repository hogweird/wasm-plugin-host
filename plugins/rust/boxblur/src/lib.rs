use plugin_abi::Image;

const RADIUS: usize = 2;

/// One pass of a running-sum box filter along rows (`horizontal`) or
/// columns. Edges are clamped, so the window always has 2r+1 samples.
fn pass(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: usize, horizontal: bool) {
    let (lines, len) = if horizontal { (h, w) } else { (w, h) };
    let n = (2 * r + 1) as u32;
    let last = len as isize - 1;
    for line in 0..lines {
        let at = |i: isize| {
            let i = i.clamp(0, last) as usize;
            if horizontal {
                (line * w + i) * 4
            } else {
                (i * w + line) * 4
            }
        };
        for c in 0..4 {
            let mut acc: u32 = 0;
            for k in -(r as isize)..=(r as isize) {
                acc += src[at(k) + c] as u32;
            }
            for i in 0..len as isize {
                dst[at(i) + c] = ((acc + n / 2) / n) as u8;
                acc -= src[at(i - r as isize) + c] as u32;
                acc += src[at(i + r as isize + 1) + c] as u32;
            }
        }
    }
}

fn boxblur(img: &mut Image) -> Result<(), i32> {
    let (w, h) = (img.width as usize, img.height as usize);
    let mut tmp = vec![0u8; img.data.len()];
    pass(img.data, &mut tmp, w, h, RADIUS, true);
    pass(&tmp, img.data, w, h, RADIUS, false);
    Ok(())
}

plugin_abi::export_filter!(boxblur);

#[cfg(test)]
mod tests {
    use super::*;

    fn run(w: u32, h: u32, px: &mut [u8]) {
        let mut img = Image {
            width: w,
            height: h,
            data: px,
        };
        boxblur(&mut img).unwrap();
    }

    #[test]
    fn flat_stays_flat() {
        let mut px = [40u8, 80, 120, 255].repeat(7 * 5);
        run(7, 5, &mut px);
        assert!(px.chunks(4).all(|p| p == [40, 80, 120, 255]));
    }

    #[test]
    fn dot_spreads_over_the_window() {
        let (w, h) = (9, 9);
        let mut px = vec![0u8; w * h * 4];
        let centre = (4 * w + 4) * 4;
        px[centre] = 250;
        run(w as u32, h as u32, &mut px);
        // 250/5 = 50 after the first pass, 50/5 = 10 after the second
        for y in 0..h {
            for x in 0..w {
                let inside = (2..=6).contains(&x) && (2..=6).contains(&y);
                assert_eq!(px[(y * w + x) * 4], if inside { 10 } else { 0 }, "{x},{y}");
            }
        }
    }

    #[test]
    fn one_pixel_image() {
        let mut px = [1, 2, 3, 4];
        run(1, 1, &mut px);
        assert_eq!(px, [1, 2, 3, 4]);
    }
}
