//! Windows behind `watch::Computer` and `install::Disk`: attached iPods from Plug and Play, a disk's size and its
//! volumes' drive letters from the storage drivers, the player's name and version from its music volume, and the
//! raw disk opened for reading, or with its music volume locked and dismounted for writing. The parsing is in
//! `pnp`, apart from the system calls, so it is tested on every system.
//!
//! Opening `\\.\PhysicalDriveN` takes administrator rights, and the installer runs without them. When an open is
//! refused, the installer starts a copy of itself through User Account Control, which asks the person, opens the
//! disk and volumes as administrator, hands the open handles to this process, and exits, much as `authopen` does
//! on the Mac. Each open is one prompt, and an installer that already runs as administrator opens directly. The copy
//! serves only this same program, opens only a supported iPod's disk and the volumes on it, and writes nothing but
//! the pipe it is handed, so its prompt can't be borrowed to reach another disk or file. When the person allows it
//! with another account's password, the copy runs as that account and can't hand anything back, and the person is
//! told to run the installer as administrator instead.

use super::pnp::{self, HelperRequest, Node, PnpDisk};
use crate::install::Disk;
use crate::model::{self, Model};
use crate::recognise::{by_usb, firmware_partition, ipod_name, software_version, supported};
use crate::usb::Identity;
use crate::volume;
use crate::watch::{Computer, Described, UsbDisk};
use injector::{disk, BlockDevice, FileDevice};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_Locate_DevNodeW, CM_Request_Device_EjectW,
    CM_GET_DEVICE_INTERFACE_LIST_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_BUFFER_SMALL, CR_REMOVE_VETOED, CR_SUCCESS,
};
use windows_sys::Win32::Devices::Properties::{DEVPKEY_Device_BusReportedDeviceDesc, DEVPKEY_Device_InstanceId};
use windows_sys::Win32::Foundation::{
    CloseHandle, DuplicateHandle, GetLastError, DEVPROPKEY, DUPLICATE_CLOSE_SOURCE, DUPLICATE_SAME_ACCESS, HANDLE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Storage::FileSystem::{GetLogicalDrives, GetVolumeInformationW, FILE_SHARE_READ, FILE_SHARE_WRITE};
use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows_sys::Win32::System::Ioctl::{
    FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, FSCTL_UNLOCK_VOLUME, GUID_DEVINTERFACE_DISK,
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_STORAGE_GET_DEVICE_NUMBER, IOCTL_STORAGE_QUERY_PROPERTY,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, PROCESS_DUP_HANDLE,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::UI::Shell::{
    ShellExecuteExW, SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, SW_HIDE};

pub struct Windows;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    String::from_utf16_lossy(&buf[..buf.iter().position(|&c| c == 0).unwrap_or(buf.len())])
}

/// Opens a disk, volume or device interface, shared with everything else that has it open. With neither reading
/// nor writing it can only be asked questions, which needs no administrator rights.
fn open_raw(path: &str, read: bool, write: bool) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.read(read).write(write).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE);
    if !read && !write {
        o.access_mode(0);
    }
    o.open(path)
}

/// Sends `code` to an open device, and returns how many bytes of `out` it filled.
fn ioctl(f: &File, code: u32, out: &mut [u8]) -> io::Result<usize> {
    ioctl_with(f, code, &[], out)
}

/// Sends `code` with `input` to an open device, and returns how many bytes of `out` it filled.
fn ioctl_with(f: &File, code: u32, input: &[u8], out: &mut [u8]) -> io::Result<usize> {
    let mut returned = 0u32;
    // SAFETY: the handle is open while `f` lives, and `input` and `out` have the lengths given.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle() as HANDLE,
            code,
            input.as_ptr().cast(),
            input.len() as u32,
            out.as_mut_ptr().cast(),
            out.len() as u32,
            &mut returned,
            null_mut(),
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(returned as usize)
}

const FILE_DEVICE_DISK: u32 = 7;

/// The disk an open disk or volume is on, if it is on one.
fn disk_number_of(f: &File) -> Option<u32> {
    // STORAGE_DEVICE_NUMBER: its device type, number and partition number.
    let mut out = [0u8; 12];
    ioctl(f, IOCTL_STORAGE_GET_DEVICE_NUMBER, &mut out).ok()?;
    let word = |at: usize| u32::from_le_bytes(out[at..at + 4].try_into().unwrap());
    (word(0) == FILE_DEVICE_DISK).then(|| word(4))
}

/// A whole disk's size in bytes.
fn disk_size(number: u32) -> Option<u64> {
    let f = open_raw(&pnp::disk_path(number), false, false).ok()?;
    // DISK_GEOMETRY_EX: the 24-byte DISK_GEOMETRY, then the size.
    let mut out = [0u8; 256];
    ioctl(&f, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, &mut out).ok()?;
    Some(u64::from_le_bytes(out[24..32].try_into().unwrap()))
}

/// The bus disk `number` is on, as `STORAGE_BUS_TYPE` numbers it.
fn bus_type(number: u32) -> Option<u32> {
    let f = open_raw(&pnp::disk_path(number), false, false).ok()?;
    // STORAGE_PROPERTY_QUERY for StorageDeviceProperty, a standard query; the STORAGE_DEVICE_DESCRIPTOR it answers
    // with holds the bus type at byte 28.
    let mut out = [0u8; 1024];
    ioctl_with(&f, IOCTL_STORAGE_QUERY_PROPERTY, &[0u8; 12], &mut out).ok()?;
    Some(u32::from_le_bytes(out[28..32].try_into().unwrap()))
}

/// The drive letters of the volumes on disk `number`.
fn letters_on(number: u32) -> Vec<char> {
    // SAFETY: takes nothing.
    let drives = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|i| drives & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .filter(|&c| open_raw(&pnp::volume_path(c), false, false).ok().and_then(|f| disk_number_of(&f)) == Some(number))
        .collect()
}

/// A volume's label, if it is mounted and has one.
fn label(root: &Path) -> Option<String> {
    let root = wide(&root.display().to_string());
    let mut name = [0u16; 261];
    // SAFETY: `root` is NUL-terminated and `name` has the length given; the other outputs are optional.
    let ok = unsafe {
        GetVolumeInformationW(root.as_ptr(), name.as_mut_ptr(), name.len() as u32, null_mut(), null_mut(), null_mut(), null_mut(), 0)
    };
    Some(from_wide(&name)).filter(|n| ok != 0 && !n.is_empty())
}

/// A string property of a device node or interface, read by `get` into the buffer it is given.
fn property(get: impl Fn(*mut u32, *mut u8, *mut u32) -> u32) -> Option<String> {
    let mut buf = vec![0u8; 512];
    loop {
        let (mut kind, mut size) = (0u32, buf.len() as u32);
        match get(&mut kind, buf.as_mut_ptr(), &mut size) {
            CR_SUCCESS => {
                let units: Vec<u16> = buf[..size as usize].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                return Some(from_wide(&units)).filter(|s| !s.is_empty());
            }
            CR_BUFFER_SMALL if (size as usize) > buf.len() => buf.resize(size as usize, 0),
            _ => return None,
        }
    }
}

fn node_property(node: u32, key: &DEVPROPKEY) -> Option<String> {
    // SAFETY: the buffer and its size come from `property`, which keeps them consistent.
    property(|kind, buf, size| unsafe { CM_Get_DevNode_PropertyW(node, key, kind, buf, size, 0) })
}

/// The devices from the one with instance ID `id` up to the root.
fn chain(id: &str) -> Vec<Node> {
    let mut node = 0u32;
    let id = wide(id);
    // SAFETY: `id` is NUL-terminated.
    if unsafe { CM_Locate_DevNodeW(&mut node, id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
        return Vec::new();
    }
    let mut out = Vec::new();
    while out.len() < 16 {
        let mut buf = [0u16; 512];
        // SAFETY: `buf` has the length given.
        if unsafe { CM_Get_Device_IDW(node, buf.as_mut_ptr(), buf.len() as u32, 0) } != CR_SUCCESS {
            break;
        }
        out.push(Node { id: from_wide(&buf), name: node_property(node, &DEVPKEY_Device_BusReportedDeviceDesc) });
        let mut parent = 0u32;
        // SAFETY: plain values.
        if unsafe { CM_Get_Parent(&mut parent, node, 0) } != CR_SUCCESS {
            break;
        }
        node = parent;
    }
    out
}

/// The present disks' interface paths, which open them for questions.
fn disk_interfaces() -> Result<Vec<Vec<u16>>, String> {
    loop {
        let mut len = 0u32;
        // SAFETY: the GUID is a constant and no device ID narrows the list.
        let cr = unsafe { CM_Get_Device_Interface_List_SizeW(&mut len, &GUID_DEVINTERFACE_DISK, null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) };
        if cr != CR_SUCCESS {
            return Err(format!("Windows didn't list its disks (CONFIGRET {cr})"));
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` has the length given.
        match unsafe { CM_Get_Device_Interface_ListW(&GUID_DEVINTERFACE_DISK, null(), buf.as_mut_ptr(), len, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) } {
            CR_SUCCESS => {
                return Ok(buf.split(|&c| c == 0).filter(|s| !s.is_empty()).map(|s| s.iter().copied().chain([0]).collect()).collect())
            }
            // A disk arrived between the two calls.
            CR_BUFFER_SMALL => continue,
            cr => return Err(format!("Windows didn't list its disks (CONFIGRET {cr})")),
        }
    }
}

/// The present disks with their numbers and devices.
fn disks() -> Result<Vec<PnpDisk>, String> {
    let mut out = Vec::new();
    for iface in disk_interfaces()? {
        let Some(number) = open_raw(&from_wide(&iface), false, false).ok().and_then(|f| disk_number_of(&f)) else { continue };
        // SAFETY: `iface` is NUL-terminated, and the buffer comes from `property`.
        let id = property(|kind, buf, size| unsafe {
            CM_Get_Device_Interface_PropertyW(iface.as_ptr(), &DEVPKEY_Device_InstanceId, kind, buf, size, 0)
        });
        out.push(PnpDisk { number, chain: id.map(|id| chain(&id)).unwrap_or_default() });
    }
    Ok(out)
}

fn number(bsd: &str) -> Result<u32, String> {
    pnp::disk_number(bsd).ok_or_else(|| format!("{bsd} is not a disk; name it as PhysicalDriveN"))
}

/// The USB device that the disk `bsd`, such as `PhysicalDrive2`, sits under, or `None` if it is not a USB disk.
pub fn identity(bsd: &str) -> Result<Option<Identity>, String> {
    let n = number(bsd)?;
    Ok(disks()?.into_iter().find(|d| d.number == n).and_then(|d| pnp::usb_in(&d.chain)).map(|(id, _)| id))
}

impl Computer for Windows {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
        Ok(pnp::ipods_in(&disks()?))
    }

    fn describe(&self, disk: &UsbDisk) -> Described {
        let Some(n) = pnp::disk_number(&disk.bsd) else { return Described::default() };
        let mount = mount_point(&disk.bsd);
        let read = |p: &str| mount.as_ref().and_then(|m| std::fs::read(m.join(p)).ok());
        Described {
            size: disk_size(n).unwrap_or(0),
            name: read("iPod_Control/iTunes/iTunesDB").and_then(|db| ipod_name(&db)).or_else(|| mount.as_deref().and_then(label)),
            software: read("iPod_Control/Device/SysInfo").and_then(|s| software_version(&String::from_utf8_lossy(&s))),
            rainbos: mount.as_deref().and_then(volume::version),
        }
    }

    fn open(&self, disk: &UsbDisk, size: u64) -> Result<Box<dyn BlockDevice>, String> {
        let path = pnp::disk_path(number(&disk.bsd)?);
        let file = open_all(&[path], false)?.remove(0);
        Ok(Box::new(FileDevice::new(file, 0, size)))
    }
}

/// Where the disk `bsd`'s music volume is mounted, such as `E:\`, if it is.
pub fn mount_point(bsd: &str) -> Option<PathBuf> {
    let n = pnp::disk_number(bsd)?;
    letters_on(n).into_iter().map(|c| PathBuf::from(format!("{c}:\\"))).find(|p| p.is_dir())
}

/// The volumes locked and dismounted for a write, by disk. Each stays locked while its handle is open.
static LOCKED: Mutex<Vec<(String, Vec<File>)>> = Mutex::new(Vec::new());

fn locked() -> std::sync::MutexGuard<'static, Vec<(String, Vec<File>)>> {
    LOCKED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Unlocks the volumes of disk `bsd` that a write locked, so Windows mounts them again the next time they are used.
pub fn mount_disk(bsd: &str) -> Result<(), String> {
    let volumes: Vec<File> = {
        let mut held = locked();
        let mine: Vec<_> = held.iter().enumerate().filter(|(_, (d, _))| d == bsd).map(|(i, _)| i).collect();
        mine.into_iter().rev().flat_map(|i| held.remove(i).1).collect()
    };
    for v in &volumes {
        let _ = ioctl(v, FSCTL_UNLOCK_VOLUME, &mut []);
    }
    Ok(())
}

/// How long a write waits for whatever has the music volume open to let it go.
const LOCK_WAIT: Duration = Duration::from_secs(5);

/// Locks a volume so nothing else uses it, then dismounts it, so Windows writes nothing to it while the firmware
/// area is written.
fn lock_and_dismount(volume: &File) -> Result<(), String> {
    let step = Duration::from_millis(250);
    let mut waited = Duration::ZERO;
    while let Err(e) = ioctl(volume, FSCTL_LOCK_VOLUME, &mut []) {
        if waited >= LOCK_WAIT {
            return Err(match e.raw_os_error().map(|c| c as u32) {
                Some(pnp::ERROR_ACCESS_DENIED) => pnp::VOLUME_IN_USE.to_string(),
                _ => format!("its music volume couldn't be locked: {e}"),
            });
        }
        std::thread::sleep(step);
        waited += step;
    }
    ioctl(volume, FSCTL_DISMOUNT_VOLUME, &mut []).map(|_| ()).map_err(|e| format!("its music volume couldn't be dismounted: {e}"))
}

/// Opens the firmware area of the whole disk `bsd`, such as `PhysicalDrive2`, asking the person for administrator
/// permission unless the installer already has it, and returns it with the start of the disk, its partition table. The
/// area is the model entry's MBR entry or the Apple_MDFW partition, as `recognise::firmware_partition` finds it, and
/// nothing outside it can be reached through the device returned. For writing, the disk's music volumes are locked and
/// dismounted first, and `mount_disk` lets them go again; a failed open lets them go at once.
pub fn open_firmware(bsd: &str, model: &Model, write: bool) -> Result<(FileDevice, Vec<u8>), String> {
    let n = number(bsd)?;
    let raw = pnp::disk_path(n);
    let letters = if write { letters_on(n) } else { Vec::new() };
    let mut paths = vec![raw.clone()];
    paths.extend(letters.iter().map(|&c| pnp::volume_path(c)));
    let mut files = open_all(&paths, write)?;
    let whole = files.remove(0);
    let mut volumes = Vec::new();
    for v in files {
        if let Err(e) = lock_and_dismount(&v) {
            for done in &volumes {
                let _ = ioctl(done, FSCTL_UNLOCK_VOLUME, &mut []);
            }
            return Err(e);
        }
        volumes.push(v);
    }
    if write {
        locked().push((bsd.to_string(), volumes));
    }
    let opened = (|| {
        let head = disk::read_head(&whole).map_err(|e| format!("{raw}: {e}"))?;
        let p = firmware_partition(&head, model, write).map_err(|e| format!("{raw}: {e}"))?;
        let dev = disk::open_partition(whole, &p, model.sector_size).map_err(|e| format!("{raw}: {e}"))?;
        Ok((dev, head))
    })();
    if opened.is_err() && write {
        let _ = mount_disk(bsd);
    }
    opened
}

/// Opens `paths`, disks and volumes, for reading or for reading and writing: directly when the installer runs as
/// administrator, otherwise through an elevated copy of the installer, which asks the person first.
fn open_all(paths: &[String], write: bool) -> Result<Vec<File>, String> {
    let direct: io::Result<Vec<File>> = paths.iter().map(|p| open_raw(p, true, write)).collect();
    match direct {
        Ok(files) => Ok(files),
        Err(e) if e.raw_os_error() == Some(pnp::ERROR_ACCESS_DENIED as i32) => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            open_with_helper(&exe, true, paths, write)
        }
        Err(e) => Err(pnp::refused(e.raw_os_error().unwrap_or(0) as u32, write, &e.to_string())),
    }
}

/// Opens `paths` through `helper`, a copy of the installer, which calls `serve_elevated` first thing: started through
/// User Account Control when `elevate` is set, which asks the person, or started plainly, which only an installer
/// already running as administrator has a use for. The helper hands its handles to this process, and writes their
/// values to a pipe whose writing end it takes from this process too.
pub fn open_with_helper(helper: &Path, elevate: bool, paths: &[String], write: bool) -> Result<Vec<File>, String> {
    let (mut reader, writer) = io::pipe().map_err(|e| e.to_string())?;
    let req = HelperRequest {
        parent: std::process::id(),
        reply: writer.as_raw_handle() as usize,
        write,
        paths: paths.to_vec(),
    };
    let args = pnp::helper_args(&req);
    let code = if elevate {
        run_elevated(helper, &pnp::command_line(&args)).map_err(|code| pnp::refused(code, write, &os_words(code)))?
    } else {
        let status = std::process::Command::new(helper).args(&args).status().map_err(|e| e.to_string())?;
        status.code().unwrap_or(-1) as u32
    };
    // The helper has exited, so with this end closed too the pipe ends after what it wrote.
    drop(writer);
    let mut text = String::new();
    let _ = reader.read_to_string(&mut text);
    if code != 0 {
        return Err(pnp::refused(code, write, &os_words(code)));
    }
    let handles = pnp::handles_in(&text, paths.len()).ok_or("the administrator copy of the installer gave no disk")?;
    // SAFETY: the helper duplicated each handle into this process for it alone, and nothing else owns them.
    Ok(handles.into_iter().map(|h| unsafe { File::from_raw_handle(h as RawHandle) }).collect())
}

fn os_words(code: u32) -> String {
    io::Error::from_raw_os_error(code as i32).to_string()
}

/// How long the elevated copy may take, from the prompt to its exit.
const HELPER_WAIT_MS: u32 = 10 * 60 * 1000;

/// Starts `exe` with `params` as administrator through User Account Control and waits for its exit code, or
/// returns Windows' error, which is `ERROR_CANCELLED` when the person declined.
fn run_elevated(exe: &Path, params: &str) -> Result<u32, u32> {
    let (verb, file, params) = (wide("runas"), wide(&exe.display().to_string()), wide(params));
    // SAFETY: every string is NUL-terminated and outlives the call, and the process handle is closed here.
    unsafe {
        let com = CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
        let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
        info.fMask = SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
        info.hwnd = GetForegroundWindow();
        info.lpVerb = verb.as_ptr();
        info.lpFile = file.as_ptr();
        info.lpParameters = params.as_ptr();
        info.nShow = SW_HIDE;
        let started = ShellExecuteExW(&mut info);
        let err = GetLastError();
        if com >= 0 {
            CoUninitialize();
        }
        if started == 0 || info.hProcess.is_null() {
            return Err(if err == 0 { pnp::ERROR_CANCELLED } else { err });
        }
        let waited = WaitForSingleObject(info.hProcess, HELPER_WAIT_MS);
        let mut code = 0u32;
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        if waited != WAIT_OBJECT_0 {
            return Err(WAIT_TIMEOUT);
        }
        if got == 0 {
            return Err(GetLastError());
        }
        Ok(code)
    }
}

/// When this process is the elevated copy, `HELPER_FLAG` first among its arguments, does what it asks and exits
/// with 0 or Windows' error. Otherwise returns at once. The app and the command line call this first thing.
pub fn serve_elevated() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(req) = pnp::helper_request(&args) else { return };
    const ERROR_INVALID_PARAMETER: u32 = 87;
    let code = match req {
        Ok(r) if r.paths.iter().all(|p| pnp::raw_path_allowed(p)) => serve(&r),
        _ => ERROR_INVALID_PARAMETER,
    };
    std::process::exit(code as i32);
}

/// Checks the request before opening anything as administrator: the process that asked must be this same program,
/// and every path must be a supported iPod's disk or a volume on one, as the installer judges a player that arrives.
/// So another program can't use this one's prompt to reach any other disk.
fn serve(r: &HelperRequest) -> u32 {
    // SAFETY: plain values; the handle is closed below.
    let parent = unsafe { OpenProcess(PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION, 0, r.parent) };
    if parent.is_null() {
        // SAFETY: takes nothing.
        return match unsafe { GetLastError() } {
            pnp::ERROR_ACCESS_DENIED => pnp::HELPER_OTHER_ACCOUNT,
            e => e,
        };
    }
    let result = if !is_this_program(parent) {
        Err(pnp::HELPER_NOT_INSTALLER)
    } else if !r.paths.iter().all(|p| on_supported_ipod(p)) {
        Err(pnp::HELPER_NOT_IPOD)
    } else {
        hand_over(parent, r)
    };
    // SAFETY: opened above.
    unsafe { CloseHandle(parent) };
    result.err().unwrap_or(0)
}

/// Whether `process` runs the same program file as this one.
fn is_this_program(process: HANDLE) -> bool {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` has the length given, and `len` is updated to the length written.
    if unsafe { QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) } == 0 {
        return false;
    }
    let theirs = String::from_utf16_lossy(&buf[..len as usize]);
    std::env::current_exe().is_ok_and(|mine| pnp::same_program(&theirs, &mine.display().to_string()))
}

/// Whether `path`, a whole disk or a volume, is on a disk whose USB identity belongs to a listed model.
fn on_supported_ipod(path: &str) -> bool {
    let number = pnp::disk_number(path).or_else(|| open_raw(path, false, false).ok().and_then(|f| disk_number_of(&f)));
    number.is_some_and(|n| {
        identity(&pnp::disk_name(n)).ok().flatten().is_some_and(|id| !by_usb(&id, &model::all()).is_empty())
    })
}

/// Opens the request's paths, hands each handle to `parent`, and writes their values through the reply handle,
/// taken from `parent`. A failure closes, in `parent`, every handle already given.
fn hand_over(parent: HANDLE, r: &HelperRequest) -> Result<(), u32> {
    // SAFETY: takes nothing.
    let last = || unsafe { GetLastError() };
    let mut reply: HANDLE = null_mut();
    // SAFETY: both process handles are open, and the duplicate is owned by `reply_file` below.
    if unsafe { DuplicateHandle(parent, r.reply as HANDLE, GetCurrentProcess(), &mut reply, 0, 0, DUPLICATE_SAME_ACCESS) } == 0 {
        return Err(last());
    }
    // SAFETY: duplicated just now, for this process alone.
    let mut reply_file = unsafe { File::from_raw_handle(reply as RawHandle) };
    let mut given: Vec<HANDLE> = Vec::new();
    let result = (|| {
        for p in &r.paths {
            let f = open_raw(p, true, r.write).map_err(|e| e.raw_os_error().unwrap_or(1) as u32)?;
            let mut theirs: HANDLE = null_mut();
            // SAFETY: both process handles are open, and `f` stays open until the duplicate exists.
            let ok = unsafe {
                DuplicateHandle(GetCurrentProcess(), f.as_raw_handle() as HANDLE, parent, &mut theirs, 0, 0, DUPLICATE_SAME_ACCESS)
            };
            if ok == 0 {
                return Err(last());
            }
            given.push(theirs);
        }
        let text = pnp::reply_text(&given.iter().map(|&h| h as usize).collect::<Vec<_>>());
        reply_file.write_all(text.as_bytes()).map_err(|e| e.raw_os_error().unwrap_or(1) as u32)
    })();
    if result.is_err() {
        for &h in &given {
            // SAFETY: closes, in the parent, a handle this process gave it and it never learned of.
            unsafe { DuplicateHandle(parent, h, null_mut::<c_void>(), null_mut(), 0, 0, DUPLICATE_CLOSE_SOURCE) };
        }
    }
    result
}

/// A player in disk mode, as an install opens it: the firmware area for writing, then the music volume.
pub struct WinDisk {
    bsd: String,
    model: Model,
    unmounted: bool,
    scratch: bool,
    /// The start of the disk, as `open_firmware` read it.
    head: Option<Vec<u8>>,
}

/// How long an install waits for the music volume to mount again after the write.
const MOUNT_WAIT: Duration = Duration::from_secs(20);

impl WinDisk {
    pub fn new(bsd: &str, model: Model) -> WinDisk {
        WinDisk { bsd: bsd.to_string(), model, unmounted: false, scratch: false, head: None }
    }

    /// A scratch virtual disk standing in for an iPod in a test. Opening it refuses any disk that isn't a VHD under
    /// 1 GB, so it can't reach a real one.
    #[doc(hidden)]
    pub fn scratch(bsd: &str, model: Model) -> WinDisk {
        let mut disk = WinDisk::new(bsd, model);
        disk.scratch = true;
        disk
    }
}

impl Disk for WinDisk {
    fn name(&self) -> String {
        self.bsd.clone()
    }

    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        // The disk was named when the player arrived, and Windows may give its number to another disk since.
        if self.scratch {
            let n = number(&self.bsd)?;
            let (bus, size) = (bus_type(n).unwrap_or(0), disk_size(n).unwrap_or(0));
            if !pnp::is_scratch(bus, size) {
                return Err(format!("{} is not a scratch virtual disk (bus type {bus}, {size} bytes)", self.bsd));
            }
        } else if !identity(&self.bsd)?.is_some_and(|id| supported(&id, &self.model)) {
            return Err(format!("{} is no longer the {}", self.bsd, self.model.name));
        }
        let (dev, head) = open_firmware(&self.bsd, &self.model, true)?;
        self.unmounted = true;
        self.head = Some(head.clone());
        Ok((Box::new(dev), Some(head)))
    }

    /// Windows mounts no volume on an Apple-partitioned disk, so the installer writes its HFS+ volume itself,
    /// through the raw disk, keeping the redo file of a volume with no journal in the state folder. It does so only
    /// for a disk it already knows has an Apple partition map: from the start of the disk `open_firmware` read, or
    /// else from a read-only open that asks for no permission. Any other disk is the folder `volume` gives, waited
    /// for as before, so a Windows-formatted player is opened as it always was.
    fn open_volume(&mut self) -> Result<Box<dyn player_volume::Volume + Send>, String> {
        let raw = number(&self.bsd).map(pnp::disk_path);
        let head = match (&self.head, &raw) {
            (Some(h), _) => Some(h.clone()),
            (None, Ok(raw)) => open_raw(raw, true, false).ok().and_then(|f| disk::read_head(&f).ok()),
            (None, Err(_)) => None,
        };
        let Some(Ok(p)) = head.as_deref().and_then(player_volume::hfs::partition) else {
            return self.volume().map(|p| Box::new(p) as Box<dyn player_volume::Volume + Send>);
        };
        let raw = raw?;
        let whole = open_all(std::slice::from_ref(&raw), true)?.remove(0);
        let redo = crate::intent::state_dir();
        std::fs::create_dir_all(&redo).map_err(|e| format!("{}: {e}", redo.display()))?;
        let (v, _) = player_volume::hfs::Hfs::open(Box::new(disk::partition_device(whole, &p)), &self.bsd, &redo)?;
        Ok(Box::new(v))
    }

    fn volume(&mut self) -> Result<PathBuf, String> {
        mount_disk(&self.bsd)?;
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

    fn eject(&mut self) -> Result<(), String> {
        let n = number(&self.bsd)?;
        let disk = disks()?
            .into_iter()
            .find(|d| d.number == n)
            .ok_or_else(|| format!("{} is no longer connected", self.bsd))?;
        // Prefer the USB parent device node for safe removal; fall back to the disk node itself.
        let target_id = disk
            .chain
            .iter()
            .find(|node| node.id.to_ascii_uppercase().starts_with("USB\\"))
            .or_else(|| disk.chain.first())
            .map(|node| node.id.as_str())
            .ok_or_else(|| format!("Windows couldn't locate {} to eject it", self.bsd))?;
        let wide_id = wide(target_id);
        let mut devnode = 0u32;
        // SAFETY: `wide_id` is NUL-terminated.
        if unsafe { CM_Locate_DevNodeW(&mut devnode, wide_id.as_ptr(), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS {
            return Err(format!(
                "Windows couldn't locate your iPod to eject it. It is still mounted; eject it in File Explorer before unplugging."
            ));
        }
        let mut last_veto = String::new();
        for attempt in 0..5 {
            let mut veto_type = 0i32;
            let mut veto_buf = [0u16; 260];
            // SAFETY: `veto_buf` has the length given.
            let cr = unsafe {
                CM_Request_Device_EjectW(devnode, &mut veto_type, veto_buf.as_mut_ptr(), veto_buf.len() as u32, 0)
            };
            if cr == CR_SUCCESS {
                self.unmounted = false;
                return Ok(());
            }
            if cr == CR_REMOVE_VETOED {
                last_veto = from_wide(&veto_buf);
                if attempt < 4 {
                    std::thread::sleep(Duration::from_secs(2));
                    continue;
                }
                let who = if last_veto.is_empty() {
                    "A program is using your iPod".to_string()
                } else {
                    format!("{last_veto} is using your iPod")
                };
                return Err(format!(
                    "{who}, so Windows couldn't eject it. Close any files open on it and try again, \
                     or eject it in File Explorer before unplugging."
                ));
            }
            return Err(format!(
                "Windows couldn't eject your iPod (CONFIGRET {cr}). It is still mounted; \
                 eject it in File Explorer before unplugging."
            ));
        }
        Err("Windows couldn't eject your iPod. It is still mounted; eject it in File Explorer before unplugging.".into())
    }
}

impl Drop for WinDisk {
    /// An install that stopped after dismounting leaves the music volume as it found it.
    fn drop(&mut self) {
        if self.unmounted {
            let _ = mount_disk(&self.bsd);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The handover itself, into this process, on the scratch disk `RAINBOW_SCRATCH_DISK` names, which this process
    /// can open as administrator. `serve` refuses that disk, which is not an iPod, before it gets here.
    #[test]
    fn hands_an_open_disk_and_its_handle_value_to_the_asking_process() {
        let Ok(name) = std::env::var("RAINBOW_SCRATCH_DISK") else {
            eprintln!("skipped: set RAINBOW_SCRATCH_DISK");
            return;
        };
        let path = pnp::disk_path(pnp::disk_number(&name).unwrap());
        assert!(!on_supported_ipod(&path));
        let (mut reader, writer) = io::pipe().unwrap();
        let req = HelperRequest { parent: std::process::id(), reply: writer.as_raw_handle() as usize, write: false, paths: vec![path] };
        // SAFETY: plain values; closed below.
        let me = unsafe { OpenProcess(PROCESS_DUP_HANDLE | PROCESS_QUERY_LIMITED_INFORMATION, 0, req.parent) };
        assert!(is_this_program(me));
        hand_over(me, &req).unwrap();
        // SAFETY: opened above.
        unsafe { CloseHandle(me) };
        drop(writer);
        let mut text = String::new();
        reader.read_to_string(&mut text).unwrap();
        let handle = pnp::handles_in(&text, 1).unwrap()[0];
        // SAFETY: duplicated into this process for this test alone.
        let disk = unsafe { File::from_raw_handle(handle as RawHandle) };
        assert_eq!(disk::read_sector0(&disk).unwrap()[510..], [0x55, 0xaa]);
    }
}
