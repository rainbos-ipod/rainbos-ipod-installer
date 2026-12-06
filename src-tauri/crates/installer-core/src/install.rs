//! Installing RainbOS on a player, as the app's Install does it: save a backup of the firmware area in the store
//! and check it, build the intended image from Apple's stock binary, the backup and the release's core, write it
//! with the intent record set and reread it, then copy the chosen extensions onto the data volume and make the
//! album art. A step that fails stops the install there, and the message says what happened, whether anything was
//! written, and where the backup is.

use crate::model::Model;
use crate::release::Release;
use crate::{backup, build, checks, intent, ops, store, volume};
use firmware_format::FormatError;
use injector::BlockDevice;
use std::path::{Path, PathBuf};

/// The player's disk, as installing needs it. `attached::MacDisk` is a player in disk mode on this Mac.
pub trait Disk {
    /// What the backup's record names as its source, such as `disk4`.
    fn name(&self) -> String;
    /// Opens the firmware area for reading and writing, which on a Mac asks the person for permission, with the
    /// disk's sector 0 when the area is on a whole disk.
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String>;
    /// The data volume's folder, called once the firmware area is closed again.
    fn volume(&mut self) -> Result<PathBuf, String>;
}

pub struct Request<'a> {
    /// The device id the installer gave the player; the backup store and the intent record are keyed by it.
    pub player: &'a str,
    /// Apple's stock binary, already checked against the model entry.
    pub stock: &'a [u8],
    pub release: &'a Release,
    /// Every extension the player should have afterwards, by id.
    pub extensions: &'a [String],
    /// The person agreed to replace Rockbox's loader.
    pub remove_rockbox: bool,
}

#[derive(Debug)]
pub struct Installed {
    pub backup: PathBuf,
    pub version: String,
    /// Rockbox's loader is still in the firmware area.
    pub rockbox: bool,
    /// Why the album art couldn't be made, when Album Art was chosen and it couldn't. The install still counts.
    pub art_problem: Option<String>,
}

/// The extension whose data the install makes.
pub const ALBUM_ART: &str = "album-art";

pub const SAVING: &str = "Saving a copy of your iPod's software";
pub const CHECKING_COPY: &str = "Checking the copy";
pub const PREPARING: &str = "Preparing RainbOS";
pub const WRITING: &str = "Writing RainbOS to your iPod and checking it";
pub const ADDING: &str = "Adding features to your iPod";
pub const ART: &str = "Making album art for your music";

/// The steps `run` reports, in order.
pub fn steps(req: &Request) -> Vec<&'static str> {
    let mut s = vec![SAVING, CHECKING_COPY, PREPARING, WRITING, ADDING];
    if req.extensions.iter().any(|e| e == ALBUM_ART) {
        s.push(ART);
    }
    s
}

const NOTHING: &str = "Nothing was written to your iPod.";

fn saved(path: &Path) -> String {
    format!("A copy of its software is saved on this Mac at {}.", path.display())
}

/// Installs `req` on `disk`. `progress` is told how many of `steps(req)` are done, from 0.
pub fn run(
    disk: &mut dyn Disk,
    model: &Model,
    state_dir: &Path,
    req: &Request,
    progress: &mut dyn FnMut(usize),
) -> Result<Installed, String> {
    let chosen = chosen(req)?;
    if let Some(p) = intent::pending(state_dir) {
        return Err(format!("Nothing was installed: {p}."));
    }
    progress(0);

    let (backup_path, rockbox) = {
        let (mut dev, sector0) =
            disk.open_firmware().map_err(|e| format!("Your iPod couldn't be opened for writing: {e}. {NOTHING}"))?;
        let dev = dev.as_mut();

        let path = store::new_backup(state_dir, req.player)
            .map_err(|e| format!("The copy of your iPod's software couldn't be saved: {e}. {NOTHING}"))?;
        ops::take_backup(state_dir, dev, &path, &disk.name(), sector0.as_deref())
            .map_err(|e| format!("The copy of your iPod's software couldn't be saved: {e}. {NOTHING}"))?;
        progress(1);
        let (base, _) = backup::load(&path)
            .map_err(|e| format!("The copy of your iPod's software didn't check out: {e}. {NOTHING}"))?;
        progress(2);

        let version = &req.release.version;
        let kept = saved(&path);
        checks::player(&base, req.stock, model)
            .map_err(|e| format!("RainbOS {version} can't go on this iPod: {e}. {NOTHING} {kept}"))?;
        let image = build::build(model, req.stock, &base, std::slice::from_ref(&req.release.core_patch)).map_err(|e| {
            match e {
                build::BuildError::Format(FormatError::DoesNotFit { .. } | FormatError::TooLong { .. }) => {
                    format!("RainbOS {version} doesn't fit in this iPod's firmware area: {e}. {NOTHING} {kept}")
                }
                e => format!("RainbOS {version} couldn't be built for this iPod: {e}. {NOTHING} {kept}"),
            }
        })?;
        progress(3);

        if let Err(e) = ops::write_image(state_dir, dev, model, &path, &image, req.remove_rockbox, req.player) {
            return Err(if intent::pending(state_dir).is_some() {
                format!(
                    "Writing stopped part way: {e}. Your iPod won't start until its saved software is written back. \
                     {kept} Keep it connected and choose Start again."
                )
            } else {
                format!("The write was refused: {e}. {NOTHING} {kept}")
            });
        }
        progress(4);
        (path, checks::rockbox_loader(&image)?)
    };

    let volume = disk.volume().map_err(|e| {
        format!("RainbOS is on your iPod, but its music volume didn't appear: {e}. Install again to add the features.")
    })?;
    let features = |e: String| format!("RainbOS is on your iPod, but adding the features stopped: {e}. Install again to add them.");
    volume::sweep(&volume).map_err(features)?;
    volume::set_extensions(&volume, &chosen).map_err(features)?;
    volume::put(&volume, volume::VERSION_PATH, format!("{}\n", req.release.version).as_bytes()).map_err(features)?;
    progress(5);

    let mut art_problem = None;
    if req.extensions.iter().any(|e| e == ALBUM_ART) {
        let made = album_art::build(&volume).and_then(|(bytes, _)| volume::put(&volume, album_art::COVERS_PATH, &bytes));
        art_problem = made.err();
        progress(6);
    }
    Ok(Installed { backup: backup_path, version: req.release.version.clone(), rockbox, art_problem })
}

/// The chosen extensions' ids and containers, refusing one the release lacks or two that conflict.
fn chosen<'a>(req: &'a Request) -> Result<Vec<(&'a str, &'a Path)>, String> {
    let mut out = Vec::new();
    for id in req.extensions {
        let e = req.release.extensions.iter().find(|e| &e.id == id).ok_or_else(|| {
            format!("RainbOS {} has no feature called {id}. {NOTHING}", req.release.version)
        })?;
        if let Some(other) = req.release.extensions.iter().find(|o| e.conflicts.contains(&o.id) && req.extensions.contains(&o.id)) {
            return Err(format!("{} can't be installed with {}. {NOTHING}", e.name, other.name));
        }
        out.push((e.id.as_str(), e.container.as_path()));
    }
    Ok(out)
}
