//! Apple's software for the "Apple's software" step: finding it in Downloads, judging a file the person chose or
//! dropped, and remembering the accepted one for later runs. Only its path is remembered; the installer never
//! keeps a copy of Apple's file.

use installer_core::model::Model;
use installer_core::stock::{self, StockError};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StockFile {
    pub path: String,
    pub name: String,
    /// True when this is the file accepted on an earlier run, rather than one found in Downloads.
    pub remembered: bool,
}

/// A judged file, shaped as the seam's `StockCheck`: `{ ok: true, file }` or `{ ok: false, reason }`.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct StockCheck {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<StockFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// The file in which the accepted file's path is remembered for `model`: `stock.json` for the 4G mono, as before
/// there were other models, and `stock-<model id>.json` for each other model.
fn memory(model: &Model) -> String {
    if model.id == installer_core::model::FIRST {
        "stock.json".into()
    } else {
        format!("stock-{}.json", model.id)
    }
}

#[derive(Serialize, Deserialize)]
struct Memory {
    path: PathBuf,
}

fn file(path: &Path, remembered: bool) -> StockFile {
    StockFile {
        path: path.to_string_lossy().into_owned(),
        name: path.file_name().map_or_else(|| path.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()),
        remembered,
    }
}

/// The file names of Apple's restore images in the model entry, such as `iPod_4.3.1.1.ipsw`.
pub fn image_names(model: &Model) -> Vec<String> {
    model.stock_downloads.iter().filter_map(|d| d.url.rsplit('/').next().map(str::to_owned)).collect()
}

/// Judges the file at `path` and, when it is the model's stock firmware, remembers it in `memory_dir`.
pub fn check(path: &Path, model: &Model, memory_dir: &Path) -> StockCheck {
    match stock::check(path, model) {
        Ok(_) => {
            remember(path, model, memory_dir);
            StockCheck { ok: true, file: Some(file(path, false)), reason: None }
        }
        Err(e) => StockCheck { ok: false, file: None, reason: Some(refusal(path, &e, model)) },
    }
}

/// The remembered file when it is still the model's stock firmware, or else the first restore image in
/// `downloads` that is. A restore image counts when its name is one of the model entry's, allowing for the
/// " (1)" a browser adds to a second download.
pub fn find(downloads: &Path, model: &Model, memory_dir: &Path) -> Option<StockFile> {
    if let Some(path) = recall(model, memory_dir) {
        if stock::check(&path, model).is_ok() {
            return Some(file(&path, true));
        }
    }
    let stems: Vec<String> = image_names(model).iter().filter_map(|n| n.strip_suffix(".ipsw").map(str::to_owned)).collect();
    let mut candidates: Vec<PathBuf> = std::fs::read_dir(downloads)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            name.strip_suffix(".ipsw").is_some_and(|stem| stems.iter().any(|s| stem.starts_with(s.as_str()))) && p.is_file()
        })
        .collect();
    candidates.sort();
    candidates.into_iter().find(|p| stock::check(p, model).is_ok()).map(|p| file(&p, false))
}

/// The stock binary in the file at `path`, or what was wrong with it in the person's words. The install reads
/// Apple's file again, since it may have changed since it was checked.
pub fn load(path: &Path, model: &Model) -> Result<Vec<u8>, String> {
    stock::check(path, model).map_err(|e| refusal(path, &e, model))
}

/// Whether `url` is one of the model entry's links to Apple's software, the only links the app opens.
pub fn is_apple_link(url: &str, model: &Model) -> bool {
    model.stock_downloads.iter().any(|d| d.url == url)
}

fn remember(path: &Path, model: &Model, memory_dir: &Path) {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let json = serde_json::to_vec(&Memory { path }).expect("a path serialises");
    // Remembering is a convenience: a run that can't save it asks for the file again next time.
    let _ = std::fs::create_dir_all(memory_dir).and_then(|_| std::fs::write(memory_dir.join(memory(model)), json));
}

fn recall(model: &Model, memory_dir: &Path) -> Option<PathBuf> {
    let json = std::fs::read(memory_dir.join(memory(model))).ok()?;
    serde_json::from_slice::<Memory>(&json).ok().map(|m| m.path)
}

/// What the file was and what to look for instead, in the person's words.
fn refusal(path: &Path, e: &StockError, model: &Model) -> String {
    let name = file(path, false).name;
    let what = match e {
        StockError::Unreadable(why) => format!("{name} couldn't be read ({why})."),
        StockError::RestoreImageWithoutFirmware => format!("{name} is a restore image, but it holds no iPod software."),
        StockError::NotFirmware => format!("{name} isn't iPod software."),
        StockError::OtherBuild { .. } => {
            format!("{name} is iPod software, but not {} for the {}.", model.build, model.name)
        }
    };
    let names = image_names(model);
    let look = match names.as_slice() {
        [] => format!("Look for Apple's {} software for the {}.", model.build, model.name),
        [one] => format!("Look for {one}, which Get it from Apple downloads."),
        [first, rest @ ..] => format!("Look for {first}, which Get it from Apple downloads, or {}.", rest.join(" or ")),
    };
    format!("{what} {look}")
}
