//! `rainbow-installer`: back up, build, write and restore a firmware area from the command line, against a player
//! in disk mode or a file that holds a firmware area, and write the album art file to a player's volume.

use injector::disk::{self, Partition};
use injector::{BlockDevice, FileDevice, WriteReport};
use installer_core::model::Model;
use installer_core::patch::Patch;
use installer_core::{backup, build, checks, intent, ops, recognise, stock, usb};
use std::fs::{File, OpenOptions};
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

<target> is --disk <diskN>, a player in disk mode, or --file <area>, a file that holds one firmware area.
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
            "--disk" => a.disk = Some(val()?.trim_start_matches("/dev/").trim_start_matches('r').to_string()),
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

fn need<'a, T>(v: &'a Option<T>, flag: &str) -> Result<&'a T, String> {
    v.as_ref().ok_or_else(|| format!("{flag} is required\n\n{USAGE}"))
}

/// An open firmware area, and what is needed to put its disk back afterwards.
struct Target {
    dev: Option<FileDevice>,
    name: String,
    sector0: Option<Vec<u8>>,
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
            if let Err(e) = disk::diskutil("mountDisk", disk) {
                eprintln!("warning: {e}");
            }
        }
    }
}

fn open_target(a: &Args, model: &Model, write: bool) -> Result<Target, String> {
    match (&a.disk, &a.file) {
        (Some(d), None) => open_disk(d, model, write),
        (None, Some(f)) => {
            let file = OpenOptions::new().read(true).write(write).open(f).map_err(|e| format!("{}: {e}", f.display()))?;
            let dev = FileDevice::whole(file).map_err(|e| format!("{}: {e}", f.display()))?;
            Ok(Target { dev: Some(dev), name: f.display().to_string(), sector0: None, unmounted: None })
        }
        _ => Err(format!("give exactly one of --disk or --file\n\n{USAGE}")),
    }
}

fn open_disk(disk: &str, model: &Model, write: bool) -> Result<Target, String> {
    match usb::identity(disk)? {
        None => return Err(format!("{disk} is not a USB disk; attach the player in disk mode")),
        Some(id) => {
            println!("{disk}: USB {:04x}:{:04x} \"{}\"", id.vendor, id.product, id.name);
            match &model.usb {
                Some(u) if (u.vendor, u.product) != (id.vendor, id.product) => {
                    return Err(format!(
                        "{disk} is USB {:04x}:{:04x}, not the {} ({:04x}:{:04x}); this installer supports only that model",
                        id.vendor, id.product, model.name, u.vendor, u.product
                    ));
                }
                Some(_) => {}
                None => println!("  (the {}'s USB identity is not recorded yet, so the directory decides)", model.name),
            }
        }
    }
    let raw = format!("/dev/r{disk}");
    // macOS refuses to open a disk for writing while one of its volumes is mounted, so unmount first and remount
    // if the open fails, which leaves a cancelled prompt with the volume mounted as it was.
    if write {
        disk::diskutil("unmountDisk", disk).map_err(|e| e.to_string())?;
    }
    println!("asking macOS for {} access to {raw}", if write { "write" } else { "read" });
    let opened = disk::authopen(&raw, write).map_err(|e| e.to_string()).and_then(|file| {
        let sector0 = disk::read_sector0(&file).map_err(|e| format!("{raw}: {e}"))?;
        Ok((file, sector0))
    });
    let (file, sector0): (File, Vec<u8>) = match opened {
        Ok(v) => v,
        Err(e) => {
            if write {
                let _ = disk::diskutil("mountDisk", disk);
            }
            return Err(e);
        }
    };
    let target = |dev| Target {
        dev: Some(dev),
        name: disk.to_string(),
        sector0: Some(sector0.clone()),
        unmounted: write.then(|| disk.to_string()),
    };
    let parts = disk::mbr_partitions(&sector0).ok_or_else(|| format!("{raw} has no master boot record"))?;
    let p: Partition = parts[model.firmware_partition];
    if p.kind != 0 || p.sectors == 0 {
        drop(target(disk::partition_device(file, &p)));
        return Err(format!(
            "{raw} has no firmware partition in MBR entry {}, where the {} keeps it",
            model.firmware_partition, model.name
        ));
    }
    Ok(target(disk::partition_device(file, &p)))
}

fn report(what: &str, r: &WriteReport) {
    println!("{what}: {} bytes in {} runs, read back and matched", r.bytes_written, r.runs.len());
    for run in &r.runs {
        println!("  {:#x}..{:#x}", run.start, run.end);
    }
}

fn identify(a: &Args, model: &Model) -> Result<(), String> {
    let mut t = open_target(a, model, false)?;
    let area = injector::read_area(t.dev() as &mut dyn BlockDevice).map_err(|e| e.to_string())?;
    let dir = firmware_format::parse(&area).map_err(|e| format!("{}: {e}", t.name))?;
    for e in &dir.entries {
        println!(
            "  {} at {:#x}: {:#x} bytes, version {:#x}, entry {:#x}, checksum {:#010x}",
            e.kind_str(), e.dev_offset, e.len, e.version, e.entry, e.checksum
        );
    }
    if let Some(s0) = &t.sector0 {
        match recognise::disk_layout(s0, model) {
            Ok(l) => println!("music volume: MBR entry {} at LBA {}", l.data_index, l.data.start_lba),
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

fn run_build(a: &Args, model: &Model) -> Result<(), String> {
    let stock = stock::load(need(&a.stock, "--stock")?, model)?;
    let (base, _) = backup::load(need(&a.base, "--base")?)?;
    let player = checks::player(&base, &stock, model)?;
    let mut patches = Vec::new();
    for p in &a.patches {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?;
        patches.push(Patch::from_json(&text).map_err(|e| format!("{}: {e}", p.display()))?);
    }
    let image = build::build(model, &stock, &base, &patches).map_err(|e| e.to_string())?;
    let out = need(&a.out, "--out")?;
    std::fs::write(out, &image).map_err(|e| format!("{}: {e}", out.display()))?;

    let (osos, aupd) = firmware_format::images(&image).map_err(|e| e.to_string())?;
    println!("built {} with {} patch(es)", out.display(), patches.len());
    for p in &patches {
        println!("  {}: {}", p.name, p.description);
    }
    println!("osos: {:#x} bytes, checksum {:#010x}", osos.len, osos.checksum);
    let moved = if aupd.dev_offset == player.aupd.dev_offset { "stays" } else { "moves" };
    println!("aupd {moved} at {:#x}", aupd.dev_offset);
    let changed: usize = injector::differing_runs(&base, &image).iter().map(|r| r.len()).sum();
    println!("{changed} bytes differ from the backup");
    if player.rockbox_loader && !checks::rockbox_loader(&image)? {
        println!("writing this removes the player's Rockbox boot loader");
    }
    Ok(())
}

fn run_write(a: &Args, model: &Model) -> Result<(), String> {
    let image_path = need(&a.image, "--image")?;
    let image = std::fs::read(image_path).map_err(|e| format!("{}: {e}", image_path.display()))?;
    let backup = need(&a.backup, "--backup")?;
    let mut t = open_target(a, model, true)?;
    let name = t.name.clone();
    println!("writing {} to {name}. From the first byte until the reread, the player will not boot", image_path.display());
    let r = ops::write_image(&intent::state_dir(), t.dev(), model, backup, &image, a.remove_rockbox, &name)?;
    report("written", &r);
    Ok(())
}

fn run_restore(a: &Args, model: &Model) -> Result<(), String> {
    let backup = need(&a.backup, "--backup")?;
    let mut t = open_target(a, model, true)?;
    let name = t.name.clone();
    let r = ops::restore(&intent::state_dir(), t.dev(), backup, &name)?;
    report("restored", &r);
    Ok(())
}

fn run_backup(a: &Args, model: &Model) -> Result<(), String> {
    let out: &Path = need(&a.out, "--out")?;
    let mut t = open_target(a, model, false)?;
    let name = t.name.clone();
    let sector0 = t.sector0.clone();
    let r = ops::take_backup(&intent::state_dir(), t.dev(), out, &name, sector0.as_deref())?;
    println!("backed up {} bytes from {name} to {}, read twice and matched", r.size, out.display());
    println!("sha256 {}", r.sha256);
    Ok(())
}

fn run_covers(a: &Args) -> Result<(), String> {
    let volume = need(&a.volume, "--volume")?;
    let s = album_art::write(volume)?;
    for (file, why) in &s.problems {
        println!("no art from {}: {why}", file.display());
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
    let model = Model::ipod_4g_mono();
    let result = parse_args().and_then(|a| match a.command.as_str() {
        "identify" => identify(&a, &model),
        "backup" => run_backup(&a, &model),
        "build" => run_build(&a, &model),
        "write" => run_write(&a, &model),
        "restore" => run_restore(&a, &model),
        "covers" => run_covers(&a),
        other => Err(format!("unknown command {other}\n\n{USAGE}")),
    });
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            if e.contains("Input/output error") {
                eprintln!(
                    "If Finder is showing a dialog saying the iPod needs to be restored, dismiss it without \
                     restoring, then run this again. Restoring erases the disk."
                );
            }
            ExitCode::FAILURE
        }
    }
}
