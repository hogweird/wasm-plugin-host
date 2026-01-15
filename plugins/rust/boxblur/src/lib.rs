use plugin_abi::{Image, status};

const MAX_RADIUS: usize = 64;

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
    let r: usize = img.params.get_or("radius", 2)?;
    if r > MAX_RADIUS {
        return Err(status::BAD_PARAM);
    }
    let (w, h) = (img.width as usize, img.height as usize);
    let mut tmp = vec![0u8; img.data.len()];
    pass(img.data, &mut tmp, w, h, r, true);
    pass(&tmp, img.data, w, h, r, false);
    Ok(())
}

plugin_abi::export_filter!(boxblur);

#[cfg(test)]
mod tests {
    use super::*;

    fn run(w: u32, h: u32, px: &mut [u8]) {
        let mut img = Image::new(w, h, px);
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
    fn radius_param() {
        let (w, h) = (9, 1);
        let mut px = vec![0u8; w * h * 4];
        px[4 * 4] = 30;
        let params = plugin_abi::Params::parse("radius=1");
        let mut img = Image {
            params: &params,
            ..Image::new(w as u32, h as u32, &mut px)
        };
        boxblur(&mut img).unwrap();
        // 1x3 window horizontally, then 3 samples of the same row vertically
        let row: Vec<u8> = px.chunks(4).map(|p| p[0]).collect();
        assert_eq!(row, [0, 0, 0, 10, 10, 10, 0, 0, 0]);

        let params = plugin_abi::Params::parse("radius=1000");
        let mut img = Image {
            params: &params,
            ..Image::new(w as u32, h as u32, &mut px)
        };
        assert_eq!(boxblur(&mut img), Err(status::BAD_PARAM));
    }

    #[test]
    fn one_pixel_image() {
        let mut px = [1, 2, 3, 4];
        run(1, 1, &mut px);
        assert_eq!(px, [1, 2, 3, 4]);
    }
}
