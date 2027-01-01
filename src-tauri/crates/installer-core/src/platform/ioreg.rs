//! What the Mac's tools print, read: the iPods and their USB identities from `ioreg`, a disk's size and volumes
//! from `diskutil`, whether a disk is a disk image, and why `diskutil unmountDisk` failed, retrying it while a
//! program holds the volume. It runs no tool itself, so it is compiled and tested on every system.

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

/// Whether `diskutil info -plist diskN` output describes a disk image, and its size: what a test's scratch disk must
/// be, so that it can't reach a real disk.
pub fn disk_image_in(xml: &[u8]) -> Option<(bool, u64)> {
    let v = Value::from_reader_xml(xml).ok()?;
    let d = v.as_dictionary()?;
    let text = |k: &str| d.get(k).and_then(Value::as_string);
    let image = text("BusProtocol") == Some("Disk Image") && text("VirtualOrPhysical") == Some("Virtual");
    Some((image, d.get("Size")?.as_unsigned_integer()?))
}

/// Why `diskutil unmountDisk` failed, from what it printed: `Some` when a program holds a volume, with the program's
/// name when diskutil names the one that dissented, and `None` for any other failure.
pub fn busy_in(said: &str) -> Option<Option<String>> {
    if !["dissented", "Resource busy", "could not be unmounted"].iter().any(|b| said.contains(b)) {
        return None;
    }
    let program = said.lines().find_map(|l| {
        let path = l.split_once("dissented by PID ")?.1.split_once('(')?.1;
        let path = path.strip_suffix(')').unwrap_or(path);
        path.rsplit('/').next().filter(|n| !n.is_empty()).map(str::to_owned)
    });
    Some(program)
}

/// Spotlight's programs, which read a volume soon after it mounts and hold it while they do.
const SPOTLIGHT: [&str; 4] = ["mds", "mds_stores", "mdworker", "mdworker_shared"];

/// Unmounts a disk's volumes with `unmount`, trying again after `wait` while a program holds one, `tries` times in
/// all. A volume that stays held is refused with who holds it and what to do, in `waited`'s words for how long it
/// was tried; any other failure is returned as it is. Nothing is written to a volume that didn't unmount.
pub fn unmount_while_busy(
    tries: usize,
    waited: &str,
    mut unmount: impl FnMut() -> Result<(), String>,
    mut wait: impl FnMut(),
) -> Result<(), String> {
    let mut left = tries.max(1);
    loop {
        let said = match unmount() {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        let Some(program) = busy_in(&said) else { return Err(said) };
        left -= 1;
        if left > 0 {
            wait();
            continue;
        }
        return Err(match program {
            Some(p) if SPOTLIGHT.contains(&p.as_str()) => format!(
                "Spotlight is still reading its music volume, so macOS couldn't unmount it to write (tried for {waited}); \
                 wait a minute and try again"
            ),
            Some(p) => format!(
                "{p} is using its music volume, so macOS couldn't unmount it to write (tried for {waited}); \
                 quit {p} or close its files on the iPod, and try again"
            ),
            None => format!(
                "a program is using its music volume, so macOS couldn't unmount it to write (tried for {waited}); \
                 close any files open on the iPod and try again"
            ),
        });
    }
}

/// Ejects a disk with `eject`, trying again after `wait` while a program holds a volume, `tries` times in all.
/// A volume that stays held returns a message naming who holds it and telling the person it is still mounted.
pub fn eject_while_busy(
    tries: usize,
    waited: &str,
    mut eject: impl FnMut() -> Result<(), String>,
    mut wait: impl FnMut(),
) -> Result<(), String> {
    let mut left = tries.max(1);
    loop {
        let said = match eject() {
            Ok(()) => return Ok(()),
            Err(e) => e,
        };
        let Some(program) = busy_in(&said) else {
            return Err(format!("{said}. Your iPod is still mounted; eject it in Finder before unplugging."));
        };
        left -= 1;
        if left > 0 {
            wait();
            continue;
        }
        return Err(match program {
            Some(p) if SPOTLIGHT.contains(&p.as_str()) => format!(
                "Spotlight is still reading your iPod, so macOS couldn't eject it (tried for {waited}). \
                 It is still mounted; wait a moment and try again, or eject it in Finder before unplugging."
            ),
            Some(p) => format!(
                "{p} is using your iPod, so macOS couldn't eject it (tried for {waited}). \
                 Close its files on the iPod and try again, or eject it in Finder before unplugging."
            ),
            None => format!(
                "A program is using your iPod, so macOS couldn't eject it (tried for {waited}). \
                 Close any files open on the iPod and try again, or eject it in Finder before unplugging."
            ),
        });
    }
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

    const DISSENTED: &str = "diskutil unmountDisk disk4: Unmount of disk4 failed: at least one volume could not be unmounted\n\
        Unmount was dissented by PID 412 (/System/Library/Frameworks/CoreServices.framework/Frameworks/Metadata.framework/Support/mds)\n\
        Dissenter parent PPID 1 (/sbin/launchd)";

    #[test]
    fn reads_who_holds_a_volume_diskutil_could_not_unmount() {
        assert_eq!(busy_in(DISSENTED), Some(Some("mds".into())));
        assert_eq!(busy_in("Unmount was dissented by PID 77 (/Applications/Music.app/Contents/MacOS/Music)"), Some(Some("Music".into())));
        assert_eq!(busy_in("diskutil unmountDisk disk4: couldn't unmount disk4 - Resource busy"), Some(None));
        assert_eq!(busy_in("diskutil unmountDisk disk9: Could not find disk: disk9"), None);
    }

    #[test]
    fn tries_unmounting_again_while_a_volume_is_held_then_says_who_holds_it() {
        let run = |answers: &[Result<(), &str>]| {
            let mut answers = answers.iter();
            let (mut tried, mut waits) = (0, 0);
            let out = unmount_while_busy(
                3,
                "4 seconds",
                || {
                    tried += 1;
                    answers.next().unwrap().map_err(str::to_owned)
                },
                || waits += 1,
            );
            (out, tried, waits)
        };
        // Spotlight lets go before the tries run out.
        assert_eq!(run(&[Err(DISSENTED), Err(DISSENTED), Ok(())]), (Ok(()), 3, 2));
        // It doesn't, and the refusal says so.
        let (out, tried, waits) = run(&[Err(DISSENTED), Err(DISSENTED), Err(DISSENTED)]);
        let e = out.unwrap_err();
        assert!(e.starts_with("Spotlight is still reading its music volume") && e.contains("tried for 4 seconds"), "{e}");
        assert_eq!((tried, waits), (3, 2));
        let music = "Unmount was dissented by PID 77 (/Applications/Music.app/Contents/MacOS/Music)";
        let e = run(&[Err(music), Err(music), Err(music)]).0.unwrap_err();
        assert!(e.starts_with("Music is using") && e.contains("quit Music"), "{e}");
        let busy = "Resource busy";
        assert!(run(&[Err(busy), Err(busy), Err(busy)]).0.unwrap_err().starts_with("a program is using"));
        // Any other failure is not tried again.
        assert_eq!(run(&[Err("Could not find disk: disk9")]), (Err("Could not find disk: disk9".into()), 1, 0));
    }

    #[test]
    fn tries_ejecting_again_while_busy_then_names_who_holds_it() {
        let mut answers = [Err(DISSENTED), Ok(())].into_iter();
        let (mut tried, mut waits) = (0, 0);
        let ok = eject_while_busy(
            3,
            "4 seconds",
            || {
                tried += 1;
                answers.next().unwrap().map_err(str::to_owned)
            },
            || waits += 1,
        );
        assert_eq!((ok, tried, waits), (Ok(()), 2, 1));

        let err = eject_while_busy(2, "2 seconds", || Err(DISSENTED.to_string()), || ()).unwrap_err();
        assert!(err.contains("Spotlight") && err.contains("still mounted") && err.contains("Finder"), "{err}");
    }

    #[test]
    fn tells_a_disk_image_from_a_real_disk() {
        let info = |bus: &str, kind: &str| {
            format!(
                r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>BusProtocol</key><string>{bus}</string><key>VirtualOrPhysical</key><string>{kind}</string>
<key>Size</key><integer>17858560</integer></dict></plist>"#
            )
        };
        assert_eq!(disk_image_in(info("Disk Image", "Virtual").as_bytes()), Some((true, 17_858_560)));
        assert_eq!(disk_image_in(info("USB", "Physical").as_bytes()), Some((false, 17_858_560)));
        assert_eq!(disk_image_in(b"not a plist"), None);
    }
}
