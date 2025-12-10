use plugin_abi::Image;

const RADIUS: i32 = 2;

fn boxblur(img: &mut Image) -> Result<(), i32> {
    let (w, h) = (img.width as i32, img.height as i32);
    let src = img.data.to_vec();
    let n = ((2 * RADIUS + 1) * (2 * RADIUS + 1)) as u32;
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            for dy in -RADIUS..=RADIUS {
                for dx in -RADIUS..=RADIUS {
                    // clamp to edge
                    let sx = (x + dx).clamp(0, w - 1);
                    let sy = (y + dy).clamp(0, h - 1);
                    let i = ((sy * w + sx) * 4) as usize;
                    for c in 0..4 {
                        acc[c] += src[i + c] as u32;
                    }
                }
            }
            let o = ((y * w + x) * 4) as usize;
            for c in 0..4 {
                img.data[o + c] = ((acc[c] + n / 2) / n) as u8;
            }
        }
    }
    Ok(())
}

plugin_abi::export_filter!(boxblur);
