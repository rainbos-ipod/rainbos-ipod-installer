//! Installing RainbOS on a player, as the app's Install does it: save a backup of the firmware area in the store
//! and check it, build the intended image from Apple's stock binary, the backup and the release's core, write it
//! with the intent record set and reread it, then copy the chosen extensions onto the data volume and make the
//! album art. A step that fails stops the install there, and the message says what happened, whether anything was
//! written, and where the backup is.
//!
//! An update whose player already holds the release's core, as read when it arrived, changes only the volume: the
//! firmware area is not opened, so there is no backup, no write and no password prompt.

use crate::model::Model;
use crate::release::Release;
use crate::stock::sha256_hex;
use crate::{backup, build, checks, intent, ops, store, volume};
use firmware_format::FormatError;
use injector::BlockDevice;
use player_volume::Volume;
use std::path::{Path, PathBuf};

/// The player's disk, as installing needs it. `platform::HostDisk` is a player in disk mode on this computer.
pub trait Disk {
    /// What the backup's record names as its source, such as `disk4`.
    fn name(&self) -> String;
    /// Opens the firmware area for reading and writing, which on a Mac asks the person for permission, with the
    /// start of the disk, its partition table, when the area is on a whole disk.
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String>;
    /// The data volume's folder, called once the firmware area is closed again.
    fn volume(&mut self) -> Result<PathBuf, String>;
    /// The data volume to read and write, called once the firmware area is closed again: the folder `volume`
    /// gives, unless the system can't mount it and the installer opens it itself, as Windows does an HFS+ volume.
    fn open_volume(&mut self) -> Result<Box<dyn Volume + Send>, String> {
        self.volume().map(|p| Box::new(p) as Box<dyn Volume + Send>)
    }
    /// Called by an install once the firmware area is open and before anything is written to it. A disk whose
    /// music volume the installer opens itself, as Windows does an HFS+ volume, opens it now for `open_volume` to
    /// give, finishing a change to it a pulled cable stopped, so a volume the installer can't write stops the install
    /// before the player's software changes. By default there is nothing to do: the system mounts the volume.
    fn ready_volume(&mut self) -> Result<(), String> {
        Ok(())
    }
}

pub struct Request<'a> {
    /// The device id the installer gave the player; the backup store and the intent record are keyed by it.
    pub player: &'a str,
    /// Apple's stock binary, already checked against the model entry.
    pub stock: &'a [u8],
    pub release: &'a Release,
    /// Every extension the player should have afterwards, by id.
    pub extensions: &'a [String],
    /// Installed extensions the update copies again: newer in the release, or newer on the player when the person
    /// chose the release's. An extension the player lacks, or whose version there is older, is copied anyway; any
    /// other is left as it is.
    pub update: &'a [String],
    /// The person agreed to replace Rockbox's loader.
    pub remove_rockbox: bool,
    /// The SHA-256 of the player's `osos` as read when it arrived, if it was read.
    pub osos_on_player: Option<&'a str>,
}

#[derive(Debug)]
pub struct Installed {
    /// The backup taken before writing, or `None` when the firmware area already held the release's core.
    pub backup: Option<PathBuf>,
    /// The SHA-256 of `osos` as the player now holds it.
    pub osos_sha256: String,
    pub version: String,
    /// Rockbox's loader is still in the firmware area.
    pub rockbox: bool,
    /// The album art, when Album Art was chosen.
    pub art: Option<Art>,
}

/// What making the album art came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Art {
    /// Albums, album and artist pairs, with a picture in their music files, and those without one.
    Made { with_art: usize, without_art: usize },
    /// Why it couldn't be made. The install still counts, and the extension shows its placeholder.
    Failed(String),
}

/// How far `run` has got: `done` of `steps(req)` finished and, while a step that counts is under way, how many of
/// its items, such as the albums the album art has read, are done of how many.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub count: Option<(usize, usize)>,
}

impl Progress {
    fn step(done: usize) -> Progress {
        Progress { done, count: None }
    }
}

/// The extension whose data the install makes.
pub const ALBUM_ART: &str = "album-art";

pub const SAVING: &str = "Saving a copy of your iPod's software";
pub const CHECKING_COPY: &str = "Checking the copy";
pub const PREPARING: &str = "Preparing RainbOS";
pub const WRITING: &str = "Writing RainbOS to your iPod and checking it";
/// The first step of an update that leaves the firmware area alone, done as soon as it starts.
pub const UNCHANGED: &str = "Your iPod's software already has this RainbOS, so it stays as it is";
pub const ADDING: &str = "Adding features to your iPod";
pub const ART: &str = "Making album art";

/// The steps `run` reports, in order. The step that copies extensions names those it updates.
pub fn steps(model: &Model, req: &Request) -> Vec<String> {
    let firmware: &[&str] = if writes_firmware(model, req) { &[SAVING, CHECKING_COPY, PREPARING, WRITING] } else { &[UNCHANGED] };
    let mut s: Vec<String> = firmware.iter().map(|f| f.to_string()).collect();
    let updated: Vec<&str> = req
        .update
        .iter()
        .filter(|id| req.extensions.contains(id))
        .filter_map(|id| req.release.extensions.iter().find(|e| &e.id == id).map(|e| e.name.as_str()))
        .collect();
    s.push(match updated.as_slice() {
        [] => ADDING.to_string(),
        [one] => format!("{ADDING} and updating {one}"),
        [rest @ .., last] => format!("{ADDING} and updating {} and {last}", rest.join(", ")),
    });
    if req.extensions.iter().any(|e| e == ALBUM_ART) {
        s.push(ART.to_string());
    }
    s
}

/// The release's core as `osos`, and its SHA-256.
fn core_osos(model: &Model, req: &Request) -> Option<String> {
    build::osos(model, req.stock, std::slice::from_ref(&req.release.core_patch)).ok().map(|o| sha256_hex(&o))
}

/// Whether installing `req` writes the firmware area: always, unless the player's `osos` is already the one the
/// release's core builds. Rockbox's loader lives in `osos`, so a player that has it always gets the write.
pub fn writes_firmware(model: &Model, req: &Request) -> bool {
    req.osos_on_player.is_none_or(|on| core_osos(model, req).is_none_or(|built| built != on))
}

const NOTHING: &str = "Nothing was written to your iPod.";

fn saved(path: &Path) -> String {
    format!("A copy of its software is saved on {} at {}.", crate::platform::THIS_COMPUTER, path.display())
}

/// Installs `req` on `disk`. `progress` is told how many of `steps(req)` are done, from 0, and while the album art
/// is made, how many albums it has read.
pub fn run(
    disk: &mut dyn Disk,
    model: &Model,
    state_dir: &Path,
    req: &Request,
    on_progress: &mut dyn FnMut(Progress),
) -> Result<Installed, String> {
    let progress = &mut |done| on_progress(Progress::step(done));
    let chosen = chosen(req)?;
    if let Some(p) = intent::pending(state_dir) {
        return Err(format!("Nothing was installed: {p}."));
    }
    progress(0);
    if !writes_firmware(model, req) {
        let volume = disk.open_volume().map_err(|e| format!("Your iPod's music volume isn't there: {e}. {NOTHING}"))?;
        progress(1);
        let osos_sha256 = req.osos_on_player.unwrap_or_default().to_string();
        let art = add_features(&*volume, req, &chosen, 1, on_progress)?;
        return Ok(Installed { backup: None, osos_sha256, version: req.release.version.clone(), rockbox: false, art });
    }

    let (backup_path, rockbox, osos_sha256) = {
        let (mut dev, head) =
            disk.open_firmware().map_err(|e| format!("Your iPod couldn't be opened for writing: {e}. {NOTHING}"))?;
        let dev = dev.as_mut();
        disk.ready_volume().map_err(|e| {
            format!("Your iPod's music volume can't be written: {e}. Your iPod's software wasn't changed.")
        })?;

        let path = store::new_backup(state_dir, req.player)
            .map_err(|e| format!("The copy of your iPod's software couldn't be saved: {e}. {NOTHING}"))?;
        ops::take_backup(state_dir, dev, &path, &disk.name(), head.as_deref(), model)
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
        let osos = firmware_format::parse_in(&image, model.sector())
            .ok()
            .and_then(|d| d.find("osos").map(|e| sha256_hex(&image[e.data()])));
        (path, checks::rockbox_loader_in(&image, model.sector())?, osos.unwrap_or_default())
    };

    let volume = disk.open_volume().map_err(|e| {
        format!("RainbOS is on your iPod, but its music volume didn't appear: {e}. Install again to add the features.")
    })?;
    let art = add_features(&*volume, req, &chosen, 4, on_progress)?;
    Ok(Installed { backup: Some(backup_path), osos_sha256, version: req.release.version.clone(), rockbox, art })
}

/// Sets `RainbOS/ext` to the chosen extensions, copying only those added or updated, makes `RainbOS/art`, records
/// the version and what the release offered, and makes the album art when Album Art is chosen. Each extension's saved settings, the `.set` files beside `ext`, are kept,
/// so an extension added back finds them. Reports steps from `done` on, and returns what the album art came to.
/// Album art that can't be made leaves an earlier `covers.bin` whole, since it is replaced only by a rename. Once
/// the new one is in place, what a player's Update Album Art left behind is deleted, since it is older.
fn add_features(
    volume: &dyn Volume,
    req: &Request,
    chosen: &[(&str, &Path)],
    done: usize,
    progress: &mut dyn FnMut(Progress),
) -> Result<Option<Art>, String> {
    let features = |e: String| format!("RainbOS is on your iPod, but adding the features stopped: {e}. Install again to add them.");
    volume::sweep(volume).map_err(features)?;
    volume::set_extensions(volume, chosen, req.update).map_err(features)?;
    volume::folder(volume, volume::ART_DIR).map_err(features)?;
    volume::put(volume, volume::VERSION_PATH, format!("{}\n", req.release.version).as_bytes()).map_err(features)?;
    let mut offered = volume::offered(volume);
    for e in &req.release.extensions {
        if !offered.contains(&e.id) {
            offered.push(e.id.clone());
        }
    }
    volume::put(volume, volume::OFFERED_PATH, (offered.join("\n") + "\n").as_bytes()).map_err(features)?;
    progress(Progress::step(done + 1));

    if !req.extensions.iter().any(|e| e == ALBUM_ART) {
        return Ok(None);
    }
    let mut albums = |read, of| progress(Progress { done: done + 1, count: Some((read, of)) });
    let made = album_art::build(volume, &mut albums).and_then(|(bytes, summary)| {
        volume::put(volume, album_art::COVERS_PATH, &bytes)?;
        album_art::remove_player_leftovers(volume)?;
        Ok(Art::Made { with_art: summary.entries, without_art: summary.without_art })
    });
    progress(Progress::step(done + 2));
    Ok(Some(made.unwrap_or_else(Art::Failed)))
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
