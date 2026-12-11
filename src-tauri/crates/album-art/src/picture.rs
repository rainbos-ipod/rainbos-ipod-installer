//! Turning a cover into the screen's format: crop to a centred square, scale to 48 x 48, dither to the four
//! shades with Floyd-Steinberg on luminance, and pack 2 bits a pixel, leftmost pixel in the top bits, 0 white and 3
//! black, 12 bytes a row.

use image::imageops::FilterType;

pub const SIDE: u32 = 48;
pub const ROWBYTES: usize = 12;
pub const BYTES: usize = ROWBYTES * SIDE as usize;

pub fn convert(file: &[u8]) -> Result<Vec<u8>, String> {
    if file.starts_with(&[0xff, 0xd8]) && !jpeg_ends(file) {
        return Err("the JPEG is cut off before its end".into());
    }
    convert_image(image::load_from_memory(file).map_err(|e| e.to_string())?)
}

/// As `convert`, for a picture already decoded.
pub fn convert_image(img: image::DynamicImage) -> Result<Vec<u8>, String> {
    // Transparent areas show the white they are drawn on.
    let img = if img.color().has_alpha() {
        let mut rgb = image::RgbImage::new(img.width(), img.height());
        for (out, p) in rgb.pixels_mut().zip(img.to_rgba8().pixels()) {
            let a = p[3] as u32;
            *out = image::Rgb(std::array::from_fn(|c| ((p[c] as u32 * a + 255 * (255 - a) + 127) / 255) as u8));
        }
        image::DynamicImage::ImageRgb8(rgb)
    } else {
        img
    };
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

/// Whether a JPEG's segments and scans run whole to its end of image marker. The decoder fills a picture cut off
/// part way with grey and reports nothing, so a cut-off one is found here.
fn jpeg_ends(b: &[u8]) -> bool {
    let mut i = 2;
    loop {
        match (b.get(i), b.get(i + 1)) {
            (Some(0xff), Some(0xd9)) => return true,
            (Some(0xff), Some(0xff)) => i += 1,
            (Some(0xff), Some(0x01 | 0xd0..=0xd7)) => i += 2,
            (Some(0xff), Some(&marker)) => {
                let Some(len) = b.get(i + 2..i + 4).map(|l| u16::from_be_bytes([l[0], l[1]]) as usize) else {
                    return false;
                };
                i += 2 + len;
                if marker == 0xda {
                    // Entropy-coded data runs to the next marker that is not a stuffed zero or a restart.
                    while i + 1 < b.len() && !(b[i] == 0xff && b[i + 1] != 0 && !(0xd0..=0xd7).contains(&b[i + 1])) {
                        i += 1;
                    }
                }
            }
            _ => return false,
        }
    }
}
