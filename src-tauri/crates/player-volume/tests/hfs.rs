//! The HFS+ writer on volumes fs-mac makes in memory, on every system: the installer's kind of work, and a pulled
//! cable at each of its writes.

use player_volume::hfs::{Hfs, Opened, Redone, Unread};
use player_volume::testing::{self, CutDevice};
use player_volume::Volume;
use std::io;
use std::path::{Path, PathBuf};


fn blank() -> Vec<u8> {
    testing::blank(8 << 20)
}

/// A folder of its own for redo files.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hfs-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn redo_files(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

fn seeded(name: &str) -> Vec<u8> {
    let (dev, cable) = CutDevice::new(blank(), None, 1);
    let redo = scratch(&format!("{name}-seed"));
    let (v, _) = Hfs::open(Box::new(dev), "seed", &redo).unwrap();
    testing::seed(&v).unwrap();
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    drop(v);
    cable.image()
}

#[test]
fn writes_renames_and_deletes_and_reads_them_back() {
    let image = seeded("work");
    let (dev, cable) = CutDevice::new(image, None, 1);
    let redo = scratch("work");
    let (v, opened) = Hfs::open(Box::new(dev), "work", &redo).unwrap();
    assert_eq!(opened, Opened { journaled: false, replayed: 0, redone: Redone::Nothing });
    testing::work(&v).unwrap();
    assert_eq!(testing::steps_done(&v), Ok(testing::after().len()));
    assert_eq!(redo_files(&redo), 0);
    let mut ext: Vec<_> = v.list("rainbos/EXT").unwrap().into_iter().map(|e| e.name).collect();
    ext.sort();
    assert_eq!(ext, ["gapless.rbx", "hold-menu.rbx"]);
    assert_eq!(v.stat("RainbOS/art").unwrap().dir, true);
    assert_eq!(v.stat("iPod_Control/iTunes/iTunesDB").unwrap().len, 31_000);
    assert_eq!(v.read("nothing/here").unwrap_err().kind(), io::ErrorKind::NotFound);
    v.remove_dir_all("RainbOS").unwrap();
    assert_eq!(v.stat("RainbOS").unwrap_err().kind(), io::ErrorKind::NotFound);
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    drop(v);
    let (v, _) = Hfs::open(Box::new(CutDevice::new(cable.image(), None, 1).0), "again", &redo).unwrap();
    assert_eq!(v.read("iPod_Control/iTunes/iTunesDB").unwrap(), testing::content("iTunesDB", 2, 31_000));
}

/// Every write the work makes, the cable pulled there: opening the volume again finishes or forgets the change
/// under way, and leaves a whole volume with a run of the steps done.
#[test]
fn a_pulled_cable_anywhere_leaves_the_files_before_or_after_each_step() {
    let image = seeded("cut");
    let (dev, cable) = CutDevice::new(image.clone(), None, 1);
    let (v, _) = Hfs::open(Box::new(dev), "count", &scratch("count")).unwrap();
    testing::work(&v).unwrap();
    let writes = cable.writes();
    let redo = scratch("cut");
    let mut finished = 0;
    for cut in 0..writes {
        let (dev, cable) = CutDevice::new(image.clone(), Some(cut), cut * 7919 + 3);
        let (v, _) = Hfs::open(Box::new(dev), "cut", &redo).unwrap();
        assert!(testing::work(&v).is_err(), "cut at write {cut} of {writes}");
        drop(v);
        let (v, opened) = Hfs::open(Box::new(CutDevice::new(cable.image(), None, 1).0), "after", &redo)
            .unwrap_or_else(|e| panic!("cut at write {cut}: {e}"));
        finished += usize::from(opened.redone == Redone::Finished);
        assert_eq!(redo_files(&redo), 0);
        assert_eq!(v.check().unwrap(), Vec::<String>::new(), "cut at write {cut}");
        testing::steps_done(&v).unwrap_or_else(|e| panic!("cut at write {cut}: {e}"));
    }
    assert!(finished > 0, "no cut came while a change was going in place");
}


/// A volume read only, as through a disk opened read-only, writes nothing: one whose redo file says a change didn't
/// finish is refused as unfinished, so only an open to write finishes it, and a clean one reads and refuses changes.
#[test]
fn a_volume_opened_to_read_writes_nothing_and_leaves_an_unfinished_change_to_an_open_to_write() {
    let image = seeded("read-only");
    let (dev, cable) = CutDevice::new(image.clone(), None, 1);
    let (v, _) = Hfs::open(Box::new(dev), "count", &scratch("read-only-count")).unwrap();
    testing::work(&v).unwrap();
    let writes = cable.writes();
    let redo = scratch("read-only");
    let left = (0..writes)
        .find_map(|cut| {
            let (dev, cable) = CutDevice::new(image.clone(), Some(cut), cut * 7919 + 3);
            let (v, _) = Hfs::open(Box::new(dev), "cut", &redo).unwrap();
            assert!(testing::work(&v).is_err());
            (redo_files(&redo) == 1).then(|| cable.image())
        })
        .expect("a cut that leaves a redo file");

    let (dev, cable) = CutDevice::new(left, None, 1);
    let before = cable.image();
    match Hfs::open_to_read(Box::new(dev), "read", &redo) {
        Err(Unread::Unfinished(why)) => assert!(why.contains("didn't finish"), "{why}"),
        other => panic!("{:?}", other.map(|_| ())),
    }
    assert_eq!((cable.writes(), redo_files(&redo)), (0, 1));
    assert!(cable.image() == before);

    let (dev, written) = CutDevice::new(before.clone(), None, 1);
    let (v, opened) = Hfs::open(Box::new(dev), "write", &redo).unwrap();
    assert_eq!(opened.redone, Redone::Finished);
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    drop(v);
    let finished = written.image();
    assert!(finished != before, "finishing the change wrote nothing");
    assert_eq!(redo_files(&redo), 0);
    let (dev, cable) = CutDevice::new(finished, None, 1);
    let v = Hfs::open_to_read(Box::new(dev), "read", &redo).unwrap();
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    testing::steps_done(&v).unwrap();
    assert_eq!(v.write("RainbOS/x.txt", b"x").unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    assert_eq!(cable.writes(), 0);
}

#[test]
fn finds_the_music_volume_in_an_apple_partition_map_and_nothing_in_an_mbr() {
    use injector::disk::synthetic_apple_map;
    let map = synthetic_apple_map(512, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, 80262), ("Apple_HFS", 80326, 524288)]);
    let p = player_volume::hfs::partition(&map).unwrap().unwrap();
    assert_eq!((p.start_lba, p.sectors), (80326, 524288));
    let no_volume = synthetic_apple_map(512, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, 80262)]);
    assert!(player_volume::hfs::partition(&no_volume).unwrap().is_err());
    assert!(player_volume::hfs::partition(&[0u8; 512]).is_none());
}

/// The volume header's unmounted bit, which macOS reads as "cleanly unmounted".
fn clean(image: &[u8]) -> bool {
    u32::from_be_bytes(image[1028..1032].try_into().unwrap()) & (1 << 8) != 0
}

/// A rename changes nothing in the volume header but its modification date, in seconds, so renames within one second
/// leave it byte for byte as it was; the change still has to mark the volume clean again at its end.
#[test]
fn every_change_leaves_the_volume_marked_cleanly_unmounted() {
    let image = seeded("clean");
    let (dev, cable) = CutDevice::new(image, None, 1);
    let redo = scratch("clean");
    let (v, _) = Hfs::open(Box::new(dev), "clean", &redo).unwrap();
    testing::work(&v).unwrap();
    assert!(clean(&cable.image()));
    for i in 0..20 {
        let (from, to) = if i % 2 == 0 { ("RainbOS/version.txt", "RainbOS/v.txt") } else { ("RainbOS/v.txt", "RainbOS/version.txt") };
        v.rename(from, to).unwrap();
        assert!(clean(&cable.image()), "after rename {i}");
    }
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
}
