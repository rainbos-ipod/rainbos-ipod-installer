//! Album art for the 4G mono's Now Playing. The 4G mono's firmware shows no artwork, so the installer finds each
//! album's picture and writes `RainbOS/art/covers.bin`, which the album-art extension reads: one 48 x 48 picture in
//! the screen's own format for each album and artist that has art, and a "no art" entry for each one it scanned and
//! found none for. The layout and the reasons are in rainbos-4g's docs/research/album-art-on-the-4g-mono.md.
//!
//! Where an album's picture comes from, in order:
//!
//! 1. The thumbnails iOpenPod writes into `iPod_Control/Artwork` (see `artworkdb`): the first of the album's songs,
//!    in the database's order, with one that reads. iOpenPod makes them from the song's embedded cover or a folder
//!    cover, and an edit in iOpenPod changes only the thumbnail, so a file's own cover can be stale.
//! 2. When none of the album's songs has a thumbnail, as for songs Apple's sync put there, the pictures embedded in
//!    its music files: an ID3v2 `APIC` frame in MP3, a `covr` item in MP4. The first song whose file holds one that
//!    decodes gives it, trying each picture in a file, front covers first.
//!
//! The file, all numbers little-endian:
//!
//! ```text
//! 0x00  "RBA1"
//! 0x04  u16 version 2, u16 side 48, u16 rowbytes 12, u16 depth 2
//! 0x0c  u32 entry count       0x10  u32 entry offset, 32
//! 0x14  u32 picture count     0x18  u32 picture offset
//! 0x1c  u32 0
//! 0x20  entries, 12 bytes each, sorted by key, no two alike: u64 key, u32 picture index or 0xffffffff, no art
//! then  pictures, 576 bytes each, each distinct picture once
//! ```
//!
//! An album and artist pair with no entry was not in the library when the file was made, so the extension shows a
//! placeholder that says its art is not made yet. Version 1 had no "no art" entries; a reader of a version 1 file
//! treats every missing pair as having no art. Versions differ in nothing else.
//!
//! The key is FNV-1a, 64-bit, over the bytes of the album's UTF-16LE units, one zero unit, and the artist's units,
//! each string cut to its first 255 units as the firmware's string pool hands it to Now Playing.

pub mod artworkdb;
pub mod itunesdb;
mod picture;
mod tags;

pub use player_volume::Volume;
use std::collections::{BTreeMap, HashMap};
use std::io::ErrorKind;

/// Where the file goes on the player's data volume.
pub const COVERS_PATH: &str = "RainbOS/art/covers.bin";
/// What the player's Update Album Art leaves in `RainbOS/art/` when a run stops part way: a whole copy of a
/// covers.bin it made, which the extension copies over covers.bin at its next open, and the pictures of a run not
/// yet merged. Both belong to an older covers.bin than the one the installer writes, so writing it deletes them.
pub const PLAYER_LEFTOVERS: [&str; 2] = ["RainbOS/art/covers.new", "RainbOS/art/update.tmp"];
/// The music database on the player's data volume.
pub const DB_PATH: &str = "iPod_Control/iTunes/iTunesDB";
const HEADER: usize = 32;
const ENTRY: usize = 12;
/// The most units of a string the firmware keeps for Now Playing.
const UNITS: usize = 255;
/// The version this writes.
const VERSION: u16 = 2;
/// The picture index of an entry for an album and artist that was scanned and has no art.
pub const NO_ART: u32 = 0xffff_ffff;

#[derive(Debug, Default)]
pub struct Summary {
    /// Tracks in the database.
    pub tracks: usize,
    /// Album and artist pairs with a picture: entries in the file with a picture index.
    pub entries: usize,
    /// Album and artist pairs scanned without finding a picture: "no art" entries in the file.
    pub without_art: usize,
    /// Distinct pictures in the file.
    pub pictures: usize,
    /// Files whose picture could not be read or decoded, as messages name them, and why. Their albums get no picture
    /// from them.
    pub problems: Vec<(String, String)>,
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

/// Builds covers.bin's bytes for the library on `volume`, a mounted player, a folder holding `iPod_Control`, or an HFS+
/// volume the installer opened itself.
/// `progress` is told how many albums, album and artist pairs, have been read of how many, from none to all. Reading
/// the music files is most of the time, and an album without art has every one of its files read.
pub fn build<V: Volume + ?Sized>(volume: &V, progress: &mut dyn FnMut(usize, usize)) -> Result<(Vec<u8>, Summary), String> {
    let db = volume.read(DB_PATH).map_err(|e| format!("{}: {e}", volume.show(DB_PATH)))?;
    let tracks = itunesdb::tracks(&db).map_err(|e| format!("{}: {e}", volume.show(DB_PATH)))?;
    let mut summary = Summary { tracks: tracks.len(), ..Summary::default() };

    // Each album's tracks, in the database's order, so its first track with a picture gives the picture.
    let mut albums: Vec<(u64, Vec<&itunesdb::Track>)> = Vec::new();
    let mut album_at: HashMap<u64, usize> = HashMap::new();
    for t in tracks.iter().filter(|t| !t.album.is_empty()) {
        let k = key(&t.album, &t.artist);
        let at = *album_at.entry(k).or_insert_with(|| {
            albums.push((k, Vec::new()));
            albums.len() - 1
        });
        albums[at].1.push(t);
    }

    let thumbnails = match volume.read(artworkdb::PATH) {
        Ok(db) => artworkdb::Thumbnails::read(&db).unwrap_or_else(|e| {
            summary.problems.push((volume.show(artworkdb::PATH), e));
            artworkdb::Thumbnails::default()
        }),
        Err(_) => artworkdb::Thumbnails::default(),
    };

    let mut entries: BTreeMap<u64, u32> = BTreeMap::new();
    let mut pictures: Vec<Vec<u8>> = Vec::new();
    let mut picture_index: HashMap<Vec<u8>, usize> = HashMap::new();
    progress(0, albums.len());
    for (done, (k, album)) in albums.iter().enumerate() {
        let mut found = None;
        for t in album {
            let Some(thumbnail) = thumbnails.for_track(t.dbid, t.artwork_id) else { continue };
            match artworkdb::pixels(volume, thumbnail).and_then(picture::convert_image) {
                Ok(px) => {
                    found = Some(px);
                    break;
                }
                Err(e) => summary.problems.push((volume.show(&thumbnail.file), e)),
            }
        }
        // A file's own cover stands in only when no song of the album has a thumbnail that reads.
        for t in album {
            if found.is_some() {
                break;
            }
            let file = t.path.trim_start_matches(':').replace(':', "/");
            match first_decoded(volume, &file) {
                Ok(Some(px)) => found = Some(px),
                Ok(None) => {}
                Err(e) => summary.problems.push((volume.show(&file), e)),
            }
        }
        if let Some(px) = found {
            let index = *picture_index.entry(px.clone()).or_insert_with(|| {
                pictures.push(px);
                pictures.len() - 1
            });
            entries.insert(*k, index as u32);
        }
        progress(done + 1, albums.len());
    }

    summary.entries = entries.len();
    for (k, _) in &albums {
        entries.entry(*k).or_insert(NO_ART);
    }
    summary.without_art = entries.len() - summary.entries;

    let picture_at = HEADER + ENTRY * entries.len();
    let mut out = Vec::with_capacity(picture_at + picture::BYTES * pictures.len());
    out.extend_from_slice(b"RBA1");
    for v in [VERSION, picture::SIDE as u16, picture::ROWBYTES as u16, 2] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    for v in [entries.len(), HEADER, pictures.len(), picture_at, 0] {
        out.extend_from_slice(&(v as u32).to_le_bytes());
    }
    for (k, i) in &entries {
        out.extend_from_slice(&k.to_le_bytes());
        out.extend_from_slice(&i.to_le_bytes());
    }
    for p in &pictures {
        out.extend_from_slice(p);
    }
    summary.pictures = pictures.len();
    Ok((out, summary))
}

/// The first of `file`'s pictures, front covers first, that converts; `None` when it has none, and the first one's
/// error when it has some and none converts.
fn first_decoded<V: Volume + ?Sized>(volume: &V, file: &str) -> Result<Option<Vec<u8>>, String> {
    let mut error = None;
    let mut f = volume.open(file).map_err(|e| e.to_string())?;
    for bytes in tags::pictures(&mut *f)? {
        match picture::convert(&bytes) {
            Ok(px) => return Ok(Some(px)),
            Err(e) => {
                error.get_or_insert(e);
            }
        }
    }
    error.map_or(Ok(None), Err)
}

/// Builds covers.bin and writes it to `volume`'s `RainbOS/art/`, through a temporary name and a rename, so the
/// player never reads half a file. The temporary name is the real one with `.tmp` added, as for every file the
/// installer writes under `RainbOS/`, so the next install deletes one left behind. Then it deletes what a player's
/// Update Album Art left behind. `progress` is as for `build`.
pub fn write<V: Volume + ?Sized>(volume: &V, progress: &mut dyn FnMut(usize, usize)) -> Result<Summary, String> {
    let (bytes, summary) = build(volume, progress)?;
    let (dir, _) = COVERS_PATH.rsplit_once('/').unwrap();
    volume.create_dir_all(dir).map_err(|e| format!("{}: {e}", volume.show(dir)))?;
    let tmp = format!("{COVERS_PATH}.tmp");
    volume.write(&tmp, &bytes).map_err(|e| format!("{}: {e}", volume.show(&tmp)))?;
    volume.rename(&tmp, COVERS_PATH).map_err(|e| format!("{}: {e}", volume.show(COVERS_PATH)))?;
    remove_player_leftovers(volume)?;
    Ok(summary)
}

/// Deletes `PLAYER_LEFTOVERS` from `volume`. Call it once a new covers.bin is in place: before then, a covers.new
/// is still the newest art there is.
pub fn remove_player_leftovers<V: Volume + ?Sized>(volume: &V) -> Result<(), String> {
    for rel in PLAYER_LEFTOVERS {
        match volume.remove_file(rel) {
            Err(e) if e.kind() != ErrorKind::NotFound => return Err(format!("{}: {e}", volume.show(rel))),
            _ => {}
        }
    }
    Ok(())
}
