//! The operations a person runs against a player or a file holding a firmware area: back up, write an intended
//! image, and restore a backup. Each one checks what it must before the injector moves a byte.

use crate::backup::{self, Record};
use crate::checks;
use crate::intent::{self, Intent};
use crate::model::Model;
use firmware_format::parse_in;
use injector::{BlockDevice, WriteReport};
use std::path::Path;

/// Reads the firmware area twice, refusing one whose reads disagree, and saves it as a backup of `model`'s.
pub fn take_backup(
    state_dir: &Path,
    dev: &mut dyn BlockDevice,
    out: &Path,
    source: &str,
    head: Option<&[u8]>,
    model: &Model,
) -> Result<Record, String> {
    // A backup of a half-written area cannot undo the write that left it so.
    if let Some(p) = intent::pending(state_dir) {
        return Err(p);
    }
    let area = injector::read_verified(dev).map_err(|e| e.to_string())?;
    backup::save(out, &area, source, head, Some(&model.id))
}

/// Writes `intended` over a player whose firmware area must still be exactly the backup at `backup_path`.
pub fn write_image(
    state_dir: &Path,
    dev: &mut dyn BlockDevice,
    model: &Model,
    backup_path: &Path,
    intended: &[u8],
    remove_rockbox: bool,
    target: &str,
) -> Result<WriteReport, String> {
    if let Some(p) = intent::pending(state_dir) {
        return Err(p);
    }
    let (saved, record) = backup::load(backup_path)?;
    record.check_model(model).map_err(|e| format!("the backup at {}: {e}", backup_path.display()))?;
    let current = injector::read_area(dev).map_err(|e| e.to_string())?;
    if current != saved {
        return Err("the firmware area has changed since this backup was taken; take a new backup".into());
    }
    let sector = model.sector();
    let dir = parse_in(intended, sector).map_err(|e| format!("the image to write is not a firmware area: {e}"))?;
    let (osos, _) = firmware_format::images_in(intended, sector).map_err(|e| format!("the image to write: {e}"))?;
    if osos.version != model.directory_version {
        return Err(format!("the image to write is not {}", model.build));
    }
    if !checks::same_aupd_in(intended, &current, sector)? {
        return Err("the image to write carries a different aupd from the player's; it was not built for this player".into());
    }
    if checks::rockbox_loader_in(&current, sector)? && !checks::rockbox_loader_in(intended, sector)? && !remove_rockbox {
        return Err(
            "the player has a Rockbox boot loader, and this write removes it; Rockbox will no longer start until \
             its loader is installed again. Pass --remove-rockbox to agree"
                .into(),
        );
    }
    let intent = Intent::new("write", target, backup_path, &record, model);
    run(state_dir, dev, &intent, &current, intended, dir.sector(), sector)
}

/// Writes a saved backup back over the player, whatever its firmware area holds now. Refuses a backup of another
/// model than `model`, the player's.
pub fn restore(
    state_dir: &Path,
    dev: &mut dyn BlockDevice,
    backup_path: &Path,
    target: &str,
    model: &Model,
) -> Result<WriteReport, String> {
    let (saved, record) = backup::load(backup_path)?;
    record.check_model(model).map_err(|e| format!("the backup at {}: {e}", backup_path.display()))?;
    let current = injector::read_area(dev).map_err(|e| e.to_string())?;
    let last = parse_in(&saved, model.sector()).map(|d| d.sector()).unwrap_or(0..0);
    let intent = Intent::new("restore", target, backup_path, &record, model);
    run(state_dir, dev, &intent, &current, &saved, last, model.sector())
}

impl Intent {
    fn new(operation: &str, target: &str, backup: &Path, record: &Record, model: &Model) -> Intent {
        Intent {
            operation: operation.into(),
            target: target.into(),
            backup: backup.to_path_buf(),
            backup_sha256: record.sha256.clone(),
            model: Some(model.id.clone()),
        }
    }
}

fn run(
    state_dir: &Path,
    dev: &mut dyn BlockDevice,
    intent: &Intent,
    current: &[u8],
    intended: &[u8],
    last: std::ops::Range<usize>,
    sector: usize,
) -> Result<WriteReport, String> {
    if intended.len() != current.len() {
        return Err(format!(
            "the firmware area is {} bytes and the image to write is {} bytes",
            current.len(),
            intended.len()
        ));
    }
    intent::begin(state_dir, intent)?;
    let report = injector::write_in(dev, current, intended, last, sector).map_err(|e| {
        format!("{e}. The intent record stays at {}; restore the backup to recover", intent::path(state_dir).display())
    })?;
    intent::clear(state_dir).map_err(|e| {
        format!("the {} completed and read back correctly, but {e}; delete it by hand", intent.operation)
    })?;
    Ok(report)
}
