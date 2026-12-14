//! Recognising a player from what it holds, without the stock binary and without writing: its partition table,
//! a master boot record or an Apple partition map,
//! its firmware area, and the plain facts the system reports. Each judgement here works on bytes or text, so it is
//! tested on fixtures; reading those bytes from a real player is `platform`'s job.

use crate::model::Model;
use crate::stock::sha256_hex;
use crate::{checks, hfs_volume, usb::Identity};
use injector::disk::{apple_map, mbr_partitions, Partition};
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
/// the first entry's refusal is the answer, unless it only says the area is another model's: then the first refusal
/// that says more, such as an earlier build of a later candidate's model, is. An earlier build also says more than
/// an unexpected layout or a failed read, which is what an entry that reads the area in the wrong place finds: a
/// 5.5G Video's disk is read by the 5G's entry first, at a quarter of its offset, which a raw device of 2048-byte
/// blocks refuses to read at all.
pub fn by_firmware<'a>(
    candidates: &[&'a Model],
    mut area: impl FnMut(&Model) -> Result<Vec<u8>, Refusal>,
) -> Result<(&'a Model, Firmware), Refusal> {
    let mut refused: Option<Refusal> = None;
    for &m in candidates {
        match area(m).and_then(|a| firmware(&a, m)) {
            Ok(f) => return Ok((m, f)),
            Err(r) if refused.as_ref().is_none_or(|was| says_more(&r, was)) => refused = Some(r),
            Err(_) => {}
        }
    }
    Err(refused.unwrap_or(Refusal::UnsupportedModel))
}

fn says_more(r: &Refusal, was: &Refusal) -> bool {
    *was == Refusal::UnsupportedModel
        || (*r == Refusal::EarlierBuild && matches!(was, Refusal::UnexpectedLayout { .. } | Refusal::Unreadable { .. }))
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

/// Which kind of partition table a disk has: Apple's restore writes a master boot record on Windows and an Apple
/// partition map on a Mac.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Mbr,
    Apple,
}

/// Where the firmware area and the music volume sit on the player's disk, in 512-byte sectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskLayout {
    pub firmware: Partition,
    /// The music volume, FAT32 under an MBR and HFS+ under an Apple partition map, wherever the table puts it.
    pub data: Partition,
    /// The volume's MBR entry or Apple partition map entry, counting from 0; macOS names it slice `index + 1`.
    pub data_index: usize,
    pub scheme: Scheme,
}

const FAT32: [u8; 2] = [0x0b, 0x0c];

/// A system the installer runs on, as far as Mac-formatted players go: macOS writes their HFS+ music volume, Linux
/// writes it when it can mount it read-write (see `volume_on`), and Windows writes it through the installer's own
/// HFS+ writer, `player_volume::hfs::Hfs`, on a disk of 512-byte sectors (see `writes_hfs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    MacOs,
    Linux,
    Windows,
}

/// The system this installer was built for. Any other than macOS or Windows is treated as Linux.
pub const HOST: System = if cfg!(target_os = "macos") {
    System::MacOs
} else if cfg!(windows) {
    System::Windows
} else {
    System::Linux
};

/// What to do about a Mac-formatted player that can't be installed on as it is formatted. Apple's restore formats an
/// iPod for the computer it runs on: for Windows on Windows, and for a Mac again on a Mac.
pub fn mac_advice(system: System) -> &'static str {
    match system {
        System::MacOs => "restore it in Finder or iTunes to format it again",
        System::Linux => "restore it formatted for Windows",
        System::Windows => "restore it in iTunes or Apple Devices on this computer to format it for Windows",
    }
}

/// Why a Mac-formatted player is refused, with the technical `reason` when there is one, and what to do on `system`.
fn mac_formatted_on(reason: Option<&str>, system: System) -> String {
    let advice = mac_advice(system);
    match reason {
        Some(r) => format!("it is formatted for a Mac ({r}); {advice}"),
        None => format!("it is formatted for a Mac; {advice}"),
    }
}

fn mac_formatted(reason: Option<&str>) -> String {
    mac_formatted_on(reason, HOST)
}

/// Whether the start of a disk, `head`, is an Apple partition map rather than an MBR.
pub fn is_apple(head: &[u8]) -> bool {
    head.starts_with(b"ER") && mbr_partitions(head).is_none()
}

/// A refusal of a Mac-formatted player, given the advice `mac_formatted` gives if it lacks it, on a system that
/// can't install on one, so that every refusal says what stands in the way. On macOS and Linux, which can, a refusal
/// is left as it is: the format isn't the problem there. A read that failed is left as it is everywhere, since its
/// remedy is to read again. On Windows the caller asks this only when `writes_hfs` refuses every model the player
/// could be; where Windows installs on a Mac-formatted player, its refusals say only what is wrong.
pub fn on_a_mac(r: Refusal) -> Refusal {
    on_a_mac_on(r, HOST)
}

/// `on_a_mac` as it is on `system`.
pub fn on_a_mac_on(r: Refusal, system: System) -> Refusal {
    if system != System::Windows {
        return r;
    }
    let advice = mac_advice(system);
    match r {
        Refusal::UnexpectedLayout { detail } if detail.contains(advice) => Refusal::UnexpectedLayout { detail },
        Refusal::UnexpectedLayout { detail } => layout(mac_formatted_on(Some(&detail), system)),
        Refusal::EarlierBuild => layout(mac_formatted_on(Some("its software is not the supported build"), system)),
        other => other,
    }
}

/// Reads the partition table at the start of the disk, `head`, at least its sector 0 for an MBR and `disk::HEAD`
/// bytes for an Apple partition map. Under an MBR the firmware area must be in the model's MBR entry, and the FAT32
/// music volume is found wherever it starts, as long as it lies after the firmware area. Under an Apple partition
/// map, see `apple_layout`.
pub fn disk_layout(head: &[u8], model: &Model) -> Result<DiskLayout, Refusal> {
    let Some(parts) = mbr_partitions(head) else {
        return apple_layout(head, model).map_err(layout);
    };
    let parts = in_512_byte_sectors(parts, model).map_err(layout)?;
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
    Ok(DiskLayout { firmware, data, data_index, scheme: Scheme::Mbr })
}

/// An MBR's entries counted in 512-byte sectors. The MBR counts in device sectors, which on a model with
/// 2048-byte sectors, the 5.5G Video, are four of those.
fn in_512_byte_sectors(parts: [Partition; 4], model: &Model) -> Result<[Partition; 4], String> {
    let per = model.sector_size / 512;
    let mut out = parts;
    for p in &mut out {
        match (p.start_lba.checked_mul(per), p.sectors.checked_mul(per)) {
            (Some(start_lba), Some(sectors)) => *p = Partition { start_lba, sectors, ..*p },
            _ => return Err("its partition table places a partition beyond what the installer can reach".into()),
        }
    }
    Ok(out)
}

/// The partition types an iPod's Apple partition map holds: the map itself, the firmware, the music volume, and
/// unused space.
const APPLE_TYPES: [&str; 4] = ["Apple_partition_map", "Apple_MDFW", "Apple_HFS", "Apple_Free"];

/// An Apple partition map's layout: its block size must be one the model reads, it may hold only `APPLE_TYPES`,
/// the firmware area is its one `Apple_MDFW` partition and the music volume its one `Apple_HFS` partition, which
/// must lie after the firmware area. A refusal of a map says it is formatted for a Mac, with this system's advice.
fn apple_layout(head: &[u8], model: &Model) -> Result<DiskLayout, String> {
    if !head.starts_with(b"ER") {
        return Err("its disk has no partition table".into());
    }
    apple_map_layout(head, model).map_err(|r| mac_formatted(Some(&r)))
}

fn apple_map_layout(head: &[u8], model: &Model) -> Result<DiskLayout, String> {
    let map = apple_map(head).ok_or("its Apple partition map is cut short")??;
    if !model.map_block_sizes.contains(&map.block_size) {
        let reads = match &model.map_block_sizes[..] {
            [] => "no Apple partition map".to_string(),
            sizes => {
                let sizes: Vec<String> = sizes.iter().map(|s| format!("{s}-byte")).collect();
                format!("only {} blocks", sizes.join(" or "))
            }
        };
        return Err(format!(
            "its Apple partition map has {}-byte blocks, and the {}'s software reads {reads}",
            map.block_size, model.name
        ));
    }
    if let Some(e) = map.entries.iter().find(|e| !APPLE_TYPES.contains(&e.kind.as_str())) {
        return Err(format!("its partition map holds an unexpected {} partition", e.kind));
    }
    let one = |kind: &str, what: &str| {
        let mut found = map.entries.iter().enumerate().filter(|(_, e)| e.kind == kind);
        match (found.next(), found.next()) {
            (None, _) => Err(format!("no {kind} {what} in its partition map")),
            (Some(_), Some(_)) => Err(format!("more than one {kind} partition in its partition map")),
            (Some((i, e)), None) => map
                .partition(e)
                .map(|p| (i, p))
                .ok_or_else(|| format!("its partition map places the {kind} partition beyond what an MBR could")),
        }
    };
    let (_, firmware) = one("Apple_MDFW", "firmware partition")?;
    let (data_index, data) = one("Apple_HFS", "music volume")?;
    if firmware.sectors == 0 {
        return Err("its Apple_MDFW firmware partition is empty".into());
    }
    if (data.start_lba as u64) < firmware.start_lba as u64 + firmware.sectors as u64 {
        return Err("its music volume starts inside the firmware area".into());
    }
    Ok(DiskLayout { firmware, data, data_index, scheme: Scheme::Apple })
}

/// Where an HFS+ volume's header sits, from the start of the volume.
pub const VOLUME_HEADER: u64 = 1024;

/// Judges the volume header of the music volume an Apple partition map gives. Apple's restore makes HFS+, and an
/// HFSX volume, which tells names apart by case where the player's FAT and HFS+ do not, is refused.
pub fn music_volume(header: &[u8]) -> Result<(), Refusal> {
    match header.get(..2) {
        Some(b"H+") => Ok(()),
        Some(b"HX") => Err(layout(mac_formatted(Some(
            "its music volume is HFSX, which tells names apart by case, where Apple's restore makes HFS+",
        )))),
        _ => Err(layout(mac_formatted(Some("its Apple_HFS music volume is not HFS+")))),
    }
}

/// Whether the installer writes a Mac-formatted `model`'s HFS+ music volume on `system`. macOS and Linux mount it.
/// Windows has no HFS+ driver, so the installer opens the volume itself through `player_volume::hfs::Hfs`, which
/// reads and writes the raw disk in whole 512-byte sectors, and so only on a model whose disk has sectors of that
/// size.
pub fn writes_hfs(model: &Model, system: System) -> bool {
    system != System::Windows || model.sector_size == 512
}

/// Whether the installer writes to a player with this layout on this system. See `installable_on`.
pub fn installable(l: &DiskLayout, model: &Model) -> Result<(), Refusal> {
    installable_on(l, model, HOST)
}

/// Whether the installer writes to `model` with this layout on `system`. A Mac-formatted player is installed on on
/// macOS and on Linux, as far as its layout goes, and on Linux its music volume must also pass `volume_on`. Windows
/// installs on one through the installer's own HFS+ writer where `writes_hfs` says it can, and otherwise refuses it
/// with the reason and what to do.
pub fn installable_on(l: &DiskLayout, model: &Model, system: System) -> Result<(), Refusal> {
    match l.scheme {
        Scheme::Apple if !writes_hfs(model, system) => Err(layout(format!(
            "it is formatted for a Mac, and the installer writes an HFS+ music volume on Windows only on a disk of \
             512-byte sectors, where this iPod's has {}-byte sectors; install from a Mac, or {}",
            model.sector_size,
            mac_advice(system)
        ))),
        _ => Ok(()),
    }
}

/// Whether the installer can write a Mac-formatted player's HFS+ music volume on `system`, from its volume header,
/// `header`, and `read`, which reads bytes at an offset from the start of the volume. Only Linux asks: it writes a
/// volume it mounts read-write, and one that is journaled with an empty journal, which the installer mounts with
/// `force` (see `hfs_volume`). Any other volume Linux would mount read-only, and the refusal says why and what to do.
/// A volume `mounted_read_write` already needs no judging, and its header can't be trusted for it: `hfsplus` clears
/// the cleanly-unmounted bit on the disk for as long as it has the volume mounted read-write.
pub fn volume_on(
    header: &[u8],
    read: &mut dyn FnMut(u64, &mut [u8]) -> std::io::Result<()>,
    system: System,
    mounted_read_write: bool,
) -> Result<(), Refusal> {
    if system != System::Linux || mounted_read_write {
        return Ok(());
    }
    hfs_volume::linux_mount(header, read)
        .map(drop)
        .map_err(|why| layout(format!("it is formatted for a Mac, and Linux would mount its music volume read-only: {why}")))
}

/// The firmware area's partition in `head`, the start of the disk, which each system opens through this. Under an
/// MBR it is the model's entry, whatever else the table holds; under an Apple partition map the whole map must be
/// as `disk_layout` expects, and `write` is refused where `installable` refuses it.
pub fn firmware_partition(head: &[u8], model: &Model, write: bool) -> Result<Partition, String> {
    if !head.starts_with(b"ER") || mbr_partitions(head).is_some() {
        let parts = mbr_partitions(head).ok_or("it has no master boot record")?;
        let p = in_512_byte_sectors(parts, model)?[model.firmware_partition];
        if p.kind != 0 || p.sectors == 0 {
            return Err(format!(
                "it has no firmware partition in MBR entry {}, where the {} keeps it",
                model.firmware_partition, model.name
            ));
        }
        return Ok(p);
    }
    let l = apple_layout(head, model)?;
    if write {
        installable(&l, model).map_err(|r| match r {
            Refusal::UnexpectedLayout { detail } => detail,
            other => format!("{other:?}"),
        })?;
    }
    Ok(l.firmware)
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
    let (osos, aupd) = firmware_format::images_in(area, model.sector()).map_err(|e| layout(e.to_string()))?;
    if osos.data().end > area.len() || aupd.extent().end > area.len() {
        return Err(layout("its directory places an image past the end of the firmware area"));
    }
    // The directory version's high byte names the model, as Rockbox reads it: 0x50 the 4G mono, 0x70 the mini 2G. A
    // player sharing a USB identity with the entry's model but not its byte, such as a mini 1G beside the mini 2G,
    // is another model, which no update from Apple turns into this one.
    if osos.version >> 8 != model.directory_version >> 8 {
        return Err(Refusal::UnsupportedModel);
    }
    if osos.version != model.directory_version || sha256_hex(&area[aupd.extent()]) != model.stock_aupd_sha256 {
        return Err(Refusal::EarlierBuild);
    }
    let osos_sha256 = sha256_hex(&area[osos.data()]);
    Ok(Firmware {
        rockbox: checks::rockbox_loader_in(area, model.sector()).map_err(layout)?,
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
        // Neither build: the first entry's refusal, unless that only says the area is another model's.
        assert_eq!(picked(stock_at(0x500a)), Err(Refusal::EarlierBuild));
        assert_eq!(picked(stock_at(0x6000)), Err(Refusal::EarlierBuild));
        let twin_first = [&twin, &mono];
        assert_eq!(by_firmware(&twin_first, |_| Ok(stock_at(0x500a))).map(|_| ()), Err(Refusal::EarlierBuild));
        // Neither model: a player that shares their USB identity, as a mini 1G shares the mini 2G's.
        assert_eq!(picked(stock_at(0x400b)), Err(Refusal::UnsupportedModel));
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
    fn counts_a_2048_byte_models_mbr_in_its_own_sectors() {
        let video = Model { sector_size: 2048, ..model() };
        let head = mbr(&[(0, 16, 0x14c00), (0x0b, 0x14c10, 9)]);
        let l = disk_layout(&head, &video).unwrap();
        assert_eq!((l.firmware.start_lba, l.firmware.sectors, l.data.start_lba), (64, 0x53000, 0x53040));
        assert_eq!(firmware_partition(&head, &video, true).map(|p| p.start_lba), Ok(64));
        assert_eq!(disk_layout(&head, &model()).unwrap().firmware.start_lba, 16);
        let far = mbr(&[(0, u32::MAX / 2, 1), (0x0b, u32::MAX - 1, 1)]);
        assert!(matches!(disk_layout(&far, &video), Err(Refusal::UnexpectedLayout { .. })));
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
    }

    /// The first `HEAD` bytes of a disk with an Apple partition map of `block`-byte blocks holding the given
    /// (type, first block, blocks) entries after the map's own.
    fn apm(block: u16, entries: &[(&str, u32, u32)]) -> Vec<u8> {
        let mut all = vec![("Apple_partition_map", 1, 63)];
        all.extend_from_slice(entries);
        let mut h = injector::disk::synthetic_apple_map(block, &all);
        h.resize(injector::disk::HEAD, 0);
        h
    }

    fn mac_model() -> Model {
        Model { map_block_sizes: vec![512], ..model() }
    }

    #[test]
    fn finds_the_same_firmware_area_and_music_volume_in_an_apple_partition_map() {
        let mbr = disk_layout(&mbr(&[(0, 63, 80_262), (0x0b, 80_325, 0x1d10_d63a)]), &model()).unwrap();
        let apple = disk_layout(&apm(512, &[("Apple_MDFW", 63, 80_262), ("Apple_HFS", 80_325, 0x1d10_d63a)]), &mac_model()).unwrap();
        let place = |p: Partition| (p.start_lba, p.sectors);
        assert_eq!((place(apple.firmware), place(apple.data)), (place(mbr.firmware), place(mbr.data)));
        assert_eq!((mbr.scheme, apple.scheme), (Scheme::Mbr, Scheme::Apple));
        // macOS names the volume slice 3, after the map and the firmware.
        assert_eq!(apple.data_index, 2);
        // A free entry is not a partition anyone uses.
        let freed = apm(512, &[("Apple_MDFW", 64, 80_262), ("Apple_Free", 80_326, 10), ("Apple_HFS", 80_336, 9)]);
        assert_eq!(disk_layout(&freed, &mac_model()).map(|l| (l.data.start_lba, l.data_index)), Ok((80_336, 3)));
    }

    #[test]
    fn reads_a_map_of_2048_byte_blocks_for_a_model_that_accepts_them() {
        let video = Model { map_block_sizes: vec![2048], ..model() };
        let l = disk_layout(&apm(2048, &[("Apple_MDFW", 64, 20_066), ("Apple_HFS", 20_130, 9)]), &video).unwrap();
        assert_eq!((l.firmware.start_lba, l.firmware.sectors, l.data.start_lba), (256, 80_264, 80_520));
    }

    #[test]
    fn refuses_an_apple_partition_map_it_does_not_expect() {
        // Every refusal keeps its reason and says what to do about a Mac-formatted player.
        let refused = |h: Vec<u8>, m: &Model| match disk_layout(&h, m) {
            Err(Refusal::UnexpectedLayout { detail }) => {
                assert!(detail.contains("formatted for a Mac") && detail.contains(mac_advice(HOST)), "{detail}");
                detail
            }
            other => panic!("{other:?}"),
        };
        let good = [("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)];
        // The 4G mono reads only a map of 512-byte blocks, and a model with no list reads none.
        let wide = refused(apm(2048, &good), &mac_model());
        assert!(wide.contains("2048-byte blocks") && wide.contains("512"), "{wide}");
        assert!(refused(apm(512, &good), &Model { map_block_sizes: vec![], ..model() }).contains("512-byte blocks"));
        assert!(refused(apm(512, &good[1..]), &mac_model()).contains("no Apple_MDFW"));
        assert!(refused(apm(512, &good[..1]), &mac_model()).contains("no Apple_HFS"));
        let twice = [good[0], ("Apple_MDFW", 80_326, 9), good[1]];
        assert!(refused(apm(512, &twice), &mac_model()).contains("more than one Apple_MDFW"));
        let odd = [good[0], ("Apple_Driver43", 80_326, 9), good[1]];
        assert!(refused(apm(512, &odd), &mac_model()).contains("unexpected Apple_Driver43"));
        let inside = [good[0], ("Apple_HFS", 80_000, 9)];
        assert!(refused(apm(512, &inside), &mac_model()).contains("inside the firmware area"));
        assert!(refused(apm(512, &[("Apple_MDFW", 64, 0), good[1]]), &mac_model()).contains("empty"));
        let mut bare = vec![0; 512];
        bare[..4].copy_from_slice(b"ER\x02\x00");
        assert!(refused(bare.clone(), &mac_model()).contains("no entries"));
        assert!(refused(b"ER".to_vec(), &mac_model()).contains("cut short"));
        // The same through the opens every system makes.
        let opened = firmware_partition(&bare, &mac_model(), false).unwrap_err();
        assert!(opened.contains("formatted for a Mac") && opened.contains("no entries"), "{opened}");
        // A disk with neither table is not called Mac-formatted.
        assert!(!format!("{:?}", disk_layout(&[0; 512], &mac_model())).contains("Mac"));
    }

    #[test]
    fn refuses_a_music_volume_that_is_not_hfs_plus() {
        let header = |sig: &[u8; 2]| {
            let mut h = vec![0u8; 512];
            h[..2].copy_from_slice(sig);
            h
        };
        assert_eq!(music_volume(&header(b"H+")), Ok(()));
        let refused = |h: Vec<u8>| match music_volume(&h) {
            Err(Refusal::UnexpectedLayout { detail }) if detail.contains("formatted for a Mac") => detail,
            other => panic!("{other:?}"),
        };
        assert!(refused(header(b"HX")).contains("HFSX"));
        assert!(refused(header(b"BD")).contains("not HFS+"));
    }

    #[test]
    fn installs_on_a_mac_formatted_player_everywhere_and_on_windows_only_on_512_byte_sectors() {
        let m = mac_model();
        let mbr = disk_layout(&mbr(&[(0, 63, 80_262), (0x0b, 80_325, 9)]), &model()).unwrap();
        let apple = disk_layout(&apm(512, &[("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)]), &m).unwrap();
        for system in [System::MacOs, System::Linux, System::Windows] {
            assert_eq!(installable_on(&mbr, &m, system), Ok(()));
            assert_eq!(installable_on(&apple, &m, system), Ok(()), "{system:?}");
            assert!(writes_hfs(&m, system));
        }
        assert_eq!(installable(&apple, &m), Ok(()));

        // Windows' HFS+ writer reads and writes whole 512-byte sectors, so a disk of 2048-byte ones is refused there.
        let wide = Model { sector_size: 2048, ..mac_model() };
        assert!(writes_hfs(&wide, System::MacOs) && writes_hfs(&wide, System::Linux) && !writes_hfs(&wide, System::Windows));
        assert_eq!(installable_on(&apple, &wide, System::MacOs), Ok(()));
        assert_eq!(installable_on(&mbr, &wide, System::Windows), Ok(()));
        match installable_on(&apple, &wide, System::Windows) {
            Err(Refusal::UnexpectedLayout { detail }) => {
                assert!(detail.starts_with("it is formatted for a Mac, and the installer writes"), "{detail}");
                assert!(detail.contains("2048-byte sectors") && detail.contains("install from a Mac"), "{detail}");
                assert!(detail.ends_with(mac_advice(System::Windows)), "{detail}");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_linux_judges_whether_it_can_write_the_music_volume() {
        use crate::hfs_volume::tests::volume;
        let judged_as = |v: &[u8], system, mounted_read_write| {
            let mut reads = 0;
            let r = volume_on(&v[1024..1536], &mut |at, buf| {
                reads += 1;
                buf.copy_from_slice(&v[at as usize..at as usize + buf.len()]);
                Ok(())
            }, system, mounted_read_write);
            (r, reads)
        };
        let judged = |v: &[u8], system| judged_as(v, system, false);
        let (clean, journaled, dirty) = (0x100, 0x100 | 0x2000, (4096, 8192));
        assert_eq!(judged(&volume(clean, 0, 0, 0, false), System::Linux), (Ok(()), 0));
        assert_eq!(judged(&volume(journaled, 1, 4096, 4096, false), System::Linux), (Ok(()), 2));
        let refused = judged(&volume(journaled, 1, dirty.0, dirty.1, false), System::Linux).0.unwrap_err();
        let Refusal::UnexpectedLayout { detail } = refused else { panic!("{refused:?}") };
        assert!(detail.starts_with("it is formatted for a Mac, and Linux would mount its music volume read-only: "));
        assert!(detail.contains("journal holds changes"), "{detail}");
        for system in [System::MacOs, System::Windows] {
            assert_eq!(judged(&volume(journaled, 1, dirty.0, dirty.1, false), system), (Ok(()), 0));
        }

        // Mounted read-write, Linux writes it already, and its header says it wasn't unmounted cleanly because
        // hfsplus has it mounted, so nothing is read or judged. Unmounted or read-only, the same header is refused.
        let in_use = volume(0, 0, 0, 0, false);
        assert_eq!(judged_as(&in_use, System::Linux, true), (Ok(()), 0));
        assert!(judged(&in_use, System::Linux).0.is_err_and(|r| format!("{r:?}").contains("wasn't ejected cleanly")));
        let forced = volume(journaled & !clean, 1, dirty.0, dirty.1, false);
        assert_eq!(judged_as(&forced, System::Linux, true), (Ok(()), 0));
        assert!(judged(&forced, System::Linux).0.is_err());
    }

    #[test]
    fn a_mac_formatted_players_other_refusals_carry_the_advice_once_where_it_cant_be_installed() {
        {
            let system = System::Windows;
            let advice = mac_advice(system);
            let advised = |r: Refusal| match on_a_mac_on(r, system) {
                Refusal::UnexpectedLayout { detail } => {
                    assert_eq!(detail.matches(advice).count(), 1, "{detail}");
                    detail
                }
                other => panic!("{other:?}"),
            };
            assert!(advised(Refusal::EarlierBuild).contains("not the supported build"));
            assert!(advised(layout("its firmware area runs past the end of the disk")).contains("past the end"));
            assert!(advised(layout(mac_formatted_on(Some("x"), system))).contains("(x)"));
            let apple = disk_layout(&apm(512, &[("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)]), &mac_model()).unwrap();
            let wide = Model { sector_size: 2048, ..mac_model() };
            assert!(advised(installable_on(&apple, &wide, system).unwrap_err()).contains("install from a Mac"));
            let unread = Refusal::Unreadable { detail: "declined".into() };
            assert_eq!(on_a_mac_on(unread.clone(), system), unread);
        }
        // On a Mac and on Linux the format stands in nobody's way, so a refusal says only what does.
        for system in [System::MacOs, System::Linux] {
            assert_eq!(on_a_mac_on(Refusal::EarlierBuild, system), Refusal::EarlierBuild);
            let past = layout("its firmware area runs past the end of the disk");
            assert_eq!(on_a_mac_on(past.clone(), system), past);
        }
        let apple = apm(512, &[("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)]);
        assert!(is_apple(&apple) && !is_apple(&mbr(&[(0, 63, 80_262)])));
    }

    #[test]
    fn opens_the_firmware_partition_from_either_table_and_writes_through_a_map_where_it_is_installable() {
        let m = mac_model();
        let mbr_disk = mbr(&[(0, 63, 80_262), (0x0b, 80_325, 9)]);
        assert_eq!(firmware_partition(&mbr_disk, &m, true).map(|p| p.start_lba), Ok(63));
        let apple = apm(512, &[("Apple_MDFW", 64, 80_262), ("Apple_HFS", 80_326, 9)]);
        assert_eq!(firmware_partition(&apple, &m, false).map(|p| (p.start_lba, p.sectors)), Ok((64, 80_262)));
        assert_eq!(firmware_partition(&apple, &m, true).map(|p| p.start_lba), Ok(64));
        let wide = Model { sector_size: 2048, map_block_sizes: vec![512], ..model() };
        let written = firmware_partition(&apple, &wide, true);
        if HOST != System::Windows {
            assert!(written.is_ok(), "{written:?}");
        } else {
            let e = written.unwrap_err();
            assert!(e.contains("formatted for a Mac") && e.contains("install from a Mac"), "{e}");
        }
        assert!(firmware_partition(&[0; 512], &m, false).unwrap_err().contains("no master boot record"));
        let no_fw = mbr(&[(0x0b, 63, 80_262)]);
        assert!(firmware_partition(&no_fw, &m, false).unwrap_err().contains("MBR entry 0"));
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
    fn refuses_another_models_directory_as_another_model() {
        let mut a = synthetic::stock();
        a[0x4200 + 32..0x4200 + 36].copy_from_slice(&0x700bu32.to_le_bytes());
        assert_eq!(firmware(&a, &model()), Err(Refusal::UnsupportedModel));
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
