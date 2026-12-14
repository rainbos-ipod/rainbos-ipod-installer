//! A disk held in memory that a test can pull the cable on, for this crate's tests and the installer's. Like a raw
//! disk on Windows, it refuses a read or write that isn't whole sectors.
//!
//! Writes since the last sync sit in the disk's cache. The write that pulls the cable, and every one after it,
//! fails; of the sectors still in the cache then, a pseudo-random half reach the disk, in no order, as a drive's
//! cache may leave them. A sync empties the cache onto the disk, so only what a sync covered is sure to be there.

use injector::BlockDevice;
use std::collections::BTreeMap;
use std::io;
use std::sync::{Arc, Mutex};

const S: usize = injector::SECTOR;

struct Disk {
    bytes: Vec<u8>,
    cache: BTreeMap<u64, Vec<u8>>,
    /// Write calls left before the cable comes out, or `None` for never.
    left: Option<u64>,
    pulled: bool,
    seed: u64,
    writes: u64,
}

impl Disk {
    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }
}

/// The test's hold on the disk, to read what is on it after the cable came out.
#[derive(Clone)]
pub struct Cable(Arc<Mutex<Disk>>);

impl Cable {
    fn disk(&self) -> std::sync::MutexGuard<'_, Disk> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// What reached the disk: without the cache, as the next time the disk is attached would find it.
    pub fn image(&self) -> Vec<u8> {
        self.disk().bytes.clone()
    }

    pub fn pulled(&self) -> bool {
        self.disk().pulled
    }

    /// Write calls made, the one that pulled the cable included.
    pub fn writes(&self) -> u64 {
        self.disk().writes
    }
}

pub struct CutDevice(Cable);

impl CutDevice {
    /// A disk holding `bytes` whose cable comes out at write call `cut_at`, counting from 0, if any.
    pub fn new(bytes: Vec<u8>, cut_at: Option<u64>, seed: u64) -> (CutDevice, Cable) {
        let disk = Disk { bytes, cache: BTreeMap::new(), left: cut_at, pulled: false, seed: seed | 1, writes: 0 };
        let cable = Cable(Arc::new(Mutex::new(disk)));
        (CutDevice(cable.clone()), cable)
    }
}

fn gone() -> io::Error {
    io::Error::new(io::ErrorKind::NotConnected, "the cable was pulled")
}

/// Refuses what a raw disk on Windows refuses with `ERROR_INVALID_PARAMETER`: a read or write that doesn't start
/// and end on a sector, that runs past the end of the disk, or whose buffer in memory doesn't start on a sector's
/// worth of bytes, as unbuffered I/O demands. A disk's own demand on the buffer may be smaller; this is the most any
/// asks.
fn as_a_raw_disk(disk_len: usize, offset: u64, len: usize, buffer: *const u8) -> io::Result<()> {
    if offset % S as u64 != 0 || len % S != 0 || offset + len as u64 > disk_len as u64 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("{len} bytes at {offset} of {disk_len}: not whole sectors on the disk, which a raw disk refuses"),
        ));
    }
    if buffer as usize % S != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("a buffer at {buffer:p}, not on a {S}-byte boundary, which a raw disk refuses"),
        ));
    }
    Ok(())
}

impl BlockDevice for CutDevice {
    fn len(&self) -> u64 {
        self.0.disk().bytes.len() as u64
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        let d = self.0.disk();
        if d.pulled {
            return Err(gone());
        }
        as_a_raw_disk(d.bytes.len(), offset, buf.len(), buf.as_ptr())?;
        let start = offset as usize;
        buf.copy_from_slice(&d.bytes[start..start + buf.len()]);
        let first = offset / S as u64;
        for (n, s) in d.cache.range(first..first + (buf.len() / S) as u64) {
            let at = (n - first) as usize * S;
            buf[at..at + S].copy_from_slice(s);
        }
        Ok(())
    }

    fn write_at(&mut self, offset: u64, data: &[u8]) -> io::Result<()> {
        let mut d = self.0.disk();
        if d.pulled {
            return Err(gone());
        }
        as_a_raw_disk(d.bytes.len(), offset, data.len(), data.as_ptr())?;
        d.writes += 1;
        let first = offset / S as u64;
        for (i, s) in data.chunks(S).enumerate() {
            d.cache.insert(first + i as u64, s.to_vec());
        }
        match d.left {
            Some(0) => {
                d.pulled = true;
                let cache = std::mem::take(&mut d.cache);
                for (n, s) in cache {
                    if d.random() & 1 == 0 {
                        let at = n as usize * S;
                        d.bytes[at..at + S].copy_from_slice(&s);
                    }
                }
                Err(gone())
            }
            Some(left) => {
                d.left = Some(left - 1);
                Ok(())
            }
            None => Ok(()),
        }
    }

    fn sync(&mut self) -> io::Result<()> {
        let mut d = self.0.disk();
        if d.pulled {
            return Err(gone());
        }
        let cache = std::mem::take(&mut d.cache);
        for (n, s) in cache {
            let at = n as usize * S;
            d.bytes[at..at + S].copy_from_slice(&s);
        }
        Ok(())
    }
}

/// Bytes that say which file and which version they are, `len` of them.
pub fn content(name: &str, version: u8, len: usize) -> Vec<u8> {
    let tag = format!("{name} v{version} ");
    tag.bytes().cycle().take(len).collect()
}

/// The files on the volume before the work below, as an install finds a player: a music library, an earlier
/// RainbOS and a song.
pub fn before() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("iPod_Control/iTunes/iTunesDB", content("iTunesDB", 1, 30_000)),
        ("iPod_Control/Music/F00/ABCD.mp3", content("ABCD.mp3", 1, 300_000)),
        ("RainbOS/version.txt", b"1.0\n".to_vec()),
        ("RainbOS/ext/hold-menu.rbx", content("hold-menu", 1, 9_000)),
        ("RainbOS/ext/up-next.rbx", content("up-next", 1, 5_000)),
    ]
}

/// The steps the work takes, in order: each makes one file what it says, or takes it away (`None`).
pub fn after() -> Vec<(&'static str, Option<Vec<u8>>)> {
    vec![
        ("RainbOS/ext/gapless.rbx", Some(content("gapless", 2, 20_000))),
        ("RainbOS/ext/hold-menu.rbx", Some(content("hold-menu", 2, 12_000))),
        ("RainbOS/ext/up-next.rbx", None),
        ("RainbOS/version.txt", Some(b"2.0\n".to_vec())),
        ("RainbOS/art/covers.bin", Some(content("covers", 2, 200_000))),
        ("iPod_Control/iTunes/iTunesDB", Some(content("iTunesDB", 2, 31_000))),
    ]
}

/// Writes `before()` onto an empty volume.
pub fn seed(v: &dyn crate::Volume) -> io::Result<()> {
    for (rel, bytes) in before() {
        v.create_dir_all(rel.rsplit_once('/').unwrap().0)?;
        v.write(rel, &bytes)?;
    }
    Ok(())
}

/// The installer's kind of work: the steps of `after()`, each file written under a temporary name and renamed
/// over the old one, as `installer-core`'s `volume::put` does.
pub fn work(v: &dyn crate::Volume) -> io::Result<()> {
    v.create_dir_all("RainbOS/art")?;
    for (rel, bytes) in after() {
        match bytes {
            Some(b) => {
                let tmp = format!("{rel}.tmp");
                v.write(&tmp, &b)?;
                v.rename(&tmp, rel)?;
            }
            None => v.remove_file(rel)?,
        }
    }
    Ok(())
}

/// How many steps of `after()` the volume shows done, when it shows a run of them from the first and every other
/// file as it was before; otherwise what is wrong.
pub fn steps_done(v: &dyn crate::Volume) -> Result<usize, String> {
    let read = |rel: &str| match v.read(rel) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{rel}: {e}")),
    };
    let mut was: BTreeMap<&str, Option<Vec<u8>>> = before().into_iter().map(|(r, b)| (r, Some(b))).collect();
    let mut done = Vec::new();
    for (rel, now) in after() {
        let then = was.get(rel).cloned().flatten();
        let found = read(rel)?;
        done.push(if found == now {
            true
        } else if found == then {
            false
        } else {
            return Err(format!("{rel} is neither as it was nor as the work makes it ({:?} bytes)", found.map(|b| b.len())));
        });
        was.remove(rel);
    }
    for (rel, then) in was {
        if read(rel)? != then {
            return Err(format!("{rel}, which the work doesn't touch, changed"));
        }
    }
    let n = done.iter().take_while(|d| **d).count();
    if done[n..].iter().any(|d| *d) {
        return Err(format!("the steps done are {done:?}, not a run from the first"));
    }
    Ok(n)
}

/// An empty HFS+ volume of `size` bytes, as fs-mac makes one: not journaled, 4096-byte blocks, named IPOD.
pub fn blank(size: usize) -> Vec<u8> {
    let mut image = fs_mac::hfsplus::create_blank_hfsplus(size as u64, 4096, "IPOD", false);
    image.resize(size, 0);
    image
}

/// Copies the folder `from` and everything in it onto `to`, at its top.
pub fn copy_in(from: &std::path::Path, to: &dyn crate::Volume) -> io::Result<()> {
    let mut dirs = vec![String::new()];
    while let Some(rel) = dirs.pop() {
        for entry in std::fs::read_dir(from.join(&rel))? {
            let entry = entry?;
            let name = format!("{rel}{}", entry.file_name().to_string_lossy());
            if entry.file_type()?.is_dir() {
                to.create_dir_all(&name)?;
                dirs.push(format!("{name}/"));
            } else {
                to.write(&name, &std::fs::read(entry.path())?)?;
            }
        }
    }
    Ok(())
}
