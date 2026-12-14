//! Installing on a stand-in player: a file holding a firmware area of made-up bytes, and a folder standing in for
//! its data volume. Nothing here opens a disk.

use firmware_format::{byte_sum, parse, synthetic};
use installer_core::install::{self, Disk, Request};
use installer_core::recover;
use installer_core::model::Model;
use installer_core::release::{self, container_version, Release, Version};
use installer_core::stock::sha256_hex;
use installer_core::{backup, platform, volume};
use injector::{BlockDevice, FileDevice};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const PLAYER: &str = "ipod-0a1b2c3d4e5f";

fn model() -> Model {
    let stock = synthetic::stock();
    let (osos, aupd) = firmware_format::images(&stock).unwrap();
    Model {
        stock_sha256: sha256_hex(&stock),
        stock_osos_sha256: sha256_hex(&stock[osos.data()]),
        stock_aupd_sha256: sha256_hex(&stock[aupd.extent()]),
        moved_aupd_offset: 0x6400,
        max_osos_len: 0x2000,
        ..Model::ipod_4g_mono()
    }
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("install-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A container header naming `name`, with no hooks.
fn rbx(name: &str) -> Vec<u8> {
    let mut b = b"RBX1".to_vec();
    b.extend([1, 0, 5, 0]);
    for n in [4u32, 0, 0, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    let mut field = [0u8; 20];
    field[..name.len()].copy_from_slice(name.as_bytes());
    b.extend(field);
    b.extend(name.bytes());
    b
}

/// A container naming `name` with a 4-byte image and the trailer carrying `version`, as `build_ext.py` writes it.
fn rbx_at(name: &str, (major, minor): (u16, u16)) -> Vec<u8> {
    let mut b = rbx(name);
    b.truncate(0x34);
    b.extend(b"RBXV");
    b.extend(major.to_le_bytes());
    b.extend(minor.to_le_bytes());
    b
}

/// The release `versioned` makes, with Album Artists and Album Art at the given versions.
fn with_versions(dir: &Path, version: &str, artists: (u16, u16), art: (u16, u16)) -> Release {
    versioned(dir, version, 0x1000, "c0ffee00");
    let folder = dir.join(format!("release-{version}"));
    for (id, (major, minor)) in [("album-artists", artists), ("album-art", art)] {
        let manifest = format!(r#"{{"name": "{id}", "version": "{major}.{minor}", "display_name": "{id}", "description": "A feature.", "where": "Music"}}"#);
        fs::write(folder.join(format!("extensions/{id}.json")), manifest).unwrap();
        fs::write(folder.join(format!("extensions/{id}.rbx")), rbx_at(id, (major, minor))).unwrap();
    }
    release::read(&folder).unwrap()
}

/// A release whose core appends `core_bytes` at osos offset `at`, with Album Artists and Album Art.
fn release(dir: &Path, at: u32, core_bytes: &str) -> Release {
    versioned(dir, "0.2", at, core_bytes)
}

/// The same at `version`, in its own folder.
fn versioned(dir: &Path, version: &str, at: u32, core_bytes: &str) -> Release {
    let dir = dir.join(format!("release-{version}"));
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("release.json"), format!(r#"{{"format": 1, "version": "{version}", "core": {{"name": "RainbOS", "description": "Fixes."}}}}"#))
        .unwrap();
    let core = format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "{}",
            "writes": [{{"image": "osos", "offset": "{at:#x}", "data": "{core_bytes}", "expect": "new"}}]}}"#,
        model().stock_sha256
    );
    fs::write(dir.join("rainbos-core.json"), core).unwrap();
    for (id, name) in [("album-artists", "Album Artists"), ("album-art", "Album Art")] {
        let manifest = format!(r#"{{"name": "{id}", "display_name": "{name}", "description": "A feature.", "where": "Music"}}"#);
        fs::write(dir.join(format!("extensions/{id}.json")), manifest).unwrap();
        fs::write(dir.join(format!("extensions/{id}.rbx")), rbx(id)).unwrap();
    }
    release::read(&dir).unwrap()
}

/// A player: its firmware area in a file and its data volume in a folder.
struct FakeDisk {
    area: PathBuf,
    volume: PathBuf,
    opened: bool,
    mounted: bool,
    /// The cable is pulled after this many writes, when set.
    pulled_after: Option<usize>,
}

impl FakeDisk {
    fn new(dir: &Path, area: &[u8]) -> FakeDisk {
        let disk =
            FakeDisk { area: dir.join("area.bin"), volume: dir.join("volume"), opened: false, mounted: false, pulled_after: None };
        fs::write(&disk.area, area).unwrap();
        fs::create_dir_all(&disk.volume).unwrap();
        disk
    }
}

impl Disk for FakeDisk {
    fn name(&self) -> String {
        "fake".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        self.opened = true;
        let file = fs::OpenOptions::new().read(true).write(true).open(&self.area).unwrap();
        let dev = FileDevice::whole(file).unwrap();
        Ok(match self.pulled_after {
            Some(writes) => (Box::new(Pulled { dev: Box::new(dev), writes }), None),
            None => (Box::new(dev), None),
        })
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        self.mounted = true;
        Ok(self.volume.clone())
    }
}

/// A firmware area whose cable is pulled after `writes` writes: every write after that fails.
struct Pulled {
    dev: Box<dyn BlockDevice>,
    writes: usize,
}

impl BlockDevice for Pulled {
    fn len(&self) -> u64 {
        self.dev.len()
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.dev.read_at(offset, buf)
    }
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        if self.writes == 0 {
            return Err(io::Error::new(io::ErrorKind::BrokenPipe, "the cable was pulled"));
        }
        self.writes -= 1;
        self.dev.write_at(offset, data)
    }
    fn sync(&mut self) -> io::Result<()> {
        self.dev.sync()
    }
}

fn request<'a>(release: &'a Release, stock: &'a [u8], extensions: &'a [String], remove_rockbox: bool) -> Request<'a> {
    Request { player: PLAYER, stock, release, extensions, update: &[], remove_rockbox, osos_on_player: None }
}

fn ids(list: &[&str]) -> Vec<String> {
    list.iter().map(|s| s.to_string()).collect()
}

fn backups(state: &Path) -> Vec<PathBuf> {
    let dir = state.join("backups").join(PLAYER);
    let mut out: Vec<_> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().path()).filter(|p| p.extension().is_some_and(|x| x == "bin")).collect();
    out.sort();
    out
}

fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in fs::read_dir(dir).unwrap() {
        let p = e.unwrap().path();
        if p.is_dir() {
            out.extend(files_under(&p));
        } else {
            out.push(p);
        }
    }
    out.sort();
    out
}

/// An iTunesDB with no tracks: mhbd, one mhsd of type 1, an mhlt counting 0.
fn empty_itunesdb(volume: &Path) {
    let mut db = vec![0u8; 0x68 + 0x60 + 0x5c];
    for (at, tag, header, total) in [(0, b"mhbd", 0x68, db.len()), (0x68, b"mhsd", 0x60, 0x60 + 0x5c), (0xc8, b"mhlt", 0x5c, 0)] {
        db[at..at + 4].copy_from_slice(tag);
        db[at + 4..at + 8].copy_from_slice(&(header as u32).to_le_bytes());
        db[at + 8..at + 12].copy_from_slice(&(total as u32).to_le_bytes());
    }
    db[0x68 + 12] = 1;
    fs::create_dir_all(volume.join("iPod_Control/iTunes")).unwrap();
    fs::write(volume.join("iPod_Control/iTunes/iTunesDB"), db).unwrap();
}

#[test]
fn installs_the_core_and_exactly_the_chosen_extensions_with_a_backup_in_the_store() {
    let dir = folder("whole");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    empty_itunesdb(&disk.volume);
    // What an earlier install left: an extension no longer wanted and a copy cut off part way.
    fs::create_dir_all(disk.volume.join("RainbOS/ext")).unwrap();
    fs::write(disk.volume.join("RainbOS/ext/up-next.rbx"), b"old").unwrap();
    fs::write(disk.volume.join("RainbOS/ext/long-names.rbx.tmp"), b"half").unwrap();
    // What a player's Update Album Art left: a copy of its covers.bin and its pictures, both older than the new art.
    fs::create_dir_all(disk.volume.join("RainbOS/art")).unwrap();
    fs::write(disk.volume.join("RainbOS/art/covers.new"), b"RBA1 older").unwrap();
    fs::write(disk.volume.join("RainbOS/art/update.tmp"), b"pictures").unwrap();
    fs::write(disk.volume.join("RainbOS/notes.txt"), b"the core's own file").unwrap();

    let chosen = ids(&["album-artists", "album-art"]);
    let req = request(&rel, &stock, &chosen, false);
    assert_eq!(install::steps(&model(), &req).len(), 6);
    let mut seen = Vec::new();
    let done = install::run(&mut disk, &model(), &state, &req, &mut |p| seen.push(p)).unwrap();

    let mut steps: Vec<usize> = seen.iter().map(|p| p.done).collect();
    steps.dedup();
    assert_eq!(steps, [0, 1, 2, 3, 4, 5, 6]);
    // The album art counts the albums it reads while its step is under way; this library has none.
    assert!(seen.contains(&install::Progress { done: 5, count: Some((0, 0)) }), "{seen:?}");
    assert_eq!((done.version.as_str(), done.rockbox), ("0.2", false));
    assert_eq!(done.art, Some(install::Art::Made { with_art: 0, without_art: 0 }));
    let area = fs::read(&disk.area).unwrap();
    let osos = parse(&area).unwrap().find("osos").unwrap().data();
    assert_eq!(&area[osos][0x1000..], [0xc0, 0xff, 0xee, 0x00]);
    assert!(!state.join("intent.json").exists());

    let backup_path = done.backup.clone().unwrap();
    assert_eq!(backups(&state), [backup_path.clone()]);
    let (saved, record) = backup::load(&backup_path).unwrap();
    assert_eq!((saved, record.source.as_str()), (stock, "fake"));

    let v = &disk.volume;
    let s = |p: &str| v.join(p);
    assert_eq!(
        files_under(&v.join("RainbOS")),
        [
            s("RainbOS/art/covers.bin"),
            s("RainbOS/ext/album-art.rbx"),
            s("RainbOS/ext/album-artists.rbx"),
            s("RainbOS/notes.txt"),
            s("RainbOS/offered.txt"),
            s("RainbOS/version.txt")
        ]
    );
    assert_eq!(fs::read(v.join("RainbOS/ext/album-artists.rbx")).unwrap(), rbx("album-artists"));
    assert_eq!(volume::version(v).as_deref(), Some("0.2"));
    assert_eq!(&fs::read(v.join("RainbOS/art/covers.bin")).unwrap()[..4], b"RBA1");
}

/// The player's Album Art lists `RainbOS/art` to learn whether `covers.bin` is there, and on HFS+ a folder that
/// isn't there won't list, so every install makes it, with Album Art chosen or not.
#[test]
fn every_install_makes_the_album_art_folder() {
    let dir = folder("art-folder");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    let artists = ids(&["album-artists"]);
    install::run(&mut disk, &model(), &state, &request(&rel, &stock, &artists, false), &mut |_| {}).unwrap();
    let art = disk.volume.join(volume::ART_DIR);
    assert!(art.is_dir());
    assert_eq!(fs::read_dir(&art).unwrap().count(), 0);

    // An update that leaves the firmware area alone makes it again.
    fs::remove_dir(&art).unwrap();
    let osos = osos_sha(&fs::read(&disk.area).unwrap());
    disk.opened = false;
    let req = Request { osos_on_player: Some(&osos), ..request(&rel, &stock, &artists, false) };
    install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap();
    assert!(!disk.opened);
    assert!(art.is_dir());
}

#[test]
fn a_core_that_does_not_fit_stops_before_writing_anything_and_says_why() {
    let dir = folder("too-big");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x2000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    let chosen = ids(&["album-artists"]);

    let err = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &chosen, false), &mut |_| {}).unwrap_err();

    assert!(err.starts_with("RainbOS 0.2 doesn't fit in this iPod's firmware area: osos would be 0x2004 bytes"), "{err}");
    let saved = format!("Nothing was written to your iPod. A copy of its software is saved on {} at", platform::THIS_COMPUTER);
    assert!(err.contains(&saved), "{err}");
    assert_eq!(fs::read(&disk.area).unwrap(), stock);
    assert!(!disk.mounted && files_under(&disk.volume).is_empty());
    assert_eq!(backups(&state).len(), 1);
}

#[test]
fn a_refused_write_stops_before_writing_anything_and_says_why() {
    let dir = folder("refused");
    let state = dir.join("state");
    // Rockbox's loader at the end of osos, which the install would remove without being told it may.
    let mut player = synthetic::stock();
    player[0x4600 + 0x800..0x4600 + 0x80f].copy_from_slice(b"Loading Rockbox");
    player[0x4200 + 24..0x4200 + 28].copy_from_slice(&0x800u32.to_le_bytes());
    let sum = byte_sum(&player[0x4600..0x5600]);
    player[0x4200 + 28..0x4200 + 32].copy_from_slice(&sum.to_le_bytes());
    let (stock, rel) = (synthetic::stock(), release(&dir, 0x1000, "c0ffee00"));
    let mut disk = FakeDisk::new(&dir, &player);
    let chosen = ids(&["album-artists"]);

    let err = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &chosen, false), &mut |_| {}).unwrap_err();

    assert!(err.starts_with("The write was refused: the player has a Rockbox boot loader"), "{err}");
    assert!(err.contains("Nothing was written to your iPod."), "{err}");
    assert_eq!(fs::read(&disk.area).unwrap(), player);
    assert!(!disk.mounted && !state.join("intent.json").exists());

    let done = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &chosen, true), &mut |_| {}).unwrap();
    assert!(!done.rockbox);
    assert_eq!(backups(&state).len(), 2);
}

#[test]
fn refuses_a_feature_the_release_lacks_before_opening_the_player() {
    let dir = folder("unknown");
    let (stock, rel) = (synthetic::stock(), release(&dir, 0x1000, "c0ffee00"));
    let mut disk = FakeDisk::new(&dir, &stock);
    let chosen = ids(&["crossfeed"]);
    let err = install::run(&mut disk, &model(), &dir.join("state"), &request(&rel, &stock, &chosen, false), &mut |_| {})
        .unwrap_err();
    assert_eq!(err, "RainbOS 0.2 has no feature called crossfeed. Nothing was written to your iPod.");
    assert!(!disk.opened);
}

#[test]
fn an_install_stopped_part_way_is_put_back_as_it_was_for_that_player_only() {
    let dir = folder("interrupted");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    let chosen = ids(&["album-artists"]);
    // The core's bytes in osos land, and the cable is pulled before the directory is written.
    disk.pulled_after = Some(1);
    let err = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &chosen, false), &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing stopped part way"), "{err}");
    let half = fs::read(&disk.area).unwrap();
    assert_ne!(half, stock);
    // What the copy left on the volume when the cable was pulled.
    fs::create_dir_all(disk.volume.join("RainbOS/ext")).unwrap();
    fs::write(disk.volume.join("RainbOS/ext/album-artists.rbx.tmp"), b"half").unwrap();
    fs::write(disk.volume.join("RainbOS/ext/up-next.rbx"), b"kept").unwrap();

    assert!(recover::unfinished(&state, "ipod-ffffffffffff").is_none());
    let mut other = FakeDisk::new(&folder("interrupted-other"), &stock);
    let err = recover::run(&mut other, &model(), &state, "ipod-ffffffffffff", &mut |_| {}).unwrap_err();
    assert!(err.contains("Nothing was written to your iPod"), "{err}");
    assert!(!other.opened);

    let unfinished = recover::unfinished(&state, PLAYER).expect("the install is unfinished");
    assert_eq!(backups(&state), [unfinished.backup.clone()]);
    assert!(unfinished.started_at_unix > 0);

    // A restore that is cut off too stays unfinished, and the next one finishes it.
    disk.pulled_after = Some(0);
    let err = recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing the saved copy back stopped"), "{err}");
    assert_eq!(recover::unfinished(&state, PLAYER).map(|u| u.backup), Some(unfinished.backup.clone()));

    disk.pulled_after = None;
    let mut seen = Vec::new();
    let done = recover::run(&mut disk, &model(), &state, PLAYER, &mut |n| seen.push(n)).unwrap();
    assert_eq!(seen, [0, 1, 2, 3]);
    assert_eq!(seen.len(), recover::STEPS.len() + 1);
    assert_eq!(fs::read(&disk.area).unwrap(), stock);
    assert!(!state.join("intent.json").exists() && recover::unfinished(&state, PLAYER).is_none());
    assert_eq!(done.firmware.as_ref().map(|f| (f.rockbox, f.stock_osos)), Ok((false, true)));
    assert_eq!((done.backup, done.tidy_problem), (unfinished.backup, None));
    let v = &disk.volume;
    assert_eq!(files_under(&v.join("RainbOS")), [v.join("RainbOS/ext/up-next.rbx")]);
    assert_eq!(backups(&state).len(), 1);
}

#[test]
fn a_saved_copy_that_no_longer_checks_out_is_not_written_back() {
    let dir = folder("interrupted-changed");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    disk.pulled_after = Some(1);
    install::run(&mut disk, &model(), &state, &request(&rel, &stock, &ids(&[]), false), &mut |_| {}).unwrap_err();
    let half = fs::read(&disk.area).unwrap();
    let saved = recover::unfinished(&state, PLAYER).unwrap().backup;
    let mut bytes = fs::read(&saved).unwrap();
    bytes[0x10] ^= 1;
    fs::write(&saved, bytes).unwrap();
    disk.pulled_after = None;
    disk.opened = false;

    let err = recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap_err();

    assert!(err.contains("no longer hashes") && err.contains("Nothing was written to your iPod"), "{err}");
    assert!(!disk.opened);
    assert_eq!(fs::read(&disk.area).unwrap(), half);
    assert!(recover::unfinished(&state, PLAYER).is_some());
}

/// The file name of a backup in the store.
fn name_of(path: &Path) -> String {
    path.file_name().unwrap().to_string_lossy().into_owned()
}

#[test]
fn a_finished_install_is_put_back_from_any_saved_copy_keeping_the_music() {
    let dir = folder("put-back");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let mut disk = FakeDisk::new(&dir, &stock);
    empty_itunesdb(&disk.volume);
    let chosen = ids(&["album-artists"]);
    let first = versioned(&dir, "0.1", 0x1000, "c0ffee00");
    let apple = install::run(&mut disk, &model(), &state, &request(&first, &stock, &chosen, false), &mut |_| {}).unwrap();
    let with_01 = fs::read(&disk.area).unwrap();
    let second = versioned(&dir, "0.2", 0x1000, "deadbeef0badf00d");
    let req = Request { osos_on_player: Some(&osos_sha(&with_01)), ..request(&second, &stock, &chosen, false) };
    let rainbos = install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap();
    // A music database's backup sits beside them and is not a copy of the software.
    fs::write(state.join("backups").join(PLAYER).join("iTunesDB-2026-12-06T194402Z"), b"db").unwrap();

    let saved = recover::saved(&state, PLAYER, &model());
    let names: Vec<_> = saved.iter().map(|s| s.name.clone()).collect();
    assert_eq!(names, [name_of(&rainbos.backup.unwrap()), name_of(apple.backup.as_ref().unwrap())]);
    assert!(saved[0].taken_at_unix >= saved[1].taken_at_unix && saved[1].taken_at_unix > 0);
    let holds = |s: &recover::Saved| s.firmware.as_ref().map(|f| (f.stock_osos, f.rockbox));
    assert_eq!((holds(&saved[0]), holds(&saved[1])), (Some((false, false)), Some((true, false))));
    assert!(saved.iter().all(|s| s.problem.is_none()));
    assert!(recover::saved(&state, "ipod-ffffffffffff", &model()).is_empty());

    fs::write(disk.volume.join("RainbOS/ext/album-art.rbx.tmp"), b"half").unwrap();
    let music = disk.volume.join("iPod_Control/iTunes/iTunesDB");
    let library = fs::read(&music).unwrap();
    let mut seen = Vec::new();
    let done = recover::put_back(&mut disk, &model(), &state, PLAYER, &saved[1].name, false, &mut |n| seen.push(n)).unwrap();

    assert_eq!(seen, [0, 1, 2, 3]);
    assert_eq!(recover::steps(false), recover::STEPS);
    assert_eq!(fs::read(&disk.area).unwrap(), stock);
    assert!(!state.join("intent.json").exists());
    assert_eq!(done.firmware.as_ref().map(|f| f.stock_osos), Ok(true));
    assert_eq!((done.tidy_problem, done.remove_problem), (None, None));
    // Left alone, RainbOS's folder keeps its files, less the temporary one; Apple's software never loads them.
    assert_eq!(volume::extensions(&disk.volume).unwrap(), chosen);
    assert!(!disk.volume.join("RainbOS/ext/album-art.rbx.tmp").exists());
    assert_eq!(fs::read(&music).unwrap(), library);
    assert_eq!(backups(&state).len(), 2, "a restore takes no new backup");

    // The person can choose to remove RainbOS's folder too; the music stays.
    install::run(&mut disk, &model(), &state, &request(&first, &stock, &chosen, false), &mut |_| {}).unwrap();
    let removing = recover::steps(true);
    assert_eq!(removing[2], recover::REMOVING);
    let done = recover::put_back(&mut disk, &model(), &state, PLAYER, &saved[1].name, true, &mut |_| {}).unwrap();
    assert_eq!(fs::read(&disk.area).unwrap(), stock);
    assert_eq!((done.version, done.remove_problem), (None, None));
    assert!(!disk.volume.join("RainbOS").exists());
    assert_eq!(fs::read(&music).unwrap(), library);
}

#[test]
fn a_saved_copy_that_is_not_this_players_or_has_changed_is_not_written_back() {
    let dir = folder("put-back-refused");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    let done = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &ids(&[]), false), &mut |_| {}).unwrap();
    let installed = fs::read(&disk.area).unwrap();
    let path = done.backup.unwrap();
    let name = name_of(&path);
    // Another player's copy, in its own folder.
    let other = state.join("backups/ipod-ffffffffffff");
    fs::create_dir_all(&other).unwrap();
    fs::copy(&path, other.join("x.bin")).unwrap();
    fs::copy(backup::sidecar(&path), other.join("x.bin.json")).unwrap();
    (disk.opened, disk.mounted) = (false, false);

    let refused = |disk: &mut FakeDisk, name: &str| {
        let err = recover::put_back(disk, &model(), &state, PLAYER, name, true, &mut |_| {}).unwrap_err();
        assert!(err.ends_with("Nothing was written to your iPod."), "{err}");
        err
    };
    for name in ["x.bin", "../ipod-ffffffffffff/x.bin", "", ".."] {
        let err = refused(&mut disk, name);
        assert!(err.contains("isn't one of this iPod's saved copies"), "{name}: {err}");
    }

    // Another player's install stopped part way: its intent record is not this restore's to replace.
    let record = r#"{"operation":"write","target":"ipod-ffffffffffff","backup":"x.bin","backup_sha256":"00"}"#;
    fs::write(state.join("intent.json"), record).unwrap();
    assert!(refused(&mut disk, &name).contains("Another iPod's install"));
    assert_eq!(fs::read_to_string(state.join("intent.json")).unwrap(), record);
    fs::remove_file(state.join("intent.json")).unwrap();

    let mut bytes = fs::read(&path).unwrap();
    bytes[0x10] ^= 1;
    fs::write(&path, bytes).unwrap();
    let listed = recover::saved(&state, PLAYER, &model());
    assert!(listed[0].problem.is_some() && listed[0].firmware.is_none());
    assert!(refused(&mut disk, &name).contains("no longer hashes"));

    assert!(!disk.opened && !disk.mounted);
    assert_eq!(fs::read(&disk.area).unwrap(), installed);
    assert!(disk.volume.join("RainbOS").exists());
}

#[test]
fn saved_copies_and_unfinished_writes_go_back_only_on_their_own_model() {
    let dir = folder("by-model");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    disk.pulled_after = Some(1);
    install::run(&mut disk, &model(), &state, &request(&rel, &stock, &ids(&[]), false), &mut |_| {}).unwrap_err();
    let half = fs::read(&disk.area).unwrap();
    let path = recover::unfinished(&state, PLAYER).unwrap().backup;
    let name = name_of(&path);
    // The backup and the intent record name the model.
    let sidecar: serde_json::Value = serde_json::from_slice(&fs::read(backup::sidecar(&path)).unwrap()).unwrap();
    let intent: serde_json::Value = serde_json::from_slice(&fs::read(state.join("intent.json")).unwrap()).unwrap();
    assert_eq!((&sidecar["model"], &intent["model"]), (&serde_json::json!("ipod-4g-mono"), &serde_json::json!("ipod-4g-mono")));
    (disk.pulled_after, disk.opened) = (None, false);

    let made_up = Model { id: "made-up-ipod".into(), name: "Made-up iPod".into(), ..model() };
    let named = |err: &str| {
        assert!(err.contains("of the iPod 4th generation (mono)'s software, not this Made-up iPod's"), "{err}");
    };
    let err = recover::run(&mut disk, &made_up, &state, PLAYER, &mut |_| {}).unwrap_err();
    named(&err);
    assert!(err.ends_with("Nothing was written to your iPod."), "{err}");
    let listed = recover::saved(&state, PLAYER, &made_up);
    assert!(listed[0].firmware.is_none());
    named(listed[0].problem.as_deref().unwrap());

    // An intent record and a sidecar from before models were recorded are the 4G mono's.
    for (file, key) in [(backup::sidecar(&path), "model"), (state.join("intent.json"), "model")] {
        let mut old: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
        old.remove(key);
        fs::write(&file, serde_json::to_vec(&old).unwrap()).unwrap();
    }
    named(&recover::run(&mut disk, &made_up, &state, PLAYER, &mut |_| {}).unwrap_err());
    assert!(!disk.opened);
    assert_eq!(fs::read(&disk.area).unwrap(), half);
    assert!(recover::saved(&state, PLAYER, &model())[0].problem.is_none());
    recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap();
    assert_eq!(fs::read(&disk.area).unwrap(), stock);

    // Put back from the list, and the command line's restore beneath both, refuse it on the other model too.
    disk.opened = false;
    named(&recover::put_back(&mut disk, &made_up, &state, PLAYER, &name, false, &mut |_| {}).unwrap_err());
    assert!(!disk.opened);
    let mut dev = injector::FileDevice::whole(fs::OpenOptions::new().read(true).write(true).open(&disk.area).unwrap()).unwrap();
    let err = installer_core::ops::restore(&state, &mut dev, &path, PLAYER, &made_up).unwrap_err();
    assert!(err.contains("not the Made-up iPod's"), "{err}");
    assert!(!state.join("intent.json").exists());
    recover::put_back(&mut disk, &model(), &state, PLAYER, &name, false, &mut |_| {}).unwrap();
}

/// Apple's stock binary, a captured firmware area and a release built by `rainbos-4g`'s `tools/release.py`, when
/// `RAINBOW_STOCK`, `RAINBOW_AREA` and `RAINBOS_RELEASE` name them. The install runs on a copy of the area.
#[test]
fn installs_a_real_release_on_a_copy_of_a_captured_area() {
    let (Ok(stock), Ok(area), Ok(rel)) =
        (std::env::var("RAINBOW_STOCK"), std::env::var("RAINBOW_AREA"), std::env::var("RAINBOS_RELEASE"))
    else {
        eprintln!("skipped: set RAINBOW_STOCK, RAINBOW_AREA and RAINBOS_RELEASE");
        return;
    };
    let dir = folder("real");
    let model = Model::ipod_4g_mono();
    let stock = installer_core::stock::load(Path::new(&stock), &model).unwrap();
    let captured = fs::read(&area).unwrap();
    let rel = release::read(Path::new(&rel)).unwrap();
    let mut disk = FakeDisk::new(&dir, &captured);
    let chosen = ids(&["album-artists"]);

    let done = install::run(&mut disk, &model, &dir.join("state"), &request(&rel, &stock, &chosen, true), &mut |_| {}).unwrap();

    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().0, captured);
    let written = fs::read(&disk.area).unwrap();
    assert!(installer_core::recognise::firmware(&written, &model).is_ok_and(|f| !f.stock_osos && !f.rockbox));
    assert!(disk.volume.join("RainbOS/ext/album-artists.rbx").exists());

    // Running again with the same release and no features changes only the volume.
    let osos = osos_sha(&written);
    let none = ids(&[]);
    let again = Request { osos_on_player: Some(&osos), ..request(&rel, &stock, &none, false) };
    assert!(!install::writes_firmware(&model, &again));
    disk.opened = false;
    install::run(&mut disk, &model, &dir.join("state"), &again, &mut |_| {}).unwrap();
    assert!(!disk.opened && fs::read(&disk.area).unwrap() == written);
    assert!(!disk.volume.join("RainbOS/ext/album-artists.rbx").exists());
}

/// The SHA-256 of the area's `osos`, as the watcher reads it when the player arrives.
fn osos_sha(area: &[u8]) -> String {
    let e = *parse(area).unwrap().find("osos").unwrap();
    sha256_hex(&area[e.data()])
}

/// A disk whose music volume the installer opens itself and can't, as Windows a Mac-formatted player's.
struct Unwritable(FakeDisk);

impl Disk for Unwritable {
    fn name(&self) -> String {
        self.0.name()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        self.0.open_firmware()
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        self.0.volume()
    }
    fn ready_volume(&mut self) -> Result<(), String> {
        Err("disk4s3: its journal holds changes, but a system that doesn't journal mounted it since".into())
    }
}

#[test]
fn a_music_volume_that_cant_be_written_stops_the_install_before_the_firmware_changes() {
    let dir = folder("unwritable");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let mut disk = Unwritable(FakeDisk::new(&dir, &stock));
    let first = release(&dir, 0x1000, "c0ffee00");
    let err = install::run(&mut disk, &model(), &state, &request(&first, &stock, &ids(&["album-artists"]), false), &mut |_| {})
        .unwrap_err();
    assert!(err.starts_with("Your iPod's music volume can't be written: disk4s3: its journal"), "{err}");
    assert!(err.ends_with("Your iPod's software wasn't changed."), "{err}");
    assert_eq!(fs::read(&disk.0.area).unwrap(), stock);
    assert!(!disk.0.mounted && !state.join("backups").exists());
    assert!(installer_core::intent::pending(&state).is_none());
}

#[test]
fn a_newer_release_replaces_an_older_core() {
    let dir = folder("newer");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let mut disk = FakeDisk::new(&dir, &stock);
    let chosen = ids(&["album-artists"]);
    let old = versioned(&dir, "0.1", 0x1000, "c0ffee00");
    install::run(&mut disk, &model(), &state, &request(&old, &stock, &chosen, false), &mut |_| {}).unwrap();
    let before = fs::read(&disk.area).unwrap();

    let new = versioned(&dir, "0.2", 0x1000, "deadbeef0badf00d");
    let req = Request { osos_on_player: Some(&osos_sha(&before)), ..request(&new, &stock, &chosen, false) };
    assert!(install::writes_firmware(&model(), &req));
    let done = install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap();

    let area = fs::read(&disk.area).unwrap();
    let osos = parse(&area).unwrap().find("osos").unwrap().data();
    assert_eq!(&area[osos][0x1000..], [0xde, 0xad, 0xbe, 0xef, 0x0b, 0xad, 0xf0, 0x0d]);
    assert_eq!(done.osos_sha256, osos_sha(&area));
    assert!(installer_core::recognise::firmware(&area, &model()).is_ok_and(|f| !f.stock_osos && !f.rockbox));
    // The backup is of the area with the older core, which is what a restore would put back.
    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().0, before);
    assert_eq!(volume::version(&disk.volume).as_deref(), Some("0.2"));
}

#[test]
fn an_update_that_only_changes_features_leaves_the_firmware_area_alone_and_keeps_settings() {
    let dir = folder("features-only");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    let both = ids(&["album-artists", "album-art"]);
    install::run(&mut disk, &model(), &state, &request(&rel, &stock, &both, false), &mut |_| {}).unwrap();
    let area = fs::read(&disk.area).unwrap();
    fs::write(disk.volume.join("RainbOS/albumart.set"), b"saved").unwrap();
    disk.opened = false;

    let artists = ids(&["album-artists"]);
    let osos = osos_sha(&area);
    let req = Request { osos_on_player: Some(&osos), ..request(&rel, &stock, &artists, false) };
    assert_eq!(install::steps(&model(), &req), [install::UNCHANGED, install::ADDING]);
    let mut seen = Vec::new();
    let done = install::run(&mut disk, &model(), &state, &req, &mut |p| seen.push(p.done)).unwrap();

    assert_eq!(seen, [0, 1, 2]);
    assert!(!disk.opened, "the firmware area was opened");
    assert_eq!((done.backup, done.osos_sha256), (None, osos));
    assert_eq!(fs::read(&disk.area).unwrap(), area);
    assert_eq!(backups(&state).len(), 1);
    assert_eq!(volume::extensions(&disk.volume).unwrap(), artists);
    assert_eq!(fs::read(disk.volume.join("RainbOS/albumart.set")).unwrap(), b"saved");
    assert_eq!(volume::offered(&disk.volume), ids(&["album-art", "album-artists"]));
}

#[test]
fn a_player_whose_osos_is_not_the_releases_core_gets_the_write() {
    let dir = folder("other-osos");
    let stock = synthetic::stock();
    let rel = release(&dir, 0x1000, "c0ffee00");
    let chosen = ids(&["album-artists"]);
    let apple = osos_sha(&stock);
    assert!(install::writes_firmware(&model(), &Request { osos_on_player: Some(&apple), ..request(&rel, &stock, &chosen, false) }));
    assert!(install::writes_firmware(&model(), &request(&rel, &stock, &chosen, false)));
}

/// The extensions-only update on a real FAT32 volume, when `RAINBOW_SCRATCH_VOLUME` names a scratch one, such as a
/// disk image made with `hdiutil create -fs FAT32`. Never point it at an iPod.
#[test]
fn updates_features_on_a_scratch_fat32_volume() {
    let Ok(scratch) = std::env::var("RAINBOW_SCRATCH_VOLUME") else {
        eprintln!("skipped: set RAINBOW_SCRATCH_VOLUME");
        return;
    };
    let dir = folder("scratch");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let rel = release(&dir, 0x1000, "c0ffee00");
    let mut disk = FakeDisk::new(&dir, &stock);
    disk.volume = PathBuf::from(scratch);
    let _ = fs::remove_dir_all(disk.volume.join("RainbOS"));
    let both = ids(&["album-artists", "album-art"]);
    install::run(&mut disk, &model(), &state, &request(&rel, &stock, &both, false), &mut |_| {}).unwrap();
    fs::write(disk.volume.join("RainbOS/albumart.set"), b"saved").unwrap();
    let area = fs::read(&disk.area).unwrap();
    disk.opened = false;

    let artists = ids(&["album-artists"]);
    let osos = osos_sha(&area);
    let req = Request { osos_on_player: Some(&osos), ..request(&rel, &stock, &artists, false) };
    install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap();

    assert!(!disk.opened);
    let read = installer_core::on_player::read(&disk.volume).unwrap();
    assert_eq!((read.extensions, read.offered), (artists, ids(&["album-art", "album-artists"])));
    assert_eq!(fs::read(disk.volume.join("RainbOS/albumart.set")).unwrap(), b"saved");
    let names: Vec<_> = fs::read_dir(disk.volume.join("RainbOS/ext")).unwrap().map(|e| e.unwrap().file_name()).collect();
    assert_eq!(names, ["album-artists.rbx"]);
}

/// The same files as above, with the cable pulled part way through the write, then the backup written back.
#[test]
fn recovers_a_real_install_stopped_part_way_on_a_copy_of_a_captured_area() {
    let (Ok(stock), Ok(area), Ok(rel)) =
        (std::env::var("RAINBOW_STOCK"), std::env::var("RAINBOW_AREA"), std::env::var("RAINBOS_RELEASE"))
    else {
        eprintln!("skipped: set RAINBOW_STOCK, RAINBOW_AREA and RAINBOS_RELEASE");
        return;
    };
    let dir = folder("real-interrupted");
    let (model, state) = (Model::ipod_4g_mono(), dir.join("state"));
    let stock = installer_core::stock::load(Path::new(&stock), &model).unwrap();
    let captured = fs::read(&area).unwrap();
    let rel = release::read(Path::new(&rel)).unwrap();
    let mut disk = FakeDisk::new(&dir, &captured);
    disk.pulled_after = Some(1);

    install::run(&mut disk, &model, &state, &request(&rel, &stock, &ids(&["album-artists"]), true), &mut |_| {}).unwrap_err();
    assert_ne!(fs::read(&disk.area).unwrap(), captured);
    disk.pulled_after = None;
    let done = recover::run(&mut disk, &model, &state, PLAYER, &mut |_| {}).unwrap();

    assert_eq!(fs::read(&disk.area).unwrap(), captured);
    assert_eq!(done.firmware.map(|f| f.rockbox), Ok(true));
    assert!(recover::unfinished(&state, PLAYER).is_none());
}

fn modified(path: &Path) -> std::time::SystemTime {
    fs::metadata(path).unwrap().modified().unwrap()
}

#[test]
fn an_update_copies_only_added_and_updated_extensions_and_leaves_the_rest_as_they_are() {
    let dir = folder("versions");
    let (stock, state) = (synthetic::stock(), dir.join("state"));
    let first = with_versions(&dir, "0.2", (1, 0), (1, 0));
    let mut disk = FakeDisk::new(&dir, &stock);
    let both = ids(&["album-artists", "album-art"]);
    install::run(&mut disk, &model(), &state, &request(&first, &stock, &both, false), &mut |_| {}).unwrap();
    let area = fs::read(&disk.area).unwrap();
    let ext = disk.volume.join("RainbOS/ext");
    let long_ago = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000);
    for id in &both {
        fs::File::options().write(true).open(ext.join(format!("{id}.rbx"))).unwrap().set_modified(long_ago).unwrap();
    }

    disk.opened = false;
    let fixed = with_versions(&dir, "0.3", (1, 1), (1, 0));
    let update = ids(&["album-artists"]);
    let osos = osos_sha(&area);
    let req = Request { osos_on_player: Some(&osos), update: &update, ..request(&fixed, &stock, &both, false) };
    assert_eq!(
        install::steps(&model(), &req),
        [install::UNCHANGED, "Adding features to your iPod and updating album-artists", install::ART]
    );
    install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap();

    assert!(!disk.opened, "the firmware area was opened");
    assert_eq!(fs::read(ext.join("album-artists.rbx")).unwrap(), rbx_at("album-artists", (1, 1)));
    assert_ne!(modified(&ext.join("album-artists.rbx")), long_ago);
    assert_eq!(modified(&ext.join("album-art.rbx")), long_ago, "the unchanged extension was copied again");
}

#[test]
fn copies_over_a_file_with_no_version_and_keeps_a_newer_one_unless_asked() {
    let dir = folder("older-and-newer");
    let rel = with_versions(&dir, "0.2", (1, 0), (1, 0));
    let volume = dir.join("volume");
    let ext = volume.join("RainbOS/ext");
    fs::create_dir_all(&ext).unwrap();
    // Album Artists from before versions, and a developer's newer test build of Album Art.
    fs::write(ext.join("album-artists.rbx"), rbx("album-artists")).unwrap();
    fs::write(ext.join("album-art.rbx"), rbx_at("album-art", (1, 2))).unwrap();
    let v = |major, minor| Some(Version { major, minor });
    let on = volume::versions(&volume).unwrap();
    assert_eq!(on.into_iter().collect::<Vec<_>>(), [("album-art".into(), v(1, 2)), ("album-artists".into(), None)]);

    let wanted: Vec<(&str, &Path)> = rel.extensions.iter().map(|e| (e.id.as_str(), e.container.as_path())).collect();
    assert_eq!(volume::set_extensions(&volume, &wanted, &[]).unwrap(), ["album-artists"]);
    assert_eq!(container_version(&fs::read(ext.join("album-art.rbx")).unwrap()), v(1, 2));
    assert_eq!(volume::set_extensions(&volume, &wanted, &ids(&["album-art"])).unwrap(), ["album-art"]);
    assert!(volume::versions(&volume).unwrap().values().all(|&x| x == v(1, 0)));
}

/// A real disk whose cable is pulled after `writes` writes to its firmware area.
#[cfg(any(windows, target_os = "macos"))]
struct Cut {
    disk: platform::HostDisk,
    writes: usize,
}

#[cfg(any(windows, target_os = "macos"))]
impl Disk for Cut {
    fn name(&self) -> String {
        self.disk.name()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let (dev, sector0) = self.disk.open_firmware()?;
        Ok((Box::new(Pulled { dev, writes: self.writes }), sector0))
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        self.disk.volume()
    }
    fn open_volume(&mut self) -> Result<Box<dyn player_volume::Volume + Send>, String> {
        self.disk.open_volume()
    }
    fn ready_volume(&mut self) -> Result<(), String> {
        self.disk.ready_volume()
    }
}

/// Lays a scratch disk out as an iPod's: `area` as the firmware area at LBA 63 in MBR entry 0, and the FAT32
/// volume, which must start after it, moved to entry 1. Refuses a disk of 1 GB or more, which is no scratch disk.
#[cfg(windows)]
fn lay_out_as_ipod(number: u32, size: u64, area: &[u8]) {
    assert!(size > 0 && size < 1 << 30, "PhysicalDrive{number} is {size} bytes, too big for a scratch disk");
    let disk = fs::OpenOptions::new().read(true).write(true).open(platform::pnp::disk_path(number)).unwrap();
    let mut sector0 = injector::disk::read_sector0(&disk).unwrap();
    let parts = injector::disk::mbr_partitions(&sector0).expect("the scratch disk has a master boot record");
    let fat = *parts.iter().find(|p| [0x0b, 0x0c].contains(&p.kind)).expect("the scratch disk has a FAT32 volume");
    let sectors = (area.len() / injector::SECTOR) as u32;
    assert!(fat.start_lba >= 63 + sectors, "the scratch volume starts at LBA {}, inside the firmware area", fat.start_lba);
    for n in 0..4 {
        let (kind, start, len) = match n {
            0 => (0, 63, sectors),
            1 => (fat.kind, fat.start_lba, fat.sectors),
            _ => (0, 0, 0),
        };
        let e = 0x1be + n * 16;
        sector0[e..e + 16].fill(0);
        sector0[e + 4] = kind;
        sector0[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
        sector0[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
    }
    injector::write_all_at(&disk, &sector0, 0).unwrap();
    injector::write_all_at(&disk, area, 63 * injector::SECTOR as u64).unwrap();
    disk.sync_all().unwrap();
}

#[cfg(any(windows, target_os = "macos"))]
fn firmware_area_of(bsd: &str) -> Vec<u8> {
    let (mut dev, _) = platform::open_firmware(bsd, &model(), false).unwrap();
    injector::read_area(&mut dev as &mut dyn BlockDevice).unwrap()
}

/// What the watcher, an install, an update, a recovery and a restore do on a scratch virtual disk laid out as an
/// iPod's, when `RAINBOW_SCRATCH_DISK` names it, such as `PhysicalDrive2`. CI makes one with `diskpart`: a FAT32
/// volume with a drive letter, starting 1 MiB in. Never point it at an iPod or any disk that holds something.
#[cfg(windows)]
#[test]
fn installs_updates_recovers_and_restores_on_a_scratch_windows_disk() {
    use installer_core::recognise;
    use installer_core::usb::Identity;
    use installer_core::watch::{Computer, UsbDisk};
    let Ok(name) = std::env::var("RAINBOW_SCRATCH_DISK") else {
        eprintln!("skipped: set RAINBOW_SCRATCH_DISK");
        return;
    };
    let number = platform::pnp::disk_number(&name).expect("RAINBOW_SCRATCH_DISK names a disk");
    let bsd = platform::pnp::disk_name(number);
    let usb = UsbDisk { bsd: bsd.clone(), usb: Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() }, serial: None };
    let stock = synthetic::stock();
    let size = platform::Host.describe(&usb).size;
    lay_out_as_ipod(number, size, &stock);

    // What the watcher reads: a disk that isn't on USB, its volume, and an iPod's layout.
    assert_eq!(platform::identity(&bsd), Ok(None));
    assert!(platform::Host.ipods().unwrap().iter().all(|d| d.bsd != bsd));
    let volume = platform::mount_point(&bsd).expect("the scratch volume is mounted");
    let mut whole = platform::Host.open(&usb, size).unwrap();
    let mut sector0 = vec![0u8; injector::SECTOR];
    whole.read_at(0, &mut sector0).unwrap();
    drop(whole);
    // The screens read the mounted folder, as before, and no handle to the disk is kept.
    let shown = platform::music_volume(&bsd, false).expect("the volume is mounted").unwrap().show("RainbOS");
    assert_eq!(shown, volume.join("RainbOS").display().to_string());
    let layout = recognise::disk_layout(&sector0, &model()).unwrap();
    assert_eq!((layout.firmware.start_lba, layout.data_index), (63, 1));
    assert_eq!(firmware_area_of(&bsd), stock);

    let dir = folder("windows-disk");
    let state = dir.join("state");
    let _ = fs::remove_dir_all(volume.join("RainbOS"));
    let first = release(&dir, 0x1000, "c0ffee00");
    let artists = ids(&["album-artists"]);

    // An install writes the firmware area with the volume dismounted, then adds the features once it is back.
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    let done = install::run(&mut disk, &model(), &state, &request(&first, &stock, &artists, false), &mut |_| {}).unwrap();
    drop(disk);
    let installed = firmware_area_of(&bsd);
    let osos = parse(&installed).unwrap().find("osos").unwrap().data();
    assert_eq!(&installed[osos][0x1000..], [0xc0, 0xff, 0xee, 0x00]);
    assert_eq!(fs::read(done.backup.unwrap()).unwrap(), stock);
    assert_eq!(platform::mount_point(&bsd), Some(volume.clone()));
    assert_eq!(volume::extensions(&volume).unwrap(), artists);

    // An update that changes only the features leaves the firmware area alone.
    let both = ids(&["album-artists", "album-art"]);
    let on_player = osos_sha(&installed);
    let req = Request { osos_on_player: Some(&on_player), ..request(&first, &stock, &both, false) };
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    assert!(install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap().backup.is_none());
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert_eq!(volume::extensions(&volume).unwrap(), ids(&["album-art", "album-artists"]));

    // A write cut off part way brings the volume back, and recovery writes the backup taken before it.
    let second = versioned(&dir, "0.3", 0x1000, "deadbeef0badf00d");
    let mut cut = Cut { disk: platform::HostDisk::scratch(&bsd, model()), writes: 1 };
    let err = install::run(&mut cut, &model(), &state, &request(&second, &stock, &artists, false), &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing stopped part way"), "{err}");
    drop(cut);
    assert_ne!(firmware_area_of(&bsd), installed);
    assert!(volume.join("RainbOS").is_dir(), "the volume didn't come back after the failed write");
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert!(recover::unfinished(&state, PLAYER).is_none());

    // Apple's software goes back from the first copy saved, and RainbOS's folder with it when asked.
    let saved = recover::saved(&state, PLAYER, &model());
    let apple = saved.iter().find(|s| s.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("a copy of Apple's software");
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::put_back(&mut disk, &model(), &state, PLAYER, &apple.name, true, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), stock);
    assert!(!volume.join("RainbOS").exists());
}

/// Lays a scratch disk out as a Mac-formatted iPod's: an Apple partition map of 512-byte blocks, `area` as the
/// Apple_MDFW partition at block 64, and `volume`, an HFS+ volume, as the Apple_HFS partition after it, which Windows
/// doesn't mount. Refuses a disk of 1 GB or more, which is no scratch disk, and one with a partition table, which
/// may hold something. Returns where the volume ends, in bytes.
#[cfg(windows)]
fn lay_out_as_mac_ipod(number: u32, size: u64, area: &[u8], volume: &[u8]) -> u64 {
    assert!(size > 0 && size < 1 << 30, "PhysicalDrive{number} is {size} bytes, too big for a scratch disk");
    let disk = fs::OpenOptions::new().read(true).write(true).open(platform::pnp::disk_path(number)).unwrap();
    let sector0 = injector::disk::read_sector0(&disk).unwrap();
    assert!(sector0[510..] != [0x55, 0xaa], "PhysicalDrive{number} has a master boot record; the test wants an empty disk");
    let (sectors, volume_sectors) = ((area.len() / injector::SECTOR) as u32, (volume.len() / injector::SECTOR) as u32);
    let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, sectors), ("Apple_HFS", 64 + sectors, volume_sectors)];
    let mut head = injector::disk::synthetic_apple_map(512, &map);
    head.resize(64 * injector::SECTOR, 0);
    let end = (64 + sectors as u64 + volume_sectors as u64) * injector::SECTOR as u64;
    assert!(end <= size, "the scratch disk is too small");
    injector::write_all_at(&disk, &head, 0).unwrap();
    injector::write_all_at(&disk, area, 64 * injector::SECTOR as u64).unwrap();
    injector::write_all_at(&disk, volume, (64 + sectors as u64) * injector::SECTOR as u64).unwrap();
    disk.sync_all().unwrap();
    end
}

/// What the watcher, the player and music screens, an install, an update, a recovery and a restore do on a
/// Mac-formatted scratch virtual disk, when `RAINBOW_SCRATCH_MAC_DISK` names an empty one, such as `PhysicalDrive3`.
/// CI attaches one with `diskpart` and no partition table. The test lays it out as a Mac-formatted iPod's, with an
/// HFS+ volume with no journal as fs-mac makes it, and the installer writes the volume through its own HFS+ writer.
/// With `RAINBOW_SCRATCH_MAC_OUT` set it saves the disk there afterwards, for `fsck_hfs` on a Mac. Never point it at
/// an iPod or any disk that holds something.
#[cfg(windows)]
#[test]
fn installs_updates_recovers_and_restores_on_a_mac_formatted_scratch_windows_disk() {
    use installer_core::recognise::{self, Scheme};
    use installer_core::usb::Identity;
    use installer_core::watch::{Computer, UsbDisk};
    use installer_core::intent;
    use player_volume::{testing, Volume};
    let Ok(name) = std::env::var("RAINBOW_SCRATCH_MAC_DISK") else {
        eprintln!("skipped: set RAINBOW_SCRATCH_MAC_DISK");
        return;
    };
    let number = platform::pnp::disk_number(&name).expect("RAINBOW_SCRATCH_MAC_DISK names a disk");
    let bsd = platform::pnp::disk_name(number);
    let usb = UsbDisk { bsd: bsd.clone(), usb: Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() }, serial: None };
    let stock = synthetic::stock();
    let size = platform::Host.describe(&usb).size;

    // The volume, with the SysInfo a player writes, made in memory.
    let (dev, cable) = testing::CutDevice::new(testing::blank(16 << 20), None, 1);
    let redo = folder("windows-mac-redo");
    let (made, _) = player_volume::hfs::Hfs::open(Box::new(dev), "made", &redo).unwrap();
    made.create_dir_all("iPod_Control/Device").unwrap();
    made.write("iPod_Control/Device/SysInfo", b"buildID: 0x03118000 (3.1.1)\n").unwrap();
    drop(made);
    let end = lay_out_as_mac_ipod(number, size, &stock, &cable.image());

    // What the watcher reads: a disk that isn't on USB and has no drive letter, and a Mac-formatted iPod's layout,
    // which Windows installs on. The read keeps its handle, so the player's software is read from the volume.
    assert_eq!(platform::identity(&bsd), Ok(None));
    assert!(platform::Host.ipods().unwrap().iter().all(|d| d.bsd != bsd));
    assert_eq!(platform::mount_point(&bsd), None);
    assert_eq!(platform::Host.describe(&usb).software, None, "nothing reads the volume before the watcher's read");
    let mut whole = platform::Host.open(&usb, size).unwrap();
    let mut head = vec![0u8; injector::disk::HEAD];
    whole.read_at(0, &mut head).unwrap();
    drop(whole);
    let layout = recognise::disk_layout(&head, &model()).unwrap();
    assert_eq!((layout.scheme, layout.firmware.start_lba, layout.data_index), (Scheme::Apple, 64, 2));
    assert_eq!(recognise::installable(&layout, &model()), Ok(()));
    assert_eq!(firmware_area_of(&bsd), stock);
    let described = platform::Host.describe(&usb);
    assert_eq!((described.software.as_deref(), described.rainbos), (Some("3.1.1"), None));

    let dir = folder("windows-mac-disk");
    let state = dir.join("state");
    let first = release(&dir, 0x1000, "c0ffee00");
    let artists = ids(&["album-artists"]);
    let music = || platform::music_volume(&bsd, false).expect("the Mac-formatted volume is opened").unwrap();

    // An install writes the firmware area, then the volume through the same handle.
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    let done = install::run(&mut disk, &model(), &state, &request(&first, &stock, &artists, false), &mut |_| {}).unwrap();
    drop(disk);
    let installed = firmware_area_of(&bsd);
    let osos = parse(&installed).unwrap().find("osos").unwrap().data();
    assert_eq!(&installed[osos][0x1000..], [0xc0, 0xff, 0xee, 0x00]);
    assert_eq!(fs::read(done.backup.unwrap()).unwrap(), stock);
    assert_eq!(platform::mount_point(&bsd), None);
    assert_eq!(volume::extensions(&music()).unwrap(), artists);
    assert_eq!(platform::Host.describe(&usb).rainbos.as_deref(), Some("0.2"));

    // An update that changes only the features leaves the firmware area alone and opens the disk only to write the
    // volume.
    let both = ids(&["album-artists", "album-art"]);
    let on_player = osos_sha(&installed);
    let req = Request { osos_on_player: Some(&on_player), ..request(&first, &stock, &both, false) };
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    assert!(install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap().backup.is_none());
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert_eq!(volume::extensions(&music()).unwrap(), ids(&["album-art", "album-artists"]));
    assert!(music().stat(volume::ART_DIR).is_ok_and(|s| s.dir));

    // A change to the volume cut off part way leaves a redo file on this computer. The first cut that does is found
    // by pulling the cable after one more write each time.
    struct PulledVolume {
        dev: FileDevice,
        writes: usize,
    }
    impl BlockDevice for PulledVolume {
        fn len(&self) -> u64 {
            self.dev.len()
        }
        fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
            self.dev.read_at(offset, buf)
        }
        fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
            if self.writes == 0 {
                return Err(io::Error::new(io::ErrorKind::BrokenPipe, "the cable was pulled"));
            }
            self.writes -= 1;
            self.dev.write_at(offset, data)
        }
        fn sync(&mut self) -> io::Result<()> {
            self.dev.sync()
        }
    }
    let state_dir = intent::state_dir();
    let redo_count = || {
        fs::read_dir(&state_dir)
            .map(|d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".redo")).count())
            .unwrap_or(0)
    };
    let p = player_volume::hfs::partition(&head).unwrap().unwrap();
    let raw = || fs::OpenOptions::new().read(true).write(true).open(platform::pnp::disk_path(number)).unwrap();
    let left_a_redo = (1..400).any(|writes| {
        let dev = PulledVolume { dev: injector::disk::partition_device(raw(), &p), writes };
        let (v, _) = player_volume::hfs::Hfs::open(Box::new(dev), &bsd, &state_dir).unwrap();
        let _ = v.write("RainbOS/cut.txt", &[7u8; 100_000]);
        drop(v);
        redo_count() == 1
    });
    assert!(left_a_redo, "no cut left a redo file");

    // The next arrival reads the disk, and reading the volume writes nothing: it says the change needs finishing, and
    // the player's RainbOS version isn't read.
    drop(platform::Host.open(&usb, size).unwrap());
    match platform::music_volume(&bsd, false) {
        Some(Err(e)) => assert!(e.contains("didn't finish") && e.contains("putting back"), "{e}"),
        other => panic!("{:?}", other.map(|r| r.map(|_| ()))),
    }
    assert_eq!(platform::Host.describe(&usb).rainbos, None);
    assert_eq!(redo_count(), 1);

    // A volume the writer can't open stops an install before the firmware area changes: here a volume header that
    // something else has changed since the redo file was written.
    let header_at = p.start_lba as u64 * injector::SECTOR as u64 + 1024;
    let flip_checked_date = || {
        let disk = raw();
        let mut sector = vec![0u8; injector::SECTOR];
        injector::read_exact_at(&disk, &mut sector, header_at).unwrap();
        sector[28] ^= 0xff;
        injector::write_all_at(&disk, &sector, header_at).unwrap();
        disk.sync_all().unwrap();
    };
    flip_checked_date();
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    let err = install::run(&mut disk, &model(), &state, &request(&first, &stock, &both, false), &mut |_| {}).unwrap_err();
    drop(disk);
    assert!(err.starts_with("Your iPod's music volume can't be written") && err.contains("something else has written"), "{err}");
    assert_eq!(firmware_area_of(&bsd), installed);
    flip_checked_date();

    // An install opens the volume to write before the firmware area, which finishes the change.
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    install::run(&mut disk, &model(), &state, &request(&first, &stock, &both, false), &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(redo_count(), 0);
    let installed = firmware_area_of(&bsd);
    let osos = parse(&installed).unwrap().find("osos").unwrap().data();
    assert_eq!(&installed[osos][0x1000..], [0xc0, 0xff, 0xee, 0x00]);
    assert_eq!(volume::extensions(&music()).unwrap(), ids(&["album-art", "album-artists"]));

    // A write cut off part way leaves the volume as it was, and recovery writes the backup taken before it.
    let second = versioned(&dir, "0.3", 0x1000, "deadbeef0badf00d");
    let mut cut = Cut { disk: platform::HostDisk::scratch(&bsd, model()), writes: 1 };
    let err = install::run(&mut cut, &model(), &state, &request(&second, &stock, &artists, false), &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing stopped part way"), "{err}");
    drop(cut);
    assert_ne!(firmware_area_of(&bsd), installed);
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert_eq!(volume::version(&music()).as_deref(), Some("0.2"));

    // Apple's software goes back from the first copy saved, and RainbOS's folder with it when asked.
    let saved = recover::saved(&state, PLAYER, &model());
    let apple = saved.iter().find(|s| s.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("a copy of Apple's software");
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::put_back(&mut disk, &model(), &state, PLAYER, &apple.name, true, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), stock);
    let after = music();
    assert!(after.stat("RainbOS").is_err());
    assert_eq!(after.read("iPod_Control/Device/SysInfo").unwrap(), b"buildID: 0x03118000 (3.1.1)\n");
    drop(after);

    // Every change finished, so no redo file is left, and fs-mac's own check finds the volume whole.
    let redo_files: Vec<_> = fs::read_dir(intent::state_dir())
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.ends_with(".redo")).collect())
        .unwrap_or_default();
    assert_eq!(redo_files, Vec::<String>::new());
    let disk = fs::File::open(platform::pnp::disk_path(number)).unwrap();
    let mut bytes = vec![0u8; end as usize];
    for (i, chunk) in bytes.chunks_mut(1 << 20).enumerate() {
        injector::read_exact_at(&disk, chunk, (i << 20) as u64).unwrap();
    }
    drop(disk);
    let p = player_volume::hfs::partition(&bytes[..injector::disk::HEAD]).unwrap().unwrap();
    let volume_bytes = bytes[p.start_lba as usize * injector::SECTOR..].to_vec();
    let (checked, _) =
        player_volume::hfs::Hfs::open(Box::new(testing::CutDevice::new(volume_bytes, None, 1).0), "checked", &redo).unwrap();
    assert_eq!(checked.check().unwrap(), Vec::<String>::new());
    if let Some(out) = std::env::var_os("RAINBOW_SCRATCH_MAC_OUT") {
        fs::write(out, &bytes).unwrap();
    }
}

/// A disk image attached as a disk, detached again when dropped, even after a failed assertion.
#[cfg(target_os = "macos")]
struct Attached {
    bsd: String,
}

#[cfg(target_os = "macos")]
impl Drop for Attached {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil").args(["detach", "-force", &self.bsd]).output();
    }
}

#[cfg(target_os = "macos")]
fn hdiutil(args: &[&str]) -> String {
    let out = std::process::Command::new("/usr/bin/hdiutil").args(args).output().unwrap();
    assert!(out.status.success(), "hdiutil {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// Builds in `dir` a disk image laid out as a Mac-formatted iPod's and attaches it: an Apple partition map of
/// 512-byte blocks, `area` as the Apple_MDFW partition at block 64, and a journaled HFS+ volume, which hdiutil makes,
/// as the Apple_HFS partition after it. No byte of it is Apple's.
#[cfg(target_os = "macos")]
fn attach_mac_formatted(dir: &Path, area: &[u8]) -> Attached {
    let (volume, raw, image) = (dir.join("volume.dmg"), dir.join("volume.cdr"), dir.join("ipod.img"));
    for f in [&volume, &raw, &image] {
        let _ = fs::remove_file(f);
    }
    let path = |p: &Path| p.to_str().unwrap().to_string();
    hdiutil(&["create", "-quiet", "-fs", "HFS+J", "-layout", "NONE", "-size", "16m", "-volname", "SCRATCH IPOD", &path(&volume)]);
    hdiutil(&["convert", "-quiet", &path(&volume), "-format", "UDTO", "-o", &path(&dir.join("volume"))]);
    let hfs = fs::read(&raw).unwrap();
    let sectors = (area.len() / injector::SECTOR) as u32;
    let hfs_sectors = (hfs.len() / injector::SECTOR) as u32;
    let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, sectors), ("Apple_HFS", 64 + sectors, hfs_sectors)];
    let mut disk = injector::disk::synthetic_apple_map(512, &map);
    disk.resize(64 * injector::SECTOR, 0);
    disk.extend_from_slice(area);
    disk.extend_from_slice(&hfs);
    fs::write(&image, disk).unwrap();
    let said = hdiutil(&["attach", "-imagekey", "diskimage-class=CRawDiskImage", "-nobrowse", &path(&image)]);
    let bsd = said.split_whitespace().next().and_then(|d| d.strip_prefix("/dev/")).expect("hdiutil names the disk");
    Attached { bsd: bsd.to_string() }
}

/// What the watcher's read, an install, an update, a recovery, a restore and a held volume do on a Mac-formatted
/// scratch disk image, when `RAINBOW_SCRATCH_MAC_DIR` names a folder to build it in, outside the repository. The
/// image is attached as a disk and detached at the end; nothing else is opened.
#[cfg(target_os = "macos")]
#[test]
fn installs_updates_recovers_and_restores_on_a_mac_formatted_scratch_disk_image() {
    use installer_core::recognise::{self, Scheme};
    let Ok(scratch) = std::env::var("RAINBOW_SCRATCH_MAC_DIR") else {
        eprintln!("skipped: set RAINBOW_SCRATCH_MAC_DIR");
        return;
    };
    let scratch = PathBuf::from(scratch);
    fs::create_dir_all(&scratch).unwrap();
    let stock = synthetic::stock();
    let attached = attach_mac_formatted(&scratch, &stock);
    let bsd = attached.bsd.clone();

    // What the watcher reads: a disk that isn't on USB, its HFS+ volume, and a Mac-formatted iPod's layout. With no
    // USB device attached at all, ioreg prints nothing to read.
    assert!(!matches!(platform::identity(&bsd), Ok(Some(_))));
    let volume = platform::mount_point(&bsd).expect("the scratch volume is mounted");
    let (dev, head) = platform::open_firmware(&bsd, &model(), false).unwrap();
    drop(dev);
    let layout = recognise::disk_layout(&head, &model()).unwrap();
    assert_eq!((layout.scheme, layout.firmware.start_lba, layout.data_index), (Scheme::Apple, 64, 2));
    assert_eq!(recognise::installable(&layout, &model()), Ok(()));
    assert_eq!(firmware_area_of(&bsd), stock);

    let dir = folder("mac-disk");
    let state = dir.join("state");
    let first = release(&dir, 0x1000, "c0ffee00");
    let artists = ids(&["album-artists"]);

    // An install writes the firmware area with the volume unmounted, then adds the features once it is back.
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    let done = install::run(&mut disk, &model(), &state, &request(&first, &stock, &artists, false), &mut |_| {}).unwrap();
    drop(disk);
    let installed = firmware_area_of(&bsd);
    let osos = parse(&installed).unwrap().find("osos").unwrap().data();
    assert_eq!(&installed[osos][0x1000..], [0xc0, 0xff, 0xee, 0x00]);
    let (saved, record) = backup::load(done.backup.as_ref().unwrap()).unwrap();
    assert_eq!(saved, stock);
    let map = record.partition_map.expect("the backup keeps the partition map");
    assert_eq!(map.len(), 2 * 4 * injector::SECTOR, "the map is four sectors, in hex");
    let volume = platform::mount_point(&bsd).unwrap_or(volume);
    assert_eq!(volume::extensions(&volume).unwrap(), artists);
    assert!(volume.join(volume::ART_DIR).is_dir());

    // An update that changes only the features leaves the firmware area alone.
    let both = ids(&["album-artists", "album-art"]);
    let on_player = osos_sha(&installed);
    let req = Request { osos_on_player: Some(&on_player), ..request(&first, &stock, &both, false) };
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    assert!(install::run(&mut disk, &model(), &state, &req, &mut |_| {}).unwrap().backup.is_none());
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert_eq!(volume::extensions(&volume).unwrap(), ids(&["album-art", "album-artists"]));

    // A write cut off part way brings the volume back, and recovery writes the backup taken before it.
    let second = versioned(&dir, "0.3", 0x1000, "deadbeef0badf00d");
    let mut cut = Cut { disk: platform::HostDisk::scratch(&bsd, model()), writes: 1 };
    let err = install::run(&mut cut, &model(), &state, &request(&second, &stock, &artists, false), &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing stopped part way"), "{err}");
    drop(cut);
    assert_ne!(firmware_area_of(&bsd), installed);
    let volume = platform::mount_point(&bsd).expect("the volume came back after the failed write");
    assert!(volume.join("RainbOS").is_dir());
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::run(&mut disk, &model(), &state, PLAYER, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), installed);
    assert!(recover::unfinished(&state, PLAYER).is_none());

    // Apple's software goes back from the first copy saved, and RainbOS's folder with it when asked.
    let saved = recover::saved(&state, PLAYER, &model());
    let apple = saved.iter().find(|s| s.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("a copy of Apple's software");
    let mut disk = platform::HostDisk::scratch(&bsd, model());
    recover::put_back(&mut disk, &model(), &state, PLAYER, &apple.name, true, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(firmware_area_of(&bsd), stock);
    let volume = platform::mount_point(&bsd).expect("the volume is mounted again");
    assert!(!volume.join("RainbOS").exists());

    // A program that lets go of the volume while unmounting is tried again doesn't stop a write.
    let held = volume.join("held.txt");
    fs::write(&held, b"open").unwrap();
    let file = fs::File::open(&held).unwrap();
    let let_go = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        drop(file);
    });
    let (dev, _) = platform::open_firmware(&bsd, &model(), true).expect("unmounted once the file was closed");
    drop(dev);
    let_go.join().unwrap();
    platform::mount_disk(&bsd).unwrap();

    // One that holds it throughout is named, and the disk is neither opened for writing nor left unmounted.
    let volume = (0..80)
        .find_map(|_| platform::mount_point(&bsd).or_else(|| { std::thread::sleep(std::time::Duration::from_millis(250)); None }))
        .expect("the volume is mounted again");
    let file = fs::File::open(volume.join("held.txt")).unwrap();
    let e = platform::open_firmware(&bsd, &model(), true).map(|_| ()).unwrap_err();
    assert!(e.contains("its music volume, so macOS couldn't unmount it") && e.contains("tried for 18 seconds"), "{e}");
    assert_eq!(platform::mount_point(&bsd), Some(volume));
    drop(file);
    assert_eq!(firmware_area_of(&bsd), stock);

    // Everything the installer wrote left the volume whole.
    let unmounted = std::process::Command::new("/usr/sbin/diskutil").args(["unmountDisk", &bsd]).output().unwrap();
    assert!(unmounted.status.success(), "{}", String::from_utf8_lossy(&unmounted.stderr));
    let slice = format!("/dev/r{bsd}s{}", layout.data_index + 1);
    let checked = std::process::Command::new("/sbin/fsck_hfs").args(["-n", "-f", &slice]).output().unwrap();
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stdout));
    drop(attached);
}
