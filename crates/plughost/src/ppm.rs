//! Just enough P6 to get pixels in and out. Alpha is dropped on write.

use anyhow::{Context, Result, bail};

pub struct Image {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn token<'a>(data: &'a [u8], pos: &mut usize) -> Result<&'a str> {
    // skip whitespace and comments
    loop {
        while *pos < data.len() && data[*pos].is_ascii_whitespace() {
            *pos += 1;
        }
        if *pos < data.len() && data[*pos] == b'#' {
            while *pos < data.len() && data[*pos] != b'\n' {
                *pos += 1;
            }
        } else {
            break;
        }
    }
    let start = *pos;
    while *pos < data.len() && !data[*pos].is_ascii_whitespace() {
        *pos += 1;
    }
    std::str::from_utf8(&data[start..*pos]).context("bad ppm header")
}

pub fn read(path: &str) -> Result<Image> {
    let data = std::fs::read(path).with_context(|| format!("reading {path}"))?;
    let mut pos = 0;
    if token(&data, &mut pos)? != "P6" {
        bail!("{path}: only binary ppm (P6) is supported");
    }
    let width: u32 = token(&data, &mut pos)?.parse()?;
    let height: u32 = token(&data, &mut pos)?.parse()?;
    let maxval: u32 = token(&data, &mut pos)?.parse()?;
    if maxval != 255 {
        bail!("{path}: maxval {maxval} not supported");
    }
    pos += 1; // single whitespace after maxval
    let n = (width * height) as usize;
    let rgb = data.get(pos..pos + n * 3).context("truncated ppm")?;
    let mut rgba = Vec::with_capacity(n * 4);
    for p in rgb.chunks_exact(3) {
        rgba.extend_from_slice(&[p[0], p[1], p[2], 255]);
    }
    Ok(Image { width, height, rgba })
}

pub fn write(path: &str, img: &Image) -> Result<()> {
    let mut out = format!("P6\n{} {}\n255\n", img.width, img.height).into_bytes();
    for p in img.rgba.chunks_exact(4) {
        out.extend_from_slice(&p[..3]);
    }
    std::fs::write(path, out).with_context(|| format!("writing {path}"))
}
