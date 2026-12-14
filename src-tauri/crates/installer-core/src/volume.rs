//! RainbOS's files on the player's data volume. Everything RainbOS keeps there is under `RainbOS/`: the extensions
//! in `RainbOS/ext/`, which the core's loader loads at start, the album art, and the version installed.
//!
//! Each file is written under a temporary name, its real name with `.tmp` added, and renamed into place once it is
//! whole, so a pulled cable never leaves half a file under its real name. The loader loads only names ending in
//! `.rbx`, so it never loads a temporary file. The next install deletes any left behind.

use crate::release::{container_version, Version};
use player_volume::Volume;
use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;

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

fn err<V: Volume + ?Sized>(volume: &V, rel: &str, e: impl std::fmt::Display) -> String {
    format!("{}: {e}", volume.show(rel))
}

/// Writes `bytes` to `rel` on `volume` through a temporary name and a rename.
pub fn put<V: Volume + ?Sized>(volume: &V, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let (dir, _) = rel.rsplit_once('/').expect("a file under RainbOS has a folder");
    folder(volume, dir)?;
    let tmp = format!("{rel}{TEMP_SUFFIX}");
    volume.write(&tmp, bytes).map_err(|e| err(volume, &tmp, e))?;
    volume.rename(&tmp, rel).map_err(|e| err(volume, rel, e))
}

/// Makes the folder `rel` on `volume`, and those above it, if it isn't there.
pub fn folder<V: Volume + ?Sized>(volume: &V, rel: &str) -> Result<(), String> {
    volume.create_dir_all(rel).map_err(|e| err(volume, rel, e))
}

/// The names in the folder `rel`, or none when it isn't there.
fn list<V: Volume + ?Sized>(volume: &V, rel: &str) -> Result<Vec<player_volume::Entry>, String> {
    match volume.list(rel) {
        Ok(entries) => Ok(entries),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(err(volume, rel, e)),
    }
}

/// Deletes the temporary files an earlier install left anywhere under `RainbOS/`, and returns them, relative to the
/// volume.
pub fn sweep<V: Volume + ?Sized>(volume: &V) -> Result<Vec<String>, String> {
    let mut removed = Vec::new();
    let mut dirs = vec![ROOT.to_string()];
    while let Some(dir) = dirs.pop() {
        for entry in list(volume, &dir)? {
            let rel = format!("{dir}/{}", entry.name);
            if entry.dir {
                dirs.push(rel);
            } else if entry.name.ends_with(TEMP_SUFFIX) {
                volume.remove_file(&rel).map_err(|e| err(volume, &rel, e))?;
                removed.push(rel);
            }
        }
    }
    removed.sort();
    Ok(removed)
}

/// Deletes the `RainbOS/` folder and everything in it, settings included, and nothing else on the volume.
pub fn remove_all<V: Volume + ?Sized>(volume: &V) -> Result<(), String> {
    match volume.remove_dir_all(ROOT) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(err(volume, ROOT, e)),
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
pub fn set_extensions<V: Volume + ?Sized>(volume: &V, wanted: &[(&str, &Path)], again: &[String]) -> Result<Vec<String>, String> {
    let mut copied = Vec::new();
    for (id, container) in wanted {
        let bytes = fs::read(container).map_err(|e| format!("{}: {e}", container.display()))?;
        let rel = format!("{EXT_DIR}/{id}.rbx");
        let there = volume.read(&rel).ok();
        let stale = there.is_none_or(|t| container_version(&t) < container_version(&bytes));
        if stale || again.iter().any(|a| a == id) {
            put(volume, &rel, &bytes)?;
            copied.push(id.to_string());
        }
    }
    let mut entries = list(volume, EXT_DIR)?;
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    for entry in entries.iter().filter(|e| !e.dir) {
        let Some(id) = extension_id(&entry.name) else { continue };
        if !wanted.iter().any(|(w, _)| *w == id) {
            let rel = format!("{EXT_DIR}/{}", entry.name);
            volume.remove_file(&rel).map_err(|e| err(volume, &rel, e))?;
        }
    }
    Ok(copied)
}

/// The version of each extension in `RainbOS/ext`, as its file carries it: `None` for a file built before versions.
pub fn versions<V: Volume + ?Sized>(volume: &V) -> Result<BTreeMap<String, Option<Version>>, String> {
    let version = |id: &str| volume.read(&format!("{EXT_DIR}/{id}.rbx")).ok().and_then(|b| container_version(&b));
    Ok(extensions(volume)?.into_iter().map(|id| {
        let v = version(&id);
        (id, v)
    }).collect())
}

/// The RainbOS version recorded on `volume`, if any.
pub fn version<V: Volume + ?Sized>(volume: &V) -> Option<String> {
    let text = String::from_utf8(volume.read(VERSION_PATH).ok()?).ok()?;
    Some(text.trim().to_string()).filter(|v| !v.is_empty())
}

/// The extensions in `RainbOS/ext`, by id, as the loader would find them, sorted.
pub fn extensions<V: Volume + ?Sized>(volume: &V) -> Result<Vec<String>, String> {
    let mut ids = Vec::new();
    for entry in list(volume, EXT_DIR)? {
        // macOS's `._` files beside each copy are not extensions, though the loader would try them.
        if let Some(id) = Some(entry.name.as_str()).filter(|n| !n.starts_with("._")).and_then(extension_id) {
            ids.push(id.to_string());
        }
    }
    ids.sort();
    Ok(ids)
}

/// The extensions offered at earlier installs, in the order first offered; empty when none was recorded.
pub fn offered<V: Volume + ?Sized>(volume: &V) -> Vec<String> {
    let text = volume.read(OFFERED_PATH).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(String::from).collect()
}
