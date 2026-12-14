//! A partition as `Read + Write + Seek` over whole-sector reads and writes, which a raw disk demands. While a
//! commit gathers the volume's metadata, writes are held in memory and never reach the disk; at other times, a
//! file's data goes straight through. It remembers what the disk holds in the sectors it has read or written, so a
//! commit can tell which sectors it changes without reading them again.

use injector::{BlockDevice, CHUNK, SECTOR};
use std::collections::{BTreeMap, HashMap};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::sync::{Arc, Mutex, MutexGuard};

pub(crate) const S: u64 = SECTOR as u64;
pub(crate) type Sector = [u8; SECTOR];

/// 4096 bytes on a 4096-byte boundary.
#[repr(C, align(4096))]
#[derive(Clone, Copy)]
struct Page([u8; 4096]);

/// Memory for the disk to read into or write from, starting on a 4096-byte boundary. A raw disk on Windows does
/// its I/O straight from the caller's memory and refuses, with `ERROR_INVALID_PARAMETER`, a buffer that isn't on
/// the boundary the disk asks for, which can be as much as a sector; a buffer on the stack or inside a vector of
/// sectors may not be.
struct Aligned {
    pages: Vec<Page>,
    len: usize,
}

impl Aligned {
    fn new(len: usize) -> Aligned {
        Aligned { pages: vec![Page([0; 4096]); len.div_ceil(4096)], len }
    }

    fn bytes(&mut self, len: usize) -> &mut [u8] {
        assert!(len <= self.len);
        // SAFETY: the pages are `len.div_ceil(4096) * 4096` contiguous bytes, at least `self.len`, owned by `self`
        // and borrowed mutably for as long as the slice lives.
        unsafe { std::slice::from_raw_parts_mut(self.pages.as_mut_ptr().cast::<u8>(), len) }
    }
}

pub(crate) struct State {
    pub dev: Box<dyn BlockDevice + Send>,
    /// What the disk holds, by sector number, for the sectors read or written while `remember` was on.
    known: HashMap<u64, Sector>,
    /// Writes held back, by sector number, while a commit gathers them.
    pub held: Option<BTreeMap<u64, Sector>>,
    pub remember: bool,
}

/// `e` with where on the volume it happened, keeping its kind.
fn placed(e: io::Error, doing: &str, len: usize, at: u64) -> io::Error {
    io::Error::new(e.kind(), format!("{doing} {len} bytes at byte {at} of the volume: {e}"))
}

impl State {
    /// The disk's sectors `first..first + count`, in chunks the disk takes.
    fn read_disk(&mut self, first: u64, count: u64) -> io::Result<Vec<u8>> {
        let mut out = vec![0u8; (count * S) as usize];
        let mut bounce = Aligned::new(out.len().min(CHUNK));
        for (i, chunk) in out.chunks_mut(CHUNK).enumerate() {
            let (at, b) = (first * S + (i * CHUNK) as u64, bounce.bytes(chunk.len()));
            self.dev.read_at(at, b).map_err(|e| placed(e, "reading", b.len(), at))?;
            chunk.copy_from_slice(b);
        }
        if self.remember {
            for (i, s) in out.chunks(SECTOR).enumerate() {
                self.known.insert(first + i as u64, s.try_into().unwrap());
            }
        }
        Ok(out)
    }

    /// What the disk holds in sector `n`.
    pub fn on_disk(&mut self, n: u64) -> io::Result<Sector> {
        if let Some(s) = self.known.get(&n) {
            return Ok(*s);
        }
        let remember = std::mem::replace(&mut self.remember, true);
        let s = self.read_disk(n, 1);
        self.remember = remember;
        Ok(s?.try_into().unwrap())
    }

    fn current(&mut self, n: u64) -> io::Result<Sector> {
        match self.held.as_ref().and_then(|h| h.get(&n)) {
            Some(s) => Ok(*s),
            None => self.on_disk(n),
        }
    }

    /// Writes whole sectors from `first` to the disk.
    pub fn write_disk(&mut self, first: u64, bytes: &[u8]) -> io::Result<()> {
        let mut bounce = Aligned::new(bytes.len().min(CHUNK));
        for (i, chunk) in bytes.chunks(CHUNK).enumerate() {
            let b = bounce.bytes(chunk.len());
            b.copy_from_slice(chunk);
            let at = first * S + (i * CHUNK) as u64;
            self.dev.write_at(at, b).map_err(|e| placed(e, "writing", b.len(), at))?;
        }
        for (i, s) in bytes.chunks(SECTOR).enumerate() {
            if let Some(k) = self.known.get_mut(&(first + i as u64)) {
                k.copy_from_slice(s);
            }
        }
        Ok(())
    }

    /// The held sectors whose bytes differ from the disk's, in order, leaving nothing held.
    pub fn take_changed(&mut self) -> io::Result<Vec<(u64, Sector)>> {
        let held = self.held.take().unwrap_or_default();
        let mut changed = Vec::new();
        for (n, s) in held {
            if self.on_disk(n)? != s {
                changed.push((n, s));
            }
        }
        Ok(changed)
    }

    fn read(&mut self, pos: u64, buf: &mut [u8]) -> io::Result<usize> {
        let end = (pos + buf.len() as u64).min(self.dev.len());
        if pos >= end {
            return Ok(0);
        }
        let first = pos / S;
        let count = end.div_ceil(S) - first;
        let mut bytes = self.read_disk(first, count)?;
        if let Some(held) = &self.held {
            for (n, s) in held.range(first..first + count) {
                let at = ((n - first) * S) as usize;
                bytes[at..at + SECTOR].copy_from_slice(s);
            }
        }
        let skip = (pos - first * S) as usize;
        let len = (end - pos) as usize;
        buf[..len].copy_from_slice(&bytes[skip..skip + len]);
        Ok(len)
    }

    fn write(&mut self, pos: u64, data: &[u8]) -> io::Result<usize> {
        let end = pos + data.len() as u64;
        if end > self.dev.len() {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "write past the end of the volume"));
        }
        if data.is_empty() {
            return Ok(0);
        }
        let first = pos / S;
        let last = (end - 1) / S;
        let mut bytes = vec![0u8; ((last - first + 1) * S) as usize];
        // Only a sector the write covers in part needs its old bytes.
        for n in [first, last] {
            if (n == first && pos % S != 0) || (n == last && end % S != 0) {
                let at = ((n - first) * S) as usize;
                bytes[at..at + SECTOR].copy_from_slice(&self.current(n)?);
            }
        }
        let skip = (pos - first * S) as usize;
        bytes[skip..skip + data.len()].copy_from_slice(data);
        match &mut self.held {
            Some(held) => {
                for (i, s) in bytes.chunks(SECTOR).enumerate() {
                    held.insert(first + i as u64, s.try_into().unwrap());
                }
            }
            None => self.write_disk(first, &bytes)?,
        }
        Ok(data.len())
    }
}

/// A handle on the shared state with its own position, as fs-mac reads and writes through it.
#[derive(Clone)]
pub(crate) struct Sectors {
    state: Arc<Mutex<State>>,
    pos: u64,
}

impl Sectors {
    pub fn new(dev: Box<dyn BlockDevice + Send>) -> Sectors {
        let state = State { dev, known: HashMap::new(), held: None, remember: true };
        Sectors { state: Arc::new(Mutex::new(state)), pos: 0 }
    }

    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Read for Sectors {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.lock().read(self.pos, buf)?;
        self.pos += n as u64;
        Ok(n)
    }
}

impl Write for Sectors {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.lock().write(self.pos, data)?;
        self.pos += n as u64;
        Ok(n)
    }

    /// Reaches the disk only when nothing is held: a commit decides when held writes reach it.
    fn flush(&mut self) -> io::Result<()> {
        let mut state = self.lock();
        if state.held.is_none() {
            state.dev.sync()?;
        }
        Ok(())
    }
}

impl Seek for Sectors {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let len = self.lock().dev.len();
        let pos = match to {
            SeekFrom::Start(p) => Some(p),
            SeekFrom::End(d) => len.checked_add_signed(d),
            SeekFrom::Current(d) => self.pos.checked_add_signed(d),
        };
        self.pos = pos.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "seek before the volume"))?;
        Ok(self.pos)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use injector::mem::MemDevice;

    #[test]
    fn reads_and_writes_whole_sectors_only() {
        let mut s = Sectors::new(Box::new(MemDevice::new((0..4096u32).map(|i| i as u8).collect())));
        s.seek(SeekFrom::Start(510)).unwrap();
        s.write_all(&[0xaa; 4]).unwrap();
        let mut back = [0u8; 8];
        s.seek(SeekFrom::Start(508)).unwrap();
        s.read_exact(&mut back).unwrap();
        assert_eq!(back, [252, 253, 0xaa, 0xaa, 0xaa, 0xaa, 2, 3]);
    }

    #[test]
    fn holds_writes_until_a_commit_and_finds_those_that_change_the_disk() {
        let mut s = Sectors::new(Box::new(MemDevice::new(vec![7u8; 4096])));
        s.lock().held = Some(BTreeMap::new());
        s.seek(SeekFrom::Start(1024)).unwrap();
        s.write_all(&[7u8; 512]).unwrap();
        s.write_all(&[9u8; 600]).unwrap();
        let mut back = [0u8; 2];
        s.seek(SeekFrom::Start(1535)).unwrap();
        s.read_exact(&mut back).unwrap();
        assert_eq!(back, [7, 9]);
        let changed = s.lock().take_changed().unwrap();
        assert_eq!(changed.iter().map(|(n, _)| *n).collect::<Vec<_>>(), [3, 4]);
        assert_eq!(changed[1].1[..88], [9u8; 88]);
        assert_eq!(changed[1].1[88..], [7u8; 424]);
    }
}
