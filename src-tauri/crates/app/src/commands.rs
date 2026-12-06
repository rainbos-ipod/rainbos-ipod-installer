//! The seam's commands, answered from `installer-core`.

use installer_core::model::Model;
use installer_core::release::{self, Release};
use serde::Serialize;
use std::path::{Path, PathBuf};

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
