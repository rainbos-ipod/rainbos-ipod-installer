//! The intent record: written before the first byte of a write lands and cleared once the reread matches, so a
//! write that stopped part way is recognisable afterwards, along with the backup that undoes it. There is one
//! record per Mac, under the installer's state directory, so no other backup path or later run can miss it.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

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

pub fn path() -> PathBuf {
    state_dir().join("intent.json")
}

/// An unfinished write, described for the person, or `None`. A record that exists but cannot be read still
/// counts as unfinished.
pub fn pending() -> Option<String> {
    let path = path();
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

pub fn begin(intent: &Intent) -> Result<(), String> {
    let path = path();
    std::fs::create_dir_all(state_dir()).map_err(|e| format!("{}: {e}", state_dir().display()))?;
    let json = serde_json::to_string_pretty(intent).expect("an intent serialises");
    std::fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))
}

pub fn clear() -> Result<(), String> {
    let path = path();
    std::fs::remove_file(&path).map_err(|e| format!("{}: {e}", path.display()))
}
