//! The firmware area format of the PortalPlayer-era disk-mode iPods: a `]ih[` header, a `!ATA` image directory
//! 512 bytes after the header's directory field, and images at their directory offsets. The header's format version
//! at `0x10a` places each image's data: in version 3, as on the 4G mono and the Video, one device sector after its
//! directory offset, behind a block the image owns; in version 2, as on the 3G, at the offset itself. The device
//! sector is 512 bytes on every model but the 5.5G Video, whose disk counts in 2048-byte sectors; the `_in`
//! functions take it, and the others assume 512.

use std::fmt;
use std::ops::Range;

/// In format version 3, each image's data starts this far after its directory offset. The bytes before it belong
/// to the image.
pub const IMAGE_BASE: usize = 0x200;

/// How far after its directory offset an image's data starts in an area of this format version: 0 for version 2,
/// whose images have no leading block, and `IMAGE_BASE` for any other, as ipodpatcher's `fwoffset` decides it.
pub fn image_base(format_version: u16) -> usize {
    if format_version == 2 { 0 } else { IMAGE_BASE }
}
/// The name a model entry uses for this format.
pub const NAME: &str = "portalplayer-ata";
const BLOCK: usize = 512;
const ENTRY_LEN: usize = 40;
const ATA: u32 = u32::from_le_bytes(*b"!ATA");

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    NoHeader,
    Truncated,
    NoImage(&'static str),
    UnexpectedLayout(String),
    DoesNotFit { osos_end: usize, limit: usize },
    TooLong { len: usize, max: usize },
    /// The image that moves out of `osos`'s way would land on another image the player keeps.
    MovedOnto { moved: String, onto: String },
}

impl fmt::Display for FormatError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FormatError::NoHeader => write!(f, "no firmware area header (`]ih[` at 0x100)"),
            FormatError::Truncated => write!(f, "the firmware area ends inside its directory or an image"),
            FormatError::NoImage(k) => write!(f, "the directory has no `{k}` image"),
            FormatError::UnexpectedLayout(s) => write!(f, "unexpected firmware area layout: {s}"),
            FormatError::DoesNotFit { osos_end, limit } => write!(
                f,
                "osos would end at {osos_end:#x}, past {limit:#x}, the furthest the image after it can be placed"
            ),
            FormatError::MovedOnto { moved, onto } => {
                write!(f, "moving `{moved}` out of osos's way would overwrite `{onto}`")
            }
            FormatError::TooLong { len, max } => {
                write!(f, "osos would be {len:#x} bytes, longer than the layout's {max:#x}")
            }
        }
    }
}

impl std::error::Error for FormatError {}

/// One 40-byte directory entry. The two four-character fields are stored as little-endian words.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub kind: u32,
    pub id: u32,
    pub dev_offset: u32,
    pub len: u32,
    pub addr: u32,
    pub entry: u32,
    pub checksum: u32,
    pub version: u32,
    pub load_addr: u32,
    /// How far after `dev_offset` the data starts, from the area's format version. Not stored in the entry.
    pub image_base: usize,
}

impl Entry {
    pub fn kind_str(&self) -> String {
        String::from_utf8_lossy(&self.kind.to_be_bytes()).into_owned()
    }

    /// Where the image's data sits in the area: what its length and byte sum describe.
    pub fn data(&self) -> Range<usize> {
        let start = self.dev_offset as usize + self.image_base;
        start..start + self.len as usize
    }

    /// Everything the image owns: its leading block, if the format has one, and its data.
    pub fn extent(&self) -> Range<usize> {
        self.dev_offset as usize..self.data().end
    }

    fn read(b: &[u8], image_base: usize) -> Entry {
        let w = |i: usize| u32::from_le_bytes(b[i * 4..i * 4 + 4].try_into().unwrap());
        Entry {
            kind: w(1),
            id: w(2),
            dev_offset: w(3),
            len: w(4),
            addr: w(5),
            entry: w(6),
            checksum: w(7),
            version: w(8),
            load_addr: w(9),
            image_base,
        }
    }

    fn write(&self, b: &mut [u8]) {
        let words = [
            ATA,
            self.kind,
            self.id,
            self.dev_offset,
            self.len,
            self.addr,
            self.entry,
            self.checksum,
            self.version,
            self.load_addr,
        ];
        for (i, w) in words.iter().enumerate() {
            b[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Directory {
    /// The directory's offset in the area.
    pub offset: usize,
    /// The device sector size the area was read with.
    pub sector_size: usize,
    pub entries: Vec<Entry>,
}

impl Directory {
    pub fn find(&self, kind: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.kind_str() == kind)
    }

    /// The device sector holding the directory, which a write puts on the device last.
    pub fn sector(&self) -> Range<usize> {
        let start = self.offset / self.sector_size * self.sector_size;
        start..start + self.sector_size
    }
}

pub mod synthetic;

/// Reads the header and directory of an area laid out for 512-byte sectors.
pub fn parse(area: &[u8]) -> Result<Directory, FormatError> {
    parse_in(area, IMAGE_BASE)
}

/// Reads the header and directory of an area laid out for `sector`-byte device sectors. The directory sits 512 bytes
/// after the header's field whatever the sector size; only where image data starts depends on it.
pub fn parse_in(area: &[u8], sector: usize) -> Result<Directory, FormatError> {
    if area.len() < 0x110 || &area[0x100..0x104] != b"]ih[" {
        return Err(FormatError::NoHeader);
    }
    let base = match image_base(u16::from_le_bytes(area[0x10a..0x10c].try_into().unwrap())) {
        0 => 0,
        _ => sector,
    };
    let offset = u32::from_le_bytes(area[0x104..0x108].try_into().unwrap()) as usize + BLOCK;
    if area.len() < offset + BLOCK || area.len() < (offset / sector + 1) * sector {
        return Err(FormatError::Truncated);
    }
    let entries: Vec<Entry> = area[offset..offset + BLOCK]
        .chunks_exact(ENTRY_LEN)
        .take_while(|b| u32::from_le_bytes(b[..4].try_into().unwrap()) == ATA)
        .map(|b| Entry::read(b, base))
        .collect();
    if entries.iter().any(|e| e.data().end > area.len()) {
        return Err(FormatError::Truncated);
    }
    Ok(Directory { offset, sector_size: sector, entries })
}

/// The checksum the boot loader tests: a 32-bit sum of every byte, wrapping.
pub fn byte_sum(data: &[u8]) -> u32 {
    data.iter().fold(0u32, |s, &b| s.wrapping_add(b as u32))
}

/// The limits an area is assembled within. A model entry supplies them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    /// Where the image after `osos` goes, as a directory offset, when `osos` no longer ends before it in the base
    /// area: `aupd` on the 4G mono, `rsrc` on the Video.
    pub moved_aupd_offset: u32,
    /// The longest `osos` the model can run.
    pub max_osos_len: u32,
}

/// The `osos` and `aupd` entries of a 512-byte area. See `images_in`.
pub fn images(area: &[u8]) -> Result<(Entry, Entry), FormatError> {
    images_in(area, IMAGE_BASE)
}

/// The `osos` and `aupd` entries of an area laid out for `sector`-byte sectors. The directory must hold `osos`,
/// then on a Video `rsrc`, then `aupd`, then at most the player's own hibernation image `hibe`, and nothing else.
pub fn images_in(area: &[u8], sector: usize) -> Result<(Entry, Entry), FormatError> {
    osos_then_aupd(&parse_in(area, sector)?)
}

fn osos_then_aupd(dir: &Directory) -> Result<(Entry, Entry), FormatError> {
    let kinds: Vec<String> = dir.entries.iter().map(Entry::kind_str).collect();
    let kinds: Vec<&str> = kinds.iter().map(String::as_str).collect();
    match kinds.as_slice() {
        ["osos", "aupd"] | ["osos", "rsrc", "aupd"] | ["osos", "rsrc", "aupd", "hibe"] => {
            Ok((dir.entries[0], *dir.find("aupd").expect("matched above")))
        }
        _ => Err(FormatError::UnexpectedLayout(format!(
            "expected the images osos and aupd, with rsrc between them on a Video, found [{}]",
            kinds.join(", ")
        ))),
    }
}

/// Assembles a 512-byte area. See `assemble_in`.
pub fn assemble(base: &[u8], template: &[u8], osos: &[u8], layout: &Layout) -> Result<Vec<u8>, FormatError> {
    assemble_in(base, template, osos, layout, IMAGE_BASE)
}

/// Assembles an area laid out for `sector`-byte sectors: `base` with `osos` in place of its `osos`, and the image
/// that follows `osos` in `template` (`aupd` on the 4G mono, `rsrc` on the Video) and both their directory entries
/// taken from `template`, an area holding the images in their original form, apart from each entry's `id` and
/// `load_addr`. That following image stays where `base` has it if `osos` ends before it, and otherwise moves to the
/// layout's offset, which must not land on any other image `base`'s directory holds, such as `aupd` or the
/// player's hibernation image. Bytes `base`'s directory gave to `osos` and the following image and the new
/// directory doesn't are zeroed. Every other byte, including the header, the other images and their entries, and
/// whatever follows the images, is kept as `base` has it.
pub fn assemble_in(
    base: &[u8],
    template: &[u8],
    osos: &[u8],
    layout: &Layout,
    sector: usize,
) -> Result<Vec<u8>, FormatError> {
    let old_dir = parse_in(base, sector)?;
    osos_then_aupd(&old_dir)?;
    let tmpl_dir = parse_in(template, sector)?;
    osos_then_aupd(&tmpl_dir)?;
    let (tmpl_osos, tmpl_next) = (tmpl_dir.entries[0], tmpl_dir.entries[1]);
    let next_kind = tmpl_next.kind_str();
    let old_osos = old_dir.entries[0];
    let next_index = old_dir
        .entries
        .iter()
        .position(|e| e.kind_str() == next_kind)
        .ok_or_else(|| FormatError::UnexpectedLayout(format!("the base area has no `{next_kind}` image")))?;
    let old_next = old_dir.entries[next_index];
    if old_osos.image_base != tmpl_dir.entries[0].image_base {
        return Err(FormatError::UnexpectedLayout(format!(
            "the base area's images start {:#x} after their offsets and the template's {:#x}",
            old_osos.image_base, tmpl_dir.entries[0].image_base
        )));
    }
    if old_osos.dev_offset != tmpl_osos.dev_offset {
        return Err(FormatError::UnexpectedLayout(format!(
            "osos is at {:#x} in the base area and {:#x} in the template",
            old_osos.dev_offset, tmpl_osos.dev_offset
        )));
    }
    if osos.len() > layout.max_osos_len as usize {
        return Err(FormatError::TooLong { len: osos.len(), max: layout.max_osos_len as usize });
    }

    // `id` and `load_addr` stay as `base` has them. RetailOS 3.1.1 rewrites both after the first boot of a fresh
    // image, apparently to record that `aupd` has run, so the template's values would ask for that run again.
    let player_fields = |e: Entry, old: &Entry| Entry { id: old.id, load_addr: old.load_addr, ..e };
    let new_osos = player_fields(Entry { len: osos.len() as u32, checksum: byte_sum(osos), ..tmpl_osos }, &old_osos);
    let osos_end = new_osos.data().end;
    let next_offset = if osos_end <= old_next.dev_offset as usize {
        old_next.dev_offset
    } else if osos_end <= layout.moved_aupd_offset as usize {
        layout.moved_aupd_offset
    } else {
        return Err(FormatError::DoesNotFit { osos_end, limit: layout.moved_aupd_offset as usize });
    };
    let new_next = player_fields(Entry { dev_offset: next_offset, ..tmpl_next }, &old_next);
    if new_next.extent().end > base.len() {
        return Err(FormatError::Truncated);
    }
    let overlaps = |a: &Range<usize>, b: &Range<usize>| a.start < b.end && b.start < a.end;
    for (i, other) in old_dir.entries.iter().enumerate() {
        if i == 0 || i == next_index {
            continue;
        }
        if overlaps(&new_osos.extent(), &other.extent()) {
            return Err(FormatError::DoesNotFit { osos_end, limit: other.dev_offset as usize });
        }
        if overlaps(&new_next.extent(), &other.extent()) {
            return Err(FormatError::MovedOnto { moved: next_kind, onto: other.kind_str() });
        }
    }

    let mut out = base.to_vec();
    for old in [old_osos.extent(), old_next.extent()] {
        out[old].fill(0);
    }
    // osos's leading block, which format 2 doesn't have.
    let block = tmpl_osos.dev_offset as usize..tmpl_osos.data().start;
    out[block.clone()].copy_from_slice(&template[block]);
    out[new_osos.data()].copy_from_slice(osos);
    out[new_next.extent()].copy_from_slice(&template[tmpl_next.extent()]);
    new_osos.write(&mut out[old_dir.offset..]);
    new_next.write(&mut out[old_dir.offset + next_index * ENTRY_LEN..]);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::synthetic::{self, area};
    use super::*;

    const LAYOUT: Layout = Layout { moved_aupd_offset: 0x6400, max_osos_len: 0x2000 };

    #[test]
    fn parses_the_two_images_of_a_stock_layout() {
        let dir = parse(&synthetic::stock()).unwrap();
        assert_eq!(dir.offset, 0x4200);
        let kinds: Vec<_> = dir.entries.iter().map(|e| e.kind_str()).collect();
        assert_eq!(kinds, ["osos", "aupd"]);
        let osos = dir.find("osos").unwrap();
        assert_eq!((osos.dev_offset, osos.len, osos.version), (0x4400, 0x1000, 0x500b));
        assert_eq!(osos.data(), 0x4600..0x5600);
        assert_eq!(osos.extent(), 0x4400..0x5600);
    }

    #[test]
    fn a_format_2_area_s_images_start_at_their_offsets() {
        let a = synthetic::stock_v2();
        let (osos, aupd) = images(&a).unwrap();
        assert_eq!((osos.data(), osos.extent()), (0x4400..0x5400, 0x4400..0x5400));
        assert_eq!((aupd.data(), aupd.extent()), (0x5800..0x6000, 0x5800..0x6000));
        assert_eq!(osos.checksum, byte_sum(&a[0x4400..0x5400]));
        // The same area read as format 3 places aupd 0x200 later.
        let mut v3 = a.clone();
        v3[0x10a] = 3;
        assert_eq!(images(&v3).unwrap().1.data(), 0x5a00..0x6200);
    }

    #[test]
    fn refuses_a_format_2_area_whose_aupd_would_run_past_its_end_only_as_format_3() {
        // As the 3G's stock binary: aupd's data ends exactly at the end of the area.
        let a = synthetic::stock_v2()[..0x6000].to_vec();
        assert!(parse(&a).is_ok());
        let mut v3 = a.clone();
        v3[0x10a] = 3;
        assert_eq!(parse(&v3), Err(FormatError::Truncated));
    }

    #[test]
    fn assembles_a_format_2_area_with_no_leading_block() {
        let stock = synthetic::stock_v2();
        let layout = Layout { moved_aupd_offset: 0x6000, max_osos_len: 0x1c00 };

        let longer: Vec<u8> = stock[0x4400..0x5400].iter().copied().chain([9; 0x100]).collect();
        let built = assemble(&stock, &stock, &longer, &layout).unwrap();
        let (osos, aupd) = images(&built).unwrap();
        assert_eq!((osos.data(), osos.checksum), (0x4400..0x5500, byte_sum(&longer)));
        assert_eq!(aupd.dev_offset, 0x5800, "aupd stays where it is while osos ends before it");
        assert_eq!(built[..0x4200], stock[..0x4200]);
        assert_eq!(built[0x4400..0x5500], longer[..]);
        assert_eq!(built[0x5800..], stock[0x5800..]);

        let moved = assemble(&stock, &stock, &vec![7; 0x1a00], &layout).unwrap();
        let (_, aupd) = images(&moved).unwrap();
        assert_eq!(aupd.data(), 0x6000..0x6800);
        assert_eq!(moved[0x6000..0x6800], stock[0x5800..0x6000]);

        // Restoring Apple's osos into the built area gives back the stock area byte for byte.
        assert_eq!(assemble(&built, &stock, &stock[0x4400..0x5400], &layout).unwrap(), stock);
    }

    #[test]
    fn refuses_to_assemble_across_format_versions() {
        let err = assemble(&synthetic::stock_v2(), &synthetic::stock(), &[0; 0x100], &LAYOUT).unwrap_err();
        assert!(matches!(err, FormatError::UnexpectedLayout(_)), "{err:?}");
    }

    #[test]
    fn refuses_an_area_without_the_header_magic() {
        let mut a = synthetic::stock();
        a[0x100] = 0;
        assert_eq!(parse(&a), Err(FormatError::NoHeader));
    }

    #[test]
    fn the_byte_sum_adds_bytes_and_wraps_at_32_bits() {
        assert_eq!(byte_sum(&[1, 2, 3, 250]), 256);
        assert_eq!(byte_sum(&vec![0xff; 0x0101_0102]), 0x0000_00fe);
    }

    #[test]
    fn an_osos_that_fits_leaves_aupd_where_the_player_has_it() {
        let stock = synthetic::stock();
        let base = area(0x1400, 0x6200);
        let osos = stock[0x4600..0x5600].to_vec();
        let built = assemble(&base, &stock, &osos, &LAYOUT).unwrap();

        let dir = parse(&built).unwrap();
        let stock_dir = parse(&stock).unwrap();
        assert_eq!(dir.find("osos"), stock_dir.find("osos"));
        assert_eq!(dir.find("aupd").unwrap().dev_offset, 0x6200);
        assert_eq!(built[0x4400..0x5600], stock[0x4400..0x5600]);
        assert_eq!(built[0x6200..0x6c00], stock[0x6000..0x6a00]);
        assert!(built[0x5600..0x5a00].iter().all(|&b| b == 0), "the old osos's extra bytes are zeroed");
        assert_eq!(built[0x6c00..], base[0x6c00..]);
        assert_eq!(built[..0x4200], base[..0x4200]);
    }

    #[test]
    fn a_longer_osos_gets_a_new_length_and_byte_sum() {
        let stock = synthetic::stock();
        let osos: Vec<u8> = stock[0x4600..0x5600].iter().copied().chain([1, 2, 3, 4]).collect();
        let built = assemble(&stock, &stock, &osos, &LAYOUT).unwrap();
        let e = *parse(&built).unwrap().find("osos").unwrap();
        let stock_e = *parse(&stock).unwrap().find("osos").unwrap();
        assert_eq!(e.len, 0x1004);
        assert_eq!(e.checksum, stock_e.checksum.wrapping_add(10));
    }

    #[test]
    fn an_osos_that_reaches_aupd_moves_aupd_to_the_model_offset() {
        let stock = synthetic::stock();
        let osos = vec![0x11; 0x1c00];
        let built = assemble(&stock, &stock, &osos, &LAYOUT).unwrap();

        assert_eq!(parse(&built).unwrap().find("aupd").unwrap().dev_offset, 0x6400);
        assert_eq!(built[0x6400..0x6e00], stock[0x6000..0x6a00]);
        assert!(built[0x6200..0x6400].iter().all(|&b| b == 0), "the vacated aupd bytes are zeroed");
        assert_eq!(built[0x6e00..], stock[0x6e00..]);
    }

    #[test]
    fn refuses_an_osos_that_reaches_the_moved_aupd() {
        let stock = synthetic::stock();
        let err = assemble(&stock, &stock, &vec![0; 0x1e01], &LAYOUT).unwrap_err();
        assert_eq!(err, FormatError::DoesNotFit { osos_end: 0x6401, limit: 0x6400 });
    }

    #[test]
    fn refuses_an_osos_longer_than_the_model_allows() {
        let stock = synthetic::stock();
        let layout = Layout { max_osos_len: 0x1800, ..LAYOUT };
        let err = assemble(&stock, &stock, &vec![0; 0x1801], &layout).unwrap_err();
        assert_eq!(err, FormatError::TooLong { len: 0x1801, max: 0x1800 });
    }

    #[test]
    fn refuses_a_player_area_with_another_image_layout() {
        let stock = synthetic::stock();
        let mut base = synthetic::stock();
        base[0x4200 + 80..0x4200 + 84].copy_from_slice(&u32::from_le_bytes(*b"!ATA").to_le_bytes());
        let err = assemble(&base, &stock, &stock[0x4600..0x5600], &LAYOUT).unwrap_err();
        assert!(matches!(err, FormatError::UnexpectedLayout(_)), "{err:?}");
    }

    #[test]
    fn keeps_the_fields_the_running_firmware_writes_into_the_directory() {
        let stock = synthetic::stock();
        let mut base = synthetic::stock();
        // What 3.1.1 writes after its first boot: aupd's id becomes 1, and the last word of each entry changes.
        base[0x4200 + 36..0x4200 + 40].copy_from_slice(&0xffff_ffffu32.to_le_bytes());
        base[0x4200 + 48..0x4200 + 52].copy_from_slice(&1u32.to_le_bytes());
        base[0x4200 + 76..0x4200 + 80].copy_from_slice(&0x1000_0000u32.to_le_bytes());
        let built = assemble(&base, &stock, &stock[0x4600..0x5600], &LAYOUT).unwrap();
        assert_eq!(built[0x4200..0x4400], base[0x4200..0x4400]);
    }

    const VIDEO: Layout = Layout { moved_aupd_offset: 0x10000, max_osos_len: 0x8000 };

    #[test]
    fn a_2048_byte_layout_puts_data_one_device_sector_after_each_offset() {
        let a = synthetic::video(2048, true);
        let dir = parse_in(&a, 2048).unwrap();
        assert_eq!((dir.offset, dir.sector()), (0x4200, 0x4000..0x4800));
        let kinds: Vec<_> = dir.entries.iter().map(|e| e.kind_str()).collect();
        assert_eq!(kinds, ["osos", "rsrc", "aupd", "hibe"]);
        let osos = dir.find("osos").unwrap();
        assert_eq!((osos.dev_offset, osos.data()), (0x4800, 0x5000..0x6000));
        assert_eq!(byte_sum(&a[osos.data()]), osos.checksum);
        assert_eq!(dir.find("rsrc").unwrap().dev_offset, 0x6000);
        let (o, u) = images_in(&a, 2048).unwrap();
        assert_eq!((o.kind_str(), u.kind_str(), u.dev_offset), ("osos".into(), "aupd".into(), 0x7000));
    }

    #[test]
    fn accepts_rsrc_and_hibe_only_where_a_video_has_them() {
        assert!(images(&synthetic::video(512, true)).is_ok());
        let mut a = synthetic::video(512, false);
        a[0x4200 + 44..0x4200 + 48].copy_from_slice(&u32::from_be_bytes(*b"hibe").to_le_bytes());
        assert!(matches!(images(&a), Err(FormatError::UnexpectedLayout(_))));
    }

    #[test]
    fn a_video_osos_that_reaches_rsrc_moves_rsrc_and_leaves_aupd_and_hibe_alone() {
        for sector in [512, 2048] {
            let stock = synthetic::video(sector, false);
            let base = synthetic::video(sector, true);
            let dir = parse_in(&base, sector).unwrap();
            let osos = vec![0x11; 0x1800];
            let built = assemble_in(&base, &stock, &osos, &VIDEO, sector).unwrap();

            let new = parse_in(&built, sector).unwrap();
            let rsrc = new.find("rsrc").unwrap();
            let stock_rsrc = parse_in(&stock, sector).unwrap().find("rsrc").copied().unwrap();
            assert_eq!(rsrc.dev_offset, 0x10000);
            assert_eq!(built[rsrc.extent()], stock[stock_rsrc.extent()]);
            assert_eq!(byte_sum(&built[rsrc.data()]), rsrc.checksum);
            assert_eq!(new.find("osos").unwrap().data().end, dir.find("osos").unwrap().data().start + 0x1800);
            for kind in ["aupd", "hibe"] {
                let e = dir.find(kind).unwrap();
                assert_eq!(new.find(kind), Some(e), "{kind}'s entry is kept");
                assert_eq!(built[e.extent()], base[e.extent()], "{kind}'s bytes are kept");
            }
            let hibe_end = dir.find("hibe").unwrap().extent().end;
            assert_eq!(built[hibe_end..0x10000], base[hibe_end..0x10000]);
        }
    }

    #[test]
    fn refuses_to_move_rsrc_onto_the_hibernation_image() {
        let stock = synthetic::video(2048, false);
        let base = synthetic::video(2048, true);
        let hibe = parse_in(&base, 2048).unwrap().find("hibe").unwrap().dev_offset;
        let layout = Layout { moved_aupd_offset: hibe, ..VIDEO };
        let err = assemble_in(&base, &stock, &vec![0; 0x1800], &layout, 2048).unwrap_err();
        assert_eq!(err, FormatError::MovedOnto { moved: "rsrc".into(), onto: "hibe".into() });
        let err = assemble_in(&base, &stock, &vec![0; 0x2001], &VIDEO, 2048).unwrap_err();
        assert_eq!(err, FormatError::DoesNotFit { osos_end: 0x7001, limit: 0x7000 });
    }
}
