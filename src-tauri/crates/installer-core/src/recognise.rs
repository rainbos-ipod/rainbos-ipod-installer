//! Recognising a player from what it holds, without the stock binary and without writing: its partition table,
//! its firmware area, and the plain facts the system reports. Each judgement here works on bytes or text, so it is
//! tested on fixtures; reading those bytes from a real player is `platform`'s job.

use crate::model::Model;
use crate::stock::sha256_hex;
use crate::{checks, usb::Identity};
use injector::disk::{mbr_partitions, Partition};
use serde::Serialize;

/// Why the installer won't write to a player, in the shape the seam's `Refusal` has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Refusal {
    UnsupportedModel,
    EarlierBuild,
    UnexpectedLayout { detail: String },
    /// The player could not be read: read access was declined, or the disk failed a read.
    Unreadable { detail: String },
}

fn layout(detail: impl Into<String>) -> Refusal {
    Refusal::UnexpectedLayout { detail: detail.into() }
}

/// Whether a USB identity is the model's.
pub fn supported(usb: &Identity, model: &Model) -> bool {
    model.usb.as_ref().is_some_and(|u| (u.vendor, u.product) == (usb.vendor, usb.product))
}

/// The entries a USB identity belongs to, in the list's order. None means a model the installer has no entry for.
pub fn by_usb<'a>(usb: &Identity, models: &'a [Model]) -> Vec<&'a Model> {
    models.iter().filter(|m| supported(usb, m)).collect()
}

/// Picks among the entries a player's USB identity belongs to the first whose build its firmware area holds, as
/// `firmware` judges it. `area` reads the firmware area where an entry places it. When no entry's build is there,
/// the first entry's refusal is the answer.
pub fn by_firmware<'a>(
    candidates: &[&'a Model],
    mut area: impl FnMut(&Model) -> Result<Vec<u8>, Refusal>,
) -> Result<(&'a Model, Firmware), Refusal> {
    let mut refused = None;
    for &m in candidates {
        match area(m).and_then(|a| firmware(&a, m)) {
            Ok(f) => return Ok((m, f)),
            Err(r) => {
                refused.get_or_insert(r);
            }
        }
    }
    Err(refused.unwrap_or(Refusal::UnsupportedModel))
}

/// Whether a USB identity is an iPod in disk mode: Apple's vendor id and a product id in the iPods' range.
pub fn is_ipod(usb: &Identity) -> bool {
    usb.vendor == 0x05ac && (usb.product >> 8) == 0x12
}

/// The name a person knows an iPod by, from the product id it enumerates with in disk mode.
pub fn ipod_model(product: u16) -> &'static str {
    match product {
        0x1201 => "iPod 3rd generation",
        0x1203 => "iPod 4th generation",
        0x1204 => "iPod photo",
        0x1205 => "iPod mini",
        0x1209 => "iPod 5th generation",
        0x120a => "iPod nano",
        0x1260 | 0x1262 | 0x1263 | 0x1265 | 0x1266 | 0x1267 => "iPod nano",
        0x1261 => "iPod classic",
        _ => "iPod",
    }
}

/// Where the firmware area and the music volume sit on the player's disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskLayout {
    pub firmware: Partition,
    /// The FAT32 music volume, wherever the partition table puts it.
    pub data: Partition,
    /// The volume's MBR entry, counting from 0; macOS names it slice `index + 1`.
    pub data_index: usize,
}

const FAT32: [u8; 2] = [0x0b, 0x0c];

/// Why a disk with an Apple partition map is refused. Apple's restore on Windows formats an iPod for Windows, and
/// on a Mac it formats it for a Mac again.
const MAC_FORMATTED: &str = if cfg!(windows) {
    "it is formatted for a Mac; restore it in iTunes or Apple Devices on this computer to format it for Windows"
} else {
    "it is formatted for a Mac; restore it formatted for Windows"
};

/// Reads the partition table in sector 0: the firmware area must be in the model's MBR entry, and the FAT32 music
/// volume is found wherever it starts, as long as it lies after the firmware area.
pub fn disk_layout(sector0: &[u8], model: &Model) -> Result<DiskLayout, Refusal> {
    let Some(parts) = mbr_partitions(sector0) else {
        if sector0.starts_with(b"ER") {
            return Err(layout(MAC_FORMATTED));
        }
        return Err(layout("its disk has no partition table"));
    };
    let firmware = parts[model.firmware_partition];
    if firmware.kind != 0 || firmware.sectors == 0 {
        return Err(layout(format!("no firmware area in partition {}", model.firmware_partition)));
    }
    let (data_index, data) = parts
        .iter()
        .enumerate()
        .find(|(i, p)| *i != model.firmware_partition && FAT32.contains(&p.kind) && p.sectors > 0)
        .map(|(i, p)| (i, *p))
        .ok_or_else(|| layout("no FAT32 music volume in its partition table"))?;
    if (data.start_lba as u64) < firmware.start_lba as u64 + firmware.sectors as u64 {
        return Err(layout("its music volume starts inside the firmware area"));
    }
    Ok(DiskLayout { firmware, data, data_index })
}

/// What the firmware area says about a player on the supported build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Firmware {
    /// A Rockbox chain loader sits in `osos`, which an install removes.
    pub rockbox: bool,
    /// `osos` is Apple's, byte for byte.
    pub stock_osos: bool,
    /// The SHA-256 of `osos` as the player holds it, which tells an update whether the core must be written.
    pub osos_sha256: String,
}

/// Judges a firmware area against the model entry, with no stock binary at hand: the directory's version and
/// `aupd`'s hash decide the build, as `checks::player` decides it against the binary itself.
pub fn firmware(area: &[u8], model: &Model) -> Result<Firmware, Refusal> {
    let (osos, aupd) = firmware_format::images(area).map_err(|e| layout(e.to_string()))?;
    if osos.data().end > area.len() || aupd.extent().end > area.len() {
        return Err(layout("its directory places an image past the end of the firmware area"));
    }
    if osos.version != model.directory_version || sha256_hex(&area[aupd.extent()]) != model.stock_aupd_sha256 {
        return Err(Refusal::EarlierBuild);
    }
    let osos_sha256 = sha256_hex(&area[osos.data()]);
    Ok(Firmware {
        rockbox: checks::rockbox_loader(area).map_err(layout)?,
        stock_osos: osos_sha256 == model.stock_osos_sha256,
        osos_sha256,
    })
}

/// A disk's size the way the iPod's box and Finder give it: decimal gigabytes, whole above ten.
pub fn capacity(bytes: u64) -> String {
    let gb = bytes as f64 / 1e9;
    if gb >= 10.0 {
        format!("{} GB", gb.round())
    } else {
        format!("{:.1} GB", gb)
    }
}

/// Apple's software version from `iPod_Control/Device/SysInfo`, such as `3.1.1`, read from the build the player
/// shows people (`visibleBuildID`) or, failing that, its `buildID`.
pub fn software_version(sysinfo: &str) -> Option<String> {
    let field = |key: &str| {
        sysinfo.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            (k.trim() == key).then(|| v.trim())?.split_once('(').map(|(_, rest)| rest.trim_end_matches(')').trim().to_string())
        })
    };
    field("visibleBuildID").or_else(|| field("buildID")).filter(|v| !v.is_empty())
}

/// The player's name as Finder and iTunes show it: the title of the iTunesDB's master playlist. The database is
/// chunks with a tag, a header length at `+4` and a total length at `+8`; section type 2 (`+0x0c`) holds an
/// `mhlp` counting its `mhyp` playlists at `+8`, the master one marked by byte `+0x14`, whose `mhod` of kind 1
/// holds the title in UTF-16LE, its byte length at `+0x1c` and its text at `+0x28`.
pub fn ipod_name(db: &[u8]) -> Option<String> {
    let u32_at = |at: usize| db.get(at..at + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize);
    let tag = |at: usize, t: &[u8; 4]| db.get(at..at + 4) == Some(t);
    if !tag(0, b"mhbd") {
        return None;
    }
    let end = u32_at(8)?.min(db.len());
    let mut at = u32_at(4)?;
    while at + 16 <= end && tag(at, b"mhsd") {
        let (header, total) = (u32_at(at + 4)?, u32_at(at + 8)?);
        if u32_at(at + 12)? == 2 && tag(at + header, b"mhlp") {
            let lp = at + header;
            let mut p = lp + u32_at(lp + 4)?;
            for _ in 0..u32_at(lp + 8)? {
                if !tag(p, b"mhyp") {
                    return None;
                }
                if *db.get(p + 0x14)? == 1 {
                    let mut m = p + u32_at(p + 4)?;
                    for _ in 0..u32_at(p + 12)? {
                        if !tag(m, b"mhod") {
                            return None;
                        }
                        if u32_at(m + 12)? == 1 {
                            let text = db.get(m + 0x28..m + 0x28 + u32_at(m + 0x1c)?)?;
                            let units: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
                            return Some(String::from_utf16_lossy(&units)).filter(|n| !n.trim().is_empty());
                        }
                        m += u32_at(m + 8)?.max(1);
                    }
                    return None;
                }
                p += u32_at(p + 8)?.max(1);
            }
        }
        if total == 0 {
            return None;
        }
        at += total;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmware_format::synthetic;

    /// The real model entry, with its stock hashes swapped for those of the synthetic stock area.
    fn model() -> Model {
        let stock = synthetic::stock();
        let (osos, aupd) = firmware_format::images(&stock).unwrap();
        Model {
            stock_osos_sha256: sha256_hex(&stock[osos.data()]),
            stock_aupd_sha256: sha256_hex(&stock[aupd.extent()]),
            ..Model::ipod_4g_mono()
        }
    }

    /// A made-up second model, never shipped: its own USB identity, and a directory version the synthetic stock
    /// area doesn't carry.
    fn made_up() -> Model {
        Model {
            name: "Made-up iPod".into(),
            directory_version: 0x6001,
            usb: Some(crate::model::Usb { vendor: 0x05ac, product: 0x12ff }),
            ..model()
        }
    }

    /// The synthetic stock area with its directory version set to `version`.
    fn stock_at(version: u32) -> Vec<u8> {
        let mut a = synthetic::stock();
        a[0x4200 + 32..0x4200 + 36].copy_from_slice(&version.to_le_bytes());
        a
    }

    #[test]
    fn picks_entries_by_usb_identity() {
        let id = |product| Identity { vendor: 0x05ac, product, name: "iPod".into() };
        let models = [model(), made_up()];
        let names = |product| by_usb(&id(product), &models).iter().map(|m| m.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(0x1203), ["iPod 4th generation (mono)"]);
        assert_eq!(names(0x12ff), ["Made-up iPod"]);
        assert!(names(0x1204).is_empty());
    }

    #[test]
    fn the_firmware_directory_decides_among_entries_sharing_a_usb_identity() {
        let twin = Model { usb: model().usb, ..made_up() };
        let (mono, twin) = (model(), twin);
        let both = [&mono, &twin];
        let picked = |area: Vec<u8>| by_firmware(&both, |_| Ok(area.clone())).map(|(m, _)| m.name.clone());
        assert_eq!(picked(synthetic::stock()).as_deref(), Ok("iPod 4th generation (mono)"));
        assert_eq!(picked(stock_at(0x6001)).as_deref(), Ok("Made-up iPod"));
        // Neither build: the first entry's refusal.
        assert_eq!(picked(stock_at(0x500a)), Err(Refusal::EarlierBuild));
        assert_eq!(by_firmware(&[], |_| unreachable!()).map(|(m, _)| m.name.clone()), Err(Refusal::UnsupportedModel));
    }

    /// Sector 0 with the given (kind, start, sectors) entries.
    fn mbr(entries: &[(u8, u32, u32)]) -> Vec<u8> {
        let mut s = vec![0u8; 512];
        for (n, &(kind, start, sectors)) in entries.iter().enumerate() {
            let e = 0x1be + n * 16;
            s[e + 4] = kind;
            s[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
            s[e + 12..e + 16].copy_from_slice(&sectors.to_le_bytes());
        }
        s[510..512].copy_from_slice(&[0x55, 0xaa]);
        s
    }

    #[test]
    fn finds_the_music_volume_straight_after_the_firmware_area() {
        // The development player's table.
        let l = disk_layout(&mbr(&[(0, 63, 80_262), (0x0b, 80_325, 0x1d10_d63a)]), &model()).unwrap();
        assert_eq!((l.firmware.start_lba, l.data.start_lba, l.data_index), (63, 80_325, 1));
    }

    #[test]
    fn finds_the_music_volume_wherever_the_table_puts_it() {
        let l = disk_layout(&mbr(&[(0, 63, 100_000), (0, 0, 0), (0x0c, 200_000, 50_000)]), &model()).unwrap();
        assert_eq!((l.data.start_lba, l.data_index), (200_000, 2));
    }

    #[test]
    fn refuses_a_table_it_cannot_place_both_partitions_in() {
        let refused = |s: Vec<u8>| match disk_layout(&s, &model()) {
            Err(Refusal::UnexpectedLayout { detail }) => detail,
            other => panic!("{other:?}"),
        };
        assert!(refused(mbr(&[(0x0b, 63, 80_262), (0x0b, 80_325, 9)])).contains("no firmware area"));
        assert!(refused(mbr(&[(0, 63, 80_262)])).contains("no FAT32 music volume"));
        assert!(refused(mbr(&[(0, 63, 80_262), (0x0b, 80_000, 9)])).contains("inside the firmware area"));
        assert!(refused(vec![0; 512]).contains("no partition table"));
        let mut apm = vec![0; 512];
        apm[..2].copy_from_slice(b"ER");
        assert!(refused(apm).contains("formatted for a Mac"));
    }

    #[test]
    fn knows_apples_own_software_and_a_changed_osos() {
        let m = model();
        let judged = |a: &[u8]| firmware(a, &m).map(|f| (f.rockbox, f.stock_osos));
        let stock = firmware(&synthetic::stock(), &m).unwrap();
        assert_eq!((stock.rockbox, stock.stock_osos, stock.osos_sha256), (false, true, m.stock_osos_sha256.clone()));
        // Longer osos, aupd moved: the supported build, osos no longer Apple's.
        assert_eq!(judged(&synthetic::area(0x1400, 0x6000)), Ok((false, false)));
    }

    #[test]
    fn finds_rockboxs_loader() {
        let mut a = synthetic::area(0x1400, 0x6000);
        a[0x4600 + 0x1100..0x4600 + 0x1100 + 15].copy_from_slice(b"Loading Rockbox");
        let osos_sum = firmware_format::byte_sum(&a[0x4600..0x4600 + 0x1400]);
        synthetic::put_entry(&mut a, 0, b"osos", 0, 0x4400, 0x1400, 0x1000, osos_sum);
        assert_eq!(firmware(&a, &model()).map(|f| (f.rockbox, f.stock_osos)), Ok((true, false)));
    }

    #[test]
    fn refuses_an_earlier_build_by_directory_version_or_aupd() {
        let m = model();
        let mut a = synthetic::stock();
        a[0x4200 + 32..0x4200 + 36].copy_from_slice(&0x500au32.to_le_bytes());
        assert_eq!(firmware(&a, &m), Err(Refusal::EarlierBuild));
        let mut b = synthetic::stock();
        b[0x6000 + 0x300] ^= 1;
        assert_eq!(firmware(&b, &m), Err(Refusal::EarlierBuild));
    }

    #[test]
    fn refuses_an_area_with_no_directory() {
        assert!(matches!(firmware(&[0u8; 0x8000], &model()), Err(Refusal::UnexpectedLayout { .. })));
    }

    #[test]
    fn reads_the_version_people_see_from_sysinfo() {
        let sysinfo = "BoardHwName: iPod Q21\nbuildID: 0x03118000 (3.1.1)\nvisibleBuildID: 0x03110000 (3.1.1b)\n";
        assert_eq!(software_version(sysinfo).as_deref(), Some("3.1.1b"));
        assert_eq!(software_version("buildID: 0x03118000 (3.1.1)\n").as_deref(), Some("3.1.1"));
        assert_eq!(software_version("BoardHwName: iPod Q21\n"), None);
    }

    fn chunk(tag: &[u8; 4], header: usize, fields: &[(usize, u32)], children: &[u8]) -> Vec<u8> {
        let mut c = vec![0u8; header];
        c[..4].copy_from_slice(tag);
        c[4..8].copy_from_slice(&(header as u32).to_le_bytes());
        c[8..12].copy_from_slice(&((header + children.len()) as u32).to_le_bytes());
        for &(at, v) in fields {
            c[at..at + 4].copy_from_slice(&v.to_le_bytes());
        }
        c.extend_from_slice(children);
        c
    }

    fn title(text: &str) -> Vec<u8> {
        let body: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut m = chunk(b"mhod", 0x28, &[(0x0c, 1), (0x1c, body.len() as u32)], &body);
        m[4..8].copy_from_slice(&0x18u32.to_le_bytes());
        m
    }

    /// An iTunesDB with an empty track list, then a playlist section: Podcasts, then the master playlist.
    fn itunesdb(name: &str) -> Vec<u8> {
        let tracks = chunk(b"mhsd", 0x60, &[(0x0c, 1)], &chunk(b"mhlt", 0x5c, &[], &[]));
        let podcasts = chunk(b"mhyp", 0x6c, &[(0x0c, 1)], &title("Podcasts"));
        let master = chunk(b"mhyp", 0x6c, &[(0x0c, 1), (0x14, 1)], &title(name));
        let mhlp = chunk(b"mhlp", 0x5c, &[(8, 2)], &[podcasts, master].concat());
        let playlists = chunk(b"mhsd", 0x60, &[(0x0c, 2)], &mhlp);
        chunk(b"mhbd", 0x68, &[], &[tracks, playlists].concat())
    }

    #[test]
    fn names_the_player_from_its_master_playlist() {
        assert_eq!(ipod_name(&itunesdb("∞ Playlist")).as_deref(), Some("∞ Playlist"));
        assert_eq!(ipod_name(&itunesdb(" ")), None);
        assert_eq!(ipod_name(b"not a database"), None);
        let db = itunesdb("Kim's iPod");
        assert_eq!(ipod_name(&db[..db.len() - 6]), None);
    }

    #[test]
    fn gives_capacity_as_the_box_does() {
        assert_eq!(capacity(249_715_154_944), "250 GB");
        assert_eq!(capacity(20_003_880_960), "20 GB");
        assert_eq!(capacity(4_000_000_000), "4.0 GB");
    }

    #[test]
    fn tells_an_ipod_from_other_usb_disks_and_the_supported_one_from_other_ipods() {
        let id = |vendor, product| Identity { vendor, product, name: "iPod".into() };
        let m = model();
        assert!(is_ipod(&id(0x05ac, 0x1203)) && supported(&id(0x05ac, 0x1203), &m));
        assert!(is_ipod(&id(0x05ac, 0x1204)) && !supported(&id(0x05ac, 0x1204), &m));
        assert!(!is_ipod(&id(0x0781, 0x5581)) && !is_ipod(&id(0x05ac, 0x8406)));
    }
}
