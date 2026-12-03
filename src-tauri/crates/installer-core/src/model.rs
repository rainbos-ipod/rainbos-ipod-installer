//! Model entries: facts about a player, compiled into the application. No feature addresses live here.

use firmware_format::Layout;
use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
pub struct Usb {
    pub vendor: u16,
    pub product: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Model {
    pub name: String,
    pub build: String,
    /// The firmware format of the model's firmware area, by the format's own name.
    pub format: String,
    pub directory_version: u32,
    pub stock_sha256: String,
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
