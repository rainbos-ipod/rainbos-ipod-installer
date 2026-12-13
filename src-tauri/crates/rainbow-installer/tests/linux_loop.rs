//! Linux's disk handling end to end against a loop device standing in for an iPod: a disk image holding a
//! firmware area and a FAT32 music volume, attached with `losetup`, and a tree standing in for sysfs that puts it
//! on a USB port as the 4G mono. It needs root, `losetup`, `mkfs.vfat`, `setpriv`, a running udisks and device
//! nodes for the partitions, as udev or devtmpfs makes them, and runs only when `RAINBOW_LOOP_TESTS` is set, since
//! it attaches loop devices. It opens no disk but its own.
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

/// A loop device holding a stock firmware area and a FAT32 volume labelled `KIMS IPOD`, placed on a USB port as
/// the 4G mono in the stand-in sysfs. Dropping it unmounts and detaches it.
struct LoopIpod {
    name: String,
    dir: PathBuf,
}

impl LoopIpod {
    fn attach(tag: &str) -> LoopIpod {
        let dir = tmp().join(tag);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let area = synthetic::stock();
        let area_sectors = (area.len() / SECTOR) as u32;
        let mut sector0 = vec![0u8; SECTOR];
        let volume_sectors = (DISK_BYTES / SECTOR as u64 - VOLUME_LBA) as u32;
        for (n, (kind, start, len)) in [(0u8, AREA_LBA as u32, area_sectors), (0x0b, VOLUME_LBA as u32, volume_sectors)].into_iter().enumerate() {
            let e = 0x1be + n * 16;
            sector0[e + 4] = kind;
            sector0[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
            sector0[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
        }
        sector0[510..512].copy_from_slice(&[0x55, 0xaa]);
        let image = dir.join("ipod.img");
        let f = fs::File::create(&image).unwrap();
        f.set_len(DISK_BYTES).unwrap();
        let mut dev = FileDevice::whole(f).unwrap();
        dev.write_at(0, &sector0).unwrap();
        dev.write_at(AREA_LBA * SECTOR as u64, &area).unwrap();
        drop(dev);

        let node = run("losetup", &["--find", "--partscan", "--show", image.to_str().unwrap()]);
        let name = node.trim_start_matches("/dev/").to_string();
        let _ = Command::new("udevadm").arg("settle").status();
        let volume_node = PathBuf::from(format!("/dev/{name}p2"));
        for _ in 0..100 {
            if volume_node.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        run("mkfs.vfat", &["-F", "32", "-n", "KIMS IPOD", &format!("/dev/{name}p2")]);
        let _ = Command::new("udevadm").args(["trigger", "--action=change", &format!("/sys/block/{name}/{name}p2")]).status();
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

        let ipod = LoopIpod { name, dir };
        platform::mount_disk(&ipod.name).unwrap();
        let volume = ipod.volume().expect("the volume mounted");
        fs::create_dir_all(volume.join("iPod_Control/Device")).unwrap();
        fs::write(volume.join("iPod_Control/Device/SysInfo"), "visibleBuildID: 0x03118000 (3.1.1)\n").unwrap();
        ipod
    }

    fn volume(&self) -> Option<PathBuf> {
        platform::mount_point(&self.name)
    }

    /// The firmware area as the disk holds it.
    fn area(&self) -> Vec<u8> {
        let file = fs::File::open(format!("/dev/{}", self.name)).unwrap();
        let mut dev = FileDevice::new(file, AREA_LBA * SECTOR as u64, synthetic::stock().len() as u64);
        let mut area = vec![0u8; synthetic::stock().len()];
        dev.read_at(0, &mut area).unwrap();
        area
    }

    /// Unplugs it, as far as the stand-in sysfs goes.
    fn unplug(&self) {
        let _ = fs::remove_file(sysfs().join("block").join(&self.name));
    }
}

impl Drop for LoopIpod {
    fn drop(&mut self) {
        let _ = Command::new("umount").arg(format!("/dev/{}p2", self.name)).output();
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
