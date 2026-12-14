//! The iPod mini 2nd generation, on a disk image built from Apple's own restore image as Apple's Windows restore lays
//! a player out: a master boot record, the firmware partition at LBA 63 holding Apple's firmware binary, and a FAT32
//! volume after it. No one has a mini yet, so this is the player the installer is proved against.
//!
//! These tests need Apple's file, which CI doesn't have, so they are ignored unless asked for:
//!
//! ```sh
//! RAINBOW_MINI_2G_STOCK=~/ipod-research/mini-2g/stock/iPod_7.1.4.1.ipsw \
//!     cargo test -p installer-core --test mini_2g -- --ignored
//! ```
//!
//! `RAINBOW_MINI_2G_STOCK` names `iPod_7.1.4.1.ipsw` or the `Firmware-7.2.6.1` inside it; asked for without it, they
//! fail. They build the disk image under the target folder and delete it when they pass. The release is made up,
//! since rainbos-mini has none yet.

use firmware_format::parse;
use injector::disk::{partition_device, read_head};
use injector::{BlockDevice, FileDevice, SECTOR};
use installer_core::install::{self, Disk, Request};
use installer_core::model::{self, Model};
use installer_core::recognise::{self, Refusal};
use installer_core::release::{self, Release};
use installer_core::stock::{self, sha256_hex, StockError};
use installer_core::usb::Identity;
use installer_core::watch::{Computer, Described, Report, UsbDisk, Watcher};
use installer_core::{backup, recover, volume};
use std::fs;
use std::path::{Path, PathBuf};

const PLAYER: &str = "ipod-mini0a1b2c3d";
const MINI_USB: u16 = 0x1205;
/// Where Apple's Windows restore starts the firmware partition.
const FIRMWARE_LBA: u32 = 63;
/// The firmware partition of a 4 GB mini, per Rockbox's rescue tables: 41,094,144 bytes.
const FIRMWARE_SECTORS: u32 = 41_094_144 / SECTOR as u32;
const VOLUME_SECTORS: u32 = 64;

fn mini() -> Model {
    model::all().into_iter().find(|m| m.id == "ipod-mini-2g").expect("the mini 2G has an entry")
}

/// Apple's mini 2G stock binary, from the file `RAINBOW_MINI_2G_STOCK` names.
fn apple_stock() -> (PathBuf, Vec<u8>) {
    let path = std::env::var_os("RAINBOW_MINI_2G_STOCK")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set RAINBOW_MINI_2G_STOCK to Apple's iPod_7.1.4.1.ipsw or Firmware-7.2.6.1"));
    let binary = stock::load(&path, &mini()).unwrap();
    (path, binary)
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("mini-2g-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A whole mini 2G disk with `binary` at the start of its firmware partition, the rest of the partition zeros.
fn disk_image(binary: &[u8]) -> Vec<u8> {
    let mut d = vec![0u8; (FIRMWARE_LBA + FIRMWARE_SECTORS + VOLUME_SECTORS) as usize * SECTOR];
    let table = [(0u8, FIRMWARE_LBA, FIRMWARE_SECTORS), (0x0b, FIRMWARE_LBA + FIRMWARE_SECTORS, VOLUME_SECTORS)];
    for (n, (kind, start, len)) in table.into_iter().enumerate() {
        let e = 0x1be + n * 16;
        d[e + 4] = kind;
        d[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
        d[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
    }
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    let at = FIRMWARE_LBA as usize * SECTOR;
    d[at..at + binary.len()].copy_from_slice(binary);
    d
}

/// The firmware partition's bytes in a whole disk image.
fn area_of(disk: &[u8]) -> &[u8] {
    let at = FIRMWARE_LBA as usize * SECTOR;
    &disk[at..at + FIRMWARE_SECTORS as usize * SECTOR]
}

/// The computer with one iPod attached whose whole disk is the image at `path`.
struct Attached {
    path: PathBuf,
    product: u16,
    rainbos: Option<String>,
}

impl Computer for Attached {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        let usb = Identity { vendor: 0x05ac, product: self.product, name: "iPod".into() };
        Ok(vec![UsbDisk { bsd: "disk4".into(), usb, serial: Some("000A27001C5E".into()) }])
    }
    fn describe(&self, _: &UsbDisk) -> Described {
        Described { size: 4_000_000_000, name: Some("Kim's mini".into()), software: None, rainbos: self.rainbos.clone() }
    }
    fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
        Ok(Box::new(FileDevice::whole(fs::File::open(&self.path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?))
    }
}

/// What the watcher reports for the image at `path` attached with USB product id `product`.
fn watch(path: &Path, product: u16, models: Vec<Model>, state: &Path, rainbos: Option<&str>) -> Report {
    let mut w = Watcher::new(Attached { path: path.into(), product, rainbos: rainbos.map(Into::into) }, models, state.into());
    let mut reports = Vec::new();
    w.poll(&mut |r| reports.push(r));
    reports.pop().flatten().expect("a report")
}

/// The image at `path` as an install opens it: the firmware partition its MBR names, and a folder for the volume.
struct ImageDisk {
    path: PathBuf,
    volume: PathBuf,
    model: Model,
}

impl Disk for ImageDisk {
    fn name(&self) -> String {
        "disk4".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let file = fs::OpenOptions::new().read(true).write(true).open(&self.path).map_err(|e| e.to_string())?;
        let head = read_head(&file).map_err(|e| e.to_string())?;
        let p = recognise::firmware_partition(&head, &self.model, true)?;
        Ok((Box::new(partition_device(file, &p)), Some(head)))
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        Ok(self.volume.clone())
    }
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

/// A made-up rainbos-mini release `version`, as `release.py --model ipod-mini-2g` lays one out: its manifest
/// targets the mini, and its core changes four bytes of Apple's `osos` at 0x100 and appends `appended` bytes of
/// `fill`. Nothing in it is Apple's: the replaced bytes are named by their SHA-256.
fn mini_release(dir: &Path, stock: &[u8], version: &str, appended: usize, fill: u8) -> PathBuf {
    let m = mini();
    let osos = *parse(stock).unwrap().find("osos").unwrap();
    let (data, len) = (osos.data(), osos.data().len());
    let replaced = sha256_hex(&stock[data.start + 0x100..data.start + 0x104]);
    let dir = dir.join(format!("rainbos-mini-{version}"));
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("release.json"), format!(r#"{{"format": 1, "version": "{version}", "core": {{"name": "RainbOS mini", "description": "Fixes."}}}}"#))
        .unwrap();
    fs::write(
        dir.join("rainbos-mini-manifest.json"),
        format!(r#"{{"schema": 1, "version": "{version}", "compatibility": {{"target": "{}", "retailos": "1.4.1"}}}}"#, m.id),
    )
    .unwrap();
    let core = format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "{}",
            "writes": [{{"image": "osos", "offset": "0x100", "data": "00bf00bf", "expect_sha256": "{replaced}"}},
                       {{"image": "osos", "offset": "{len:#x}", "data": "{}", "expect": "new"}}]}}"#,
        m.stock_sha256,
        format!("{fill:02x}").repeat(appended)
    );
    fs::write(dir.join("rainbos-core.json"), core).unwrap();
    let manifest = r#"{"name": "album-artists", "display_name": "Album Artists", "description": "A feature.", "where": "Music"}"#;
    fs::write(dir.join("extensions/album-artists.json"), manifest).unwrap();
    fs::write(dir.join("extensions/album-artists.rbx"), rbx("album-artists")).unwrap();
    dir
}

fn osos_sha(area: &[u8]) -> String {
    let e = *parse(area).unwrap().find("osos").unwrap();
    sha256_hex(&area[e.data()])
}

#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn recognises_a_disk_built_from_apples_restore_image_as_a_mini_2g() {
    let (_, binary) = apple_stock();
    let dir = folder("recognised");
    let path = dir.join("disk.img");
    fs::write(&path, disk_image(&binary)).unwrap();
    let state = dir.join("state");

    let r = watch(&path, MINI_USB, model::all(), &state, None);
    assert_eq!(r.refusal, None);
    assert_eq!(
        (r.player.model.as_str(), r.player.software.as_str(), r.player.capacity.as_str()),
        ("iPod mini 2nd generation", "1.4.1", "4.0 GB")
    );
    assert_eq!((r.player.rainbos.as_deref(), r.player.rockbox), (None, false));
    assert_eq!(r.entry(&model::all()).map(|m| m.id.as_str()), Some("ipod-mini-2g"));

    // An installer without the mini's entry, as one that doesn't offer it, refuses it without reading it.
    let without: Vec<Model> = model::all().into_iter().filter(|m| m.id != "ipod-mini-2g").collect();
    let r = watch(&path, MINI_USB, without, &state, None);
    assert_eq!((r.refusal, r.player.model.as_str()), (Some(Refusal::UnsupportedModel), "iPod mini"));
    // The mini's firmware under the 4G mono's USB identity is another model's.
    assert_eq!(watch(&path, 0x1203, model::all(), &state, None).refusal, Some(Refusal::UnsupportedModel));
    // An earlier mini 2G build is refused for its build, so the person updates it in Apple's app.
    let mut earlier = binary.clone();
    earlier[0x4200 + 32..0x4200 + 36].copy_from_slice(&0x700au32.to_le_bytes());
    fs::write(&path, disk_image(&earlier)).unwrap();
    assert_eq!(watch(&path, MINI_USB, model::all(), &state, None).refusal, Some(Refusal::EarlierBuild));
    // A mini 1G shares the USB identity, but its directory version's high byte, 0x40, is another model's: no update
    // makes it a mini 2G, so it is refused as a model RainbOS doesn't run on, named as an iPod mini.
    let mut first_gen = binary.clone();
    first_gen[0x4200 + 32..0x4200 + 36].copy_from_slice(&0x400bu32.to_le_bytes());
    fs::write(&path, disk_image(&first_gen)).unwrap();
    let r = watch(&path, MINI_USB, model::all(), &state, None);
    assert_eq!((r.refusal, r.player.model.as_str()), (Some(Refusal::UnsupportedModel), "iPod mini"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn installs_updates_and_restores_on_a_disk_built_from_apples_restore_image() {
    let (_, binary) = apple_stock();
    let m = mini();
    let dir = folder("round-trip");
    let path = dir.join("disk.img");
    let original = disk_image(&binary);
    fs::write(&path, &original).unwrap();
    let state = dir.join("state");
    let mut disk = ImageDisk { path: path.clone(), volume: dir.join("volume"), model: m.clone() };
    fs::create_dir_all(&disk.volume).unwrap();

    // The release is rainbos-mini's, and only the mini takes it.
    let first_dir = mini_release(&dir, &binary, "0.1.0", 0x800, 0xa5);
    let e = release::read_for(&first_dir, &Model::ipod_4g_mono()).unwrap_err().0;
    assert!(e.contains("for the iPod mini 2nd generation, not the iPod 4th generation (mono)"), "{e}");
    let first: Release = release::read_for(&first_dir, &m).unwrap();

    // Install: the core grows osos by 2 KiB, past the 448 bytes before aupd, so aupd moves where Rockbox puts it.
    let chosen = vec!["album-artists".to_string()];
    let req = Request {
        player: PLAYER,
        stock: &binary,
        release: &first,
        extensions: &chosen,
        update: &[],
        remove_rockbox: false,
        osos_on_player: None,
    };
    let done = install::run(&mut disk, &m, &state, &req, &mut |_| {}).unwrap();
    let installed = fs::read(&path).unwrap();
    let area = area_of(&installed);
    let f = recognise::firmware(area, &m).unwrap();
    assert!(!f.stock_osos && !f.rockbox);
    let dir_entries = parse(area).unwrap();
    let (osos, aupd) = (*dir_entries.find("osos").unwrap(), *dir_entries.find("aupd").unwrap());
    assert_eq!((osos.data().len(), aupd.dev_offset), (0x33ec40 + 0x800, m.moved_aupd_offset));
    assert_eq!(&area[osos.data()][0x100..0x104], [0x00, 0xbf, 0x00, 0xbf]);
    assert!(area[osos.data()][0x33ec40..].iter().all(|&b| b == 0xa5));
    assert_eq!(installed[..FIRMWARE_LBA as usize * SECTOR], original[..FIRMWARE_LBA as usize * SECTOR]);
    let stock_backup = done.backup.clone().unwrap();
    let (saved, record) = backup::load(&stock_backup).unwrap();
    assert_eq!((saved.as_slice(), record.model()), (area_of(&original), "ipod-mini-2g"));
    assert_eq!(volume::version(&disk.volume).as_deref(), Some("0.1.0"));
    assert!(disk.volume.join("RainbOS/ext/album-artists.rbx").exists());

    // The watcher sees RainbOS on it.
    let r = watch(&path, MINI_USB, model::all(), &state, Some("0.1.0"));
    assert_eq!((r.refusal, r.player.rainbos.as_deref()), (None, Some("0.1.0")));
    assert_eq!(r.player.osos_sha256.as_deref(), Some(done.osos_sha256.as_str()));

    // Update to a release with a larger core.
    let second = release::read_for(&mini_release(&dir, &binary, "0.2.0", 0x1000, 0x5a), &m).unwrap();
    let on_player = osos_sha(area);
    let req = Request { release: &second, osos_on_player: Some(&on_player), ..req };
    assert!(install::writes_firmware(&m, &req));
    let done = install::run(&mut disk, &m, &state, &req, &mut |_| {}).unwrap();
    let updated = fs::read(&path).unwrap();
    let area = area_of(&updated);
    assert!(recognise::firmware(area, &m).is_ok_and(|f| !f.stock_osos));
    let osos = *parse(area).unwrap().find("osos").unwrap();
    assert!(area[osos.data()][0x33ec40..].iter().all(|&b| b == 0x5a) && osos.data().len() == 0x33ec40 + 0x1000);
    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().0, area_of(&installed));
    assert_eq!(volume::version(&disk.volume).as_deref(), Some("0.2.0"));

    // Restore the copy saved before the first install: Apple's bytes come back, and the 4G mono refuses that copy.
    let name = stock_backup.file_name().unwrap().to_string_lossy().into_owned();
    let listed = recover::saved(&state, PLAYER, &m);
    assert!(listed.iter().any(|s| s.name == name && s.firmware.as_ref().is_some_and(|f| f.stock_osos)), "{listed:?}");
    let e = recover::put_back(&mut disk, &Model::ipod_4g_mono(), &state, PLAYER, &name, false, &mut |_| {}).unwrap_err();
    assert!(e.contains("Nothing was written"), "{e}");
    recover::put_back(&mut disk, &m, &state, PLAYER, &name, true, &mut |_| {}).unwrap();
    let restored = fs::read(&path).unwrap();
    assert!(restored == original, "the restored disk is not the image Apple's binary was put on");
    let at = FIRMWARE_LBA as usize * SECTOR;
    assert_eq!(sha256_hex(&restored[at..at + binary.len()]), m.stock_sha256);
    assert!(!disk.volume.join("RainbOS").exists());
    assert_eq!(watch(&path, MINI_USB, model::all(), &state, None).refusal, None);
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn the_stock_check_takes_apples_restore_image_and_its_binary_and_refuses_another_models() {
    let (path, binary) = apple_stock();
    let (m, mono) = (mini(), Model::ipod_4g_mono());
    let dir = folder("stock");
    let plain = dir.join("Firmware-7.2.6.1");
    fs::write(&plain, &binary).unwrap();
    for file in [&path, &plain] {
        assert_eq!(sha256_hex(&stock::check(file, &m).unwrap()), m.stock_sha256);
        assert_eq!(stock::check(file, &mono).unwrap_err(), StockError::OtherBuild { version: Some(0x700b) });
    }
    let e = stock::load(&plain, &mono).unwrap_err();
    assert!(e.contains("directory version 0x700b") && e.contains("iPod_4.3.1.1.ipsw"), "{e}");

    // The 4G mono's own file, when `RAINBOW_STOCK` names it, is refused for the mini with the mini's link.
    if let Some(other) = std::env::var_os("RAINBOW_STOCK") {
        assert_eq!(stock::check(Path::new(&other), &m).unwrap_err(), StockError::OtherBuild { version: Some(0x500b) });
        let e = stock::load(Path::new(&other), &m).unwrap_err();
        assert!(e.contains("RetailOS 1.4.1") && e.contains("iPod_7.1.4.1.ipsw"), "{e}");
    } else {
        eprintln!("not checked: set RAINBOW_STOCK to the 4G mono's iPod_4.3.1.1.ipsw to refuse it for the mini");
    }
    fs::remove_dir_all(&dir).unwrap();
}
