//! The Mac behind `watch::Computer` and `install::Disk`: attached iPods from the I/O Registry (`ioreg`), what a
//! disk holds from `diskutil`, the player's name and version from its mounted volume, a read-only open through
//! `authopen`, and the firmware area opened for writing and the volume mounted again for an install. The parsing
//! is in `ioreg`, apart from running the tools, so it is tested on their output on every system.

use super::ioreg::{identity_in, ipods_in, volumes_in, Volume};
use crate::install::Disk;
use crate::model::Model;
use crate::recognise::{ipod_name, software_version, supported};
use crate::usb::Identity;
use crate::volume;
use crate::watch::{Computer, Described, UsbDisk};
use injector::disk::{self, authopen};
use injector::{BlockDevice, FileDevice};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub struct MacOs;

/// The USB devices in the I/O Registry, as `ioreg` lists them.
fn usb_devices() -> Result<Vec<u8>, String> {
    let out = Command::new("/usr/sbin/ioreg")
        .args(["-a", "-l", "-r", "-c", "IOUSBHostDevice"])
        .output()
        .map_err(|e| format!("ioreg: {e}"))?;
    Ok(out.stdout)
}

/// The USB device that `bsd`, such as `disk4`, sits under, or `None` if it is not a USB disk.
pub fn identity(bsd: &str) -> Result<Option<Identity>, String> {
    identity_in(&usb_devices()?, bsd)
}

/// Mounts every volume of the disk `bsd` again.
pub fn mount_disk(bsd: &str) -> Result<(), String> {
    disk::diskutil("mountDisk", bsd).map_err(|e| e.to_string())
}

impl Computer for MacOs {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        ipods_in(&usb_devices()?)
    }

    fn describe(&self, disk: &UsbDisk) -> Described {
        let Some((size, volumes)) = list(&disk.bsd) else { return Described::default() };
        let volume = volumes.iter().find(|v| v.mount.is_some()).or(volumes.first());
        let mount = volume.and_then(|v| v.mount.as_deref());
        let read = |p: &str| mount.and_then(|m| std::fs::read(m.join(p)).ok());
        Described {
            size,
            name: read("iPod_Control/iTunes/iTunesDB")
                .and_then(|db| ipod_name(&db))
                .or_else(|| volume.and_then(|v| v.name.clone())),
            software: read("iPod_Control/Device/SysInfo").and_then(|s| software_version(&String::from_utf8_lossy(&s))),
            rainbos: mount.and_then(volume::version),
        }
    }

    fn open(&self, disk: &UsbDisk, size: u64) -> Result<Box<dyn BlockDevice>, String> {
        let raw = format!("/dev/r{}", disk.bsd);
        let file = authopen(&raw, false).map_err(|e| match e.kind() {
            std::io::ErrorKind::PermissionDenied => "macOS didn't give read access".to_string(),
            _ => e.to_string(),
        })?;
        Ok(Box::new(FileDevice::new(file, 0, size)))
    }
}

/// Where the disk `bsd`'s music volume is mounted, if it is.
pub fn mount_point(bsd: &str) -> Option<PathBuf> {
    list(bsd).and_then(|(_, vs)| vs.into_iter().find_map(|v| v.mount))
}

/// The disk's size and volumes, from `diskutil list -plist`.
fn list(bsd: &str) -> Option<(u64, Vec<Volume>)> {
    let out = Command::new("/usr/sbin/diskutil").args(["list", "-plist", bsd]).output().ok()?;
    volumes_in(&out.stdout)
}

/// Opens the firmware area of the whole disk `bsd`, such as `disk4`, through `authopen`, which asks the person
/// for permission, and returns it with the disk's sector 0. The area is the model entry's MBR entry, and nothing
/// outside it can be reached through the device returned. For writing, the disk's volumes are unmounted first,
/// since macOS refuses to open a disk for writing while one is mounted, and mounted again if the open fails.
pub fn open_firmware(bsd: &str, model: &Model, write: bool) -> Result<(FileDevice, Vec<u8>), String> {
    let raw = format!("/dev/r{bsd}");
    if write {
        disk::diskutil("unmountDisk", bsd).map_err(|e| e.to_string())?;
    }
    let opened = (|| {
        let file = authopen(&raw, write).map_err(|e| e.to_string())?;
        let sector0 = disk::read_sector0(&file).map_err(|e| format!("{raw}: {e}"))?;
        let parts = disk::mbr_partitions(&sector0).ok_or_else(|| format!("{raw} has no master boot record"))?;
        let p = parts[model.firmware_partition];
        if p.kind != 0 || p.sectors == 0 {
            return Err(format!(
                "{raw} has no firmware partition in MBR entry {}, where the {} keeps it",
                model.firmware_partition, model.name
            ));
        }
        Ok((disk::partition_device(file, &p), sector0))
    })();
    if opened.is_err() && write {
        let _ = disk::diskutil("mountDisk", bsd);
    }
    opened
}

/// A player in disk mode, as an install opens it: the firmware area for writing, then the data volume.
pub struct MacDisk {
    bsd: String,
    model: Model,
    unmounted: bool,
}

/// How long an install waits for the data volume to mount again after the write.
const MOUNT_WAIT: Duration = Duration::from_secs(20);

impl MacDisk {
    pub fn new(bsd: &str, model: Model) -> MacDisk {
        MacDisk { bsd: bsd.to_string(), model, unmounted: false }
    }
}

impl Disk for MacDisk {
    fn name(&self) -> String {
        self.bsd.clone()
    }

    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        // The disk was named when the player arrived; make sure it is still that model before writing.
        if !identity(&self.bsd)?.is_some_and(|id| supported(&id, &self.model)) {
            return Err(format!("{} is no longer the {}", self.bsd, self.model.name));
        }
        let (dev, sector0) = open_firmware(&self.bsd, &self.model, true)?;
        self.unmounted = true;
        Ok((Box::new(dev), Some(sector0)))
    }

    fn volume(&mut self) -> Result<PathBuf, String> {
        disk::diskutil("mountDisk", &self.bsd).map_err(|e| e.to_string())?;
        self.unmounted = false;
        let step = Duration::from_millis(250);
        let mut waited = Duration::ZERO;
        loop {
            if let Some(m) = mount_point(&self.bsd) {
                return Ok(m);
            }
            if waited >= MOUNT_WAIT {
                return Err(format!("{} mounted no volume", self.bsd));
            }
            std::thread::sleep(step);
            waited += step;
        }
    }
}

impl Drop for MacDisk {
    /// An install that stopped after unmounting leaves the music volume as it found it.
    fn drop(&mut self) {
        if self.unmounted {
            let _ = disk::diskutil("mountDisk", &self.bsd);
        }
    }
}
