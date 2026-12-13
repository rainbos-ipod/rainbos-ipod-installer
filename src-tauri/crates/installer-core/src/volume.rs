//! RainbOS's files on the player's data volume. Everything RainbOS keeps there is under `RainbOS/`: the extensions
//! in `RainbOS/ext/`, which the core's loader loads at start, the album art, and the version installed.
//!
//! Each file is written under a temporary name, its real name with `.tmp` added, and renamed into place once it is
//! whole, so a pulled cable never leaves half a file under its real name. The loader loads only names ending in
//! `.rbx`, so it never loads a temporary file. The next install deletes any left behind.

use crate::release::{container_version, Version};
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const ROOT: &str = "RainbOS";
pub const EXT_DIR: &str = "RainbOS/ext";
/// Album Art's folder. The player's Album Art lists it to learn whether `covers.bin` is there, and on HFS+, unlike FAT,
/// a folder that isn't there won't list, so Album Art can't make `covers.bin` from nothing. Every install makes it.
pub const ART_DIR: &str = "RainbOS/art";
/// The release version last installed, one line.
pub const VERSION_PATH: &str = "RainbOS/version.txt";
/// Every extension a release offered at an install, one id a line, so an update can tell an extension new in its
/// release, which it ticks, from one the person removed, which it leaves off.
pub const OFFERED_PATH: &str = "RainbOS/offered.txt";
pub const TEMP_SUFFIX: &str = ".tmp";

fn err(path: &Path, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", path.display())
}

/// Writes `bytes` to `rel` on `volume` through a temporary name and a rename.
pub fn put(volume: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let path = volume.join(rel);
    let dir = path.parent().expect("a file under RainbOS has a folder");
    fs::create_dir_all(dir).map_err(|e| err(dir, e))?;
    let mut tmp = path.clone().into_os_string();
    tmp.push(TEMP_SUFFIX);
    let tmp = PathBuf::from(tmp);
    let mut f = fs::File::create(&tmp).map_err(|e| err(&tmp, e))?;
    f.write_all(bytes).and_then(|_| f.sync_all()).map_err(|e| err(&tmp, e))?;
    drop(f);
    fs::rename(&tmp, &path).map_err(|e| err(&path, e))
}

/// Makes the folder `rel` on `volume`, and those above it, if it isn't there.
pub fn folder(volume: &Path, rel: &str) -> Result<(), String> {
    let dir = volume.join(rel);
    fs::create_dir_all(&dir).map_err(|e| err(&dir, e))
}

/// Deletes the temporary files an earlier install left anywhere under `RainbOS/`, and returns them.
pub fn sweep(volume: &Path) -> Result<Vec<PathBuf>, String> {
    let mut removed = Vec::new();
    let mut dirs = vec![volume.join(ROOT)];
    while let Some(dir) = dirs.pop() {
        let entries = match fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(err(&dir, e)),
        };
        for entry in entries {
            let entry = entry.map_err(|e| err(&dir, e))?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| err(&path, e))?;
            if kind.is_dir() {
                dirs.push(path);
            } else if path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with(TEMP_SUFFIX)) {
                fs::remove_file(&path).map_err(|e| err(&path, e))?;
                removed.push(path);
            }
        }
    }
    removed.sort();
    Ok(removed)
}

/// Deletes the `RainbOS/` folder and everything in it, settings included, and nothing else on the volume.
pub fn remove_all(volume: &Path) -> Result<(), String> {
    let root = volume.join(ROOT);
    match fs::remove_dir_all(&root) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(err(&root, e)),
        _ => Ok(()),
    }
}

/// An extension's file name in `RainbOS/ext`, as the loader matches it: a name ending in `.rbx`, in any case.
fn extension_id(name: &str) -> Option<&str> {
    let n = name.len().checked_sub(4)?;
    let (stem, ext) = (name.get(..n)?, name.get(n..)?);
    (ext.eq_ignore_ascii_case(".rbx") && !stem.is_empty()).then_some(stem)
}

/// Makes `RainbOS/ext` hold exactly `wanted`, each extension's id and its container, and returns the ids it
/// copied. It copies an extension in as `<id>.rbx` when the volume lacks it, when the volume's has an older version
/// than the container (no version is older than any), or when `again` names it, as when the person chose the
/// release's over a newer test build. Any other is left as it is, dates and all. Then it deletes any other extension
/// there.
pub fn set_extensions(volume: &Path, wanted: &[(&str, &Path)], again: &[String]) -> Result<Vec<String>, String> {
    let mut copied = Vec::new();
    for (id, container) in wanted {
        let bytes = fs::read(container).map_err(|e| err(container, e))?;
        let rel = format!("{EXT_DIR}/{id}.rbx");
        let there = fs::read(volume.join(&rel)).ok();
        let stale = there.is_none_or(|t| container_version(&t) < container_version(&bytes));
        if stale || again.iter().any(|a| a == id) {
            put(volume, &rel, &bytes)?;
            copied.push(id.to_string());
        }
    }
    let dir = volume.join(EXT_DIR);
    let mut entries: Vec<_> = match fs::read_dir(&dir) {
        Ok(e) => e.collect::<Result<_, _>>().map_err(|e| err(&dir, e))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(err(&dir, e)),
    };
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let name = entry.file_name();
        let Some(id) = name.to_str().and_then(extension_id) else { continue };
        if !wanted.iter().any(|(w, _)| *w == id) {
            fs::remove_file(entry.path()).map_err(|e| err(&entry.path(), e))?;
        }
    }
    Ok(copied)
}

/// The version of each extension in `RainbOS/ext`, as its file carries it: `None` for a file built before versions.
pub fn versions(volume: &Path) -> Result<BTreeMap<String, Option<Version>>, String> {
    let dir = volume.join(EXT_DIR);
    let version = |id: &str| fs::read(dir.join(format!("{id}.rbx"))).ok().and_then(|b| container_version(&b));
    Ok(extensions(volume)?.into_iter().map(|id| {
        let v = version(&id);
        (id, v)
    }).collect())
}

/// The RainbOS version recorded on `volume`, if any.
pub fn version(volume: &Path) -> Option<String> {
    let text = fs::read_to_string(volume.join(VERSION_PATH)).ok()?;
    Some(text.trim().to_string()).filter(|v| !v.is_empty())
}

/// The extensions in `RainbOS/ext`, by id, as the loader would find them, sorted.
pub fn extensions(volume: &Path) -> Result<Vec<String>, String> {
    let dir = volume.join(EXT_DIR);
    let entries = match fs::read_dir(&dir) {
        Ok(e) => e,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(err(&dir, e)),
    };
    let mut ids = Vec::new();
    for entry in entries {
        let name = entry.map_err(|e| err(&dir, e))?.file_name();
        // macOS's `._` files beside each copy are not extensions, though the loader would try them.
        if let Some(id) = name.to_str().filter(|n| !n.starts_with("._")).and_then(extension_id) {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

/// The extensions offered at earlier installs, in the order first offered; empty when none was recorded.
pub fn offered(volume: &Path) -> Vec<String> {
    let text = fs::read_to_string(volume.join(OFFERED_PATH)).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}
