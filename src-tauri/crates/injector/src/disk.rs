//! A whole disk's master boot record and partitions, and on macOS raw disk access through `/usr/libexec/authopen`,
//! which asks the person for permission and passes back an open descriptor over a socketpair, so nothing runs as
//! root and nothing is chmod'd. Each open is one prompt, and the descriptor is closed as soon as its work is done.

use crate::{FileDevice, SECTOR};
use std::fs::File;
use std::io;
#[cfg(target_os = "macos")]
use std::os::fd::{FromRawFd, RawFd};
#[cfg(target_os = "macos")]
use std::process::{Command, Stdio};

/// Opens `path`, such as `/dev/rdisk4`, read-only or for reading and writing, through `authopen`.
#[cfg(target_os = "macos")]
pub fn authopen(path: &str, write: bool) -> io::Result<File> {
    let mut pair = [0 as RawFd; 2];
    // SAFETY: `pair` has room for the two descriptors socketpair writes.
    if unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_STREAM, 0, pair.as_mut_ptr()) } != 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: both descriptors were just created and are owned here.
    let (ours, theirs) = unsafe { (File::from_raw_fd(pair[0]), File::from_raw_fd(pair[1])) };
    let flags = if write { libc::O_RDWR } else { libc::O_RDONLY };
    let mut cmd = Command::new("/usr/libexec/authopen");
    cmd.arg("-stdoutpipe");
    if write {
        cmd.arg("-w");
    }
    let mut child = cmd
        .args(["-o", &flags.to_string(), path])
        .stdin(Stdio::null())
        .stdout(Stdio::from(theirs))
        .spawn()?;
    let received = receive_descriptor(&ours);
    let status = child.wait()?;
    match received {
        // SAFETY: the descriptor arrived through SCM_RIGHTS and nothing else owns it.
        Some(fd) => Ok(unsafe { File::from_raw_fd(fd) }),
        None => Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("authopen gave no descriptor for {path} ({status}): permission declined or unavailable"),
        )),
    }
}

#[cfg(target_os = "macos")]
fn receive_descriptor(sock: &File) -> Option<RawFd> {
    use std::os::fd::AsRawFd;
    let mut data = [0u8; 4096];
    let mut control = [0u64; 16];
    let mut iov = libc::iovec { iov_base: data.as_mut_ptr().cast(), iov_len: data.len() };
    // SAFETY: msghdr is plain data, and every pointer set in it outlives the recvmsg call.
    let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
    msg.msg_iov = &mut iov;
    msg.msg_iovlen = 1;
    msg.msg_control = control.as_mut_ptr().cast();
    msg.msg_controllen = std::mem::size_of_val(&control) as libc::socklen_t;
    // SAFETY: as above; the CMSG macros walk only within msg_controllen.
    unsafe {
        if libc::recvmsg(sock.as_raw_fd(), &mut msg, 0) <= 0 {
            return None;
        }
        let mut c = libc::CMSG_FIRSTHDR(&msg);
        while !c.is_null() {
            if (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                return Some(std::ptr::read_unaligned(libc::CMSG_DATA(c) as *const RawFd));
            }
            c = libc::CMSG_NXTHDR(&msg, c);
        }
    }
    None
}

/// One entry of a master boot record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Partition {
    pub kind: u8,
    pub start_lba: u32,
    pub sectors: u32,
}

/// The four primary entries of the MBR in sector 0, or `None` without the `55 aa` signature.
pub fn mbr_partitions(sector0: &[u8]) -> Option<[Partition; 4]> {
    if sector0.len() < SECTOR || sector0[510..512] != [0x55, 0xaa] {
        return None;
    }
    let entry = |n: usize| {
        let e = &sector0[0x1be + n * 16..0x1be + n * 16 + 16];
        Partition {
            kind: e[4],
            start_lba: u32::from_le_bytes(e[8..12].try_into().unwrap()),
            sectors: u32::from_le_bytes(e[12..16].try_into().unwrap()),
        }
    };
    Some([entry(0), entry(1), entry(2), entry(3)])
}

/// Reads sector 0 of an open disk.
pub fn read_sector0(disk: &File) -> io::Result<Vec<u8>> {
    let mut s = vec![0u8; SECTOR];
    crate::read_exact_at(disk, &mut s, 0)?;
    Ok(s)
}

/// A device over one partition of an open disk.
pub fn partition_device(disk: File, p: &Partition) -> FileDevice {
    FileDevice::new(disk, p.start_lba as u64 * SECTOR as u64, p.sectors as u64 * SECTOR as u64)
}

/// Unmounts or mounts every volume of a disk such as `disk4`, through `diskutil`.
#[cfg(target_os = "macos")]
pub fn diskutil(verb: &str, disk: &str) -> io::Result<()> {
    let out = Command::new("/usr/sbin/diskutil").args([verb, disk]).output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "diskutil {verb} {disk}: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

