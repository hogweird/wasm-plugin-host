use plugin_abi::Image;

// the usual sepia matrix, scaled by 1024 so it stays integer (and matches
// bit for bit across implementations)
const M: [[u32; 3]; 3] = [[402, 787, 194], [357, 702, 172], [279, 547, 134]];

fn sepia(img: &mut Image) -> Result<(), i32> {
    for p in img.pixels() {
        let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
        for (c, row) in M.iter().enumerate() {
            let v = (row[0] * r + row[1] * g + row[2] * b) >> 10;
            p[c] = v.min(255) as u8;
        }
    }
    Ok(())
}

plugin_abi::export_filter!(sepia);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_and_white() {
        let mut px = [0, 0, 0, 255, 255, 255, 255, 255];
        let mut img = Image {
            width: 2,
            height: 1,
            data: &mut px,
        };
        sepia(&mut img).unwrap();
        assert_eq!(&px[..4], &[0, 0, 0, 255]);
        // white saturates in r and g, b lands at 239
        assert_eq!(&px[4..], &[255, 255, 239, 255]);
    }
}
