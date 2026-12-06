//! The seam's commands, answered from `installer-core`.

use crate::stock::{self, StockCheck, StockFile};
use installer_core::model::Model;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};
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
