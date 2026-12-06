//! The intent record: written before the first byte of a write lands and cleared once the reread matches, so a
//! write that stopped part way is recognisable afterwards, along with the backup that undoes it. There is one
//! record per Mac, in the installer's state directory, so no other backup path or later run can miss it. Each
//! function is given that directory, so a test can use its own.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub operation: String,
    pub target: String,
    pub backup: PathBuf,
    pub backup_sha256: String,
}

/// The installer's state directory: `RAINBOW_INSTALLER_STATE` when set, otherwise under Application Support.
pub fn state_dir() -> PathBuf {
    match std::env::var_os("RAINBOW_INSTALLER_STATE") {
        Some(d) => PathBuf::from(d),
        None => {
            let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
            home.join("Library/Application Support/Rainbow iPod Installer")
        }
    }
}

pub fn path(state_dir: &Path) -> PathBuf {
    state_dir.join("intent.json")
}

/// An unfinished write, described for the person, or `None`. A record that exists but cannot be read still
/// counts as unfinished.
pub fn pending(state_dir: &Path) -> Option<String> {
    let path = path(state_dir);
    let text = std::fs::read_to_string(&path).ok()?;
    Some(match serde_json::from_str::<Intent>(&text) {
        Ok(i) => format!(
            "a {} of {} did not finish; restore {} before anything else",
            i.operation,
            i.target,
            i.backup.display()
        ),
        Err(_) => format!(
            "an unreadable intent record at {} says a write did not finish; restore the player's backup before anything else",
            path.display()
        ),
    })
}

/// The intent record, or `None` when there is none or it can't be read.
pub fn read(state_dir: &Path) -> Option<Intent> {
    let text = std::fs::read_to_string(path(state_dir)).ok()?;
    serde_json::from_str(&text).ok()
}

pub fn begin(state_dir: &Path, intent: &Intent) -> Result<(), String> {
    let path = path(state_dir);
    std::fs::create_dir_all(state_dir).map_err(|e| format!("{}: {e}", state_dir.display()))?;
    let json = serde_json::to_string_pretty(intent).expect("an intent serialises");
    std::fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

pub fn clear(state_dir: &Path) -> Result<(), String> {
    let path = path(state_dir);
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}
