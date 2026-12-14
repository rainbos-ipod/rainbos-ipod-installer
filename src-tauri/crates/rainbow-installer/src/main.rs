//! `rainbow-installer`: back up, build, write and restore a firmware area from the command line, against a player
//! in disk mode or a file that holds a firmware area, and write the album art file to a player's volume.

use injector::{BlockDevice, FileDevice, WriteReport};
use installer_core::model::{self, Model};
use installer_core::patch::Patch;
use installer_core::{backup, build, checks, intent, ops, platform, recognise, stock};
use std::fs::OpenOptions;
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  rainbow-installer identify <target> [--stock <firmware>]
  rainbow-installer backup   <target> --out <backup>
  rainbow-installer build    --stock <firmware> --base <backup> [--patch <patch.json>]... --out <image>
  rainbow-installer write    <target> --image <image> --backup <backup> [--remove-rockbox]
  rainbow-installer restore  <target> --backup <backup>
  rainbow-installer covers   --volume <volume>

<target> is --disk <disk>, a player in disk mode such as disk4 on a Mac, sdb on Linux or PhysicalDrive2 on
Windows, or --file <area>, a file that holds one firmware area.
<firmware> is Apple's firmware binary or the restore image (.ipsw) that holds it.
A write needs the backup taken from the same player, and refuses one whose player has changed since.
covers reads the pictures embedded in the music on <volume>, the player's mounted data volume or a folder that
holds its iPod_Control, and writes RainbOS/art/covers.bin there for the album-art extension.";

#[derive(Default)]
struct Args {
    command: String,
    disk: Option<String>,
    file: Option<PathBuf>,
    stock: Option<PathBuf>,
    base: Option<PathBuf>,
    patches: Vec<PathBuf>,
    out: Option<PathBuf>,
    image: Option<PathBuf>,
    backup: Option<PathBuf>,
    remove_rockbox: bool,
    volume: Option<PathBuf>,
}

fn parse_args() -> Result<Args, String> {
    let mut it = std::env::args().skip(1);
    let mut a = Args { command: it.next().ok_or(USAGE)?, ..Args::default() };
    while let Some(flag) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{flag} needs a value"));
        match flag.as_str() {
            "--disk" => a.disk = Some(disk_name(&val()?)),
            "--file" => a.file = Some(val()?.into()),
            "--stock" => a.stock = Some(val()?.into()),
            "--base" => a.base = Some(val()?.into()),
            "--patch" => a.patches.push(val()?.into()),
            "--out" => a.out = Some(val()?.into()),
            "--image" => a.image = Some(val()?.into()),
            "--backup" => a.backup = Some(val()?.into()),
            "--remove-rockbox" => a.remove_rockbox = true,
            "--volume" => a.volume = Some(val()?.into()),
            "-h" | "--help" => return Err(USAGE.into()),
            _ => return Err(format!("unknown option {flag}\n\n{USAGE}")),
        }
    }
    Ok(a)
}

/// The disk's name as the system's tools give it: `disk4` for the Mac's `/dev/rdisk4` or `/dev/disk4`, `sdb` for
/// Linux's `/dev/sdb`, and `PhysicalDrive2` for Windows' `\\.\PhysicalDrive2` or `2`.
fn disk_name(arg: &str) -> String {
    if cfg!(windows) {
        return platform::pnp::disk_arg(arg);
    }
    let name = arg.strip_prefix("/dev/").unwrap_or(arg);
    if cfg!(target_os = "macos") {
        name.strip_prefix('r').unwrap_or(name).to_string()
    } else {
        name.to_string()
    }
}

fn need<'a, T>(v: &'a Option<T>, flag: &str) -> Result<&'a T, String> {
    v.as_ref().ok_or_else(|| format!("{flag} is required\n\n{USAGE}"))
}

/// An open firmware area, and what is needed to put its disk back afterwards.
struct Target {
    dev: Option<FileDevice>,
    name: String,
    /// The start of the disk, its partition table.
    head: Option<Vec<u8>>,
    unmounted: Option<String>,
}

impl Target {
    fn dev(&mut self) -> &mut FileDevice {
        self.dev.as_mut().expect("a target holds its device until it is dropped")
    }
}

impl Drop for Target {
    fn drop(&mut self) {
        // The disk mounts only once nothing holds it open.
        drop(self.dev.take());
        if let Some(disk) = &self.unmounted {
            if let Err(e) = platform::mount_disk(disk) {
                eprintln!("warning: {e}");
            }
        }
    }
}

/// The entries a target may be: those its USB identity belongs to for a disk, which refuses a disk no entry has,
/// and every entry for a file.
fn entries(a: &Args, models: &[Model]) -> Result<Vec<Model>, String> {
    let Some(disk) = &a.disk else { return Ok(models.to_vec()) };
    let Some(id) = platform::identity(disk)? else {
        return Err(format!("{disk} is not a USB disk; attach the player in disk mode"));
    };
    println!("{disk}: USB {:04x}:{:04x} \"{}\"", id.vendor, id.product, id.name);
    let found: Vec<Model> = recognise::by_usb(&id, models).into_iter().cloned().collect();
    if found.is_empty() {
        let names: Vec<&str> = models.iter().map(|m| m.name.as_str()).collect();
        return Err(format!(
            "{disk} is USB {:04x}:{:04x}, an {}; this installer supports only the {}",
            id.vendor,
            id.product,
            recognise::ipod_model(id.product),
            names.join(", the ")
        ));
    }
    Ok(found)
}

/// Among `entries`, the one whose build `area` holds, as the app picks a player's entry; or else the first, whose
/// checks then refuse the area as before.
fn pick<'a>(entries: &'a [Model], area: &[u8]) -> &'a Model {
    let entries: Vec<&Model> = entries.iter().collect();
    recognise::by_firmware(&entries, |_| Ok(area.to_vec())).map_or(entries[0], |(m, _)| m)
}

/// Opens the target read-only with the entry whose build it holds, and reads its firmware area. A file holds only
/// the area, so it is opened once and `pick` decides. A disk is opened with each of `entries` in turn, each placing
/// the area by its own partition table reading and sector size, as the watcher reads it: the 5G Video's entry
/// would read a 5.5G's area at a quarter of its offset, or be refused its 2048-byte blocks. When no entry's build is
/// there, the first entry that opened and read, preferring one that finds an earlier build of its model, is
/// returned, so its checks refuse the area as before.
fn open_picked<'a>(a: &Args, entries: &'a [Model]) -> Result<(Target, Vec<u8>, &'a Model), String> {
    let read = |t: &mut Target| injector::read_area(t.dev() as &mut dyn BlockDevice).map_err(|e| e.to_string());
    if a.disk.is_none() || entries.len() == 1 {
        let mut t = open_target(a, &entries[0], false)?;
        let area = read(&mut t)?;
        let model = pick(entries, &area);
        return Ok((t, area, model));
    }
    first_holding(entries, |m| open_target(a, m, false).and_then(|mut t| read(&mut t).map(|area| (t, area))))
}

/// `open_picked`'s choice for a disk, with `open` opening it with an entry and reading its area.
fn first_holding<'a, T>(
    entries: &'a [Model],
    mut open: impl FnMut(&Model) -> Result<(T, Vec<u8>), String>,
) -> Result<(T, Vec<u8>, &'a Model), String> {
    let (mut fallback, mut failed) = (None, None);
    for m in entries {
        let (t, area) = match open(m) {
            Ok(o) => o,
            Err(e) => {
                failed.get_or_insert(e);
                continue;
            }
        };
        match recognise::firmware(&area, m) {
            Ok(_) => return Ok((t, area, m)),
            Err(recognise::Refusal::EarlierBuild) if !matches!(fallback, Some((_, _, _, true))) => {
                fallback = Some((t, area, m, true))
            }
            Err(_) if fallback.is_none() => fallback = Some((t, area, m, false)),
            Err(_) => {}
        }
    }
    match (fallback, failed) {
        (Some((t, area, m, _)), _) => Ok((t, area, m)),
        (None, Some(e)) => Err(e),
        (None, None) => Err("no entry to open the disk with".into()),
    }
}

fn open_target(a: &Args, model: &Model, write: bool) -> Result<Target, String> {
    match (&a.disk, &a.file) {
        (Some(d), None) => open_disk(d, model, write),
        (None, Some(f)) => {
            let file = OpenOptions::new().read(true).write(write).open(f).map_err(|e| format!("{}: {e}", f.display()))?;
            let dev = FileDevice::whole(file).map_err(|e| format!("{}: {e}", f.display()))?;
            Ok(Target { dev: Some(dev), name: f.display().to_string(), head: None, unmounted: None })
        }
        _ => Err(format!("give exactly one of --disk or --file\n\n{USAGE}")),
    }
}

/// Opens a disk `entries` has already checked the USB identity of.
fn open_disk(disk: &str, model: &Model, write: bool) -> Result<Target, String> {
    #[cfg(target_os = "macos")]
    println!("asking macOS for {} access to /dev/r{disk}", if write { "write" } else { "read" });
    #[cfg(windows)]
    println!("asking Windows for {} access to \\\\.\\{disk}", if write { "write" } else { "read" });
    let (dev, head) = platform::open_firmware(disk, model, write)?;
    Ok(Target {
        dev: Some(dev),
        name: disk.to_string(),
        head: Some(head),
        unmounted: write.then(|| disk.to_string()),
    })
}

fn report(what: &str, r: &WriteReport) {
    println!("{what}: {} bytes in {} runs, read back and matched", r.bytes_written, r.runs.len());
    for run in &r.runs {
        println!("  {:#x}..{:#x}", run.start, run.end);
    }
}

fn identify(a: &Args, models: &[Model]) -> Result<(), String> {
    let entries = entries(a, models)?;
    let (t, area, model) = open_picked(a, &entries)?;
    let dir = firmware_format::parse_in(&area, model.sector()).map_err(|e| format!("{}: {e}", t.name))?;
    for e in &dir.entries {
        println!(
            "  {} at {:#x}: {:#x} bytes, version {:#x}, entry {:#x}, checksum {:#010x}",
            e.kind_str(), e.dev_offset, e.len, e.version, e.entry, e.checksum
        );
    }
    if let Some(head) = &t.head {
        match recognise::disk_layout(head, model) {
            Ok(l) => {
                let table = if l.scheme == recognise::Scheme::Apple { "Apple partition map" } else { "MBR" };
                println!("music volume: {table} entry {} at LBA {}", l.data_index, l.data.start_lba);
                if let Err(r) = recognise::installable(&l, model) {
                    println!("refused for an install: {r:?}");
                }
            }
            Err(r) => println!("partition table refused: {r:?}"),
        }
    }
    match recognise::firmware(&area, model) {
        Ok(f) => println!(
            "{} by the model entry's hashes; osos is {}{}",
            model.build,
            if f.stock_osos { "Apple's" } else { "changed" },
            if f.rockbox { ", with Rockbox's loader" } else { "" }
        ),
        Err(r) => println!("refused by the model entry's hashes: {r:?}"),
    }
    match &a.stock {
        Some(path) => {
            let stock = stock::load(path, model)?;
            let player = checks::player(&area, &stock, model)?;
            println!("{}: {} on {}", t.name, model.name, model.build);
            println!("Rockbox boot loader: {}", if player.rockbox_loader { "present" } else { "absent" });
        }
        None => println!("(give --stock to check the build against the stock binary)"),
    }
    Ok(())
}

fn run_build(a: &Args, models: &[Model]) -> Result<(), String> {
    let (base, _) = backup::load(need(&a.base, "--base")?)?;
    let model = pick(models, &base);
    let stock = stock::load(need(&a.stock, "--stock")?, model)?;
    let player = checks::player(&base, &stock, model)?;
    let mut patches = Vec::new();
    for p in &a.patches {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        patches.push(Patch::from_json(&text).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    let image = build::build(model, &stock, &base, &patches).map_err(|e| e.to_string())?;
    let out = need(&a.out, "--out")?;
    std::fs::write(out, &image).map_err(|e| format!("{}: {e}", out.display()))?;

    let (osos, aupd) = firmware_format::images_in(&image, model.sector()).map_err(|e| e.to_string())?;
    println!("built {} with {} patch(es)", out.display(), patches.len());
    for p in &patches {
        println!("  {}: {}", p.name, p.description);
    }
    println!("osos: {:#x} bytes, checksum {:#010x}", osos.len, osos.checksum);
    let moved = if aupd.dev_offset == player.aupd.dev_offset { "stays" } else { "moves" };
    println!("aupd {moved} at {:#x}", aupd.dev_offset);
    let changed: usize = injector::differing_runs_in(&base, &image, model.sector()).iter().map(|r| r.len()).sum();
    println!("{changed} bytes differ from the backup");
    if player.rockbox_loader && !checks::rockbox_loader_in(&image, model.sector())? {
        println!("writing this removes the player's Rockbox boot loader");
    }
    Ok(())
}

fn run_write(a: &Args, models: &[Model]) -> Result<(), String> {
    let image_path = need(&a.image, "--image")?;
    let image = std::fs::read(image_path).map_err(|e| format!("{}: {e}", image_path.display()))?;
    let backup = need(&a.backup, "--backup")?;
    let entries = entries(a, models)?;
    let model = pick(&entries, &image);
    let mut t = open_target(a, model, true)?;
    let name = t.name.clone();
    println!("writing {} to {name}. From the first byte until the reread, the player will not boot", image_path.display());
    let r = ops::write_image(&intent::state_dir(), t.dev(), model, backup, &image, a.remove_rockbox, &name)?;
    report("written", &r);
    Ok(())
}

fn run_restore(a: &Args, models: &[Model]) -> Result<(), String> {
    let backup = need(&a.backup, "--backup")?;
    // The backup's own model among the target's entries, or else the first, which refuses it naming both.
    let (_, record) = backup::load(backup)?;
    let entries = entries(a, models)?;
    let model = entries.iter().find(|m| m.id == record.model()).unwrap_or(&entries[0]);
    let mut t = open_target(a, model, true)?;
    let name = t.name.clone();
    let r = ops::restore(&intent::state_dir(), t.dev(), backup, &name, model)?;
    report("restored", &r);
    Ok(())
}

fn run_backup(a: &Args, models: &[Model]) -> Result<(), String> {
    let out: &Path = need(&a.out, "--out")?;
    let entries = entries(a, models)?;
    let (mut t, _, model) = open_picked(a, &entries)?;
    let name = t.name.clone();
    let head = t.head.clone();
    let r = ops::take_backup(&intent::state_dir(), t.dev(), out, &name, head.as_deref(), model)?;
    println!("backed up {} bytes from {name} to {}, read twice and matched", r.size, out.display());
    println!("sha256 {}", r.sha256);
    Ok(())
}

fn run_covers(a: &Args) -> Result<(), String> {
    let volume = need(&a.volume, "--volume")?;
    // The same count the app shows: rewritten in place on a terminal, otherwise a line at every tenth and the last.
    let terminal = std::io::stderr().is_terminal();
    let mut shown = None;
    let s = album_art::write(volume, &mut |read, of| {
        let tenth = if of == 0 { 10 } else { read * 10 / of };
        if terminal {
            eprint!("\rmaking album art: {read} of {of} albums read");
            if read == of {
                eprintln!();
            }
        } else if shown != Some(tenth) {
            shown = Some(tenth);
            eprintln!("making album art: {read} of {of} albums read");
        }
    })?;
    for (file, why) in &s.problems {
        println!("no art from {file}: {why}");
    }
    println!(
        "wrote {}: {} tracks, {} albums with art, {} without, {} pictures",
        volume.join(album_art::COVERS_PATH).display(),
        s.tracks,
        s.entries,
        s.without_art,
        s.pictures
    );
    Ok(())
}

fn main() -> ExitCode {
    platform::serve_elevated();
    let models = model::offered();
    let result = parse_args().and_then(|a| match a.command.as_str() {
        "identify" => identify(&a, &models),
        "backup" => run_backup(&a, &models),
        "build" => run_build(&a, &models),
        "write" => run_write(&a, &models),
        "restore" => run_restore(&a, &models),
        "covers" => run_covers(&a),
        other => Err(format!("unknown command {other}\n\n{USAGE}")),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if cfg!(target_os = "macos") && e.contains("Input/output error") {
                eprintln!(
                    "If Finder is showing a dialog saying the iPod needs to be restored, dismiss it without \
                     restoring, then run this again. Restoring erases the disk."
                );
            }
            if cfg!(target_os = "linux") && e.contains("Linux didn't") {
                eprintln!("Run this again with sudo, or allow access when Linux asks for your password.");
            }
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use firmware_format::synthetic;

    /// A 2048-byte disk holding a Video area, opened as each system opens it with an entry: refused, as macOS and
    /// Linux refuse a 512-byte entry on it, or read at the entry's own reading of its MBR, as Windows reads it.
    fn opener(refuse_other_blocks: bool) -> impl FnMut(&Model) -> Result<((), Vec<u8>), String> {
        let area = synthetic::video(2048, false);
        let mut disk = vec![0u8; 0x8000];
        disk[0x1be + 8..0x1be + 12].copy_from_slice(&16u32.to_le_bytes());
        disk[0x1be + 12..0x1be + 16].copy_from_slice(&((area.len() / 2048) as u32).to_le_bytes());
        disk[0x1be + 16 + 4] = 0x0b;
        disk[0x1be + 16 + 8..0x1be + 16 + 12].copy_from_slice(&(16 + (area.len() / 2048) as u32).to_le_bytes());
        disk[0x1be + 16 + 12..0x1be + 16 + 16].copy_from_slice(&1u32.to_le_bytes());
        disk[510..512].copy_from_slice(&[0x55, 0xaa]);
        disk.extend(&area);
        disk.resize(disk.len() + 2048, 0);
        move |m: &Model| {
            if refuse_other_blocks && m.sector_size != 2048 {
                return Err("the disk reports 2048-byte blocks".into());
            }
            let p = recognise::firmware_partition(&disk[..0x8000], m, false)?;
            let start = p.start_lba as usize * 512;
            Ok(((), disk[start..start + p.sectors as usize * 512].to_vec()))
        }
    }

    #[test]
    fn a_5_5g_disk_is_opened_and_read_as_the_5_5g_on_every_system() {
        let video = |id: &str| Model {
            // The synthetic area's aupd stands in for Apple's, so its entry finds its build there.
            stock_aupd_sha256: {
                let a = synthetic::video(2048, false);
                let (_, aupd) = firmware_format::images_in(&a, 2048).unwrap();
                installer_core::stock::sha256_hex(&a[aupd.extent()])
            },
            ..model::all().into_iter().find(|m| m.id == id).unwrap()
        };
        let entries = [video("ipod-video-5g"), video("ipod-video-5-5g")];
        for refuse in [true, false] {
            let (_, area, m) = first_holding(&entries, opener(refuse)).unwrap();
            assert_eq!(m.id, "ipod-video-5-5g", "refusing other block sizes: {refuse}");
            assert_eq!(area, synthetic::video(2048, false));
        }
        // On an earlier build neither finds its build, and the 5.5G's refusal, an earlier build, is the one kept.
        let entry = |id: &str| model::all().into_iter().find(|m| m.id == id).unwrap();
        let real = [entry("ipod-video-5g"), entry("ipod-video-5-5g")];
        let (_, _, m) = first_holding(&real, opener(false)).unwrap();
        assert_eq!(m.id, "ipod-video-5-5g");
    }
}
