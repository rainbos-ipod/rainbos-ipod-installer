//! The intent record: written before the first byte of a write lands and cleared once the reread matches, so a
//! write that stopped part way is recognisable afterwards, along with the backup that undoes it. There is one
//! record per computer, in the installer's state directory, so no other backup path or later run can miss it. Each
//! function is given that directory, so a test can use its own.

use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Intent {
    pub operation: String,
    pub target: String,
    pub backup: PathBuf,
    pub backup_sha256: String,
    /// The id of the model entry the write was for. Records from before ticket 0183 have none and are the 4G mono's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Intent {
    /// The model the write was for: the recorded one, or the 4G mono's for a record from before models were recorded.
    pub fn model(&self) -> &str {
        self.model.as_deref().unwrap_or(crate::model::FIRST)
    }
}

/// The installer's state directory: `RAINBOW_INSTALLER_STATE` when set, otherwise the system's usual folder for an
/// app's data.
pub fn state_dir() -> PathBuf {
    state_dir_from(&|name| std::env::var_os(name))
}

const APP: &str = "RainbOS iPod Installer";

/// `state_dir` with the environment read through `var`: Application Support on a Mac, `%APPDATA%` on Windows, and
/// the XDG data folder elsewhere.
fn state_dir_from(var: &dyn Fn(&str) -> Option<OsString>) -> PathBuf {
    let set = |name: &str| var(name).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = set("RAINBOW_INSTALLER_STATE") {
        return d;
    }
    let home = || set("HOME").unwrap_or_default();
    if cfg!(target_os = "macos") {
        home().join("Library/Application Support").join(APP)
    } else if cfg!(windows) {
        set("APPDATA").unwrap_or_else(|| set("USERPROFILE").unwrap_or_default().join("AppData").join("Roaming")).join(APP)
    } else {
        set("XDG_DATA_HOME").filter(|d| d.is_absolute()).unwrap_or_else(|| home().join(".local/share")).join(APP)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(vars: &[(&str, &str)]) -> PathBuf {
        state_dir_from(&|name| vars.iter().find(|(k, _)| *k == name).map(|(_, v)| OsString::from(v)))
    }

    #[test]
    fn the_state_directory_is_the_systems_usual_folder_unless_overridden() {
        let home = [("HOME", "/home/kim"), ("APPDATA", r"C:\Users\kim\AppData\Roaming"), ("XDG_DATA_HOME", "/data/kim")];
        let usual = if cfg!(target_os = "macos") {
            PathBuf::from("/home/kim/Library/Application Support/RainbOS iPod Installer")
        } else if cfg!(windows) {
            PathBuf::from(r"C:\Users\kim\AppData\Roaming").join(APP)
        } else {
            PathBuf::from("/data/kim/RainbOS iPod Installer")
        };
        assert_eq!(dir(&home), usual);
        assert_eq!(dir(&[home[0], home[1], home[2], ("RAINBOW_INSTALLER_STATE", "/state")]), PathBuf::from("/state"));
        if cfg!(all(unix, not(target_os = "macos"))) {
            assert_eq!(dir(&home[..1]), PathBuf::from("/home/kim/.local/share/RainbOS iPod Installer"));
        }
    }
}
