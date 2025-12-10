use plugin_abi::Image;

fn grayscale(img: &mut Image) -> Result<(), i32> {
    for p in img.pixels() {
        // rec.601 weights scaled by 256
        let y = (77 * p[0] as u32 + 150 * p[1] as u32 + 29 * p[2] as u32) >> 8;
        p[0] = y as u8;
        p[1] = y as u8;
        p[2] = y as u8;
    }
    Ok(())
}

plugin_abi::export_filter!(grayscale);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn white_stays_white() {
        let mut px = [255, 255, 255, 255, 255, 0, 0, 128];
        let mut img = Image {
            width: 2,
            height: 1,
            data: &mut px,
        };
        grayscale(&mut img).unwrap();
        assert_eq!(&px[..4], &[255, 255, 255, 255]);
        assert_eq!(&px[4..], &[76, 76, 76, 128]);
    }
}
