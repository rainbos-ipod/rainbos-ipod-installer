//! The seam's commands, answered from `installer-core`.

use crate::stock::{self, StockCheck, StockFile};
use installer_core::download;
use installer_core::install::{self, Disk, Installed};
use installer_core::intent;
use installer_core::model::{self, Model};
use installer_core::music;
use installer_core::on_player::{self, OnPlayer};
use installer_core::platform::{self, Host, HostDisk};
use installer_core::recover::{self, Restored};
use installer_core::release::{self, Release};
use installer_core::store;
use installer_core::watch::{Report, UsbDisk, Watcher};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

#[derive(Debug, Serialize, PartialEq)]
pub struct Download {
    pub label: String,
    pub url: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct SupportedModel {
    pub name: String,
    pub build: String,
    pub downloads: Vec<Download>,
}

impl From<&Model> for SupportedModel {
    fn from(m: &Model) -> Self {
        SupportedModel {
            name: m.name.clone(),
            build: m.build.clone(),
            downloads: m.stock_downloads.iter().map(|d| Download { label: d.label.clone(), url: d.url.clone() }).collect(),
        }
    }
}

/// Every model the app offers (`model::offered`): its name, build and Apple's links to the stock firmware.
#[tauri::command]
pub fn supported_models() -> Vec<SupportedModel> {
    model::offered().iter().map(SupportedModel::from).collect()
}

/// The players' watch: one thread looks at the computer every second and sends each change to every window that
/// watches, so a window that watches twice, as React does in development, never makes the system ask twice.
#[derive(Default)]
pub struct Watchers(Arc<Mutex<Subscribers>>);

#[derive(Default)]
struct Subscribers {
    channels: HashMap<u32, Channel<Option<Report>>>,
    next: u32,
    current: Option<Report>,
    /// The attached player's disk, which an install opens.
    disk: Option<UsbDisk>,
    /// The last player id and model seen, so `find_backups` still finds saved copies right after an auto-eject.
    last_model: Option<(String, Model)>,
    started: bool,
}

impl Subscribers {
    fn publish(&mut self, report: Option<Report>) {
        if let Some(r) = &report {
            if let Some(m) = r.entry(&model::offered()).cloned() {
                self.last_model = Some((r.player.id.clone(), m));
            }
        }
        self.current = report.clone();
        for c in self.channels.values() {
            let _ = c.send(report.clone());
        }
    }
}

const LOOK_EVERY: Duration = Duration::from_secs(1);

/// Reports the attached player now and every time one arrives or leaves. Returns the id `unwatch_player` takes.
#[tauri::command]
pub fn watch_player(on_change: Channel<Option<Report>>, watchers: State<Watchers>) -> u32 {
    let mut s = watchers.0.lock().expect("the watchers' lock");
    let id = s.next;
    s.next += 1;
    let _ = on_change.send(s.current.clone());
    s.channels.insert(id, on_change);
    if !s.started {
        s.started = true;
        let shared = Arc::clone(&watchers.0);
        std::thread::spawn(move || {
            let mut watcher = Watcher::new(Host, model::offered(), intent::state_dir());
            loop {
                watcher.poll(&mut |report| shared.lock().expect("the watchers' lock").publish(report));
                shared.lock().expect("the watchers' lock").disk = watcher.disk().cloned();
                std::thread::sleep(LOOK_EVERY);
            }
        });
    }
    id
}

#[tauri::command]
pub fn unwatch_player(id: u32, watchers: State<Watchers>) {
    watchers.0.lock().expect("the watchers' lock").channels.remove(&id);
}

fn memory_dir(app: &AppHandle) -> Result<PathBuf, String> {
    app.path().app_config_dir().map_err(|e| e.to_string())
}

/// The model entry the watcher picked for the attached player, or none while no supported player is attached. The
/// report is published before the watcher hands over the disk, so this needs no disk.
fn attached_model(shared: &Mutex<Subscribers>, id: Option<&str>) -> Option<Model> {
    let s = shared.lock().expect("the watchers' lock");
    s.current.as_ref().filter(|r| id.is_none_or(|id| r.player.id == id)).and_then(|r| r.entry(&model::offered()).cloned())
}

/// The entry of the player `report` describes.
fn entry_of(report: &Report) -> Result<Model, String> {
    let unsupported = || "RainbOS doesn't support this iPod. Nothing was written to it.".to_string();
    report.entry(&model::offered()).cloned().ok_or_else(unsupported)
}

const NOT_CONNECTED: &str = "Your iPod isn't connected any more. Nothing was written to it.";

/// Apple's file for the attached player's model, remembered from an earlier run or found in Downloads. Async, as
/// every command that reads files is, so it runs off the main thread and the window keeps drawing.
#[tauri::command]
pub async fn find_stock(app: AppHandle, watchers: State<'_, Watchers>) -> Result<Option<StockFile>, String> {
    let Some(model) = attached_model(&watchers.0, None) else { return Ok(None) };
    let downloads = app.path().download_dir().map_err(|e| e.to_string())?;
    Ok(stock::find(&downloads, &model, &memory_dir(&app)?))
}

/// The open dialog, starting in Downloads; the chosen path, or none when the person cancels. Any file can be
/// chosen, since the plain firmware binary has no extension, and `check_stock` judges it.
#[tauri::command]
pub async fn choose_stock_file(app: AppHandle) -> Option<String> {
    let mut dialog = app.dialog().file().set_title("Choose Apple's software for your iPod");
    if let Ok(downloads) = app.path().download_dir() {
        dialog = dialog.set_directory(downloads);
    }
    dialog.blocking_pick_file().and_then(|p| p.into_path().ok()).map(|p| p.to_string_lossy().into_owned())
}

/// Judges a chosen or dropped file against the attached player's model, and remembers it when it is right.
#[tauri::command]
pub async fn check_stock(app: AppHandle, path: String, watchers: State<'_, Watchers>) -> Result<StockCheck, String> {
    let model = attached_model(&watchers.0, None).ok_or(NOT_CONNECTED)?;
    Ok(stock::check(Path::new(&path), &model, &memory_dir(&app)?))
}

/// Opens one of the model entries' links to Apple's software, or a page of the app's own releases, in the person's
/// browser, and nothing else.
#[tauri::command]
pub fn open_link(app: AppHandle, url: String) -> Result<(), String> {
    if !model::offered().iter().any(|m| stock::is_apple_link(&url, m)) && !is_release_page(&url) {
        return Err(format!("{url} is not one of Apple's links for this iPod or a release of this app"));
    }
    app.opener().open_url(url, None::<&str>).map_err(|e| e.to_string())
}

const RELEASES: &str = "https://github.com/rainbos-ipod/rainbos-ipod-installer/releases";

/// The app's releases page, or one of its releases, where an update's notes and files are.
fn is_release_page(url: &str) -> bool {
    url.strip_prefix(RELEASES).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

#[derive(Debug, Serialize, PartialEq)]
pub struct Card {
    pub name: String,
    pub description: String,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct MenuItem {
    pub menu: String,
    pub after: String,
    pub label: String,
}

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Extension {
    pub id: String,
    pub name: String,
    pub description: String,
    #[serde(rename = "where")]
    pub place: String,
    pub ready: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub menu_item: Option<MenuItem>,
    pub conflicts: Vec<String>,
    /// The version its container carries; none for one built before versions.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

#[derive(Debug, Serialize, PartialEq)]
pub struct ReleaseView {
    pub version: String,
    pub core: Card,
    pub extensions: Vec<Extension>,
}

impl From<Release> for ReleaseView {
    fn from(r: Release) -> Self {
        ReleaseView {
            version: r.version,
            core: Card { name: r.core.name, description: r.core.description },
            extensions: r
                .extensions
                .into_iter()
                .map(|e| Extension {
                    id: e.id,
                    name: e.name,
                    description: e.description,
                    place: e.place,
                    // Everything a release holds is built; "Soon" is only the mock's.
                    ready: true,
                    menu_item: e.menu_item.map(|m| MenuItem { menu: m.menu, after: m.after, label: m.label }),
                    conflicts: e.conflicts,
                    version: e.version.map(|v| v.to_string()),
                })
                .collect(),
        }
    }
}

/// Where the release to install comes from.
#[derive(Debug, PartialEq)]
enum ReleaseFrom {
    Folder(PathBuf),
    GitHub,
}

/// `RAINBOS_RELEASE` names a release folder, as rainbos-tools' `release.py` writes it, or `github`. Unset, a
/// development build uses the folder that tool writes in the model's firmware repository beside this repository when
/// there is one, and every other build downloads the newest release from GitHub.
fn release_from(setting: Option<std::ffi::OsString>, development: bool, beside: &Path) -> ReleaseFrom {
    match setting {
        Some(s) if s == "github" => ReleaseFrom::GitHub,
        Some(dir) => ReleaseFrom::Folder(PathBuf::from(dir)),
        None if development && beside.exists() => ReleaseFrom::Folder(beside.to_path_buf()),
        None => ReleaseFrom::GitHub,
    }
}

/// The release for `model`.
fn load_release(model: &Model) -> Result<Release, String> {
    // src-tauri/crates/app, up to the folder that holds this repository and the model's firmware repository.
    let beside = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../../..")
        .join(&model.firmware_repository)
        .join("build/release");
    let result = match release_from(std::env::var_os("RAINBOS_RELEASE"), cfg!(debug_assertions), &beside) {
        ReleaseFrom::Folder(dir) => release::read_for(&dir, model),
        ReleaseFrom::GitHub => download::release(
            &download::Source::github(),
            &intent::state_dir().join("downloads"),
            env!("CARGO_PKG_VERSION"),
            model,
        ),
    };
    result.map_err(|e| e.to_string())
}

/// The release the person was last shown, with the id of the model it is for, which an install on that model then
/// uses, so it installs what they chose from.
#[derive(Default)]
pub struct Releases(Arc<Mutex<Option<(String, Release)>>>);

/// The release last read for `model`, or a fresh one when none has been, or the last was another model's.
fn current_release(releases: &Mutex<Option<(String, Release)>>, model: &Model) -> Result<Release, String> {
    if let Some(r) = shown_release(&releases.lock().expect("the release's lock"), model) {
        return Ok(r);
    }
    let r = load_release(model)?;
    *releases.lock().expect("the release's lock") = Some((model.id.clone(), r.clone()));
    Ok(r)
}

/// The release kept in `kept` when it is `model`'s.
fn shown_release(kept: &Option<(String, Release)>, model: &Model) -> Option<Release> {
    kept.as_ref().filter(|(id, _)| *id == model.id).map(|(_, r)| r.clone())
}

/// The release to install on the attached player: the core's card and the extensions a person can choose,
/// downloaded from GitHub and checked, or read from a local folder in development.
#[tauri::command]
pub async fn read_release(releases: State<'_, Releases>, watchers: State<'_, Watchers>) -> Result<ReleaseView, String> {
    let model = attached_model(&watchers.0, None).ok_or(NOT_CONNECTED)?;
    let shared = Arc::clone(&releases.0);
    tauri::async_runtime::spawn_blocking(move || {
        let r = load_release(&model);
        *shared.lock().expect("the release's lock") = r.as_ref().ok().map(|r| (model.id.clone(), r.clone()));
        r.map(ReleaseView::from)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The seam's `InstallRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallRequest {
    pub player_id: String,
    pub stock_path: String,
    pub extensions: Vec<String>,
    /// Installed extensions to copy again from the release; see `install::Request::update`.
    #[serde(default)]
    pub update: Vec<String>,
    pub remove_rockbox: bool,
}

/// The seam's `Progress`: `done` of `steps` finished, and the step under way's count when it has one.
#[derive(Debug, Clone, Serialize)]
pub struct Progress {
    pub steps: Vec<String>,
    pub done: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub count: Option<Count>,
}

/// The seam's `Count`: `done` of `total` of what a step counts, such as albums.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Count {
    pub done: usize,
    pub total: usize,
    pub unit: String,
}

/// The seam's `Art`: what the album art came to.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "lowercase", rename_all_fields = "camelCase", tag = "kind")]
pub enum ArtView {
    Made { with_art: usize, without_art: usize },
    Failed { problem: String },
}

impl From<&install::Art> for ArtView {
    fn from(a: &install::Art) -> ArtView {
        match a {
            install::Art::Made { with_art, without_art } => ArtView::Made { with_art: *with_art, without_art: *without_art },
            install::Art::Failed(p) => ArtView::Failed { problem: p.clone() },
        }
    }
}

/// The seam's `Outcome`.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub art: Option<ArtView>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub eject_failed: Option<bool>,
}

impl Outcome {
    fn from<T>(result: Result<T, String>) -> Outcome {
        match result {
            Ok(_) => Outcome { ok: true, message: None, art: None, note: None, eject_failed: None },
            Err(m) => Outcome { ok: false, message: Some(m), art: None, note: None, eject_failed: None },
        }
    }
}

/// A restore that wrote the copy back worked, even when the RainbOS folder stayed or the eject failed; those
/// become a note, with why.
fn restore_outcome(result: Result<(Option<String>, Option<String>), String>) -> Outcome {
    match result {
        Ok((left, eject_err)) => {
            let mut notes = Vec::new();
            if let Some(why) = left {
                notes.push(format!("The RainbOS folder couldn't be removed ({why}). You can delete it in {}.", platform::FILE_MANAGER));
            }
            let eject_failed = eject_err.is_some().then_some(true);
            if let Some(why) = eject_err {
                notes.push(why);
            }
            let note = (!notes.is_empty()).then(|| notes.join("\n\n"));
            Outcome { note, eject_failed, ..Outcome::from(Ok(())) }
        }
        Err(m) => Outcome::from::<()>(Err(m)),
    }
}

/// How often a step's count is sent at most, so thousands of albums don't flood the window.
const COUNT_EVERY: Duration = Duration::from_millis(100);

/// The player as it is after an install: RainbOS at the release's version, its `osos` as written, and Rockbox's
/// loader only if kept.
fn after_install(mut report: Report, done: &Installed) -> Report {
    report.player.rainbos = Some(done.version.clone());
    report.player.rockbox = done.rockbox;
    report.player.osos_sha256 = Some(done.osos_sha256.clone());
    report
}

/// The player's `osos` as last read or written, only while it is reported as running RainbOS, so a report a
/// restore left behind never lets an install skip the firmware.
fn osos_on_player(report: &Report) -> Option<&str> {
    report.player.rainbos.as_ref().and(report.player.osos_sha256.as_deref())
}

/// What RainbOS left on the attached player's music volume: its extensions, those offered before, and what the
/// player wrote at its last start.
#[tauri::command]
pub async fn read_installed(player_id: String, watchers: State<'_, Watchers>) -> Result<OnPlayer, String> {
    let (_, disk) = attached(&watchers.0, &player_id)?;
    let volume = platform::mount_point(&disk.bsd).ok_or(
        "Your iPod's music volume isn't mounted, so we can't see which features it has. Unplug it and plug it in again.",
    )?;
    on_player::read(&volume)
}

/// The seam's `MusicCheck`: how many tracks the music database lists, how many record a size that isn't their
/// file's, how many files are missing or listed by no track, and whether Apple's sync wrote it after RainbOS.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MusicCheckView {
    pub tracks: usize,
    pub wrong_sizes: usize,
    pub missing: usize,
    pub unlisted: usize,
    pub apple_sync: bool,
}

impl From<&music::Check> for MusicCheckView {
    fn from(c: &music::Check) -> Self {
        MusicCheckView {
            tracks: c.tracks,
            wrong_sizes: c.wrong.len(),
            missing: c.missing.len(),
            unlisted: c.unlisted.len(),
            apple_sync: c.apple_sync,
        }
    }
}

/// The seam's `MusicRepair`.
#[derive(Debug, Serialize, PartialEq)]
pub struct MusicRepairView {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl From<Result<music::Repaired, String>> for MusicRepairView {
    fn from(r: Result<music::Repaired, String>) -> Self {
        match r {
            Ok(done) => MusicRepairView { ok: true, fixed: Some(done.fixed), message: None },
            Err(m) => MusicRepairView { ok: false, fixed: None, message: Some(m) },
        }
    }
}

fn music_volume(shared: &Mutex<Subscribers>, player_id: &str) -> Result<PathBuf, String> {
    let (_, disk) = attached(shared, player_id)?;
    platform::mount_point(&disk.bsd)
        .ok_or_else(|| "Your iPod's music volume isn't mounted. Unplug it and plug it in again.".to_string())
}

/// Compares the attached player's music database with its music files. Only reads.
#[tauri::command]
pub async fn check_music(player_id: String, watchers: State<'_, Watchers>) -> Result<MusicCheckView, String> {
    let volume = music_volume(&watchers.0, &player_id)?;
    tauri::async_runtime::spawn_blocking(move || music::check(&volume).map(|c| MusicCheckView::from(&c)))
        .await
        .map_err(|e| e.to_string())?
}

/// Sets each track's size in the attached player's music database to its file's, after a backup in the player's
/// backups folder. Writes nothing when every size matches.
#[tauri::command]
pub async fn repair_music(player_id: String, watchers: State<'_, Watchers>) -> Result<MusicRepairView, String> {
    let volume = match music_volume(&watchers.0, &player_id) {
        Ok(v) => v,
        Err(m) => return Ok(MusicRepairView::from(Err(m))),
    };
    tauri::async_runtime::spawn_blocking(move || {
        let done = music::repair(&volume, &intent::state_dir(), &player_id);
        if let Ok(music::Repaired { backup: Some(b), fixed }) = &done {
            eprintln!("set {fixed} sizes in the music database; the old one is at {}", b.display());
        }
        MusicRepairView::from(done)
    })
    .await
    .map_err(|e| e.to_string())
}

/// True when the attached player already holds the firmware the release builds from Apple's file at
/// `stock_path`, so installing changes only its features and never opens the firmware area.
#[tauri::command]
pub async fn core_is_current(
    player_id: String,
    stock_path: String,
    watchers: State<'_, Watchers>,
    releases: State<'_, Releases>,
) -> Result<bool, String> {
    let Ok((report, _)) = attached(&watchers.0, &player_id) else { return Ok(false) };
    let model = entry_of(&report)?;
    let stock = stock::load(Path::new(&stock_path), &model)?;
    let release = current_release(&releases.0, &model)?;
    let req = install::Request {
        player: &player_id,
        stock: &stock,
        release: &release,
        extensions: &[],
        update: &[],
        remove_rockbox: false,
        osos_on_player: osos_on_player(&report),
    };
    Ok(!install::writes_firmware(&model, &req))
}

/// Backs up, builds, writes and copies the extensions onto the attached player, streaming progress, then
/// reports the player as it is now to every window that watches. The write asks the system for permission first.
#[tauri::command]
pub async fn install(
    request: InstallRequest,
    on_progress: Channel<Progress>,
    watchers: State<'_, Watchers>,
    releases: State<'_, Releases>,
) -> Result<Outcome, String> {
    let shared = Arc::clone(&watchers.0);
    let releases = Arc::clone(&releases.0);
    tauri::async_runtime::spawn_blocking(move || match install_now(&request, &on_progress, &shared, &releases) {
        Ok((art, eject_err)) => Outcome {
            art: art.as_ref().map(ArtView::from),
            eject_failed: eject_err.is_some().then_some(true),
            note: eject_err,
            ..Outcome::from(Ok(()))
        },
        Err(m) => Outcome::from::<()>(Err(m)),
    })
    .await
        .map_err(|e| e.to_string())
}

/// The attached player's report and disk, when it is the player `id` names.
fn attached(shared: &Mutex<Subscribers>, id: &str) -> Result<(Report, UsbDisk), String> {
    let s = shared.lock().expect("the watchers' lock");
    match (s.current.clone().filter(|r| r.player.id == id), s.disk.clone()) {
        (Some(report), Some(disk)) => Ok((report, disk)),
        _ => Err(NOT_CONNECTED.into()),
    }
}

fn install_now(
    request: &InstallRequest,
    on_progress: &Channel<Progress>,
    shared: &Mutex<Subscribers>,
    releases: &Mutex<Option<(String, Release)>>,
) -> Result<(Option<install::Art>, Option<String>), String> {
    let (report, disk) = attached(shared, &request.player_id)?;
    let model = entry_of(&report)?;
    let stock = stock::load(Path::new(&request.stock_path), &model)?;
    let release = current_release(releases, &model)?;
    let req = install::Request {
        player: &request.player_id,
        stock: &stock,
        release: &release,
        extensions: &request.extensions,
        update: &request.update,
        remove_rockbox: request.remove_rockbox,
        osos_on_player: osos_on_player(&report),
    };
    let steps = install::steps(&model, &req);
    let mut last_count: Option<std::time::Instant> = None;
    let mut progress = |p: install::Progress| {
        if let Some((read, of)) = p.count {
            if read < of && last_count.is_some_and(|t| t.elapsed() < COUNT_EVERY) {
                return;
            }
            last_count = Some(std::time::Instant::now());
        }
        let count = p.count.map(|(done, total)| Count { done, total, unit: "albums".into() });
        let _ = on_progress.send(Progress { steps: steps.clone(), done: p.done, count });
    };
    let mut target = HostDisk::new(&disk.bsd, model.clone());
    let done = install::run(&mut target, &model, &intent::state_dir(), &req, &mut progress)?;
    if let Some(install::Art::Failed(why)) = &done.art {
        eprintln!("album art was not made: {why}");
    }
    shared.lock().expect("the watchers' lock").publish(Some(after_install(report, &done)));
    let eject_err = target.eject().err();
    Ok((done.art, eject_err))
}

/// The seam's `Unfinished`.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UnfinishedView {
    /// When the write began, in ISO 8601.
    pub started_at: String,
}

/// The intent record's unfinished install for this player, or none. Another player's unfinished install is never
/// offered here, since its backup is not this player's software.
#[tauri::command]
pub async fn find_unfinished(player_id: String) -> Option<UnfinishedView> {
    recover::unfinished(&intent::state_dir(), &player_id).map(|u| UnfinishedView { started_at: store::iso8601(u.started_at_unix) })
}

/// The folder on this computer that holds `player_id`'s backups, for the warning before a write. Refuses an id that
/// isn't one.
#[tauri::command]
pub fn backup_folder(player_id: String) -> Result<String, String> {
    let dir = store::dir(&intent::state_dir(), &player_id)?;
    Ok(shown_folder(&dir))
}

/// A folder as the person would type it: with the home folder written as ~, except on Windows, where ~ means
/// nothing and the whole path is clearer.
fn shown_folder(dir: &Path) -> String {
    #[cfg(windows)]
    return dir.display().to_string();
    #[cfg(not(windows))]
    return home_as_tilde(dir, std::env::var_os("HOME").map(PathBuf::from).as_deref());
}

/// `path` with the home folder written as ~, as a person reads it in Finder's Go to Folder or a terminal.
#[cfg(not(windows))]
fn home_as_tilde(path: &Path, home: Option<&Path>) -> String {
    match home.filter(|h| !h.as_os_str().is_empty()).and_then(|h| path.strip_prefix(h).ok()) {
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}

/// The player as it is after a restore: as the backup has it, judged as the watcher judges a player.
fn after_restore(mut report: Report, done: &Restored) -> Report {
    match &done.firmware {
        Ok(f) => {
            report.player.rockbox = f.rockbox;
            report.player.rainbos =
                (!f.stock_osos && !f.rockbox).then(|| done.version.clone().unwrap_or_else(|| "unknown".into()));
            report.player.osos_sha256 = Some(f.osos_sha256.clone());
            report.refusal = None;
        }
        Err(r) => {
            report.player.osos_sha256 = None;
            report.refusal = Some(r.clone());
        }
    }
    report.reading = false;
    report
}

/// The seam's `Backup`: a saved copy of the player's software, by its file name in the backup store.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BackupView {
    pub id: String,
    /// When it was taken, in ISO 8601.
    pub taken_at: String,
    /// "apple", "rockbox" or "rainbos", or none when it can't be written back.
    pub holds: Option<&'static str>,
    pub problem: Option<String>,
}

impl From<&recover::Saved> for BackupView {
    fn from(s: &recover::Saved) -> Self {
        let holds = s.firmware.as_ref().map(|f| match (f.rockbox, f.stock_osos) {
            (true, _) => "rockbox",
            (false, true) => "apple",
            (false, false) => "rainbos",
        });
        BackupView { id: s.name.clone(), taken_at: store::iso8601(s.taken_at_unix), holds, problem: s.problem.clone() }
    }
}

/// The saved copies of the attached (or just-ejected) player's software on this computer, newest first, judged
/// against its model.
#[tauri::command]
pub async fn find_backups(player_id: String, watchers: State<'_, Watchers>) -> Result<Vec<BackupView>, String> {
    let model = attached_model(&watchers.0, Some(&player_id)).or_else(|| {
        watchers.0.lock().expect("the watchers' lock").last_model.as_ref().filter(|(id, _)| id == &player_id).map(|(_, m)| m.clone())
    });
    let Some(model) = model else { return Ok(vec![]) };
    Ok(tauri::async_runtime::spawn_blocking(move || {
        let saved = recover::saved(&intent::state_dir(), &player_id, &model);
        saved.iter().map(BackupView::from).collect()
    })
    .await
    .unwrap_or_default())
}

/// Retries ejecting the attached player without writing anything, when an automatic eject after a write failed.
#[tauri::command]
pub async fn eject_player(player_id: String, watchers: State<'_, Watchers>) -> Result<Outcome, String> {
    let shared = Arc::clone(&watchers.0);
    tauri::async_runtime::spawn_blocking(move || {
        let (report, disk) = match attached(&shared, &player_id) {
            Ok(v) => v,
            Err(_) => return Outcome::from(Ok(())),
        };
        let model = match entry_of(&report) {
            Ok(m) => m,
            Err(m) => return Outcome::from::<()>(Err(m)),
        };
        let mut target = HostDisk::new(&disk.bsd, model);
        match target.eject() {
            Ok(()) => Outcome::from(Ok(())),
            Err(e) => Outcome { note: Some(e), eject_failed: Some(true), ..Outcome::from(Ok(())) },
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// The seam's `RestoreRequest`.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreRequest {
    pub player_id: String,
    /// The saved copy to write back, or none for the one the player's unfinished install started from.
    pub backup: Option<String>,
    pub remove_rainbos: bool,
}

/// Writes a saved copy back over the attached player, the one named or the one its unfinished install started from,
/// streaming progress, then reports the player as it is now to every window that watches. The write asks the system
/// for permission first.
#[tauri::command]
pub async fn restore_backup(
    request: RestoreRequest,
    on_progress: Channel<Progress>,
    watchers: State<'_, Watchers>,
) -> Result<Outcome, String> {
    let shared = Arc::clone(&watchers.0);
    tauri::async_runtime::spawn_blocking(move || restore_outcome(restore_now(&request, &on_progress, &shared)))
        .await
        .map_err(|e| e.to_string())
}

/// Writes back, then answers why the RainbOS folder stayed (if asked to remove) and why eject failed (if it did).
fn restore_now(
    request: &RestoreRequest,
    on_progress: &Channel<Progress>,
    shared: &Mutex<Subscribers>,
) -> Result<(Option<String>, Option<String>), String> {
    let player = request.player_id.as_str();
    let (report, disk) = attached(shared, player)?;
    let model = entry_of(&report)?;
    let steps: Vec<String> = match request.backup {
        Some(_) => recover::steps(request.remove_rainbos).to_vec(),
        None => recover::STEPS.to_vec(),
    }
    .into_iter()
    .map(String::from)
    .collect();
    let mut progress = |done| {
        let _ = on_progress.send(Progress { steps: steps.clone(), done, count: None });
    };
    let mut target = HostDisk::new(&disk.bsd, model.clone());
    let state = intent::state_dir();
    let done = match &request.backup {
        Some(name) => recover::put_back(&mut target, &model, &state, player, name, request.remove_rainbos, &mut progress)?,
        None => recover::run(&mut target, &model, &state, player, &mut progress)?,
    };
    if let Some(why) = &done.tidy_problem {
        eprintln!("the music volume's temporary files were not deleted: {why}");
    }
    shared.lock().expect("the watchers' lock").publish(Some(after_restore(report, &done)));
    let eject_err = target.eject().err();
    Ok((done.remove_problem.clone(), eject_err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use installer_core::patch::Patch;
    use installer_core::release::{Card, Extension, MenuItem};
    use serde_json::json;

    #[test]
    fn only_the_apps_own_releases_open_beside_apples_links() {
        assert!(is_release_page("https://github.com/rainbos-ipod/rainbos-ipod-installer/releases/tag/v0.7.0"));
        assert!(is_release_page("https://github.com/rainbos-ipod/rainbos-ipod-installer/releases"));
        assert!(!is_release_page("https://github.com/rainbos-ipod/rainbos-ipod-installer/releases.evil.example/x"));
        assert!(!is_release_page("https://github.com/someone/else/releases/tag/v1"));
        assert!(!is_release_page("http://github.com/rainbos-ipod/rainbos-ipod-installer/releases"));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_backup_folder_is_named_from_the_home_folder() {
        let home = Path::new("/Users/kim");
        let dir = store::dir(&home.join("Library/Application Support/RainbOS iPod Installer"), "ipod-0a1b2c").unwrap();
        assert_eq!(home_as_tilde(&dir, Some(home)), "~/Library/Application Support/RainbOS iPod Installer/backups/ipod-0a1b2c");
        assert_eq!(home_as_tilde(Path::new("/state/backups/p"), Some(home)), "/state/backups/p");
        assert_eq!(home_as_tilde(Path::new("/state/backups/p"), None), "/state/backups/p");
        assert!(backup_folder("../etc".into()).is_err());
    }

    fn extension(id: &str, name: &str, menu_item: Option<MenuItem>, conflicts: &[&str]) -> Extension {
        Extension {
            id: id.into(),
            name: name.into(),
            description: "Does a thing.".into(),
            place: "Music › Album Artists".into(),
            menu_item,
            conflicts: conflicts.iter().map(|c| c.to_string()).collect(),
            sites: vec![],
            container: PathBuf::from("album-artists.rbx"),
            version: None,
        }
    }

    #[test]
    fn a_release_reaches_the_screen_in_the_seams_shape() {
        let release = Release {
            version: "0.1".into(),
            core: Card { name: "RainbOS".into(), description: "Fixes.".into() },
            core_patch: Patch { name: "core".into(), description: String::new(), stock_sha256: String::new(), writes: vec![] },
            extensions: vec![
                extension(
                    "album-artists",
                    "Album Artists",
                    Some(MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() }),
                    &[],
                ),
                Extension {
                    version: Some(installer_core::release::Version { major: 1, minor: 2 }),
                    ..extension("quick-scroll", "Quick Scroll", None, &["long-names"])
                },
            ],
        };
        let shown = serde_json::to_value(ReleaseView::from(release)).unwrap();
        assert_eq!(
            shown,
            json!({
                "version": "0.1",
                "core": {"name": "RainbOS", "description": "Fixes."},
                "extensions": [
                    {"id": "album-artists", "name": "Album Artists", "description": "Does a thing.",
                     "where": "Music › Album Artists", "ready": true,
                     "menuItem": {"menu": "Music", "after": "Artists", "label": "Album Artists"}, "conflicts": []},
                    {"id": "quick-scroll", "name": "Quick Scroll", "description": "Does a thing.",
                     "where": "Music › Album Artists", "ready": true, "conflicts": ["long-names"], "version": "1.2"},
                ],
            })
        );
    }

    #[test]
    fn a_release_shown_for_one_model_is_never_installed_on_another() {
        let release = Release {
            version: "0.1".into(),
            core: Card { name: "RainbOS".into(), description: "Fixes.".into() },
            core_patch: Patch { name: "core".into(), description: String::new(), stock_sha256: String::new(), writes: vec![] },
            extensions: vec![],
        };
        let mono = Model::ipod_4g_mono();
        let made_up = Model { id: "made-up-ipod".into(), firmware_repository: "rainbos-made-up".into(), ..mono.clone() };
        let kept = Some((mono.id.clone(), release));
        assert_eq!(shown_release(&kept, &mono).map(|r| r.version), Some("0.1".into()));
        assert!(shown_release(&kept, &made_up).is_none());
        assert!(shown_release(&None, &mono).is_none());
    }

    #[test]
    fn the_release_comes_from_github_unless_a_folder_is_named_or_a_development_build_has_one_beside_it() {
        let here = Path::new(env!("CARGO_MANIFEST_DIR"));
        let nowhere = here.join("no-such-release");
        let folder = |p: &Path| ReleaseFrom::Folder(p.to_path_buf());
        assert_eq!(release_from(Some("/r".into()), false, &nowhere), folder(Path::new("/r")));
        assert_eq!(release_from(Some("github".into()), true, here), ReleaseFrom::GitHub);
        assert_eq!(release_from(None, true, here), folder(here));
        assert_eq!(release_from(None, true, &nowhere), ReleaseFrom::GitHub);
        assert_eq!(release_from(None, false, here), ReleaseFrom::GitHub);
    }

    #[test]
    fn reads_the_release_rainbos_release_names() {
        let Some(dir) = std::env::var_os("RAINBOS_RELEASE").filter(|d| d != "github") else { return };
        let shown = release::read(Path::new(&dir)).map(ReleaseView::from).unwrap();
        assert!(shown.extensions.iter().all(|e| e.id != "hello"));
        assert!(shown.extensions.iter().all(|e| e.version.is_some()), "every extension carries its version");
        let artists = shown.extensions.iter().find(|e| e.id == "album-artists").expect("Album Artists is listed");
        assert_eq!(artists.name, "Album Artists");
        assert!(!artists.description.is_empty());
        assert_eq!(artists.menu_item, Some(super::MenuItem { menu: "Music".into(), after: "Artists".into(), label: "Album Artists".into() }));
    }

    #[test]
    fn an_install_speaks_the_seams_shapes_and_reports_the_player_with_rainbos() {
        let request: InstallRequest = serde_json::from_value(json!({
            "playerId": "ipod-0a1b", "stockPath": "/Users/k/Downloads/iPod_4.3.1.1.ipsw",
            "extensions": ["album-artists"], "update": ["album-artists"], "removeRockbox": true,
        }))
        .unwrap();
        assert_eq!(request.update, ["album-artists"]);
        assert_eq!((request.player_id.as_str(), request.extensions.len(), request.remove_rockbox), ("ipod-0a1b", 1, true));
        assert_eq!(serde_json::to_value(Outcome::from(Ok(()))).unwrap(), json!({"ok": true}));
        assert_eq!(serde_json::to_value(Outcome::from::<()>(Err("Stopped.".into()))).unwrap(), json!({"ok": false, "message": "Stopped."}));
        let made = Outcome { art: Some(ArtView::from(&install::Art::Made { with_art: 1, without_art: 780 })), ..Outcome::from(Ok(())) };
        assert_eq!(serde_json::to_value(made).unwrap(), json!({"ok": true, "art": {"kind": "made", "withArt": 1, "withoutArt": 780}}));
        assert_eq!(
            serde_json::to_value(restore_outcome(Ok((Some("Permission denied".into()), None)))).unwrap(),
            json!({"ok": true, "note": format!(
                "The RainbOS folder couldn't be removed (Permission denied). You can delete it in {}.",
                platform::FILE_MANAGER
            )})
        );
        assert_eq!(
            serde_json::to_value(restore_outcome(Ok((None, Some("Spotlight is using your iPod.".into()))))).unwrap(),
            json!({"ok": true, "note": "Spotlight is using your iPod.", "ejectFailed": true})
        );
        assert_eq!(serde_json::to_value(restore_outcome(Ok((None, None)))).unwrap(), json!({"ok": true}));
        let failed = ArtView::from(&install::Art::Failed("no iTunesDB".into()));
        assert_eq!(serde_json::to_value(failed).unwrap(), json!({"kind": "failed", "problem": "no iTunesDB"}));
        let counting = Progress { steps: vec![], done: 5, count: Some(Count { done: 3, total: 781, unit: "albums".into() }) };
        assert_eq!(serde_json::to_value(counting).unwrap()["count"], json!({"done": 3, "total": 781, "unit": "albums"}));

        let before = Report {
            player: installer_core::watch::Player {
                id: "ipod-0a1b".into(),
                name: "Kim's iPod".into(),
                model: "iPod".into(),
                capacity: "20 GB".into(),
                software: "3.1.1".into(),
                rainbos: None,
                rockbox: true,
                osos_sha256: Some("old".into()),
            },
            refusal: None,
            reading: false,
        };
        let done = Installed {
            backup: Some(PathBuf::from("b.bin")),
            osos_sha256: "new".into(),
            version: "0.2".into(),
            rockbox: false,
            art: Some(install::Art::Made { with_art: 1, without_art: 780 }),
        };
        let after = after_install(before.clone(), &done);
        assert_eq!((after.player.rainbos.as_deref(), after.player.rockbox), (Some("0.2"), false));
        assert_eq!(after.player.osos_sha256.as_deref(), Some("new"));
        assert_eq!(after.player.name, before.player.name);
    }

    #[test]
    fn the_music_check_and_repair_speak_the_seams_shapes() {
        let check = music::Check {
            tracks: 3,
            wrong: vec![music::Wrong { path: ":iPod_Control:Music:F00:A.mp3".into(), recorded: 1, real: 2 }],
            missing: vec![":iPod_Control:Music:F00:B.mp3".into()],
            unlisted: vec![],
            apple_sync: true,
        };
        assert_eq!(
            serde_json::to_value(MusicCheckView::from(&check)).unwrap(),
            json!({"tracks": 3, "wrongSizes": 1, "missing": 1, "unlisted": 0, "appleSync": true})
        );
        let fixed = MusicRepairView::from(Ok(music::Repaired { fixed: 1, backup: Some(PathBuf::from("iTunesDB-x")) }));
        assert_eq!(serde_json::to_value(fixed).unwrap(), json!({"ok": true, "fixed": 1}));
        let failed = MusicRepairView::from(Err("Stopped.".into()));
        assert_eq!(serde_json::to_value(failed).unwrap(), json!({"ok": false, "message": "Stopped."}));
    }

    #[test]
    fn saved_copies_and_a_restore_request_speak_the_seams_shapes() {
        let firmware = |rockbox, stock_osos| Some(installer_core::recognise::Firmware { rockbox, stock_osos, osos_sha256: "s".into() });
        let saved = |name: &str, firmware, problem: Option<&str>| recover::Saved {
            name: name.into(),
            taken_at_unix: 1_796_586_242,
            firmware,
            problem: problem.map(String::from),
        };
        let views: Vec<_> = [
            saved("a.bin", firmware(false, true), None),
            saved("b.bin", firmware(true, true), None),
            saved("c.bin", firmware(false, false), None),
            saved("d.bin", None, Some("It has changed.")),
        ]
        .iter()
        .map(BackupView::from)
        .collect();
        assert_eq!(
            serde_json::to_value(views).unwrap(),
            json!([
                {"id": "a.bin", "takenAt": "2026-12-06T19:44:02Z", "holds": "apple", "problem": null},
                {"id": "b.bin", "takenAt": "2026-12-06T19:44:02Z", "holds": "rockbox", "problem": null},
                {"id": "c.bin", "takenAt": "2026-12-06T19:44:02Z", "holds": "rainbos", "problem": null},
                {"id": "d.bin", "takenAt": "2026-12-06T19:44:02Z", "holds": null, "problem": "It has changed."},
            ])
        );
        let request: RestoreRequest =
            serde_json::from_value(json!({"playerId": "ipod-0a1b", "backup": "a.bin", "removeRainbos": true})).unwrap();
        assert_eq!((request.backup.as_deref(), request.remove_rainbos), (Some("a.bin"), true));
        let unfinished: RestoreRequest =
            serde_json::from_value(json!({"playerId": "ipod-0a1b", "backup": null, "removeRainbos": false})).unwrap();
        assert_eq!(unfinished.backup, None);
    }

    #[test]
    fn a_restore_reports_the_player_as_its_backup_has_it() {
        let half_written = Report {
            player: installer_core::watch::Player {
                id: "ipod-0a1b".into(),
                name: "Kim's iPod".into(),
                model: "iPod".into(),
                capacity: "20 GB".into(),
                software: "3.1.1".into(),
                rainbos: None,
                rockbox: false,
                osos_sha256: Some("half".into()),
            },
            refusal: Some(installer_core::recognise::Refusal::UnexpectedLayout { detail: "no directory".into() }),
            reading: false,
        };
        let firmware = |rockbox, stock_osos| Ok(installer_core::recognise::Firmware { rockbox, stock_osos, osos_sha256: "restored".into() });
        let restored = |firmware, version: Option<&str>| Restored {
            backup: PathBuf::from("b.bin"),
            firmware,
            version: version.map(String::from),
            tidy_problem: None,
            remove_problem: None,
        };

        let rockbox = after_restore(half_written.clone(), &restored(firmware(true, false), Some("0.2")));
        assert_eq!((rockbox.refusal, rockbox.player.rockbox, rockbox.player.rainbos), (None, true, None));
        let rainbos = after_restore(half_written.clone(), &restored(firmware(false, false), Some("0.2")));
        assert_eq!(rainbos.player.rainbos.as_deref(), Some("0.2"));
        assert_eq!(rainbos.player.osos_sha256.as_deref(), Some("restored"));
        assert_eq!(
            serde_json::to_value(UnfinishedView { started_at: store::iso8601(0) }).unwrap(),
            json!({"startedAt": "1970-01-01T00:00:00Z"})
        );
    }
}
