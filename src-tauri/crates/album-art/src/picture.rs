//! Turning a cover into the screen's format: crop to a centred square, scale to 48 x 48, dither to the four
//! shades with Floyd-Steinberg on luminance, and pack 2 bits a pixel, leftmost pixel in the top bits, 0 white and 3
//! black, 12 bytes a row.

use image::imageops::FilterType;

pub const SIDE: u32 = 48;
pub const ROWBYTES: usize = 12;
pub const BYTES: usize = ROWBYTES * SIDE as usize;

pub fn convert(file: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(file).map_err(|e| e.to_string())?;
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 {
        return Err("the picture is empty".into());
    }
    let side = w.min(h);
    let square = img.crop_imm((w - side) / 2, (h - side) / 2, side, side);
    let small = square.resize_exact(SIDE, SIDE, FilterType::Lanczos3).to_rgb8();
    let n = SIDE as usize;
    let mut lum: Vec<f32> = small
        .pixels()
        .map(|p| (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0)
        .collect();
    let mut out = vec![0u8; BYTES];
    for y in 0..n {
        for x in 0..n {
            let v = lum[y * n + x].clamp(0.0, 1.0);
            let q = (v * 3.0).round();
            let level = 3 - q as u8;
            out[y * ROWBYTES + x / 4] |= level << (6 - 2 * (x % 4));
            let e = v - q / 3.0;
            for (dx, dy, f) in [(1i32, 0usize, 7.0f32), (-1, 1, 3.0), (0, 1, 5.0), (1, 1, 1.0)] {
                let nx = x as i32 + dx;
                if (0..n as i32).contains(&nx) && y + dy < n {
                    lum[(y + dy) * n + nx as usize] += e * f / 16.0;
                }
            }
        }
    }
    Ok(out)
}
