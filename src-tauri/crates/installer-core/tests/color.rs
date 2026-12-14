//! The 4G Color (iPod photo and iPod with color display) on disk images built at run time from Apple's restore
//! images, which never enter the repository. The tests that need Apple's files are ignored unless asked for, since
//! CI doesn't have them:
//!
//! ```sh
//! RAINBOW_COLOR_STOCK=~/ipod-research/4g-color/stock \
//!     cargo test -p installer-core --test color -- --ignored
//! ```
//!
//! `RAINBOW_COLOR_STOCK` names the folder holding `iPod_11.1.2.1.ipsw` and `iPod_5.1.2.1.ipsw`, and, where they were
//! extracted, `x-iPod_11.1.2.1/Firmware-11.4.2.1` and `x-iPod_5.1.2.1/Firmware-5.4.2.1`; asked for without it, they
//! fail. `RAINBOW_STOCK` (the 4G mono's `Firmware-4.3.1.1`) and `RAINBOW_MINI_2G_STOCK` (the mini 2G's
//! `iPod_7.1.4.1.ipsw`), when set, add other models' files the Color's entry must refuse. Each test deletes the
//! files it made once it passes.

use firmware_format::{parse, synthetic};
use injector::disk::{partition_device, read_head};
use injector::mem::MemDevice;
use injector::{BlockDevice, SECTOR};
use installer_core::install::{self, Disk, Request};
use installer_core::model::{self, Model};
use installer_core::recognise::{self, Refusal};
use installer_core::release::{self, Release};
use installer_core::stock::{self, sha256_hex, StockError};
use installer_core::usb::Identity;
use installer_core::watch::{Computer, Described, UsbDisk, Watcher};
use installer_core::{backup, checks, recover, volume};
use std::fs;
use std::path::{Path, PathBuf};

const PLAYER: &str = "ipod-c0105c0105c0";
const COLOR_STOCK_SHA256: &str = "98d3933b125e0fa911d79c21e28dad930c426fdccdd7f4006b398eb083395606";

fn color() -> Model {
    model::all().into_iter().find(|m| m.id == "ipod-4g-color").expect("the 4G Color has an entry")
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("color-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The folder of Apple's Color files, which `RAINBOW_COLOR_STOCK` names.
fn stock_folder() -> PathBuf {
    std::env::var_os("RAINBOW_COLOR_STOCK")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set RAINBOW_COLOR_STOCK to the folder holding iPod_11.1.2.1.ipsw"))
}

/// Apple's Color firmware binary, taken from the restore image by the installer's own check.
fn color_stock(dir: &Path) -> Vec<u8> {
    stock::check(&dir.join("iPod_11.1.2.1.ipsw"), &color()).expect("Apple's Color restore image")
}

/// Where the firmware area starts on the image: sector 63, as on every PortalPlayer iPod ipodpatcher has seen.
const FW_LBA: u32 = 63;
/// The firmware area's size. A Color's is unmeasured (0193); this holds `aupd` moved to the entry's offset.
const FW_SECTORS: u32 = 0x2000000 / SECTOR as u32;
const VOLUME_SECTORS: u32 = 2048;

/// A whole disk as a Windows-formatted player has it: an MBR whose entry 0 is the firmware area, holding the stock
/// binary followed by zeros, and entry 1 a FAT32 volume, left empty here.
fn disk_image(stock: &[u8]) -> Vec<u8> {
    let mut d = vec![0u8; (FW_LBA + FW_SECTORS + VOLUME_SECTORS) as usize * SECTOR];
    for (n, (kind, start, len)) in [(0u8, FW_LBA, FW_SECTORS), (0x0b, FW_LBA + FW_SECTORS, VOLUME_SECTORS)].into_iter().enumerate() {
        let e = 0x1be + n * 16;
        d[e + 4] = kind;
        d[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
        d[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
    }
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    let at = FW_LBA as usize * SECTOR;
    d[at..at + stock.len()].copy_from_slice(stock);
    d
}

fn area_of(disk: &[u8]) -> &[u8] {
    &disk[FW_LBA as usize * SECTOR..(FW_LBA + FW_SECTORS) as usize * SECTOR]
}

#[test]
fn the_stock_check_refuses_another_build_naming_apples_color_links() {
    let dir = folder("stock-check");
    // The 4G mono's format on another build, as Apple's 4G mono binary is: the Color's entry refuses it by build.
    let other = dir.join("Firmware-other");
    fs::write(&other, synthetic::stock()).unwrap();
    let version = parse(&synthetic::stock()).unwrap().find("osos").unwrap().version;
    assert_eq!(stock::check(&other, &color()), Err(StockError::OtherBuild { version: Some(version) }));
    let why = stock::load(&other, &color()).unwrap_err();
    assert!(why.contains("RetailOS 1.2.1 firmware binary for the iPod photo and iPod with color display"), "{why}");
    assert!(why.contains("061-2694.20060912.ipDcD/iPod_11.1.2.1.ipsw (iPod with color display)"), "{why}");
    assert!(why.contains("061-2693.20060912.PdwCD/iPod_5.1.2.1.ipsw (iPod photo)"), "{why}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
#[ignore = "needs Apple's 4G Color restore images; see the module's comment"]
fn the_stock_check_takes_apples_color_files_and_refuses_another_models() {
    let dir = stock_folder();
    let files = ["iPod_11.1.2.1.ipsw", "iPod_5.1.2.1.ipsw", "x-iPod_11.1.2.1/Firmware-11.4.2.1", "x-iPod_5.1.2.1/Firmware-5.4.2.1"];
    let mut checked = 0;
    for f in files.iter().map(|f| dir.join(f)).filter(|p| p.exists()) {
        let binary = stock::check(&f, &color()).unwrap_or_else(|e| panic!("{}: {e:?}", f.display()));
        assert_eq!(sha256_hex(&binary), COLOR_STOCK_SHA256);
        // The 4G mono's entry refuses the Color's files by their directory version.
        assert_eq!(stock::check(&f, &Model::ipod_4g_mono()), Err(StockError::OtherBuild { version: Some(0x6013) }));
        checked += 1;
    }
    assert!(checked >= 2, "both restore images are in {}", dir.display());
    // And the Color's entry refuses the 4G mono's binary, when `RAINBOW_STOCK` names it.
    if let Ok(mono) = std::env::var("RAINBOW_STOCK") {
        assert_eq!(stock::check(Path::new(&mono), &color()), Err(StockError::OtherBuild { version: Some(0x500b) }));
    }
    // And the mini 2G's, when `RAINBOW_MINI_2G_STOCK` names it.
    if let Ok(mini) = std::env::var("RAINBOW_MINI_2G_STOCK") {
        assert!(matches!(stock::check(Path::new(&mini), &color()), Err(StockError::OtherBuild { version: Some(v) }) if v >> 8 == 0x70));
    }
}

/// A computer with one iPod attached, whose disk is `bytes`.
struct OneIpod {
    usb: Identity,
    bytes: Vec<u8>,
}

impl Computer for OneIpod {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        Ok(vec![UsbDisk { bsd: "disk4".into(), usb: self.usb.clone(), serial: Some("C0105C0105C0".into()) }])
    }
    fn describe(&self, _: &UsbDisk) -> Described {
        Described { size: 30_000_000_000, name: Some("Kim's iPod".into()), ..Described::default() }
    }
    fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
        Ok(Box::new(MemDevice::new(self.bytes.clone())))
    }
}

fn watch(dir: &Path, product: u16, bytes: Vec<u8>, models: Vec<Model>) -> installer_core::watch::Report {
    let usb = Identity { vendor: 0x05ac, product, name: "iPod".into() };
    let mut w = Watcher::new(OneIpod { usb, bytes }, models, dir.join("state"));
    let mut last = None;
    w.poll(&mut |r| last = r);
    last.expect("a report")
}

/// The image with both directory entries' version set to `version`.
fn at_version(image: &[u8], version: u32) -> Vec<u8> {
    let mut d = image.to_vec();
    let dir = FW_LBA as usize * SECTOR + 0x4200;
    for entry in 0..2 {
        let at = dir + entry * 40 + 32;
        d[at..at + 4].copy_from_slice(&version.to_le_bytes());
    }
    d
}

#[test]
#[ignore = "needs Apple's 4G Color restore images; see the module's comment"]
fn a_disk_image_of_apples_color_firmware_is_recognised_as_a_4g_color() {
    let stock = stock_folder();
    let dir = folder("recognised");
    let image = disk_image(&color_stock(&stock));

    let r = watch(&dir, 0x1204, image.clone(), model::all());
    assert_eq!(r.refusal, None);
    assert_eq!(
        (r.player.model.as_str(), r.player.software.as_str(), r.player.capacity.as_str()),
        ("iPod photo and iPod with color display", "1.2.1", "30 GB")
    );
    assert_eq!((r.player.rainbos.as_deref(), r.player.rockbox), (None, false));
    assert_eq!(r.entry(&model::all()).map(|m| m.id.as_str()), Some("ipod-4g-color"));
    // Hidden from people until rainbos-color has a release: among the entries the app offers, the same player is
    // an iPod RainbOS doesn't run on, and its disk isn't read.
    if std::env::var_os("RAINBOS_UNRELEASED_MODELS").is_none() {
        let r = watch(&dir, 0x1204, image.clone(), model::offered());
        assert_eq!((r.refusal, r.player.model.as_str()), (Some(Refusal::UnsupportedModel), "iPod photo"));
    }

    // An earlier Color build on the Color's USB identity is one Apple's tools update.
    assert_eq!(watch(&dir, 0x1204, at_version(&image, 0x6012), model::all()).refusal, Some(Refusal::EarlierBuild));
    // The directory version's high byte names the model: the Color's firmware on a 4G mono's USB identity, and a 4G
    // mono's directory on the Color's, are another model.
    assert_eq!(watch(&dir, 0x1203, image.clone(), model::all()).refusal, Some(Refusal::UnsupportedModel));
    assert_eq!(watch(&dir, 0x1204, at_version(&image, 0x500b), model::all()).refusal, Some(Refusal::UnsupportedModel));
    fs::remove_dir_all(&dir).unwrap();
}

/// A player whose whole disk is the image file `path`, opened as macOS opens a player: the partition table from
/// the head of the disk, then the firmware partition it names.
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

/// A synthetic rainbos-color release, as `release.py --model ipod-4g-color` lays it out: its manifest targets the
/// Color, and its core changes four stock bytes at osos `0x1000` and appends `grown` bytes of `fill` after the
/// stock image, so `osos` outgrows its slack and `aupd` moves.
fn color_release(dir: &Path, version: &str, stock: &[u8], grown: usize, fill: u8) -> Release {
    let dir = dir.join(format!("release-{version}"));
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("release.json"), format!(r#"{{"format": 1, "version": "{version}", "core": {{"name": "RainbOS Color", "description": "Fixes."}}}}"#))
        .unwrap();
    fs::write(dir.join("rainbos-color-manifest.json"), r#"{"compatibility": {"target": "ipod-4g-color", "retailos": "1.2.1"}}"#).unwrap();
    let osos = &stock[parse(stock).unwrap().find("osos").unwrap().data()];
    let changed = sha256_hex(&osos[0x1000..0x1004]);
    let end = osos.len();
    let data: String = std::iter::repeat_n(format!("{fill:02x}"), grown).collect();
    let core = format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Fixes.", "stock_sha256": "{COLOR_STOCK_SHA256}",
            "writes": [{{"image": "osos", "offset": "0x1000", "data": "{fill:02x}{fill:02x}{fill:02x}{fill:02x}", "expect_sha256": "{changed}"}},
                       {{"image": "osos", "offset": "{end:#x}", "data": "{data}", "expect": "new"}}]}}"#
    );
    fs::write(dir.join("rainbos-core.json"), core).unwrap();
    let manifest = r#"{"name": "hello", "display_name": "Hello", "description": "A feature.", "where": "Extras"}"#;
    fs::write(dir.join("extensions/hello.json"), manifest).unwrap();
    fs::write(dir.join("extensions/hello.rbx"), rbx("hello")).unwrap();
    // Another model refuses the Color's release before reading it.
    assert!(release::read_for(&dir, &Model::ipod_4g_mono()).unwrap_err().to_string().contains("is for the iPod photo"));
    release::read_for(&dir, &color()).unwrap()
}

fn request<'a>(rel: &'a Release, stock: &'a [u8], chosen: &'a [String], osos: Option<&'a str>) -> Request<'a> {
    Request { player: PLAYER, stock, release: rel, extensions: chosen, update: &[], remove_rockbox: false, osos_on_player: osos }
}

fn osos_sha(area: &[u8]) -> String {
    sha256_hex(&area[parse(area).unwrap().find("osos").unwrap().data()])
}

#[test]
#[ignore = "needs Apple's 4G Color restore images; see the module's comment"]
fn installs_updates_and_restores_on_a_disk_image_of_apples_color_firmware() {
    let stock_dir = stock_folder();
    let dir = folder("round-trip");
    let (model, state) = (color(), dir.join("state"));
    let stock = color_stock(&stock_dir);
    let original = disk_image(&stock);
    let mut disk = ImageDisk { path: dir.join("disk.img"), volume: dir.join("volume"), model: model.clone() };
    fs::write(&disk.path, &original).unwrap();
    fs::create_dir_all(&disk.volume).unwrap();
    let chosen = vec!["hello".to_string()];

    // Install: osos grows by 4 KiB, past the 236 bytes before aupd, so aupd moves to the entry's offset.
    let first = color_release(&dir, "0.1.0", &stock, 0x1000, 0xa5);
    let done = install::run(&mut disk, &model, &state, &request(&first, &stock, &chosen, None), &mut |_| {}).unwrap();
    let installed = fs::read(&disk.path).unwrap();
    let area = area_of(&installed);
    let f = recognise::firmware(area, &model).unwrap();
    assert!(!f.stock_osos && !f.rockbox);
    assert_eq!(f.osos_sha256, done.osos_sha256);
    let (osos, aupd) = firmware_format::images(area).unwrap();
    assert_eq!((osos.data().len(), aupd.extent().start), (0x523514 + 0x1000, model.moved_aupd_offset as usize));
    assert!(checks::same_aupd(area, &stock).unwrap());
    assert_eq!(&area[osos.data()][0x1000..0x1004], [0xa5; 4]);
    let first_backup = done.backup.unwrap();
    assert_eq!(backup::load(&first_backup).unwrap().0, area_of(&original));
    assert_eq!(backup::load(&first_backup).unwrap().1.model(), "ipod-4g-color");
    assert_eq!(volume::extensions(&disk.volume).unwrap(), chosen);
    // Nothing outside the firmware area changed: the partition table and the music volume.
    assert_eq!(installed[..FW_LBA as usize * SECTOR], original[..FW_LBA as usize * SECTOR]);
    assert_eq!(installed[(FW_LBA + FW_SECTORS) as usize * SECTOR..], original[(FW_LBA + FW_SECTORS) as usize * SECTOR..]);

    // Update to a newer release, whose core grows osos to the ceiling.
    let grown = model.max_osos_len as usize - 0x523514;
    let second = color_release(&dir, "0.2.0", &stock, grown, 0x5a);
    let on_player = osos_sha(area);
    let req = request(&second, &stock, &chosen, Some(&on_player));
    assert!(install::writes_firmware(&model, &req));
    let done = install::run(&mut disk, &model, &state, &req, &mut |_| {}).unwrap();
    let updated = fs::read(&disk.path).unwrap();
    let area = area_of(&updated);
    let (osos, _) = firmware_format::images(area).unwrap();
    assert_eq!(osos.data().len(), model.max_osos_len as usize);
    assert_eq!(&area[osos.data()][0x1000..0x1004], [0x5a; 4]);
    assert!(recognise::firmware(area, &model).is_ok_and(|f| !f.stock_osos));
    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().0, area_of(&installed));
    assert_eq!(volume::version(&disk.volume).as_deref(), Some("0.2.0"));

    // One byte more than the ceiling doesn't fit, and nothing is written.
    let over = color_release(&dir, "0.3.0", &stock, grown + 1, 0x77);
    let on_player = osos_sha(area);
    let err = install::run(&mut disk, &model, &state, &request(&over, &stock, &chosen, Some(&on_player)), &mut |_| {}).unwrap_err();
    assert!(err.contains("doesn't fit") && err.contains("Nothing was written"), "{err}");
    assert_eq!(fs::read(&disk.path).unwrap(), updated);

    // Restore the copy saved before the first install: the whole disk is Apple's bytes again, and RainbOS's folder
    // is gone from the volume.
    let name = first_backup.file_name().unwrap().to_str().unwrap();
    let restored = recover::put_back(&mut disk, &model, &state, PLAYER, name, true, &mut |_| {}).unwrap();
    assert!(restored.firmware.is_ok_and(|f| f.stock_osos));
    assert_eq!(fs::read(&disk.path).unwrap(), original);
    assert!(!disk.volume.join("RainbOS").exists());
    // The 4G mono's entry never takes the Color's saved copy.
    assert!(recover::put_back(&mut disk, &Model::ipod_4g_mono(), &state, PLAYER, name, true, &mut |_| {}).is_err());
    fs::remove_dir_all(&dir).unwrap();
}
