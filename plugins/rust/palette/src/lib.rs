//! Snap every pixel to the nearest colour of a palette file. Needs the
//! /palettes directory; without it there's nothing to read and it says so.

use plugin_abi::{Image, status};

fn parse_palette(text: &str) -> Result<Vec<[u8; 3]>, String> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with("# ") || line == "#" {
            continue;
        }
        let hex = line.trim_start_matches('#');
        let bad = || format!("line {}: not a colour: {line:?}", i + 1);
        let v = u32::from_str_radix(hex, 16).map_err(|_| bad())?;
        match hex.len() {
            6 => out.push([(v >> 16) as u8, (v >> 8) as u8, v as u8]),
            // #rgb, each digit doubled like css does
            3 => out.push([
                0x11 * (v >> 8) as u8,
                0x11 * ((v >> 4) & 0xf) as u8,
                0x11 * (v & 0xf) as u8,
            ]),
            _ => return Err(bad()),
        }
    }
    if out.is_empty() {
        return Err("palette is empty".into());
    }
    Ok(out)
}

fn nearest(pal: &[[u8; 3]], p: &[u8]) -> [u8; 3] {
    let d = |c: &[u8; 3]| {
        (0..3)
            .map(|i| (c[i] as i32 - p[i] as i32).pow(2))
            .sum::<i32>()
    };
    *pal.iter().min_by_key(|c| d(c)).unwrap()
}

fn palette(img: &mut Image) -> Result<(), i32> {
    let name = img.params.get("palette").unwrap_or("gameboy");
    // wasi wouldn't let it out of /palettes anyway, but no need to try
    if name.is_empty() || name.contains(['/', '\\']) || name.contains("..") {
        eprintln!("palette: bad palette name {name:?}");
        return Err(status::BAD_PARAM);
    }
    let path = format!("/palettes/{name}.txt");
    let text = std::fs::read_to_string(&path).map_err(|e| {
        eprintln!("palette: cannot read {path}: {e}");
        status::PLUGIN_ERROR
    })?;
    let pal = parse_palette(&text).map_err(|e| {
        eprintln!("palette: {path}: {e}");
        status::PLUGIN_ERROR
    })?;
    for p in img.pixels() {
        let c = nearest(&pal, p);
        p[..3].copy_from_slice(&c);
    }
    Ok(())
}

plugin_abi::export_filter!(palette);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses() {
        let pal = parse_palette("# comment\n#ff0000\n\n00ff00\n").unwrap();
        assert_eq!(pal, vec![[255, 0, 0], [0, 255, 0]]);
        assert_eq!(parse_palette("#fa0\n").unwrap(), vec![[0xff, 0xaa, 0x00]]);
        assert!(parse_palette("#ffff\n").is_err());
        assert!(parse_palette("#ggg\n").is_err());
        assert!(parse_palette("# nothing\n").is_err());
    }

    #[test]
    fn nearest_colour() {
        let pal = [[0, 0, 0], [255, 255, 255]];
        assert_eq!(nearest(&pal, &[100, 100, 100, 255]), [0, 0, 0]);
        assert_eq!(nearest(&pal, &[200, 130, 140, 255]), [255, 255, 255]);
    }
}
