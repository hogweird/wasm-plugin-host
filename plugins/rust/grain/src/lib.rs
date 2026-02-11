//! Film grain. Shows off two capabilities: GRAIN_SEED from the env, and the
//! clock as a fallback seed. Either can be withheld and it still works,
//! just more deterministically.

use std::time::{SystemTime, UNIX_EPOCH};

use plugin_abi::{Image, status};

const FALLBACK_SEED: u32 = 0x9e37_79b9;

fn seed() -> (u32, &'static str) {
    if let Some(s) = std::env::var("GRAIN_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
    {
        return (s, "GRAIN_SEED");
    }
    // without the clock capability this is the epoch, i.e. zero
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    match now.subsec_nanos() ^ now.as_secs() as u32 {
        0 => (FALLBACK_SEED, "fixed"),
        s => (s, "clock"),
    }
}

struct XorShift(u32);

impl XorShift {
    fn next(&mut self) -> u32 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.0 = x;
        x
    }

    /// uniform-ish in -amount..=amount
    fn noise(&mut self, amount: i32) -> i32 {
        (self.next() % (2 * amount as u32 + 1)) as i32 - amount
    }
}

fn grain(img: &mut Image) -> Result<(), i32> {
    let amount: i32 = img.params.get_or("amount", 24)?;
    let mono: bool = img.params.get_or("mono", true)?;
    if !(0..=255).contains(&amount) {
        return Err(status::BAD_PARAM);
    }
    let (seed, source) = seed();
    eprintln!("grain: seed {seed} ({source})");
    if amount == 0 {
        return Ok(());
    }
    // xorshift gets stuck on 0
    let mut rng = XorShift(seed.max(1));
    for p in img.pixels() {
        let n = rng.noise(amount);
        for c in &mut p[..3] {
            let n = if mono { n } else { rng.noise(amount) };
            *c = (*c as i32 + n).clamp(0, 255) as u8;
        }
    }
    Ok(())
}

plugin_abi::export_filter!(grain);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_stays_in_range() {
        let mut r = XorShift(1);
        for _ in 0..10_000 {
            let n = r.noise(5);
            assert!((-5..=5).contains(&n));
        }
    }

    #[test]
    fn zero_amount_is_identity() {
        let mut px = [10, 20, 30, 255].repeat(16);
        let orig = px.clone();
        let params = plugin_abi::Params::parse("amount=0");
        let mut img = Image {
            params: &params,
            ..Image::new(4, 4, &mut px)
        };
        grain(&mut img).unwrap();
        assert_eq!(px, orig);
    }
}
