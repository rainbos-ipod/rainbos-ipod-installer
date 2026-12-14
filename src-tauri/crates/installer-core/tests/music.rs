//! The music database's file sizes on a stand-in volume: a folder with an iTunesDB and music files, as Finder and
//! iOpenPod leave them. Nothing here opens a disk.

use installer_core::{backup, music};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const PLAYER: &str = "ipod-0a1b2c3d4e5f";
const DB: &str = "iPod_Control/iTunes/iTunesDB";

fn folder(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("music-{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn string_mhod(kind: u32, text: &str) -> Vec<u8> {
    let body: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut m = b"mhod".to_vec();
    for v in [0x18, 0x28 + body.len() as u32, kind, 0, 0, 1, body.len() as u32, 1, 0] {
        m.extend(v.to_le_bytes());
    }
    m.extend(body);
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
    c.extend(children);
    c
}

/// A track: its file under `iPod_Control/Music`, the size the database records, and the bytes on the volume, or
/// none when the file is missing.
struct Track {
    file: &'static str,
    recorded: u32,
    real: Option<usize>,
}

/// An iTunesDB of `version` with the tracks, then a playlist section, so a repair can be seen to leave it alone.
fn itunesdb(version: u32, tracks: &[Track]) -> Vec<u8> {
    let mut mhits = Vec::new();
    for (i, t) in tracks.iter().enumerate() {
        let mut mhods = string_mhod(1, &format!("Song {i}"));
        mhods.extend(string_mhod(2, &format!(":iPod_Control:Music:{}", t.file.replace('/', ":"))));
        mhits.extend(chunk(b"mhit", 0xf4, &[(0x0c, 2), (0x10, 100 + i as u32), (0x24, t.recorded), (0x28, 180_000)], &mhods, true));
    }
    let mhlt = chunk(b"mhlt", 0x5c, &[(8, tracks.len() as u32)], &mhits, false);
    let tracks = chunk(b"mhsd", 0x60, &[(0x0c, 1)], &mhlt, true);
    let mhyp = chunk(b"mhyp", 0x6c, &[(0x0c, 1), (0x14, 1)], &string_mhod(1, "Kim's iPod"), true);
    let mhlp = chunk(b"mhlp", 0x5c, &[(8, 1)], &mhyp, false);
    let playlists = chunk(b"mhsd", 0x60, &[(0x0c, 2)], &mhlp, true);
    chunk(b"mhbd", 0xf4, &[(0x0c, 1), (0x10, version), (0x14, 2)], &[tracks, playlists].concat(), true)
}

fn volume(name: &str, version: u32, tracks: &[Track]) -> PathBuf {
    let root = folder(name).join("volume");
    fs::create_dir_all(root.join("iPod_Control/iTunes")).unwrap();
    for t in tracks {
        if let Some(n) = t.real {
            let path = root.join("iPod_Control/Music").join(t.file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, vec![0xffu8; n]).unwrap();
        }
    }
    fs::write(root.join(DB), itunesdb(version, tracks)).unwrap();
    root
}

/// Lyrics written into two files after the database recorded their sizes, one file deleted, one file the database
/// never listed, and macOS's `._` file beside one, which is not music.
fn drifted(name: &str, version: u32) -> PathBuf {
    let root = volume(
        name,
        version,
        &[
            Track { file: "F00/AAAA.mp3", recorded: 1000, real: Some(1400) },
            Track { file: "F00/BBBB.mp3", recorded: 2000, real: Some(2000) },
            Track { file: "F01/CCCC.m4a", recorded: 3000, real: Some(3333) },
            Track { file: "F02/DDDD.mp3", recorded: 4000, real: None },
        ],
    );
    fs::write(root.join("iPod_Control/Music/F01/EEEE.mp3"), b"stray").unwrap();
    fs::write(root.join("iPod_Control/Music/F00/._AAAA.mp3"), b"finder").unwrap();
    root
}

#[test]
fn finds_the_tracks_whose_size_differs_from_their_file_and_reports_missing_and_unlisted_files() {
    let root = drifted("check", 0x75);
    let check = music::check(&root).unwrap();
    assert_eq!(check.tracks, 4);
    let wrong: Vec<_> = check.wrong.iter().map(|w| (w.path.as_str(), w.recorded, w.real)).collect();
    assert_eq!(wrong, [(":iPod_Control:Music:F00:AAAA.mp3", 1000, 1400), (":iPod_Control:Music:F01:CCCC.m4a", 3000, 3333)]);
    assert_eq!(check.missing, [":iPod_Control:Music:F02:DDDD.mp3"]);
    assert_eq!(check.unlisted, ["iPod_Control/Music/F01/EEEE.mp3"]);
}

#[test]
fn repairs_the_sizes_after_a_backup_and_changes_nothing_else() {
    let root = drifted("repair", 0x75);
    let state = root.parent().unwrap().join("state");
    let before = fs::read(root.join(DB)).unwrap();

    let done = music::repair(&root, &state, PLAYER).unwrap();
    assert_eq!(done.fixed, 2);

    let backup = done.backup.expect("a repair that writes takes a backup");
    assert!(backup.starts_with(state.join("backups").join(PLAYER)), "{}", backup.display());
    let (saved, _) = backup::load(&backup).unwrap();
    assert_eq!(saved, before, "the backup holds the database as it was");

    let after = fs::read(root.join(DB)).unwrap();
    // Only the sizes change, and a missing file's track keeps the size it had.
    let mut expected = before.clone();
    for (at, size) in size_fields(&before).into_iter().zip([1400u32, 2000, 3333, 4000]) {
        expected[at..at + 4].copy_from_slice(&size.to_le_bytes());
    }
    assert!(after == expected, "only the tracks' sizes change");
    assert!(!root.join(format!("{DB}.tmp")).exists(), "the database is written under a temporary name and renamed");

    let again = music::check(&root).unwrap();
    assert!(again.wrong.is_empty());
    assert_eq!((again.missing.len(), again.unlisted.len()), (1, 1), "missing and unlisted files are left as they are");
    assert!(root.join("iPod_Control/Music/F01/EEEE.mp3").exists());
}

/// Where each track's size is: `+0x24` in its `mhit`.
fn size_fields(db: &[u8]) -> Vec<usize> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = db[at..].windows(4).position(|w| w == b"mhit") {
        at += i;
        out.push(at + 0x24);
        at += 4;
    }
    out
}

#[test]
fn a_database_whose_sizes_match_is_not_written() {
    let root = volume("clean", 0x75, &[Track { file: "F00/AAAA.mp3", recorded: 10, real: Some(10) }]);
    let state = root.parent().unwrap().join("state");
    let written = fs::metadata(root.join(DB)).unwrap().modified().unwrap();
    assert!(music::check(&root).unwrap().wrong.is_empty());
    let done = music::repair(&root, &state, PLAYER).unwrap();
    assert_eq!((done.fixed, done.backup), (0, None));
    assert_eq!(fs::metadata(root.join(DB)).unwrap().modified().unwrap(), written);
    assert!(!state.exists(), "no backup is taken when nothing is written");
}

#[test]
fn says_apples_sync_wrote_the_database_when_it_is_version_0x75_and_newer_than_rainbos() {
    let mark = |root: &Path, rainbos_age: u64, db_age: u64| {
        let now = SystemTime::now();
        let version = root.join("RainbOS/version.txt");
        fs::create_dir_all(version.parent().unwrap()).unwrap();
        fs::write(&version, "0.4\n").unwrap();
        let set = |p: &Path, age| fs::File::options().write(true).open(p).unwrap().set_modified(now - Duration::from_secs(age)).unwrap();
        set(&version, rainbos_age);
        set(&root.join(DB), db_age);
    };
    let apple = drifted("apple", 0x75);
    assert!(!music::check(&apple).unwrap().apple_sync, "no RainbOS installed, so nothing to say");
    mark(&apple, 3600, 60);
    assert!(music::check(&apple).unwrap().apple_sync);
    mark(&apple, 60, 3600);
    assert!(!music::check(&apple).unwrap().apple_sync, "written before RainbOS was installed");
    let other = drifted("other", 0x19);
    mark(&other, 3600, 60);
    assert!(!music::check(&other).unwrap().apple_sync, "another program wrote it");
}

#[test]
fn a_volume_without_a_database_is_refused() {
    let root = folder("none");
    assert!(music::check(&root).unwrap_err().contains("iTunesDB"));
}

/// Reads, and only reads, a real player's volume that `RAINBOW_MUSIC_VOLUME` names, such as `/Volumes/PLAYLIST`.
#[test]
fn checks_the_volume_rainbow_music_volume_names() {
    let Some(root) = std::env::var_os("RAINBOW_MUSIC_VOLUME") else { return };
    let check = music::check(Path::new(&root)).unwrap();
    eprintln!(
        "{} tracks, {} sizes wrong, {} missing, {} unlisted, written by Apple's sync after RainbOS: {}",
        check.tracks,
        check.wrong.len(),
        check.missing.len(),
        check.unlisted.len(),
        check.apple_sync
    );
    assert!(check.tracks > 0);
}

#[test]
fn checks_and_repairs_an_hfs_plus_volume_the_installer_opens_itself() {
    use player_volume::{hfs::Hfs, testing, Volume};
    let root = drifted("hfs", 0x75);
    let state = root.parent().unwrap().join("state");
    let redo = root.parent().unwrap().join("redo");
    fs::create_dir_all(&redo).unwrap();
    let dev = testing::CutDevice::new(testing::blank(8 << 20), None, 1).0;
    let (hfs, _) = Hfs::open(Box::new(dev), "disk4s3", &redo).unwrap();
    testing::copy_in(&root, &hfs).unwrap();

    let check = music::check(&hfs).unwrap();
    // The database spells the folders in another case than the volume holds them, as FAT and HFS+ both allow.
    assert_eq!(check, music::check(&root).unwrap());
    let done = music::repair(&hfs, &state, PLAYER).unwrap();
    assert_eq!(done.fixed, 2);
    assert_eq!(backup::load(&done.backup.unwrap()).unwrap().1.source, "iPod_Control/iTunes/iTunesDB on disk4s3");
    music::repair(&root, &state, PLAYER).unwrap();
    assert_eq!(hfs.read(DB).unwrap(), fs::read(root.join(DB)).unwrap());
    assert!(music::check(&hfs).unwrap().wrong.is_empty());
    assert_eq!(hfs.check().unwrap(), Vec::<String>::new());
}
