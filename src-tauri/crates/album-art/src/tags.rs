//! Finding the picture embedded in a music file: an ID3v2 `APIC` (or v2.2 `PIC`) frame in MP3, or the `covr` item
//! of an MP4 file's `moov/udta/meta/ilst`. Returns the image file's bytes, not decoded.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The front cover if the file has one, else its first picture, else `None`.
pub fn picture(path: &Path) -> Result<Option<Vec<u8>>, String> {
    let mut f = File::open(path).map_err(|e| e.to_string())?;
    let mut head = [0u8; 12];
    let n = read_up_to(&mut f, &mut head)?;
    if n >= 10 && &head[..3] == b"ID3" {
        return id3(&mut f, &head[..10]);
    }
    if n >= 8 && &head[4..8] == b"ftyp" {
        return mp4(&mut f);
    }
    Ok(None)
}

fn read_up_to(f: &mut File, buf: &mut [u8]) -> Result<usize, String> {
    let mut n = 0;
    while n < buf.len() {
        match f.read(&mut buf[n..]).map_err(|e| e.to_string())? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

fn syncsafe(b: &[u8]) -> usize {
    b.iter().take(4).fold(0, |n, &x| (n << 7) | (x & 0x7f) as usize)
}

/// Removes the 0x00 after each 0xFF that unsynchronisation inserts.
fn resync(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        out.push(b[i]);
        if b[i] == 0xff && b.get(i + 1) == Some(&0) {
            i += 1;
        }
        i += 1;
    }
    out
}

fn id3(f: &mut File, header: &[u8]) -> Result<Option<Vec<u8>>, String> {
    let (major, flags) = (header[3], header[5]);
    if !(2..=4).contains(&major) {
        return Ok(None);
    }
    let mut tag = vec![0u8; syncsafe(&header[6..10])];
    f.seek(SeekFrom::Start(10)).map_err(|e| e.to_string())?;
    let n = read_up_to(f, &mut tag)?;
    tag.truncate(n);
    // Tag-wide unsynchronisation, as v2.2 and v2.3 apply it; v2.4 marks it per frame.
    if flags & 0x80 != 0 && major < 4 {
        tag = resync(&tag);
    }
    let mut at = 0;
    if flags & 0x40 != 0 && major >= 3 {
        let len = if major == 4 { syncsafe(&tag) } else { 4 + u32be(&tag, 0) };
        at = len;
    }
    let (id_len, head_len) = if major == 2 { (3, 6) } else { (4, 10) };
    let mut first = None;
    while at + head_len <= tag.len() && tag[at] != 0 {
        let id = &tag[at..at + id_len];
        let size = match major {
            2 => (tag[at + 3] as usize) << 16 | (tag[at + 4] as usize) << 8 | tag[at + 5] as usize,
            3 => u32be(&tag, at + 4),
            _ => syncsafe(&tag[at + 4..]),
        };
        let body_at = at + head_len;
        let Some(body) = tag.get(body_at..body_at + size) else { break };
        let frame_flags = if major == 2 { 0 } else { tag[at + 9] };
        if id == b"APIC" || id == b"PIC" {
            // Compressed or encrypted frames are left alone.
            let (compressed, encrypted) = match major {
                3 => (frame_flags & 0x80 != 0, frame_flags & 0x40 != 0),
                4 => (frame_flags & 0x08 != 0, frame_flags & 0x04 != 0),
                _ => (false, false),
            };
            if !compressed && !encrypted {
                let mut body = body.to_vec();
                if major == 4 {
                    if frame_flags & 0x01 != 0 {
                        body = body.get(4..).unwrap_or_default().to_vec();
                    }
                    if frame_flags & 0x02 != 0 {
                        body = resync(&body);
                    }
                }
                if let Some((kind, data)) = picture_frame(&body, major == 2) {
                    if kind == 3 {
                        return Ok(Some(data));
                    }
                    first.get_or_insert(data);
                }
            }
        }
        at = body_at + size;
    }
    Ok(first)
}

fn u32be(b: &[u8], at: usize) -> usize {
    b.get(at..at + 4).map_or(0, |s| u32::from_be_bytes(s.try_into().unwrap()) as usize)
}

/// An APIC body: encoding, MIME type (v2.2: three-letter format), picture type, description, data.
fn picture_frame(b: &[u8], v22: bool) -> Option<(u8, Vec<u8>)> {
    let encoding = *b.first()?;
    let mut at = 1;
    if v22 {
        at += 3;
    } else {
        at += b.get(at..)?.iter().position(|&c| c == 0)? + 1;
    }
    let kind = *b.get(at)?;
    at += 1;
    // The description ends with one zero byte, or two on a unit boundary in UTF-16.
    if encoding == 1 || encoding == 2 {
        loop {
            let u = b.get(at..at + 2)?;
            at += 2;
            if u == [0, 0] {
                break;
            }
        }
    } else {
        at += b.get(at..)?.iter().position(|&c| c == 0)? + 1;
    }
    Some((kind, b.get(at..)?.to_vec()))
}

/// Walks the atoms from `start` to `end`, returning each child's (type, body start, body end).
fn atoms(f: &mut File, start: u64, end: u64) -> Result<Vec<([u8; 4], u64, u64)>, String> {
    let mut out = Vec::new();
    let mut at = start;
    while at + 8 <= end {
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        let mut h = [0u8; 16];
        if read_up_to(f, &mut h[..8])? < 8 {
            break;
        }
        let mut size = u32::from_be_bytes(h[..4].try_into().unwrap()) as u64;
        let mut body = at + 8;
        if size == 1 {
            if read_up_to(f, &mut h[8..16])? < 8 {
                break;
            }
            size = u64::from_be_bytes(h[8..16].try_into().unwrap());
            body += 8;
        } else if size == 0 {
            size = end - at;
        }
        if size < body - at || at + size > end {
            break;
        }
        out.push((h[4..8].try_into().unwrap(), body, at + size));
        at += size;
    }
    Ok(out)
}

fn child(f: &mut File, (start, end): (u64, u64), tag: &[u8; 4]) -> Result<Option<(u64, u64)>, String> {
    Ok(atoms(f, start, end)?.into_iter().find(|(t, _, _)| t == tag).map(|(_, s, e)| (s, e)))
}

fn mp4(f: &mut File) -> Result<Option<Vec<u8>>, String> {
    let len = f.seek(SeekFrom::End(0)).map_err(|e| e.to_string())?;
    let mut at = (0, len);
    for tag in [b"moov", b"udta", b"meta"] {
        match child(f, at, tag)? {
            Some(a) => at = a,
            None => return Ok(None),
        }
    }
    // meta is a full box: a version and flags word before its children.
    at.0 += 4;
    let Some(ilst) = child(f, at, b"ilst")? else { return Ok(None) };
    let Some(covr) = child(f, ilst, b"covr")? else { return Ok(None) };
    let Some((start, end)) = child(f, covr, b"data")? else { return Ok(None) };
    // data: a type word and a locale word, then the image.
    if end < start + 8 || end - start > 64 << 20 {
        return Ok(None);
    }
    let mut data = vec![0u8; (end - start - 8) as usize];
    f.seek(SeekFrom::Start(start + 8)).map_err(|e| e.to_string())?;
    read_up_to(f, &mut data)?;
    Ok(Some(data))
}
