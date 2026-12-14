//! Firmware areas made of made-up bytes, laid out as a stock 4G mono area is, or as a 3G's in format version 2,
//! for tests and for interfaces built with no device attached. They hold nothing of Apple's.

use crate::{byte_sum, image_base};

/// A firmware area of made-up bytes: `osos` at `0x4400`, `aupd` at `aupd_dev` with
/// 0x800 bytes of data, and a tail of `0x5a` after it. Image bytes depend only on the image, so two areas share
/// an `aupd` wherever it sits.
pub fn area(osos_len: usize, aupd_dev: usize) -> Vec<u8> {
    area_in(3, osos_len, aupd_dev)
}

/// As `area`, in format version `format`: in version 2 each image's data starts at its directory offset.
pub fn area_in(format: u16, osos_len: usize, aupd_dev: usize) -> Vec<u8> {
    let base = image_base(format);
    let mut a = vec![0u8; 0x8000];
    a[0x100..0x104].copy_from_slice(b"]ih[");
    a[0x104..0x108].copy_from_slice(&0x4000u32.to_le_bytes());
    a[0x10a..0x10c].copy_from_slice(&format.to_le_bytes());
    for (i, b) in a[0x4400..0x4400 + base + osos_len].iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    let aupd_end = aupd_dev + base + 0x800;
    for (i, b) in a[aupd_dev..aupd_end].iter_mut().enumerate() {
        *b = (i * 13 + 1) as u8;
    }
    for b in &mut a[aupd_end..] {
        *b = 0x5a;
    }
    let osos_sum = byte_sum(&a[0x4400 + base..0x4400 + base + osos_len]);
    put_entry(&mut a, 0, b"osos", 0, 0x4400, osos_len as u32, 0, osos_sum);
    put_entry(&mut a, 1, b"aupd", 0, aupd_dev as u32, 0x800, 0, 0x0bb890b3);
    a
}

/// A 3G's stock layout in format version 2, with the 3G's directory version `0x0210`: `osos` of 0x1000 bytes at
/// `0x4400` and `aupd` at `0x5800`.
pub fn stock_v2() -> Vec<u8> {
    let mut a = area_in(2, 0x1000, 0x5800);
    for n in 0..2 {
        let e = 0x4200 + n * 40;
        a[e + 32..e + 36].copy_from_slice(&0x0210u32.to_le_bytes());
    }
    a
}

/// The stock layout: `osos` of 0x1000 bytes, `aupd` at `0x6000`.
pub fn stock() -> Vec<u8> {
    area(0x1000, 0x6000)
}

#[allow(clippy::too_many_arguments)]
pub fn put_entry(a: &mut [u8], n: usize, kind: &[u8; 4], id: u32, dev: u32, len: u32, entry: u32, sum: u32) {
    let e = 0x4200 + n * 40;
    let words = [
        u32::from_le_bytes(*b"!ATA"),
        u32::from_be_bytes(*kind),
        id,
        dev,
        len,
        0x1000_0000,
        entry,
        sum,
        0x500b,
        0x48d_0040,
    ];
    for (i, w) in words.iter().enumerate() {
        a[e + i * 4..e + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
}


/// A Video's firmware area of made-up bytes, laid out for `sector`-byte sectors as Apple lays out the 1.3 builds:
/// `osos` of 0x1000 bytes behind its leading sector, `rsrc` of 0x800 bytes right after it, `aupd` of 0x800 bytes
/// right after that, and with `hibe` a 4 KiB gap and the player's hibernation image of 0x2000 bytes. The area is
/// 0x20000 bytes and its tail is `0x5a`.
pub fn video(sector: usize, hibe: bool) -> Vec<u8> {
    let mut a = vec![0u8; 0x20000];
    a[0x100..0x104].copy_from_slice(b"]ih[");
    a[0x104..0x108].copy_from_slice(&0x4000u32.to_le_bytes());
    a[0x10a..0x10c].copy_from_slice(&3u16.to_le_bytes());
    let osos = (0x4200 / sector + 1) * sector;
    let rsrc = osos + sector + 0x1000;
    let aupd = rsrc + sector + 0x800;
    let mut images = vec![(b"osos", osos, 0x1000, 7), (b"rsrc", rsrc, 0x800, 11), (b"aupd", aupd, 0x800, 13)];
    if hibe {
        images.push((b"hibe", aupd + sector + 0x800 + 0x1000, 0x2000, 17));
    }
    let end = images.last().map(|&(_, dev, len, _)| dev + sector + len).unwrap();
    for b in &mut a[end..] {
        *b = 0x5a;
    }
    for (n, &(kind, dev, len, step)) in images.iter().enumerate() {
        for (i, b) in a[dev..dev + sector + len].iter_mut().enumerate() {
            *b = (i * step + n + 1) as u8;
        }
        let sum = if kind == b"aupd" { 0x0b19_db1c } else { byte_sum(&a[dev + sector..dev + sector + len]) };
        put_entry(&mut a, n, kind, 0, dev as u32, len as u32, 0, sum);
        a[0x4200 + n * 40 + 32..0x4200 + n * 40 + 36].copy_from_slice(&0xb012u32.to_le_bytes());
    }
    a
}
