//! Recovering a player whose last install or restore stopped part way, as the app's Unfinished screen does it. The
//! intent record names the player by its device id and the backup taken just before the write began, which is the
//! player's software as it was. Recovering checks that backup against the record, writes it back with the intent
//! record set and rereads it, then deletes the temporary files an interrupted copy left on the music volume.

use crate::install::Disk;
use crate::model::Model;
use crate::recognise::{self, Firmware, Refusal};
use crate::{backup, intent, ops, volume};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

/// An unfinished write the intent record remembers for one player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unfinished {
    /// The backup the write started from, which recovering writes back.
    pub backup: PathBuf,
    /// When the write began: when the intent record was written, in seconds since 1970.
    pub started_at_unix: u64,
}

#[derive(Debug)]
pub struct Restored {
    pub backup: PathBuf,
    /// The player as the backup has it.
    pub firmware: Result<Firmware, Refusal>,
    /// The RainbOS version recorded on the music volume, if any.
    pub version: Option<String>,
    /// Why the temporary files couldn't be deleted. The player is back as it was regardless, and the next install
    /// deletes them.
    pub tidy_problem: Option<String>,
}

pub const CHECKING: &str = "Checking the saved copy";
pub const WRITING: &str = "Writing it back to your iPod and checking it";
pub const TIDYING: &str = "Tidying up your iPod's music volume";

/// The steps `run` reports, in order.
pub const STEPS: [&str; 3] = [CHECKING, WRITING, TIDYING];

const NOTHING: &str = "Nothing was written to your iPod.";

/// The unfinished write the intent record names for `player`, or `None` when it names another player, or there is
/// none. A record that can't be read names no player.
pub fn unfinished(state_dir: &Path, player: &str) -> Option<Unfinished> {
    let record = intent::read(state_dir)?;
    if record.target != player {
        return None;
    }
    let written = std::fs::metadata(intent::path(state_dir)).and_then(|m| m.modified()).ok();
    let started_at_unix = written.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Some(Unfinished { backup: record.backup, started_at_unix })
}

/// Writes back the backup the intent record names for `player`. `progress` is told how many of `STEPS` are done,
/// from 0.
pub fn run(
    disk: &mut dyn Disk,
    model: &Model,
    state_dir: &Path,
    player: &str,
    progress: &mut dyn FnMut(usize),
) -> Result<Restored, String> {
    let Some(record) = intent::read(state_dir).filter(|r| r.target == player) else {
        return Err(format!("No unfinished install is recorded for this iPod. {NOTHING}"));
    };
    progress(0);

    let (saved, kept) = backup::load(&record.backup)
        .map_err(|e| format!("The saved copy of your iPod's software doesn't check out: {e}. {NOTHING}"))?;
    if kept.sha256 != record.backup_sha256 {
        return Err(format!(
            "The saved copy at {} isn't the one the install started from. {NOTHING}",
            record.backup.display()
        ));
    }
    progress(1);

    {
        let (mut dev, _) =
            disk.open_firmware().map_err(|e| format!("Your iPod couldn't be opened for writing: {e}. {NOTHING}"))?;
        ops::restore(state_dir, dev.as_mut(), &record.backup, player).map_err(|e| {
            format!(
                "Writing the saved copy back stopped: {e}. Your iPod won't start until it is written back. Keep it \
                 connected and choose Start again."
            )
        })?;
    }
    progress(2);

    let (version, tidy_problem) = match disk.volume() {
        Ok(v) => (volume::version(&v), volume::sweep(&v).err()),
        Err(e) => (None, Some(e)),
    };
    progress(3);
    Ok(Restored { backup: record.backup, firmware: recognise::firmware(&saved, model), version, tidy_problem })
}
