//! Device ids: the installer names each player on first contact with an id of its own, and keys backups and the
//! intent record by it rather than by the player's serial number. The record maps a hash of what identifies the
//! player, never the identifier itself, to the id it was given.

use crate::stock::sha256_hex;
use std::collections::BTreeMap;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "devices.json";

/// The id this computer gave the player that `fingerprint` identifies, giving it a new one on first contact.
pub fn id_for(state_dir: &Path, fingerprint: &str) -> Result<String, String> {
    let path = state_dir.join(FILE);
    let mut known: BTreeMap<String, String> = match std::fs::read_to_string(&path) {
        Ok(text) => serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => return Err(format!("{}: {e}", path.display())),
    };
    let key = sha256_hex(fingerprint.as_bytes());
    if let Some(id) = known.get(&key) {
        return Ok(id.clone());
    }
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let id = format!("ipod-{}", &sha256_hex(format!("{key}{nanos}{}", std::process::id()).as_bytes())[..12]);
    known.insert(key, id.clone());
    std::fs::create_dir_all(state_dir).map_err(|e| format!("{}: {e}", state_dir.display()))?;
    let json = serde_json::to_string_pretty(&known).expect("a map of strings serialises");
    std::fs::write(&path, json + "\n").map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> std::path::PathBuf {
        let d = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/test-devices-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn gives_a_player_the_same_id_every_time_and_another_player_its_own() {
        let d = dir("same");
        let first = id_for(&d, "000A27001C2D3E4F").unwrap();
        assert_eq!(id_for(&d, "000A27001C2D3E4F").unwrap(), first);
        assert_ne!(id_for(&d, "000A27009999AAAA").unwrap(), first);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keeps_no_serial_number_on_the_mac() {
        let d = dir("private");
        id_for(&d, "000A27001C2D3E4F").unwrap();
        let text = std::fs::read_to_string(d.join(FILE)).unwrap();
        assert!(!text.contains("000A27001C2D3E4F"));
        let _ = std::fs::remove_dir_all(&d);
    }
}
