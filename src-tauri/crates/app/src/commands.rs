//! The seam's commands, answered from `installer-core`.

use crate::stock::{self, StockCheck, StockFile};
use installer_core::attached::MacOs;
use installer_core::intent;
use installer_core::model::Model;
use installer_core::release::{self, Release};
use installer_core::watch::{Report, Watcher};
use serde::Serialize;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, Serialize, PartialEq)]
pub struct Download {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SupportedModel {
    pub name: String,
    pub build: String,
    pub downloads: Vec<Download>,
}

impl From<&Model> for SupportedModel {
    fn from(m: &Model) -> Self {
        SupportedModel {
            name: m.name.clone(),
            build: m.build.clone(),
            downloads: m.stock_downloads.iter().map(|d| Download { label: d.label.clone(), url: d.url.clone() }).collect(),
        }
    }
}

/// The model entry the app supports: its name, build and Apple's links to the stock firmware.
#[tauri::command]
pub fn supported_model() -> SupportedModel {
    SupportedModel::from(&Model::ipod_4g_mono())
}

/// The players' watch: one thread looks at the Mac every second and sends each change to every window that
/// watches, so a window that watches twice, as React does in development, never makes macOS ask twice.
#[derive(Default)]
pub struct Watchers(Arc<Mutex<Subscribers>>);

#[derive(Default)]
struct Subscribers {
    channels: HashMap<u32, Channel<Option<Report>>>,
    next: u32,
    current: Option<Report>,
    started: bool,
}

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Reports the attached player now and every time one arrives or leaves. Returns the id `unwatch_player` takes.
#[tauri::command]
pub fn watch_player(on_change: Channel<Option<Report>>, watchers: State<Watchers>) -> u32 {
    let mut s = watchers.0.lock().expect("the watchers' lock");
    let id = s.next;
    s.next += 1;
    let _ = on_change.send(s.current.clone());
    s.channels.insert(id, on_change);
    if !s.started {
        s.started = true;
        let shared = Arc::clone(&watchers.0);
        std::thread::spawn(move || {
            let mut watcher = Watcher::new(MacOs, Model::ipod_4g_mono(), intent::state_dir());
            loop {
                watcher.poll(&mut |report| {
                    let mut s = shared.lock().expect("the watchers' lock");
                    s.current = report.clone();
                    for c in s.channels.values() {
                        let _ = c.send(report.clone());
                    }
                });
                std::thread::sleep(LOOK_EVERY);
            }
        });
    }
    id
}

#[tauri::command]
pub fn unwatch_player(id: u32, watchers: State<Watchers>) {
    watchers.0.lock().expect("the watchers' lock").channels.remove(&id);
}

fn memory_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

/// Apple's file, remembered from an earlier run or found in Downloads. Async, as every command that reads files
/// is, so it runs off the main thread and the window keeps drawing.
#[tauri::command]
pub async fn find_stock(app: AppHandle) -> Result<Option<StockFile>, String> {
    let downloads = app.path().download_dir().map_err(|e| e.to_string())?;
    Ok(stock::find(&downloads, &Model::ipod_4g_mono(), &memory_dir(&app)?))
}

/// The open dialog, starting in Downloads; the chosen path, or none when the person cancels. Any file can be
/// chosen, since the plain firmware binary has no extension, and `check_stock` judges it.
#[tauri::command]
pub async fn choose_stock_file(app: AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().set_title("Choose Apple's software for your iPod");
    if let Ok(downloads) = app.path().download_dir() {
        dialog = dialog.set_directory(downloads);
    }
    dialog.blocking_pick_file().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
}

/// Judges a chosen or dropped file, and remembers it when it is right.
#[tauri::command]
pub async fn check_stock(app: AppHandle, path: String) -> Result<StockCheck, String> {
    Ok(stock::check(Path::new(&path), &Model::ipod_4g_mono(), &memory_dir(&app)?))
}

/// Opens one of the model entry's links to Apple's software in the person's browser, and nothing else.
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    if !stock::is_apple_link(&url, &Model::ipod_4g_mono()) {
        return Err(format!("{url} is not one of Apple's links for this iPod"));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Card {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct MenuItem {
    pub menu: String,
    pub after: String,
    pub label: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "where")]
    pub place: String,
    pub ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_item: Option<MenuItem>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ReleaseView {
    pub version: String,
    pub core: Card,
    pub extensions: Vec<Extension>,
}

impl From<Release> for ReleaseView {
    fn from(r: Release) -> Self {
        ReleaseView {
            version: r.version,
            core: Card { name: r.core.name, description: r.core.description },
            extensions: r
                .extensions
                .into_iter()
                .map(|e| Extension {
                    id: e.id,
                    name: e.name,
                    description: e.description,
                    place: e.place,
                    // Everything a release holds is built; "Soon" is only the mock's.
                    ready: true,
                    menu_item: e.menu_item.map(|m| MenuItem { menu: m.menu, after: m.after, label: m.label }),
                    conflicts: e.conflicts,
                })
                .collect(),
        }
    }
}

/// The release folder: `RAINBOS_RELEASE` when set, and otherwise, in a development build, the one
/// `rainbos-4g`'s `tools/release.py` writes beside this repository. Where a release comes from by default is
/// still open.
fn release_dir() -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var_os("RAINBOS_RELEASE") {
        return Ok(PathBuf::from(dir));
    }
    if cfg!(debug_assertions) {
        // src-tauri/crates/app, up to the folder that holds this repository and rainbos-4g.
        let beside = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../rainbos-4g/build/release");
        if beside.exists() {
            return Ok(beside);
        }
    }
    Err("No RainbOS release to install from. Build one with rainbos-4g's tools/release.py and set RAINBOS_RELEASE \
         to its folder."
        .into())
}

/// The release to install from: the core's card and the extensions a person can choose.
#[tauri::command]
pub fn read_release() -> Result<ReleaseView, String> {
    let dir = release_dir()?;
    release::read(&dir).map(ReleaseView::from).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use installer_core::patch::Patch;
    use installer_core::release::{Card, Extension, MenuItem};
    use serde_json::json;

    fn extension(id: &str, name: &str, menu_item: Option<MenuItem>, conflicts: &[&str]) -> Extension {
        Extension {
            id: id.into(),
            name: name.into(),
            description: "Does a thing.".into(),
            place: "Music › Album Artists".into(),
            menu_item,
            conflicts: conflicts.iter().map(|c| c.to_string()).collect(),
            sites: vec![],
            container: PathBuf::from("album-artists.rbx"),
        }
    }

    #[test]
    fn a_release_reaches_the_screen_in_the_seams_shape() {
        let release = Release {
            version: "0.1".into(),
            core: Card { name: "RainbOS".into(), description: "Fixes.".into() },
            core_patch: Patch { name: "core".into(), description: String::new(), stock_sha256: String::new(), writes: vec![] },
            extensions: vec![
                extension(
                    "album-artists",
                    "Album Artists",
                    Some(MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() }),
                    &[],
                ),
                extension("quick-scroll", "Quick Scroll", None, &["long-names"]),
            ],
        };
        let shown = serde_json::to_value(ReleaseView::from(release)).unwrap();
        assert_eq!(
            shown,
            json!({
                "version": "0.1",
                "core": {"name": "RainbOS", "description": "Fixes."},
                "extensions": [
                    {"id": "album-artists", "name": "Album Artists", "description": "Does a thing.",
                     "where": "Music › Album Artists", "ready": true,
                     "menuItem": {"menu": "Music", "after": "Artists", "label": "Album Artists"}, "conflicts": []},
                    {"id": "quick-scroll", "name": "Quick Scroll", "description": "Does a thing.",
                     "where": "Music › Album Artists", "ready": true, "conflicts": ["long-names"]},
                ],
            })
        );
    }

    #[test]
    fn reads_the_release_rainbos_release_names() {
        let Some(dir) = std::env::var_os("RAINBOS_RELEASE") else { return };
        let shown = release::read(Path::new(&dir)).map(ReleaseView::from).unwrap();
        assert!(shown.extensions.iter().all(|e| e.id != "hello"));
        let artists = shown.extensions.iter().find(|e| e.id == "album-artists").expect("Album Artists is listed");
        assert_eq!(artists.name, "Album Artists");
        assert!(!artists.description.is_empty());
        assert_eq!(artists.menu_item, Some(super::MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() }));
    }
}
