//! Watching for a player: what the seam's `watchPlayer` reports as players arrive and leave. The watcher asks
//! the computer which iPods are attached, describes a new one from what the system reports, and picks its model
//! entry: by its USB identity, then, reading its partition table and firmware area once, read-only, by the build
//! the area holds. Reading asks the person for permission, so it happens once per arrival and never for a player
//! whose USB identity no entry has.

use crate::devices;
use crate::model::Model;
use crate::recognise::{self, capacity, disk_layout, ipod_model, Refusal, Scheme};
use crate::usb::Identity;
use injector::disk::HEAD;
use injector::{BlockDevice, SECTOR};
use serde::Serialize;
use std::io;
use std::path::PathBuf;

/// A player as the seam's `Player` describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Player {
    pub id: String,
    pub name: String,
    pub model: String,
    pub capacity: String,
    pub software: String,
    /// `Some` when `osos` is neither Apple's nor Apple's with Rockbox's loader: the version the install recorded
    /// on the data volume, or `unknown` when there is none.
    pub rainbos: Option<String>,
    /// Rockbox's loader is in the firmware area, and an install removes it.
    pub rockbox: bool,
    /// The SHA-256 of `osos` as read, or as an install left it, so an update that changes only extensions can
    /// leave the firmware area alone. Not part of the seam.
    #[serde(skip)]
    pub osos_sha256: Option<String>,
}

/// What the seam's `watchPlayer` reports for an attached player.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Report {
    pub player: Player,
    pub refusal: Option<Refusal>,
    /// True while the player's software is being read, which is when the system asks for permission.
    pub reading: bool,
}

impl Report {
    /// The entry the watcher picked for this player from `models`, or none for a model with no entry. A player
    /// refused for its build or layout keeps the entry its USB identity picked, so its backup can go back.
    pub fn entry<'a>(&self, models: &'a [Model]) -> Option<&'a Model> {
        if self.refusal == Some(Refusal::UnsupportedModel) {
            return None;
        }
        models.iter().find(|m| m.name == self.player.model)
    }
}

/// An iPod in disk mode, as the USB bus shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsbDisk {
    /// The whole disk as the system names it, such as `disk4` on a Mac.
    pub bsd: String,
    pub usb: Identity,
    pub serial: Option<String>,
}

/// What the system says about an attached disk without opening it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Described {
    pub size: u64,
    pub name: Option<String>,
    pub software: Option<String>,
    /// The RainbOS version an install recorded on the data volume.
    pub rainbos: Option<String>,
}

/// The computer, as far as watching for a player needs it. `platform::Host` is the real one.
pub trait Computer {
    fn ipods(&self) -> Result<Vec<UsbDisk>, String>;
    fn describe(&self, disk: &UsbDisk) -> Described;
    /// Opens the whole disk read-only. On a Mac this asks the person for permission.
    fn open(&self, disk: &UsbDisk, size: u64) -> Result<Box<dyn BlockDevice>, String>;
    /// Whether one of the disk's volumes is mounted read-write now. Only Linux asks, and only Linux answers.
    fn mounted_read_write(&self, _disk: &UsbDisk) -> bool {
        false
    }
}

pub struct Watcher<C: Computer> {
    computer: C,
    models: Vec<Model>,
    state_dir: PathBuf,
    seen: Option<(UsbDisk, Report)>,
    /// The system whose rules for a Mac-formatted player apply: the one the installer was built for, but in tests.
    system: recognise::System,
}

impl<C: Computer> Watcher<C> {
    /// `models` are the entries a player may be; `state_dir` keeps the device ids given to players.
    pub fn new(computer: C, models: Vec<Model>, state_dir: PathBuf) -> Self {
        Watcher { computer, models, state_dir, seen: None, system: recognise::HOST }
    }

    /// The disk of the player attached now, which an install opens.
    pub fn disk(&self) -> Option<&UsbDisk> {
        self.seen.as_ref().map(|(d, _)| d)
    }

    /// The report for the player attached now, or `None`.
    pub fn current(&self) -> Option<Report> {
        self.seen.as_ref().map(|(_, r)| r.clone())
    }

    /// Looks at the computer once and emits a report for each change: `None` when the player left, and for a new
    /// supported player a report while it is read, then the report of what was found.
    pub fn poll(&mut self, emit: &mut dyn FnMut(Option<Report>)) {
        // A failed look says nothing about the player, so it changes nothing.
        let Ok(ipods) = self.computer.ipods() else { return };
        match (ipods.into_iter().next(), &self.seen) {
            (None, None) => {}
            (None, Some(_)) => {
                self.seen = None;
                emit(None);
            }
            (Some(d), Some((was, _))) if *was == d => {}
            (Some(d), _) => {
                let report = self.recognise(&d, emit);
                self.seen = Some((d, report.clone()));
                emit(Some(report));
            }
        }
    }

    fn recognise(&mut self, d: &UsbDisk, emit: &mut dyn FnMut(Option<Report>)) -> Report {
        let facts = self.computer.describe(d);
        let fingerprint = d.serial.clone().unwrap_or_else(|| format!("{}:{}", d.bsd, facts.size));
        let id = devices::id_for(&self.state_dir, &fingerprint).unwrap_or_else(|_| format!("ipod-{}", d.bsd));
        let candidates = recognise::by_usb(&d.usb, &self.models);
        let mut player = Player {
            id,
            name: facts.name.clone().unwrap_or_else(|| "iPod".into()),
            model: candidates.first().map_or_else(|| ipod_model(d.usb.product).into(), |m| m.name.clone()),
            capacity: capacity(facts.size),
            software: facts.software.clone().unwrap_or_else(|| "unknown".into()),
            rainbos: None,
            rockbox: false,
            osos_sha256: None,
        };
        if candidates.is_empty() {
            return Report { player, refusal: Some(Refusal::UnsupportedModel), reading: false };
        }
        self.seen = Some((d.clone(), Report { player: player.clone(), refusal: None, reading: true }));
        emit(self.current());
        let judged = self.read(d, facts.size, &candidates);
        // The volume may have mounted while the system asked for permission, so it can name the player now.
        let later = self.computer.describe(d);
        if let Some(name) = later.name.or(facts.name) {
            player.name = name;
        }
        if let Some(software) = later.software.or(facts.software) {
            player.software = software;
        }
        let version = later.rainbos.or(facts.rainbos);
        match judged {
            Ok((model, f)) => {
                player.model = model.name.clone();
                player.rockbox = f.rockbox;
                player.rainbos = (!f.stock_osos && !f.rockbox).then(|| version.unwrap_or_else(|| "unknown".into()));
                player.osos_sha256 = Some(f.osos_sha256);
                if player.software == "unknown" {
                    player.software = model.build.rsplit(' ').next().unwrap_or_default().into();
                }
                Report { player, refusal: None, reading: false }
            }
            Err(r) => {
                // Its firmware is another model's, which shares the USB identity: name it as the USB identity does.
                if r == Refusal::UnsupportedModel {
                    player.model = ipod_model(d.usb.product).into();
                }
                Report { player, refusal: Some(r), reading: false }
            }
        }
    }

    /// Opens the disk once and picks among `candidates` the entry whose build its firmware area holds. The
    /// partition table, an MBR or an Apple partition map, places the area; a Mac-formatted player is read and then,
    /// on a system that can't install on one, refused as `recognise::installable` refuses it. On Linux its music
    /// volume's header, and a journaled volume's journal, must show that Linux can write it (`recognise::volume_on`),
    /// unless Linux has it mounted read-write already. That is asked after the header is read: a header read before a
    /// read-write mount is the volume's true state, and one read after it is judged by the mount.
    fn read<'a>(
        &self,
        d: &UsbDisk,
        size: u64,
        candidates: &[&'a Model],
    ) -> Result<(&'a Model, recognise::Firmware), Refusal> {
        let unreadable = |e: String| Refusal::Unreadable { detail: e };
        let system = self.system;
        let mut disk = self.computer.open(d, size).map_err(unreadable)?;
        let mut head = vec![0u8; (HEAD as u64).min(disk.len()) as usize / SECTOR * SECTOR];
        disk.read_at(0, &mut head).map_err(|e| unreadable(e.to_string()))?;
        let picked = recognise::by_firmware(candidates, |model| {
            let layout = disk_layout(&head, model)?;
            let base = layout.firmware.start_lba as u64 * SECTOR as u64;
            let len = layout.firmware.sectors as u64 * SECTOR as u64;
            if base + len > disk.len() {
                let detail = "its firmware area runs past the end of the disk".into();
                return Err(Refusal::UnexpectedLayout { detail });
            }
            if layout.scheme == Scheme::Apple {
                let mut header = vec![0u8; SECTOR];
                let volume = layout.data.start_lba as u64 * SECTOR as u64;
                let block = model.sector() as u64;
                read_in_blocks(disk.as_mut(), block, volume + recognise::VOLUME_HEADER, &mut header)
                    .map_err(|e| unreadable(e.to_string()))?;
                recognise::music_volume(&header)?;
                let read_write = system == recognise::System::Linux && self.computer.mounted_read_write(d);
                let mut read = |at, buf: &mut [u8]| read_in_blocks(disk.as_mut(), block, volume + at, buf);
                recognise::volume_on(&header, &mut read, system, read_write)?;
            }
            injector::read_area(&mut Window { dev: disk.as_mut(), base, len }).map_err(|e| unreadable(e.to_string()))
        });
        // Where a Mac-formatted player can't be installed on, every refusal of one says so, whatever else was wrong.
        let picked = if recognise::is_apple(&head) { picked.map_err(|r| recognise::on_a_mac_on(r, system))? } else { picked? };
        recognise::installable_on(&disk_layout(&head, picked.0)?, system)?;
        Ok(picked)
    }
}

/// Reads `buf` at `offset` through whole `block`-byte blocks, as a raw disk of that block size requires: the HFS+
/// volume header sits 1,024 bytes into the volume, half way through a 5.5G Video's first 2048-byte sector.
fn read_in_blocks(dev: &mut dyn BlockDevice, block: u64, offset: u64, buf: &mut [u8]) -> io::Result<()> {
    let start = offset / block * block;
    let end = (offset + buf.len() as u64).next_multiple_of(block);
    if (start, end) == (offset, offset + buf.len() as u64) {
        return dev.read_at(offset, buf);
    }
    let mut whole = vec![0u8; (end - start) as usize];
    dev.read_at(start, &mut whole)?;
    let at = (offset - start) as usize;
    buf.copy_from_slice(&whole[at..at + buf.len()]);
    Ok(())
}

/// A read-only window onto one partition of a disk.
struct Window<'a> {
    dev: &'a mut dyn BlockDevice,
    base: u64,
    len: u64,
}

impl BlockDevice for Window<'_> {
    fn len(&self) -> u64 {
        self.len
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        self.dev.read_at(self.base + offset, buf)
    }

    fn write_at(&mut self, _: u64, _: &[u8]) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::PermissionDenied, "recognising a player never writes"))
    }

    fn sync(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stock::sha256_hex;
    use firmware_format::synthetic;
    use injector::mem::{MemDevice, Op};
    use std::cell::RefCell;
    use std::path::Path;
    use std::rc::Rc;

    const FW_LBA: u32 = 1;

    fn model() -> Model {
        let stock = synthetic::stock();
        let (osos, aupd) = firmware_format::images(&stock).unwrap();
        Model {
            stock_osos_sha256: sha256_hex(&stock[osos.data()]),
            stock_aupd_sha256: sha256_hex(&stock[aupd.extent()]),
            ..Model::ipod_4g_mono()
        }
    }

    /// A whole disk: sector 0, the firmware area at LBA 1, then a FAT32 volume.
    fn disk(area: &[u8]) -> Vec<u8> {
        let sectors = (area.len() / SECTOR) as u32;
        let mut d = vec![0u8; SECTOR];
        for (n, (kind, start, len)) in [(0u8, FW_LBA, sectors), (0x0b, FW_LBA + sectors, 8)].into_iter().enumerate() {
            let e = 0x1be + n * 16;
            d[e + 4] = kind;
            d[e + 8..e + 12].copy_from_slice(&start.to_le_bytes());
            d[e + 12..e + 16].copy_from_slice(&len.to_le_bytes());
        }
        d[510..512].copy_from_slice(&[0x55, 0xaa]);
        d.extend_from_slice(area);
        d.extend(vec![0u8; 8 * SECTOR]);
        d
    }

    #[derive(Clone, Default)]
    struct FakeComputer {
        attached: Rc<RefCell<Vec<UsbDisk>>>,
        bytes: Rc<RefCell<Vec<u8>>>,
        described: Rc<RefCell<Described>>,
        /// What describing says from the second time on, as when the volume mounts while the player is read.
        later: Rc<RefCell<Option<Described>>>,
        describes: Rc<RefCell<usize>>,
        declined: Rc<RefCell<bool>>,
        /// A volume of the disk is mounted read-write.
        read_write: Rc<RefCell<bool>>,
        /// The block size of a raw disk, which refuses a read that doesn't start and end on a block; 0 for any read.
        block: Rc<RefCell<usize>>,
        opens: Rc<RefCell<usize>>,
        log: Rc<RefCell<Vec<Op>>>,
    }

    struct Logged(MemDevice, Rc<RefCell<Vec<Op>>>, usize);

    impl BlockDevice for Logged {
        fn len(&self) -> u64 {
            self.0.len()
        }
        fn read_at(&mut self, o: u64, b: &mut [u8]) -> io::Result<()> {
            self.1.borrow_mut().push(Op::Read(o, b.len()));
            if self.2 > 0 && (o as usize % self.2 != 0 || b.len() % self.2 != 0) {
                return Err(io::Error::from_raw_os_error(22));
            }
            self.0.read_at(o, b)
        }
        fn write_at(&mut self, o: u64, d: &[u8]) -> io::Result<()> {
            self.1.borrow_mut().push(Op::Write(o, d.len()));
            self.0.write_at(o, d)
        }
        fn sync(&mut self) -> io::Result<()> {
            self.0.sync()
        }
    }

    impl Computer for FakeComputer {
        fn ipods(&self) -> Result<Vec<UsbDisk>, String> {
            Ok(self.attached.borrow().clone())
        }
        fn describe(&self, _: &UsbDisk) -> Described {
            *self.describes.borrow_mut() += 1;
            match &*self.later.borrow() {
                Some(d) if *self.describes.borrow() > 1 => d.clone(),
                _ => self.described.borrow().clone(),
            }
        }
        fn open(&self, _: &UsbDisk, _: u64) -> Result<Box<dyn BlockDevice>, String> {
            *self.opens.borrow_mut() += 1;
            if *self.declined.borrow() {
                return Err("permission declined".into());
            }
            Ok(Box::new(Logged(MemDevice::new(self.bytes.borrow().clone()), self.log.clone(), *self.block.borrow())))
        }
        fn mounted_read_write(&self, _: &UsbDisk) -> bool {
            *self.read_write.borrow()
        }
    }

    fn ipod(product: u16) -> UsbDisk {
        UsbDisk { bsd: "disk4".into(), usb: Identity { vendor: 0x05ac, product, name: "iPod".into() }, serial: Some("000A2700".into()) }
    }

    /// A made-up second model, never shipped: its own USB identity, and a directory version the synthetic stock
    /// area doesn't carry.
    fn made_up() -> Model {
        Model {
            name: "Made-up iPod".into(),
            build: "Made-up OS 9.9".into(),
            directory_version: 0x6001,
            usb: Some(crate::model::Usb { vendor: 0x05ac, product: 0x12ff }),
            ..model()
        }
    }

    fn setup(name: &str, area: Vec<u8>) -> (FakeComputer, Watcher<FakeComputer>) {
        setup_with(name, area, vec![model()])
    }

    fn setup_with(name: &str, area: Vec<u8>, models: Vec<Model>) -> (FakeComputer, Watcher<FakeComputer>) {
        let mac = FakeComputer::default();
        *mac.bytes.borrow_mut() = disk(&area);
        *mac.described.borrow_mut() =
            Described {
            size: 20_003_880_960,
            name: Some("Kim's iPod".into()),
            software: Some("3.1.1".into()),
            rainbos: None,
        };
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../target/test-watch-{name}"));
        (mac.clone(), Watcher::new(mac, models, dir))
    }

    fn poll(w: &mut Watcher<FakeComputer>) -> Vec<Option<Report>> {
        let mut out = Vec::new();
        w.poll(&mut |r| out.push(r));
        out
    }

    fn last(reports: &[Option<Report>]) -> Report {
        reports.last().cloned().flatten().expect("a report")
    }

    #[test]
    fn reads_a_supported_player_once_reporting_while_it_reads_and_writes_nothing() {
        let (mac, mut w) = setup("supported", synthetic::stock());
        assert!(poll(&mut w).is_empty());
        mac.attached.borrow_mut().push(ipod(0x1203));
        let reports = poll(&mut w);
        assert_eq!(reports.len(), 2);
        assert!(reports[0].as_ref().unwrap().reading);
        let r = last(&reports);
        assert_eq!((r.refusal, r.reading), (None, false));
        assert_eq!(
            (r.player.name.as_str(), r.player.capacity.as_str(), r.player.software.as_str(), r.player.model.as_str()),
            ("Kim's iPod", "20 GB", "3.1.1", "iPod 4th generation (mono)")
        );
        assert_eq!((r.player.rainbos, r.player.rockbox), (None, false));
        assert!(poll(&mut w).is_empty());
        assert_eq!(*mac.opens.borrow(), 1);
        assert!(mac.log.borrow().iter().all(|op| matches!(op, Op::Read(..))));
    }

    /// The synthetic stock area with its directory version set to `version`.
    fn stock_at(version: u32) -> Vec<u8> {
        let mut a = synthetic::stock();
        a[0x4200 + 32..0x4200 + 36].copy_from_slice(&version.to_le_bytes());
        a
    }

    #[test]
    fn picks_a_second_models_entry_by_its_usb_identity_and_firmware_directory() {
        let models = vec![model(), made_up()];
        let (mac, mut w) = setup_with("made-up", stock_at(0x6001), models.clone());
        *mac.described.borrow_mut() = Described { size: 20_003_880_960, ..Described::default() };
        mac.attached.borrow_mut().push(ipod(0x12ff));
        let reports = poll(&mut w);
        assert_eq!(reports[0].as_ref().unwrap().player.model, "Made-up iPod");
        let r = last(&reports);
        assert_eq!((r.refusal.clone(), r.player.model.as_str()), (None, "Made-up iPod"));
        // With no SysInfo, the version is the made-up entry's build's.
        assert_eq!(r.player.software, "9.9");
        assert_eq!(r.entry(&models).map(|m| m.name.as_str()), Some("Made-up iPod"));
    }

    #[test]
    fn refuses_a_second_models_player_whose_firmware_directory_is_not_its_build() {
        let models = vec![model(), made_up()];
        // An earlier build of the made-up model, on a player whose USB identity is the made-up model's.
        let (mac, mut w) = setup_with("made-up-other-build", stock_at(0x6000), models.clone());
        mac.attached.borrow_mut().push(ipod(0x12ff));
        let r = last(&poll(&mut w));
        assert_eq!((r.refusal.clone(), r.player.model.as_str()), (Some(Refusal::EarlierBuild), "Made-up iPod"));
        // Refused for its build, it keeps its entry, so a saved copy can go back.
        assert_eq!(r.entry(&models).map(|m| m.name.as_str()), Some("Made-up iPod"));
        assert_eq!(*mac.opens.borrow(), 1);
    }

    #[test]
    fn still_picks_the_4g_mono_beside_a_second_model() {
        let models = vec![model(), made_up()];
        let (mac, mut w) = setup_with("mono-beside", synthetic::stock(), models.clone());
        mac.attached.borrow_mut().push(ipod(0x1203));
        let r = last(&poll(&mut w));
        assert_eq!((r.refusal.clone(), r.player.model.as_str()), (None, "iPod 4th generation (mono)"));
        assert_eq!(r.entry(&models).map(|m| m.name.as_str()), Some("iPod 4th generation (mono)"));

        // The made-up model's firmware under the 4G mono's USB identity is another model, named by that identity.
        let (mac, mut w) = setup_with("mono-other-build", stock_at(0x6001), models.clone());
        mac.attached.borrow_mut().push(ipod(0x1203));
        let r = last(&poll(&mut w));
        assert_eq!((r.refusal.clone(), r.player.model.as_str()), (Some(Refusal::UnsupportedModel), "iPod 4th generation"));
        assert!(r.entry(&models).is_none());
    }

    #[test]
    fn keeps_the_players_id_across_visits() {
        let (mac, mut w) = setup("id", synthetic::stock());
        mac.attached.borrow_mut().push(ipod(0x1203));
        let first = last(&poll(&mut w)).player.id;
        mac.attached.borrow_mut().clear();
        assert_eq!(poll(&mut w), vec![None]);
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert_eq!(last(&poll(&mut w)).player.id, first);
        assert_eq!(*mac.opens.borrow(), 2);
    }

    #[test]
    fn refuses_another_ipod_without_asking_to_read_it() {
        let (mac, mut w) = setup("other", synthetic::stock());
        mac.attached.borrow_mut().push(ipod(0x1204));
        let reports = poll(&mut w);
        assert_eq!(reports.len(), 1);
        let r = last(&reports);
        assert_eq!((r.refusal.clone(), r.player.model.as_str()), (Some(Refusal::UnsupportedModel), "iPod photo"));
        assert_eq!(*mac.opens.borrow(), 0);
        assert!(r.entry(&[model()]).is_none());
    }

    #[test]
    fn reports_rockbox_and_a_changed_osos() {
        let mut rockbox = synthetic::area(0x1400, 0x6000);
        rockbox[0x5700..0x5700 + 15].copy_from_slice(b"Loading Rockbox");
        let sum = firmware_format::byte_sum(&rockbox[0x4600..0x4600 + 0x1400]);
        synthetic::put_entry(&mut rockbox, 0, b"osos", 0, 0x4400, 0x1400, 0x1000, sum);
        let (mac, mut w) = setup("rockbox", rockbox);
        mac.attached.borrow_mut().push(ipod(0x1203));
        let p = last(&poll(&mut w)).player;
        assert_eq!((p.rockbox, p.rainbos), (true, None));

        let (mac, mut w) = setup("rainbos", synthetic::area(0x1400, 0x6000));
        mac.attached.borrow_mut().push(ipod(0x1203));
        let p = last(&poll(&mut w)).player;
        assert_eq!((p.rockbox, p.rainbos.as_deref()), (false, Some("unknown")));
    }

    #[test]
    fn reports_the_rainbos_version_an_install_recorded_on_the_volume() {
        let (mac, mut w) = setup("rainbos-version", synthetic::area(0x1400, 0x6000));
        mac.described.borrow_mut().rainbos = Some("0.2".into());
        mac.attached.borrow_mut().push(ipod(0x1203));
        let p = last(&poll(&mut w)).player;
        assert_eq!(p.rainbos.as_deref(), Some("0.2"));
        // The osos read, which tells an update whether the core must be written again.
        let area = synthetic::area(0x1400, 0x6000);
        let osos = *firmware_format::parse(&area).unwrap().find("osos").unwrap();
        assert_eq!(p.osos_sha256, Some(sha256_hex(&area[osos.data()])));

        // A version left on the volume says nothing when the firmware is Apple's again.
        let (mac, mut w) = setup("rainbos-restored", synthetic::stock());
        mac.described.borrow_mut().rainbos = Some("0.2".into());
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert_eq!(last(&poll(&mut w)).player.rainbos, None);
    }

    #[test]
    fn refuses_an_earlier_build_and_an_unexpected_layout() {
        let mut earlier = synthetic::stock();
        earlier[0x4200 + 32..0x4200 + 36].copy_from_slice(&0x500au32.to_le_bytes());
        let (mac, mut w) = setup("earlier", earlier);
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert_eq!(last(&poll(&mut w)).refusal, Some(Refusal::EarlierBuild));

        let (mac, mut w) = setup("layout", synthetic::stock());
        mac.bytes.borrow_mut()[510] = 0;
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert!(matches!(last(&poll(&mut w)).refusal, Some(Refusal::UnexpectedLayout { .. })));
    }

    /// A whole disk as a Mac formats it: an Apple partition map, the firmware area at block 64, then the HFS+
    /// `volume`.
    fn mac_disk_holding(area: &[u8], volume: &[u8]) -> Vec<u8> {
        let sectors = (area.len() / SECTOR) as u32;
        let volume_sectors = (volume.len() / SECTOR) as u32;
        let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, sectors), ("Apple_HFS", 64 + sectors, volume_sectors)];
        let mut d = injector::disk::synthetic_apple_map(512, &map);
        d.resize(64 * SECTOR, 0);
        d.extend_from_slice(area);
        d.extend_from_slice(volume);
        d
    }

    /// The same with a volume that was ejected cleanly and isn't journaled, its header's signature `sig`.
    fn mac_disk(area: &[u8], sig: &[u8; 2]) -> Vec<u8> {
        let mut volume = crate::hfs_volume::tests::volume(CLEAN, 0, 0, 0, false);
        volume[1024..1026].copy_from_slice(sig);
        mac_disk_holding(area, &volume)
    }

    /// The volume header's cleanly-unmounted bit, and with it the journaled bit.
    const CLEAN: u32 = 1 << 8;
    const JOURNALED: u32 = CLEAN | 1 << 13;

    #[test]
    fn reads_a_mac_formatted_player_and_accepts_it_on_a_mac_and_on_linux() {
        use recognise::System;
        for system in [System::MacOs, System::Linux, System::Windows] {
            let (mac, mut w) = setup(&format!("mac-formatted-{system:?}"), synthetic::stock());
            w.system = system;
            *mac.bytes.borrow_mut() = mac_disk(&synthetic::stock(), b"H+");
            mac.attached.borrow_mut().push(ipod(0x1203));
            let r = last(&poll(&mut w));
            assert_eq!(r.player.model, "iPod 4th generation (mono)");
            if system == System::Windows {
                assert!(matches!(&r.refusal, Some(Refusal::UnexpectedLayout { detail })
                    if detail.contains("formatted for a Mac") && detail.contains("install from a Mac")), "{r:?}");
            } else {
                assert_eq!(r.refusal, None, "{system:?}");
                assert_eq!(r.player.osos_sha256.as_deref(), Some(model().stock_osos_sha256.as_str()));
            }
            assert!(mac.log.borrow().iter().all(|op| matches!(op, Op::Read(..))));
            // The firmware area was read from the Apple_MDFW partition.
            assert!(mac.log.borrow().contains(&Op::Read(64 * SECTOR as u64, synthetic::stock().len())));
        }
        let installs_on_one = recognise::HOST != System::Windows;

        let (mac, mut w) = setup("hfsx", synthetic::stock());
        *mac.bytes.borrow_mut() = mac_disk(&synthetic::stock(), b"HX");
        mac.attached.borrow_mut().push(ipod(0x1203));
        let r = last(&poll(&mut w));
        let mac_says = |r: &Report, reason: &str| {
            matches!(&r.refusal, Some(Refusal::UnexpectedLayout { detail })
                if detail.contains(reason) && detail.contains("formatted for a Mac")
                    && detail.contains(recognise::mac_advice(recognise::HOST)))
        };
        assert!(mac_says(&r, "HFSX"), "{r:?}");

        // Firmware that isn't the supported build is refused as on any player on a Mac and on Linux, and on Windows
        // says what to do about the format too.
        let (mac, mut w) = setup("mac-earlier", synthetic::stock());
        *mac.bytes.borrow_mut() = mac_disk(&stock_at(0x500a), b"H+");
        mac.attached.borrow_mut().push(ipod(0x1203));
        let r = last(&poll(&mut w));
        if installs_on_one {
            assert_eq!(r.refusal, Some(Refusal::EarlierBuild));
        } else {
            assert!(mac_says(&r, "not the supported build"), "{r:?}");
        }

        // A map the 4G mono can't read is refused everywhere.
        let (mac, mut w) = setup("mac-2048", synthetic::stock());
        // The same disk described in 2048-byte blocks: the firmware still at sector 64, block 16.
        let blocks = (synthetic::stock().len() / 2048) as u32;
        let map = [("Apple_partition_map", 1, 15), ("Apple_MDFW", 16, blocks), ("Apple_HFS", 16 + blocks, 2)];
        let mut wide = mac_disk(&synthetic::stock(), b"H+");
        wide[..HEAD].fill(0);
        let map = injector::disk::synthetic_apple_map(2048, &map);
        wide[..map.len()].copy_from_slice(&map);
        *mac.bytes.borrow_mut() = wide;
        mac.attached.borrow_mut().push(ipod(0x1203));
        let r = last(&poll(&mut w));
        assert!(mac_says(&r, "2048-byte blocks"), "{r:?}");
    }

    /// A Mac-formatted Video's whole disk in `block`-byte blocks, as the map counts them: the map, `area` at block
    /// 64, then `volume`.
    fn mac_video_disk(block: usize, area: &[u8], volume: &[u8]) -> Vec<u8> {
        let (blocks, volume_blocks) = ((area.len() / block) as u32, (volume.len() / block) as u32);
        let map = [("Apple_partition_map", 1, 63), ("Apple_MDFW", 64, blocks), ("Apple_HFS", 64 + blocks, volume_blocks)];
        let mut d = injector::disk::synthetic_apple_map(block as u16, &map);
        d.resize(64 * block, 0);
        d.extend_from_slice(area);
        d.extend_from_slice(volume);
        d
    }

    #[test]
    fn reads_a_mac_formatted_video_on_a_raw_disk_of_its_blocks_and_refuses_it_on_windows_as_the_4g_mono() {
        use crate::hfs_volume::tests::volume;
        use recognise::System;
        let (mac, mut w) = setup("mac-mono-windows", synthetic::stock());
        w.system = System::Windows;
        *mac.bytes.borrow_mut() = mac_disk(&synthetic::stock(), b"H+");
        mac.attached.borrow_mut().push(ipod(0x1203));
        let mono = last(&poll(&mut w)).refusal;
        assert!(matches!(&mono, Some(Refusal::UnexpectedLayout { detail }) if detail.contains("formatted for a Mac")), "{mono:?}");

        for (id, block) in [("ipod-video-5g", 512), ("ipod-video-5-5g", 2048)] {
            let area = synthetic::video(block, true);
            // Both Video entries, the one for this layout taking the synthetic area as Apple's.
            let models: Vec<Model> = crate::model::all()
                .into_iter()
                .filter(|m| m.id.starts_with("ipod-video"))
                .map(|m| match m.id == id {
                    true => {
                        let (osos, aupd) = firmware_format::images_in(&area, block).unwrap();
                        let (osos, aupd) = (sha256_hex(&area[osos.data()]), sha256_hex(&area[aupd.extent()]));
                        Model { stock_osos_sha256: osos, stock_aupd_sha256: aupd, ..m }
                    }
                    false => m,
                })
                .collect();
            let name = models.iter().find(|m| m.id == id).unwrap().name.clone();
            for system in [System::MacOs, System::Linux, System::Windows] {
                let (mac, mut w) = setup_with(&format!("mac-{id}-{system:?}"), area.clone(), models.clone());
                w.system = system;
                // A raw disk of the player's blocks, holding a journaled volume with an empty journal, which Linux
                // forces: the header and the journal are read through whole blocks.
                *mac.block.borrow_mut() = block;
                *mac.bytes.borrow_mut() = mac_video_disk(block, &area, &volume(JOURNALED, 1, 4096, 4096, false));
                mac.attached.borrow_mut().push(ipod(0x1209));
                let r = last(&poll(&mut w));
                if system == System::Windows {
                    assert_eq!(r.refusal, mono, "{id}");
                } else {
                    assert_eq!((r.refusal, r.player.model.as_str()), (None, name.as_str()), "{id} on {system:?}");
                }
                assert!(mac.log.borrow().contains(&Op::Read(64 * block as u64, area.len())), "{id}: the area is Apple_MDFW");
            }
        }
    }

    #[test]
    fn on_linux_reads_a_journaled_volumes_journal_and_says_why_it_would_mount_read_only() {
        use crate::hfs_volume::tests::volume;
        use recognise::System;
        let judged = |system: System, volume: Vec<u8>| {
            let (mac, mut w) = setup(&format!("mac-journal-{system:?}"), synthetic::stock());
            w.system = system;
            *mac.bytes.borrow_mut() = mac_disk_holding(&synthetic::stock(), &volume);
            mac.attached.borrow_mut().push(ipod(0x1203));
            let r = last(&poll(&mut w));
            assert!(mac.log.borrow().iter().all(|op| matches!(op, Op::Read(..))));
            r.refusal
        };
        // An empty journal, which the installer mounts with force.
        assert_eq!(judged(System::Linux, volume(JOURNALED, 1, 4096, 4096, false)), None);
        let refused = |r: Option<Refusal>, why: &str| {
            matches!(&r, Some(Refusal::UnexpectedLayout { detail })
                if detail.contains("Linux would mount its music volume read-only") && detail.contains(why))
        };
        let dirty = judged(System::Linux, volume(JOURNALED, 1, 4096, 8192, false));
        assert!(refused(dirty, "journal holds changes"));
        let unclean = judged(System::Linux, volume(JOURNALED & !CLEAN, 1, 4096, 4096, false));
        assert!(refused(unclean, "wasn't ejected cleanly"));
        // macOS replays its own journal, so it writes either.
        assert_eq!(judged(System::MacOs, volume(JOURNALED, 1, 4096, 8192, false)), None);

        // Mounted read-write, as Linux mounts a clean volume or as a forced install leaves a journaled one, its
        // header lacks the cleanly-unmounted bit, and it is accepted without reading the journal.
        let (mac, mut w) = setup("mac-journal-mounted", synthetic::stock());
        w.system = System::Linux;
        *mac.read_write.borrow_mut() = true;
        *mac.bytes.borrow_mut() = mac_disk_holding(&synthetic::stock(), &volume(JOURNALED & !CLEAN, 1, 4096, 8192, false));
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert_eq!(last(&poll(&mut w)).refusal, None);
    }

    #[test]
    fn says_so_when_reading_is_declined() {
        let (mac, mut w) = setup("declined", synthetic::stock());
        *mac.declined.borrow_mut() = true;
        mac.attached.borrow_mut().push(ipod(0x1203));
        assert_eq!(last(&poll(&mut w)).refusal, Some(Refusal::Unreadable { detail: "permission declined".into() }));
    }

    #[test]
    fn names_a_player_whose_volume_mounted_while_it_was_read() {
        let (mac, mut w) = setup("late", synthetic::stock());
        *mac.described.borrow_mut() = Described { size: 20_003_880_960, ..Described::default() };
        *mac.later.borrow_mut() = Some(Described { size: 20_003_880_960, name: Some("Kim's iPod".into()), ..Described::default() });
        mac.attached.borrow_mut().push(ipod(0x1203));
        let reports = poll(&mut w);
        assert_eq!(reports[0].as_ref().unwrap().player.name, "iPod");
        assert_eq!(last(&reports).player.name, "Kim's iPod");
        // With no SysInfo, the version is the supported build's, which the firmware area proved.
        assert_eq!(last(&reports).player.software, "3.1.1");
    }

    #[test]
    fn serialises_as_the_seam_expects() {
        let r = Report {
            player: Player {
                id: "ipod-1".into(),
                name: "Kim's iPod".into(),
                model: "iPod 4th generation (mono)".into(),
                capacity: "20 GB".into(),
                software: "3.1.1".into(),
                rainbos: None,
                rockbox: true,
                osos_sha256: Some("ab12".into()),
            },
            refusal: Some(Refusal::UnexpectedLayout { detail: "x".into() }),
            reading: false,
        };
        let json = serde_json::to_value(&r).unwrap();
        assert_eq!(json["refusal"], serde_json::json!({ "kind": "unexpected-layout", "detail": "x" }));
        assert_eq!(json["player"]["rockbox"], true);
        assert_eq!(json["player"]["rainbos"], serde_json::Value::Null);
    }
}
