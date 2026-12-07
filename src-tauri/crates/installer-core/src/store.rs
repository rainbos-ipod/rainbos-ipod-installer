//! The backup store: the backups the app takes, in the state directory under `backups/<device id>/`, one folder
//! per player, named by the id the installer gave it on first contact. Each firmware backup is a file the command
//! line's `backup` would write, with its sidecar, so `restore --backup` takes it as it is. A music database's backup,
//! taken before its sizes are repaired, sits beside them as `iTunesDB-<time>` with the same sidecar. Backups are
//! never overwritten or removed.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The folder that holds `player`'s backups. Refuses an id that could name anything but one folder.
pub fn dir(state_dir: &Path, player: &str) -> Result<PathBuf, String> {
    let fine = !player.is_empty() && player.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if !fine {
        return Err(format!("{player:?} is not a device id"));
    }
    Ok(state_dir.join("backups").join(player))
}

/// A path for a new backup of `player`, named by the time in UTC, such as `2026-12-06T194402Z.bin`, in a folder
/// that exists. No file is there yet.
pub fn new_backup(state_dir: &Path, player: &str) -> Result<PathBuf, String> {
    new_file(state_dir, player, "", ".bin")
}

/// A path for a new backup of `player`'s music database, such as `iTunesDB-2026-12-06T194402Z`, beside its
/// firmware backups.
pub fn new_database_backup(state_dir: &Path, player: &str) -> Result<PathBuf, String> {
    new_file(state_dir, player, "iTunesDB-", "")
}

fn new_file(state_dir: &Path, player: &str, prefix: &str, suffix: &str) -> Result<PathBuf, String> {
    let dir = dir(state_dir, player)?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stamp = utc(SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0));
    let mut n = 1;
    loop {
        let name = if n == 1 { format!("{prefix}{stamp}{suffix}") } else { format!("{prefix}{stamp}-{n}{suffix}") };
        let path = dir.join(name);
        if !path.exists() && !crate::backup::sidecar(&path).exists() {
            return Ok(path);
        }
        n += 1;
    }
}

/// `2026-12-06T194402Z` for a time in seconds since 1970.
fn utc(secs: u64) -> String {
    let (year, month, day, h, m, s) = civil(secs);
    format!("{year:04}-{month:02}-{day:02}T{h:02}{m:02}{s:02}Z")
}

/// `2026-12-06T19:44:02Z`, the ISO 8601 form a browser parses, for a time in seconds since 1970.
pub fn iso8601(secs: u64) -> String {
    let (year, month, day, h, m, s) = civil(secs);
    format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}Z")
}

/// Year, month, day, hour, minute and second in UTC for a time in seconds since 1970.
fn civil(secs: u64) -> (i64, i64, i64, u64, u64, u64) {
    let (days, rest) = ((secs / 86_400) as i64, secs % 86_400);
    // Days to a civil date, after Howard Hinnant's `civil_from_days`.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day, rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_a_backup_by_its_time_in_utc() {
        assert_eq!(utc(0), "1970-01-01T000000Z");
        assert_eq!(utc(1_796_586_242), "2026-12-06T194402Z");
        assert_eq!(utc(951_782_400), "2000-02-29T000000Z");
        assert_eq!(iso8601(1_796_586_242), "2026-12-06T19:44:02Z");
    }

    #[test]
    fn refuses_an_id_that_is_not_one_folder_name() {
        for bad in ["", "..", "a/b", "ipod-1/../../x"] {
            assert!(dir(Path::new("state"), bad).is_err(), "{bad}");
        }
        assert_eq!(dir(Path::new("state"), "ipod-0a1b2c").unwrap(), Path::new("state/backups/ipod-0a1b2c"));
    }
}
