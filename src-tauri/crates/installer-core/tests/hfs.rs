//! RainbOS's files on an HFS+ volume the installer opens itself, as on Windows: the same calls an install, an update
//! and a restore make on a mounted folder. Nothing here opens a disk; the volume is held in memory.

use installer_core::{on_player, volume};
use player_volume::hfs::Hfs;
use player_volume::{testing, Volume};
use std::fs;
use std::path::{Path, PathBuf};

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("hfs-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A container naming `name`, with no hooks, at version `major.0`, as `tests/install.rs` makes one.
fn rbx(name: &str, major: u16) -> Vec<u8> {
    let mut b = b"RBX1".to_vec();
    b.extend([1, 0, 5, 0]);
    for n in [4u32, 0, 0, 0, 0] {
        b.extend(n.to_le_bytes());
    }
    let mut field = [0u8; 20];
    field[..name.len()].copy_from_slice(name.as_bytes());
    b.extend(field);
    b.extend(name.bytes());
    b.truncate(0x34);
    b.extend(b"RBXV");
    b.extend(major.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b
}

#[test]
fn installs_updates_and_removes_rainbos_files_on_an_hfs_plus_volume() {
    let dir = folder("files");
    let (gapless, artists) = (dir.join("gapless.rbx"), dir.join("album-artists.rbx"));
    fs::write(&gapless, rbx("gapless", 1)).unwrap();
    fs::write(&artists, rbx("album-artists", 1)).unwrap();
    let dev = testing::CutDevice::new(testing::blank(8 << 20), None, 1).0;
    let (v, _) = Hfs::open(Box::new(dev), "disk4s3", &dir).unwrap();

    let wanted = [("gapless", gapless.as_path()), ("album-artists", artists.as_path())];
    assert_eq!(volume::set_extensions(&v, &wanted, &[]).unwrap(), ["gapless", "album-artists"]);
    volume::folder(&v, volume::ART_DIR).unwrap();
    volume::put(&v, volume::VERSION_PATH, b"0.2\n").unwrap();
    volume::put(&v, volume::OFFERED_PATH, b"gapless\nalbum-artists\n").unwrap();
    v.write("RainbOS/ext/hold-menu.rbx.tmp", b"cut short").unwrap();
    v.write("RainbOS/load.txt", b"refuse GAPLESS.RBX: api: built for API 1.6, the core has 1.5\n").unwrap();

    assert_eq!(volume::sweep(&v).unwrap(), ["RainbOS/ext/hold-menu.rbx.tmp"]);
    assert_eq!(volume::extensions(&v).unwrap(), ["album-artists", "gapless"]);
    assert_eq!(volume::version(&v).as_deref(), Some("0.2"));
    let read = on_player::read(&v).unwrap();
    assert_eq!(read.offered, ["gapless", "album-artists"]);
    assert_eq!(read.notes[0].refused.as_deref(), Some("api: built for API 1.6, the core has 1.5"));

    // An update that drops one extension and leaves the other, whose version is the same, as it is.
    assert_eq!(volume::set_extensions(&v, &wanted[..1], &[]).unwrap(), Vec::<String>::new());
    assert_eq!(volume::extensions(&v).unwrap(), ["gapless"]);
    assert_eq!(v.read("RainbOS/ext/gapless.rbx").unwrap(), rbx("gapless", 1));

    volume::remove_all(&v).unwrap();
    assert_eq!(volume::extensions(&v).unwrap(), Vec::<String>::new());
    assert_eq!(volume::version(&v), None);
    volume::remove_all(&v).unwrap();
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
}
