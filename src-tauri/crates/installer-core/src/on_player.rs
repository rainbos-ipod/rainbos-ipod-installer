//! What RainbOS left on a player's music volume, as an update reads it: the extensions installed, the ones the
//! releases offered, and what the player wrote at its last start. The core's loader writes `RainbOS/load.txt`, with
//! a line for each extension it refused, and `RainbOS/heap.txt`, with each loaded extension's memory (the core's
//! README, The load log and The report). Crash reports are `RainbOS/crash.txt` and its rotated copies
//! `RainbOS/crash1.txt` through `RainbOS/crash4.txt`.

use crate::volume;
use player_volume::Volume;
use serde::Serialize;
use std::collections::BTreeMap;

pub const LOAD_PATH: &str = "RainbOS/load.txt";
pub const HEAP_PATH: &str = "RainbOS/heap.txt";
/// The crash report files the core writes, newest first (`crash.c`: `CRASH_STEM` and `KEPT_CRASHES`).
pub const CRASH_FILES: &[&str] = &["crash.txt", "crash1.txt", "crash2.txt", "crash3.txt", "crash4.txt"];
/// The most crash reports shown, newest first.
const CRASHES_SHOWN: usize = 3;

/// The seam's `OnPlayer`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct OnPlayer {
    pub extensions: Vec<String>,
    /// Each installed extension's version, as its file carries it, or `None` for one built before versions.
    pub versions: BTreeMap<String, Option<String>>,
    pub offered: Vec<String>,
    pub notes: Vec<Note>,
    pub crashes: Vec<Crash>,
}

/// What the player wrote about one extension file at its last start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Note {
    /// The extension, or `None` when its file's name, a FAT short name, doesn't say which.
    pub id: Option<String>,
    /// The file as the player listed it, such as `ALBUM-~1.RBX`.
    pub file: String,
    /// Why the loader left it out, as it wrote it, such as `taken: about_version at 0x766c4 is taken by HELLO.RBX`.
    pub refused: Option<String>,
    pub memory: Option<Memory>,
}

/// An extension's memory: the loader's block, holding its code, data and hooks, and the most heap it held.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Memory {
    pub block: u64,
    pub heap_most: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Crash {
    /// The report's file name.
    pub name: String,
    /// Its first line that says something.
    pub summary: String,
}

/// Reads everything above from `volume`. Only listing `RainbOS/ext` can fail; the logs are optional.
pub fn read<V: Volume + ?Sized>(volume: &V) -> Result<OnPlayer, String> {
    let extensions = volume::extensions(volume)?;
    let text = |rel: &str| volume.read(rel).ok().and_then(|b| String::from_utf8(b).ok()).unwrap_or_default();
    let versions = volume::versions(volume)?.into_iter().map(|(id, v)| (id, v.map(|v| v.to_string()))).collect();
    Ok(OnPlayer {
        versions,
        notes: notes(&text(LOAD_PATH), &text(HEAP_PATH), &extensions),
        offered: volume::offered(volume),
        crashes: crashes(volume),
        extensions,
    })
}

/// The notes from a load log and a heap report: a refusal for each `refuse` or `skip` line, and the memory of each
/// `ext` line with the last sample's heap figures. `installed` names the extensions a file may be.
pub fn notes(load: &str, heap: &str, installed: &[String]) -> Vec<Note> {
    let mut out: Vec<Note> = Vec::new();
    let last_sample = heap.lines().rev().find(|l| l.starts_with("event="));
    for line in heap.lines() {
        let Some((file, rest)) = line.strip_prefix("ext ").and_then(|l| l.split_once(": ")) else { continue };
        let Some(id) = field(rest, "id") else { continue };
        let block = field(rest, "block").and_then(|b| b.parse().ok()).unwrap_or(0);
        let most = last_sample
            .and_then(|s| field(s, &format!("ext.{id}")))
            .and_then(|v| v.split_once('/'))
            .and_then(|(_, most)| most.parse().ok())
            .unwrap_or(0);
        out.push(Note { id: Some(id.into()), file: file.into(), refused: None, memory: Some(Memory { block, heap_most: most }) });
    }
    for line in load.lines() {
        let Some(rest) = line.strip_prefix("refuse ").or_else(|| line.strip_prefix("skip ")) else { continue };
        let Some((file, why)) = rest.split_once(": ") else { continue };
        let loaded: Vec<&str> = out.iter().filter_map(|n| n.id.as_deref()).collect();
        let id = which(file, installed, &loaded);
        out.push(Note { id, file: file.into(), refused: Some(why.trim().into()), memory: None });
    }
    out
}

/// A `name=value` field of a report line.
fn field<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    line.split_whitespace().find_map(|w| w.strip_prefix(name)?.strip_prefix('='))
}

/// The installed extension a listed file name is: its long name, in any case, or a short name such as
/// `ALBUM-~1.RBX` when exactly one installed extension that didn't load starts that way.
fn which(file: &str, installed: &[String], loaded: &[&str]) -> Option<String> {
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if let Some(id) = installed.iter().find(|id| id.eq_ignore_ascii_case(stem)) {
        return Some(id.clone());
    }
    let (prefix, _) = stem.split_once('~')?;
    let mut fits = installed.iter().filter(|id| {
        !loaded.contains(&id.as_str()) && id.to_ascii_uppercase().replace('.', "").starts_with(&prefix.to_ascii_uppercase())
    });
    match (fits.next(), fits.next()) {
        (Some(id), None) => Some(id.clone()),
        _ => None,
    }
}

/// The newest non-empty crash reports (`RainbOS/crash.txt`, then `crash1.txt`..`crash4.txt`).
fn crashes<V: Volume + ?Sized>(volume: &V) -> Vec<Crash> {
    let mut out = Vec::new();
    for &name in CRASH_FILES {
        if out.len() == CRASHES_SHOWN {
            break;
        }
        let Ok(bytes) = volume.read(&format!("RainbOS/{name}")) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let Some(summary) = text.lines().map(str::trim).find(|l| !l.is_empty()) else { continue };
        out.push(Crash { name: name.into(), summary: summary.into() });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::Path;

    fn ids(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    const LOAD: &str = "RainbOS 4G loader, API 1.5\n\
        load ALBUM-~1.RBX: API 1.5, 2 hooks, 5740 bytes at 0x11f2bbf8\n\
        refuse GAPLESS.RBX: memory: 21716 bytes asked for, 4096 free\n\
        refuse ALBUM-~2.RBX: damaged: the file is shorter than its header says, 488 bytes\n\
        refuse OTHER.RBX: taken: about_version at 0x766c4 is taken by HELLO.RBX\n\
        skip CROSSF~1.RBX: crashed: data abort at 0x11f30000\n";

    const HEAP: &str = "RainbOS 4G core heap report, format 3\n\
        core: image=28216 bss=67944 at=0x356f20 where=static\n\
        ext ALBUM-~1.RBX: id=album-artists image=5340 bss=88 trampolines=312 block=5740 at=0x11f2bbf8 where=cache\n\
        event=boot ms=134 rainbos_heap=5740 core_heap=0/440 ext.album-artists=0/0\n\
        event=tick ms=30600 rainbos_heap=18048 core_heap=0/36864 ext.album-artists=12308/13448\n";

    #[test]
    fn reads_each_extensions_memory_and_why_others_did_not_load() {
        let installed = ids(&["album-art", "album-artists", "crossfeed", "gapless"]);
        let notes = notes(LOAD, HEAP, &installed);
        let short = |n: &Note| (n.id.clone(), n.file.clone(), n.refused.clone(), n.memory);
        assert_eq!(
            notes.iter().map(short).collect::<Vec<_>>(),
            vec![
                (Some("album-artists".into()), "ALBUM-~1.RBX".into(), None, Some(Memory { block: 5740, heap_most: 13448 })),
                (Some("gapless".into()), "GAPLESS.RBX".into(), Some("memory: 21716 bytes asked for, 4096 free".into()), None),
                // Album Artists loaded, so the other short name starting ALBUM- is Album Art.
                (Some("album-art".into()), "ALBUM-~2.RBX".into(), Some("damaged: the file is shorter than its header says, 488 bytes".into()), None),
                (None, "OTHER.RBX".into(), Some("taken: about_version at 0x766c4 is taken by HELLO.RBX".into()), None),
                (Some("crossfeed".into()), "CROSSF~1.RBX".into(), Some("crashed: data abort at 0x11f30000".into()), None),
            ]
        );
    }

    #[test]
    fn leaves_a_short_name_unnamed_when_two_extensions_could_be_it() {
        let notes = notes("refuse ALBUM-~1.RBX: api: built for API 1.6, the core has 1.5\n", "", &ids(&["album-art", "album-artists"]));
        assert_eq!((notes[0].id.as_deref(), notes[0].file.as_str()), (None, "ALBUM-~1.RBX"));
    }

    #[test]
    fn reads_the_extensions_the_offer_and_the_newest_crash_reports_from_a_volume() {
        let v = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-on-player");
        let _ = fs::remove_dir_all(&v);
        fs::create_dir_all(v.join("RainbOS/ext")).unwrap();
        for f in ["album-artists.rbx", "._album-artists.rbx", "gapless.rbx.tmp"] {
            fs::write(v.join("RainbOS/ext").join(f), b"").unwrap();
        }
        fs::write(v.join(volume::OFFERED_PATH), "album-artists\ngapless\n").unwrap();
        fs::write(v.join(LOAD_PATH), "refuse GAPLESS.RBX: api: built for API 1.6, the core has 1.5\n").unwrap();
        for (n, name) in ["crash.txt", "crash1.txt", "crash2.txt", "crash3.txt"].iter().enumerate() {
            fs::write(v.join("RainbOS").join(name), format!("\nRainbOS crash {n}: data abort in gapless\nr0=0\n")).unwrap();
        }

        let read = read(&v).unwrap();
        assert_eq!(read.extensions, ids(&["album-artists"]));
        assert_eq!(read.versions, BTreeMap::from([("album-artists".to_string(), None)]));
        assert_eq!(read.offered, ids(&["album-artists", "gapless"]));
        assert_eq!(read.notes.len(), 1);
        assert_eq!(read.notes[0].id, None, "gapless isn't installed");
        assert_eq!(
            read.crashes.iter().map(|c| (c.name.as_str(), c.summary.as_str())).collect::<Vec<_>>(),
            [
                ("crash.txt", "RainbOS crash 0: data abort in gapless"),
                ("crash1.txt", "RainbOS crash 1: data abort in gapless"),
                ("crash2.txt", "RainbOS crash 2: data abort in gapless"),
            ]
        );
    }

    #[test]
    fn skips_empty_crash_files_and_handles_missing_ones() {
        let v = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-on-player-empty-crash");
        let _ = fs::remove_dir_all(&v);
        fs::create_dir_all(v.join("RainbOS/ext")).unwrap();

        // Missing crash files produce no crashes.
        assert!(read(&v).unwrap().crashes.is_empty());

        // An empty crash.txt is skipped; crash1.txt still shows up.
        fs::write(v.join("RainbOS/crash.txt"), b"").unwrap();
        fs::write(v.join("RainbOS/crash1.txt"), "RainbOS 4G crash report, format 1\nfault: data abort\n").unwrap();
        let found = read(&v).unwrap().crashes;
        assert_eq!(
            found.iter().map(|c| (c.name.as_str(), c.summary.as_str())).collect::<Vec<_>>(),
            [("crash1.txt", "RainbOS 4G crash report, format 1")]
        );
    }
}
