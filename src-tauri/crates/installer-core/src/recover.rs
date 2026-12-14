//! Putting a player's saved software back. Two ways in share one write: recovering a player whose last install or
//! restore stopped part way, as the app's Unfinished screen does it, and putting back any copy in the player's
//! backup store, as the app offers a recognised player with backups. For an unfinished write, the intent record
//! names the player by its device id and the backup taken just before the write began, which is the player's
//! software as it was. Either way the backup is checked against the hash recorded when it was taken, written back
//! with the intent record set and reread, then the temporary files an interrupted copy left on the music volume are
//! deleted, or, when the person chooses, RainbOS's whole folder there. The music is never touched.

use crate::install::Disk;
use crate::model::{self, Model};
use crate::recognise::{self, Firmware, Refusal};
use crate::{backup, intent, ops, store, volume};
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
    /// Why RainbOS's folder couldn't be removed, when the person asked for it. The player is back as it was
    /// regardless.
    pub remove_problem: Option<String>,
}

/// A copy of a player's software in its backup store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    /// Its file name in the player's backup folder, which names it to `put_back`.
    pub name: String,
    /// When it was taken, in seconds since 1970, as its record says.
    pub taken_at_unix: u64,
    /// The player as the copy has it, or `None` when it isn't the supported build or doesn't check out.
    pub firmware: Option<Firmware>,
    /// Why it can't be written back, in words for the person, or `None` when it can.
    pub problem: Option<String>,
}

pub const CHECKING: &str = "Checking the saved copy";
pub const WRITING: &str = "Writing it back to your iPod and checking it";
pub const TIDYING: &str = "Tidying up your iPod's music volume";
pub const REMOVING: &str = "Removing the RainbOS folder from your iPod's music volume";

/// The steps `run` reports, in order.
pub const STEPS: [&str; 3] = [CHECKING, WRITING, TIDYING];

/// The steps `put_back` reports, in order: its last removes RainbOS's folder when the person chose that.
pub fn steps(remove_rainbos: bool) -> [&'static str; 3] {
    [CHECKING, WRITING, if remove_rainbos { REMOVING } else { TIDYING }]
}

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
    if record.model() != model.id {
        return Err(other_model(record.model(), model));
    }
    progress(0);
    let saved = checked(&record.backup, model)?;
    if saved.1.sha256 != record.backup_sha256 {
        return Err(format!(
            "The saved copy at {} isn't the one the install started from. {NOTHING}",
            record.backup.display()
        ));
    }
    write_back(disk, model, state_dir, player, &record.backup, saved.0, false, progress)
}

/// `player`'s saved copies of its software, newest first, each with what it holds or why it can't be written back.
/// A music database's backup beside them is not one.
pub fn saved(state_dir: &Path, player: &str, model: &Model) -> Vec<Saved> {
    let Ok(entries) = store::dir(state_dir, player).and_then(|d| std::fs::read_dir(d).map_err(|e| e.to_string())) else {
        return Vec::new();
    };
    let mut out: Vec<Saved> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "bin") && p.is_file())
        .map(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            match backup::load(&path) {
                Ok((_, record)) if record.model() != model.id => {
                    let problem = format!(
                        "It is a copy of the {}'s software, not this {}'s, so it can't be written back.",
                        model::name_of(record.model()),
                        model.name
                    );
                    Saved { name, taken_at_unix: record.taken_at_unix, firmware: None, problem: Some(problem) }
                }
                Ok((area, record)) => {
                    let firmware = recognise::firmware(&area, model).ok();
                    let problem = firmware.is_none().then(|| {
                        format!("It isn't {} as this app knows it, so it can't be written back.", model.build)
                    });
                    Saved { name, taken_at_unix: record.taken_at_unix, firmware, problem }
                }
                Err(_) => {
                    let taken = std::fs::read_to_string(backup::sidecar(&path))
                        .ok()
                        .and_then(|t| serde_json::from_str::<backup::Record>(&t).ok())
                        .map_or(0, |r| r.taken_at_unix);
                    let problem = "It has changed since it was saved, or its record is missing, so it can't be \
                                   trusted or written back."
                        .to_string();
                    Saved { name, taken_at_unix: taken, firmware: None, problem: Some(problem) }
                }
            }
        })
        .collect();
    // Two copies taken in the same second are named `<time>.bin` and `<time>-2.bin`, the longer name the newer.
    out.sort_by(|a, b| (b.taken_at_unix, b.name.len(), &b.name).cmp(&(a.taken_at_unix, a.name.len(), &a.name)));
    out
}

/// Writes back the copy called `name` in `player`'s backup store, whatever the player holds now, and deletes
/// RainbOS's folder from the music volume when `remove_rainbos` is set. `progress` is told how many of
/// `steps(remove_rainbos)` are done, from 0. Refuses a name that isn't one of the player's copies, a copy that no
/// longer hashes to what was recorded, and any restore while another player's install is unfinished, since the
/// intent record is that player's way back.
pub fn put_back(
    disk: &mut dyn Disk,
    model: &Model,
    state_dir: &Path,
    player: &str,
    name: &str,
    remove_rainbos: bool,
    progress: &mut dyn FnMut(usize),
) -> Result<Restored, String> {
    let plain = !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\']);
    let path = store::dir(state_dir, player).ok().filter(|_| plain).map(|d| d.join(name)).filter(|p| p.is_file());
    let Some(path) = path else {
        return Err(format!("{name:?} isn't one of this iPod's saved copies. {NOTHING}"));
    };
    if intent::pending(state_dir).is_some() && intent::read(state_dir).is_none_or(|r| r.target != player) {
        return Err(format!(
            "Another iPod's install stopped part way, and its saved copy must go back first. {NOTHING}"
        ));
    }
    progress(0);
    let (area, _) = checked(&path, model)?;
    write_back(disk, model, state_dir, player, &path, area, remove_rainbos, progress)
}

/// The backup at `path` and its record, refused when it no longer hashes as recorded or is another model's than
/// `model`.
fn checked(path: &Path, model: &Model) -> Result<(Vec<u8>, backup::Record), String> {
    let saved = backup::load(path)
        .map_err(|e| format!("The saved copy of your iPod's software doesn't check out: {e}. {NOTHING}"))?;
    if saved.1.model() != model.id {
        return Err(other_model(saved.1.model(), model));
    }
    Ok(saved)
}

/// The refusal of a saved copy of model `id`'s software for a player of `model`.
fn other_model(id: &str, model: &Model) -> String {
    format!("The saved copy is of the {}'s software, not this {}'s. {NOTHING}", model::name_of(id), model.name)
}

/// Writes the checked backup at `path` back with the intent record set, rereads it, then tidies the music volume.
/// Reports steps 1 to 3.
#[allow(clippy::too_many_arguments)]
fn write_back(
    disk: &mut dyn Disk,
    model: &Model,
    state_dir: &Path,
    player: &str,
    path: &Path,
    saved: Vec<u8>,
    remove_rainbos: bool,
    progress: &mut dyn FnMut(usize),
) -> Result<Restored, String> {
    progress(1);
    {
        let (mut dev, _) =
            disk.open_firmware().map_err(|e| format!("Your iPod couldn't be opened for writing: {e}. {NOTHING}"))?;
        ops::restore(state_dir, dev.as_mut(), path, player, model).map_err(|e| {
            format!(
                "Writing the saved copy back stopped: {e}. Your iPod won't start until it is written back. Keep it \
                 connected and choose Start again."
            )
        })?;
    }
    progress(2);

    let (mut version, mut tidy_problem, mut remove_problem) = (None, None, None);
    match disk.open_volume() {
        Ok(v) if remove_rainbos => remove_problem = volume::remove_all(&*v).err(),
        Ok(v) => (version, tidy_problem) = (volume::version(&*v), volume::sweep(&*v).err()),
        Err(e) if remove_rainbos => remove_problem = Some(e),
        Err(e) => tidy_problem = Some(e),
    }
    progress(3);
    Ok(Restored {
        backup: path.to_path_buf(),
        firmware: recognise::firmware(&saved, model),
        version,
        tidy_problem,
        remove_problem,
    })
}
