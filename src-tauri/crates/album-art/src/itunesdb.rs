//! The tracks of an iTunesDB, as far as covers need them: album, artist and file.
//!
//! The database is a tree of chunks, each a four-byte tag, its header length at `+4` and, for most, its total
//! length at `+8`. `mhbd` holds `mhsd` sections; section type 1 (`+0x0c`) holds an `mhlt` whose `+8` counts the
//! `mhit` track records after it. A track's strings are `mhod` chunks after its header, `+0x0c` their kind: 2 the
//! path, 3 the album, 4 the artist. A string's length in bytes is at `+0x1c` and its UTF-16LE units at `+0x28`.

pub struct Track {
    /// UTF-16 code units exactly as the database holds them; empty when the track has none.
    pub album: Vec<u16>,
    pub artist: Vec<u16>,
    /// The path as the database stores it, such as `:iPod_Control:Music:F00:ABCD.mp3`.
    pub path: String,
}

const KIND_PATH: u32 = 2;
const KIND_ALBUM: u32 = 3;
const KIND_ARTIST: u32 = 4;

fn u32_at(b: &[u8], at: usize) -> Result<u32, String> {
    b.get(at..at + 4).map(|s| u32::from_le_bytes(s.try_into().unwrap())).ok_or_else(|| short(at))
}

fn short(at: usize) -> String {
    format!("the iTunesDB ends inside a chunk at {at:#x}")
}

fn expect(b: &[u8], at: usize, tag: &[u8; 4]) -> Result<(), String> {
    match b.get(at..at + 4) {
        Some(t) if t == tag => Ok(()),
        Some(t) => Err(format!("the iTunesDB has {:?} at {at:#x} where {} belongs", String::from_utf8_lossy(t),
            String::from_utf8_lossy(tag))),
        None => Err(short(at)),
    }
}

pub fn tracks(db: &[u8]) -> Result<Vec<Track>, String> {
    expect(db, 0, b"mhbd")?;
    let end = (u32_at(db, 8)? as usize).min(db.len());
    let mut at = u32_at(db, 4)? as usize;
    let mut out = Vec::new();
    while at + 12 <= end {
        expect(db, at, b"mhsd")?;
        let (header, total) = (u32_at(db, at + 4)? as usize, u32_at(db, at + 8)? as usize);
        if total < header || header == 0 {
            return Err(format!("the iTunesDB's section at {at:#x} has lengths that do not add up"));
        }
        if u32_at(db, at + 12)? == 1 {
            read_track_list(db, at + header, &mut out)?;
        }
        at += total;
    }
    Ok(out)
}

fn read_track_list(db: &[u8], at: usize, out: &mut Vec<Track>) -> Result<(), String> {
    expect(db, at, b"mhlt")?;
    let count = u32_at(db, at + 8)?;
    let mut at = at + u32_at(db, at + 4)? as usize;
    for _ in 0..count {
        expect(db, at, b"mhit")?;
        let (header, total, strings) =
            (u32_at(db, at + 4)? as usize, u32_at(db, at + 8)? as usize, u32_at(db, at + 12)?);
        let mut t = Track { album: Vec::new(), artist: Vec::new(), path: String::new() };
        let mut m = at + header;
        for _ in 0..strings {
            expect(db, m, b"mhod")?;
            let (kind, len) = (u32_at(db, m + 12)?, u32_at(db, m + 8)? as usize);
            if matches!(kind, KIND_PATH | KIND_ALBUM | KIND_ARTIST) {
                let bytes = u32_at(db, m + 0x1c)? as usize;
                let body = db.get(m + 0x28..m + 0x28 + bytes).ok_or_else(|| short(m))?;
                let units: Vec<u16> = body.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                match kind {
                    KIND_PATH => t.path = String::from_utf16_lossy(&units),
                    KIND_ALBUM => t.album = units,
                    _ => t.artist = units,
                }
            }
            if len == 0 {
                return Err(format!("the iTunesDB has an empty mhod at {m:#x}"));
            }
            m += len;
        }
        out.push(t);
        if total < header {
            return Err(format!("the iTunesDB's track at {at:#x} has lengths that do not add up"));
        }
        at += total;
    }
    Ok(())
}
