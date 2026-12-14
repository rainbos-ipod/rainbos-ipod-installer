//! The HFS+ writer against Apple's own tools, on this Mac: volumes `hdiutil` makes with `newfs_hfs`, journaled and
//! not, the installer's kind of work on them, a pulled cable at writes spread through it, and `fsck_hfs` and a
//! macOS mount afterwards. It runs when `RAINBOW_SCRATCH_HFS_DIR` names a folder for the disk images, and attaches
//! only images it made there.
//!
//! It also measures fs-mac writing on its own, in place, against the same cuts, and prints what it found.

#![cfg(target_os = "macos")]

use player_volume::hfs::{Hfs, Redone};
use player_volume::testing::{self, CutDevice};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn run(cmd: &str, args: &[&str]) -> (bool, String) {
    let out = Command::new(cmd).args(args).output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr);
    (out.status.success(), text)
}

/// An HFS+ volume of `fs` (`HFS+` or `HFS+J`) holding `testing::before()`, as `newfs_hfs` and macOS make it.
fn volume(dir: &Path, fs_kind: &str) -> Vec<u8> {
    let src = dir.join(format!("src-{fs_kind}"));
    let _ = fs::remove_dir_all(&src);
    for (rel, bytes) in testing::before() {
        let path = src.join(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    let out = dir.join(format!("made-{fs_kind}"));
    let _ = fs::remove_file(out.with_extension("cdr"));
    let (ok, text) = run(
        "hdiutil",
        &["create", "-quiet", "-fs", fs_kind, "-layout", "NONE", "-volname", "IPOD", "-size", "16m", "-format", "UDTO"]
            .iter()
            .copied()
            .chain(["-srcfolder", src.to_str().unwrap(), out.to_str().unwrap()])
            .collect::<Vec<_>>(),
    );
    assert!(ok, "hdiutil create: {text}");
    let image = fs::read(out.with_extension("cdr")).unwrap();
    fs::remove_file(out.with_extension("cdr")).unwrap();
    fs::remove_dir_all(src).unwrap();
    image
}

/// Attaches the image at `path` and returns its device, such as `/dev/disk7`.
fn attach(path: &Path, extra: &[&str]) -> String {
    let mut args = vec!["attach", "-imagekey", "diskimage-class=CRawDiskImage", "-nobrowse"];
    args.extend_from_slice(extra);
    args.push(path.to_str().unwrap());
    let (ok, text) = run("hdiutil", &args);
    assert!(ok, "hdiutil attach: {text}");
    text.split_whitespace().find(|w| w.starts_with("/dev/disk")).unwrap().to_string()
}

fn detach(dev: &str) {
    for _ in 0..10 {
        if run("hdiutil", &["detach", dev]).0 || run("hdiutil", &["detach", "-force", dev]).0 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
    panic!("couldn't detach {dev}");
}

/// What `fsck_hfs` says of the image: `(clean, its output)`, checking only, or repairing with `repair`.
fn fsck(path: &Path, repair: bool) -> (bool, String) {
    let dev = attach(path, &["-nomount"]);
    let raw = dev.replace("/dev/disk", "/dev/rdisk");
    let result = run("fsck_hfs", &[if repair { "-fy" } else { "-fn" }, &raw]);
    detach(&dev);
    result
}

/// Mounts the image, read-write when `write` (so macOS replays its journal), and returns `testing::steps_done` of it.
fn mounted_steps(path: &Path, write: bool) -> Result<usize, String> {
    let at = path.with_extension("mnt");
    fs::create_dir_all(&at).unwrap();
    let mut extra = vec!["-mountpoint", at.to_str().unwrap()];
    if !write {
        extra.push("-readonly");
    }
    let dev = attach(path, &extra);
    let done = testing::steps_done(&at);
    detach(&dev);
    let _ = fs::remove_dir(&at);
    done
}

/// Whether the volume's journal holds a transaction: its header's start and end differ.
fn dirty_journal(image: &[u8]) -> bool {
    let be = |at: usize| u32::from_be_bytes(image[at..at + 4].try_into().unwrap()) as usize;
    let jib = be(1024 + 12) * be(1024 + 40);
    let at = u64::from_be_bytes(image[jib + 36..jib + 44].try_into().unwrap()) as usize;
    let header = fs_mac::hfsplus_journal::JournalHeader::parse(&image[at..at + 512]).unwrap();
    !header.is_empty()
}

#[derive(Default, Debug)]
struct Tally {
    cuts: usize,
    /// Cut images `fsck_hfs` finds damaged before anything replays or repairs them.
    torn: usize,
    /// Cut images whose journal holds a transaction not yet all in place.
    dirty: usize,
    fsck_failed: usize,
    repaired_but_lost: usize,
    redone: usize,
    replayed: usize,
}

#[test]
fn the_installers_work_survives_a_pulled_cable_on_volumes_macos_made() {
    let Some(dir) = std::env::var_os("RAINBOW_SCRATCH_HFS_DIR").map(PathBuf::from) else {
        eprintln!("RAINBOW_SCRATCH_HFS_DIR is not set; skipping");
        return;
    };
    let dir = dir.join("hfs-writer");
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    let samples: u64 = std::env::var("RAINBOW_HFS_CUTS").ok().and_then(|n| n.parse().ok()).unwrap_or(24);
    let img = dir.join("volume.img");
    let redo = dir.join("redo");
    fs::create_dir_all(&redo).unwrap();

    for kind in ["HFS+J", "HFS+"] {
        let before = volume(&dir, kind);
        fs::write(&img, &before).unwrap();
        assert!(fsck(&img, false).0, "{kind} as made");

        // The whole work, uncut.
        let (dev, cable) = CutDevice::new(before.clone(), None, 1);
        let (v, opened) = Hfs::open(Box::new(dev), kind, &redo).unwrap();
        assert_eq!(opened.journaled, kind == "HFS+J");
        testing::work(&v).unwrap();
        drop(v);
        let writes = cable.writes();
        fs::write(&img, cable.image()).unwrap();
        let image = cable.image();
        let attributes = u32::from_be_bytes(image[1028..1032].try_into().unwrap());
        assert!(attributes & (1 << 8) != 0, "{kind} after the work isn't marked cleanly unmounted");
        let (clean, text) = fsck(&img, false);
        assert!(clean, "{kind} after the work: {text}");
        assert_eq!(mounted_steps(&img, false), Ok(testing::after().len()), "{kind} after the work");

        let cuts: Vec<u64> = (0..samples).map(|i| i * writes / samples).collect();
        let (mut ours, mut macos, mut alone) = (Tally::default(), Tally::default(), Tally::default());
        for &cut in &cuts {
            let seed = cut * 7919 + 3;
            let (dev, cable) = CutDevice::new(before.clone(), Some(cut), seed);
            let (v, _) = Hfs::open(Box::new(dev), kind, &redo).unwrap();
            assert!(testing::work(&v).is_err());
            drop(v);
            let cut_image = cable.image();

            // macOS on its own: it replays a journal when it mounts the volume; a volume with no journal is
            // repaired by fsck_hfs.
            if kind == "HFS+J" {
                fs::write(&img, &cut_image).unwrap();
                macos.cuts += 1;
                macos.torn += usize::from(!fsck(&img, false).0);
                let was_dirty = dirty_journal(&cut_image);
                macos.dirty += usize::from(was_dirty);
                let done = mounted_steps(&img, true);
                let (clean, text) = fsck(&img, false);
                macos.fsck_failed += usize::from(!clean);
                assert!(clean, "{kind} cut at write {cut} of {writes}, mounted by macOS: {text}");
                done.unwrap_or_else(|e| panic!("{kind} cut at write {cut}, mounted by macOS: {e}"));
                assert!(!dirty_journal(&fs::read(&img).unwrap()), "macOS left the journal of the cut at {cut} dirty");
            } else {
                // Taken to a Mac before the installer opens it again: the header says it wasn't cleanly unmounted,
                // so macOS checks it with fsck_hfs before it mounts it. Measured, not required: the redo file is
                // what makes this case whole.
                fs::write(&img, &cut_image).unwrap();
                macos.cuts += 1;
                if !fsck(&img, false).0 {
                    macos.torn += 1;
                    let (repaired, _) = fsck(&img, true);
                    macos.fsck_failed += usize::from(!repaired);
                    macos.repaired_but_lost += usize::from(!repaired || mounted_steps(&img, false).is_err());
                }
            }

            // The installer opening it again, as on Windows.
            let (dev, after) = CutDevice::new(cut_image, None, 1);
            let (v, opened) = Hfs::open(Box::new(dev), kind, &redo).unwrap_or_else(|e| panic!("cut at {cut}: {e}"));
            drop(v);
            ours.cuts += 1;
            ours.redone += usize::from(opened.redone == Redone::Finished);
            ours.replayed += opened.replayed;
            fs::write(&img, after.image()).unwrap();
            let (clean, text) = fsck(&img, false);
            ours.fsck_failed += usize::from(!clean);
            assert!(clean, "{kind} cut at write {cut} of {writes}, opened again: {text}");
            mounted_steps(&img, false).unwrap_or_else(|e| panic!("{kind} cut at write {cut}, opened again: {e}"));
        }

        // fs-mac on its own, cut at the same share of its own writes.
        let (dev, cable) = CutDevice::new(before.clone(), None, 1);
        testing::work(&Hfs::open_in_place(Box::new(dev), kind).unwrap()).unwrap();
        let alone_writes = cable.writes();
        for i in 0..samples {
            let cut = i * alone_writes / samples;
            let (dev, cable) = CutDevice::new(before.clone(), Some(cut), cut * 7919 + 3);
            let _ = testing::work(&Hfs::open_in_place(Box::new(dev), kind).unwrap());
            fs::write(&img, cable.image()).unwrap();
            alone.cuts += 1;
            if !fsck(&img, false).0 {
                alone.torn += 1;
                alone.fsck_failed += 1;
                let (repaired, _) = fsck(&img, true);
                if !repaired || mounted_steps(&img, false).is_err() {
                    alone.repaired_but_lost += 1;
                }
            } else if mounted_steps(&img, false).is_err() {
                alone.repaired_but_lost += 1;
            }
        }
        println!("{kind}: {writes} writes with commits, {alone_writes} by fs-mac alone");
        println!("{kind}: the installer opening it again: {ours:?}");
        println!("{kind}: macOS mounting it: {macos:?}");
        println!("{kind}: fs-mac alone: {alone:?}");
    }
    fs::remove_dir_all(&dir).unwrap();
}
