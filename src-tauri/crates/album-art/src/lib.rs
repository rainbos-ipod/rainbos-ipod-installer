//! Album art for the 4G mono's Now Playing. The 4G mono's database has no artwork, so the installer reads the
//! pictures embedded in the library's music files and writes `RainbOS/art/covers.bin`, which the album-art
//! extension reads: one 48 x 48 picture in the screen's own format for each album and artist that has art. The
//! layout and the reasons are in docs/research/album-art-on-the-4g-mono.md.
//!
//! The file, all numbers little-endian:
//!
//! ```text
//! 0x00  "RBA1"
//! 0x04  u16 version 1, u16 side 48, u16 rowbytes 12, u16 depth 2
//! 0x0c  u32 entry count       0x10  u32 entry offset, 32
//! 0x14  u32 picture count     0x18  u32 picture offset
//! 0x1c  u32 0
//! 0x20  entries, 12 bytes each, sorted by key, no two alike: u64 key, u32 picture index
//! then  pictures, 576 bytes each, each distinct picture once
//! ```
//!
//! The key is FNV-1a, 64-bit, over the bytes of the album's UTF-16LE units, one zero unit, and the artist's units,
//! each string cut to its first 255 units as the firmware's string pool hands it to Now Playing.

mod itunesdb;
mod picture;
mod tags;

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Where the file goes on the player's data volume.
pub const COVERS_PATH: &str = "RainbOS/art/covers.bin";
const DB_PATH: &str = "iPod_Control/iTunes/iTunesDB";
const HEADER: usize = 32;
const ENTRY: usize = 12;
/// The most units of a string the firmware keeps for Now Playing.
const UNITS: usize = 255;

#[derive(Debug, Default)]
pub struct Summary {
    /// Tracks in the database.
    pub tracks: usize,
    /// Album and artist pairs with a picture: entries in the file.
    pub entries: usize,
    /// Distinct pictures in the file.
    pub pictures: usize,
    /// Files whose picture could not be read or decoded, and why. Their albums get no entry from them.
    pub problems: Vec<(PathBuf, String)>,
}

/// The key the extension computes from what Now Playing shows.
pub fn key(album: &[u16], artist: &[u16]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let units = album.iter().take(UNITS).chain(&[0]).chain(artist.iter().take(UNITS));
    for b in units.flat_map(|u| u.to_le_bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Builds covers.bin's bytes for the library on `volume`, a mounted player or a folder holding `iPod_Control`.
pub fn build(volume: &Path) -> Result<(Vec<u8>, Summary), String> {
    let db_path = volume.join(DB_PATH);
    let db = std::fs::read(&db_path).map_err(|e| format!("{}: {e}", db_path.display()))?;
    let tracks = itunesdb::tracks(&db).map_err(|e| format!("{}: {e}", db_path.display()))?;
    let mut summary = Summary { tracks: tracks.len(), ..Summary::default() };

    let mut entries: BTreeMap<u64, usize> = BTreeMap::new();
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    let mut picture_index: HashMap<Vec<u8>, usize> = HashMap::new();
    for t in &tracks {
        if t.album.is_empty() {
            continue;
        }
        let k = key(&t.album, &t.artist);
        if entries.contains_key(&k) {
            continue;
        }
        let file = volume.join(t.path.trim_start_matches(':').replace(':', "/"));
        let converted = tags::picture(&file).and_then(|p| p.map(|bytes| picture::convert(&bytes)).transpose());
        match converted {
            Ok(Some(px)) => {
                let index = *picture_index.entry(px.clone()).or_insert_with(|| {
                    pictures.push(px);
                    pictures.len() - 1
                });
                entries.insert(k, index);
            }
            Ok(None) => {}
            Err(e) => summary.problems.push((file, e)),
        }
    }

    let picture_at = HEADER + ENTRY * entries.len();
    let mut out = Vec::with_capacity(picture_at + picture::BYTES * pictures.len());
    out.extend_from_slice(b"RBA1");
    for v in [1u16, picture::SIDE as u16, picture::ROWBYTES as u16, 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [entries.len(), HEADER, pictures.len(), picture_at, 0] {
        out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    for (k, i) in &entries {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&(*i as u32).to_le_bytes());
    }
    for p in &pictures {
        out.extend_from_slice(p);
    }
    summary.entries = entries.len();
    summary.pictures = pictures.len();
    Ok((out, summary))
}

/// Builds covers.bin and writes it to `volume`'s `RainbOS/art/`, through a temporary name and a rename, so the
/// player never reads half a file.
pub fn write(volume: &Path) -> Result<Summary, String> {
    let (bytes, summary) = build(volume)?;
    let out = volume.join(COVERS_PATH);
    let dir = out.parent().unwrap();
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let tmp = dir.join("covers.tmp");
    std::fs::write(&tmp, &bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &out).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(summary)
}
