//! Getting a release from GitHub, as decided in ticket 0130: the newest firmware release from the GitHub Releases of
//! the attached model's firmware repository (`rainbos-4g` for the 4G mono, ticket 0183), and the extensions from
//! `rainbos-extensions`' catalog. `rainbos-4g`'s `docs/release-manifest.md` and
//! `rainbos-extensions`' `catalog/README.md` describe both.
//!
//! The release's manifest says which app it needs, the extension API its core provides and each file's size and
//! SHA-256; the catalog lists each extension with the models it is for and, for each model, its container's link,
//! size and SHA-256 and the API it needs. Only the extensions that list the attached player's model, have a file for
//! it, and need an API the core supports are offered; an entry without a readable `models` is never offered. Every
//! file is checked before any is kept, so a refusal leaves nothing behind. Kept files are named by their SHA-256 in the cache folder and checked again when used, so a
//! second look downloads nothing it already has. The manifest and the catalog are asked for every time, since they
//! say what is newest.

use crate::model::{self, Model};
use crate::patch::Patch;
use crate::release::{self, Card, Extension, MenuItem, Release, ReleaseError, Version};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The GitHub organisation that holds the repositories; `RAINBOS_GITHUB_OWNER` overrides it.
pub const OWNER: &str = "rainbos-ipod";
pub const EXTENSIONS_REPOSITORY: &str = "rainbos-extensions";
const SCHEMA: u32 = 1;
const CATALOG_FORMAT: u32 = 1;
const CORE_FORMAT: &str = "rainbos-core-patch-v1";
/// The model whose container an entry's own `min_api`, `url`, `sha256` and `size` describe, as they did before entries
/// listed each model's file in `files`, so apps from before `files` still read them.
const FOUR_G_MONO: &str = model::FIRST;
/// The most any one download may be. The core's patch is about 90 KB and a container a few.
const MOST_BYTES: u64 = 16 << 20;

/// Where releases come from: GitHub's API, the host that serves raw files from a branch, and the account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub api: String,
    pub raw: String,
    pub owner: String,
}

impl Source {
    pub fn github() -> Source {
        let owner = std::env::var("RAINBOS_GITHUB_OWNER").ok().filter(|o| !o.is_empty()).unwrap_or_else(|| OWNER.into());
        Source { api: "https://api.github.com".into(), raw: "https://raw.githubusercontent.com".into(), owner }
    }

    /// The newest release of the owner's `repository`, a model's firmware repository.
    fn latest(&self, repository: &str) -> String {
        format!("{}/repos/{}/{repository}/releases/latest", self.api, self.owner)
    }

    fn catalog(&self) -> String {
        format!("{}/{}/{EXTENSIONS_REPOSITORY}/catalog/catalog.json", self.raw, self.owner)
    }
}

#[derive(Deserialize)]
struct Latest {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

#[derive(Deserialize)]
struct Schema {
    schema: u32,
}

#[derive(Deserialize)]
struct Manifest {
    version: String,
    minimum_installer_version: String,
    api: String,
    compatibility: Compatibility,
    core: Card,
    components: Components,
}

#[derive(Deserialize)]
struct Compatibility {
    /// The model id the release is for. Every release before ids were checked names `ipod-4g-mono`; one without a
    /// target counts as the 4G mono's.
    target: Option<String>,
    apple_firmware_sha256: String,
}

#[derive(Deserialize)]
struct Components {
    core: Component,
}

#[derive(Deserialize)]
struct Component {
    format: String,
    files: HashMap<String, Listed>,
}

#[derive(Deserialize)]
struct Listed {
    name: String,
    size: u64,
    sha256: String,
}

#[derive(Deserialize)]
struct Format {
    format: u32,
}

#[derive(Deserialize)]
struct Catalog {
    repository: String,
    /// The entries for the 4G mono, and maybe other models too.
    extensions: Vec<Entry>,
    /// The entries not for the 4G mono. Apps from before `files` never read this, since they offer every entry in
    /// `extensions` to the 4G mono.
    #[serde(default)]
    other_extensions: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    id: String,
    name: String,
    description: String,
    #[serde(rename = "where")]
    place: String,
    version: String,
    /// The model ids it is for; None when the entry has none or they can't be read, and then it is never offered.
    /// Apps from before the field ignore it, and every entry then was for the 4G mono.
    #[serde(default, deserialize_with = "readable_models")]
    models: Option<Vec<String>>,
    /// The 4G mono's container, the fields apps from before `files` read; entries in `other_extensions` have none.
    min_api: Option<String>,
    url: Option<String>,
    sha256: Option<String>,
    size: Option<u64>,
    /// Each model's container, by model id; None when the entry has none or they can't be read.
    #[serde(default, deserialize_with = "readable_files")]
    files: Option<HashMap<String, File>>,
    menu_item: Option<MenuItem>,
    #[serde(default)]
    developer: bool,
    #[serde(default)]
    conflicts: Vec<String>,
}

/// One model's container: the API it needs, where to get it, its SHA-256 and its size.
#[derive(Deserialize, Clone)]
struct File {
    min_api: String,
    url: String,
    sha256: String,
    size: u64,
}

impl Entry {
    /// The container for the model: its file in `files`, or for the 4G mono, when the entry has no `files`, the
    /// entry's own fields, as catalogs from before `files` give it.
    fn file(&self, model: &str) -> Option<File> {
        match &self.files {
            Some(files) => files.get(model).cloned(),
            None if model == FOUR_G_MONO => self.own_file(),
            None => None,
        }
    }

    fn own_file(&self) -> Option<File> {
        Some(File {
            min_api: self.min_api.clone()?,
            url: self.url.clone()?,
            sha256: self.sha256.clone()?,
            size: self.size?,
        })
    }

    /// Every container the entry lists, for the checks every one must pass.
    fn every_file(&self) -> impl Iterator<Item = File> + '_ {
        self.own_file().into_iter().chain(self.files.iter().flat_map(|f| f.values().cloned()))
    }
}

/// The entry's files by model id, or None when they aren't an object of files, so one bad entry doesn't spoil the
/// catalog.
fn readable_files<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<HashMap<String, File>>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

/// The entry's model ids, or None when they aren't a list of strings, so one bad entry doesn't spoil the catalog.
fn readable_models<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Vec<String>>, D::Error> {
    Ok(serde_json::from_value(serde_json::Value::deserialize(d)?).ok())
}

fn problem(what: impl Into<String>) -> ReleaseError {
    ReleaseError(what.into())
}

fn sha256_hex(b: &[u8]) -> String {
    Sha256::digest(b).iter().map(|x| format!("{x:02x}")).collect()
}

fn is_sha256(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// An app or release version, `X.Y.Z`, as numbers.
fn semver(s: &str) -> Option<(u32, u32, u32)> {
    let mut parts = s.split('.').map(|p| if !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None });
    let v = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(v)
}

/// Whether the app's version, which may carry a prerelease suffix such as `-beta.1`, is `needed` or newer. A
/// prerelease comes before its own version, so 0.6.0-beta.1 is newer than 0.5.9 but older than 0.6.0.
fn app_is_at_least(app_version: &str, needed: (u32, u32, u32)) -> bool {
    let (number, prerelease) = match app_version.split_once('-') {
        Some((n, _)) => (n, true),
        None => (app_version, false),
    };
    match semver(number) {
        Some(app) => app > needed || (app == needed && !prerelease),
        None => false,
    }
}
/// An extension id: lower-case words joined by hyphens, at most 19 characters. It names the file on the player.
fn is_id(s: &str) -> bool {
    (1..=19).contains(&s.len())
        && !s.starts_with('-')
        && s.bytes().all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
}

enum Got {
    Body(Vec<u8>),
    Status(u16),
}

struct Net {
    agent: ureq::Agent,
}

#[cfg(target_os = "macos")]
const OFFLINE: &str = "This Mac couldn't reach GitHub to get RainbOS. Check that it's online, then try again.";
#[cfg(not(target_os = "macos"))]
const OFFLINE: &str = "This computer couldn't reach GitHub to get RainbOS. Check that it's online, then try again.";

impl Net {
    fn new() -> Net {
        let agent = ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(15))
            .timeout(Duration::from_secs(120))
            .user_agent(concat!("rainbos-ipod-installer/", env!("CARGO_PKG_VERSION")))
            .build();
        Net { agent }
    }

    fn get(&self, url: &str, accept: &str) -> Result<Got, ReleaseError> {
        let response = match self.agent.get(url).set("Accept", accept).call() {
            Ok(r) => r,
            Err(ureq::Error::Status(code, _)) => return Ok(Got::Status(code)),
            Err(ureq::Error::Transport(_)) => return Err(problem(OFFLINE)),
        };
        let mut body = Vec::new();
        response.into_reader().take(MOST_BYTES + 1).read_to_end(&mut body).map_err(|_| problem(OFFLINE))?;
        if body.len() as u64 > MOST_BYTES {
            return Err(problem(format!("{url} is larger than any file RainbOS needs, so it was not used.")));
        }
        Ok(Got::Body(body))
    }

    /// The body, or a refusal naming `what` when GitHub answers with an error.
    fn body(&self, url: &str, accept: &str, what: &str) -> Result<Vec<u8>, ReleaseError> {
        match self.get(url, accept)? {
            Got::Body(b) => Ok(b),
            Got::Status(code) => Err(refused(code, what)),
        }
    }
}

/// What to say when GitHub answers `code` to a request for `what`.
fn refused(code: u16, what: &str) -> ReleaseError {
    match code {
        403 | 429 => problem(format!(
            "GitHub turned away the request for {what}, as it does when asked too often. Try again in an hour."
        )),
        _ => problem(format!("GitHub answered {code} when asked for {what}. Try again later.")),
    }
}

/// A file a manifest or the catalog lists: where to get it, its name, size and SHA-256, the extension it is kept
/// under, and what listed it, for a refusal.
struct Wanted<'a> {
    url: &'a str,
    name: &'a str,
    size: u64,
    sha256: &'a str,
    ext: &'a str,
    lister: &'a str,
}

/// A file to keep: where the cache has or will have it, and its bytes when it was just downloaded.
struct Kept {
    path: PathBuf,
    fresh: Option<Vec<u8>>,
}

/// The file `w` describes, from the cache when it is there and still checks, or else downloaded and checked.
fn checked(net: &Net, cache: &Path, w: &Wanted) -> Result<(Vec<u8>, Kept), ReleaseError> {
    let Wanted { url, name, size, sha256, ext, lister } = *w;
    let path = cache.join(format!("{sha256}.{ext}"));
    if let Ok(b) = fs::read(&path) {
        if b.len() as u64 == size && sha256_hex(&b) == sha256 {
            return Ok((b, Kept { path, fresh: None }));
        }
    }
    let b = net.body(url, "application/octet-stream", name)?;
    if b.len() as u64 != size {
        return Err(problem(format!(
            "{name} from GitHub is {} bytes, not the {size} bytes {lister} lists, so nothing was kept. Try again later.",
            b.len()
        )));
    }
    if sha256_hex(&b) != sha256 {
        return Err(problem(format!(
            "{name} from GitHub isn't the file {lister} lists: its SHA-256 differs, so nothing was kept. Try again later."
        )));
    }
    Ok((b.clone(), Kept { path, fresh: Some(b) }))
}

/// The newest release of `model`'s firmware repository on `source` and the extensions for `model` that its core
/// supports, every file checked and kept in `cache`.
/// Refuses a release that needs an app newer than `app_version`, whose manifest names another model, or that was built
/// for other Apple software than `model`'s, without downloading its files.
pub fn release(source: &Source, cache: &Path, app_version: &str, model: &Model) -> Result<Release, ReleaseError> {
    let net = Net::new();
    let repository = format!("github.com/{}/{}", source.owner, model.firmware_repository);
    let manifest_name = model.manifest();
    let manifest_name = manifest_name.as_str();
    let latest = match net.get(&source.latest(&model.firmware_repository), "application/vnd.github+json")? {
        Got::Body(b) => b,
        Got::Status(404) => return Err(problem(format!("There's no RainbOS release at {repository} yet."))),
        Got::Status(code) => return Err(refused(code, "the newest RainbOS release")),
    };
    let latest: Latest = serde_json::from_slice(&latest)
        .map_err(|e| problem(format!("GitHub's answer about the newest RainbOS release can't be read: {e}.")))?;
    let tag = &latest.tag_name;
    let asset = |name: &str| {
        latest.assets.iter().find(|a| a.name == name).ok_or_else(|| {
            problem(format!("RainbOS {tag} at {repository} has no {name}, so it can't be installed."))
        })
    };

    let manifest = net.body(&asset(manifest_name)?.browser_download_url, "application/octet-stream", manifest_name)?;
    let unreadable = |e: &dyn std::fmt::Display| problem(format!("{manifest_name} in RainbOS {tag} can't be read: {e}."));
    let schema: Schema = serde_json::from_slice(&manifest).map_err(|e| unreadable(&e))?;
    if schema.schema != SCHEMA {
        return Err(problem(format!(
            "{manifest_name} in RainbOS {tag} is schema {}, which this app can't read. Download the newest Rainbow iPod \
             Installer, then try again.",
            schema.schema
        )));
    }
    let manifest: Manifest = serde_json::from_slice(&manifest).map_err(|e| unreadable(&e))?;
    let version = &manifest.version;
    let release_version = semver(version).ok_or_else(|| unreadable(&format!("{version:?} is not a version such as 0.2.0")))?;
    let needs = &manifest.minimum_installer_version;
    let needed = semver(needs).ok_or_else(|| unreadable(&format!("{needs:?} is not a version such as 0.2.0")))?;
    if !app_is_at_least(app_version, needed) {
        return Err(problem(format!(
            "RainbOS {version} needs version {needs} or newer of the RainbOS iPod Installer, and this is \
             {app_version}. Download the newest installer, then try again."
        )));
    }
    let target = manifest.compatibility.target.as_deref().unwrap_or(model::FIRST);
    if target != model.id {
        return Err(problem(format!(
            "RainbOS {version} from {repository} is for the {}, not the {}, so this app can't install it on this iPod.",
            model::name_of(target),
            model.name
        )));
    }
    if manifest.compatibility.apple_firmware_sha256 != model.stock_sha256 {
        return Err(problem(format!(
            "RainbOS {version} is built for different Apple software than {} on the {}, so this app can't install it.",
            model.build, model.name
        )));
    }
    let api: Version = manifest.api.parse().map_err(|e| unreadable(&e))?;
    let core = &manifest.components.core;
    if core.format != CORE_FORMAT {
        return Err(unreadable(&format!("its core is {:?}, which this app can't install", core.format)));
    }
    let patch = core.files.get("patch").ok_or_else(|| unreadable(&"its core lists no patch"))?;
    if !is_sha256(&patch.sha256) {
        return Err(unreadable(&format!("{:?} is not a SHA-256", patch.sha256)));
    }

    let catalog = catalog(&net, source)?;
    let lister = format!("RainbOS {version}'s {manifest_name}");
    let wanted = Wanted {
        url: &asset(&patch.name)?.browser_download_url,
        name: &patch.name,
        size: patch.size,
        sha256: &patch.sha256,
        ext: "json",
        lister: &lister,
    };
    let (core_bytes, core_kept) = checked(&net, cache, &wanted)?;
    let core_text = String::from_utf8(core_bytes).map_err(|e| problem(format!("{} can't be read: {e}.", patch.name)))?;
    let core_patch = Patch::from_json(&core_text).map_err(|e| problem(format!("{} can't be read: {e}.", patch.name)))?;

    let mut kept = vec![core_kept];
    let mut extensions = Vec::new();
    for e in catalog.into_iter().filter(|e| !e.developer && e.models.as_ref().is_some_and(|m| m.contains(&model.id))) {
        let Some(listed) = e.file(&model.id) else {
            eprintln!("the extensions catalog's entry {:?} has no file for {}, so it is not offered", e.id, model.id);
            continue;
        };
        let min_api: Version =
            listed.min_api.parse().map_err(|why| problem(format!("The extensions catalog can't be used: {why}.")))?;
        if min_api.major != api.major || min_api.minor > api.minor {
            continue;
        }
        let file = format!("{}.rbx", e.id);
        let wanted = Wanted {
            url: &listed.url,
            name: &file,
            size: listed.size,
            sha256: &listed.sha256,
            ext: "rbx",
            lister: "the extensions catalog",
        };
        let (bytes, k) = checked(&net, cache, &wanted)?;
        let (name, sites, held) = release::parse_container(&bytes)
            .ok_or_else(|| problem(format!("{file} from the extensions catalog is not an extension container.")))?;
        let listed: Version = e.version.parse().map_err(|why| problem(format!("The extensions catalog can't be used: {why}.")))?;
        if name != e.id {
            return Err(problem(format!("{file} from the extensions catalog holds the extension {name:?}, not {:?}.", e.id)));
        }
        if held != Some(listed) {
            let held = held.map_or("no version".to_string(), |v| format!("version {v}"));
            return Err(problem(format!("{file} from the extensions catalog holds {held}, but the catalog gives {listed}.")));
        }
        extensions.push((
            Extension {
                id: e.id,
                name: e.name,
                description: e.description,
                place: e.place,
                menu_item: e.menu_item,
                conflicts: Vec::new(),
                sites,
                container: k.path.clone(),
                version: held,
            },
            e.conflicts,
        ));
        kept.push(k);
    }

    for k in kept {
        let Some(b) = k.fresh else { continue };
        let keep = || -> std::io::Result<()> {
            fs::create_dir_all(cache)?;
            let part = k.path.with_extension("part");
            fs::write(&part, &b)?;
            fs::rename(&part, &k.path)
        };
        keep().map_err(|e| problem(format!("The download couldn't be kept in {}: {e}.", cache.display())))?;
    }

    let (major, minor, _) = release_version;
    Ok(Release {
        version: format!("{major}.{minor}"),
        core: manifest.core,
        core_patch,
        extensions: release::with_conflicts(extensions),
    })
}

/// The catalog's entries, each checked as far as it can be without its container.
fn catalog(net: &Net, source: &Source) -> Result<Vec<Entry>, ReleaseError> {
    let body = match net.get(&source.catalog(), "application/json")? {
        Got::Body(b) => b,
        Got::Status(404) => {
            return Err(problem(format!(
                "There's no extensions catalog at github.com/{}/{EXTENSIONS_REPOSITORY} yet.",
                source.owner
            )))
        }
        Got::Status(code) => return Err(refused(code, "the extensions catalog")),
    };
    let bad = |why: String| problem(format!("The extensions catalog can't be used: {why}."));
    let format: Format = serde_json::from_slice(&body).map_err(|e| bad(e.to_string()))?;
    if format.format != CATALOG_FORMAT {
        return Err(bad(format!(
            "it is format {}, which this app can't read. Download the newest RainbOS iPod Installer, then try again",
            format.format
        )));
    }
    let mut catalog: Catalog = serde_json::from_slice(&body).map_err(|e| bad(e.to_string()))?;
    let others = std::mem::take(&mut catalog.other_extensions);
    catalog.extensions.extend(others);
    catalog.extensions.retain(|e| {
        if e.models.is_none() {
            eprintln!("the extensions catalog's entry {:?} has no readable models, so it is not offered", e.id);
        }
        e.models.is_some()
    });
    let downloads = format!("{}/releases/download/", catalog.repository);
    for e in &catalog.extensions {
        if !is_id(&e.id) {
            return Err(bad(format!("{:?} is not an extension id", e.id)));
        }
        for f in e.every_file() {
            if !f.url.starts_with(&downloads) {
                return Err(bad(format!("{} links to {}, outside {}", e.id, f.url, catalog.repository)));
            }
            if !is_sha256(&f.sha256) {
                return Err(bad(format!("{}'s sha256 {:?} is not a SHA-256", e.id, f.sha256)));
            }
        }
        e.version.parse::<Version>().map_err(|why| bad(format!("{}: {why}", e.id)))?;
    }
    Ok(catalog.extensions)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_as_numbers() {
        assert!(semver("0.10.0") > semver("0.9.1"));
        assert_eq!(semver("1.2"), None);
        assert_eq!(semver("1.2.x"), None);
        assert_eq!(semver("1.2.3.4"), None);
    }

    #[test]
    fn a_prerelease_app_is_newer_than_earlier_releases_and_older_than_its_own() {
        assert!(app_is_at_least("0.6.0-beta.1", (0, 2, 0)));
        assert!(app_is_at_least("0.6.0-beta.1", (0, 5, 9)));
        assert!(!app_is_at_least("0.6.0-beta.1", (0, 6, 0)));
        assert!(app_is_at_least("0.6.0", (0, 6, 0)));
        assert!(!app_is_at_least("0.5.1", (0, 6, 0)));
        assert!(!app_is_at_least("not a version", (0, 0, 1)));
    }
}
