//! What Linux tells about disks, read: the iPods and their USB identities from sysfs, a disk's size and partitions,
//! where its volumes are mounted from `/proc/self/mountinfo`, and their labels from `/dev/disk/by-label`. It runs
//! nothing and takes sysfs's root as an argument, so it is compiled and tested on every system against a tree
//! that stands in for `/sys`.

use crate::recognise::is_ipod;
use crate::usb::Identity;
use crate::watch::UsbDisk;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// The iPods among the whole disks under `sys`'s `block` folder, by name.
pub fn ipods_under(sys: &Path) -> Vec<UsbDisk> {
    let Ok(entries) = fs::read_dir(sys.join("block")) else { return Vec::new() };
    let mut names: Vec<String> = entries.filter_map(|e| e.ok()?.file_name().into_string().ok()).collect();
    names.sort();
    names
        .into_iter()
        .filter_map(|name| {
            let usb = usb_device(sys, &name)?;
            let usb_id = identity_of(&usb);
            is_ipod(&usb_id).then(|| UsbDisk { bsd: name, usb: usb_id, serial: attribute(&usb, "serial") })
        })
        .collect()
}

/// The USB device the whole disk `name`, such as `sdb`, sits under, or `None` if it is not a USB disk.
pub fn identity_under(sys: &Path, name: &str) -> Option<Identity> {
    usb_device(sys, name).map(|d| identity_of(&d))
}

/// The disk's size in bytes. sysfs counts 512-byte sectors whatever the disk's own sector size.
pub fn size_under(sys: &Path, name: &str) -> Option<u64> {
    attribute(&device(sys, name)?, "size")?.parse::<u64>().ok().map(|s| s * 512)
}

/// The disk's partitions, such as `sdb1` and `sdb2`, in order.
pub fn partitions_under(sys: &Path, name: &str) -> Vec<String> {
    let Some(dir) = device(sys, name) else { return Vec::new() };
    let Ok(entries) = fs::read_dir(&dir) else { return Vec::new() };
    let mut parts: Vec<(u32, String)> = entries
        .filter_map(|e| {
            let e = e.ok()?;
            let number = attribute(&e.path(), "partition")?.parse().ok()?;
            Some((number, e.file_name().into_string().ok()?))
        })
        .collect();
    parts.sort();
    parts.into_iter().map(|(_, p)| p).collect()
}

/// The disk's folder in sysfs. `block/<name>` links into `devices`; the link is followed by its text rather than
/// resolved, so a tree standing in for sysfs can place a disk under a USB device that isn't there.
fn device(sys: &Path, name: &str) -> Option<PathBuf> {
    if name.is_empty() || name.contains('/') || name.starts_with('.') {
        return None;
    }
    let link = sys.join("block").join(name);
    let target = fs::read_link(&link).ok()?;
    let mut out = if target.is_absolute() { PathBuf::new() } else { sys.join("block") };
    for c in target.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    Some(out)
}

/// The nearest folder above the disk's that is a USB device, which is the one with a vendor id.
fn usb_device(sys: &Path, name: &str) -> Option<PathBuf> {
    let dev = device(sys, name)?;
    dev.ancestors().skip(1).take_while(|a| a.starts_with(sys) && *a != sys).find(|a| a.join("idVendor").is_file()).map(Path::to_path_buf)
}

fn identity_of(usb: &Path) -> Identity {
    let hex = |k: &str| attribute(usb, k).and_then(|v| u16::from_str_radix(&v, 16).ok()).unwrap_or(0);
    Identity { vendor: hex("idVendor"), product: hex("idProduct"), name: attribute(usb, "product").unwrap_or_default() }
}

fn attribute(dir: &Path, name: &str) -> Option<String> {
    let v = fs::read_to_string(dir.join(name)).ok()?;
    Some(v.trim().to_string()).filter(|v| !v.is_empty())
}

/// One mounted filesystem from `/proc/self/mountinfo`: the device it was mounted from, where, its type, and whether
/// it is read-only.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub point: PathBuf,
    pub kind: String,
    pub read_only: bool,
}

/// The mounts in `/proc/self/mountinfo` text. A line reads `id parent major:minor root point options [tags] - type
/// source options`, with spaces and other awkward bytes in the point and source written as octal escapes. A mount
/// is read-only when either list of options says `ro`: the first is the mount's, the second the filesystem's, which
/// is where a driver that mounted read-only on its own, as `hfsplus` does with a journaled volume, says so.
pub fn mounts_in(text: &str) -> Vec<Mount> {
    let ro = |options: &str| options.split(',').any(|o| o == "ro");
    text.lines()
        .filter_map(|line| {
            let (before, after) = line.split_once(" - ")?;
            let mut before = before.split(' ');
            let point = before.nth(4)?;
            let options = before.next()?;
            let mut after = after.split(' ');
            let (kind, source, fs_options) = (after.next()?, after.next()?, after.next().unwrap_or(""));
            Some(Mount {
                source: unescape_octal(source),
                point: PathBuf::from(unescape_octal(point)),
                kind: kind.to_string(),
                read_only: ro(options) || ro(fs_options),
            })
        })
        .collect()
}

fn unescape_octal(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = b.get(i + 1..i + 4).filter(|d| b[i] == b'\\' && d.iter().all(|c| (b'0'..=b'7').contains(c)));
        match code.and_then(|d| u8::from_str_radix(std::str::from_utf8(d).ok()?, 8).ok()) {
            Some(c) => {
                out.push(c);
                i += 4;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Where the device `/dev/<name>` is mounted among `mounts`, if it is.
pub fn mount_of(mounts: &[Mount], name: &str) -> Option<PathBuf> {
    mount_entry(mounts, name).map(|m| m.point.clone())
}

/// The mount of the device `/dev/<name>` among `mounts`, if it is mounted.
pub fn mount_entry<'a>(mounts: &'a [Mount], name: &str) -> Option<&'a Mount> {
    let dev = format!("/dev/{name}");
    mounts.iter().find(|m| m.source == dev)
}

/// A volume label as udev names its link in `/dev/disk/by-label`, where `\x20` stands for a space.
pub fn label_from_link(link: &str) -> String {
    let b = link.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = b.get(i..i + 4).filter(|d| d[0] == b'\\' && d[1] == b'x');
        match code.and_then(|d| u8::from_str_radix(std::str::from_utf8(&d[2..]).ok()?, 16).ok()) {
            Some(c) => {
                out.push(c);
                i += 4;
            }
            None => {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The object path udisks gives the block device `name`: letters and digits as they are, anything else as `_`
/// and two hex digits.
pub fn udisks_path(name: &str) -> String {
    let mut out = String::from("/org/freedesktop/UDisks2/block_devices/");
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() {
            out.push(b as char);
        } else {
            out.push_str(&format!("_{b:02x}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_mount_points_from_mountinfo() {
        let text = "\
22 1 8:1 / / rw,relatime shared:1 - ext4 /dev/sda1 rw
180 263 8:18 / /media/kim/KIM\\040S\\134IPOD rw,nosuid,nodev,relatime shared:90 - vfat /dev/sdb2 rw,fmask=0022
181 22 0:45 / /proc rw - proc proc rw
182 263 8:35 / /media/kim/Mac\\040iPod rw,nosuid,nodev,relatime shared:91 - hfsplus /dev/sdc3 ro,umask=22,uid=1000,nls=utf8
183 263 8:51 / /media/kim/Locked ro,relatime shared:92 - vfat /dev/sdd1 rw
";
        let mounts = mounts_in(text);
        assert_eq!(mount_of(&mounts, "sdb2"), Some(PathBuf::from("/media/kim/KIM S\\IPOD")));
        assert_eq!(mount_of(&mounts, "sda1"), Some(PathBuf::from("/")));
        assert_eq!(mount_of(&mounts, "sdb1"), None);
        assert_eq!(mounts.len(), 5);
        let fat = mount_entry(&mounts, "sdb2").unwrap();
        assert_eq!((fat.kind.as_str(), fat.read_only), ("vfat", false));
        // hfsplus mounted a journaled volume read-only by itself, which only the filesystem's options say.
        let hfs = mount_entry(&mounts, "sdc3").unwrap();
        assert_eq!((hfs.kind.as_str(), hfs.read_only, hfs.point.as_path()), ("hfsplus", true, Path::new("/media/kim/Mac iPod")));
        assert!(mount_entry(&mounts, "sdd1").unwrap().read_only);
    }

    #[test]
    fn reads_labels_and_names_udisks_objects() {
        assert_eq!(label_from_link("KIM\\x27S\\x20IPOD"), "KIM'S IPOD");
        assert_eq!(label_from_link("IPOD"), "IPOD");
        assert_eq!(udisks_path("sdb2"), "/org/freedesktop/UDisks2/block_devices/sdb2");
        assert_eq!(udisks_path("dm-0"), "/org/freedesktop/UDisks2/block_devices/dm_2d0");
    }

    /// A tree laid out as sysfs lays out an iPod at `sdb` on a USB port, a USB stick at `sdc`, and the computer's
    /// own disk at `nvme0n1`.
    #[cfg(unix)]
    fn tree(name: &str) -> PathBuf {
        use std::os::unix::fs::symlink;
        let sys = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/test-sysfs").join(name);
        let _ = fs::remove_dir_all(&sys);
        let disk = |name: &str, under: &str, sectors: &str, parts: &[&str]| {
            let dir = sys.join(under).join("block").join(name);
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("size"), format!("{sectors}\n")).unwrap();
            for p in parts {
                fs::create_dir_all(dir.join(p)).unwrap();
                fs::write(dir.join(p).join("partition"), format!("{}\n", &p[p.len() - 1..])).unwrap();
            }
            fs::create_dir_all(sys.join("block")).unwrap();
            symlink(format!("../{under}/block/{name}"), sys.join("block").join(name)).unwrap();
        };
        let usb = |at: &str, vendor: &str, product: &str, name: &str, serial: &str| {
            let dir = sys.join(at);
            fs::create_dir_all(&dir).unwrap();
            for (k, v) in [("idVendor", vendor), ("idProduct", product), ("product", name), ("serial", serial)] {
                fs::write(dir.join(k), format!("{v}\n")).unwrap();
            }
        };
        let ipod = "devices/pci0000:00/0000:00:14.0/usb2/2-1";
        usb("devices/pci0000:00/0000:00:14.0/usb2", "1d6b", "0003", "xHCI Host Controller", "0000:00:14.0");
        usb(ipod, "05ac", "1203", "iPod", "000A27001C2D3E4F");
        fs::create_dir_all(sys.join(ipod).join("2-1:1.0")).unwrap();
        fs::write(sys.join(ipod).join("2-1:1.0/bInterfaceClass"), "08\n").unwrap();
        disk("sdb", &format!("{ipod}/2-1:1.0/host6/target6:0:0/6:0:0:0"), "39070080", &["sdb2", "sdb1"]);
        let stick = "devices/pci0000:00/0000:00:14.0/usb2/2-2";
        usb(stick, "0781", "5581", "Ultra", "");
        disk("sdc", &format!("{stick}/2-2:1.0/host7/target7:0:0/7:0:0:0"), "60062500", &["sdc1"]);
        disk("nvme0n1", "devices/pci0000:00/0000:00:1d.0/0000:3d:00.0/nvme/nvme0", "1000215216", &["nvme0n1p1"]);
        sys
    }

    #[cfg(unix)]
    #[test]
    fn finds_ipods_and_what_a_disk_sits_under_in_sysfs() {
        let sys = tree("ipod");
        let ipod = Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() };
        assert_eq!(
            ipods_under(&sys),
            vec![UsbDisk { bsd: "sdb".into(), usb: ipod.clone(), serial: Some("000A27001C2D3E4F".into()) }]
        );
        assert_eq!(identity_under(&sys, "sdb"), Some(ipod));
        assert_eq!(identity_under(&sys, "sdc").map(|i| (i.vendor, i.product)), Some((0x0781, 0x5581)));
        assert_eq!(identity_under(&sys, "nvme0n1"), None);
        assert_eq!(identity_under(&sys, "sdz"), None);
        assert_eq!(identity_under(&sys, "../sdb"), None);
        assert_eq!(size_under(&sys, "sdb"), Some(20_003_880_960));
        assert_eq!(partitions_under(&sys, "sdb"), ["sdb1", "sdb2"]);
        assert!(ipods_under(&sys.join("missing")).is_empty());
    }
}
