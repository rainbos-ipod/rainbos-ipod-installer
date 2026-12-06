//! The stock firmware the person supplies: Apple's plain firmware binary, or a restore image with it inside.

use crate::model::Model;
use crate::hex;
use firmware_format::parse;
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::Path;

/// Why a file is not the model's stock firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StockError {
    Unreadable(String),
    RestoreImageWithoutFirmware,
    NotFirmware,
    OtherBuild { version: Option<u32> },
}

/// Larger than any iPod restore image or firmware binary, so a file past it is refused unread: someone choosing
/// a multi-gigabyte iPhone restore image shouldn't have it read into memory.
const MAX_STOCK_FILE: u64 = 64 << 20;

fn explain(e: StockError, model: &Model) -> String {
    let want = format!("the {} firmware binary for the {}, or the restore image that holds it", model.build, model.name);
    let reason = match e {
        StockError::Unreadable(why) => format!("the firmware file could not be read: {why}"),
        StockError::RestoreImageWithoutFirmware => {
            format!("this restore image holds no firmware binary; expected {want}")
        }
        StockError::NotFirmware => format!("this is not iPod firmware; expected {want}"),
        StockError::OtherBuild { version: Some(v) } => format!(
            "this is iPod firmware with directory version {v:#x}, but not the supported build; expected {want}"
        ),
        StockError::OtherBuild { version: None } => {
            format!("this is iPod firmware, but not the supported build; expected {want}")
        }
    };
    if model.stock_downloads.is_empty() {
        return reason;
    }
    let links: Vec<String> = model.stock_downloads.iter().map(|d| format!("{} ({})", d.url, d.label)).collect();
    format!("{reason}. Apple still serves it: {}", links.join(" or "))
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    hex::encode(&Sha256::digest(bytes))
}

/// Reads the firmware the person chose and returns the stock binary, refusing anything whose SHA-256 is not the
/// model's.
pub fn load(path: &Path, model: &Model) -> Result<Vec<u8>, String> {
    check(path, model).map_err(|e| explain(e, model))
}

/// As `load`, with the reason for a refusal left for the caller to put into words.
pub fn check(path: &Path, model: &Model) -> Result<Vec<u8>, StockError> {
    let len = std::fs::metadata(path).map_err(|e| StockError::Unreadable(e.to_string()))?.len();
    if len > MAX_STOCK_FILE {
        return Err(StockError::NotFirmware);
    }
    let bytes = std::fs::read(path).map_err(|e| StockError::Unreadable(e.to_string()))?;
    let binary = if bytes.starts_with(b"PK\x03\x04") { from_restore_image(&bytes)? } else { bytes };
    if sha256_hex(&binary) == model.stock_sha256 {
        return Ok(binary);
    }
    match parse(&binary) {
        Err(_) => Err(StockError::NotFirmware),
        Ok(dir) => Err(StockError::OtherBuild { version: dir.find("osos").map(|e| e.version) }),
    }
}

fn from_restore_image(bytes: &[u8]) -> Result<Vec<u8>, StockError> {
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|_| StockError::NotFirmware)?;
    let name = zip
        .file_names()
        .find(|n| !n.contains('/') && n.starts_with("Firmware-"))
        .map(str::to_owned)
        .ok_or(StockError::RestoreImageWithoutFirmware)?;
    let mut out = Vec::new();
    zip.by_name(&name)
        .and_then(|mut f| f.read_to_end(&mut out).map_err(Into::into))
        .map_err(|e| StockError::Unreadable(e.to_string()))?;
    Ok(out)
}
