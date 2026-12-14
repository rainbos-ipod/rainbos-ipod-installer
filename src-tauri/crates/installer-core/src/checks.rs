//! The checks above the injector: is this the model we support, is it on the supported build, and is there a
//! Rockbox loader that a write would remove.

use crate::model::Model;
use firmware_format::Entry;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Player {
    pub osos: Entry,
    pub aupd: Entry,
    pub rockbox_loader: bool,
}

fn images(area: &[u8], sector: usize) -> Result<(Entry, Entry), String> {
    firmware_format::images_in(area, sector).map_err(|e| format!("the firmware area is not one we recognise: {e}"))
}

/// Refuses an area that is not the model on its supported build: the directory's version must be the model's,
/// and `aupd`, wherever the directory places it, must be byte-identical to the stock binary's.
pub fn player(area: &[u8], stock: &[u8], model: &Model) -> Result<Player, String> {
    let (osos, aupd) = images(area, model.sector())?;
    if osos.version != model.directory_version {
        return Err(format!(
            "the player's firmware has directory version {:#x}, not {} ({:#x}); update it with Apple's tools first",
            osos.version, model.build, model.directory_version
        ));
    }
    if !same_aupd_in(area, stock, model.sector())? {
        return Err(format!(
            "the player's aupd is not the one in {}, so it is not on the supported build; update it with Apple's tools first",
            model.build
        ));
    }
    Ok(Player { osos, aupd, rockbox_loader: rockbox_loader_in(area, model.sector())? })
}

/// Whether `osos` carries a Rockbox chain loader: a non-zero entry point and the loader's own message.
pub fn rockbox_loader(area: &[u8]) -> Result<bool, String> {
    rockbox_loader_in(area, firmware_format::IMAGE_BASE)
}

/// `rockbox_loader` for an area laid out for the model's `sector`-byte device sectors.
pub fn rockbox_loader_in(area: &[u8], sector: usize) -> Result<bool, String> {
    let (osos, _) = images(area, sector)?;
    Ok(osos.entry != 0 && contains(&area[osos.data()], b"Loading Rockbox"))
}

/// Whether two areas hold the same `aupd` bytes, its leading block included, wherever each places it.
pub fn same_aupd(a: &[u8], b: &[u8]) -> Result<bool, String> {
    same_aupd_in(a, b, firmware_format::IMAGE_BASE)
}

/// `same_aupd` for areas laid out for the model's `sector`-byte device sectors.
pub fn same_aupd_in(a: &[u8], b: &[u8], sector: usize) -> Result<bool, String> {
    let (_, x) = images(a, sector)?;
    let (_, y) = images(b, sector)?;
    Ok(a[x.extent()] == b[y.extent()])
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
