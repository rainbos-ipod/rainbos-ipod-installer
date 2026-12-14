//! Whether Linux can write a Mac-formatted player's HFS+ music volume, from the volume header and, on a journaled
//! volume, the journal's header. It reads through a function it is given, so it is tested on every system.
//!
//! Linux's `hfsplus` driver mounts a volume read-only when its header lacks the cleanly-unmounted bit, even with
//! `force`; otherwise `force` overrides the rest. Without `force` it mounts a software-locked or journaled volume
//! read-only. It never reads or writes the journal. With `force` it writes in place and sets `lastMountedVersion` to
//! `H+Lx`, and macOS throws away the journal of a volume whose last mounter wasn't `HFSJ` rather than replay it over
//! someone else's changes. So forcing is safe exactly when the journal is empty, and the installer forces only then.
//! The player's own software writes a journaled volume in place in the same way every time it runs.

use std::io;

/// The cleanly-unmounted bit of the volume header's attributes.
const UNMOUNTED: u32 = 1 << 8;
/// The journaled bit.
const JOURNALED: u32 = 1 << 13;
/// The software lock bit.
const LOCKED: u32 = 1 << 15;

/// The journal info block's flags: the journal is inside the volume, on another device, or yet to be initialised.
const JOURNAL_IN_FS: u32 = 1;
const JOURNAL_ON_OTHER_DEVICE: u32 = 2;
const JOURNAL_NEEDS_INIT: u32 = 4;

/// The journal header's magic, `JNLx`, in the endianness of the computer that wrote it.
const JOURNAL_MAGIC: u32 = 0x4a4e_4c78;

/// How the installer mounts the music volume on Linux to write it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxMount {
    /// As udisks mounts it by default, read-write.
    AsItIs,
    /// With `force`: the volume is journaled and its journal is empty.
    Force,
}

fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

fn be64(b: &[u8], at: usize) -> u64 {
    u64::from_be_bytes(b[at..at + 8].try_into().unwrap())
}

/// How Linux can write the HFS+ volume whose header, 1,024 bytes into the volume, starts `header`, or why it can't.
/// `read` reads bytes at an offset from the start of the volume; it is called only for a journaled volume. The
/// reason ends with what the person can do.
pub fn linux_mount(header: &[u8], read: &mut dyn FnMut(u64, &mut [u8]) -> io::Result<()>) -> Result<LinuxMount, String> {
    if header.len() < 44 || &header[..2] != b"H+" {
        return Err("its music volume is not HFS+".into());
    }
    let attributes = be32(header, 4);
    if attributes & UNMOUNTED == 0 {
        return Err("its music volume wasn't ejected cleanly the last time a computer used it, and Linux writes \
                    only to a volume that was; eject it from a Mac, or check it with fsck.hfsplus, and plug it in \
                    again"
            .into());
    }
    if attributes & LOCKED != 0 {
        return Err("its music volume is marked locked, and Linux won't write to it; install from a Mac, or restore \
                    it formatted for Windows"
            .into());
    }
    if attributes & JOURNALED == 0 {
        return Ok(LinuxMount::AsItIs);
    }
    let unreadable = |e: io::Error| format!("its music volume's journal couldn't be read: {e}");
    let block_size = be32(header, 40) as u64;
    let info_block = be32(header, 12) as u64;
    if block_size == 0 || info_block == 0 {
        return Err(unknown_journal());
    }
    let mut info = [0u8; 52];
    read(info_block * block_size, &mut info).map_err(unreadable)?;
    let flags = be32(&info, 0);
    if flags & JOURNAL_ON_OTHER_DEVICE != 0 {
        return Err("its music volume keeps its journal on another disk; install from a Mac, or restore it \
                    formatted for Windows"
            .into());
    }
    if flags & JOURNAL_NEEDS_INIT != 0 {
        return Ok(LinuxMount::Force);
    }
    if flags & JOURNAL_IN_FS == 0 {
        return Err(unknown_journal());
    }
    let mut journal = [0u8; 24];
    read(be64(&info, 36), &mut journal).map_err(unreadable)?;
    // The journal header is in the byte order of the computer that wrote it.
    let field = |at: usize| journal[at..at + 8].try_into().unwrap();
    let (start, end) = if be32(&journal, 0) == JOURNAL_MAGIC {
        (u64::from_be_bytes(field(8)), u64::from_be_bytes(field(16)))
    } else if u32::from_le_bytes(journal[..4].try_into().unwrap()) == JOURNAL_MAGIC {
        (u64::from_le_bytes(field(8)), u64::from_le_bytes(field(16)))
    } else {
        return Err(unknown_journal());
    };
    if start != end {
        return Err("its music volume's journal holds changes a Mac hasn't finished writing, and Linux doesn't \
                    read journals; eject it from a Mac and plug it in again"
            .into());
    }
    Ok(LinuxMount::Force)
}

fn unknown_journal() -> String {
    "its music volume's journal isn't one the installer can check; install from a Mac, or restore it formatted for \
     Windows"
        .into()
}

#[cfg(test)]
pub mod tests {
    use super::*;

    const BLOCK: u32 = 4096;
    const INFO_BLOCK: u32 = 3;
    const JOURNAL_AT: u64 = 8 * BLOCK as u64;

    /// A volume's first blocks: its header with `attributes`, and when journaled, a journal info block with `flags`
    /// and a journal header with `start` and `end`, little-endian as an Intel or Apple silicon Mac writes it, or
    /// big-endian.
    pub fn volume(attributes: u32, flags: u32, start: u64, end: u64, big_endian: bool) -> Vec<u8> {
        let mut v = vec![0u8; 9 * BLOCK as usize];
        let h = 1024;
        v[h..h + 2].copy_from_slice(b"H+");
        v[h + 2..h + 4].copy_from_slice(&4u16.to_be_bytes());
        v[h + 4..h + 8].copy_from_slice(&attributes.to_be_bytes());
        v[h + 8..h + 12].copy_from_slice(b"HFSJ");
        v[h + 12..h + 16].copy_from_slice(&INFO_BLOCK.to_be_bytes());
        v[h + 40..h + 44].copy_from_slice(&BLOCK.to_be_bytes());
        let info = (INFO_BLOCK * BLOCK) as usize;
        v[info..info + 4].copy_from_slice(&flags.to_be_bytes());
        v[info + 36..info + 44].copy_from_slice(&JOURNAL_AT.to_be_bytes());
        v[info + 44..info + 52].copy_from_slice(&(1u64 << 20).to_be_bytes());
        let j = JOURNAL_AT as usize;
        let fields: [Vec<u8>; 4] = if big_endian {
            [JOURNAL_MAGIC.to_be_bytes().into(), 0x1234_5678u32.to_be_bytes().into(), start.to_be_bytes().into(), end.to_be_bytes().into()]
        } else {
            [JOURNAL_MAGIC.to_le_bytes().into(), 0x1234_5678u32.to_le_bytes().into(), start.to_le_bytes().into(), end.to_le_bytes().into()]
        };
        v[j..j + 24].copy_from_slice(&fields.concat());
        v
    }

    fn judge(v: &[u8]) -> Result<LinuxMount, String> {
        linux_mount(&v[1024..1536], &mut |at, buf| {
            let at = at as usize;
            let bytes = v.get(at..at + buf.len()).ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "past the end"))?;
            buf.copy_from_slice(bytes);
            Ok(())
        })
    }

    #[test]
    fn writes_a_clean_volume_as_it_mounts_and_forces_one_whose_journal_is_empty() {
        assert_eq!(judge(&volume(UNMOUNTED, 0, 0, 0, false)), Ok(LinuxMount::AsItIs));
        let journaled = UNMOUNTED | JOURNALED;
        assert_eq!(judge(&volume(journaled, JOURNAL_IN_FS, 4096, 4096, false)), Ok(LinuxMount::Force));
        assert_eq!(judge(&volume(journaled, JOURNAL_IN_FS, 512, 512, true)), Ok(LinuxMount::Force));
        assert_eq!(judge(&volume(journaled, JOURNAL_IN_FS | JOURNAL_NEEDS_INIT, 0, 0, false)), Ok(LinuxMount::Force));
    }

    #[test]
    fn says_why_linux_would_mount_a_volume_read_only() {
        let journaled = UNMOUNTED | JOURNALED;
        let refused = |v: Vec<u8>| judge(&v).unwrap_err();
        assert!(refused(volume(JOURNALED, JOURNAL_IN_FS, 0, 0, false)).contains("wasn't ejected cleanly"));
        assert!(refused(volume(UNMOUNTED | LOCKED, 0, 0, 0, false)).contains("marked locked"));
        let dirty = refused(volume(journaled, JOURNAL_IN_FS, 4096, 12_288, false));
        assert!(dirty.contains("journal holds changes") && dirty.contains("eject it from a Mac"), "{dirty}");
        assert!(refused(volume(journaled, JOURNAL_IN_FS, 512, 1024, true)).contains("journal holds changes"));
        assert!(refused(volume(journaled, JOURNAL_IN_FS | JOURNAL_ON_OTHER_DEVICE, 0, 0, false)).contains("another disk"));
        assert!(refused(volume(journaled, 0, 0, 0, false)).contains("isn't one the installer can check"));

        let mut bad_magic = volume(journaled, JOURNAL_IN_FS, 0, 0, false);
        bad_magic[JOURNAL_AT as usize] = 0;
        assert!(refused(bad_magic).contains("isn't one the installer can check"));
        let mut cut = volume(journaled, JOURNAL_IN_FS, 0, 0, false);
        cut.truncate(JOURNAL_AT as usize + 8);
        assert!(refused(cut).contains("journal couldn't be read"));
        let mut hfsx = volume(UNMOUNTED, 0, 0, 0, false);
        hfsx[1025] = b'X';
        assert!(refused(hfsx).contains("not HFS+"));
    }
}
