//! Backups: the firmware area as read, with a sidecar recording its SHA-256, so a restore can refuse a backup that
//! has changed since it was taken.

use crate::hex;
use crate::stock::sha256_hex;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub sha256: String,
    pub size: u64,
    pub taken_at_unix: u64,
    pub source: String,
    /// Sector 0 of the player's disk, the partition table, kept for a rescue a firmware-area write cannot do.
    pub sector0: Option<String>,
}

pub fn sidecar(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".json");
    PathBuf::from(p)
}

/// Writes the backup and its sidecar, then reads the backup back and refuses one that does not match. `head` is
/// the start of the player's disk, when the area was read from one.
pub fn save(path: &Path, area: &[u8], source: &str, head: Option<&[u8]>) -> Result<Record, String> {
    if path.exists() {
        return Err(format!("{} already exists; a backup is never overwritten", path.display()));
    }
    let record = Record {
        sha256: sha256_hex(area),
        size: area.len() as u64,
        taken_at_unix: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        source: source.to_string(),
        sector0: head.map(|h| hex::encode(&h[..h.len().min(512)])),
    };
    std::fs::write(path, area).map_err(|e| format!("{}: {e}", path.display()))?;
    let back = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if back != area {
        return Err(format!("the backup at {} does not read back as written", path.display()));
    }
    let json = serde_json::to_string_pretty(&record).expect("a record serialises");
    std::fs::write(sidecar(path), json + "\n").map_err(|e| format!("{}: {e}", sidecar(path).display()))?;
    Ok(record)
}

/// Reads a backup, refusing one whose bytes no longer hash to what was recorded when it was taken.
pub fn load(path: &Path) -> Result<(Vec<u8>, Record), String> {
    let side = sidecar(path);
    let text = std::fs::read_to_string(&side)
        .map_err(|e| format!("{}: {e}; a backup needs the record written beside it", side.display()))?;
    let record: Record = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", side.display()))?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if sha256_hex(&bytes) != record.sha256 {
        return Err(format!(
            "the backup at {} no longer hashes to what was recorded when it was taken",
            path.display()
        ));
    }
    if let Some(s) = &record.sector0 {
        hex::decode(s).filter(|b| b.len() == 512).ok_or_else(|| format!("{}: sector0 is not 512 hex bytes", side.display()))?;
    }
    Ok((bytes, record))
}
