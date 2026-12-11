//! What Windows reports, read: the iPods among its disks from their Plug and Play device instance IDs, the names a
//! disk goes by, and the request and reply of the elevated copy of the installer that opens raw disks. It runs
//! nothing, so it is compiled and tested on every system.

use crate::recognise::is_ipod;
use crate::usb::Identity;
use crate::watch::UsbDisk;

/// One device in a disk's chain, from the disk up towards the root, such as `USB\VID_05AC&PID_1203\000A2700...`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub id: String,
    /// The name the device reports on its bus, such as `iPod`.
    pub name: Option<String>,
}

/// A disk as Plug and Play lists it: its number, as in `\\.\PhysicalDrive2`, and its devices up to the root.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PnpDisk {
    pub number: u32,
    pub chain: Vec<Node>,
}

/// The vendor and product IDs in a USB instance ID such as `USB\VID_05AC&PID_1203&MI_00\...`, and whether it is
/// one interface of the device rather than the device.
fn usb_ids(id: &str) -> Option<(u16, u16, bool)> {
    let mut parts = id.split('\\');
    if !parts.next()?.eq_ignore_ascii_case("USB") {
        return None;
    }
    let ids = parts.next()?.to_ascii_uppercase();
    let hex = |key: &str| ids.split('&').find_map(|f| f.strip_prefix(key)).and_then(|v| u16::from_str_radix(v, 16).ok());
    Some((hex("VID_")?, hex("PID_")?, ids.contains("&MI_")))
}

/// The USB device a disk sits under and its serial number, from the disk's chain. Windows makes up the last part
/// of the ID, with `&` in it, for a device that has no serial number.
pub fn usb_in(chain: &[Node]) -> Option<(Identity, Option<String>)> {
    let devices: Vec<_> = chain.iter().filter_map(|n| usb_ids(&n.id).map(|ids| (n, ids))).collect();
    let (node, (vendor, product, _)) = devices.iter().find(|(_, (.., interface))| !interface).or(devices.first())?;
    let serial = node.id.rsplit('\\').next().filter(|s| !s.is_empty() && !s.contains('&')).map(str::to_owned);
    let name = node.name.clone().or_else(|| devices.iter().find_map(|(n, _)| n.name.clone())).unwrap_or_default();
    Some((Identity { vendor: *vendor, product: *product, name }, serial))
}

/// The iPods among the disks, by the name the rest of the installer knows them by.
pub fn ipods_in(disks: &[PnpDisk]) -> Vec<UsbDisk> {
    disks
        .iter()
        .filter_map(|d| {
            let (usb, serial) = usb_in(&d.chain)?;
            is_ipod(&usb).then(|| UsbDisk { bsd: disk_name(d.number), usb, serial })
        })
        .collect()
}

/// A whole disk's name, such as `PhysicalDrive2`.
pub fn disk_name(number: u32) -> String {
    format!("PhysicalDrive{number}")
}

/// The path that opens a whole disk, such as `\\.\PhysicalDrive2`.
pub fn disk_path(number: u32) -> String {
    format!(r"\\.\{}", disk_name(number))
}

/// The path that opens the volume with drive letter `letter`, such as `\\.\E:`.
pub fn volume_path(letter: char) -> String {
    format!(r"\\.\{letter}:")
}

/// The disk number in a disk as a person may name it: `PhysicalDrive2`, `\\.\PhysicalDrive2` or `2`.
pub fn disk_number(name: &str) -> Option<u32> {
    let name = name.trim().trim_start_matches(r"\\.\").trim_start_matches(r"\\?\");
    let digits = match name.get(..13) {
        Some(prefix) if prefix.eq_ignore_ascii_case("PhysicalDrive") => &name[13..],
        _ => name,
    };
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    digits.parse().ok()
}

/// A disk as the command line's `--disk` gives it, as the installer names it: `PhysicalDrive2` for any of the
/// forms `disk_number` takes, or the text as given when it is none of them.
pub fn disk_arg(arg: &str) -> String {
    disk_number(arg).map(disk_name).unwrap_or_else(|| arg.to_string())
}

/// Whether the elevated copy may open `path`: only a whole disk or a volume by its drive letter.
pub fn raw_path_allowed(path: &str) -> bool {
    let Some(rest) = path.strip_prefix(r"\\.\") else { return false };
    let volume = rest.len() == 2 && rest.as_bytes()[0].is_ascii_alphabetic() && rest.as_bytes()[1] == b':';
    volume || (rest.starts_with("PhysicalDrive") && disk_number(rest).is_some())
}

/// The first argument that makes the installer the elevated copy that opens raw disks.
pub const HELPER_FLAG: &str = "--rainbos-open";

/// What the elevated copy is asked to do: open `paths`, for writing or only reading, hand the open handles to the
/// process `parent`, and write their values to `reply`, a file the parent created and holds open, named by its handle
/// in the parent. The copy writes only through that handle, so it never opens a file by a name it was given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HelperRequest {
    pub parent: u32,
    pub reply: usize,
    pub write: bool,
    pub paths: Vec<String>,
}

/// The arguments that ask the elevated copy for `req`.
pub fn helper_args(req: &HelperRequest) -> Vec<String> {
    let mut args = vec![
        HELPER_FLAG.to_string(),
        req.parent.to_string(),
        req.reply.to_string(),
        if req.write { "write" } else { "read" }.to_string(),
    ];
    args.extend(req.paths.iter().cloned());
    args
}

/// The request in a program's arguments, after its own name: `None` when they don't ask for the elevated copy.
pub fn helper_request(args: &[String]) -> Option<Result<HelperRequest, String>> {
    let (flag, rest) = args.split_first()?;
    if flag != HELPER_FLAG {
        return None;
    }
    Some(match rest {
        [parent, reply, mode, paths @ ..] if !paths.is_empty() => {
            let parent = parent.parse().map_err(|_| format!("{parent} is not a process id"));
            let reply = reply.parse().ok().filter(|&h| h != 0).ok_or_else(|| format!("{reply} is not a handle"));
            let write = match mode.as_str() {
                "read" => Ok(false),
                "write" => Ok(true),
                m => Err(format!("{m} is neither read nor write")),
            };
            parent.and_then(|parent| Ok(HelperRequest { parent, reply: reply?, write: write?, paths: paths.to_vec() }))
        }
        _ => Err(format!("{HELPER_FLAG} needs a process id, a reply handle, read or write, and the paths to open")),
    })
}

/// One command line from `args`, quoted the way Windows programs split it again.
pub fn command_line(args: &[String]) -> String {
    let quote = |a: &String| {
        let mut out = String::from('"');
        let mut slashes = 0;
        for c in a.chars() {
            match c {
                '\\' => slashes += 1,
                '"' => {
                    out.push_str(&"\\".repeat(slashes * 2 + 1));
                    slashes = 0;
                }
                _ => {
                    out.push_str(&"\\".repeat(slashes));
                    slashes = 0;
                }
            }
            if c != '\\' {
                out.push(c);
            }
        }
        out.push_str(&"\\".repeat(slashes * 2));
        out.push('"');
        out
    };
    args.iter().map(quote).collect::<Vec<_>>().join(" ")
}

/// The reply the elevated copy writes: the handles it gave the parent, one a line, in the order of the paths.
pub fn reply_text(handles: &[usize]) -> String {
    handles.iter().map(|h| format!("{h}\n")).collect()
}

/// The `count` handles in a reply, or `None` when it doesn't hold exactly that many.
pub fn handles_in(reply: &str, count: usize) -> Option<Vec<usize>> {
    let handles: Vec<usize> = reply.lines().map(|l| l.trim().parse().ok().filter(|&h| h != 0)).collect::<Option<_>>()?;
    (handles.len() == count).then_some(handles)
}

/// Windows' error for a request the person declined in the User Account Control prompt.
pub const ERROR_CANCELLED: u32 = 1223;
/// Windows' error for an open refused without administrator rights, or a lock refused while something else has
/// the volume open.
pub const ERROR_ACCESS_DENIED: u32 = 5;

/// The elevated copy's exit code when it can't reach the process that asked, which happens when the person who
/// allowed it signed in as a different, administrator, account: the copy runs as that account.
pub const HELPER_OTHER_ACCOUNT: u32 = 0x2000_0001;
/// The elevated copy's exit code when the process that asked isn't the same program.
pub const HELPER_NOT_INSTALLER: u32 = 0x2000_0002;
/// The elevated copy's exit code when a path is neither a supported iPod's disk nor a volume on one.
pub const HELPER_NOT_IPOD: u32 = 0x2000_0003;

/// What the person is told when opening a disk failed with Windows error `code`, or the elevated copy's own exit
/// code, with Windows' own words for it.
pub fn refused(code: u32, write: bool, windows_says: &str) -> String {
    let access = if write { "write" } else { "read" };
    match code {
        ERROR_CANCELLED => format!("Windows didn't give {access} access"),
        HELPER_OTHER_ACCOUNT => "the administrator account that allowed access can't pass the iPod to your account. \
             Right-click RainbOS iPod Installer and choose Run as administrator, or sign in to an administrator account"
            .to_string(),
        HELPER_NOT_INSTALLER => "only RainbOS iPod Installer itself may ask for administrator access to an iPod".to_string(),
        HELPER_NOT_IPOD => "administrator access is given only to a supported iPod and its music volume".to_string(),
        _ => format!("Windows couldn't open the iPod for {access}ing: {windows_says}"),
    }
}

/// Whether two paths name the same program, as Windows compares them: ignoring case and the `\\?\` prefix.
pub fn same_program(a: &str, b: &str) -> bool {
    let plain = |p: &str| p.strip_prefix(r"\\?\").unwrap_or(p).replace('/', "\\").to_lowercase();
    plain(a) == plain(b)
}

/// The bus a VHD or VHDX file attached as a disk reports, `BusTypeFileBackedVirtual`.
pub const BUS_FILE_BACKED_VIRTUAL: u32 = 15;

/// Whether a disk may stand in for an iPod in a test: a virtual disk backed by a file, and smaller than 1 GB, so it
/// can't be one that holds anything.
pub fn is_scratch(bus: u32, size: u64) -> bool {
    bus == BUS_FILE_BACKED_VIRTUAL && size > 0 && size < 1 << 30
}

/// What the person is told when the music volume can't be locked before a write.
pub const VOLUME_IN_USE: &str =
    "its music volume is in use. Close any File Explorer windows and programs that show the iPod's files, then try again";

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str, name: Option<&str>) -> Node {
        Node { id: id.into(), name: name.map(str::to_owned) }
    }

    /// An iPod's disk as Windows 11 lists it, a USB stick with no serial number, and the scratch virtual disk.
    fn disks() -> Vec<PnpDisk> {
        vec![
            PnpDisk {
                number: 2,
                chain: vec![
                    node(r"USBSTOR\DISK&VEN_APPLE&PROD_IPOD&REV_1.62\000A27001C2D3E4F&0", Some("Apple iPod USB Device")),
                    node(r"USB\VID_05AC&PID_1203\000A27001C2D3E4F", Some("iPod")),
                    node(r"USB\ROOT_HUB30\4&1A2B3C4D&0&0", None),
                    node(r"PCI\VEN_8086&DEV_A36D&SUBSYS_00000000&REV_10\3&11583659&0&A0", None),
                    node(r"HTREE\ROOT\0", None),
                ],
            },
            PnpDisk {
                number: 3,
                chain: vec![
                    node(r"USBSTOR\DISK&VEN_SANDISK&PROD_CRUZER&REV_1.00\5&3A2B1C0D&0&2&0", None),
                    node(r"USB\VID_0781&PID_5567\5&3A2B1C0D&0&2", Some("Cruzer Blade")),
                ],
            },
            PnpDisk {
                number: 4,
                chain: vec![node(r"SCSI\DISK&VEN_MSFT&PROD_VIRTUAL_DISK\2&1F4ADFFE&0&000001", None), node(r"ROOT\VHDMP\0000", None)],
            },
        ]
    }

    #[test]
    fn finds_ipods_among_disks_with_their_serial_number() {
        assert_eq!(
            ipods_in(&disks()),
            vec![UsbDisk {
                bsd: "PhysicalDrive2".into(),
                usb: Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() },
                serial: Some("000A27001C2D3E4F".into()),
            }]
        );
        assert_eq!(ipods_in(&[]), vec![]);
    }

    #[test]
    fn reads_usb_identities_from_instance_ids() {
        let d = disks();
        assert_eq!(usb_in(&d[1].chain), Some((Identity { vendor: 0x0781, product: 0x5567, name: "Cruzer Blade".into() }, None)));
        assert_eq!(usb_in(&d[2].chain), None);
        // A device with several interfaces puts one between the disk and the device.
        let composite = [
            node(r"USBSTOR\DISK&VEN_APPLE&PROD_IPOD&REV_1.62\000A2700&0", None),
            node(r"USB\VID_05AC&PID_1203&MI_00\6&2B3C4D5E&0&0000", Some("iPod")),
            node(r"usb\vid_05ac&pid_1203\000A2700", None),
        ];
        assert_eq!(
            usb_in(&composite),
            Some((Identity { vendor: 0x05ac, product: 0x1203, name: "iPod".into() }, Some("000A2700".into())))
        );
    }

    #[test]
    fn names_disks_as_a_person_types_them() {
        for name in ["PhysicalDrive2", r"\\.\PhysicalDrive2", "physicaldrive2", "2", r"\\?\PhysicalDrive2"] {
            assert_eq!(disk_number(name), Some(2), "{name}");
            assert_eq!(disk_arg(name), "PhysicalDrive2");
        }
        for name in ["disk4", "PhysicalDrive", "PhysicalDrive2x", "", r"\\.\C:"] {
            assert_eq!(disk_number(name), None, "{name}");
        }
        assert_eq!(disk_arg("disk4"), "disk4");
        assert_eq!((disk_path(2), volume_path('E')), (r"\\.\PhysicalDrive2".into(), r"\\.\E:".into()));
    }

    #[test]
    fn the_elevated_copy_opens_only_disks_and_volumes() {
        assert!(raw_path_allowed(r"\\.\PhysicalDrive12") && raw_path_allowed(r"\\.\e:"));
        for path in [r"C:\Windows\System32\config\SAM", r"\\.\PhysicalDrive", r"\\.\C:\x", r"\\.\pipe\x", "PhysicalDrive2"] {
            assert!(!raw_path_allowed(path), "{path}");
        }
    }

    #[test]
    fn a_helper_request_goes_through_its_arguments_and_back() {
        let req = HelperRequest {
            parent: 4242,
            reply: 0x2a4,
            write: true,
            paths: vec![r"\\.\PhysicalDrive2".into(), r"\\.\E:".into()],
        };
        assert_eq!(helper_request(&helper_args(&req)), Some(Ok(req)));
        assert_eq!(helper_request(&["identify".into()]), None);
        assert!(helper_request(&[HELPER_FLAG.into(), "x".into(), "r".into(), "read".into(), "p".into()]).unwrap().is_err());
        assert!(helper_request(&[HELPER_FLAG.into(), "1".into(), "r".into(), "read".into()]).unwrap().is_err());
        assert!(helper_request(&[HELPER_FLAG.into(), "1".into(), r"C:\x.txt".into(), "read".into(), "p".into()]).unwrap().is_err());
    }

    #[test]
    fn quotes_a_command_line_as_windows_splits_it() {
        let args: Vec<String> = [r"\\.\PhysicalDrive2", r"C:\A Folder\open.txt", r#"say "hi""#, r"ends\"].map(String::from).into();
        assert_eq!(command_line(&args), r#""\\.\PhysicalDrive2" "C:\A Folder\open.txt" "say \"hi\"" "ends\\""#);
    }

    #[test]
    fn knows_its_own_program_and_a_scratch_disk() {
        assert!(same_program(r"\\?\C:\Program Files\RainbOS\RainbOS iPod Installer.exe", r"c:\program files\rainbos\rainbos ipod installer.exe"));
        assert!(!same_program(r"C:\Users\Kim\Downloads\RainbOS iPod Installer.exe", r"C:\Program Files\RainbOS\RainbOS iPod Installer.exe"));
        assert!(is_scratch(BUS_FILE_BACKED_VIRTUAL, 128 << 20));
        // A USB disk, a large virtual disk such as WSL's, and one whose size is unknown.
        assert!(!is_scratch(7, 128 << 20) && !is_scratch(BUS_FILE_BACKED_VIRTUAL, 256 << 30) && !is_scratch(BUS_FILE_BACKED_VIRTUAL, 0));
    }

    #[test]
    fn reads_the_handles_in_a_reply() {
        assert_eq!(handles_in(&reply_text(&[0x2a4, 0x2b0]), 2), Some(vec![0x2a4, 0x2b0]));
        assert_eq!(handles_in("676\n", 2), None);
        assert_eq!(handles_in("0\n", 1), None);
        assert_eq!(handles_in("", 1), None);
    }

    #[test]
    fn a_declined_prompt_says_windows_gave_no_access() {
        assert_eq!(refused(ERROR_CANCELLED, false, "x"), "Windows didn't give read access");
        assert_eq!(refused(ERROR_CANCELLED, true, "x"), "Windows didn't give write access");
        assert!(refused(HELPER_OTHER_ACCOUNT, false, "x").contains("Run as administrator"));
        assert_eq!(refused(2, false, "The system cannot find the file specified."), "Windows couldn't open the iPod for reading: The system cannot find the file specified.");
    }
}
