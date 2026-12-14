//! How a change reaches the disk so that a pulled cable leaves either the volume before it or the volume after it.
//!
//! The writer changes the volume one step at a time: a file's data goes to blocks the disk records as free, and
//! then one commit writes the metadata, the catalog, the allocation bitmap and the volume header, that makes the
//! file part of the volume or takes one out. Only the sectors whose bytes change are written. A commit has two
//! forms.
//!
//! - **A journaled volume** gets an HFS+ journal transaction, as macOS writes one (Apple's TN1150, "Journal"):
//!   the sectors go into the journal first, the journal header then says the transaction is there, and only then
//!   are the sectors written in place, after which the header says the journal is empty again. The disk is synced
//!   between each step. A cut before the header write leaves the volume as it was; a cut after it leaves a
//!   transaction that macOS replays when it mounts the volume, and that `Hfs::open` replays before it changes
//!   anything.
//! - **A volume with no journal** gets a redo file on this computer: the sectors are written to it and synced
//!   first, then the volume header is marked as not cleanly unmounted, then the sectors go in place, the header
//!   last, and the file is deleted. A cut while they go in place leaves the file, which `Hfs::open` writes again;
//!   and a volume marked unclean, which macOS checks with `fsck_hfs` before it mounts it.

use crate::sectors::{Sector, State, S};
use fs_mac::hfsplus_journal::{calc_checksum, JournalEndian, JournalHeader, JournalInfoBlock};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// `kHFSVolumeUnmountedBit`: set when the volume was cleanly unmounted.
pub(crate) const UNMOUNTED: u32 = 1 << 8;
/// `kHFSVolumeJournaledBit`.
pub(crate) const JOURNALED: u32 = 1 << 13;
/// The volume header's sector: it starts 1024 bytes into the volume.
pub(crate) const HEADER_SECTOR: u64 = 2;
/// `kHFSJMountVersion`, what a journaling implementation writes as the last to mount the volume. macOS replays a
/// journal only when it finds this there.
pub(crate) const HFSJ: &[u8; 4] = b"HFSJ";

const BLHDR_FIRST_HEADER: u32 = 2;
const BLOCK_INFO: usize = 16;
const REDO_MAGIC: &[u8; 8] = b"RBHFSRD1";

fn other(msg: String) -> io::Error {
    io::Error::other(msg)
}

pub(crate) fn be32(b: &[u8], at: usize) -> u32 {
    u32::from_be_bytes(b[at..at + 4].try_into().unwrap())
}

fn put32(e: JournalEndian, b: &mut [u8], v: u32) {
    b.copy_from_slice(&match e {
        JournalEndian::Big => v.to_be_bytes(),
        JournalEndian::Little => v.to_le_bytes(),
    });
}

fn put64(e: JournalEndian, b: &mut [u8], v: u64) {
    b.copy_from_slice(&match e {
        JournalEndian::Big => v.to_be_bytes(),
        JournalEndian::Little => v.to_le_bytes(),
    });
}

/// The journal of a journaled volume: where it is and its header as last written.
pub(crate) struct Journal {
    /// The journal's first byte, from the start of the volume.
    at: u64,
    pub header: JournalHeader,
}

impl Journal {
    /// The journal of the volume whose header is `vh`, or `None` when the volume isn't journaled.
    pub fn load(state: &mut State, vh: &[u8]) -> io::Result<Option<Journal>> {
        if be32(vh, 4) & JOURNALED == 0 {
            return Ok(None);
        }
        let block = be32(vh, 12) as u64 * be32(vh, 40) as u64;
        if block % S != 0 {
            return Err(other("its journal info block is not on a sector".into()));
        }
        let jib = JournalInfoBlock::parse(&state.on_disk(block / S)?).map_err(|e| other(e.to_string()))?;
        if !jib.is_in_fs() || jib.is_external() {
            return Err(other("its journal is on another disk".into()));
        }
        if jib.offset % S != 0 {
            return Err(other("its journal is not on a sector".into()));
        }
        let header = JournalHeader::parse(&state.on_disk(jib.offset / S)?).map_err(|e| other(format!("its journal: {e}")))?;
        if header.jhdr_size as u64 % S != 0 || header.blhdr_size as u64 % S != 0 {
            return Err(other("its journal's blocks are not whole sectors".into()));
        }
        Ok(Some(Journal { at: jib.offset, header }))
    }

    fn write_header(&mut self, state: &mut State) -> io::Result<()> {
        let old = state.on_disk(self.at / S)?;
        let mut bytes = self.header.serialize(Some(&old));
        bytes.resize(bytes.len().div_ceil(S as usize) * S as usize, 0);
        state.write_disk(self.at / S, &bytes)?;
        state.dev.sync()
    }

    /// Writes `body` into the journal's ring from `from`, a byte offset in the journal, and returns where it ends.
    fn write_ring(&self, state: &mut State, from: u64, body: &[u8]) -> io::Result<u64> {
        let (first, size) = (self.header.jhdr_size as u64, self.header.size);
        let mut pos = if from == size { first } else { from };
        let mut done = 0;
        while done < body.len() {
            let n = ((size - pos) as usize).min(body.len() - done);
            state.write_disk((self.at + pos) / S, &body[done..done + n])?;
            done += n;
            pos += n as u64;
            if pos >= size {
                pos = first;
            }
        }
        Ok(pos)
    }

    /// One transaction holding `runs`, each a first sector and the sectors from it.
    fn transaction(&self, runs: &[(u64, Vec<u8>)], sequence: u32) -> Vec<u8> {
        let e = self.header.endian;
        let size = self.header.blhdr_size as usize;
        let mut b = vec![0x5au8; size];
        b[..32].fill(0);
        let data: usize = runs.iter().map(|(_, r)| r.len()).sum();
        let blocks = runs.len() + 1;
        b[0..2].copy_from_slice(&match e {
            JournalEndian::Big => (blocks as u16).to_be_bytes(),
            JournalEndian::Little => (blocks as u16).to_le_bytes(),
        });
        let max = b[0..2].to_vec();
        b[2..4].copy_from_slice(&max);
        put32(e, &mut b[4..8], (size + data) as u32);
        put32(e, &mut b[12..16], BLHDR_FIRST_HEADER);
        put32(e, &mut b[28..32], sequence);
        let unit = self.header.jhdr_size as u64;
        for (i, (first, run)) in runs.iter().enumerate() {
            let at = 16 + (i + 1) * BLOCK_INFO;
            put64(e, &mut b[at..at + 8], first * S / unit);
            put32(e, &mut b[at + 8..at + 12], run.len() as u32);
            put32(e, &mut b[at + 12..at + 16], 0);
        }
        let checksum = calc_checksum(&b[..32]);
        put32(e, &mut b[8..12], checksum);
        for (_, run) in runs {
            b.extend_from_slice(run);
        }
        b
    }

    fn commit(&mut self, state: &mut State, changed: Vec<(u64, Sector)>) -> io::Result<()> {
        if !self.header.is_empty() {
            return Err(other("its journal holds a transaction not yet written in place".into()));
        }
        let unit = self.header.jhdr_size as u64 / S;
        // Kept under what a block list header can hold, which macOS's replay bounds the count by.
        let max = self.header.blhdr_size as usize / BLOCK_INFO - 3;
        let runs = runs(state, changed, max, unit)?;
        let sequence = self.header.sequence_num.wrapping_add(1);
        let body = self.transaction(&runs, sequence);
        if body.len() as u64 > self.header.size - self.header.jhdr_size as u64 - self.header.blhdr_size as u64 {
            return Err(other(format!("a change of {} bytes doesn't fit its {}-byte journal", body.len(), self.header.size)));
        }
        let end = self.write_ring(state, self.header.end, &body)?;
        state.dev.sync()?;
        self.header.end = end;
        self.header.sequence_num = sequence;
        self.write_header(state)?;
        for (first, run) in &runs {
            state.write_disk(*first, run)?;
        }
        state.dev.sync()?;
        self.header.start = self.header.end;
        self.write_header(state)
    }
}

/// `changed` as runs of whole journal blocks, no more than `max` of them, joining the closest runs, and filling
/// what lies between them with what the disk holds, until there are few enough.
fn runs(state: &mut State, changed: Vec<(u64, Sector)>, max: usize, unit: u64) -> io::Result<Vec<(u64, Vec<u8>)>> {
    let mut sectors: std::collections::BTreeMap<u64, Sector> = changed.into_iter().collect();
    if unit > 1 {
        let blocks: Vec<u64> = sectors.keys().map(|n| n / unit * unit).collect();
        for b in blocks {
            for n in b..b + unit {
                if !sectors.contains_key(&n) {
                    let s = state.on_disk(n)?;
                    sectors.insert(n, s);
                }
            }
        }
    }
    let mut runs: Vec<(u64, u64)> = Vec::new();
    for &n in sectors.keys() {
        match runs.last_mut() {
            Some((first, count)) if *first + *count == n => *count += 1,
            _ => runs.push((n, 1)),
        }
    }
    while runs.len() > max {
        let i = (0..runs.len() - 1).min_by_key(|&i| runs[i + 1].0 - (runs[i].0 + runs[i].1)).unwrap();
        let (next, count) = runs.remove(i + 1);
        runs[i].1 = next + count - runs[i].0;
    }
    let mut out = Vec::with_capacity(runs.len());
    for (first, count) in runs {
        let mut bytes = Vec::with_capacity((count * S) as usize);
        for n in first..first + count {
            match sectors.get(&n) {
                Some(s) => bytes.extend_from_slice(s),
                None => bytes.extend_from_slice(&state.on_disk(n)?),
            }
        }
        out.push((first, bytes));
    }
    Ok(out)
}

/// How a volume's changes are made safe.
pub(crate) enum Safety {
    Journal(Journal),
    Redo(PathBuf),
    /// fs-mac's own way, every sector in place with nothing to recover from: only for measuring it.
    InPlace,
}

/// Writes `changed` to the volume as one change that a pulled cable can't leave half made.
pub(crate) fn commit(state: &mut State, safety: &mut Safety, changed: Vec<(u64, Sector)>) -> io::Result<()> {
    if changed.is_empty() {
        return Ok(());
    }
    match safety {
        Safety::Journal(j) => j.commit(state, changed),
        Safety::Redo(path) => {
            let old = state.on_disk(HEADER_SECTOR)?;
            let new = changed.iter().find(|(n, _)| *n == HEADER_SECTOR).map_or(old, |(_, s)| *s);
            write_redo(path, &old, &new, &changed)?;
            let mut unclean = old;
            unclean[4..8].copy_from_slice(&(be32(&old, 4) & !UNMOUNTED).to_be_bytes());
            state.write_disk(HEADER_SECTOR, &unclean)?;
            state.dev.sync()?;
            apply(state, &changed, &new)?;
            fs::remove_file(&*path).map_err(|e| other(format!("{}: {e}", path.display())))
        }
        Safety::InPlace => {
            for (n, s) in &changed {
                state.write_disk(*n, s)?;
            }
            state.dev.sync()
        }
    }
}

/// Writes `changed` in place, then `header`, the volume header the change leaves, always: the change began by
/// marking the header on the disk unclean, so even a change whose header is otherwise the same must write it again.
fn apply(state: &mut State, changed: &[(u64, Sector)], header: &Sector) -> io::Result<()> {
    for (n, s) in changed.iter().filter(|(n, _)| *n != HEADER_SECTOR) {
        state.write_disk(*n, s)?;
    }
    state.dev.sync()?;
    state.write_disk(HEADER_SECTOR, header)?;
    state.dev.sync()
}

/// The redo file: magic, the volume header before and after, the sector count, each sector's number and bytes,
/// and the SHA-256 of all that.
fn write_redo(path: &Path, old: &Sector, new: &Sector, changed: &[(u64, Sector)]) -> io::Result<()> {
    let mut b = Vec::with_capacity(8 + 2 * 512 + 8 + changed.len() * 520 + 32);
    b.extend_from_slice(REDO_MAGIC);
    b.extend_from_slice(old);
    b.extend_from_slice(new);
    b.extend_from_slice(&(changed.len() as u64).to_le_bytes());
    for (n, s) in changed {
        b.extend_from_slice(&n.to_le_bytes());
        b.extend_from_slice(s);
    }
    let digest = Sha256::digest(&b);
    b.extend_from_slice(&digest);
    let named = |e: io::Error| other(format!("{}: {e}", path.display()));
    let mut f = fs::File::create(path).map_err(named)?;
    f.write_all(&b).and_then(|_| f.sync_all()).map_err(named)
}

/// What `Hfs::open` did with a redo file left by a change a pulled cable stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Redone {
    /// There was none.
    Nothing,
    /// The change was written again, whole.
    Finished,
    /// The file was cut short before the change began, so the volume was never touched; it was deleted.
    Unstarted,
}

/// Finishes the change a redo file at `path` records, when the volume's header is still as that change left it.
pub(crate) fn redo(state: &mut State, path: &Path) -> io::Result<Redone> {
    let b = match fs::read(path) {
        Ok(b) => b,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Redone::Nothing),
        Err(e) => return Err(other(format!("{}: {e}", path.display()))),
    };
    let named = |e: io::Error| other(format!("{}: {e}", path.display()));
    let whole = b.len() >= 8 + 1024 + 8 + 32 && {
        let (body, digest) = b.split_at(b.len() - 32);
        body.starts_with(REDO_MAGIC) && Sha256::digest(body).as_slice() == digest
    };
    if !whole {
        fs::remove_file(path).map_err(named)?;
        return Ok(Redone::Unstarted);
    }
    let old: Sector = b[8..520].try_into().unwrap();
    let new: Sector = b[520..1032].try_into().unwrap();
    let count = u64::from_le_bytes(b[1032..1040].try_into().unwrap()) as usize;
    if b.len() != 1040 + count * 520 + 32 {
        return Err(other(format!("{} is not a redo file", path.display())));
    }
    let changed: Vec<(u64, Sector)> = (0..count)
        .map(|i| {
            let at = 1040 + i * 520;
            (u64::from_le_bytes(b[at..at + 8].try_into().unwrap()), b[at + 8..at + 520].try_into().unwrap())
        })
        .collect();
    let mut unclean = old;
    unclean[4..8].copy_from_slice(&(be32(&old, 4) & !UNMOUNTED).to_be_bytes());
    let now = state.on_disk(HEADER_SECTOR)?;
    // The header is as the change began, during it, or as it left it. Writing the change again is safe in each, and
    // needed in the first, which can't tell a change not begun from one that left the header byte for byte as it was.
    if now != new && now != old && now != unclean {
        return Err(other(format!(
            "{} records a change to this volume, but something else has written the volume since; check it with \
             Disk Utility's First Aid on a Mac",
            path.display()
        )));
    }
    apply(state, &changed, &new)?;
    fs::remove_file(path).map_err(named)?;
    Ok(Redone::Finished)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_the_closest_runs_until_few_enough() {
        let mut state = crate::sectors::Sectors::new(Box::new(injector::mem::MemDevice::new(vec![0u8; 64 * 512])));
        let changed = [1u64, 2, 5, 9, 10, 30].iter().map(|&n| (n, [n as u8; 512])).collect();
        let runs = runs(&mut state.lock(), changed, 2, 1).unwrap();
        assert_eq!(runs.iter().map(|(f, b)| (*f, b.len() / 512)).collect::<Vec<_>>(), [(1, 10), (30, 1)]);
        let (_, joined) = &runs[0];
        assert_eq!(joined[512 * 2], 0, "sector 3 is filled from the disk");
        assert_eq!(joined[512 * 4], 5);
        assert_eq!(joined[512 * 8], 9);
        let _ = &mut state;
    }
}
