//! The real Mac behind `watch::Mac` and `install::Disk`: attached iPods from the I/O Registry (`ioreg`), what a
//! disk holds from `diskutil`, the player's name and version from its mounted volume, a read-only open through
//! `authopen`, and the firmware area opened for writing and the volume mounted again for an install. The parsing
//! is separate from running the tools, so it is tested on their output.

use crate::install::Disk;
use crate::model::Model;
use crate::recognise::{ipod_name, is_ipod, software_version, supported};
use crate::usb::{self, Identity};
use crate::volume;
use crate::watch::{Described, Mac, UsbDisk};
use injector::disk::{self, authopen};
use injector::{BlockDevice, FileDevice};
use plist::Value;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub struct MacOs;

impl Mac for MacOs {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        let out = Command::new("/usr/sbin/ioreg")
            .args(["-a", "-l", "-r", "-c", "IOUSBHostDevice"])
            .output()
            .map_err(|e| format!("ioreg: {e}"))?;
        ipods_in(&out.stdout)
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
        if !usb::identity(&self.bsd)?.is_some_and(|id| supported(&id, &self.model)) {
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

/// The iPods in `ioreg -a -l -r -c IOUSBHostDevice` output that have a whole disk under them.
pub fn ipods_in(xml: &[u8]) -> Result<Vec<UsbDisk>, String> {
    if xml.iter().all(u8::is_ascii_whitespace) {
        return Ok(Vec::new());
    }
    let devices = Value::from_reader_xml(xml).map_err(|e| format!("ioreg output: {e}"))?;
    let mut out = Vec::new();
    for dev in devices.as_array().into_iter().flatten() {
        let Some(d) = dev.as_dictionary() else { continue };
        let num = |k: &str| d.get(k).and_then(Value::as_unsigned_integer).unwrap_or(0) as u16;
        let text = |k: &str| d.get(k).and_then(Value::as_string).map(str::to_owned);
        let usb = Identity { vendor: num("idVendor"), product: num("idProduct"), name: text("USB Product Name").unwrap_or_default() };
        if !is_ipod(&usb) {
            continue;
        }
        if let Some(bsd) = whole_disk(dev) {
            out.push(UsbDisk { bsd, usb, serial: text("USB Serial Number").filter(|s| !s.is_empty()) });
        }
    }
    Ok(out)
}

fn whole_disk(v: &Value) -> Option<String> {
    let d = v.as_dictionary()?;
    if let Some(name) = d.get("BSD Name").and_then(Value::as_string) {
        if name.strip_prefix("disk").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) {
            return Some(name.to_string());
        }
    }
    d.get("IORegistryEntryChildren").and_then(Value::as_array)?.iter().find_map(whole_disk)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Volume {
    pub name: Option<String>,
    pub mount: Option<PathBuf>,
}

/// The disk's size and its volumes from `diskutil list -plist diskN` output.
pub fn volumes_in(xml: &[u8]) -> Option<(u64, Vec<Volume>)> {
    let v = Value::from_reader_xml(xml).ok()?;
    let disk = v.as_dictionary()?.get("AllDisksAndPartitions")?.as_array()?.first()?.as_dictionary()?;
    let size = disk.get("Size")?.as_unsigned_integer()?;
    let text = |p: &plist::Dictionary, k: &str| p.get(k).and_then(Value::as_string).filter(|s| !s.is_empty()).map(str::to_owned);
    let volumes = disk
        .get("Partitions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_dictionary)
        .map(|p| Volume { name: text(p, "VolumeName"), mount: text(p, "MountPoint").map(|m| Path::new(&m).to_path_buf()) })
        .collect();
    Some((size, volumes))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IOREG: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><array>
  <dict>
    <key>idVendor</key><integer>1452</integer><key>idProduct</key><integer>4611</integer>
    <key>USB Product Name</key><string>iPod</string><key>USB Serial Number</key><string>000A27001C2D3E4F</string>
    <key>IORegistryEntryChildren</key><array><dict>
      <key>IORegistryEntryChildren</key><array><dict>
        <key>BSD Name</key><string>disk4</string>
        <key>IORegistryEntryChildren</key><array><dict><key>BSD Name</key><string>disk4s2</string></dict></array>
      </dict></array>
    </dict></array>
  </dict>
  <dict>
    <key>idVendor</key><integer>1452</integer><key>idProduct</key><integer>33798</integer>
    <key>USB Product Name</key><string>Keyboard Hub</string>
  </dict>
  <dict>
    <key>idVendor</key><integer>1921</integer><key>idProduct</key><integer>21889</integer>
    <key>IORegistryEntryChildren</key><array><dict><key>BSD Name</key><string>disk5</string></dict></array>
  </dict>
  <dict>
    <key>idVendor</key><integer>1452</integer><key>idProduct</key><integer>4612</integer>
    <key>USB Product Name</key><string>iPod</string>
  </dict>
</array></plist>"#;

    #[test]
    fn finds_ipods_with_a_disk_among_usb_devices() {
        let found = ipods_in(IOREG.as_bytes()).unwrap();
        assert_eq!(
            found,
            vec![UsbDisk {
                bsd: "disk4".into(),
                usb: Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() },
                serial: Some("000A27001C2D3E4F".into()),
            }]
        );
        assert_eq!(ipods_in(b"").unwrap(), vec![]);
    }

    #[test]
    fn reads_size_and_volumes_from_diskutil() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>AllDisksAndPartitions</key><array><dict>
  <key>DeviceIdentifier</key><string>disk4</string><key>Size</key><integer>20003880960</integer>
  <key>Partitions</key><array><dict>
    <key>DeviceIdentifier</key><string>disk4s2</string><key>VolumeName</key><string>KIM'S IPOD</string>
    <key>MountPoint</key><string>/Volumes/KIM'S IPOD</string>
  </dict></array>
</dict></array></dict></plist>"#;
        let (size, volumes) = volumes_in(xml.as_bytes()).unwrap();
        assert_eq!(size, 20_003_880_960);
        assert_eq!(volumes, vec![Volume { name: Some("KIM'S IPOD".into()), mount: Some("/Volumes/KIM'S IPOD".into()) }]);
    }
}
