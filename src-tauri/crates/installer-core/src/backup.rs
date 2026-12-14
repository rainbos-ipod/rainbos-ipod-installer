//! Backups: the firmware area as read, with a sidecar recording its SHA-256, so a restore can refuse a backup that
//! has changed since it was taken, and the disk's partition table, for a rescue a firmware-area write cannot do.

use crate::hex;
use crate::stock::sha256_hex;
use injector::disk::apple_map;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    pub sha256: String,
    pub size: u64,
    pub taken_at_unix: u64,
    pub source: String,
    /// Sector 0 of the player's disk, the partition table, kept for a rescue a firmware-area write cannot do.
    pub sector0: Option<String>,
    /// On a Mac-formatted player, the Apple partition map: sector 0 through the map's last entry. Backups taken
    /// before ticket 0196 have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub partition_map: Option<String>,
    /// The id of the model entry whose firmware area this is, such as `ipod-4g-mono`. Backups taken before ticket
    /// 0183 have none and are the 4G mono's; a music database's backup has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

impl Record {
    /// The model whose firmware area this is: the recorded one, or the 4G mono's for a backup from before models
    /// were recorded.
    pub fn model(&self) -> &str {
        self.model.as_deref().unwrap_or(crate::model::FIRST)
    }

    /// Refuses a backup of another model's firmware area than `model`'s, naming both.
    pub fn check_model(&self, model: &crate::model::Model) -> Result<(), String> {
        if self.model() == model.id {
            return Ok(());
        }
        Err(format!(
            "it is a copy of the {}'s software, not the {}'s",
            crate::model::name_of(self.model()),
            model.name
        ))
    }

    /// The bytes a rescue writes back at the start of the disk: the Apple partition map when there is one, or else
    /// sector 0.
    pub fn partition_table(&self) -> Option<Vec<u8>> {
        self.partition_map.as_ref().or(self.sector0.as_ref()).and_then(|s| hex::decode(s))
    }
}

pub fn sidecar(path: &Path) -> PathBuf {
    let mut p = path.as_os_str().to_owned();
    p.push(".json");
    PathBuf::from(p)
}

/// Writes the backup and its sidecar, then reads the backup back and refuses one that does not match. `head` is
/// the start of the player's disk, when the area was read from one; `model` is the id of the model entry whose
/// firmware area it is, when it is one.
pub fn save(path: &Path, area: &[u8], source: &str, head: Option<&[u8]>, model: Option<&str>) -> Result<Record, String> {
    if path.exists() {
        return Err(format!("{} already exists; a backup is never overwritten", path.display()));
    }
    let record = Record {
        sha256: sha256_hex(area),
        size: area.len() as u64,
        taken_at_unix: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
        source: source.to_string(),
        sector0: head.map(|h| hex::encode(&h[..h.len().min(512)])),
        partition_map: head.and_then(|h| match apple_map(h) {
            Some(Ok(map)) if map.end() <= h.len() => Some(hex::encode(&h[..map.end()])),
            _ => None,
        }),
        model: model.map(str::to_owned),
    };
    std::fs::write(path, area).map_err(|e| format!("{}: {e}", path.display()))?;
    let back = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if back != area {
        return Err(format!("the backup at {} does not read back as written", path.display()));
    }
    let json = serde_json::to_string_pretty(&record).expect("a record serialises");
    std::fs::write(sidecar(path), json + "\n").map_err(|e| format!("{}: {e}", sidecar(path).display()))?;
    Ok(record)
}

/// Reads a backup, refusing one whose bytes no longer hash to what was recorded when it was taken.
pub fn load(path: &Path) -> Result<(Vec<u8>, Record), String> {
    let side = sidecar(path);
    let text = std::fs::read_to_string(&side)
        .map_err(|e| format!("{}: {e}; a backup needs the record written beside it", side.display()))?;
    let record: Record = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", side.display()))?;
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if sha256_hex(&bytes) != record.sha256 {
        return Err(format!(
            "the backup at {} no longer hashes to what was recorded when it was taken",
            path.display()
        ));
    }
    if let Some(s) = &record.sector0 {
        hex::decode(s).filter(|b| b.len() == 512).ok_or_else(|| format!("{}: sector0 is not 512 hex bytes", side.display()))?;
    }
    if let Some(s) = &record.partition_map {
        hex::decode(s)
            .filter(|b| matches!(apple_map(b), Some(Ok(map)) if map.end() == b.len()))
            .ok_or_else(|| format!("{}: partition_map is not an Apple partition map", side.display()))?;
    }
    Ok((bytes, record))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::{ops, recognise};
    use firmware_format::synthetic;
    use injector::disk::{self, synthetic_apple_map, HEAD};
    use injector::{BlockDevice, SECTOR};
    use std::fs::{self, OpenOptions};

    fn folder(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/test-backup-{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A whole disk as a Mac formats it, the synthetic stock area in its Apple_MDFW partition, and its map.
    fn mac_disk() -> (Vec<u8>, Vec<u8>) {
        let area = synthetic::stock();
        let sectors = (area.len() / SECTOR) as u32;
        let map = synthetic_apple_map(512, &[("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, sectors), ("Apple_HFS", 64 + sectors, 8)]);
        let mut d = map.clone();
        d.resize(HEAD, 0);
        d.extend_from_slice(&area);
        d.extend(vec![0u8; 8 * SECTOR]);
        (d, map)
    }

    #[test]
    fn a_backup_of_a_mac_formatted_disk_keeps_its_partition_map_and_both_round_trip() {
        let dir = folder("apple");
        let (state, image, saved) = (dir.join("state"), dir.join("disk.img"), dir.join("backup.bin"));
        let (whole, map) = mac_disk();
        fs::write(&image, &whole).unwrap();
        let open = || OpenOptions::new().read(true).write(true).open(&image).unwrap();
        let head = disk::read_head(&open()).unwrap();
        let p = recognise::firmware_partition(&head, &Model::ipod_4g_mono(), false).unwrap();
        let mut dev = disk::partition_device(open(), &p);

        let record = ops::take_backup(&state, &mut dev, &saved, "disk9", Some(&head), &Model::ipod_4g_mono()).unwrap();
        assert_eq!(record.sector0, Some(hex::encode(&map[..512])));
        assert_eq!(record.partition_map, Some(hex::encode(&map)));
        let (area, loaded) = load(&saved).unwrap();
        assert_eq!((area, loaded.partition_table()), (synthetic::stock(), Some(map.clone())));

        // The area round-trips through ops::restore on the device opened here, as a restore on macOS opens it; Linux
        // and Windows refuse to open a Mac-formatted disk for writing.
        dev.write_at(0x4400, &[0xff; SECTOR]).unwrap();
        ops::restore(&state, &mut dev, &saved, "disk9", &Model::ipod_4g_mono()).unwrap();
        assert_eq!(injector::read_area(&mut dev).unwrap(), synthetic::stock());

        // With the map wiped, the recorded one written back finds the same partition.
        injector::write_all_at(&open(), &[0; HEAD], 0).unwrap();
        injector::write_all_at(&open(), &loaded.partition_table().unwrap(), 0).unwrap();
        assert_eq!(recognise::firmware_partition(&disk::read_head(&open()).unwrap(), &Model::ipod_4g_mono(), false), Ok(p));
    }

    #[test]
    fn an_mbr_backup_keeps_sector_0_alone() {
        let dir = folder("mbr");
        let mut head = vec![0u8; HEAD];
        head[510..512].copy_from_slice(&[0x55, 0xaa]);
        let record = save(&dir.join("b.bin"), &synthetic::stock(), "disk9", Some(&head), None).unwrap();
        assert_eq!((record.sector0.map(|s| s.len()), record.partition_map), (Some(1024), None));
        assert_eq!(load(&dir.join("b.bin")).unwrap().1.partition_table(), Some(head[..512].to_vec()));
    }

    #[test]
    fn a_backup_from_before_partition_maps_were_kept_still_loads() {
        let dir = folder("old");
        let path = dir.join("b.bin");
        let area = synthetic::stock();
        fs::write(&path, &area).unwrap();
        let mut sector0 = vec![0u8; 512];
        sector0[510..512].copy_from_slice(&[0x55, 0xaa]);
        let old = format!(
            "{{\"sha256\": \"{}\", \"size\": {}, \"taken_at_unix\": 1765000000, \"source\": \"disk4\", \"sector0\": \"{}\"}}\n",
            sha256_hex(&area),
            area.len(),
            hex::encode(&sector0)
        );
        fs::write(sidecar(&path), old).unwrap();
        let (bytes, record) = load(&path).unwrap();
        assert_eq!((bytes, record.partition_map.clone(), record.partition_table()), (area, None, Some(sector0)));
        // It is the 4G mono's, the one model there was.
        assert_eq!(record.model(), "ipod-4g-mono");
        assert!(record.check_model(&Model::ipod_4g_mono()).is_ok());
        // Saved again, it reads as it was.
        let json = serde_json::to_string(&record).unwrap();
        assert!(!json.contains("partition_map") && !json.contains("model"), "{json}");
    }

    #[test]
    fn refuses_a_record_whose_partition_map_is_not_one() {
        let dir = folder("bad-map");
        let path = dir.join("b.bin");
        let (whole, _) = mac_disk();
        save(&path, &synthetic::stock(), "disk9", Some(&whole[..HEAD]), None).unwrap();
        let text = fs::read_to_string(sidecar(&path)).unwrap();
        let mut record: Record = serde_json::from_str(&text).unwrap();
        record.partition_map = Some(hex::encode(&[0u8; 1024]));
        fs::write(sidecar(&path), serde_json::to_string(&record).unwrap()).unwrap();
        assert!(load(&path).unwrap_err().contains("partition_map"));
    }
}
