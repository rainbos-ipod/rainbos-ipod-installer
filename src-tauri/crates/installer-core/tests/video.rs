//! The Video against disk images built from Apple's own firmware: recognising each layout, checking the stock file,
//! and installing, updating and restoring RainbOS. The RainbOS core they install is a made-up patch, since
//! rainbos-video has no release yet.
//!
//! The tests that need Apple's files, which CI doesn't have, are ignored unless asked for, and fail when asked for
//! without their file:
//!
//! ```sh
//! RAINBOW_VIDEO_5G_STOCK=~/ipod-research/video/stock/iPod_13.1.3.ipsw \
//! RAINBOW_VIDEO_5_5G_STOCK=~/ipod-research/video/stock/iPod_25.1.3.ipsw \
//!     cargo test -p installer-core --test video -- --ignored
//! ```
//!
//! `RAINBOW_VIDEO_5G_STOCK` names `iPod_13.1.3.ipsw`, `iPod_20.1.3.ipsw` or `Firmware-13.6.3`, and
//! `RAINBOW_VIDEO_5_5G_STOCK` names `iPod_25.1.3.ipsw` or `Firmware-25.6.3`. Each test builds an 83 MiB disk image
//! under the target folder, formatted for Windows or for a Mac, and deletes it when it passes. On a Mac two more
//! build a 115 MiB Mac-formatted image, attach it with `hdiutil` in the model's block size, 2048 bytes on the 5.5G,
//! format its volume with `newfs_hfs`, and detach it at the end.

use firmware_format::{parse_in, synthetic};
use injector::{disk, BlockDevice};
use installer_core::install::{self, Disk, Request};
use installer_core::model::{self, Model};
use installer_core::stock::{self, sha256_hex, StockError};
use installer_core::usb::Identity;
use installer_core::recognise::{self, Refusal};
use installer_core::watch::{Computer, Described, Report, UsbDisk, Watcher};
use installer_core::{backup, recover, release};
use std::io;
use std::fs;
use std::path::{Path, PathBuf};

const PLAYER: &str = "ipod-0a1b2c3d4e5f";
const AREA_LEN: usize = 0x530_0000;
/// The player's hibernation image as iPod5.5Firm reports it on a 64 MB 5.5G: its entry starts 0x800 bytes after
/// `aupd`'s data, behind a boot page, and holds an `0x800`-byte header and 64 MiB of RAM. Its data ends exactly at
/// 0x4d44800 there, where the model entries move `rsrc`.
const HIBE_LEN: usize = 0x400_0800;

fn entry(id: &str) -> Model {
    model::all().into_iter().find(|m| m.id == id).unwrap_or_else(|| panic!("an entry {id}"))
}

fn stock_file(var: &str) -> PathBuf {
    std::env::var_os(var).map(PathBuf::from).unwrap_or_else(|| panic!("set {var} to Apple's restore image or its firmware binary"))
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("video-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// How Apple's restore formatted the player: for Windows, an MBR and a FAT32 volume, or for a Mac, an Apple partition
/// map and an HFS+ volume.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Format {
    Windows,
    Mac,
}

/// A whole player's disk as Apple's restore leaves it, counted in the model's sectors, with a firmware area of
/// `area_len` bytes: for Windows, an MBR whose entry 0 is the firmware area and entry 1 a FAT32 volume; for a Mac, an
/// Apple partition map in the model's sectors, as a Mac restores a Video, whose Apple_MDFW partition at block 64 is
/// the firmware area and whose Apple_HFS partition after it starts with a cleanly ejected HFS+ volume header. The
/// area holds the stock binary at its start, and after it a hibernation image the player wrote, with a `hibe` entry
/// in the directory.
fn player_disk(stock: &[u8], model: &Model, format: Format, area_len: usize) -> Vec<u8> {
    let s = model.sector();
    let start = match format {
        Format::Windows => 0x8000 / s,
        Format::Mac => 64,
    };
    let volume = start + area_len / s;
    let mut d = vec![0u8; (volume + 64) * s];
    match format {
        Format::Windows => {
            for (n, (kind, lba, len)) in [(0u8, start, area_len / s), (0x0b, volume, 64)].into_iter().enumerate() {
                let e = 0x1be + n * 16;
                d[e + 4] = kind;
                d[e + 8..e + 12].copy_from_slice(&(lba as u32).to_le_bytes());
                d[e + 12..e + 16].copy_from_slice(&(len as u32).to_le_bytes());
            }
            d[510..512].copy_from_slice(&[0x55, 0xaa]);
        }
        Format::Mac => {
            let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", start as u32, (area_len / s) as u32), ("Apple_HFS", volume as u32, 64)];
            let map = disk::synthetic_apple_map(s as u16, &map);
            d[..map.len()].copy_from_slice(&map);
            let header = volume * s + 1024;
            d[header..header + 8].copy_from_slice(&[b'H', b'+', 0, 4, 0, 0, 1, 0]);
        }
    }
    let area = &mut d[start * s..start * s + area_len];
    area[..stock.len()].copy_from_slice(stock);
    let boot_page = stock.len().next_multiple_of(s);
    area[boot_page..boot_page + 8].copy_from_slice(b"booting!");
    let hibe = boot_page + 0x800;
    for (i, b) in area[hibe..hibe + s + HIBE_LEN].iter_mut().enumerate() {
        *b = (i % 251) as u8 | 1;
    }
    let dir = parse_in(area, s).unwrap();
    let at = dir.offset + dir.entries.len() * 40;
    let words = [u32::from_le_bytes(*b"!ATA"), u32::from_be_bytes(*b"hibe"), 0, hibe as u32, HIBE_LEN as u32, 0, 0, 0, 0xb012, 0];
    for (i, w) in words.iter().enumerate() {
        area[at + i * 4..at + i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    d
}

/// The player's disk in a file, opened as each system opens it: the start of the disk, then the firmware area the
/// model's partition table places, through `recognise::firmware_partition`.
struct PlayerDisk {
    path: PathBuf,
    volume: PathBuf,
    model: Model,
}

impl PlayerDisk {
    fn head(&self) -> Vec<u8> {
        disk::read_head(&fs::File::open(&self.path).unwrap()).unwrap()
    }

    fn area(&self) -> Vec<u8> {
        let (mut dev, _) = self.open_firmware().unwrap();
        injector::read_area(dev.as_mut()).unwrap()
    }
}

impl Disk for PlayerDisk {
    fn name(&self) -> String {
        "disk-image".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        PlayerDisk::open_firmware(self)
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        Ok(self.volume.clone())
    }
}

impl PlayerDisk {
    fn open_firmware(&self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let file = fs::OpenOptions::new().read(true).write(true).open(&self.path).unwrap();
        let head = disk::read_head(&file).unwrap();
        let p = recognise::firmware_partition(&head, &self.model, true)?;
        let dev = disk::open_partition(file, &p, self.model.sector_size).map_err(|e| e.to_string())?;
        Ok((Box::new(dev), Some(head)))
    }
}

/// A release whose made-up core appends `bytes` to the end of Apple's `osos`, as a RainbOS core grows it.
fn release(dir: &Path, model: &Model, stock: &[u8], version: &str, bytes: &[u8]) -> release::Release {
    let dir = dir.join(format!("release-{version}"));
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("release.json"), format!(r#"{{"format": 1, "version": "{version}", "core": {{"name": "RainbOS", "description": "Fixes."}}}}"#))
        .unwrap();
    let osos_len = parse_in(stock, model.sector()).unwrap().find("osos").unwrap().len;
    let data: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let core = format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "{}",
            "writes": [{{"image": "osos", "offset": "{osos_len:#x}", "data": "{data}", "expect": "new"}}]}}"#,
        model.stock_sha256
    );
    fs::write(dir.join("rainbos-core.json"), core).unwrap();
    release::read(&dir).unwrap()
}

fn request<'a>(rel: &'a release::Release, stock: &'a [u8], osos_on_player: Option<&'a str>) -> Request<'a> {
    Request { player: PLAYER, stock, release: rel, extensions: &[], update: &[], remove_rockbox: false, osos_on_player }
}

#[test]
fn both_videos_share_a_usb_identity_and_only_the_video_entries_have_it() {
    let models = model::all();
    let video = Identity { vendor: 0x05ac, product: 0x1209, name: "iPod".into() };
    let ids: Vec<&str> = recognise::by_usb(&video, &models).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["ipod-video-5g", "ipod-video-5-5g"]);
    let (five, late) = (entry("ipod-video-5g"), entry("ipod-video-5-5g"));
    assert_eq!((five.sector_size, late.sector_size), (512, 2048));
    assert_eq!((five.firmware_repository.as_str(), late.manifest().as_str()), ("rainbos-video", "rainbos-video-manifest.json"));
    assert_eq!(five.moved_aupd_offset, 0x4d4_4800);
}

#[test]
fn the_video_entries_are_not_offered_until_rainbos_video_has_a_release() {
    assert!(entry("ipod-video-5g").unreleased && entry("ipod-video-5-5g").unreleased);
    if std::env::var_os(model::UNRELEASED_FLAG).is_none() {
        assert!(model::offered().iter().all(|m| !m.id.starts_with("ipod-video")));
    }
}

#[test]
fn a_video_refuses_another_models_stock_file() {
    let dir = folder("other-stock");
    let four_g = dir.join("Firmware-made-up");
    fs::write(&four_g, synthetic::stock()).unwrap();
    for id in ["ipod-video-5g", "ipod-video-5-5g"] {
        assert_eq!(stock::check(&four_g, &entry(id)), Err(StockError::OtherBuild { version: Some(0x500b) }));
        let why = stock::load(&four_g, &entry(id)).unwrap_err();
        assert!(why.contains("secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-29"), "{why}");
    }
}

/// What `by_firmware` makes of a whole disk among both Video entries, each reading the area where its layout puts it.
fn pick(disk: &[u8]) -> Result<String, Refusal> {
    let (five, late) = (entry("ipod-video-5g"), entry("ipod-video-5-5g"));
    let read = |m: &Model| {
        let l = recognise::disk_layout(&disk[..disk::HEAD], m)?;
        let (start, len) = (l.firmware.start_lba as usize * 512, l.firmware.sectors as usize * 512);
        disk.get(start..start + len).map(<[u8]>::to_vec).ok_or(Refusal::UnexpectedLayout { detail: "past the end".into() })
    };
    recognise::by_firmware(&[&five, &late], read).map(|(m, _)| m.id.clone())
}

/// A disk of `sector`-byte sectors holding `area` as its firmware partition, a stand-in stock binary. The partition
/// starts at sector 17, so that on a 2048-byte disk the 5G's entry, reading it at a quarter of its offset, reads at
/// an offset that isn't a whole device sector.
fn synthetic_disk(area: &[u8], sector: usize) -> Vec<u8> {
    let start = 17 * 2048 / sector;
    let mut d = vec![0u8; start * sector + area.len() + 64 * sector];
    for (n, (kind, lba, len)) in [(0u8, start, area.len() / sector), (0x0b, start + area.len() / sector, 64)].into_iter().enumerate() {
        let e = 0x1be + n * 16;
        d[e + 4] = kind;
        d[e + 8..e + 12].copy_from_slice(&(lba as u32).to_le_bytes());
        d[e + 12..e + 16].copy_from_slice(&(len as u32).to_le_bytes());
    }
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    d[start * sector..start * sector + area.len()].copy_from_slice(area);
    d
}

#[test]
fn a_video_on_another_build_is_told_to_update_and_another_model_is_refused_as_one() {
    // Neither layout's aupd is Apple's here, as on a player with an earlier build: each Video is sent to Apple's
    // update, the 5.5G too, though the 5G's entry reads its disk in the wrong place first.
    for sector in [512, 2048] {
        assert_eq!(pick(&synthetic_disk(&synthetic::video(sector, true), sector)), Err(Refusal::EarlierBuild), "{sector}");
    }
    // A directory of another model's version on 05ac:1209 is no Video build at all.
    let mut other = synthetic::video(512, false);
    for n in 0..3 {
        other[0x4200 + n * 40 + 32..0x4200 + n * 40 + 36].copy_from_slice(&0x500bu32.to_le_bytes());
    }
    assert_ne!(pick(&synthetic_disk(&other, 512)), Err(Refusal::EarlierBuild));
}

/// A raw disk of `block`-byte sectors in memory, which, like `/dev/rdisk` or a Windows physical drive, refuses a
/// read that doesn't start and end on a sector.
struct RawDisk {
    bytes: Vec<u8>,
    block: usize,
}

impl BlockDevice for RawDisk {
    fn len(&self) -> u64 {
        self.bytes.len() as u64
    }
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if offset as usize % self.block != 0 || buf.len() % self.block != 0 {
            return Err(io::Error::from_raw_os_error(22));
        }
        buf.copy_from_slice(&self.bytes[offset as usize..offset as usize + buf.len()]);
        Ok(())
    }
    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> {
        unreachable!("the watcher only reads")
    }
    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// The computer with one Video attached whose raw disk holds `disk` in `block`-byte sectors.
struct Attached {
    disk: Vec<u8>,
    block: usize,
}

impl Computer for Attached {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        let usb = Identity { vendor: 0x05ac, product: 0x1209, name: "iPod".into() };
        Ok(vec![UsbDisk { bsd: "disk4".into(), usb, serial: Some("000A27001C5E".into()) }])
    }
    fn describe(&self, _: &UsbDisk) -> Described {
        Described { size: 30_000_000_000, name: Some("Kim's Video".into()), software: None, rainbos: None }
    }
    fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
        Ok(Box::new(RawDisk { bytes: self.disk.clone(), block: self.block }))
    }
}

/// What the watcher reports for `disk` attached as a raw disk of `block`-byte sectors, among every entry.
fn watch(disk: Vec<u8>, block: usize, state: &Path) -> Report {
    let mut w = Watcher::new(Attached { disk, block }, model::all(), state.into());
    let mut reports = Vec::new();
    w.poll(&mut |r| reports.push(r));
    reports.pop().flatten().expect("a report")
}

#[test]
fn a_5_5g_on_another_build_is_told_to_update_though_the_5gs_misaligned_read_fails() {
    let state = folder("watch-earlier");
    let disk = synthetic_disk(&synthetic::video(2048, true), 2048);
    let entries: Vec<Model> = vec![entry("ipod-video-5g")];
    let five_only = recognise::by_firmware(&entries.iter().collect::<Vec<_>>(), |m| {
        let l = recognise::disk_layout(&disk[..disk::HEAD], m)?;
        let mut area = vec![0u8; l.firmware.sectors as usize * 512];
        RawDisk { bytes: disk.clone(), block: 2048 }
            .read_at(l.firmware.start_lba as u64 * 512, &mut area)
            .map(|()| area)
            .map_err(|e| Refusal::Unreadable { detail: e.to_string() })
    });
    assert!(matches!(five_only, Err(Refusal::Unreadable { .. })), "{five_only:?}");
    assert_eq!(watch(disk, 2048, &state).refusal, Some(Refusal::EarlierBuild));
    fs::remove_dir_all(&state).unwrap();
}

/// Everything the Video does on its own stock image, for the entry `id` and the file in `var`, on a disk `format`ted
/// as Apple's restore formats it for Windows or for a Mac.
fn round_trip(id: &str, other: &str, var: &str, format: Format) {
    let path = stock_file(var);
    let (model, other) = (entry(id), entry(other));

    // The stock-file check takes Apple's file and refuses it for the other Video and the 4G mono.
    let stock = stock::load(&path, &model).unwrap();
    assert_eq!(sha256_hex(&stock), model.stock_sha256);
    assert_eq!(stock::check(&path, &other), Err(StockError::OtherBuild { version: Some(0xb012) }));
    assert_eq!(stock::check(&path, &Model::ipod_4g_mono()), Err(StockError::OtherBuild { version: Some(0xb012) }));

    let dir = folder(&format!("{id}-{format:?}"));
    let mut disk = PlayerDisk { path: dir.join("disk.img"), volume: dir.join("volume"), model: model.clone() };
    let original = player_disk(&stock, &model, format, AREA_LEN);
    fs::write(&disk.path, &original).unwrap();
    fs::create_dir_all(&disk.volume).unwrap();
    let state = dir.join("state");

    // Recognised as this Video and not the other, which reads its area elsewhere and refuses it.
    let head = disk.head();
    let candidates = [&other, &model];
    let read = |m: &Model| {
        let l = recognise::disk_layout(&head, m)?;
        let (start, len) = (l.firmware.start_lba as usize * 512, l.firmware.sectors as usize * 512);
        Ok(original.get(start..start + len).unwrap_or_default().to_vec())
    };
    let (picked, firmware) = recognise::by_firmware(&candidates, read).unwrap();
    assert_eq!(picked.id, model.id);
    assert!(firmware.stock_osos && !firmware.rockbox);
    assert!(read(&other).and_then(|a| recognise::firmware(&a, &other)).is_err());
    let layout = recognise::disk_layout(&head, &model).unwrap();
    assert_eq!(layout.scheme == recognise::Scheme::Apple, format == Format::Mac);
    let report = watch(original.clone(), model.sector(), &state);
    assert_eq!((report.refusal, report.player.model.as_str()), (None, model.name.as_str()));

    let before = disk.area();
    let before_dir = parse_in(&before, model.sector()).unwrap();
    let kinds: Vec<String> = before_dir.entries.iter().map(|e| e.kind_str()).collect();
    assert_eq!(kinds, ["osos", "rsrc", "aupd", "hibe"]);
    let rsrc_stock = parse_in(&stock, model.sector()).unwrap().find("rsrc").copied().unwrap();

    // Install: osos grows into rsrc's place, so rsrc moves past the hibernation image; aupd and hibe stay.
    let first = release(&dir, &model, &stock, "0.1.0", &[0xc0, 0xff, 0xee, 0x00].repeat(0x4000));
    let done = install::run(&mut disk, &model, &state, &request(&first, &stock, None), &mut |_| {}).unwrap();
    let installed = disk.area();
    let check = |area: &[u8], osos_len: u32| {
        let dir = parse_in(area, model.sector()).unwrap();
        let osos = dir.find("osos").unwrap();
        assert_eq!(osos.len, osos_len);
        assert_eq!(firmware_format::byte_sum(&area[osos.data()]), osos.checksum);
        let rsrc = dir.find("rsrc").unwrap();
        assert_eq!(rsrc.dev_offset, model.moved_aupd_offset);
        assert_eq!(area[rsrc.extent()], stock[rsrc_stock.extent()]);
        assert_eq!(firmware_format::byte_sum(&area[rsrc.data()]), rsrc.checksum);
        for kind in ["aupd", "hibe"] {
            let e = before_dir.find(kind).unwrap();
            assert_eq!(dir.find(kind), Some(e), "{kind}'s entry is kept");
            assert!(area[e.extent()] == before[e.extent()], "{kind}'s bytes are kept");
        }
    };
    let stock_osos_len = before_dir.find("osos").unwrap().len;
    check(&installed, stock_osos_len + 0x10000);
    let f = recognise::firmware(&installed, &model).unwrap();
    assert!(!f.stock_osos);
    assert_eq!(f.osos_sha256, done.osos_sha256);
    // A Mac-formatted player's backup keeps its partition map: the driver descriptor and three entries, each a block.
    let (_, record) = backup::load(done.backup.as_ref().unwrap()).unwrap();
    let map = record.partition_map.map(|m| m.len() / 2);
    assert_eq!(map, (format == Format::Mac).then_some(4 * model.sector()));

    // Update to a longer core, over RainbOS: rsrc stays where the install moved it.
    let second = release(&dir, &model, &stock, "0.2.0", &[0x0b, 0xad, 0xf0, 0x0d].repeat(0x8000));
    let req = request(&second, &stock, Some(&done.osos_sha256));
    let updated = install::run(&mut disk, &model, &state, &req, &mut |_| {}).unwrap();
    check(&disk.area(), stock_osos_len + 0x20000);
    assert_ne!(updated.osos_sha256, done.osos_sha256);

    // Restore the copy taken before the first install: the whole disk is Apple's again, byte for byte.
    let saved = recover::saved(&state, PLAYER, &model);
    assert_eq!(saved.len(), 2);
    let oldest = saved.iter().find(|s| s.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("the first copy holds Apple's osos");
    recover::put_back(&mut disk, &model, &state, PLAYER, &oldest.name, false, &mut |_| {}).unwrap();
    assert!(fs::read(&disk.path).unwrap() == original, "restore gives back the stock bytes");
    assert!(recover::saved(&state, PLAYER, &other).iter().all(|s| s.problem.is_some()), "another model's copies are refused");

    // A firmware partition too small to take rsrc where an install moves it is refused before anything is written.
    // How big a Mac-restored Video's Apple_MDFW is needs a player; this one holds the hibernation image and no more.
    let small = player_disk(&stock, &model, format, 0x500_0000);
    fs::write(&disk.path, &small).unwrap();
    let err = install::run(&mut disk, &model, &state, &request(&first, &stock, None), &mut |_| {}).unwrap_err();
    assert!(err.contains("the firmware area ends inside its directory or an image"), "{err}");
    assert!(fs::read(&disk.path).unwrap() == small, "nothing was written");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs Apple's 5G firmware in RAINBOW_VIDEO_5G_STOCK"]
fn the_5g_installs_updates_and_restores_on_its_own_stock_image() {
    round_trip("ipod-video-5g", "ipod-video-5-5g", "RAINBOW_VIDEO_5G_STOCK", Format::Windows);
}

#[test]
#[ignore = "needs Apple's 5.5G firmware in RAINBOW_VIDEO_5_5G_STOCK"]
fn the_5_5g_installs_updates_and_restores_on_its_own_stock_image() {
    round_trip("ipod-video-5-5g", "ipod-video-5g", "RAINBOW_VIDEO_5_5G_STOCK", Format::Windows);
}

/// Windows refuses a Mac-formatted player before opening its firmware for writing, so these run on macOS and Linux.
#[cfg(not(windows))]
#[test]
#[ignore = "needs Apple's 5G firmware in RAINBOW_VIDEO_5G_STOCK"]
fn a_mac_formatted_5g_installs_updates_and_restores_on_its_own_stock_image() {
    round_trip("ipod-video-5g", "ipod-video-5-5g", "RAINBOW_VIDEO_5G_STOCK", Format::Mac);
}

#[cfg(not(windows))]
#[test]
#[ignore = "needs Apple's 5.5G firmware in RAINBOW_VIDEO_5_5G_STOCK"]
fn a_mac_formatted_5_5g_installs_updates_and_restores_on_its_own_stock_image() {
    round_trip("ipod-video-5-5g", "ipod-video-5g", "RAINBOW_VIDEO_5_5G_STOCK", Format::Mac);
}

/// A disk image attached as a disk, detached again when dropped, even after a failed assertion.
#[cfg(target_os = "macos")]
struct AttachedImage {
    bsd: String,
}

#[cfg(target_os = "macos")]
impl Drop for AttachedImage {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil").args(["detach", "-force", &self.bsd]).output();
    }
}

#[cfg(target_os = "macos")]
fn tool(path: &str, args: &[&str]) -> String {
    let out = std::process::Command::new(path).args(args).output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{path} {args:?}: {said}");
    said
}

/// The attached scratch disk image as the watcher sees an attached Video: its raw device, `/dev/rdiskN`, which reads
/// only whole blocks of the disk's block size.
#[cfg(target_os = "macos")]
struct ScratchMac {
    bsd: String,
    size: u64,
}

#[cfg(target_os = "macos")]
impl Computer for ScratchMac {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        let usb = Identity { vendor: 0x05ac, product: 0x1209, name: "iPod".into() };
        Ok(vec![UsbDisk { bsd: self.bsd.clone(), usb, serial: Some("000A27001C5E".into()) }])
    }
    fn describe(&self, _: &UsbDisk) -> Described {
        Described { size: self.size, ..Described::default() }
    }
    fn open(&self, _: &UsbDisk, size: u64) -> Result<Box<dyn BlockDevice>, String> {
        let file = fs::File::open(format!("/dev/r{}", self.bsd)).map_err(|e| e.to_string())?;
        Ok(Box::new(injector::FileDevice::new(file, 0, size)))
    }
}

/// Everything the Video does on a Mac-formatted disk image built from its own stock image, attached on this Mac as a
/// disk of the model's block size: the watcher's read of its raw device, an install, an update and a restore through
/// `MacDisk`, which unmounts and mounts its HFS+ volume, and `fsck_hfs` on the volume at the end.
#[cfg(target_os = "macos")]
fn mac_disk_image_round_trip(id: &str, var: &str) {
    use installer_core::{platform, volume};
    let model = entry(id);
    let stock = stock::load(&stock_file(var), &model).unwrap();
    let s = model.sector();
    let dir = folder(&format!("{id}-attached"));

    // The Mac-formatted player's disk with a 32 MiB Apple_HFS partition, attached with the model's block size through
    // hdiutil's `-blocksize`, which its manual doesn't list, and formatted journaled HFS+ by newfs_hfs as Apple's
    // restore formats it.
    let mut d = player_disk(&stock, &model, Format::Mac, AREA_LEN);
    let volume_at = 64 + AREA_LEN / s;
    let hfs_blocks = (32 << 20) / s;
    let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, (AREA_LEN / s) as u32), ("Apple_HFS", volume_at as u32, hfs_blocks as u32)];
    let map = disk::synthetic_apple_map(s as u16, &map);
    d[..map.len()].copy_from_slice(&map);
    d.resize((volume_at + hfs_blocks) * s, 0);
    let image = dir.join("ipod.img");
    fs::write(&image, &d).unwrap();
    let area = d[64 * s..64 * s + AREA_LEN].to_vec();
    drop(d);
    let block = s.to_string();
    let said = tool(
        "/usr/bin/hdiutil",
        &["attach", "-blocksize", &block, "-imagekey", "diskimage-class=CRawDiskImage", "-nomount", image.to_str().unwrap()],
    );
    let bsd = said.split_whitespace().next().and_then(|d| d.strip_prefix("/dev/")).expect("hdiutil names the disk").to_string();
    let attached = AttachedImage { bsd: bsd.clone() };
    let info = tool("/usr/sbin/diskutil", &["info", &bsd]);
    let reported = info.lines().find_map(|l| l.trim().strip_prefix("Device Block Size:")).map(str::trim);
    assert_eq!(reported, Some(format!("{s} Bytes").as_str()));
    tool("/sbin/newfs_hfs", &["-J", "-v", "SCRATCH VIDEO", &format!("/dev/r{bsd}s3")]);
    tool("/usr/sbin/diskutil", &["mountDisk", &bsd]);

    // The watcher reads it through its raw device and names it, and the systems' open finds Apple_MDFW.
    let state = dir.join("state");
    let mut w = Watcher::new(ScratchMac { bsd: bsd.clone(), size: fs::metadata(&image).unwrap().len() }, model::all(), state.clone());
    let mut reports = Vec::new();
    w.poll(&mut |r| reports.push(r));
    let report = reports.pop().flatten().expect("a report");
    assert_eq!((report.refusal, report.player.model.as_str()), (None, model.name.as_str()));
    let firmware_area = || {
        let (mut dev, head) = platform::open_firmware(&bsd, &model, false).unwrap();
        (injector::read_area(&mut dev as &mut dyn BlockDevice).unwrap(), head)
    };
    let (before, head) = firmware_area();
    assert!(before == area, "the firmware area is Apple_MDFW, read through the raw disk");
    let layout = recognise::disk_layout(&head, &model).unwrap();
    assert_eq!((layout.scheme, layout.firmware.start_lba as usize, layout.data_index), (recognise::Scheme::Apple, 64 * s / 512, 2));

    // Install: osos grows, rsrc moves past the hibernation image, and the volume gets RainbOS's folders.
    let moved = |area: &[u8]| parse_in(area, s).unwrap().find("rsrc").unwrap().dev_offset;
    let first = release(&dir, &model, &stock, "0.1.0", &[0xc0, 0xff, 0xee, 0x00].repeat(0x4000));
    let mut mac = platform::HostDisk::scratch(&bsd, model.clone());
    let done = install::run(&mut mac, &model, &state, &request(&first, &stock, None), &mut |_| {}).unwrap();
    drop(mac);
    let (installed, _) = firmware_area();
    assert_eq!(moved(&installed), model.moved_aupd_offset);
    assert_eq!(recognise::firmware(&installed, &model).unwrap().osos_sha256, done.osos_sha256);
    let mounted = platform::mount_point(&bsd).expect("the volume is mounted again after the install");
    assert!(mounted.join(volume::ART_DIR).is_dir());

    // Update to a longer core: rsrc stays where the install moved it.
    let second = release(&dir, &model, &stock, "0.2.0", &[0x0b, 0xad, 0xf0, 0x0d].repeat(0x8000));
    let mut mac = platform::HostDisk::scratch(&bsd, model.clone());
    let updated = install::run(&mut mac, &model, &state, &request(&second, &stock, Some(&done.osos_sha256)), &mut |_| {}).unwrap();
    drop(mac);
    let (area_now, _) = firmware_area();
    assert_eq!(moved(&area_now), model.moved_aupd_offset);
    assert_eq!(recognise::firmware(&area_now, &model).unwrap().osos_sha256, updated.osos_sha256);

    // Restore Apple's copy, with RainbOS's folder: the firmware area is Apple's again, byte for byte.
    let saved = recover::saved(&state, PLAYER, &model);
    let apple = saved.iter().find(|c| c.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("a copy of Apple's software");
    let mut mac = platform::HostDisk::scratch(&bsd, model.clone());
    recover::put_back(&mut mac, &model, &state, PLAYER, &apple.name, true, &mut |_| {}).unwrap();
    drop(mac);
    assert!(firmware_area().0 == area, "restore gives back the stock bytes");
    let mounted = platform::mount_point(&bsd).expect("the volume is mounted again after the restore");
    assert!(!mounted.join("RainbOS").exists());

    // Everything the installer wrote left the volume whole.
    tool("/usr/sbin/diskutil", &["unmountDisk", &bsd]);
    tool("/sbin/fsck_hfs", &["-n", "-f", &format!("/dev/r{bsd}s3")]);
    drop(attached);
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs Apple's 5G firmware in RAINBOW_VIDEO_5G_STOCK"]
fn a_mac_formatted_5g_disk_image_attached_on_this_mac_installs_updates_and_restores() {
    mac_disk_image_round_trip("ipod-video-5g", "RAINBOW_VIDEO_5G_STOCK");
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs Apple's 5.5G firmware in RAINBOW_VIDEO_5_5G_STOCK"]
fn a_mac_formatted_5_5g_disk_image_attached_on_this_mac_in_2048_byte_blocks_installs_updates_and_restores() {
    mac_disk_image_round_trip("ipod-video-5-5g", "RAINBOW_VIDEO_5_5G_STOCK");
}
