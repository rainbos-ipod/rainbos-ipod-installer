//! A RainbOS release, as `rainbos-4g`'s `tools/release.py` writes it: a folder holding `release.json` (the format,
//! the version and the core's card), the core's patch `rainbos-core.json`, and in `extensions/` each extension's
//! container `<name>.rbx` beside its `extension.json`, saved as `<name>.json`.
//!
//! What the selection screen shows comes from those files and nothing else. Extensions marked for developers are
//! left out. Two extensions conflict when either names the other in `conflicts` or when both hook one site, which
//! the core's loader would refuse for the second to load.

use crate::model::{self, Model};
use crate::patch::Patch;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};

pub const FORMAT: u32 = 1;

const MAGIC: &[u8; 4] = b"RBX1";
const HEADER_BYTES: usize = 0x30;
const HOOK_BYTES: usize = 36;
/// The trailer after a container's image that carries its version, as `build_ext.py` writes it.
const VERSION_MAGIC: &[u8; 4] = b"RBXV";

/// An extension's version, `major.minor`, as its `extension.json` gives it and its container carries it. A container
/// built before versions has none; as an `Option`, `None` sorts before any version, so it counts as older.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Version {
    pub major: u16,
    pub minor: u16,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

impl std::str::FromStr for Version {
    type Err = String;
    fn from_str(s: &str) -> Result<Version, String> {
        let bad = || format!("{s:?} is not a version such as 1.0");
        let (major, minor) = s.split_once('.').ok_or_else(bad)?;
        let num = |n: &str| if n.bytes().all(|b| b.is_ascii_digit()) { n.parse::<u16>().map_err(|_| bad()) } else { Err(bad()) };
        Ok(Version { major: num(major)?, minor: num(minor)? })
    }
}

/// The version a container's bytes carry in their trailer, or `None` when they carry none, as a container built
/// before versions, or aren't a container at all.
pub fn container_version(b: &[u8]) -> Option<Version> {
    if b.len() < HEADER_BYTES || &b[..4] != MAGIC {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let at = (word(0x14).checked_mul(HOOK_BYTES)?)
        .checked_add(word(0x18).checked_mul(4)?)?
        .checked_add(word(0x08))?
        .checked_add(HEADER_BYTES)?;
    let trailer = b.get(at..at.checked_add(8)?)?;
    let half = |at: usize| u16::from_le_bytes([trailer[at], trailer[at + 1]]);
    (&trailer[..4] == VERSION_MAGIC).then(|| Version { major: half(4), minor: half(6) })
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Card {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MenuItem {
    pub menu: String,
    /// The label of the item it goes after.
    pub after: String,
    pub label: String,
}

/// A hook in a container: the site's name in `apple.ld` and its address in `osos`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Site {
    pub name: String,
    pub address: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Extension {
    /// The extension's name in its manifest and container, such as `album-artists`.
    pub id: String,
    /// What the person sees, such as "Album Artists".
    pub name: String,
    pub description: String,
    /// Where on the iPod the person finds it, such as "Music › Album Artists".
    pub place: String,
    pub menu_item: Option<MenuItem>,
    /// The extensions it can't be chosen with, declared either way or found by a shared hook site.
    pub conflicts: Vec<String>,
    pub sites: Vec<Site>,
    pub container: PathBuf,
    /// The version its container carries.
    pub version: Option<Version>,
}

#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    pub core: Card,
    pub core_patch: Patch,
    /// The extensions a person can choose, by name.
    pub extensions: Vec<Extension>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseError(pub String);

impl fmt::Display for ReleaseError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0)
    }
}

impl std::error::Error for ReleaseError {}

#[derive(Deserialize)]
struct RawRelease {
    format: u32,
    version: String,
    core: Card,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    display_name: String,
    description: String,
    #[serde(rename = "where")]
    place: String,
    menu_item: Option<MenuItem>,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    conflicts: Vec<String>,
    version: Option<String>,
}

fn err(path: &Path, what: impl fmt::Display) -> ReleaseError {
    ReleaseError(format!("{}: {what}", path.display()))
}

fn read_text(path: &Path) -> Result<String, ReleaseError> {
    fs::read_to_string(path).map_err(|e| err(path, e))
}

/// The container's name and hook sites, from its header, and its version.
fn container(path: &Path) -> Result<(String, Vec<Site>, Option<Version>), ReleaseError> {
    let b = fs::read(path).map_err(|e| err(path, e))?;
    parse_container(&b).ok_or_else(|| err(path, "not an extension container"))
}

/// A container's name, hook sites and version, or `None` when the bytes aren't a container.
pub(crate) fn parse_container(b: &[u8]) -> Option<(String, Vec<Site>, Option<Version>)> {
    if b.len() < HEADER_BYTES || &b[..4] != MAGIC {
        return None;
    }
    let word = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
    let text = |field: &[u8]| String::from_utf8_lossy(field.split(|&c| c == 0).next().unwrap_or_default()).into_owned();
    let hooks = word(0x14) as usize;
    if hooks > 64 || b.len() < HEADER_BYTES + hooks * HOOK_BYTES {
        return None;
    }
    let sites = (0..hooks)
        .map(|i| {
            let at = HEADER_BYTES + i * HOOK_BYTES;
            Site { name: text(&b[at..at + 24]), address: word(at + 24) }
        })
        .collect();
    Some((text(&b[0x1c..0x30]), sites, container_version(b)))
}

/// Reads the release in `dir` for `model`, refusing one whose manifest, `<firmware repository>-manifest.json` as
/// `release.py` writes it beside `release.json`, names another model. A folder without a manifest, as `release.py`
/// wrote before manifests, is taken as it is.
pub fn read_for(dir: &Path, model: &Model) -> Result<Release, ReleaseError> {
    let entries = fs::read_dir(dir).map_err(|e| err(dir, e))?;
    for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        if !path.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.ends_with("-manifest.json")) {
            continue;
        }
        #[derive(Deserialize)]
        struct Compatibility {
            target: Option<String>,
        }
        #[derive(Deserialize)]
        struct Targeted {
            compatibility: Compatibility,
        }
        let m: Targeted =
            serde_json::from_str(&read_text(&path)?).map_err(|e| err(&path, format!("not a release manifest: {e}")))?;
        let target = m.compatibility.target.as_deref().unwrap_or(model::FIRST);
        if target != model.id {
            return Err(err(
                &path,
                format!("this release is for the {}, not the {}", model::name_of(target), model.name),
            ));
        }
    }
    read(dir)
}

/// Reads the release in `dir`.
pub fn read(dir: &Path) -> Result<Release, ReleaseError> {
    let path = dir.join("release.json");
    let raw: RawRelease =
        serde_json::from_str(&read_text(&path)?).map_err(|e| err(&path, format!("not a release: {e}")))?;
    if raw.format != FORMAT {
        return Err(err(&path, format!("format {} is not the supported format {FORMAT}", raw.format)));
    }
    let path = dir.join("rainbos-core.json");
    let core_patch = Patch::from_json(&read_text(&path)?).map_err(|e| err(&path, e))?;

    let ext_dir = dir.join("extensions");
    let mut stems = BTreeMap::<String, (bool, bool)>::new();
    for entry in fs::read_dir(&ext_dir).map_err(|e| err(&ext_dir, e))? {
        let p = entry.map_err(|e| err(&ext_dir, e))?.path();
        let (Some(stem), Some(ext)) = (p.file_stem().and_then(|s| s.to_str()), p.extension().and_then(|s| s.to_str()))
        else {
            continue;
        };
        let seen = stems.entry(stem.to_string()).or_default();
        match ext {
            "json" => seen.0 = true,
            "rbx" => seen.1 = true,
            _ => {}
        }
    }

    let mut extensions = Vec::new();
    for (stem, (json, rbx)) in stems {
        let (json_path, rbx_path) = (ext_dir.join(format!("{stem}.json")), ext_dir.join(format!("{stem}.rbx")));
        match (json, rbx) {
            (true, true) => {}
            (false, true) => return Err(err(&rbx_path, format!("has no {stem}.json beside it"))),
            (true, false) => return Err(err(&json_path, format!("has no {stem}.rbx beside it"))),
            (false, false) => continue,
        }
        let m: Manifest = serde_json::from_str(&read_text(&json_path)?)
            .map_err(|e| err(&json_path, format!("not an extension.json the installer can show: {e}")))?;
        let (name, sites, version) = container(&rbx_path)?;
        if name != m.name || name != stem {
            return Err(err(&rbx_path, format!("holds the extension {name:?}, not {stem:?}")));
        }
        let declared = m.version.as_deref().map(str::parse::<Version>).transpose().map_err(|e| err(&json_path, e))?;
        if declared != version {
            let show = |v: Option<Version>| v.map_or("no version".to_string(), |v| format!("version {v}"));
            return Err(err(&rbx_path, format!("holds {}, but {stem}.json gives {}", show(version), show(declared))));
        }
        if m.developer {
            continue;
        }
        extensions.push((
            Extension {
                id: m.name,
                name: m.display_name,
                description: m.description,
                place: m.place,
                menu_item: m.menu_item,
                conflicts: Vec::new(),
                sites,
                container: rbx_path,
                version,
            },
            m.conflicts,
        ));
    }

    Ok(Release { version: raw.version, core: raw.core, core_patch, extensions: with_conflicts(extensions) })
}

/// The extensions with their conflicts filled in: each declared one, either way, and each pair that hooks one site.
pub(crate) fn with_conflicts(extensions: Vec<(Extension, Vec<String>)>) -> Vec<Extension> {
    let mut conflicts = vec![Vec::<String>::new(); extensions.len()];
    for (i, (a, declared_a)) in extensions.iter().enumerate() {
        for (b, declared_b) in &extensions[i + 1..] {
            let declared = declared_a.contains(&b.id) || declared_b.contains(&a.id);
            let shared = a.sites.iter().any(|s| b.sites.iter().any(|t| t.address == s.address));
            if declared || shared {
                conflicts[i].push(b.id.clone());
                let j = extensions.iter().position(|(e, _)| e.id == b.id).unwrap();
                conflicts[j].push(a.id.clone());
            }
        }
    }
    extensions
        .into_iter()
        .zip(conflicts)
        .map(|((mut e, _), mut c)| {
            c.sort();
            e.conflicts = c;
            e
        })
        .collect()
}
