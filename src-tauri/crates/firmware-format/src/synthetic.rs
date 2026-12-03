//! Firmware areas made of made-up bytes, laid out as a stock 4G mono area is, for tests and for interfaces built
//! with no device attached. They hold nothing of Apple's.

use crate::byte_sum;

/// A firmware area of made-up bytes: `osos` at `0x4400`, `aupd` at `aupd_dev` with
/// 0x800 bytes of data, and a tail of `0x5a` after it. Image bytes depend only on the image, so two areas share
/// an `aupd` wherever it sits.
pub fn area(osos_len: usize, aupd_dev: usize) -> Vec<u8> {
    let mut a = vec![0u8; 0x8000];
    a[0x100..0x104].copy_from_slice(b"]ih[");
    a[0x104..0x108].copy_from_slice(&0x4000u32.to_le_bytes());
    a[0x10a..0x10c].copy_from_slice(&3u16.to_le_bytes());
    for (i, b) in a[0x4400..0x4600 + osos_len].iter_mut().enumerate() {
        *b = (i * 7 + 3) as u8;
    }
    for (i, b) in a[aupd_dev..aupd_dev + 0xa00].iter_mut().enumerate() {
        *b = (i * 13 + 1) as u8;
    }
    for b in &mut a[aupd_dev + 0xa00..] {
        *b = 0x5a;
    }
    let osos_sum = byte_sum(&a[0x4600..0x4600 + osos_len]);
    put_entry(&mut a, 0, b"osos", 0, 0x4400, osos_len as u32, 0, osos_sum);
    put_entry(&mut a, 1, b"aupd", 0, aupd_dev as u32, 0x800, 0, 0x0bb890b3);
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

