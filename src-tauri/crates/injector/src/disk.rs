//! A whole disk's partition table, a master boot record or an Apple partition map, and its partitions, and on macOS raw disk access through `/usr/libexec/authopen`,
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

/// How much of the start of a disk holds its partition table: the MBR in sector 0, or an Apple partition map,
/// whose driver descriptor and 63 entries of 512 bytes fill sectors 0 to 63.
pub const HEAD: usize = 64 * SECTOR;

/// Reads the first `HEAD` bytes of an open disk.
pub fn read_head(disk: &File) -> io::Result<Vec<u8>> {
    let mut s = vec![0u8; HEAD];
    crate::read_exact_at(disk, &mut s, 0)?;
    Ok(s)
}

/// One entry of an Apple partition map, its start and length counted in the map's blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MapEntry {
    /// The partition's type, such as `Apple_MDFW`.
    pub kind: String,
    pub start: u32,
    pub blocks: u32,
}

/// An Apple partition map: the block size from the driver descriptor in sector 0, and the entries in the blocks
/// after it, the map's own entry included.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppleMap {
    pub block_size: u32,
    pub entries: Vec<MapEntry>,
}

impl AppleMap {
    /// The bytes from the start of the disk through the map's last entry.
    pub fn end(&self) -> usize {
        (1 + self.entries.len()) * self.block_size as usize
    }

    /// An entry as a partition in 512-byte sectors, or `None` when that doesn't fit in an MBR entry's fields.
    pub fn partition(&self, e: &MapEntry) -> Option<Partition> {
        let per_block = self.block_size / SECTOR as u32;
        Some(Partition { kind: 0, start_lba: e.start.checked_mul(per_block)?, sectors: e.blocks.checked_mul(per_block)? })
    }
}

fn be16(b: &[u8], at: usize) -> u32 {
    u16::from_be_bytes([b[at], b[at + 1]]) as u32
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

/// The Apple partition map at the start of a disk, or `None` when its sector 0 doesn't start `ER`. Sector 0 holds
/// the block size, big-endian, at `+2`; each block after it holds one entry starting `PM`, with the map's entry
/// count at `+4`, the partition's first block at `+8`, its length in blocks at `+12` and its type at `+48`, all
/// big-endian, as Apple's Inside Macintosh describes the map.
pub fn apple_map(head: &[u8]) -> Option<Result<AppleMap, String>> {
    if !head.starts_with(b"ER") || head.len() < 4 {
        return None;
    }
    let block_size = be16(head, 2);
    Some((|| {
        if block_size == 0 || block_size % SECTOR as u32 != 0 {
            return Err(format!("its Apple partition map gives a block size of {block_size} bytes"));
        }
        let bs = block_size as usize;
        let entry = |n: usize| head.get(n * bs..n * bs + 80).filter(|e| e.starts_with(b"PM"));
        let count = entry(1).map_or(0, |e| be32(e, 4)) as usize;
        if count == 0 {
            return Err("its Apple partition map has no entries".into());
        }
        if (1 + count) * bs > head.len() {
            return Err(format!("its Apple partition map has {count} entries, more than the installer reads"));
        }
        let entries = (1..=count)
            .map(|n| {
                let e = entry(n).ok_or_else(|| format!("entry {n} of its Apple partition map is not an entry"))?;
                let kind = &e[48..80];
                let kind = &kind[..kind.iter().position(|&b| b == 0).unwrap_or(kind.len())];
                Ok(MapEntry { kind: String::from_utf8_lossy(kind).into(), start: be32(e, 8), blocks: be32(e, 12) })
            })
            .collect::<Result<_, String>>()?;
        Ok(AppleMap { block_size, entries })
    })())
}

/// A made-up Apple partition map of `block_size`-byte blocks for tests: the driver descriptor and one entry per
/// (type, first block, blocks), the map's own first. Nothing else from a real map is in it.
pub fn synthetic_apple_map(block_size: u16, entries: &[(&str, u32, u32)]) -> Vec<u8> {
    let bs = block_size as usize;
    let mut m = vec![0u8; (1 + entries.len()) * bs];
    m[..2].copy_from_slice(b"ER");
    m[2..4].copy_from_slice(&block_size.to_be_bytes());
    for (n, &(kind, start, blocks)) in entries.iter().enumerate() {
        let e = &mut m[(1 + n) * bs..];
        e[..2].copy_from_slice(b"PM");
        e[4..8].copy_from_slice(&(entries.len() as u32).to_be_bytes());
        e[8..12].copy_from_slice(&start.to_be_bytes());
        e[12..16].copy_from_slice(&blocks.to_be_bytes());
        e[48..48 + kind.len()].copy_from_slice(kind.as_bytes());
    }
    m
}

/// A device over one partition of an open disk.
pub fn partition_device(disk: File, p: &Partition) -> FileDevice {
    FileDevice::new(disk, p.start_lba as u64 * SECTOR as u64, p.sectors as u64 * SECTOR as u64)
}

/// The logical block size the system reports for an open disk, or `None` for a plain file or where the installer
/// doesn't ask (Windows).
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn block_size(disk: &File) -> io::Result<Option<u32>> {
    use std::os::fd::AsRawFd;
    if disk.metadata()?.file_type().is_file() {
        return Ok(None);
    }
    #[cfg(target_os = "macos")]
    let request: libc::c_ulong = 0x4004_6418; // DKIOCGETBLOCKSIZE, _IOR('d', 24, uint32_t)
    #[cfg(target_os = "linux")]
    let request = libc::BLKSSZGET;
    let mut size: libc::c_int = 0;
    // SAFETY: both requests write one 32-bit integer through the pointer, which outlives the call.
    if unsafe { libc::ioctl(disk.as_raw_fd(), request, &mut size) } != 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Some(size as u32))
}

/// See the other systems' `block_size`: here the installer doesn't ask.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn block_size(_disk: &File) -> io::Result<Option<u32>> {
    Ok(None)
}

/// A device over one partition of an open disk, given the model's device block size, `block`. Refuses a disk
/// whose system-reported block size is another, since each image's data and every write follow the block size.
pub fn open_partition(disk: File, p: &Partition, block: u32) -> io::Result<FileDevice> {
    if let Some(reported) = block_size(&disk)?.filter(|&r| r != block) {
        return Err(io::Error::other(format!(
            "the disk reports {reported}-byte blocks, and this model's software is laid out for {block}-byte blocks"
        )));
    }
    Ok(partition_device(disk, p))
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


#[cfg(test)]
mod tests {
    use super::*;

    fn head(map: Vec<u8>) -> Vec<u8> {
        let mut h = map;
        h.resize(HEAD, 0);
        h
    }

    #[test]
    fn reads_an_apple_partition_map() {
        let h = head(synthetic_apple_map(512, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)]));
        let map = apple_map(&h).unwrap().unwrap();
        assert_eq!(map.block_size, 512);
        assert_eq!(map.end(), 4 * 512);
        let kinds: Vec<&str> = map.entries.iter().map(|e| e.kind.as_str()).collect();
        assert_eq!(kinds, ["Apple_partition_map", "Apple_MDFW", "Apple_HFS"]);
        assert_eq!(map.partition(&map.entries[1]), Some(Partition { kind: 0, start_lba: 64, sectors: 80_262 }));
    }

    #[test]
    fn counts_a_2048_byte_maps_blocks_in_its_own_block_size() {
        let h = head(synthetic_apple_map(2048, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, 8_192)]));
        let map = apple_map(&h).unwrap().unwrap();
        assert_eq!((map.block_size, map.end()), (2048, 3 * 2048));
        assert_eq!(map.partition(&map.entries[1]), Some(Partition { kind: 0, start_lba: 256, sectors: 32_768 }));
        let huge = MapEntry { kind: "Apple_HFS".into(), start: u32::MAX / 2, blocks: 1 };
        assert_eq!(map.partition(&huge), None);
    }

    #[test]
    fn is_no_apple_map_without_er() {
        assert_eq!(apple_map(&[0u8; HEAD]), None);
        let mut mbr = vec![0u8; HEAD];
        mbr[510..512].copy_from_slice(&[0x55, 0xaa]);
        assert_eq!(apple_map(&mbr), None);
    }

    #[test]
    fn refuses_a_map_it_cannot_read() {
        let refused = |h: Vec<u8>| apple_map(&head(h)).unwrap().unwrap_err();
        let mut odd = synthetic_apple_map(512, &[("Apple_MDFW", 1, 1)]);
        odd[2..4].copy_from_slice(&700u16.to_be_bytes());
        assert!(refused(odd).contains("block size of 700 bytes"));
        assert!(refused(b"ER\x02\x00".to_vec()).contains("no entries"));
        let mut long = synthetic_apple_map(512, &[("Apple_MDFW", 1, 1)]);
        long[512 + 4..512 + 8].copy_from_slice(&64u32.to_be_bytes());
        assert!(refused(long).contains("64 entries"));
        let mut gap = synthetic_apple_map(512, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, 1)]);
        gap[1024..1026].fill(0);
        assert!(refused(gap).contains("entry 2"));
    }
}
