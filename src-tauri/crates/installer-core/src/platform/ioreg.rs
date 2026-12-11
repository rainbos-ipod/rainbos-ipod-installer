//! What the Mac's tools print, read: the iPods and their USB identities from `ioreg`, and a disk's size and volumes
//! from `diskutil`. It runs nothing, so it is compiled and tested on every system.

use crate::recognise::is_ipod;
use crate::usb::Identity;
use crate::watch::UsbDisk;
use plist::Value;
use std::path::{Path, PathBuf};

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

/// The USB device in `ioreg -a -l -r -c IOUSBHostDevice` output that the disk `bsd`, such as `disk4`, sits under,
/// or `None` if it is not a USB disk.
pub fn identity_in(xml: &[u8], bsd: &str) -> Result<Option<Identity>, String> {
    let devices = Value::from_reader_xml(xml).map_err(|e| format!("ioreg output: {e}"))?;
    for dev in devices.as_array().into_iter().flatten() {
        let Some(d) = dev.as_dictionary() else { continue };
        if holds(dev, bsd) {
            let num = |k: &str| d.get(k).and_then(Value::as_unsigned_integer).unwrap_or(0) as u16;
            let name = d.get("USB Product Name").and_then(Value::as_string).unwrap_or("").to_string();
            return Ok(Some(Identity { vendor: num("idVendor"), product: num("idProduct"), name }));
        }
    }
    Ok(None)
}

fn holds(v: &Value, bsd: &str) -> bool {
    let Some(d) = v.as_dictionary() else { return false };
    if d.get("BSD Name").and_then(Value::as_string) == Some(bsd) {
        return true;
    }
    d.get("IORegistryEntryChildren").and_then(Value::as_array).into_iter().flatten().any(|c| holds(c, bsd))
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
    fn finds_the_usb_device_a_disk_sits_under() {
        let ipod = Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() };
        assert_eq!(identity_in(IOREG.as_bytes(), "disk4s2").unwrap(), Some(ipod));
        assert_eq!(identity_in(IOREG.as_bytes(), "disk9").unwrap(), None);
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
