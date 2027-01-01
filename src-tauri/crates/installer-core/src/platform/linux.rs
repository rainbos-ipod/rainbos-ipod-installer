//! Linux behind `watch::Computer` and `install::Disk`: attached iPods and their disks from sysfs, mounted volumes
//! from `/proc/self/mountinfo`, the player's name and version from its mounted volume, and udisks over the system
//! bus to unmount and mount its volumes and to open a disk the person can't open themselves, which asks them for
//! permission through polkit. Opening tries the disk directly first, so root, or someone in the `disk` group, is
//! never asked. The reading is in `sysfs`, apart from the system, so it is tested on every system.
//!
//! A Mac-formatted player's HFS+ music volume is written where Linux mounts it read-write. `hfsplus` mounts a
//! journaled volume read-only; the installer mounts it again with udisks' `force` option when its journal is empty,
//! and otherwise says why it can't write it. `hfs_volume` judges the volume, and explains why forcing is safe then.
//!
//! `RAINBOW_INSTALLER_SYSFS` names a tree to read in place of `/sys`, so a test can stand a loop device in for an
//! iPod on a USB port. It is believed only about loop devices, as the real `/sys` names them, so it can't make a
//! real disk pass for an iPod.

use super::sysfs::{
    self, identity_under, ipods_under, label_from_link, mount_entry, mount_of, mounts_in, partitions_under, size_under, Mount,
};
use crate::hfs_volume::{self, LinuxMount};
use crate::install::Disk;
use crate::model::Model;
use crate::recognise::{disk_layout, firmware_partition, ipod_name, software_version, supported, Refusal, Scheme, VOLUME_HEADER};
use crate::usb::Identity;
use crate::volume;
use crate::watch::{Computer, Described, UsbDisk};
use injector::disk;
use injector::{BlockDevice, FileDevice, SECTOR};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct Linux;

const SYS: &str = "/sys";

/// The tree standing in for sysfs, when one is named.
fn stand_in() -> Option<PathBuf> {
    std::env::var_os("RAINBOW_INSTALLER_SYSFS").map(PathBuf::from)
}

/// Whether the whole disk `name` is a loop device, by its major number, 7, in the real sysfs.
fn is_loop(name: &str) -> bool {
    !name.is_empty()
        && !name.contains('/')
        && !name.starts_with('.')
        && fs::read_to_string(format!("{SYS}/block/{name}/dev")).is_ok_and(|d| d.trim().split(':').next() == Some("7"))
}

/// The sysfs to read about the disk `name`: the stand-in for a loop device when one is named, otherwise the real one.
fn sys(name: &str) -> PathBuf {
    match stand_in() {
        Some(tree) if is_loop(name) => tree,
        _ => PathBuf::from(SYS),
    }
}

fn mounts() -> Vec<Mount> {
    fs::read_to_string("/proc/self/mountinfo").map(|t| mounts_in(&t)).unwrap_or_default()
}

/// The devices that may hold the disk's volumes: its partitions, or the disk itself when it has none.
fn volumes(name: &str) -> Vec<String> {
    let parts = partitions_under(&sys(name), name);
    if parts.is_empty() {
        vec![name.to_string()]
    } else {
        parts
    }
}

/// The label of the volume on `/dev/<name>`, from the links udev keeps in `/dev/disk/by-label`.
fn label(name: &str) -> Option<String> {
    fs::read_dir("/dev/disk/by-label").ok()?.filter_map(Result::ok).find_map(|e| {
        let target = fs::read_link(e.path()).ok()?;
        (target.file_name()? == name).then(|| label_from_link(&e.file_name().to_string_lossy()))
    })
}

/// The USB device that the whole disk `name`, such as `sdb`, sits under, or `None` if it is not a USB disk.
pub fn identity(name: &str) -> Result<Option<Identity>, String> {
    Ok(identity_under(&sys(name), name))
}

/// Where the disk `name`'s music volume is mounted, if it is.
pub fn mount_point(name: &str) -> Option<PathBuf> {
    let m = mounts();
    volumes(name).iter().find_map(|v| mount_of(&m, v))
}

/// Mounts every volume of the disk `name` that isn't mounted, through udisks. A partition with no filesystem, such
/// as the firmware area's, can't be mounted, so this succeeds when at least one volume is mounted afterwards. After
/// a write udev rereads the disk's partition table, and its partitions go and come back, so a mount that fails is
/// tried again for a while, unless the person declined it or udisks isn't there.
pub fn mount_disk(name: &str) -> Result<(), String> {
    let step = Duration::from_millis(250);
    let mut waited = Duration::ZERO;
    loop {
        match mount_once(name) {
            Ok(()) => return Ok(()),
            Err((why, hopeless)) if hopeless || waited >= MOUNT_WAIT => return Err(why),
            Err(_) => {}
        }
        std::thread::sleep(step);
        waited += step;
    }
}

fn mount_once(name: &str) -> Result<(), (String, bool)> {
    let m = mounts();
    let (mut mounted, mut last) = (false, None);
    for v in volumes(name) {
        if mount_of(&m, &v).is_some() {
            mounted = true;
            continue;
        }
        match udisks::mount(&v) {
            Ok(()) => mounted = true,
            Err(e) => {
                let hopeless = matches!(e, udisks::Failure::Declined | udisks::Failure::Unreachable(_));
                last = Some((hopeless, e.say(&v, "mount")));
            }
        }
    }
    match last {
        Some((hopeless, why)) if !mounted => Err((why, hopeless)),
        None if !mounted => Err((format!("{name} has no volume to mount"), false)),
        _ => Ok(()),
    }
}

/// Unmounts every mounted volume of the disk `name`, through udisks, or with `umount` when udisks isn't running and
/// this runs as root.
fn unmount_disk(name: &str) -> Result<(), String> {
    let m = mounts();
    for v in volumes(name) {
        if mount_of(&m, &v).is_none() {
            continue;
        }
        match udisks::unmount(&v) {
            Ok(()) => {}
            Err(udisks::Failure::Unreachable(_)) => {
                let out = Command::new("umount").arg(format!("/dev/{v}")).output().map_err(|e| format!("umount: {e}"))?;
                if !out.status.success() {
                    return Err(format!("umount /dev/{v}: {}", String::from_utf8_lossy(&out.stderr).trim()));
                }
            }
            Err(e) => return Err(e.say(&v, "unmount")),
        }
    }
    Ok(())
}

/// Opens `/dev/<name>`, read-only or for reading and writing: directly when the person may, otherwise through
/// udisks, which asks them for permission.
fn open_device(name: &str, write: bool) -> Result<File, String> {
    let path = format!("/dev/{name}");
    match OpenOptions::new().read(true).write(write).open(&path) {
        Ok(f) => Ok(f),
        Err(e) if e.kind() == io::ErrorKind::PermissionDenied => {
            udisks::open(name, write).map_err(|e| e.say(name, if write { "write" } else { "read" }))
        }
        Err(e) => Err(format!("{path}: {e}")),
    }
}

impl Computer for Linux {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        let mut found = ipods_under(Path::new(SYS));
        if let Some(tree) = stand_in() {
            let loops: Vec<UsbDisk> =
                ipods_under(&tree).into_iter().filter(|d| is_loop(&d.bsd) && !found.contains(d)).collect();
            found.extend(loops);
        }
        Ok(found)
    }

    fn describe(&self, disk: &UsbDisk) -> Described {
        let Some(size) = size_under(&sys(&disk.bsd), &disk.bsd) else { return Described::default() };
        let m = mounts();
        let vols = volumes(&disk.bsd);
        let mounted = vols.iter().find_map(|v| Some((v, mount_of(&m, v)?)));
        let mount = mounted.as_ref().map(|(_, p)| p.as_path());
        let read = |p: &str| mount.and_then(|m| fs::read(m.join(p)).ok());
        let volume_name = || match &mounted {
            Some((v, _)) => label(v),
            None => vols.iter().find_map(|v| label(v)),
        };
        Described {
            size,
            name: read("iPod_Control/iTunes/iTunesDB").and_then(|db| ipod_name(&db)).or_else(volume_name),
            software: read("iPod_Control/Device/SysInfo").and_then(|s| software_version(&String::from_utf8_lossy(&s))),
            rainbos: mount.and_then(volume::version),
        }
    }

    fn open(&self, disk: &UsbDisk, size: u64) -> Result<Box<dyn BlockDevice>, String> {
        let file = open_device(&disk.bsd, false)?;
        Ok(Box::new(FileDevice::new(file, 0, size)))
    }

    fn mounted_read_write(&self, disk: &UsbDisk) -> bool {
        let m = mounts();
        volumes(&disk.bsd).iter().any(|v| mount_entry(&m, v).is_some_and(|e| !e.read_only))
    }
}

/// Opens the firmware area of the whole disk `name`, such as `sdb`, and returns it with the start of the disk, its
/// partition table. The area is the model entry's MBR entry or the Apple_MDFW partition, as
/// `recognise::firmware_partition` finds it, and nothing outside it can be reached through the device returned. For
/// writing, the disk's volumes are unmounted first, so nothing has them open while the disk is written, and mounted
/// again if the open fails.
pub fn open_firmware(name: &str, model: &Model, write: bool) -> Result<(FileDevice, Vec<u8>), String> {
    let path = format!("/dev/{name}");
    if write {
        // A volume that did unmount before another refused goes back.
        if let Err(e) = unmount_disk(name) {
            let _ = mount_disk(name);
            return Err(e);
        }
    }
    let opened = (|| {
        let file = open_device(name, write)?;
        let head = disk::read_head(&file).map_err(|e| format!("{path}: {e}"))?;
        let p = firmware_partition(&head, model, write).map_err(|e| format!("{path}: {e}"))?;
        let dev = disk::open_partition(file, &p, model.sector_size).map_err(|e| format!("{path}: {e}"))?;
        Ok((dev, head))
    })();
    if opened.is_err() && write {
        let _ = mount_disk(name);
    }
    opened
}

/// A player in disk mode, as an install opens it: the firmware area for writing, then the data volume.
pub struct LinuxDisk {
    name: String,
    model: Model,
    unmounted: bool,
}

/// How long mounting the data volume again after a write keeps trying.
const MOUNT_WAIT: Duration = Duration::from_secs(20);

impl LinuxDisk {
    pub fn new(name: &str, model: Model) -> LinuxDisk {
        LinuxDisk { name: name.to_string(), model, unmounted: false }
    }
}

impl Disk for LinuxDisk {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        // The disk was named when the player arrived; make sure it is still that model before writing.
        if !identity(&self.name)?.is_some_and(|id| supported(&id, &self.model)) {
            return Err(format!("{} is no longer the {}", self.name, self.model.name));
        }
        let (dev, head) = open_firmware(&self.name, &self.model, true)?;
        self.unmounted = true;
        Ok((Box::new(dev), Some(head)))
    }

    fn volume(&mut self) -> Result<PathBuf, String> {
        mount_disk(&self.name)?;
        self.unmounted = false;
        writable(&self.name, &self.model)
    }

    fn eject(&mut self) -> Result<(), String> {
        // Retry unmounting briefly while a desktop indexer or file manager finishes reading.
        let mut last_err = None;
        for attempt in 0..5 {
            match unmount_disk(&self.name) {
                Ok(()) => {
                    last_err = None;
                    break;
                }
                Err(e) => {
                    last_err = Some(e);
                    if attempt < 4 {
                        std::thread::sleep(Duration::from_secs(2));
                    }
                }
            }
        }
        if let Some(e) = last_err {
            let _ = mount_disk(&self.name);
            self.unmounted = false;
            return Err(format!(
                "Linux couldn't unmount your iPod ({e}). It is still mounted; close any files open on it and try again, \
                 or eject it in your file manager before unplugging."
            ));
        }
        if let Err(e) = udisks::eject(&self.name) {
            if !matches!(e, udisks::Failure::Unreachable(_) | udisks::Failure::AsAsked) {
                let _ = mount_disk(&self.name);
                self.unmounted = false;
                return Err(format!(
                    "Linux couldn't eject your iPod ({}). It is still mounted; try again, \
                     or eject it in your file manager before unplugging.",
                    e.say(&self.name, "eject")
                ));
            }
        }
        self.unmounted = false;
        Ok(())
    }
}

/// Where the disk `name`'s music volume is mounted read-write. A read-only HFS+ mount that `hfs_volume` says may be
/// forced, a journaled volume with an empty journal, is unmounted and mounted again with `force`; any other read-only
/// mount is refused with the reason, before anything is written to it.
fn writable(name: &str, model: &Model) -> Result<PathBuf, String> {
    let m = mounts();
    let Some((device, mount)) = volumes(name).into_iter().find_map(|v| Some((v.clone(), mount_entry(&m, &v)?.clone()))) else {
        return Err(format!("{name} mounted no volume"));
    };
    if !mount.read_only {
        return Ok(mount.point);
    }
    let read_only = "Linux mounted your iPod's music volume read-only";
    if mount.kind != "hfsplus" {
        return Err(format!("{read_only}; unplug it and plug it in again"));
    }
    let path = format!("/dev/{name}");
    let file = open_device(name, false)?;
    let head = disk::read_head(&file).map_err(|e| format!("{path}: {e}"))?;
    let layout = disk_layout(&head, model).map_err(|r| match r {
        Refusal::UnexpectedLayout { detail } | Refusal::Unreadable { detail } => format!("{path}: {detail}"),
        other => format!("{path}: {other:?}"),
    })?;
    if layout.scheme != Scheme::Apple {
        return Err(format!("{read_only}; unplug it and plug it in again"));
    }
    let start = layout.data.start_lba as u64 * SECTOR as u64;
    let mut read = |at: u64, buf: &mut [u8]| injector::read_exact_at(&file, buf, start + at);
    let mut header = vec![0u8; SECTOR];
    read(VOLUME_HEADER, &mut header).map_err(|e| format!("{path}: {e}"))?;
    match hfs_volume::linux_mount(&header, &mut read) {
        Err(why) => Err(format!("{read_only}: {why}")),
        Ok(LinuxMount::AsItIs) => Err(format!("{read_only}, though it is neither journaled nor locked; unplug it and plug it in again")),
        Ok(LinuxMount::Force) => {
            udisks::unmount(&device).map_err(|e| e.say(&device, "unmount"))?;
            if let Err(e) = udisks::mount_with(&device, "force") {
                let _ = mount_disk(name);
                return Err(e.say(&device, "mount"));
            }
            match mount_entry(&mounts(), &device) {
                Some(m) if !m.read_only => Ok(m.point.clone()),
                Some(_) => Err(format!("{read_only}, even when asked to write its journaled volume")),
                None => Err(format!("{name} mounted no volume")),
            }
        }
    }
}

impl Drop for LinuxDisk {
    /// An install that stopped after unmounting leaves the music volume as it found it.
    fn drop(&mut self) {
        if self.unmounted {
            let _ = mount_disk(&self.name);
        }
    }
}

/// udisks, the system's disk service, over the system bus. Each call that needs permission asks polkit, which
/// asks the person when they aren't allowed outright.
mod udisks {
    use super::sysfs::udisks_path;
    use std::collections::HashMap;
    use std::fs::File;
    use zbus::blocking::Connection;
    use zbus::zvariant::{DynamicType, OwnedFd, Value};

    const SERVICE: &str = "org.freedesktop.UDisks2";
    const BLOCK: &str = "org.freedesktop.UDisks2.Block";
    const DRIVE: &str = "org.freedesktop.UDisks2.Drive";
    const FILESYSTEM: &str = "org.freedesktop.UDisks2.Filesystem";
    const PROPERTIES: &str = "org.freedesktop.DBus.Properties";

    pub enum Failure {
        /// The person declined, or polkit had no way to ask them.
        Declined,
        /// The system bus or udisks isn't there.
        Unreachable(String),
        /// The volume was mounted, or unmounted, already.
        AsAsked,
        Other(String),
    }

    impl Failure {
        /// What failed, for a message: `what` is the access asked for, such as `read`, or the step, such as
        /// `mount`.
        pub fn say(self, device: &str, what: &str) -> String {
            match (self, what) {
                (Failure::Declined, "read" | "write") => format!("Linux didn't give {what} access"),
                (Failure::Declined, _) => format!("Linux didn't allow the {what} of /dev/{device}"),
                (Failure::Unreachable(why), _) => {
                    format!("udisks, which asks Linux for access to /dev/{device}, isn't running ({why})")
                }
                (Failure::Other(why), _) => format!("udisks couldn't {what} /dev/{device}: {why}"),
                (Failure::AsAsked, _) => format!("/dev/{device} needed no {what}"),
            }
        }
    }

    fn failure(e: zbus::Error) -> Failure {
        match &e {
            zbus::Error::MethodError(name, description, _) => {
                let name = name.as_str();
                if name.starts_with("org.freedesktop.UDisks2.Error.NotAuthorized") {
                    Failure::Declined
                } else if name == "org.freedesktop.UDisks2.Error.AlreadyMounted" || name == "org.freedesktop.UDisks2.Error.NotMounted" {
                    Failure::AsAsked
                } else if name == "org.freedesktop.DBus.Error.ServiceUnknown" || name == "org.freedesktop.DBus.Error.NameHasNoOwner" {
                    Failure::Unreachable(description.clone().unwrap_or_else(|| name.to_string()))
                } else {
                    Failure::Other(description.clone().unwrap_or_else(|| name.to_string()))
                }
            }
            _ => Failure::Other(e.to_string()),
        }
    }

    fn call<B: serde::Serialize + DynamicType>(device: &str, interface: &str, method: &str, body: &B) -> Result<zbus::Message, Failure> {
        let bus = Connection::system().map_err(|e| Failure::Unreachable(e.to_string()))?;
        bus.call_method(Some(SERVICE), udisks_path(device).as_str(), Some(interface), method, body).map_err(failure)
    }

    fn no_options() -> HashMap<&'static str, Value<'static>> {
        HashMap::new()
    }

    /// Opens `/dev/<device>` through udisks, which passes back an open descriptor.
    pub fn open(device: &str, write: bool) -> Result<File, Failure> {
        let reply = call(device, BLOCK, "OpenDevice", &(if write { "rw" } else { "r" }, no_options()))?;
        let fd: OwnedFd = reply.body().deserialize().map_err(|e| Failure::Other(e.to_string()))?;
        Ok(File::from(std::os::fd::OwnedFd::from(fd)))
    }

    pub fn mount(device: &str) -> Result<(), Failure> {
        match call(device, FILESYSTEM, "Mount", &(no_options(),)) {
            Err(Failure::AsAsked) => Ok(()),
            r => r.map(drop),
        }
    }

    /// Mounts `/dev/<device>` with mount `options` beside udisks' defaults, such as `force`, which udisks allows
    /// for `hfsplus`.
    pub fn mount_with(device: &str, options: &str) -> Result<(), Failure> {
        let mut asked: HashMap<&str, Value> = HashMap::new();
        asked.insert("options", Value::from(options));
        call(device, FILESYSTEM, "Mount", &(asked,)).map(drop)
    }

    pub fn unmount(device: &str) -> Result<(), Failure> {
        match call(device, FILESYSTEM, "Unmount", &(no_options(),)) {
            Err(Failure::AsAsked) => Ok(()),
            r => r.map(drop),
        }
    }

    /// Asks udisks to eject the drive that backs `/dev/<device>`, if it has one (loop devices have Drive="/").
    pub fn eject(device: &str) -> Result<(), Failure> {
        let bus = Connection::system().map_err(|e| Failure::Unreachable(e.to_string()))?;
        let reply = bus
            .call_method(Some(SERVICE), udisks_path(device).as_str(), Some(PROPERTIES), "Get", &(BLOCK, "Drive"))
            .map_err(failure)?;
        let drive: zbus::zvariant::OwnedValue = reply.body().deserialize().map_err(|e| Failure::Other(e.to_string()))?;
        let Ok(path) = zbus::zvariant::OwnedObjectPath::try_from(drive) else {
            return Ok(());
        };
        if path.as_str() == "/" {
            return Ok(());
        }
        match bus.call_method(Some(SERVICE), path.as_str(), Some(DRIVE), "Eject", &(no_options(),)).map_err(failure) {
            Err(Failure::AsAsked) => Ok(()),
            r => r.map(drop),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_was_declined() {
        let declined = |what| udisks::Failure::Declined.say("sdb", what);
        assert_eq!(declined("read"), "Linux didn't give read access");
        assert_eq!(declined("write"), "Linux didn't give write access");
        assert_eq!(declined("unmount"), "Linux didn't allow the unmount of /dev/sdb");
    }

    #[test]
    fn a_stand_in_sysfs_vouches_for_no_disk_but_a_loop_device() {
        let tree = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-linux-stand-in");
        let _ = fs::remove_dir_all(&tree);
        let usb = tree.join("devices/usb9/9-1");
        fs::create_dir_all(usb.join("9-1:1.0/block/sdzz")).unwrap();
        fs::write(usb.join("9-1:1.0/block/sdzz/size"), "64\n").unwrap();
        for (k, v) in [("idVendor", "05ac"), ("idProduct", "1203"), ("product", "iPod")] {
            fs::write(usb.join(k), v).unwrap();
        }
        fs::create_dir_all(tree.join("block")).unwrap();
        std::os::unix::fs::symlink("../devices/usb9/9-1/9-1:1.0/block/sdzz", tree.join("block/sdzz")).unwrap();
        assert!(identity_under(&tree, "sdzz").is_some(), "the tree itself says sdzz is an iPod");

        std::env::set_var("RAINBOW_INSTALLER_SYSFS", &tree);
        let (id, found) = (identity("sdzz"), Linux.ipods());
        std::env::remove_var("RAINBOW_INSTALLER_SYSFS");
        assert_eq!(id, Ok(None));
        assert!(!found.unwrap().iter().any(|d| d.bsd == "sdzz"));
    }
}
