//! Moves bytes between a firmware area and the computer: reads it whole, writes the sectors that differ from an
//! intended image with one range held back until last, and reads back to confirm. It knows nothing about
//! models, formats or features.

pub mod disk;
pub mod mem;

use std::fmt;
use std::fs::File;
use std::io;
use std::ops::Range;

pub const SECTOR: usize = 512;
/// The largest single read or write. A raw disk on macOS short-reads larger requests.
pub const CHUNK: usize = 1 << 20;

/// A firmware area as a run of bytes starting at 0. Offsets and lengths passed in are sector multiples.
pub trait BlockDevice {
    fn len(&self) -> u64;
    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()>;
    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()>;
    fn sync(&mut self) -> io::Result<()>;
}

/// A window onto a file or raw disk: the firmware area is `len` bytes starting at `base`.
pub struct FileDevice {
    file: File,
    base: u64,
    len: u64,
}

impl FileDevice {
    pub fn new(file: File, base: u64, len: u64) -> FileDevice {
        FileDevice { file, base, len }
    }

    /// A plain file that holds exactly one firmware area.
    pub fn whole(file: File) -> io::Result<FileDevice> {
        let len = file.metadata()?.len();
        Ok(FileDevice::new(file, 0, len))
    }
}

impl BlockDevice for FileDevice {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        read_exact_at(&self.file, buf, self.base + offset)
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        write_all_at(&self.file, data, self.base + offset)
    }

    /// `fsync`, then the disk's own cache flush. Rust's `sync_all` uses `F_FULLFSYNC` on macOS, which a raw disk
    /// rejects; a raw disk takes `DKIOCSYNCHRONIZECACHE` instead, and a plain file does not take that.
    #[cfg(target_os = "macos")]
    fn sync(&mut self) -> io::Result<()> {
        use std::os::fd::AsRawFd;
        let fd = self.file.as_raw_fd();
        // SAFETY: `fd` is open for as long as `self.file` lives.
        if unsafe { libc::fsync(fd) } != 0 {
            return Err(io::Error::last_os_error());
        }
        if self.file.metadata()?.file_type().is_file() {
            return Ok(());
        }
        const DKIOCSYNCHRONIZECACHE: libc::c_ulong = 0x2000_6416; // _IO('d', 22)
        // SAFETY: the request takes no argument.
        if unsafe { libc::ioctl(fd, DKIOCSYNCHRONIZECACHE) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    #[cfg(not(target_os = "macos"))]
    fn sync(&mut self) -> io::Result<()> {
        self.file.sync_all()
    }
}

/// Reads exactly `buf.len()` bytes of `file` at `offset`, without moving its cursor on Unix.
pub fn read_exact_at(file: &File, buf: &mut [u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::read_exact_at(file, buf, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < buf.len() {
            match file.seek_read(&mut buf[done..], offset + done as u64) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof)),
                Ok(n) => done += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

/// Writes all of `data` to `file` at `offset`.
pub fn write_all_at(file: &File, data: &[u8], offset: u64) -> io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(file, data, offset)
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::FileExt;
        let mut done = 0;
        while done < data.len() {
            match file.seek_write(&data[done..], offset + done as u64) {
                Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
                Ok(n) => done += n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub enum InjectError {
    Read(io::Error),
    Write(io::Error),
    /// Two reads of the same area disagreed, first at this offset.
    Unstable { offset: usize },
    /// After a write the device held something other than the intended image, first at this offset.
    Mismatch { offset: usize },
    SizeMismatch { device: usize, intended: usize },
}

impl fmt::Display for InjectError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            InjectError::Read(e) => write!(f, "the firmware area could not be read: {e}"),
            InjectError::Write(e) => write!(f, "the firmware area could not be written: {e}"),
            InjectError::Unstable { offset } => {
                write!(f, "two reads of the firmware area differ at {offset:#x}, so it cannot be trusted")
            }
            InjectError::Mismatch { offset } => {
                write!(f, "the firmware area does not read back as written, first at {offset:#x}")
            }
            InjectError::SizeMismatch { device, intended } => write!(
                f,
                "the firmware area is {device} bytes and the image to write is {intended} bytes"
            ),
        }
    }
}

impl std::error::Error for InjectError {}

pub fn read_area(dev: &mut dyn BlockDevice) -> Result<Vec<u8>, InjectError> {
    let mut out = vec![0u8; dev.len() as usize];
    for (i, chunk) in out.chunks_mut(CHUNK).enumerate() {
        dev.read_at((i * CHUNK) as u64, chunk).map_err(InjectError::Read)?;
    }
    Ok(out)
}

/// Reads the area twice and returns it only if both reads agree. This is how a backup is taken.
pub fn read_verified(dev: &mut dyn BlockDevice) -> Result<Vec<u8>, InjectError> {
    let first = read_area(dev)?;
    let second = read_area(dev)?;
    match first_difference(&first, &second) {
        Some(offset) => Err(InjectError::Unstable { offset }),
        None => Ok(first),
    }
}

fn first_difference(a: &[u8], b: &[u8]) -> Option<usize> {
    a.iter().zip(b).position(|(x, y)| x != y)
}

/// The sector runs where `intended` differs from `current`, split so none is longer than a chunk.
pub fn differing_runs(current: &[u8], intended: &[u8]) -> Vec<Range<usize>> {
    differing_runs_in(current, intended, SECTOR)
}

/// The runs of `block`-byte device sectors where `intended` differs from `current`, split so none is longer than
/// a chunk.
pub fn differing_runs_in(current: &[u8], intended: &[u8], block: usize) -> Vec<Range<usize>> {
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (i, (a, b)) in current.chunks(block).zip(intended.chunks(block)).enumerate() {
        if a == b {
            continue;
        }
        let s = i * block..i * block + a.len();
        match runs.last_mut() {
            Some(r) if r.end == s.start && r.len() < CHUNK => r.end = s.end,
            _ => runs.push(s),
        }
    }
    runs
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteReport {
    pub runs: Vec<Range<usize>>,
    pub bytes_written: usize,
}

/// Writes `intended` over a device that holds `current`: every differing run outside `last`, a sync, the
/// differing runs inside `last`, a sync, then a full reread that must equal `intended`. `last` is the range whose
/// contents describe the rest, such as a directory sector, so it lands only once what it describes is on disk.
pub fn write(
    dev: &mut dyn BlockDevice,
    current: &[u8],
    intended: &[u8],
    last: Range<usize>,
) -> Result<WriteReport, InjectError> {
    write_in(dev, current, intended, last, SECTOR)
}

/// `write` on a device of `block`-byte sectors: every write covers whole device sectors, and `last` is widened to
/// the device sectors it touches.
pub fn write_in(
    dev: &mut dyn BlockDevice,
    current: &[u8],
    intended: &[u8],
    last: Range<usize>,
    block: usize,
) -> Result<WriteReport, InjectError> {
    if intended.len() != current.len() || dev.len() as usize != intended.len() {
        return Err(InjectError::SizeMismatch { device: dev.len() as usize, intended: intended.len() });
    }
    let last = if last.is_empty() { last } else { last.start / block * block..last.end.div_ceil(block) * block };
    let runs = differing_runs_in(current, intended, block);
    let (mut early, mut late) = (Vec::new(), Vec::new());
    for r in &runs {
        // A run that spills out of `last` is written in pieces, so only `last` itself waits.
        let (lo, hi) = (r.start.max(last.start), r.end.min(last.end));
        if lo < hi {
            early.extend([r.start..lo, hi..r.end].into_iter().filter(|p| !p.is_empty()));
            late.push(lo..hi);
        } else {
            early.push(r.clone());
        }
    }
    for group in [early, late] {
        if group.is_empty() {
            continue;
        }
        for r in &group {
            dev.write_at(r.start as u64, &intended[r.clone()]).map_err(InjectError::Write)?;
        }
        dev.sync().map_err(InjectError::Write)?;
    }
    let reread = read_area(dev)?;
    if let Some(offset) = first_difference(&reread, intended) {
        return Err(InjectError::Mismatch { offset });
    }
    let bytes_written = runs.iter().map(Range::len).sum();
    Ok(WriteReport { runs, bytes_written })
}
#[cfg(test)]
mod tests {
    use super::mem::{MemDevice, Op};
    use super::*;

    fn area(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 + 7) as u8).collect()
    }

    #[test]
    fn reads_the_whole_area_in_chunks_of_at_most_a_mebibyte() {
        let bytes = area(CHUNK * 2 + 4 * SECTOR);
        let mut dev = MemDevice::new(bytes.clone());
        assert_eq!(read_area(&mut dev).unwrap(), bytes);
        assert!(dev.log.iter().all(|op| matches!(op, Op::Read(_, n) if *n <= CHUNK)));
    }

    #[test]
    fn a_verified_read_refuses_an_area_that_reads_back_differently() {
        let mut dev = MemDevice::new(area(8 * SECTOR));
        dev.corrupt_read_number = Some(2);
        let err = read_verified(&mut dev).unwrap_err();
        assert!(matches!(err, InjectError::Unstable { offset: 0 }), "{err:?}");
    }

    #[test]
    fn writes_only_differing_sectors_with_the_last_range_after_a_sync() {
        let current = area(16 * SECTOR);
        let mut intended = current.clone();
        intended[2 * SECTOR + 5] ^= 1; // body, sector 2
        intended[3 * SECTOR] ^= 1; // body, sector 3, joins sector 2
        intended[9 * SECTOR + 1] ^= 1; // the held-back sector
        intended[12 * SECTOR + 9] ^= 1; // body, after it on disk
        let mut dev = MemDevice::new(current.clone());

        let report = write(&mut dev, &current, &intended, 9 * SECTOR..10 * SECTOR).unwrap();

        assert_eq!(dev.bytes, intended);
        let writes: Vec<_> = dev.log.iter().filter(|op| !matches!(op, Op::Read(..))).cloned().collect();
        assert_eq!(
            writes,
            [
                Op::Write(2 * SECTOR as u64, 2 * SECTOR),
                Op::Write(12 * SECTOR as u64, SECTOR),
                Op::Sync,
                Op::Write(9 * SECTOR as u64, SECTOR),
                Op::Sync,
            ]
        );
        assert_eq!(report.bytes_written, 4 * SECTOR);
    }

    #[test]
    fn refuses_when_the_device_does_not_read_back_what_was_written() {
        let current = area(8 * SECTOR);
        let mut intended = current.clone();
        intended[5 * SECTOR] ^= 0xff;
        let mut dev = MemDevice::new(current.clone());
        dev.drop_writes_at = Some(5 * SECTOR as u64);
        let err = write(&mut dev, &current, &intended, 0..SECTOR).unwrap_err();
        assert!(matches!(err, InjectError::Mismatch { offset } if offset == 5 * SECTOR), "{err:?}");
    }

    #[test]
    fn refuses_an_intended_image_of_another_size() {
        let current = area(8 * SECTOR);
        let mut dev = MemDevice::new(current.clone());
        let err = write(&mut dev, &current, &current[..SECTOR], 0..SECTOR).unwrap_err();
        assert!(matches!(err, InjectError::SizeMismatch { .. }), "{err:?}");
        assert!(dev.log.iter().all(|op| matches!(op, Op::Read(..))));
    }

    #[test]
    fn a_2048_byte_device_is_written_in_whole_device_sectors() {
        const BLOCK: usize = 2048;
        let current = area(8 * BLOCK);
        let mut intended = current.clone();
        intended[BLOCK + 600] ^= 1;
        intended[4 * BLOCK + 512 + 7] ^= 1; // inside the held-back range, which is one 512-byte sector
        let mut dev = MemDevice::new(current.clone());

        write_in(&mut dev, &current, &intended, 4 * BLOCK + 512..4 * BLOCK + 1024, BLOCK).unwrap();

        assert_eq!(dev.bytes, intended);
        let writes: Vec<_> = dev.log.iter().filter(|op| !matches!(op, Op::Read(..))).cloned().collect();
        assert_eq!(
            writes,
            [Op::Write(BLOCK as u64, BLOCK), Op::Sync, Op::Write(4 * BLOCK as u64, BLOCK), Op::Sync]
        );
    }
}
