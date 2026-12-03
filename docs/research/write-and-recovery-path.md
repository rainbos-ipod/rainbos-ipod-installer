# Research: writing a patched osos to a 4G mono, and getting it back

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> Nothing in this file is a design decision. The firmware decisions built on it are in
> [the RainbOS 4G firmware spec](../../docs/specs/rainbos-4g-firmware.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Ticket: [0006](../../issues/0006-write-and-recovery-how-a-patched-image-gets-onto-a-4g-mono-and-h.md).
Read-only. Evidence: `iPod5.5Firm`, Rockbox `ipodpatcher`, the dump.

**No `aupd` needed.** A raw osos write plus recomputed directory `len` and `chksum` suffices: Rockbox's loader
here changed only osos's directory entry and boots. Apple's internal length record `osos+0xE0` still reads
`0x356F14` against directory `0x363130` — the pair is load-bearing, a stale internal copy tolerated. `aupd` is
the reverse path: disk-mode updater, sole writer of the NOR, refused by iPodFirm, `chksum` not a byte sum so
unrecomputable. Leave it byte-identical; moving it boots (the loader did) but trades away room elsewhere —
ticket 0016.

**Unmount.** macOS never mounts the firmware partition (MBR entry 0, type `0x00`; macpod: APM `Apple_MDFW`):
invisible to `diskutil`, yet readable. Nothing claims LBA 63–80,324, so no filesystem dirty-pages those
blocks — no mounted-foreign-volume race. Unmount anyway. ipodpatcher unmounts `s2` before reopening `O_RDWR`;
iPodFirm uses `unmountDisk`, retrying while busy and re-mounting if the open fails, and takes the `authopen`
write descriptor before unmounting, so Cancel leaves the device mounted.

**Granularity, atomicity.** 512-byte aligned offsets and lengths, `pwrite` + `fsync`; ipodpatcher's unsynced
`lseek`+`write` is how `-w` half-writes. Write only changed blocks, leaving aupd and the tail untouched by
construction. Order: osos body → `fsync` → directory sector 0x4200 → `fsync`. That sector orders the write rather than
committing it: the body overwrites the old one in place, so the player is unbootable from the first body range
until the last. Never write LBA 0. Verify each range, then re-parse from the device: sum over new `len`, aupd and unplanned bytes ==
backup.

**Backup.** Whole firmware partition, 39 MiB — header, directory, osos, aupd and the device-owned tail travel
together, and nothing narrower rebuilds them. Chunked reads ≤1 MiB, read-back compare, SHA-256 plus metadata, a
permanent "Original". Plus **LBA 0**, which a rescue restore cannot rebuild. Keep stock `Firmware-4.3.1.1`
off-device: this device's state is the loader writer's, not Apple's. Nothing on the 249.7 GB volume survives
the last rung.

**Bad sum or length.** No signature (ticket 0003). Fail-safe is inferred, not proven: the NOR holds boot loader
and disk mode; the NOR reads directory and sum (ipodpatcher: the nano 2G sum "isn't checked by the NOR
bootloader" — the PP one is); Rockbox's `-d` and `-w` assume a reachable disk. Plan for non-booting but
rewritable.

**Rescue ladder.** (1) Prevention: charge, dry run, verified backup. (2) Short write or failed verify before
the commit → rewrite backup at once. (3) Boots, patches wrong → rewrite backup or stock. (4) No boot: Menu+Select reset, Select+Play at the logo → disk mode → rewrite backup.
(5) Partition unparseable → rescue restore from the original backup; only the partition table must survive.
(6) Apple restore, FamilyID 4/10: `iPod_4.3.1.1.ipsw`/`iPod_10.3.1.1.ipsw` (same payload) from archive.org
`ipoddities_firmware_archive`, needing a period Mac or Windows + legacy iTunes over USB passthrough — the 2006
Updater is PowerPC/32-bit, FireWire is dead on Apple Silicon, so USB-C 30-pin. Erases the library. (7) Pull the
iFlash/SD card, write LBA 0 and the partition from stock on a reader — no firmware, NOR or cable.

**First experimental write.** (1) Charge; back up partition and LBA 0, hash both. (2) Build off-device; require entries {osos, aupd}, base 0x200, dir 0x4200, `len ≤ 0x390008` (ticket 0005), sum
recomputed, aupd and all bytes outside `[0x4400, osos end)` == backup. (3) Quit sync apps; re-read, require
equality with the backup. (4) `authopen` the slice `-o O_RDWR`, then `unmountDisk`. (5) Print the plan (no
block may touch aupd or the tail), dry-run, then body → `fsync` → directory → `fsync`. (6) Verify, re-parse,
check unplanned bytes; `mountDisk`, reconnect. (7) Rehearse the escape — Menu+Select, then Select+Play —
before trusting a patch.

**Unverified until hardware is risked.** Whether a bad sum or length fails safely — halt at the logo, error
icon, or drop into disk mode, and whether disk mode answers then (only a grown length with a correct sum has
been tried). Anything reading `osos+0xE0` at runtime. Whether any modern host restores FamilyID 4/10, with
which tool, cable and IPSW. Storage-mod writes over USB: 512-byte atomicity, power cycle for visibility,
spindown mid-write. Whether a directory-only write redirects the boot chain: cheapest experiment, cheapest
mistake.

## Measured on the development player, 2026-12-03

[Ticket 0032](../../issues/0032-installer-core-on-the-command-line-build-write-verify-restore.md) ran backup, a write
of unmodified stock 3.1.1, and a restore through the installer's command line, and the player booted after each.

- **USB identity** in disk mode: `05ac:1203`, product name `iPod`.
- **`authopen` cannot open the disk for writing while its volume is mounted.** It returned no descriptor and showed
  no prompt. Unmounting first, then opening, works; on a failed open the installer mounts the volume again. The
  order described above, descriptor before unmount, does not work for this disk.
- **`F_FULLFSYNC` fails on a raw disk** with `ENOTTY`, and Rust's `sync_all` uses it on macOS. `fsync` and the
  `DKIOCSYNCHRONIZECACHE` ioctl both succeed. The first write attempt stopped there, after the body ranges and
  before the directory, so it was a real interrupted write: the intent record stopped every write and backup, and
  restoring the backup returned the area to its prior bytes, which reread and matched.
- **The stock write is 50,688 bytes in two runs**: the directory sector at `0x4200`, and `0x35B400 … 0x367800`, the
  end of Apple's `osos` and the Rockbox loader after it, zeroed. `aupd` stayed at `0x367800` and was not written.
- **The player booted stock 3.1.1** after the write, asking to be plugged in on that first boot, and booted through
  its Rockbox loader again after the restore.
- **A stock boot did not touch the device-owned tail.** The restore after it wrote back exactly the 50,688 bytes
  the write had changed.
- **Sector 0 of this disk** begins with an `MSDOS5.0` boot sector and still carries the partition table and the
  `55 aa` signature.
