//! The seam's commands, answered from `installer-core`.

use installer_core::model::Model;
use serde::Serialize;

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
