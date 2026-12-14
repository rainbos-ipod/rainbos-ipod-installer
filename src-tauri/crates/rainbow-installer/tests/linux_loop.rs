//! Linux's disk handling end to end against a loop device standing in for an iPod: a disk image holding a
//! firmware area and a FAT32 music volume, attached with `losetup`, and a tree standing in for sysfs that puts it
//! on a USB port as the 4G mono. It needs root, `losetup`, `mkfs.vfat`, `setpriv`, a running udisks and device
//! nodes for the partitions, as udev or devtmpfs makes them, and runs only when `RAINBOW_LOOP_TESTS` is set, since
//! it attaches loop devices. It opens no disk but its own. The Mac-formatted tests also need a kernel that reads
//! Apple partition maps (`CONFIG_MAC_PARTITION`), its `hfsplus` driver, and `mkfs.hfsplus` and `fsck.hfsplus` from
//! hfsprogs.
#![cfg(target_os = "linux")]

use firmware_format::synthetic;
use injector::{BlockDevice, FileDevice, SECTOR};
use installer_core::install::{self, Disk, Request};
use installer_core::model::Model;
use installer_core::platform::{self, Host, HostDisk};
use installer_core::release::{self, Release};
use installer_core::stock::sha256_hex;
use installer_core::watch::{Report, Watcher};
use installer_core::{recover, volume};
use std::fs;
use std::io;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, MutexGuard};

const PLAYER: &str = "ipod-0a1b2c3d4e5f";
/// Where the firmware area starts, and where the music volume starts, in sectors.
const AREA_LBA: u64 = 63;
/// Where the firmware area starts under an Apple partition map: block 64, after the map's 63 blocks.
const MAC_AREA_LBA: u64 = 64;
const VOLUME_LBA: u64 = 2048;
const DISK_BYTES: u64 = 80 << 20;

/// One test at a time: the watcher takes the first iPod it finds, and all of them share the stand-in sysfs.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn tmp() -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join("linux-loop")
}

fn sysfs() -> PathBuf {
    tmp().join("sysfs")
}

/// Whether to run, and the lock while it does.
fn start() -> Option<MutexGuard<'static, ()>> {
    if std::env::var_os("RAINBOW_LOOP_TESTS").is_none() {
        eprintln!("skipped: set RAINBOW_LOOP_TESTS to run against loop devices");
        return None;
    }
    let guard = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    std::env::set_var("RAINBOW_INSTALLER_SYSFS", sysfs());
    Some(guard)
}

fn run(cmd: &str, args: &[&str]) -> String {
    let o = Command::new(cmd).args(args).output().unwrap_or_else(|e| panic!("{cmd}: {e}"));
    assert!(o.status.success(), "{cmd} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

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

/// A release whose core appends four bytes to osos, with one extension.
fn release(dir: &Path) -> Release {
    let dir = dir.join("release");
    fs::create_dir_all(dir.join("extensions")).unwrap();
    fs::write(dir.join("release.json"), r#"{"format": 1, "version": "0.2", "core": {"name": "RainbOS", "description": ""}}"#).unwrap();
    let core = format!(
        r#"{{"format": 1, "name": "core", "description": "", "stock_sha256": "{}",
            "writes": [{{"image": "osos", "offset": "0x1000", "data": "c0ffee00", "expect": "new"}}]}}"#,
        model().stock_sha256
    );
    fs::write(dir.join("rainbos-core.json"), core).unwrap();
    let manifest = r#"{"name": "album-artists", "display_name": "Album Artists", "description": "", "where": "Music"}"#;
    fs::write(dir.join("extensions/album-artists.json"), manifest).unwrap();
    fs::write(dir.join("extensions/album-artists.rbx"), rbx("album-artists")).unwrap();
    release::read(&dir).unwrap()
}

/// How a `LoopIpod`'s disk is formatted: for Windows, an MBR and FAT32; for a Mac, an Apple partition map and HFS+,
/// journaled or not, as `mkfs.hfsplus` makes it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Windows,
    Mac { journaled: bool },
}

/// A loop device holding a stock firmware area and a music volume labelled `KIMS IPOD`, placed on a USB port as
/// the 4G mono in the stand-in sysfs. Dropping it unmounts and detaches it.
struct LoopIpod {
    name: String,
    dir: PathBuf,
    /// Where the firmware area starts, in sectors.
    area_lba: u64,
    /// The music volume's partition, such as `p2`.
    part: &'static str,
}

impl LoopIpod {
    fn attach(tag: &str) -> LoopIpod {
        LoopIpod::attach_as(tag, Format::Windows, |_| {})
    }

    /// A loop iPod formatted as `format`. `change` may alter the music volume's partition, opened for writing,
    /// after it is formatted and before it is first mounted.
    fn attach_as(tag: &str, format: Format, change: impl FnOnce(&mut FileDevice)) -> LoopIpod {
        let dir = tmp().join(tag);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let area = synthetic::stock();
        let area_sectors = (area.len() / SECTOR) as u32;
        let volume_sectors = (DISK_BYTES / SECTOR as u64 - VOLUME_LBA) as u32;
        let (head, area_lba, part) = match format {
            Format::Windows => {
                let mut sector0 = vec![0u8; SECTOR];
                for (n, (kind, start, len)) in [(0u8, AREA_LBA as u32, area_sectors), (0x0b, VOLUME_LBA as u32, volume_sectors)].into_iter().enumerate() {
                    let e = 0x1be + n * 16;
                    sector0[e + 4] = kind;
                    sector0[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
                    sector0[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
                }
                sector0[510..512].copy_from_slice(&[0x55, 0xaa]);
                (sector0, AREA_LBA, "p2")
            }
            Format::Mac { .. } => {
                let map = [
                    ("Apple_partition_map", 1, 63),
                    ("Apple_MDFW", MAC_AREA_LBA as u32, area_sectors),
                    ("Apple_HFS", VOLUME_LBA as u32, volume_sectors),
                ];
                (injector::disk::synthetic_apple_map(512, &map), MAC_AREA_LBA, "p3")
            }
        };
        let image = dir.join("ipod.img");
        let f = fs::File::create(&image).unwrap();
        f.set_len(DISK_BYTES).unwrap();
        let mut dev = FileDevice::whole(f).unwrap();
        dev.write_at(0, &head).unwrap();
        dev.write_at(area_lba * SECTOR as u64, &area).unwrap();
        drop(dev);

        let node = run("losetup", &["--find", "--partscan", "--show", image.to_str().unwrap()]);
        let name = node.trim_start_matches("/dev/").to_string();
        let _ = Command::new("udevadm").arg("settle").status();
        let volume_node = PathBuf::from(format!("/dev/{name}{part}"));
        for _ in 0..100 {
            if volume_node.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let volume_node = volume_node.to_str().unwrap().to_string();
        match format {
            Format::Windows => run("mkfs.vfat", &["-F", "32", "-n", "KIMS IPOD", &volume_node]),
            Format::Mac { journaled: false } => run("mkfs.hfsplus", &["-v", "KIMS IPOD", &volume_node]),
            Format::Mac { journaled: true } => run("mkfs.hfsplus", &["-J", "-v", "KIMS IPOD", &volume_node]),
        };
        let volume_file = fs::OpenOptions::new().read(true).write(true).open(&volume_node).unwrap();
        let mut volume_dev = FileDevice::new(volume_file, 0, volume_sectors as u64 * SECTOR as u64);
        change(&mut volume_dev);
        volume_dev.sync().unwrap();
        drop(volume_dev);
        let _ = Command::new("udevadm").args(["trigger", "--action=change", &format!("/sys/block/{name}/{name}{part}")]).status();
        let _ = Command::new("udevadm").arg("settle").status();

        let port = sysfs().join(format!("devices/usb9/9-{name}"));
        fs::create_dir_all(port.join(format!("9-{name}:1.0/host0/block"))).unwrap();
        for (k, v) in [("idVendor", "05ac"), ("idProduct", "1203"), ("product", "iPod"), ("serial", name.as_str())] {
            fs::write(port.join(k), format!("{v}\n")).unwrap();
        }
        let _ = fs::remove_file(port.join(format!("9-{name}:1.0/host0/block/{name}")));
        symlink(format!("/sys/block/{name}"), port.join(format!("9-{name}:1.0/host0/block/{name}"))).unwrap();
        fs::create_dir_all(sysfs().join("block")).unwrap();
        let _ = fs::remove_file(sysfs().join("block").join(&name));
        symlink(format!("../devices/usb9/9-{name}/9-{name}:1.0/host0/block/{name}"), sysfs().join("block").join(&name)).unwrap();

        let ipod = LoopIpod { name, dir, area_lba, part };
        platform::mount_disk(&ipod.name).unwrap();
        let volume = ipod.volume().expect("the volume mounted");
        // Linux mounts a journaled volume read-only, so it gets no SysInfo.
        if format != (Format::Mac { journaled: true }) {
            fs::create_dir_all(volume.join("iPod_Control/Device")).unwrap();
            fs::write(volume.join("iPod_Control/Device/SysInfo"), "visibleBuildID: 0x03118000 (3.1.1)\n").unwrap();
        }
        ipod
    }

    fn volume(&self) -> Option<PathBuf> {
        platform::mount_point(&self.name)
    }

    /// The firmware area as the disk holds it.
    fn area(&self) -> Vec<u8> {
        let file = fs::File::open(format!("/dev/{}", self.name)).unwrap();
        let mut dev = FileDevice::new(file, self.area_lba * SECTOR as u64, synthetic::stock().len() as u64);
        let mut area = vec![0u8; synthetic::stock().len()];
        dev.read_at(0, &mut area).unwrap();
        area
    }

    /// Unmounts the music volume and checks it with `fsck.hfsplus`, which must find nothing to repair.
    fn check_hfs(&self) {
        run("umount", &[&format!("/dev/{}{}", self.name, self.part)]);
        run("fsck.hfsplus", &["-f", "-n", &format!("/dev/{}{}", self.name, self.part)]);
    }

    /// Unplugs it, as far as the stand-in sysfs goes.
    fn unplug(&self) {
        let _ = fs::remove_file(sysfs().join("block").join(&self.name));
    }
}

impl Drop for LoopIpod {
    fn drop(&mut self) {
        let _ = Command::new("umount").arg(format!("/dev/{}{}", self.name, self.part)).output();
        let _ = Command::new("losetup").args(["-d", &format!("/dev/{}", self.name)]).status();
        self.unplug();
    }
}

/// The platform's disk, checking that the music volume is unmounted while the firmware area is open, and able to
/// pull the cable after some writes.
struct Watched {
    disk: HostDisk,
    name: String,
    pulled_after: Option<usize>,
}

impl Disk for Watched {
    fn name(&self) -> String {
        self.disk.name()
    }
    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        let (dev, sector0) = self.disk.open_firmware()?;
        assert_eq!(platform::mount_point(&self.name), None, "the volume is unmounted before the firmware area is written");
        Ok(match self.pulled_after {
            Some(writes) => (Box::new(Pulled { dev, writes }), sector0),
            None => (dev, sector0),
        })
    }
    fn volume(&mut self) -> Result<PathBuf, String> {
        self.disk.volume()
    }
}

fn watched(ipod: &LoopIpod) -> Watched {
    Watched { disk: HostDisk::new(&ipod.name, model()), name: ipod.name.clone(), pulled_after: None }
}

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

fn request<'a>(rel: &'a Release, stock: &'a [u8], extensions: &'a [String], osos_on_player: Option<&'a str>) -> Request<'a> {
    Request { player: PLAYER, stock, release: rel, extensions, update: &[], remove_rockbox: false, osos_on_player }
}

#[test]
fn recognises_the_loop_ipod_and_forgets_it_when_unplugged() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach("recognise");
    let mut watcher = Watcher::new(Host, vec![model()], ipod.dir.join("state"));
    let mut reports: Vec<Option<Report>> = Vec::new();
    watcher.poll(&mut |r| reports.push(r));
    let r = reports.last().cloned().flatten().expect("a report");
    assert_eq!((r.refusal, r.reading), (None, false));
    assert_eq!(
        (r.player.name.as_str(), r.player.software.as_str(), r.player.model.as_str(), r.player.capacity.as_str()),
        ("KIMS IPOD", "3.1.1", "iPod 4th generation (mono)", "0.1 GB")
    );
    assert_eq!((r.player.rainbos, r.player.rockbox), (None, false));

    ipod.unplug();
    reports.clear();
    watcher.poll(&mut |r| reports.push(r));
    assert_eq!(reports, [None]);
}

#[test]
fn installs_updates_and_restores_unmounting_around_each_write() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach("install");
    let (stock, state, rel) = (synthetic::stock(), ipod.dir.join("state"), release(&ipod.dir));
    let chosen = vec!["album-artists".to_string()];

    let done = install::run(&mut watched(&ipod), &model(), &state, &request(&rel, &stock, &chosen, None), &mut |_| {}).unwrap();
    let installed = ipod.area();
    assert_ne!(installed, stock);
    let volume = ipod.volume().expect("the volume is mounted again after the write");
    assert_eq!(volume::version(&volume).as_deref(), Some("0.2"));
    assert!(volume.join("RainbOS/ext/album-artists.rbx").is_file());

    // An update whose core is already there leaves the firmware area alone and only touches the volume.
    let mut update = watched(&ipod);
    update.pulled_after = Some(0);
    let again = install::run(&mut update, &model(), &state, &request(&rel, &stock, &[], Some(&done.osos_sha256)), &mut |_| {}).unwrap();
    assert_eq!(again.backup, None);
    assert_eq!(ipod.area(), installed);
    assert!(!ipod.volume().unwrap().join("RainbOS/ext/album-artists.rbx").exists());

    let backup = done.backup.unwrap();
    let name = backup.file_name().unwrap().to_str().unwrap();
    let restored = recover::put_back(&mut watched(&ipod), &model(), &state, PLAYER, name, true, &mut |_| {}).unwrap();
    assert_eq!(restored.remove_problem, None);
    assert_eq!(ipod.area(), stock);
    assert!(!ipod.volume().expect("the volume is mounted again after the restore").join("RainbOS").exists());
}

#[test]
fn an_install_stopped_part_way_mounts_the_volume_again_and_is_recovered() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach("interrupted");
    let (stock, state, rel) = (synthetic::stock(), ipod.dir.join("state"), release(&ipod.dir));

    let mut disk = watched(&ipod);
    disk.pulled_after = Some(1);
    let err = install::run(&mut disk, &model(), &state, &request(&rel, &stock, &[], None), &mut |_| {}).unwrap_err();
    assert!(err.starts_with("Writing stopped part way"), "{err}");
    drop(disk);
    assert_ne!(ipod.area(), stock);
    assert!(ipod.volume().is_some(), "the volume is mounted again after the failed write");

    let done = recover::run(&mut watched(&ipod), &model(), &state, PLAYER, &mut |_| {}).unwrap();
    assert_eq!(done.tidy_problem, None);
    assert_eq!(ipod.area(), stock);
    assert!(recover::unfinished(&state, PLAYER).is_none());
    assert!(ipod.volume().is_some());
}

fn cli(ipod: &LoopIpod, args: &[&str], as_nobody: bool) -> (bool, String) {
    let bin = env!("CARGO_BIN_EXE_rainbow-installer");
    let mut cmd = if as_nobody {
        let mut c = Command::new("setpriv");
        c.args(["--reuid=65534", "--regid=65534", "--clear-groups", bin]);
        c
    } else {
        Command::new(bin)
    };
    let o = cmd.args(args).env("RAINBOW_INSTALLER_STATE", ipod.dir.join("cli-state")).output().unwrap();
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}

#[test]
fn the_command_line_writes_and_restores_the_loop_ipod_and_stops_when_access_is_declined() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach("cli");
    let stock = synthetic::stock();
    let path = |n: &str| ipod.dir.join(n).to_str().unwrap().to_string();
    let disk = format!("/dev/{}", ipod.name);
    let mut osos = stock[0x4600..0x5600].to_vec();
    osos[0x40] ^= 0xff;
    let layout = firmware_format::Layout { moved_aupd_offset: 0x6400, max_osos_len: 0x2000 };
    let intended = firmware_format::assemble(&stock, &stock, &osos, &layout).unwrap();
    fs::write(path("image.bin"), &intended).unwrap();

    let (ok, out) = cli(&ipod, &["identify", "--disk", &ipod.name], true);
    assert!(!ok && out.contains("Linux didn't give read access") && out.contains("sudo"), "{out}");

    let (ok, out) = cli(&ipod, &["backup", "--disk", &disk, "--out", &path("backup.bin")], false);
    assert!(ok, "{out}");
    let (ok, out) = cli(&ipod, &["write", "--disk", &disk, "--image", &path("image.bin"), "--backup", &path("backup.bin")], true);
    assert!(!ok && out.contains("Linux didn't"), "{out}");
    assert_eq!(ipod.area(), stock);
    assert!(ipod.volume().is_some());

    let (ok, out) = cli(&ipod, &["write", "--disk", &disk, "--image", &path("image.bin"), "--backup", &path("backup.bin")], false);
    assert!(ok, "{out}");
    assert_eq!(ipod.area(), intended);
    assert!(ipod.volume().is_some(), "the volume is mounted again after the write");

    let (ok, out) = cli(&ipod, &["restore", "--disk", &ipod.name, "--backup", &path("backup.bin")], false);
    assert!(ok, "{out}");
    assert_eq!(ipod.area(), stock);
    assert!(ipod.volume().is_some(), "the volume is mounted again after the restore");
}

/// The volume header's attributes, and its cleanly-unmounted bit.
const ATTRIBUTES: u64 = 1024 + 4;
const UNMOUNTED: u32 = 1 << 8;

fn be32_at(dev: &mut FileDevice, at: u64) -> u32 {
    let mut b = [0u8; 4];
    dev.read_at(at, &mut b).unwrap();
    u32::from_be_bytes(b)
}

/// The journal info block's need-init flag. `mkfs.hfsplus -J`, like Apple's `newfs_hfs`, sets it and leaves the
/// journal zeroed for the first journaling mount to write a header, so its journal counts as empty.
const JOURNAL_NEEDS_INIT: u32 = 4;
const JOURNAL_MAGIC: u32 = 0x4a4e_4c78;

/// Where a volume's journal info block and journal sit, in bytes from the start of the volume.
fn journal_places(dev: &mut FileDevice) -> (u64, u64) {
    let block = be32_at(dev, 1024 + 40) as u64;
    let info = be32_at(dev, 1024 + 12) as u64 * block;
    let mut offset = [0u8; 8];
    dev.read_at(info + 36, &mut offset).unwrap();
    (info, u64::from_be_bytes(offset))
}

/// Makes the journal of a volume `mkfs.hfsplus -J` made hold a transaction, as a Mac leaves it when pulled out
/// mid-write.
fn fill_journal(dev: &mut FileDevice) {
    write_journal(dev, 1024);
}

/// Makes it an initialised, empty journal, as a Mac leaves it after a clean eject.
fn empty_journal(dev: &mut FileDevice) {
    write_journal(dev, 512);
}

/// Clears the journal info block's need-init flag and writes a little-endian journal header, as an Intel or Apple
/// silicon Mac writes it, starting at 512 and ending at `end`.
fn write_journal(dev: &mut FileDevice, end: u64) {
    let (info, journal) = journal_places(dev);
    let flags = be32_at(dev, info) & !JOURNAL_NEEDS_INIT;
    dev.write_at(info, &flags.to_be_bytes()).unwrap();
    let mut size = [0u8; 8];
    dev.read_at(info + 44, &mut size).unwrap();
    let mut header = Vec::new();
    header.extend(JOURNAL_MAGIC.to_le_bytes());
    header.extend(0x1234_5678u32.to_le_bytes());
    header.extend(512u64.to_le_bytes());
    header.extend(end.to_le_bytes());
    header.extend(u64::from_be_bytes(size).to_le_bytes());
    header.extend(32u32.to_le_bytes());
    header.extend(0u32.to_le_bytes());
    header.extend(512u32.to_le_bytes());
    dev.write_at(journal, &header).unwrap();
}

/// What the test needs to know when a refusal isn't the expected one: the volume's attributes, its journal info
/// block's flags, its journal header's magic, start and end as stored, and its line in mountinfo.
fn volume_state(ipod: &LoopIpod) -> String {
    let node = format!("/dev/{}{}", ipod.name, ipod.part);
    let file = fs::File::open(&node).unwrap();
    let mut dev = FileDevice::new(file, 0, (DISK_BYTES / SECTOR as u64 - VOLUME_LBA) * SECTOR as u64);
    let attributes = be32_at(&mut dev, ATTRIBUTES);
    let (info, journal) = journal_places(&mut dev);
    let flags = be32_at(&mut dev, info);
    let mut header = [0u8; 24];
    dev.read_at(journal, &mut header).unwrap();
    let mounts = fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mounted: Vec<&str> = mounts.lines().filter(|l| l.contains(&format!(" {node} "))).collect();
    format!(
        "attributes {attributes:#x}, journal info flags {flags:#x}, journal at {journal:#x} magic {:02x?} start {:02x?} end {:02x?}, mountinfo {mounted:?}",
        &header[..4], &header[8..16], &header[16..24]
    )
}

fn report(ipod: &LoopIpod) -> Report {
    let mut watcher = Watcher::new(Host, vec![model()], ipod.dir.join("state"));
    let mut reports: Vec<Option<Report>> = Vec::new();
    watcher.poll(&mut |r| reports.push(r));
    reports.last().cloned().flatten().expect("a report")
}

#[test]
fn installs_updates_and_restores_on_a_mac_formatted_loop_ipod() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach_as("mac", Format::Mac { journaled: false }, |_| {});
    let r = report(&ipod);
    assert_eq!((r.refusal, r.player.name.as_str(), r.player.software.as_str()), (None, "KIMS IPOD", "3.1.1"));
    let (stock, state, rel) = (synthetic::stock(), ipod.dir.join("state"), release(&ipod.dir));
    let chosen = vec!["album-artists".to_string()];

    let done = install::run(&mut watched(&ipod), &model(), &state, &request(&rel, &stock, &chosen, None), &mut |_| {}).unwrap();
    let installed = ipod.area();
    assert_ne!(installed, stock);
    let volume = ipod.volume().expect("the volume is mounted again after the write");
    assert_eq!(volume::version(&volume).as_deref(), Some("0.2"));
    assert!(volume.join("RainbOS/ext/album-artists.rbx").is_file());
    assert!(volume.join("RainbOS/art").is_dir());

    let mut update = watched(&ipod);
    update.pulled_after = Some(0);
    let again = install::run(&mut update, &model(), &state, &request(&rel, &stock, &[], Some(&done.osos_sha256)), &mut |_| {}).unwrap();
    assert_eq!(again.backup, None);
    assert_eq!(ipod.area(), installed);
    assert!(!ipod.volume().unwrap().join("RainbOS/ext/album-artists.rbx").exists());

    let backup = done.backup.unwrap();
    let name = backup.file_name().unwrap().to_str().unwrap();
    let restored = recover::put_back(&mut watched(&ipod), &model(), &state, PLAYER, name, true, &mut |_| {}).unwrap();
    assert_eq!(restored.remove_problem, None);
    assert_eq!(ipod.area(), stock);
    assert!(!ipod.volume().expect("the volume is mounted again after the restore").join("RainbOS").exists());
    ipod.check_hfs();
}

#[test]
fn installs_on_a_journaled_mac_formatted_loop_ipod_by_forcing_its_empty_journal() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach_as("mac-journaled", Format::Mac { journaled: true }, |_| {});
    let mounted = ipod.volume().expect("the volume mounted");
    assert!(fs::write(mounted.join("probe"), b"x").is_err(), "Linux mounts a journaled volume read-only");
    assert_eq!(report(&ipod).refusal, None);
    let (stock, state, rel) = (synthetic::stock(), ipod.dir.join("state"), release(&ipod.dir));
    let chosen = vec!["album-artists".to_string()];

    // An update that leaves the firmware alone mounts the volume with force too.
    let done = install::run(&mut watched(&ipod), &model(), &state, &request(&rel, &stock, &chosen, None), &mut |_| {}).unwrap();
    assert_ne!(ipod.area(), stock);
    let volume = ipod.volume().unwrap();
    assert!(volume.join("RainbOS/ext/album-artists.rbx").is_file());
    ipod.check_hfs();
    platform::mount_disk(&ipod.name).unwrap();
    let again = install::run(&mut watched(&ipod), &model(), &state, &request(&rel, &stock, &[], Some(&done.osos_sha256)), &mut |_| {}).unwrap();
    assert_eq!(again.backup, None);
    assert!(!ipod.volume().unwrap().join("RainbOS/ext/album-artists.rbx").exists());
    ipod.check_hfs();
}

#[test]
fn forces_an_initialised_empty_journal() {
    let Some(_lock) = start() else { return };
    let ipod = LoopIpod::attach_as("mac-empty-journal", Format::Mac { journaled: true }, empty_journal);
    let r = report(&ipod);
    assert_eq!(r.refusal, None, "{}", volume_state(&ipod));
    let volume = HostDisk::new(&ipod.name, model()).volume().unwrap_or_else(|e| panic!("{e}; {}", volume_state(&ipod)));
    fs::write(volume.join("probe"), b"x").expect("the forced mount is read-write");
    fs::remove_file(volume.join("probe")).unwrap();
}

#[test]
fn refuses_a_journaled_volume_it_cant_force_and_writes_nothing() {
    let Some(_lock) = start() else { return };
    let cases: [(&str, fn(&mut FileDevice), &str); 2] = [
        ("mac-dirty-journal", fill_journal, "journal holds changes"),
        ("mac-unclean", |dev| {
            let attributes = be32_at(dev, ATTRIBUTES) & !UNMOUNTED;
            dev.write_at(ATTRIBUTES, &attributes.to_be_bytes()).unwrap();
        }, "wasn't ejected cleanly"),
    ];
    for (tag, change, why) in cases {
        let ipod = LoopIpod::attach_as(tag, Format::Mac { journaled: true }, change);
        let r = report(&ipod);
        assert!(matches!(&r.refusal, Some(installer_core::recognise::Refusal::UnexpectedLayout { detail })
            if detail.contains("Linux would mount its music volume read-only") && detail.contains(why)),
            "{tag}: {r:?}; {}", volume_state(&ipod));
        let e = HostDisk::new(&ipod.name, model()).volume().unwrap_err();
        assert!(e.contains("read-only") && e.contains(why), "{tag}: {e}; {}", volume_state(&ipod));
        assert_eq!(ipod.area(), synthetic::stock());
    }
}
