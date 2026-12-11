//! The thumbnails iOpenPod writes for a player without native artwork, such as the 4G mono: one `F1060` picture,
//! 320 x 320 RGB565 little-endian, for each track, in `iPod_Control/Artwork/F1060_*.ithmb`, listed in
//! `iPod_Control/Artwork/ArtworkDB`. iOpenPod builds each from the song's embedded cover or a folder cover, and an
//! edit of the art in iOpenPod changes only the thumbnail, so the thumbnail is what iOpenPod shows.
//!
//! The database is a tree of chunks like the iTunesDB's: a four-byte tag, the header length at `+4` and the total
//! length at `+8`, except that a list chunk (`mhli`, `mhla`, `mhlf`) has its count at `+8` and its items follow it.
//! `mhfd` holds `mhsd` sections, the section type a u16 at `+0x0c`; type 1 holds an `mhli` and its `mhii` images.
//! An `mhii` has its image ID at `+0x10` and the database ID of the track it belongs to, a u64, at `+0x14`. Its
//! children are `mhod`s, the type a u16 at `+0x0c`; type 2 holds after its header one `mhni`, a stored picture: format
//! at `+0x10` (1060), offset in the file at `+0x14`, length in bytes at `+0x18`, height and width as u16s at `+0x20`
//! and `+0x22`. The `mhni`'s child `mhod` of type 3 names the file: after its header a u32 byte length, an encoding
//! byte (2 UTF-16LE, else UTF-8), seven more bytes, then the name, such as `:F1060_1.ithmb`, relative to
//! `iPod_Control/Artwork`.
//!
//! A track finds its image as iOpenPod's reader does: by the image ID at the track's `mhit` `+0x160` when the header
//! reaches it and the ID is not 0, else by the one `mhii` naming the track's database ID. iOpenPod writes the 4G
//! mono's tracks with 0x148-byte headers, so the database ID links them. Other layouts colour models keep in the same
//! database, such as iTunes' F1016 and F1017, are RGB565 little-endian too and are read the same way; F1060 is
//! preferred, then the largest.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The database on the player's data volume.
pub const PATH: &str = "iPod_Control/Artwork/ArtworkDB";
const ARTWORK_DIR: &str = "iPod_Control/Artwork/";
const PREFERRED: u32 = 1060;
const MAX_SIDE: u32 = 2048;

/// One stored picture of an image.
#[derive(Clone, Debug)]
pub struct Thumbnail {
    pub format: u32,
    /// The file, relative to the volume.
    pub file: String,
    offset: u64,
    len: usize,
    width: u32,
    height: u32,
}

#[derive(Default)]
pub struct Thumbnails {
    by_image: HashMap<u32, Thumbnail>,
    /// An image for each track database ID, or `None` when two images name the same track.
    by_track: HashMap<u64, Option<u32>>,
}

fn u16_at(b: &[u8], at: usize) -> Result<u16, String> {
    b.get(at..at + 2).map(|s| u16::from_le_bytes([s[0], s[1]])).ok_or_else(|| short(at))
}

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| short(at))
}

fn short(at: usize) -> String {
    format!("the ArtworkDB ends inside a chunk at {at:#x}")
}

/// A chunk's header and total lengths, checked to lie within `end`.
fn lengths(b: &[u8], at: usize, tag: &[u8; 4], end: usize) -> Result<(usize, usize), String> {
    if b.get(at..at + 4) != Some(tag) {
        return Err(format!("the ArtworkDB has no {} at {at:#x}", String::from_utf8_lossy(tag)));
    }
    let (header, total) = (u32_at(b, at + 4)? as usize, u32_at(b, at + 8)? as usize);
    if header < 12 || total < header || at + total > end {
        return Err(format!("the ArtworkDB's chunk at {at:#x} has lengths that do not add up"));
    }
    Ok((header, total))
}

/// The children of the chunk at `at`, from its header's end to its total length: each child's offset.
fn children(b: &[u8], at: usize, header: usize, total: usize) -> Result<Vec<usize>, String> {
    let mut out = Vec::new();
    let (mut c, end) = (at + header, at + total);
    while c + 12 <= end {
        let len = u32_at(b, c + 8)? as usize;
        if len < 12 || c + len > end {
            return Err(format!("the ArtworkDB's chunk at {c:#x} has lengths that do not add up"));
        }
        out.push(c);
        c += len;
    }
    Ok(out)
}

impl Thumbnails {
    pub fn read(db: &[u8]) -> Result<Thumbnails, String> {
        let mut out = Thumbnails::default();
        let (header, total) = lengths(db, 0, b"mhfd", db.len())?;
        for section in children(db, 0, header, total)? {
            let (header, total) = lengths(db, section, b"mhsd", db.len())?;
            if u16_at(db, section + 12)? != 1 {
                continue;
            }
            let end = section + total;
            let list = section + header;
            if db.get(list..list + 4) != Some(b"mhli") {
                return Err(format!("the ArtworkDB has no mhli at {list:#x}"));
            }
            let list_header = u32_at(db, list + 4)? as usize;
            let count = u32_at(db, list + 8)?;
            let mut at = list + list_header;
            for _ in 0..count {
                let (header, total) = lengths(db, at, b"mhii", end)?;
                out.add_image(db, at, header, total)?;
                at += total;
            }
        }
        Ok(out)
    }

    fn add_image(&mut self, db: &[u8], at: usize, header: usize, total: usize) -> Result<(), String> {
        let id = u32_at(db, at + 0x10)?;
        let track = u32_at(db, at + 0x14)? as u64 | (u32_at(db, at + 0x18)? as u64) << 32;
        let mut best: Option<Thumbnail> = None;
        for c in children(db, at, header, total)? {
            if db.get(c..c + 4) != Some(b"mhod") || u16_at(db, c + 12)? != 2 {
                continue;
            }
            let mhni = c + u32_at(db, c + 4)? as usize;
            let (header, total) = lengths(db, mhni, b"mhni", c + u32_at(db, c + 8)? as usize)?;
            let Some(t) = stored(db, mhni, header, total)? else { continue };
            let better = |b: &Thumbnail| {
                (t.format == PREFERRED) > (b.format == PREFERRED)
                    || (t.format == PREFERRED) == (b.format == PREFERRED) && t.width * t.height > b.width * b.height
            };
            if best.as_ref().is_none_or(better) {
                best = Some(t);
            }
        }
        let Some(best) = best else { return Ok(()) };
        self.by_image.insert(id, best);
        if track != 0 {
            self.by_track.entry(track).and_modify(|i| *i = None).or_insert(Some(id));
        }
        Ok(())
    }

    /// The thumbnail of a track with this database ID and `mhit` `+0x160` artwork ID, if it has one.
    pub fn for_track(&self, dbid: u64, artwork_id: u32) -> Option<&Thumbnail> {
        let id = if artwork_id != 0 { artwork_id } else { (*self.by_track.get(&dbid)?)? };
        self.by_image.get(&id)
    }
}

/// An `mhni`'s picture, when its numbers describe whole RGB565 rows and its file name is an `.ithmb` in the
/// artwork folder.
fn stored(db: &[u8], at: usize, header: usize, total: usize) -> Result<Option<Thumbnail>, String> {
    let (format, offset, len) = (u32_at(db, at + 0x10)?, u32_at(db, at + 0x14)?, u32_at(db, at + 0x18)? as usize);
    let (height, width) = (u16_at(db, at + 0x20)? as u32, u16_at(db, at + 0x22)? as u32);
    let mut file = None;
    for c in children(db, at, header, total)? {
        if db.get(c..c + 4) == Some(b"mhod") && u16_at(db, c + 12)? == 3 {
            let s = c + u32_at(db, c + 4)? as usize;
            let (n, encoding) = (u32_at(db, s)? as usize, *db.get(s + 4).ok_or_else(|| short(s))?);
            let raw = db.get(s + 12..s + 12 + n).ok_or_else(|| short(s))?;
            file = Some(if encoding == 2 {
                String::from_utf16_lossy(&raw.chunks_exact(2).map(|u| u16::from_le_bytes([u[0], u[1]])).collect::<Vec<_>>())
            } else {
                String::from_utf8_lossy(raw).into_owned()
            });
        }
    }
    let Some(file) = file.and_then(|f| artwork_path(&f)) else { return Ok(None) };
    // Rows may run a little past the picture, as F1016's 57 pixels in 116 bytes do, never far.
    let row = len / (height.max(1) as usize);
    let whole_rows = height > 0 && len % height as usize == 0 && (2 * width as usize..=2 * width as usize + 64).contains(&row);
    if width == 0 || width > MAX_SIDE || height > MAX_SIDE || !whole_rows {
        return Ok(None);
    }
    Ok(Some(Thumbnail { format, file, offset: offset as u64, len, width, height }))
}

/// A file name as the ArtworkDB holds it, such as `:F1060_1.ithmb`, as a path under the volume, as iOpenPod resolves
/// it; `None` for one outside the artwork folder or not an `.ithmb`.
fn artwork_path(name: &str) -> Option<String> {
    let name = name.trim_end_matches('\0');
    let value = name.strip_prefix(':').unwrap_or(name).replace(':', "/");
    let path = if !value.starts_with(ARTWORK_DIR) && (name.starts_with(':') || !value.contains('/')) {
        format!("{ARTWORK_DIR}{value}")
    } else {
        value
    };
    let fine = path.starts_with(ARTWORK_DIR)
        && path.to_ascii_lowercase().ends_with(".ithmb")
        && !path.contains('\\')
        && path.split('/').all(|p| !matches!(p, "" | "." | ".."));
    fine.then_some(path)
}

/// Reads a thumbnail's pixels from its file on `volume`.
pub fn pixels(volume: &Path, t: &Thumbnail) -> Result<image::DynamicImage, String> {
    let path = volume.join(&t.file);
    let mut raw = vec![0u8; t.len];
    File::open(&path)
        .and_then(|mut f| {
            f.seek(SeekFrom::Start(t.offset))?;
            f.read_exact(&mut raw)
        })
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let row = t.len / t.height as usize;
    let img = image::RgbImage::from_fn(t.width, t.height, |x, y| {
        let at = y as usize * row + 2 * x as usize;
        let v = u16::from_le_bytes([raw[at], raw[at + 1]]) as u32;
        let (r, g, b) = (v >> 11, (v >> 5) & 0x3f, v & 0x1f);
        image::Rgb([((r * 255 + 15) / 31) as u8, ((g * 255 + 31) / 63) as u8, ((b * 255 + 15) / 31) as u8])
    });
    Ok(image::DynamicImage::ImageRgb8(img))
}
