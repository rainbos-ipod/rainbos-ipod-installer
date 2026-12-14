//! The converter through its public interface: a music library on a player's volume, or a folder shaped like one,
//! goes in, and `RainbOS/art/covers.bin` comes out. Each test builds a small library: an iTunesDB and music files
//! with pictures embedded the way iTunes embeds them.

use image::{GrayImage, ImageFormat, Luma, Rgb, RgbImage};
use player_volume::Volume;
use std::io::Cursor;
use std::path::{Path, PathBuf};

// ---- Building a library -------------------------------------------------------------------------------------------

struct Track<'a> {
    album: &'a str,
    artist: &'a str,
    /// The file's name under iPod_Control/Music/F00, and its bytes.
    file: &'a str,
    bytes: Vec<u8>,
}

fn string_mhod(kind: u32, text: &str) -> Vec<u8> {
    let body: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut m = b"mhod".to_vec();
    for v in [0x18, 0x28 + body.len() as u32, kind, 0, 0, 1, body.len() as u32, 1, 0] {
        m.extend_from_slice(&v.to_le_bytes());
    }
    m.extend_from_slice(&body);
    m
}

fn chunk(tag: &[u8; 4], header_len: usize, fields: &[(usize, u32)], children: &[u8], total: bool) -> Vec<u8> {
    let mut c = vec![0u8; header_len];
    c[..4].copy_from_slice(tag);
    c[4..8].copy_from_slice(&(header_len as u32).to_le_bytes());
    if total {
        c[8..12].copy_from_slice(&((header_len + children.len()) as u32).to_le_bytes());
    }
    for &(at, v) in fields {
        c[at..at + 4].copy_from_slice(&v.to_le_bytes());
    }
    c.extend_from_slice(children);
    c
}

/// An iTunesDB in the shape the 3.1.1 importer reads: mhbd, one track list, mhits with string mhods. Each track's
/// database ID, at `+0x70`, is its place in the list from 1.
fn itunesdb(tracks: &[Track]) -> Vec<u8> {
    itunesdb_shaped(tracks, 0xf4, &[])
}

/// As `itunesdb`, with mhit headers `mhit_len` long, and the artwork IDs at `+0x160` when they reach it.
fn itunesdb_shaped(tracks: &[Track], mhit_len: usize, artwork_ids: &[u32]) -> Vec<u8> {
    let mut mhits = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let mut mhods = string_mhod(1, &format!("Song {i}"));
        if !t.album.is_empty() {
            mhods.extend(string_mhod(3, t.album));
        }
        mhods.extend(string_mhod(4, t.artist));
        mhods.extend(string_mhod(2, &format!(":iPod_Control:Music:F00:{}", t.file)));
        let n = if t.album.is_empty() { 3 } else { 4 };
        let mut fields = vec![(0x0c, n), (0x10, 100 + i as u32), (0x70, i as u32 + 1)];
        if let Some(&id) = artwork_ids.get(i) {
            fields.push((0x160, id));
        }
        mhits.extend(chunk(b"mhit", mhit_len, &fields, &mhods, true));
    }
    let mhlt = chunk(b"mhlt", 0x5c, &[(8, tracks.len() as u32)], &mhits, false);
    let mhsd = chunk(b"mhsd", 0x60, &[(0x0c, 1)], &mhlt, true);
    chunk(b"mhbd", 0x68, &[(0x0c, 1), (0x10, 0x0d), (0x14, 1)], &mhsd, true)
}

fn library(name: &str, tracks: &[Track]) -> PathBuf {
    library_with_db(name, tracks, itunesdb(tracks))
}

fn library_with_db(name: &str, tracks: &[Track], db: Vec<u8>) -> PathBuf {
    let root = std::env::temp_dir().join(format!("album-art-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("iPod_Control/iTunes")).unwrap();
    std::fs::create_dir_all(root.join("iPod_Control/Music/F00")).unwrap();
    std::fs::write(root.join("iPod_Control/iTunes/iTunesDB"), db).unwrap();
    for t in tracks {
        std::fs::write(root.join("iPod_Control/Music/F00").join(t.file), &t.bytes).unwrap();
    }
    root
}

/// A tiny MPEG frame, so a file reads as audio after its tag.
const AUDIO: [u8; 8] = [0xff, 0xfb, 0x90, 0xc0, 0, 0, 0, 0];

fn syncsafe(n: usize) -> [u8; 4] {
    [(n >> 21) as u8 & 0x7f, (n >> 14) as u8 & 0x7f, (n >> 7) as u8 & 0x7f, n as u8 & 0x7f]
}

/// An ID3v2.3 APIC frame: Latin-1 description `desc`, then the picture.
fn apic(mime: &str, kind: u8, desc: &str, data: &[u8]) -> Vec<u8> {
    let mut body = vec![0u8];
    body.extend_from_slice(mime.as_bytes());
    body.push(0);
    body.push(kind);
    body.extend_from_slice(desc.as_bytes());
    body.push(0);
    body.extend_from_slice(data);
    let mut frame = b"APIC".to_vec();
    frame.extend_from_slice(&(body.len() as u32).to_be_bytes());
    frame.extend_from_slice(&[0, 0]);
    frame.extend_from_slice(&body);
    frame
}

/// An MP3 with an ID3v2.3 tag holding these frames.
fn mp3_of(frames: &[Vec<u8>]) -> Vec<u8> {
    let frames = frames.concat();
    let mut f = b"ID3\x03\x00\x00".to_vec();
    f.extend_from_slice(&syncsafe(frames.len()));
    f.extend_from_slice(&frames);
    f.extend_from_slice(&AUDIO);
    f
}

/// An MP3 with an ID3v2.3 tag holding one APIC frame per picture, each `(picture type, image bytes)`.
fn mp3_with(pictures: &[(u8, Vec<u8>)]) -> Vec<u8> {
    mp3_of(&pictures.iter().map(|(kind, data)| apic("image/png", *kind, "cover", data)).collect::<Vec<_>>())
}

/// An MP3 with an ID3v2.4 tag holding a title frame and then one front cover APIC frame, with a description long
/// enough that the frame's size reads differently as a syncsafe and as a plain integer. iTunes writes the plain one.
fn mp3_v24(picture: &[u8], plain_sizes: bool, apic_first: bool) -> Vec<u8> {
    let frame = |id: &[u8; 4], body: &[u8]| {
        let mut f = id.to_vec();
        f.extend_from_slice(&if plain_sizes { (body.len() as u32).to_be_bytes() } else { syncsafe(body.len()) });
        f.extend_from_slice(&[0, 0]);
        f.extend_from_slice(body);
        f
    };
    let mut apic = vec![0u8];
    apic.extend_from_slice(b"image/png\0\x03");
    apic.extend_from_slice(&[b'd'; 200]);
    apic.push(0);
    apic.extend_from_slice(picture);
    let title = frame(b"TIT2", b"\0A song title long enough that its size passes one hundred and twenty-seven bytes, \
        as a long title does when iTunes writes it in plain sizes and a syncsafe reader steps somewhere else");
    let apic = frame(b"APIC", &apic);
    let frames = if apic_first { [apic, title].concat() } else { [title, apic].concat() };
    let mut f = b"ID3\x04\x00\x00".to_vec();
    f.extend_from_slice(&syncsafe(frames.len() + 64));
    f.extend_from_slice(&frames);
    f.extend_from_slice(&[0; 64]);
    f.extend_from_slice(&AUDIO);
    f
}

fn atom(tag: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut a = ((8 + body.len()) as u32).to_be_bytes().to_vec();
    a.extend_from_slice(tag);
    a.extend_from_slice(body);
    a
}

/// An MP4 file with a `covr` item in moov/udta/meta/ilst, after a media data atom as iTunes lays them out.
fn m4a_with(picture: &[u8]) -> Vec<u8> {
    m4a_with_all(&[picture])
}

/// An MP4 file whose `covr` item holds one `data` atom for each picture, in order.
fn m4a_with_all(pictures: &[&[u8]]) -> Vec<u8> {
    let mut covr = Vec::new();
    for picture in pictures {
        let mut data = vec![0, 0, 0, 13, 0, 0, 0, 0]; // type 13, JPEG; the converter reads either
        data.extend_from_slice(picture);
        covr.extend(atom(b"data", &data));
    }
    let ilst = atom(b"ilst", &atom(b"covr", &covr));
    let mut meta = vec![0u8; 4];
    meta.extend(atom(b"hdlr", &[0u8; 25]));
    meta.extend(ilst);
    let moov = atom(b"moov", &atom(b"udta", &atom(b"meta", &meta)));
    let mut f = atom(b"ftyp", b"M4A \0\0\0\0M4A mp42isom");
    f.extend(atom(b"mdat", &[0u8; 64]));
    f.extend(moov);
    f
}

fn png(img: &GrayImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Png).unwrap();
    out.into_inner()
}

fn jpeg(img: &RgbImage) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, ImageFormat::Jpeg).unwrap();
    out.into_inner()
}

fn solid(side: u32, grey: u8) -> Vec<u8> {
    png(&GrayImage::from_pixel(side, side, Luma([grey])))
}

// ---- iOpenPod's thumbnails ------------------------------------------------------------------------------------------

/// A 320 x 320 RGB565 little-endian thumbnail, each pixel from `px(x, y)`.
fn thumbnail(px: impl Fn(u32, u32) -> u16) -> Vec<u8> {
    (0..320).flat_map(|y| (0..320).map(move |x| (x, y))).flat_map(|(x, y)| px(x, y).to_le_bytes()).collect()
}

/// An ArtworkDB string mhod, type 3, holding `name` in UTF-16LE.
fn name_mhod(name: &str) -> Vec<u8> {
    let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut body = (units.len() as u32).to_le_bytes().to_vec();
    body.extend_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
    body.extend_from_slice(&units);
    chunk(b"mhod", 0x18, &[(0x0c, 3)], &body, true)
}

/// Writes iPod_Control/Artwork/ArtworkDB and F1060_1.ithmb as iOpenPod writes them for a player without native
/// artwork: one mhii for each `(image ID, the track's database ID or 0, thumbnail)`, whose type 2 mhod holds an mhni
/// naming the file and the thumbnail's offset in it, then the album list and the file list.
fn artworkdb(root: &Path, images: &[(u32, u64, Vec<u8>)]) {
    let mut ithmb = Vec::new();
    let mut mhiis = Vec::new();
    for (id, track, px) in images {
        let mhni = chunk(b"mhni", 0x4c, &[(0x0c, 1), (0x10, 1060), (0x14, ithmb.len() as u32), (0x18, px.len() as u32),
            (0x20, 320 | 320 << 16), (0x28, px.len() as u32)], &name_mhod(":F1060_1.ithmb"), true);
        let container = chunk(b"mhod", 0x18, &[(0x0c, 2)], &mhni, true);
        let mut mhii = chunk(b"mhii", 0x98, &[(0x0c, 1), (0x10, *id), (0x30, 750000)], &container, true);
        mhii[0x14..0x1c].copy_from_slice(&track.to_le_bytes());
        mhiis.extend(mhii);
        ithmb.extend_from_slice(px);
    }
    let mhli = chunk(b"mhli", 0x5c, &[(8, images.len() as u32)], &mhiis, false);
    let images_ds = chunk(b"mhsd", 0x60, &[(0x0c, 1)], &mhli, true);
    let albums_ds = chunk(b"mhsd", 0x60, &[(0x0c, 2)], &chunk(b"mhla", 0x5c, &[], &[], false), true);
    let mhif = chunk(b"mhif", 0x7c, &[(0x10, 1060), (0x14, 204800)], &[], true);
    let files_ds = chunk(b"mhsd", 0x60, &[(0x0c, 3)], &chunk(b"mhlf", 0x5c, &[(8, 1)], &mhif, false), true);
    let mhfd = chunk(b"mhfd", 0x84, &[(0x10, 2), (0x14, 3), (0x1c, 100 + images.len() as u32)],
        &[images_ds, albums_ds, files_ds].concat(), true);
    std::fs::create_dir_all(root.join("iPod_Control/Artwork")).unwrap();
    std::fs::write(root.join("iPod_Control/Artwork/ArtworkDB"), mhfd).unwrap();
    std::fs::write(root.join("iPod_Control/Artwork/F1060_1.ithmb"), ithmb).unwrap();
}

// ---- Reading covers.bin, by the layout in rainbos-4g's docs/research/album-art-on-the-4g-mono.md ---------------

struct Covers {
    entries: Vec<(u64, u32)>,
    pictures: Vec<Vec<u8>>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(b[at..at + 2].try_into().unwrap())
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

fn read_covers(root: &Path) -> Covers {
    let b = std::fs::read(root.join("RainbOS/art/covers.bin")).unwrap();
    assert_eq!(&b[..4], b"RBA1");
    assert_eq!((u16_at(&b, 4), u16_at(&b, 6), u16_at(&b, 8), u16_at(&b, 10)), (2, 48, 12, 2));
    assert_eq!(u32_at(&b, 0x10), 32);
    assert_eq!(u32_at(&b, 0x1c), 0);
    let (n, pics, pic_at) = (u32_at(&b, 0x0c) as usize, u32_at(&b, 0x14) as usize, u32_at(&b, 0x18) as usize);
    assert_eq!(pic_at, 32 + 12 * n);
    assert_eq!(b.len(), pic_at + 576 * pics);
    let entries = (0..n)
        .map(|i| (u64::from_le_bytes(b[32 + 12 * i..40 + 12 * i].try_into().unwrap()), u32_at(&b, 40 + 12 * i)))
        .collect();
    let pictures = (0..pics).map(|i| b[pic_at + 576 * i..pic_at + 576 * (i + 1)].to_vec()).collect();
    Covers { entries, pictures }
}

/// A picture's 48 x 48 pixels as levels, 0 white to 3 black.
fn levels(picture: &[u8]) -> Vec<Vec<u8>> {
    (0..48).map(|y| (0..48).map(|x| (picture[y * 12 + x / 4] >> (6 - 2 * (x % 4))) & 3).collect()).collect()
}

// Keys computed outside this code: FNV-1a 64 over the album's UTF-16LE bytes, a zero unit and the artist's.
const OWLS_BIRDS: u64 = 0xeace5d64107bf834;
const NIGHT_BIRDS: u64 = 0xeed8b33aa940904f;
const OWLS_MOTHS: u64 = 0x5af34604c5da5cef;
const BARE_MOTHS: u64 = 0xf9a6f43990f0822c;
/// The picture index of an album that was scanned and has no art.
const NO_ART: u32 = 0xffff_ffff;

// ---- Tests ----------------------------------------------------------------------------------------------------------

#[test]
fn an_album_with_a_cover_in_its_mp3s_gets_one_entry_and_its_picture() {
    let black = mp3_with(&[(3, solid(300, 0))]);
    let root = library("one", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: black.clone() },
        Track { album: "Owls", artist: "Birds", file: "B.mp3", bytes: black },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!((summary.entries, summary.pictures), (1, 1));
    let c = read_covers(&root);
    assert_eq!(c.entries, vec![(OWLS_BIRDS, 0)]);
    assert_eq!(c.pictures[0], vec![0xff; 576]);
}

#[test]
fn a_cover_in_an_mp4_file_is_read_and_cropped_to_its_centred_square() {
    // 300 x 100: a black square in the middle, white either side, so only the crop leaves the picture all black.
    let mut img = RgbImage::from_pixel(300, 100, Rgb([255, 255, 255]));
    for y in 0..100 {
        for x in 100..200 {
            img.put_pixel(x, y, Rgb([0, 0, 0]));
        }
    }
    let root = library("mp4", &[Track { album: "Night", artist: "Birds", file: "A.m4a", bytes: m4a_with(&jpeg(&img)) }]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    let c = read_covers(&root);
    assert_eq!(c.entries, vec![(NIGHT_BIRDS, 0)]);
    let black = levels(&c.pictures[0]).iter().flatten().filter(|&&l| l == 3).count();
    assert!(black >= 48 * 48 - 48, "{black} of 2304 pixels black");
}

#[test]
fn an_album_without_art_gets_a_no_art_entry_one_without_a_name_none_and_a_shared_picture_is_stored_once() {
    let white = mp3_with(&[(3, solid(64, 255))]);
    let root = library("mixed", &[
        Track { album: "Owls", artist: "Moths", file: "A.mp3", bytes: white.clone() },
        Track { album: "Bare", artist: "Moths", file: "B.mp3", bytes: AUDIO.to_vec() },
        Track { album: "", artist: "Moths", file: "C.mp3", bytes: white.clone() },
        // A compilation: one album, two track artists, one entry each.
        Track { album: "Owls", artist: "Birds", file: "D.mp3", bytes: white.clone() },
        Track { album: "Night", artist: "Birds", file: "E.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!((summary.tracks, summary.entries, summary.without_art, summary.pictures), (5, 3, 1, 2));
    let c = read_covers(&root);
    let mut expected = vec![(OWLS_MOTHS, 0), (OWLS_BIRDS, 0), (NIGHT_BIRDS, 1), (BARE_MOTHS, NO_ART)];
    expected.sort();
    assert_eq!(c.entries, expected);
    assert_eq!(c.pictures, vec![vec![0; 576], vec![0xff; 576]]);
}

#[test]
fn an_album_takes_the_picture_of_a_later_track_when_its_first_have_none() {
    let root = library("later", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Owls", artist: "Birds", file: "B.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Owls", artist: "Birds", file: "C.mp3", bytes: mp3_with(&[(4, b"broken".to_vec())]) },
        Track { album: "Owls", artist: "Birds", file: "D.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!((summary.entries, summary.without_art), (1, 0));
    assert_eq!(read_covers(&root).entries, vec![(OWLS_BIRDS, 0)]);
}

#[test]
fn the_front_cover_wins_over_other_pictures_in_the_same_tag() {
    // Type 4 is the back cover, type 3 the front.
    let bytes = mp3_with(&[(4, solid(64, 255)), (3, solid(64, 0))]);
    let root = library("front", &[Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes }]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!(read_covers(&root).pictures[0], vec![0xff; 576]);
}

#[test]
fn a_mid_grey_dithers_to_a_mix_of_the_two_middle_shades() {
    // 50% grey sits halfway between light grey (1/3 black) and dark grey (2/3 black).
    let root = library("grey", &[Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, solid(96, 128))]) }]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    let px: Vec<u8> = levels(&read_covers(&root).pictures[0]).into_iter().flatten().collect();
    assert!(px.iter().all(|&l| l == 1 || l == 2), "only the middle shades");
    let dark = px.iter().filter(|&&l| l == 2).count();
    assert!((1000..1300).contains(&dark), "{dark} of 2304 dark grey");
}

#[test]
fn a_picture_that_does_not_decode_is_reported_and_the_rest_still_written() {
    let root = library("broken", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, b"not a picture".to_vec())]) },
        Track { album: "Night", artist: "Birds", file: "B.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!(summary.problems.len(), 1);
    assert!(summary.problems[0].0.ends_with("A.mp3"));
    // Its album was scanned and has no art a person could see, so it shows as stock rather than as waiting.
    let mut expected = vec![(NIGHT_BIRDS, 0), (OWLS_BIRDS, NO_ART)];
    expected.sort();
    assert_eq!(read_covers(&root).entries, expected);
}

#[test]
fn long_names_key_on_the_first_255_units_as_the_player_keeps_them() {
    let (album, artist) = ("x".repeat(300), "y".repeat(260));
    let root = library("long", &[Track { album: &album, artist: &artist, file: "A.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) }]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!(read_covers(&root).entries, vec![(0x1c9f945efd784f9c, 0)]);
}

#[test]
fn a_volume_without_a_database_is_refused() {
    let root = std::env::temp_dir().join(format!("album-art-{}-empty", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let e = album_art::write(&root, &mut |_, _| {}).unwrap_err();
    assert!(e.contains("iTunesDB"), "{e}");
    assert!(!root.join("RainbOS/art/covers.bin").exists());
}

#[test]
fn progress_counts_albums_read_from_none_to_all_one_at_a_time() {
    let black = mp3_with(&[(3, solid(64, 0))]);
    // Tracks of two albums interleaved, as a database lists them, and one with no album, which isn't counted.
    let root = library("progress", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Bare", artist: "Moths", file: "B.mp3", bytes: AUDIO.to_vec() },
        Track { album: "", artist: "Moths", file: "C.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Owls", artist: "Birds", file: "D.mp3", bytes: black },
        Track { album: "Bare", artist: "Moths", file: "E.mp3", bytes: AUDIO.to_vec() },
    ]);
    let mut seen = Vec::new();
    let summary = album_art::write(&root, &mut |done, total| seen.push((done, total))).unwrap();
    assert_eq!(seen, vec![(0, 2), (1, 2), (2, 2)]);
    assert_eq!((summary.entries, summary.without_art), (1, 1));
}

#[test]
fn writing_covers_removes_what_a_players_update_left_behind() {
    // A whole covers.new would replace the new covers.bin at the player's next open, and update.tmp holds pictures
    // for an older file's entries.
    let root = library("leftovers", &[Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) }]);
    std::fs::create_dir_all(root.join("RainbOS/art")).unwrap();
    std::fs::write(root.join("RainbOS/art/covers.new"), b"RBA1 older").unwrap();
    std::fs::write(root.join("RainbOS/art/update.tmp"), b"pictures").unwrap();
    album_art::write(&root, &mut |_, _| {}).unwrap();
    assert!(!root.join("RainbOS/art/covers.new").exists());
    assert!(!root.join("RainbOS/art/update.tmp").exists());
    assert_eq!(read_covers(&root).entries, vec![(OWLS_BIRDS, 0)]);
}

#[test]
fn id3v24_frames_are_read_with_syncsafe_sizes_and_with_the_plain_sizes_itunes_writes() {
    let black = solid(64, 0);
    let root = library("v24", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_v24(&black, false, false) },
        Track { album: "Night", artist: "Birds", file: "B.mp3", bytes: mp3_v24(&black, true, false) },
        Track { album: "Owls", artist: "Moths", file: "C.mp3", bytes: mp3_v24(&black, true, true) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert!(summary.problems.is_empty(), "{:?}", summary.problems);
    let c = read_covers(&root);
    let mut expected = vec![(OWLS_BIRDS, 0), (NIGHT_BIRDS, 0), (OWLS_MOTHS, 0)];
    expected.sort();
    assert_eq!(c.entries, expected);
    assert_eq!(c.pictures, vec![vec![0xff; 576]]);
}

#[test]
fn a_jpeg_cut_off_before_its_end_is_a_broken_picture_not_art() {
    let mut img = RgbImage::new(300, 300);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = Rgb([(x * 255 / 299) as u8, (y * 255 / 299) as u8, 128]);
    }
    let whole = jpeg(&img);
    let root = library("cut", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, whole[..whole.len() / 2].to_vec())]) },
        Track { album: "Night", artist: "Birds", file: "B.mp3", bytes: mp3_with(&[(3, whole.clone())]) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!(summary.problems.len(), 1, "{:?}", summary.problems);
    assert!(summary.problems[0].0.ends_with("A.mp3"));
    let mut expected = vec![(NIGHT_BIRDS, 0), (OWLS_BIRDS, NO_ART)];
    expected.sort();
    assert_eq!(read_covers(&root).entries, expected);
}

#[test]
fn transparent_areas_of_a_png_come_out_white() {
    // Black everywhere, with the right half fully transparent: it shows as the white it is drawn on.
    let img = image::RgbaImage::from_fn(96, 96, |x, _| image::Rgba([0, 0, 0, if x < 48 { 255 } else { 0 }]));
    let mut bytes = Cursor::new(Vec::new());
    img.write_to(&mut bytes, ImageFormat::Png).unwrap();
    let root = library("alpha", &[Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, bytes.into_inner())]) }]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    let px = levels(&read_covers(&root).pictures[0]);
    let (left, right): (Vec<u8>, Vec<u8>) = (
        px.iter().flat_map(|r| r[..20].to_vec()).collect(),
        px.iter().flat_map(|r| r[28..].to_vec()).collect(),
    );
    assert!(left.iter().all(|&l| l == 3), "the opaque half is black");
    assert!(right.iter().all(|&l| l == 0), "the transparent half is white");
}

#[test]
fn each_picture_in_a_file_is_tried_front_cover_first_until_one_decodes() {
    let (black, white) = (solid(64, 0), solid(64, 255));
    let root = library("every", &[
        // A broken front cover, then a good other picture.
        Track { album: "Owls", artist: "Birds", file: "A.mp3",
            bytes: mp3_with(&[(4, b"broken back".to_vec()), (3, b"broken front".to_vec()), (0, black.clone())]) },
        // A linked front cover, which holds a URL and no picture, then an embedded other picture.
        Track { album: "Night", artist: "Birds", file: "B.mp3",
            bytes: mp3_of(&[apic("-->", 3, "", b"http://example.com/cover.png"), apic("image/png", 0, "", &black)]) },
        // A picture whose description runs to 300 bytes.
        Track { album: "Owls", artist: "Moths", file: "C.mp3", bytes: mp3_of(&[apic("image/png", 3, &"d".repeat(300), &black)]) },
        // A BMP, which the converter does not read, then a picture it does.
        Track { album: "Bare", artist: "Moths", file: "D.m4a", bytes: m4a_with_all(&[b"BM a bitmap", &black, &white]) },
    ]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert!(summary.problems.is_empty(), "{:?}", summary.problems);
    let c = read_covers(&root);
    let mut expected = vec![(OWLS_BIRDS, 0), (NIGHT_BIRDS, 0), (OWLS_MOTHS, 0), (BARE_MOTHS, 0)];
    expected.sort();
    assert_eq!(c.entries, expected);
    assert_eq!(c.pictures, vec![vec![0xff; 576]]);
}

#[test]
fn iopenpod_thumbnails_give_an_album_its_picture_ahead_of_embedded_covers() {
    let (black, white) = (thumbnail(|_, _| 0), thumbnail(|_, _| 0xffff));
    let root = library("thumbnails", &[
        // 1, 2: an album whose files have no cover; only its second song has a thumbnail.
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Owls", artist: "Birds", file: "B.mp3", bytes: AUDIO.to_vec() },
        // 3: a cover edited in iOpenPod: the file keeps the old white one, the thumbnail holds the new black one.
        Track { album: "Night", artist: "Birds", file: "C.mp3", bytes: mp3_with(&[(3, solid(64, 255))]) },
        // 4: an Apple-synced song, with no thumbnail, keeps its embedded cover.
        Track { album: "Owls", artist: "Moths", file: "D.mp3", bytes: mp3_with(&[(3, solid(64, 255))]) },
        // 5: pure blue, which reads as a light green if the bytes are taken big-endian.
        Track { album: "Bare", artist: "Moths", file: "E.mp3", bytes: AUDIO.to_vec() },
    ]);
    artworkdb(&root, &[(100, 2, black.clone()), (101, 3, black), (102, 5, thumbnail(|_, _| 0x001f)), (103, 0, white)]);
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert!(summary.problems.is_empty(), "{:?}", summary.problems);
    let c = read_covers(&root);
    let picture = |k| c.pictures[c.entries.iter().find(|e| e.0 == k).unwrap().1 as usize].clone();
    assert_eq!(c.entries.len(), 4);
    assert_eq!(picture(OWLS_BIRDS), vec![0xff; 576]);
    assert_eq!(picture(NIGHT_BIRDS), vec![0xff; 576]);
    assert_eq!(picture(OWLS_MOTHS), vec![0; 576]);
    let blue: Vec<u8> = levels(&picture(BARE_MOTHS)).into_iter().flatten().collect();
    // Luminance 0.07: black with about one pixel in five dark grey.
    assert!(blue.iter().all(|&l| l >= 2) && blue.iter().filter(|&&l| l == 3).count() > 1600, "blue is nearly black");
}

#[test]
fn a_thumbnail_keeps_its_rows_and_is_found_by_the_tracks_artwork_id_when_the_mhit_has_one() {
    // Left half black, right half white. The mhii names no track; the mhit's +0x160 names the image.
    let tracks = [Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: AUDIO.to_vec() }];
    let root = library_with_db("direct", &tracks, itunesdb_shaped(&tracks, 0x184, &[107]));
    artworkdb(&root, &[(106, 1, thumbnail(|_, _| 0xffff)), (107, 0, thumbnail(|x, _| if x < 160 { 0 } else { 0xffff }))]);
    album_art::write(&root, &mut |_, _| {}).unwrap();
    let px = levels(&read_covers(&root).pictures[0]);
    assert!(px.iter().all(|r| r[..20].iter().all(|&l| l == 3) && r[28..].iter().all(|&l| l == 0)));
}

#[test]
fn a_thumbnail_that_cannot_be_read_falls_back_to_the_embedded_cover_and_is_reported() {
    let root = library("thumb-gone", &[
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: mp3_with(&[(3, solid(64, 0))]) },
    ]);
    artworkdb(&root, &[(100, 1, thumbnail(|_, _| 0xffff))]);
    std::fs::write(root.join("iPod_Control/Artwork/F1060_1.ithmb"), b"cut").unwrap();
    let summary = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!(summary.problems.len(), 1, "{:?}", summary.problems);
    assert_eq!(read_covers(&root).pictures, vec![vec![0xff; 576]]);
}

#[test]
fn makes_the_same_covers_bin_on_an_hfs_plus_volume_the_installer_opens_itself() {
    let tracks = [
        Track { album: "Owls", artist: "Birds", file: "A.mp3", bytes: AUDIO.to_vec() },
        Track { album: "Night", artist: "Birds", file: "B.mp3", bytes: mp3_with(&[(3, solid(64, 255))]) },
        Track { album: "Owls", artist: "Moths", file: "C.m4a", bytes: m4a_with(&png(&GrayImage::from_pixel(64, 64, Luma([0])))) },
        Track { album: "Bare", artist: "Moths", file: "D.mp3", bytes: AUDIO.to_vec() },
    ];
    let root = library("hfs", &tracks);
    artworkdb(&root, &[(100, 1, thumbnail(|x, _| if x < 160 { 0 } else { 0xffff }))]);
    std::fs::create_dir_all(root.join("RainbOS/art")).unwrap();
    std::fs::write(root.join("RainbOS/art/covers.new"), b"RBA1 older").unwrap();

    let redo = root.with_extension("redo");
    std::fs::create_dir_all(&redo).unwrap();
    let dev = player_volume::testing::CutDevice::new(player_volume::testing::blank(16 << 20), None, 1).0;
    let (hfs, _) = player_volume::hfs::Hfs::open(Box::new(dev), "hfs", &redo).unwrap();
    player_volume::testing::copy_in(&root, &hfs).unwrap();

    let on_hfs = album_art::write(&hfs, &mut |_, _| {}).unwrap();
    let in_folder = album_art::write(&root, &mut |_, _| {}).unwrap();
    assert_eq!((on_hfs.entries, on_hfs.without_art, on_hfs.pictures), (3, 1, 3));
    assert_eq!((on_hfs.entries, on_hfs.without_art, on_hfs.pictures), (in_folder.entries, in_folder.without_art, in_folder.pictures));
    assert_eq!(hfs.read(album_art::COVERS_PATH).unwrap(), std::fs::read(root.join(album_art::COVERS_PATH)).unwrap());
    assert_eq!(hfs.stat("RainbOS/art/covers.new").unwrap_err().kind(), std::io::ErrorKind::NotFound);
    assert_eq!(hfs.check().unwrap(), Vec::<String>::new());
}
