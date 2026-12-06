//! Model entries: facts about a player, compiled into the application. No feature addresses live here.

use firmware_format::Layout;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Usb {
    pub vendor: u16,
    pub product: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct StockDownload {
    /// Which players Apple published this file for, as a person would recognise them.
    pub label: String,
    pub url: String,
    /// SHA-256 of the downloaded file itself, not of the firmware binary inside it.
    pub sha256: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Model {
    pub name: String,
    pub build: String,
    /// The firmware format of the model's firmware area, by the format's own name.
    pub format: String,
    pub directory_version: u32,
    pub stock_sha256: String,
    /// SHA-256 of the stock binary's `osos` data.
    pub stock_osos_sha256: String,
    /// SHA-256 of the stock binary's `aupd`, its leading block included.
    pub stock_aupd_sha256: String,
    /// Apple's own downloads of a restore image holding the stock binary, for people who don't have one.
    pub stock_downloads: Vec<StockDownload>,
    pub firmware_partition: usize,
    pub moved_aupd_offset: u32,
    pub max_osos_len: u32,
    pub usb: Option<Usb>,
}

impl Model {
    pub fn ipod_4g_mono() -> Model {
        toml::from_str(include_str!("../models/ipod-4g-mono.toml")).expect("the compiled-in model entry parses")
    }

    pub fn layout(&self) -> Layout {
        Layout { moved_aupd_offset: self.moved_aupd_offset, max_osos_len: self.max_osos_len }
    }
}
