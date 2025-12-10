use plugin_abi::Image;

/// alpha is left alone
fn invert(img: &mut Image) -> Result<(), i32> {
    for p in img.pixels() {
        p[0] = 255 - p[0];
        p[1] = 255 - p[1];
        p[2] = 255 - p[2];
    }
    Ok(())
}

plugin_abi::export_filter!(invert);
