//! The 3G end to end on a disk image built from Apple's restore image: recognised by the watcher, installed,
//! updated and restored, with releases made of made-up bytes for `ipod-3g`, since rainbos-3g has none yet. No one
//! has a 3G, so this is the player the installer is proved against.
//!
//! The disk-image tests need Apple's files, which CI doesn't have, so they are ignored unless asked for:
//!
//! ```sh
//! RAINBOW_3G_STOCK_DIR=~/ipod-research/3g/stock \
//! RAINBOW_STOCK=~/ipod-research/4g-mono/stock/Firmware-4.3.1.1 \
//!     cargo test -p installer-core --test ipod_3g -- --ignored
//! ```
//!
//! `RAINBOW_3G_STOCK_DIR` names the folder holding `iPod_2.2.3.ipsw` and the `Firmware-2.2.3` inside it; asked for
//! without it, they fail. `RAINBOW_STOCK`, the 4G mono's stock binary or restore image, adds another model's file
//! to the stock check. The disk image is built under the target folder; Apple's bytes never enter the repository.

use injector::disk::HEAD;
use injector::{BlockDevice, FileDevice, SECTOR};
use installer_core::install::{self, Disk, Request};
use installer_core::model::{self, Model};
use installer_core::recognise::Refusal;
use installer_core::release::{self, Release};
use installer_core::stock::{self, StockError};
use installer_core::usb::Identity;
use installer_core::watch::{Computer, Described, Report, UsbDisk, Watcher};
use installer_core::{backup, recover};
use std::fs;
use std::path::{Path, PathBuf};

const PLAYER: &str = "ipod-3g-test";
/// Where the firmware partition starts, as on the iPods ipodpatcher knows.
const FW_LBA: u32 = 63;
/// The firmware partition's length in the disk image: the stock binary's 0x45a400 bytes with room for `aupd` moved
/// to the entry's offset. A real 3G's partition size needs a player.
const AREA_LEN: usize = 0x480000;

fn stock_dir() -> PathBuf {
    std::env::var_os("RAINBOW_3G_STOCK_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("set RAINBOW_3G_STOCK_DIR to the folder holding iPod_2.2.3.ipsw and Firmware-2.2.3"))
}

fn g3() -> Model {
    model::all().into_iter().find(|m| m.id == "ipod-3g").expect("the 3G has an entry")
}

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("ipod-3g-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A whole Windows-formatted 3G: an MBR with the firmware area in entry 0 at `FW_LBA` holding `binary`, zeros after
/// it, and a FAT32 entry after the area. The volume itself is a folder beside it.
fn disk_image(path: &Path, binary: &[u8]) {
    let sectors = (AREA_LEN / SECTOR) as u32;
    let mut d = vec![0u8; FW_LBA as usize * SECTOR];
    for (n, (kind, start, len)) in [(0u8, FW_LBA, sectors), (0x0b, FW_LBA + sectors, 64)].into_iter().enumerate() {
        let e = 0x1be + n * 16;
        d[e + 4] = kind;
        d[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
        d[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
    }
    d[510..512].copy_from_slice(&[0x55, 0xaa]);
    let mut area = binary.to_vec();
    area.resize(AREA_LEN, 0);
    d.extend(area);
    d.extend(vec![0u8; 64 * SECTOR]);
    fs::write(path, d).unwrap();
}

fn area_of(image: &Path) -> Vec<u8> {
    let start = FW_LBA as usize * SECTOR;
    fs::read(image).unwrap()[start..start + AREA_LEN].to_vec()
}

/// The computer with the disk image attached as a 3G in disk mode.
struct Attached {
    image: PathBuf,
    volume: PathBuf,
    usb: Identity,
}

impl Computer for Attached {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        Ok(vec![UsbDisk { bsd: "disk4".into(), usb: self.usb.clone(), serial: Some("3G0000".into()) }])
    }
    fn describe(&self, _: &UsbDisk) -> Described {
        let rainbos = installer_core::volume::version(&self.volume);
        Described { size: fs::metadata(&self.image).unwrap().len(), rainbos, ..Described::default() }
    }
    fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
        Ok(Box::new(FileDevice::whole(fs::File::open(&self.image).unwrap()).unwrap()))
    }
}

fn watch(dir: &Path, image: &Path, product: u16, models: Vec<Model>) -> Report {
    let usb = Identity { vendor: 0x05ac, product, name: "iPod".into() };
    let attached = Attached { image: image.into(), volume: dir.join("volume"), usb };
    let mut w = Watcher::new(attached, models, dir.join("state"));
    let mut last = None;
    w.poll(&mut |r| last = r);
    last.expect("a report")
}

/// The disk image as the installer opens it: the firmware partition with the disk's head, and a folder for the
/// music volume.
struct ImageDisk {
    image: PathBuf,
    volume: PathBuf,
}

impl Disk for ImageDisk {
    fn name(&self) -> String {
        "disk4".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let file = fs::OpenOptions::new().read(true).write(true).open(&self.image).unwrap();
        let head = fs::read(&self.image).unwrap()[..HEAD].to_vec();
        let p = installer_core::recognise::firmware_partition(&head, &g3(), true)?;
        Ok((Box::new(injector::disk::partition_device(file, &p)), Some(head)))
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        Ok(self.volume.clone())
    }
}

/// A release for `ipod-3g` as rainbos-tools' `release.py --model ipod-3g` lays it out, of made-up bytes: its
/// manifest names the 3G, and its core appends `core` to the stock `osos`, whose length is 0x346368.
fn release(dir: &Path, version: &str, core: &[u8]) -> Release {
    let dir = dir.join(format!("release-{version}"));
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("rainbos-3g-manifest.json"), r#"{"schema": 1, "compatibility": {"target": "ipod-3g", "retailos": "2.3"}}"#)
        .unwrap();
    fs::write(dir.join("release.json"), format!(r#"{{"format": 1, "version": "{version}", "core": {{"name": "RainbOS 3G", "description": "Safe start."}}}}"#))
        .unwrap();
    let data: String = core.iter().map(|b| format!("{b:02x}")).collect();
    let patch = format!(
        r#"{{"format": 1, "name": "RainbOS core", "description": "Safe start.", "stock_sha256": "{}",
            "writes": [{{"image": "osos", "offset": "0x346368", "data": "{data}", "expect": "new"}}]}}"#,
        g3().stock_sha256
    );
    fs::write(dir.join("rainbos-core.json"), patch).unwrap();
    release::read_for(&dir, &g3()).unwrap()
}

fn request<'a>(rel: &'a Release, stock: &'a [u8], osos_on_player: Option<&'a str>) -> Request<'a> {
    Request { player: PLAYER, stock, release: rel, extensions: &[], update: &[], remove_rockbox: false, osos_on_player }
}

#[test]
#[ignore = "needs Apple's 3G restore image; see the module's comment"]
fn a_disk_image_of_apples_3g_firmware_is_recognised_installed_updated_and_restored() {
    let stock_dir = stock_dir();
    let dir = folder("round-trip");
    let model = g3();
    let stock = stock::load(&stock_dir.join("iPod_2.2.3.ipsw"), &model).unwrap();
    let image = dir.join("disk.img");
    disk_image(&image, &stock);
    let original = area_of(&image);
    fs::create_dir_all(dir.join("volume")).unwrap();

    // Recognised as a 3G on 2.3, by its USB identity and then its firmware directory, beside the 4G mono.
    let r = watch(&dir, &image, 0x1201, model::all());
    assert_eq!(r.refusal, None);
    assert_eq!((r.player.model.as_str(), r.player.software.as_str()), ("iPod 3rd generation", "2.3"));
    assert_eq!((r.player.rainbos.as_deref(), r.player.rockbox), (None, false));
    // The same disk under the 4G mono's identity is another model's, not a 4G mono to update.
    assert_eq!(watch(&dir, &image, 0x1203, model::all()).refusal, Some(Refusal::UnsupportedModel));
    assert_eq!(fs::read(&image).unwrap()[FW_LBA as usize * SECTOR..][..AREA_LEN], original[..], "recognising wrote nothing");

    // Install: osos grows by 8 bytes, inside the 152 free bytes before aupd, which stays where it is.
    let mut disk = ImageDisk { image: image.clone(), volume: dir.join("volume") };
    let state = dir.join("state");
    let first = release(&dir, "0.1.0", &[0xc0, 0xff, 0xee, 0x00, 0x0b, 0xad, 0xf0, 0x0d]);
    let done = install::run(&mut disk, &model, &state, &request(&first, &stock, None), &mut |_| {}).unwrap();
    let installed = area_of(&image);
    let (osos, aupd) = firmware_format::images(&installed).unwrap();
    assert_eq!((osos.data(), aupd.dev_offset), (0x4400..0x34a770, 0x34a800));
    assert_eq!(installed[0x34a768..0x34a770], [0xc0, 0xff, 0xee, 0x00, 0x0b, 0xad, 0xf0, 0x0d]);
    assert_eq!(osos.checksum, firmware_format::byte_sum(&installed[osos.data()]));
    assert_eq!(backup::load(done.backup.as_ref().unwrap()).unwrap().0, original);
    let r = watch(&dir, &image, 0x1201, model::all());
    assert_eq!((r.refusal, r.player.rainbos.as_deref()), (None, Some("0.1.0")));

    // Update: a core 0x200 bytes long reaches aupd, which moves to the entry's offset.
    let second = release(&dir, "0.2.0", &[0x5a; 0x200]);
    let osos_sha = r.player.osos_sha256.clone().unwrap();
    let req = request(&second, &stock, Some(&osos_sha));
    assert!(install::writes_firmware(&model, &req));
    install::run(&mut disk, &model, &state, &req, &mut |_| {}).unwrap();
    let updated = area_of(&image);
    let (osos, aupd) = firmware_format::images(&updated).unwrap();
    assert_eq!((osos.data().end, aupd.data()), (0x34a968, 0x364400..0x473ff8));
    assert_eq!(updated[aupd.data()], stock[0x34a800..0x45a3f8]);
    let r = watch(&dir, &image, 0x1201, model::all());
    assert_eq!((r.refusal, r.player.rainbos.as_deref()), (None, Some("0.2.0")));

    // Restore: the copy taken before the first install puts back Apple's bytes exactly.
    let saved = recover::saved(&state, PLAYER, &model);
    let oldest = saved.iter().min_by_key(|s| (s.taken_at_unix, s.name.len(), s.name.clone())).unwrap();
    assert_eq!(saved.len(), 2);
    let back = recover::put_back(&mut disk, &model, &state, PLAYER, &oldest.name, true, &mut |_| {}).unwrap();
    assert!(back.firmware.is_ok_and(|f| f.stock_osos && !f.rockbox));
    let restored = area_of(&image);
    assert_eq!(restored, original);
    assert_eq!(restored[..stock.len()], stock[..]);
    assert!(!disk.volume.join("RainbOS").exists());
    let r = watch(&dir, &image, 0x1201, model::all());
    assert_eq!((r.refusal, r.player.rainbos), (None, None));
}

#[test]
#[ignore = "needs Apple's 3G restore image; see the module's comment"]
fn the_stock_check_takes_apples_3g_restore_image_and_binary_and_refuses_another_models() {
    let stock_dir = stock_dir();
    let (g3, mono) = (g3(), Model::ipod_4g_mono());
    let ipsw = stock_dir.join("iPod_2.2.3.ipsw");
    let binary = stock_dir.join("Firmware-2.2.3");
    assert_eq!(stock::check(&ipsw, &g3).unwrap(), fs::read(&binary).unwrap());
    assert_eq!(stock::sha256_hex(&stock::check(&binary, &g3).unwrap()), g3.stock_sha256);

    // The 3G's file offered for a 4G mono is iPod firmware of another build, now that its format reads.
    assert_eq!(stock::check(&ipsw, &mono), Err(StockError::OtherBuild { version: Some(0x0210) }));
    let why = stock::load(&binary, &mono).unwrap_err();
    assert!(why.contains("not the supported build") && why.contains("iPod_4.3.1.1.ipsw"), "{why}");

    // The 4G mono's file offered for a 3G is refused, pointing at Apple's 3G restore image.
    if let Ok(other) = std::env::var("RAINBOW_STOCK") {
        assert_eq!(stock::check(Path::new(&other), &g3), Err(StockError::OtherBuild { version: Some(0x500b) }));
        let why = stock::load(Path::new(&other), &g3).unwrap_err();
        assert!(why.contains("RetailOS 2.3") && why.contains("iPod_2.2.3.ipsw"), "{why}");
    } else {
        eprintln!("skipped the 4G mono's file: set RAINBOW_STOCK");
    }
}

/// The directory version's high byte names the model (0x02 the 3G): a 3G on an earlier 2.x build is told to update,
/// and an area of another model's under the 3G's USB identity is another model. No Apple files needed.
#[test]
fn a_3g_on_another_build_is_an_earlier_build_and_another_models_area_another_model() {
    let at = |version: u32| {
        let mut a = firmware_format::synthetic::stock_v2();
        for n in 0..2 {
            a[0x4200 + n * 40 + 32..][..4].copy_from_slice(&version.to_le_bytes());
        }
        a
    };
    let g3 = g3();
    assert_eq!(installer_core::recognise::firmware(&at(0x0205), &g3), Err(Refusal::EarlierBuild));
    assert_eq!(installer_core::recognise::firmware(&at(0x500b), &g3), Err(Refusal::UnsupportedModel));
}
