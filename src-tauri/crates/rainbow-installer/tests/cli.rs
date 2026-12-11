//! The command line end to end against files. Tests that need Apple's stock binary and a captured firmware area
//! run only when `RAINBOW_STOCK` and `RAINBOW_AREA` name them, and skip otherwise.

use firmware_format::{assemble, parse, synthetic, Layout};
use injector::{BlockDevice, FileDevice};
use installer_core::install;
use installer_core::model::Model;
use std::path::{Path, PathBuf};
use std::process::Command;

const LAYOUT: Layout = Layout { moved_aupd_offset: 0x6400, max_osos_len: 0x2000 };

struct Run {
    ok: bool,
    out: String,
}

/// Runs the command line with `dir` as its state directory, so each test has its own intent record.
fn cli(dir: &Path, args: &[&str]) -> Run {
    let o = Command::new(env!("CARGO_BIN_EXE_rainbow-installer"))
        .args(args)
        .env("RAINBOW_INSTALLER_STATE", dir.join("state"))
        .output()
        .unwrap();
    let out = String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr);
    Run { ok: o.status.success(), out }
}

fn tmp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("rainbow-installer-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn fixture(name: &str) -> String {
    format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))
}

/// A player area in the stock shape, and the area a one-word change to its osos would make.
fn player_and_intended() -> (Vec<u8>, Vec<u8>) {
    let player = synthetic::stock();
    let mut osos = player[0x4600..0x5600].to_vec();
    osos[0x40] ^= 0xff;
    let intended = assemble(&player, &player, &osos, &LAYOUT).unwrap();
    (player, intended)
}

#[test]
fn backup_write_and_restore_round_trip_on_a_file() {
    let dir = tmp("round-trip");
    let (player, intended) = player_and_intended();
    let (area, backup, image) = (dir.join("area.bin"), dir.join("backup.bin"), dir.join("image.bin"));
    std::fs::write(&area, &player).unwrap();
    std::fs::write(&image, &intended).unwrap();

    let r = cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&backup).unwrap(), player);

    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&image), "--backup", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), intended);
    assert!(!dir.join("state/intent.json").exists());

    let r = cli(&dir, &["restore", "--file", s(&area), "--backup", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), player);
}

#[test]
fn restore_refuses_a_backup_that_changed_after_it_was_taken() {
    let dir = tmp("changed-backup");
    let (player, _) = player_and_intended();
    let (area, backup) = (dir.join("area.bin"), dir.join("backup.bin"));
    std::fs::write(&area, &player).unwrap();
    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);
    let mut b = std::fs::read(&backup).unwrap();
    b[0x5000] ^= 1;
    std::fs::write(&backup, &b).unwrap();

    let r = cli(&dir, &["restore", "--file", s(&area), "--backup", s(&backup)]);
    assert!(!r.ok);
    assert!(r.out.contains("no longer hashes to what was recorded"), "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), player);
}

#[test]
fn write_refuses_a_player_that_changed_since_its_backup() {
    let dir = tmp("changed-player");
    let (player, intended) = player_and_intended();
    let (area, backup, image) = (dir.join("area.bin"), dir.join("backup.bin"), dir.join("image.bin"));
    std::fs::write(&area, &player).unwrap();
    std::fs::write(&image, &intended).unwrap();
    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);
    let mut changed = player.clone();
    changed[0x7f00] ^= 1;
    std::fs::write(&area, &changed).unwrap();

    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&image), "--backup", s(&backup)]);
    assert!(!r.ok);
    assert!(r.out.contains("changed since this backup was taken"), "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), changed);
}

#[test]
fn an_unfinished_write_allows_only_a_restore() {
    let dir = tmp("unfinished");
    let (player, intended) = player_and_intended();
    let (area, backup, image) = (dir.join("area.bin"), dir.join("backup.bin"), dir.join("image.bin"));
    std::fs::write(&area, &player).unwrap();
    std::fs::write(&image, &intended).unwrap();
    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);
    std::fs::create_dir_all(dir.join("state")).unwrap();
    std::fs::write(dir.join("state/intent.json"), "half a record").unwrap();
    let mut half = player.clone();
    half[0x4800] ^= 0xff;
    std::fs::write(&area, &half).unwrap();

    let r = cli(&dir, &["backup", "--file", s(&area), "--out", s(&dir.join("again.bin"))]);
    assert!(!r.ok && r.out.contains("says a write did not finish"), "{}", r.out);
    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&image), "--backup", s(&backup)]);
    assert!(!r.ok && r.out.contains("says a write did not finish"), "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), half);

    let r = cli(&dir, &["restore", "--file", s(&area), "--backup", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), player);
    assert!(!dir.join("state/intent.json").exists());
}

#[test]
fn write_asks_before_removing_a_rockbox_loader() {
    let dir = tmp("rockbox");
    let (mut player, _) = player_and_intended();
    player[0x4600 + 0x800..0x4600 + 0x80f].copy_from_slice(b"Loading Rockbox");
    player[0x4200 + 24..0x4200 + 28].copy_from_slice(&0x800u32.to_le_bytes());
    let sum = firmware_format::byte_sum(&player[0x4600..0x5600]);
    player[0x4200 + 28..0x4200 + 32].copy_from_slice(&sum.to_le_bytes());
    let stock = synthetic::stock();
    let intended = assemble(&player, &stock, &stock[0x4600..0x5600], &LAYOUT).unwrap();
    let (area, backup, image) = (dir.join("area.bin"), dir.join("backup.bin"), dir.join("image.bin"));
    std::fs::write(&area, &player).unwrap();
    std::fs::write(&image, &intended).unwrap();
    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);

    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&image), "--backup", s(&backup)]);
    assert!(!r.ok);
    assert!(r.out.contains("--remove-rockbox"), "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), player);

    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&image), "--backup", s(&backup), "--remove-rockbox"]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), intended);
}

#[test]
fn build_refuses_a_file_that_is_not_the_supported_firmware() {
    let dir = tmp("not-firmware");
    let (player, _) = player_and_intended();
    let (area, backup, other) = (dir.join("area.bin"), dir.join("backup.bin"), dir.join("other.bin"));
    std::fs::write(&area, &player).unwrap();
    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);

    std::fs::write(&other, b"not firmware at all").unwrap();
    let r = cli(&dir, &["build", "--stock", s(&other), "--base", s(&backup), "--out", s(&dir.join("i.bin"))]);
    assert!(!r.ok);
    assert!(r.out.contains("this is not iPod firmware; expected the RetailOS 3.1.1 firmware binary"), "{}", r.out);
    assert!(
        r.out.contains(
            "Apple still serves it: https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2691.20060912.ipDcw/iPod_4.3.1.1.ipsw"
        ),
        "{}",
        r.out
    );

    std::fs::write(&other, synthetic::stock()).unwrap();
    let r = cli(&dir, &["build", "--stock", s(&other), "--base", s(&backup), "--out", s(&dir.join("i.bin"))]);
    assert!(!r.ok);
    assert!(r.out.contains("this is iPod firmware with directory version 0x500b, but not the supported build"), "{}", r.out);
}

/// A player as the app's install sees it: a firmware area in a file and a folder for its data volume.
struct FileDisk {
    area: PathBuf,
    volume: PathBuf,
}

impl install::Disk for FileDisk {
    fn name(&self) -> String {
        "a file".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let file = std::fs::OpenOptions::new().read(true).write(true).open(&self.area).unwrap();
        Ok((Box::new(FileDevice::whole(file).unwrap()), None))
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        Ok(self.volume.clone())
    }
}

#[test]
fn restore_accepts_the_backup_the_apps_install_saved_in_the_store() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli-store-restore");
    let _ = std::fs::remove_dir_all(&dir);
    let (stock, state, rel) = (synthetic::stock(), dir.join("state"), dir.join("release"));
    std::fs::create_dir_all(rel.join("extensions")).unwrap();
    std::fs::write(rel.join("release.json"), r#"{"format": 1, "version": "0.2", "core": {"name": "RainbOS", "description": ""}}"#)
        .unwrap();
    let sha = installer_core::stock::sha256_hex(&stock);
    let core = format!(
        r#"{{"format": 1, "name": "core", "description": "", "stock_sha256": "{sha}",
            "writes": [{{"image": "osos", "offset": "0x1000", "data": "c0ffee00", "expect": "new"}}]}}"#
    );
    std::fs::write(rel.join("rainbos-core.json"), core).unwrap();
    let release = installer_core::release::read(&rel).unwrap();
    let (osos, aupd) = firmware_format::images(&stock).unwrap();
    let model = Model {
        stock_sha256: sha,
        stock_osos_sha256: installer_core::stock::sha256_hex(&stock[osos.data()]),
        stock_aupd_sha256: installer_core::stock::sha256_hex(&stock[aupd.extent()]),
        moved_aupd_offset: LAYOUT.moved_aupd_offset,
        max_osos_len: LAYOUT.max_osos_len,
        ..Model::ipod_4g_mono()
    };
    let mut disk = FileDisk { area: dir.join("area.bin"), volume: dir.join("volume") };
    std::fs::write(&disk.area, &stock).unwrap();
    let req = install::Request { player: "ipod-0a1b2c3d4e5f", stock: &stock, release: &release, extensions: &[], update: &[], remove_rockbox: false, osos_on_player: None };
    let done = install::run(&mut disk, &model, &state, &req, &mut |_| {}).unwrap();
    let backup = done.backup.unwrap();
    assert!(backup.starts_with(state.join("backups/ipod-0a1b2c3d4e5f")));
    assert_ne!(std::fs::read(&disk.area).unwrap(), stock);

    let r = cli(&dir, &["restore", "--file", s(&disk.area), "--backup", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&disk.area).unwrap(), stock);
}

/// Apple's stock binary and a captured firmware area, when the environment names them.
#[test]
fn covers_writes_the_album_art_file_to_a_volume() {
    let dir = tmp("covers");
    let volume = dir.join("volume");
    let r = cli(&dir, &["covers", "--volume", s(&volume)]);
    assert!(!r.ok && r.out.contains("iTunesDB"), "{}", r.out);

    // An iTunesDB with an empty track list: mhbd, one mhsd of type 1, an mhlt counting 0.
    let mut db = vec![0u8; 0x68 + 0x60 + 0x5c];
    for (at, tag, header, total) in [(0, b"mhbd", 0x68, db.len()), (0x68, b"mhsd", 0x60, 0x60 + 0x5c), (0xc8, b"mhlt", 0x5c, 0)] {
        db[at..at + 4].copy_from_slice(tag);
        db[at + 4..at + 8].copy_from_slice(&(header as u32).to_le_bytes());
        db[at + 8..at + 12].copy_from_slice(&(total as u32).to_le_bytes());
    }
    db[0x68 + 12] = 1;
    std::fs::create_dir_all(volume.join("iPod_Control/iTunes")).unwrap();
    std::fs::write(volume.join("iPod_Control/iTunes/iTunesDB"), db).unwrap();
    let r = cli(&dir, &["covers", "--volume", s(&volume)]);
    assert!(r.ok, "{}", r.out);
    assert!(r.out.contains("making album art: 0 of 0 albums read"), "{}", r.out);
    assert!(r.out.contains("0 tracks, 0 albums with art, 0 without, 0 pictures"), "{}", r.out);
    let covers = std::fs::read(volume.join("RainbOS/art/covers.bin")).unwrap();
    assert_eq!((&covers[..4], covers.len()), (&b"RBA1"[..], 32));
}

fn real_inputs() -> Option<(String, String)> {
    match (std::env::var("RAINBOW_STOCK"), std::env::var("RAINBOW_AREA")) {
        (Ok(s), Ok(a)) => Some((s, a)),
        _ => {
            eprintln!("skipped: set RAINBOW_STOCK and RAINBOW_AREA");
            None
        }
    }
}

#[test]
fn against_a_captured_area_builds_reproducibly_and_rehearses_a_write() {
    let Some((stock_path, area_path)) = real_inputs() else { return };
    let dir = tmp("captured");
    let stock = std::fs::read(&stock_path).unwrap();
    let captured = std::fs::read(&area_path).unwrap();
    let (area, backup) = (dir.join("area.bin"), dir.join("backup.bin"));
    std::fs::write(&area, &captured).unwrap();

    let r = cli(&dir, &["identify", "--file", s(&area), "--stock", &stock_path]);
    assert!(r.ok, "{}", r.out);
    assert!(r.out.contains("iPod 4th generation (mono) on RetailOS 3.1.1"), "{}", r.out);
    assert!(r.out.contains("Rockbox boot loader: present"), "{}", r.out);

    assert!(cli(&dir, &["backup", "--file", s(&area), "--out", s(&backup)]).ok);
    let build = |out: &str, patches: &[&str]| {
        let out = dir.join(out);
        let mut args = vec!["build", "--stock", &stock_path, "--base", s(&backup), "--out", s(&out)];
        for p in patches {
            args.extend(["--patch", p]);
        }
        let r = cli(&dir, &args);
        (r, out)
    };

    // Stock with no patches puts Apple's osos back, byte for byte, and leaves aupd where the player has it.
    let (r, plain) = build("plain.bin", &[]);
    assert!(r.ok, "{}", r.out);
    let plain = std::fs::read(plain).unwrap();
    let osos = |a: &[u8]| a[parse(a).unwrap().find("osos").unwrap().data()].to_vec();
    assert_eq!(osos(&plain), osos(&stock));
    assert_eq!(parse(&plain).unwrap().find("aupd").unwrap().dev_offset, 0x367800);

    // A test patch builds the same bytes twice.
    let test_patch = fixture("test-patch.json");
    let (r1, one) = build("one.bin", &[&test_patch]);
    let (r2, two) = build("two.bin", &[&test_patch]);
    assert!(r1.ok && r2.ok, "{}{}", r1.out, r2.out);
    let one = std::fs::read(one).unwrap();
    assert_eq!(one, std::fs::read(two).unwrap());
    assert_eq!(osos(&one).len(), osos(&stock).len() + 256);

    // Two patches that write the same bytes are refused.
    let (r, out) = build("overlap.bin", &[&test_patch, &fixture("overlapping-patch.json")]);
    assert!(!r.ok);
    assert!(r.out.contains("both write osos bytes 0x356f80..0x356f84"), "{}", r.out);
    assert!(!out.exists());

    // The write of an unmodified stock image, and the restore, rehearsed on the copy.
    let plain_path = dir.join("plain.bin");
    let r = cli(&dir, &["write", "--file", s(&area), "--image", s(&plain_path), "--backup", s(&backup), "--remove-rockbox"]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), plain);
    let r = cli(&dir, &["restore", "--file", s(&area), "--backup", s(&backup)]);
    assert!(r.ok, "{}", r.out);
    assert_eq!(std::fs::read(&area).unwrap(), captured);
}

#[cfg(target_os = "linux")]
#[test]
fn takes_a_linux_disk_by_name_or_path_and_refuses_one_not_on_usb() {
    let dir = tmp("not-usb");
    for disk in ["sdz", "/dev/sdz"] {
        let o = Command::new(env!("CARGO_BIN_EXE_rainbow-installer"))
            .args(["identify", "--disk", disk])
            .env("RAINBOW_INSTALLER_STATE", dir.join("state"))
            .env("RAINBOW_INSTALLER_SYSFS", dir.join("no-sysfs"))
            .output()
            .unwrap();
        assert!(!o.status.success());
        let err = String::from_utf8_lossy(&o.stderr);
        assert!(err.contains("sdz is not a USB disk"), "{err}");
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
#[test]
fn says_a_disk_cant_be_reached_on_this_system_yet() {
    let dir = tmp("unsupported");
    let r = cli(&dir, &["identify", "--disk", "sdb"]);
    assert!(!r.ok);
    assert!(r.out.contains("can't reach an iPod on"), "{}", r.out);
}

#[cfg(windows)]
#[test]
fn names_windows_disks_by_number() {
    let dir = tmp("windows-disks");
    let r = cli(&dir, &["identify", "--disk", r"\\.\PhysicalDrive99"]);
    assert!(!r.ok);
    assert!(r.out.contains("PhysicalDrive99 is not a USB disk"), "{}", r.out);
    let r = cli(&dir, &["identify", "--disk", "sdb"]);
    assert!(r.out.contains("name it as PhysicalDriveN"), "{}", r.out);
}

/// The copy of the command line that opens disks as administrator hands an open disk to this process, started
/// plainly and through User Account Control, when `RAINBOW_SCRATCH_DISK` names a scratch disk this process could
/// open itself. It is only read.
#[cfg(windows)]
#[test]
fn the_administrator_copy_hands_over_an_open_disk() {
    use installer_core::platform::{self, pnp};
    let Ok(name) = std::env::var("RAINBOW_SCRATCH_DISK") else {
        eprintln!("skipped: set RAINBOW_SCRATCH_DISK");
        return;
    };
    let path = pnp::disk_path(pnp::disk_number(&name).expect("RAINBOW_SCRATCH_DISK names a disk"));
    let helper = Path::new(env!("CARGO_BIN_EXE_rainbow-installer"));
    for elevate in [false, true] {
        let files = platform::open_with_helper(helper, elevate, &[path.clone()], false).unwrap();
        let sector0 = injector::disk::read_sector0(&files[0]).unwrap();
        assert_eq!(sector0[510..], [0x55, 0xaa], "elevate: {elevate}");
    }
    let refused = platform::open_with_helper(helper, false, &[r"C:\Windows\win.ini".to_string()], false).unwrap_err();
    assert!(refused.contains("couldn't open"), "{refused}");
}
