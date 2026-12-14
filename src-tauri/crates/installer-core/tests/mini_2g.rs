//! The iPod mini 2nd generation, on a disk image built from Apple's own restore image as Apple's Windows restore lays
//! a player out: a master boot record, the firmware partition at LBA 63 holding Apple's firmware binary, and a FAT32
//! volume after it. No one has a mini yet, so this is the player the installer is proved against. A Mac-formatted
//! mini (ticket 0189) is built the same way with an Apple partition map of 512-byte blocks, the binary in a 32 MiB
//! `Apple_MDFW` partition at block 64 and an HFS+ volume after it.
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
//! since rainbos-mini has none yet. On a Mac one of them also attaches a Mac-formatted image with `hdiutil` and
//! installs on it through `diskutil` as on a player; it opens no other disk.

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

/// Opens the firmware area of the image at `path` for writing, through the partition table as every system does.
fn open_image_firmware(path: &Path, model: &Model) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
    let file = fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| e.to_string())?;
    let head = read_head(&file).map_err(|e| e.to_string())?;
    let p = recognise::firmware_partition(&head, model, true)?;
    Ok((Box::new(partition_device(file, &p)), Some(head)))
}

impl Disk for ImageDisk {
    fn name(&self) -> String {
        "disk4".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        open_image_firmware(&self.path, &self.model)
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

/// Where a Mac-formatted player's firmware partition starts: after a map of 512-byte blocks with room for 63
/// entries, as testlib and rainbow-emu's Mac-formatted disks place it. A Mac-restored mini's own map needs a player.
const MAC_FIRMWARE_LBA: u32 = 64;
/// A Mac-formatted mini's firmware partition, 32 MiB, as Pixo Plus reads a MacPod mini 2G's (reported, unchecked).
/// 1.4.1's `aupd` moved to 0x34F600 ends at 0x458A48, 4.3 MiB in, so the core's layout fits it as it fits 39 MiB.
const MAC_FIRMWARE_SECTORS: u32 = (32 << 20) / SECTOR as u32;

/// A whole Mac-formatted mini disk: an Apple partition map of `block_size`-byte blocks, `binary` at the start of the
/// `Apple_MDFW` partition and the rest of it zeros, and `volume`, an HFS+ volume, as the `Apple_HFS` partition.
fn mac_disk_image(binary: &[u8], volume: &[u8], block_size: u16) -> Vec<u8> {
    let k = block_size as u32 / SECTOR as u32;
    let volume_at = MAC_FIRMWARE_LBA + MAC_FIRMWARE_SECTORS;
    let map = [
        ("Apple_partition_map", 1, 63 / k),
        ("Apple_MDFW", MAC_FIRMWARE_LBA / k, MAC_FIRMWARE_SECTORS / k),
        ("Apple_HFS", volume_at / k, (volume.len() / SECTOR) as u32 / k),
    ];
    let mut d = injector::disk::synthetic_apple_map(block_size, &map);
    d.resize(MAC_FIRMWARE_LBA as usize * SECTOR, 0);
    d.extend_from_slice(binary);
    d.resize(volume_at as usize * SECTOR, 0);
    d.extend_from_slice(volume);
    d
}

/// The `Apple_MDFW` partition's bytes in a whole Mac-formatted disk image.
fn mac_area_of(disk: &[u8]) -> &[u8] {
    let at = MAC_FIRMWARE_LBA as usize * SECTOR;
    &disk[at..at + MAC_FIRMWARE_SECTORS as usize * SECTOR]
}

/// The music volume's bytes in a whole Mac-formatted disk image.
fn mac_volume_of(disk: &[u8]) -> &[u8] {
    &disk[(MAC_FIRMWARE_LBA + MAC_FIRMWARE_SECTORS) as usize * SECTOR..]
}

/// Whether Linux's rules let the installer write `volume`, an HFS+ volume, unmounted (see `recognise::volume_on`).
fn linux_writes(volume: &[u8]) -> Result<(), Refusal> {
    let header = &volume[recognise::VOLUME_HEADER as usize..][..SECTOR];
    let mut read = |at: u64, buf: &mut [u8]| {
        let at = at as usize;
        buf.copy_from_slice(volume.get(at..at + buf.len()).ok_or(std::io::ErrorKind::UnexpectedEof)?);
        Ok(())
    };
    recognise::volume_on(header, &mut read, recognise::System::Linux, false)
}

#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn recognises_a_mac_formatted_mini_where_a_mac_formatted_4g_mono_is_and_refuses_it_with_the_same_words_elsewhere() {
    use recognise::{System, HOST};
    let (_, binary) = apple_stock();
    let (m, mono) = (mini(), Model::ipod_4g_mono());
    let dir = folder("mac-recognised");
    let path = dir.join("disk.img");
    let disk = mac_disk_image(&binary, &player_volume::testing::blank(16 << 20), 512);
    fs::write(&path, &disk).unwrap();
    let state = dir.join("state");

    // The layout: the firmware area is Apple_MDFW, 32 MiB from block 64, and the volume Apple_HFS, map entry 2.
    let layout = recognise::disk_layout(&disk[..injector::disk::HEAD], &m).unwrap();
    assert_eq!(
        (layout.scheme, layout.firmware.start_lba, layout.firmware.sectors, layout.data_index),
        (recognise::Scheme::Apple, MAC_FIRMWARE_LBA, MAC_FIRMWARE_SECTORS, 2)
    );
    assert!(recognise::firmware(mac_area_of(&disk), &m).is_ok_and(|f| f.stock_osos));
    assert_eq!(linux_writes(mac_volume_of(&disk)), Ok(()));

    // Each system answers for the mini as it answers for a 4G mono with the same map: macOS and Linux install on
    // it, and Windows refuses it in the same words.
    let mono_layout = recognise::disk_layout(&disk[..injector::disk::HEAD], &mono).unwrap();
    for system in [System::MacOs, System::Linux, System::Windows] {
        let (mini_says, mono_says) = (recognise::installable_on(&layout, system), recognise::installable_on(&mono_layout, system));
        assert_eq!(mini_says, mono_says, "{system:?}");
        assert_eq!(mini_says.is_ok(), system != System::Windows, "{system:?}");
    }
    let windows = recognise::installable_on(&layout, System::Windows).unwrap_err();
    assert!(
        matches!(&windows, Refusal::UnexpectedLayout { detail } if detail.contains("Windows can't write its HFS+ music volume")),
        "{windows:?}"
    );

    // The watcher on this system says the same.
    let r = watch(&path, MINI_USB, model::all(), &state, None);
    if HOST == System::Windows {
        assert_eq!(r.refusal, Some(windows));
    } else {
        assert_eq!(r.refusal, None);
        assert_eq!((r.player.model.as_str(), r.player.software.as_str()), ("iPod mini 2nd generation", "1.4.1"));
        assert_eq!(r.player.rainbos, None);
    }

    // 1.4.1 shows no library from a map of 2048-byte blocks in rainbow-emu, so that map is refused, naming the mini.
    fs::write(&path, mac_disk_image(&binary, mac_volume_of(&disk), 2048)).unwrap();
    let r = watch(&path, MINI_USB, model::all(), &state, None);
    let Some(Refusal::UnexpectedLayout { detail }) = r.refusal else { panic!("{:?}", r.refusal) };
    assert!(
        detail.contains("2048-byte blocks, and the iPod mini 2nd generation's software reads only 512-byte blocks")
            && detail.contains(recognise::mac_advice(HOST)),
        "{detail}"
    );
    fs::remove_dir_all(&dir).unwrap();
}

/// A Mac-formatted image as an install opens it with the HFS+ writer, as Windows will: the firmware area from the
/// partition map, and the `Apple_HFS` volume opened as HFS+ through the same file, with no system mount.
#[cfg(not(windows))]
struct MacImageDisk {
    path: PathBuf,
    model: Model,
    redo: PathBuf,
}

#[cfg(not(windows))]
fn open_hfs(path: &Path, redo: &Path) -> Result<player_volume::hfs::Hfs, String> {
    let file = fs::OpenOptions::new().read(true).write(true).open(path).map_err(|e| e.to_string())?;
    let head = read_head(&file).map_err(|e| e.to_string())?;
    let p = player_volume::hfs::partition(&head).ok_or("no Apple partition map")??;
    let (v, _) = player_volume::hfs::Hfs::open(Box::new(partition_device(file, &p)), "disk4s3", redo)?;
    Ok(v)
}

#[cfg(not(windows))]
impl Disk for MacImageDisk {
    fn name(&self) -> String {
        "disk4".into()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        open_image_firmware(&self.path, &self.model)
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        Err("a Mac-formatted image's volume is opened as HFS+, not mounted".into())
    }
    fn open_volume(&mut self) -> Result<Box<dyn player_volume::Volume + Send>, String> {
        Ok(Box::new(open_hfs(&self.path, &self.redo)?))
    }
}

#[cfg(not(windows))]
#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn installs_updates_and_restores_on_a_mac_formatted_disk_built_from_apples_restore_image() {
    use player_volume::Volume;
    let (_, binary) = apple_stock();
    let m = mini();
    let dir = folder("mac-round-trip");
    let path = dir.join("disk.img");
    let original = mac_disk_image(&binary, &player_volume::testing::blank(16 << 20), 512);
    fs::write(&path, &original).unwrap();
    let state = dir.join("state");
    let redo = dir.join("redo");
    fs::create_dir_all(&redo).unwrap();
    let mut disk = MacImageDisk { path: path.clone(), model: m.clone(), redo: redo.clone() };

    // Install: aupd moves to 0x34F600, well inside the 32 MiB partition, and nothing outside Apple_MDFW and the
    // volume changes.
    let first = release::read_for(&mini_release(&dir, &binary, "0.1.0", 0x800, 0xa5), &m).unwrap();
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
    let area = mac_area_of(&installed);
    assert!(recognise::firmware(area, &m).is_ok_and(|f| !f.stock_osos && !f.rockbox));
    let entries = parse(area).unwrap();
    let (osos, aupd) = (*entries.find("osos").unwrap(), *entries.find("aupd").unwrap());
    assert_eq!((osos.data().len(), aupd.dev_offset), (0x33ec40 + 0x800, m.moved_aupd_offset));
    assert!(aupd.extent().end <= 0x458a48 + 0x200 && area[aupd.extent().end..].iter().all(|&b| b == 0));
    let head = MAC_FIRMWARE_LBA as usize * SECTOR;
    assert_eq!(installed[..head], original[..head]);
    let stock_backup = done.backup.clone().unwrap();
    let (saved, record) = backup::load(&stock_backup).unwrap();
    assert_eq!((saved.as_slice(), record.model()), (mac_area_of(&original), "ipod-mini-2g"));
    let map = record.partition_map.expect("the backup keeps the partition map");
    assert_eq!(map.len(), 2 * 4 * SECTOR, "the map is four sectors, in hex");
    let v = open_hfs(&path, &redo).unwrap();
    assert_eq!(volume::version(&v).as_deref(), Some("0.1.0"));
    assert_eq!(volume::extensions(&v).unwrap(), chosen);
    assert!(v.stat(volume::ART_DIR).is_ok_and(|s| s.dir));
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    drop(v);

    // The watcher on a Mac or Linux sees RainbOS on it.
    if recognise::HOST != recognise::System::Windows {
        let r = watch(&path, MINI_USB, model::all(), &state, Some("0.1.0"));
        assert_eq!((r.refusal, r.player.rainbos.as_deref()), (None, Some("0.1.0")));
    }

    // Update to a release with a larger core.
    let second = release::read_for(&mini_release(&dir, &binary, "0.2.0", 0x1000, 0x5a), &m).unwrap();
    let on_player = osos_sha(area);
    let req = Request { release: &second, osos_on_player: Some(&on_player), ..req };
    let done = install::run(&mut disk, &m, &state, &req, &mut |_| {}).unwrap();
    let updated = fs::read(&path).unwrap();
    let osos = *parse(mac_area_of(&updated)).unwrap().find("osos").unwrap();
    assert_eq!(osos.data().len(), 0x33ec40 + 0x1000);
    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().0, mac_area_of(&installed));
    let v = open_hfs(&path, &redo).unwrap();
    assert_eq!(volume::version(&v).as_deref(), Some("0.2.0"));
    drop(v);

    // Restore the copy saved before the first install: Apple's partition comes back byte for byte, and RainbOS's
    // folder leaves the volume.
    let name = stock_backup.file_name().unwrap().to_string_lossy().into_owned();
    recover::put_back(&mut disk, &m, &state, PLAYER, &name, true, &mut |_| {}).unwrap();
    let restored = fs::read(&path).unwrap();
    assert!(restored[..(MAC_FIRMWARE_LBA + MAC_FIRMWARE_SECTORS) as usize * SECTOR] == original[..(MAC_FIRMWARE_LBA + MAC_FIRMWARE_SECTORS) as usize * SECTOR]);
    let v = open_hfs(&path, &redo).unwrap();
    assert!(v.stat("RainbOS").is_err());
    assert_eq!(v.check().unwrap(), Vec::<String>::new());
    drop(v);
    assert!(fs::read_dir(&redo).unwrap().next().is_none(), "a redo file was left behind");
    fs::remove_dir_all(&dir).unwrap();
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
fn hdiutil(args: &[&str]) -> String {
    let out = std::process::Command::new("/usr/bin/hdiutil").args(args).output().unwrap();
    assert!(out.status.success(), "hdiutil {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A 16 MiB journaled HFS+ volume as macOS makes one, from `hdiutil` in `dir`.
#[cfg(target_os = "macos")]
fn journaled_volume(dir: &Path) -> Vec<u8> {
    let (dmg, raw) = (dir.join("volume.dmg"), dir.join("volume.cdr"));
    let path = |p: &Path| p.to_str().unwrap().to_string();
    hdiutil(&["create", "-quiet", "-fs", "HFS+J", "-layout", "NONE", "-size", "16m", "-volname", "MINI", &path(&dmg)]);
    hdiutil(&["convert", "-quiet", &path(&dmg), "-format", "UDTO", "-o", &path(&dir.join("volume"))]);
    let volume = fs::read(&raw).unwrap();
    fs::remove_file(dmg).unwrap();
    fs::remove_file(raw).unwrap();
    volume
}

/// What macOS does with a Mac-formatted mini: the image, built from Apple's binary and a journaled volume `hdiutil`
/// made, is attached as a disk, and an install, an update and a restore go through `diskutil` and the mounted
/// volume as on a player. Linux's rules would force that volume's empty journal, so Linux writes it too.
#[cfg(target_os = "macos")]
#[test]
#[ignore = "needs Apple's mini 2G restore image; see the module's comment"]
fn installs_updates_and_restores_on_a_mac_formatted_mini_attached_on_a_mac() {
    use installer_core::platform;
    use recognise::Scheme;
    let (_, binary) = apple_stock();
    let m = mini();
    let dir = folder("mac-attached");
    let image = dir.join("ipod.img");
    let volume_bytes = journaled_volume(&dir);
    assert_eq!(linux_writes(&volume_bytes), Ok(()));
    let original = mac_disk_image(&binary, &volume_bytes, 512);
    fs::write(&image, &original).unwrap();
    let said = hdiutil(&["attach", "-imagekey", "diskimage-class=CRawDiskImage", "-nobrowse", image.to_str().unwrap()]);
    let bsd = said.split_whitespace().next().and_then(|d| d.strip_prefix("/dev/")).expect("hdiutil names the disk");
    let attached = AttachedImage { bsd: bsd.to_string() };
    let area_now = || {
        let (mut dev, _) = platform::open_firmware(bsd, &m, false).unwrap();
        injector::read_area(&mut dev as &mut dyn BlockDevice).unwrap()
    };

    let (dev, head) = platform::open_firmware(bsd, &m, false).unwrap();
    drop(dev);
    let layout = recognise::disk_layout(&head, &m).unwrap();
    assert_eq!((layout.scheme, layout.firmware.start_lba, layout.data_index), (Scheme::Apple, MAC_FIRMWARE_LBA, 2));
    assert_eq!(recognise::installable(&layout), Ok(()));
    assert_eq!(area_now(), mac_area_of(&original));
    assert!(platform::mount_point(bsd).is_some(), "the scratch volume is mounted");

    let state = dir.join("state");
    let first = release::read_for(&mini_release(&dir, &binary, "0.1.0", 0x800, 0xa5), &m).unwrap();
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
    let mut disk = platform::HostDisk::scratch(bsd, m.clone());
    let done = install::run(&mut disk, &m, &state, &req, &mut |_| {}).unwrap();
    drop(disk);
    let installed = area_now();
    let aupd = *parse(&installed).unwrap().find("aupd").unwrap();
    assert_eq!(aupd.dev_offset, m.moved_aupd_offset);
    let (_, record) = backup::load(done.backup.as_ref().unwrap()).unwrap();
    assert_eq!(record.partition_map.map(|p| p.len()), Some(2 * 4 * SECTOR));
    let volume = platform::mount_point(bsd).expect("the volume is mounted again");
    assert_eq!(volume::version(&volume).as_deref(), Some("0.1.0"));
    assert!(volume.join(volume::ART_DIR).is_dir());

    let second = release::read_for(&mini_release(&dir, &binary, "0.2.0", 0x1000, 0x5a), &m).unwrap();
    let on_player = osos_sha(&installed);
    let req = Request { release: &second, osos_on_player: Some(&on_player), ..req };
    let mut disk = platform::HostDisk::scratch(bsd, m.clone());
    install::run(&mut disk, &m, &state, &req, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(parse(&area_now()).unwrap().find("osos").unwrap().data().len(), 0x33ec40 + 0x1000);
    let volume = platform::mount_point(bsd).expect("the volume is mounted again");
    assert_eq!(volume::version(&volume).as_deref(), Some("0.2.0"));

    let saved = recover::saved(&state, PLAYER, &m);
    let apple = saved.iter().find(|s| s.firmware.as_ref().is_some_and(|f| f.stock_osos)).expect("a copy of Apple's software");
    let mut disk = platform::HostDisk::scratch(bsd, m.clone());
    recover::put_back(&mut disk, &m, &state, PLAYER, &apple.name, true, &mut |_| {}).unwrap();
    drop(disk);
    assert_eq!(area_now(), mac_area_of(&original));
    let volume = platform::mount_point(bsd).expect("the volume is mounted again");
    assert!(!volume.join("RainbOS").exists());

    let unmounted = std::process::Command::new("/usr/sbin/diskutil").args(["unmountDisk", bsd]).output().unwrap();
    assert!(unmounted.status.success(), "{}", String::from_utf8_lossy(&unmounted.stderr));
    let slice = format!("/dev/r{bsd}s{}", layout.data_index + 1);
    let checked = std::process::Command::new("/sbin/fsck_hfs").args(["-n", "-f", &slice]).output().unwrap();
    assert!(checked.status.success(), "{}", String::from_utf8_lossy(&checked.stdout));
    drop(attached);
    fs::remove_dir_all(&dir).unwrap();
}
