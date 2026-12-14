//! Model entries: facts about a player, one TOML file each under `models/`, compiled into the application. No
//! feature addresses live here. `recognise` picks the attached player's entry from the list.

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
    /// The id extensions list in `models` to say they are for this model, such as `ipod-4g-mono`: the entry's file
    /// name.
    pub id: String,
    pub name: String,
    pub build: String,
    /// The repository under the GitHub owner that publishes this model's RainbOS releases, such as `rainbos-4g`.
    pub firmware_repository: String,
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
    /// The block sizes of an Apple partition map, as a Mac formats the player, that the model's firmware reads.
    /// Empty for a model that is never Mac-formatted.
    #[serde(default)]
    pub map_block_sizes: Vec<u32>,
    pub moved_aupd_offset: u32,
    pub max_osos_len: u32,
    pub usb: Option<Usb>,
}

/// Every model entry, in the order a lookup tries them.
const ENTRIES: [&str; 1] = [include_str!("../models/ipod-4g-mono.toml")];

/// Every model entry the installer has.
pub fn all() -> Vec<Model> {
    ENTRIES.iter().map(|e| toml::from_str(e).expect("every compiled-in model entry parses")).collect()
}

/// The id of the model whose releases, backups and saved state came before model ids were recorded: every one of
/// those is the 4G mono's.
pub const FIRST: &str = "ipod-4g-mono";

/// The name of the model with entry `id`, such as "iPod 4th generation (mono)", or the id itself when no entry has
/// it.
pub fn name_of(id: &str) -> String {
    all().into_iter().find(|m| m.id == id).map_or_else(|| id.to_string(), |m| m.name)
}

impl Model {
    /// The 4G mono's entry, which tests build their fixtures from. The installer itself picks entries from `all`.
    pub fn ipod_4g_mono() -> Model {
        all().into_iter().find(|m| m.name == "iPod 4th generation (mono)").expect("the 4G mono has an entry")
    }

    /// The release asset the app reads first: `<firmware repository>-manifest.json`, as rainbos-tools names it.
    pub fn manifest(&self) -> String {
        format!("{}-manifest.json", self.firmware_repository)
    }

    pub fn layout(&self) -> Layout {
        Layout { moved_aupd_offset: self.moved_aupd_offset, max_osos_len: self.max_osos_len }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_entry_has_its_own_name_and_id() {
        for names in [all().into_iter().map(|m| m.name).collect::<Vec<_>>(), all().into_iter().map(|m| m.id).collect()] {
            let mut unique = names.clone();
            unique.sort();
            unique.dedup();
            assert_eq!(unique.len(), names.len(), "{names:?}");
        }
        assert_eq!(Model::ipod_4g_mono().id, FIRST);
    }

    #[test]
    fn the_4g_mono_still_gets_rainbos_4g_s_releases() {
        let m = Model::ipod_4g_mono();
        assert_eq!((m.firmware_repository.as_str(), m.manifest().as_str()), ("rainbos-4g", "rainbos-4g-manifest.json"));
        assert_eq!(name_of(FIRST), m.name);
        assert_eq!(name_of("ipod-unknown"), "ipod-unknown");
    }
}
