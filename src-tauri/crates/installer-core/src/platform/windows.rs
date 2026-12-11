//! Windows behind `watch::Computer` and `install::Disk`: attached iPods from Plug and Play, a disk's size and its
//! volumes' drive letters from the storage drivers, the player's name and version from its music volume, and the
//! raw disk opened for reading, or with its music volume locked and dismounted for writing. The parsing is in
//! `pnp`, apart from the system calls, so it is tested on every system.
//!
//! Opening `\\.\PhysicalDriveN` takes administrator rights, and the installer runs without them. When an open is
//! refused, the installer starts a copy of itself through User Account Control, which asks the person, opens the
//! disk and volumes as administrator, hands the open handles to this process, and exits, much as `authopen` does
//! on the Mac. Each open is one prompt, and an installer that already runs as administrator opens directly.

use super::pnp::{self, HelperRequest, Node, PnpDisk};
use crate::install::Disk;
use crate::model::Model;
use crate::recognise::{ipod_name, software_version, supported};
use crate::usb::Identity;
use crate::volume;
use crate::watch::{Computer, Described, UsbDisk};
use injector::{disk, BlockDevice, FileDevice};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, RawHandle};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::Duration;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_IDW, CM_Get_Device_Interface_ListW, CM_Get_Device_Interface_List_SizeW,
    CM_Get_Device_Interface_PropertyW, CM_Get_Parent, CM_Locate_DevNodeW, CM_GET_DEVICE_INTERFACE_LIST_PRESENT,
    CM_LOCATE_DEVNODE_NORMAL, CR_BUFFER_SMALL, CR_SUCCESS,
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
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_STORAGE_GET_DEVICE_NUMBER,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, WaitForSingleObject, PROCESS_DUP_HANDLE,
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
    let mut returned = 0u32;
    // SAFETY: the handle is open while `f` lives, and `out` has the length given.
    let ok = unsafe {
        DeviceIoControl(
            f.as_raw_handle() as HANDLE,
            code,
            null(),
            0,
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
/// permission unless the installer already has it, and returns it with the disk's sector 0. The area is the model
/// entry's MBR entry, and nothing outside it can be reached through the device returned. For writing, the disk's
/// music volumes are locked and dismounted first, and `mount_disk` lets them go again; a failed open lets them go
/// at once.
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
        let sector0 = disk::read_sector0(&whole).map_err(|e| format!("{raw}: {e}"))?;
        let parts = disk::mbr_partitions(&sector0).ok_or_else(|| format!("{raw} has no master boot record"))?;
        let p = parts[model.firmware_partition];
        if p.kind != 0 || p.sectors == 0 {
            return Err(format!(
                "{raw} has no firmware partition in MBR entry {}, where the {} keeps it",
                model.firmware_partition, model.name
            ));
        }
        Ok((disk::partition_device(whole, &p), sector0))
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

static REPLIES: AtomicU32 = AtomicU32::new(0);

/// Opens `paths` through `helper`, a copy of the installer, which calls `serve_elevated` first thing: started through
/// User Account Control when `elevate` is set, which asks the person, or started plainly, which only an installer
/// already running as administrator has a use for, as in a test. The helper hands its handles to this process.
pub fn open_with_helper(helper: &Path, elevate: bool, paths: &[String], write: bool) -> Result<Vec<File>, String> {
    let dir = crate::intent::state_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let pid = std::process::id();
    let reply = dir.join(format!("open-{pid}-{}.txt", REPLIES.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_file(&reply);
    let args = pnp::helper_args(&HelperRequest { parent: pid, reply: reply.clone(), write, paths: paths.to_vec() });
    let code = if elevate {
        run_elevated(helper, &pnp::command_line(&args)).map_err(|code| pnp::refused(code, write, &os_words(code)))?
    } else {
        let status = std::process::Command::new(helper).args(&args).status().map_err(|e| e.to_string())?;
        status.code().unwrap_or(-1) as u32
    };
    let text = std::fs::read_to_string(&reply).unwrap_or_default();
    let _ = std::fs::remove_file(&reply);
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

fn serve(r: &HelperRequest) -> u32 {
    // SAFETY: plain values; the handle is closed below.
    let parent = unsafe { OpenProcess(PROCESS_DUP_HANDLE, 0, r.parent) };
    if parent.is_null() {
        // SAFETY: takes nothing.
        return unsafe { GetLastError() };
    }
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
                // SAFETY: takes nothing.
                return Err(unsafe { GetLastError() });
            }
            given.push(theirs);
        }
        let text = pnp::reply_text(&given.iter().map(|&h| h as usize).collect::<Vec<_>>());
        std::fs::write(&r.reply, text).map_err(|e| e.raw_os_error().unwrap_or(1) as u32)
    })();
    if result.is_err() {
        for &h in &given {
            // SAFETY: closes, in the parent, a handle this process gave it and it never learned of.
            unsafe { DuplicateHandle(parent, h, null_mut::<c_void>(), null_mut(), 0, 0, DUPLICATE_CLOSE_SOURCE) };
        }
    }
    // SAFETY: opened above.
    unsafe { CloseHandle(parent) };
    result.err().unwrap_or(0)
}

/// A player in disk mode, as an install opens it: the firmware area for writing, then the music volume.
pub struct WinDisk {
    bsd: String,
    model: Model,
    unmounted: bool,
    check_usb: bool,
}

/// How long an install waits for the music volume to mount again after the write.
const MOUNT_WAIT: Duration = Duration::from_secs(20);

impl WinDisk {
    pub fn new(bsd: &str, model: Model) -> WinDisk {
        WinDisk { bsd: bsd.to_string(), model, unmounted: false, check_usb: true }
    }

    /// A disk that is not a USB iPod, such as a scratch virtual disk in a test. Never give it an iPod or any disk
    /// that holds something to keep: nothing checks it before writing.
    pub fn scratch(bsd: &str, model: Model) -> WinDisk {
        let mut disk = WinDisk::new(bsd, model);
        disk.check_usb = false;
        disk
    }
}

impl Disk for WinDisk {
    fn name(&self) -> String {
        self.bsd.clone()
    }

    fn open_firmware(&mut self) -> Result<(Box<dyn BlockDevice>, Option<Vec<u8>>), String> {
        // The disk was named when the player arrived, and Windows may give its number to another disk since.
        if self.check_usb && !identity(&self.bsd)?.is_some_and(|id| supported(&id, &self.model)) {
            return Err(format!("{} is no longer the {}", self.bsd, self.model.name));
        }
        let (dev, sector0) = open_firmware(&self.bsd, &self.model, true)?;
        self.unmounted = true;
        Ok((Box::new(dev), Some(sector0)))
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
}

impl Drop for WinDisk {
    /// An install that stopped after dismounting leaves the music volume as it found it.
    fn drop(&mut self) {
        if self.unmounted {
            let _ = mount_disk(&self.bsd);
        }
    }
}
