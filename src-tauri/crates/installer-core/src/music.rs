//! The music database against the music files: tracks whose recorded size differs from their file, which 3.1.1
//! plays only as far as the recorded size, tracks whose file is missing, and music files no track points to.
//!
//! A repair sets each track's size to its file's, after backing up `iTunesDB` into the player's backups folder, and
//! writes the database under a temporary name and renames it. Nothing else in the database changes, and missing
//! and unlisted files are only reported.

use crate::{backup, store, volume};
use album_art::itunesdb::{self, Track};
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

pub use album_art::DB_PATH;
pub const MUSIC_DIR: &str = "iPod_Control/Music";
/// The `mhbd` version Apple's Finder sync writes.
pub const APPLE_SYNC_VERSION: u32 = 0x75;

/// A track whose recorded size is not its file's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wrong {
    /// The path as the database stores it, such as `:iPod_Control:Music:F00:ABCD.mp3`.
    pub path: String,
    pub recorded: u32,
    pub real: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub tracks: usize,
    pub wrong: Vec<Wrong>,
    /// Tracks whose file is not on the volume, as the database stores their paths.
    pub missing: Vec<String>,
    /// Files under `iPod_Control/Music` that no track points to, relative to the volume, sorted.
    pub unlisted: Vec<String>,
    /// The database was written by Apple's sync after RainbOS was installed: version 0x75, and newer than
    /// `RainbOS/version.txt`.
    pub apple_sync: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repaired {
    pub fixed: usize,
    /// The database as it was, or `None` when nothing needed writing.
    pub backup: Option<PathBuf>,
}

fn err(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// A track's path as a path under the volume, or `None` for one that could name anything outside it.
fn relative(db_path: &str) -> Option<PathBuf> {
    let parts: Vec<&str> = db_path.split(':').filter(|p| !p.is_empty()).collect();
    let safe = !parts.is_empty() && parts.iter().all(|p| *p != "." && *p != ".." && !p.contains('/'));
    safe.then(|| parts.iter().collect())
}

/// The real size of each track's file, `None` when it is missing.
fn sizes(volume: &Path, tracks: &[Track]) -> Vec<Option<u64>> {
    tracks
        .iter()
        .map(|t| relative(&t.path).and_then(|rel| fs::metadata(volume.join(rel)).ok()).filter(|m| m.is_file()).map(|m| m.len()))
        .collect()
}

fn read(volume: &Path) -> Result<(Vec<u8>, Vec<Track>), String> {
    let path = volume.join(DB_PATH);
    let db = fs::read(&path).map_err(|e| err(&path, e))?;
    let tracks = itunesdb::tracks(&db).map_err(|e| err(&path, e))?;
    Ok((db, tracks))
}

/// The files under `iPod_Control/Music`, relative to the volume with `/`, leaving out names starting with a dot,
/// such as macOS's `._` files.
fn music_files(volume: &Path) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut dirs = vec![MUSIC_DIR.to_string()];
    while let Some(rel) = dirs.pop() {
        let dir = volume.join(&rel);
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(&dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| err(&dir, e))?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') {
                continue;
            }
            let kind = entry.file_type().map_err(|e| err(&entry.path(), e))?;
            if kind.is_dir() {
                dirs.push(format!("{rel}/{name}"));
            } else {
                out.push(format!("{rel}/{name}"));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// True when `RainbOS/version.txt` exists and the database is version 0x75 and was written after it.
fn written_by_apple_sync(volume: &Path, db: &[u8]) -> bool {
    let modified = |rel: &str| fs::metadata(volume.join(rel)).and_then(|m| m.modified()).ok();
    itunesdb::version(db) == Ok(APPLE_SYNC_VERSION)
        && matches!((modified(DB_PATH), modified(volume::VERSION_PATH)), (Some(db), Some(rainbos)) if db > rainbos)
}

/// Compares the database on `volume` with the music files there. Only reads.
pub fn check(volume: &Path) -> Result<Check, String> {
    let (db, tracks) = read(volume)?;
    let real = sizes(volume, &tracks);
    let mut check = Check { tracks: tracks.len(), wrong: vec![], missing: vec![], unlisted: vec![], apple_sync: false };
    let mut listed = HashSet::new();
    for (t, real) in tracks.iter().zip(real) {
        if t.path.is_empty() {
            continue;
        }
        if let Some(rel) = relative(&t.path) {
            // FAT ignores case, so a file is listed whatever case the database spells it in.
            let parts: Vec<_> = rel.iter().map(|p| p.to_string_lossy()).collect();
            listed.insert(parts.join("/").to_lowercase());
        }
        match real {
            None => check.missing.push(t.path.clone()),
            Some(real) if real != u64::from(t.size) => check.wrong.push(Wrong { path: t.path.clone(), recorded: t.size, real }),
            Some(_) => {}
        }
    }
    check.unlisted = music_files(volume)?.into_iter().filter(|f| !listed.contains(&f.to_lowercase())).collect();
    check.apple_sync = written_by_apple_sync(volume, &db);
    Ok(check)
}

/// Sets each track's recorded size to its file's, after saving the database as it was under `player`'s backups in
/// `state_dir`. Writes nothing, and takes no backup, when every size already matches. A file too large for the
/// field, which FAT32 cannot hold, is left alone.
pub fn repair(volume: &Path, state_dir: &Path, player: &str) -> Result<Repaired, String> {
    let (mut db, tracks) = read(volume)?;
    let original = db.clone();
    let mut fixed = 0;
    for (t, real) in tracks.iter().zip(sizes(volume, &tracks)) {
        let Some(real) = real.and_then(|r| u32::try_from(r).ok()) else { continue };
        if real != t.size {
            db[t.size_at..t.size_at + 4].copy_from_slice(&real.to_le_bytes());
            fixed += 1;
        }
    }
    if fixed == 0 {
        return Ok(Repaired { fixed, backup: None });
    }
    let path = store::new_database_backup(state_dir, player)?;
    backup::save(&path, &original, &volume.join(DB_PATH).to_string_lossy(), None)?;
    volume::put(volume, DB_PATH, &db)?;
    Ok(Repaired { fixed, backup: Some(path) })
}
