# Spike: what the attached iPod 4G mono exposes about its own firmware

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> Nothing in this file is a design decision. The firmware decisions built on it are in
> [the RainbOS 4G firmware spec](../docs/specs/rainbos-4g-firmware.md).
> Installer decisions live in [architecture-installer.md](architecture-installer.md).
Device: iPod 4th generation mono, Click Wheel, FireWire era, connected by USB-C 30-pin cable, mounted as
`PLAYLIST`. `diskutil` reports 249.7 GB and `SysInfo` reports `HddFirmwareRev: iFlash85` — the storage is an
**iFlash SD-card adapter**, not a 2004 microdrive, so write behaviour, flush semantics and failure modes here
are an SD card's. Read with `tools/probe_firmware_partition.swift`, which opens `/dev/rdiskN` read-only through
Apple's `authopen` and receives the descriptor over a socketpair: no chmod, no root, no write path, and the
volume is never unmounted or ejected.

Artifacts, kept out of git because they are Apple's firmware: `~/ipod-research/4g-mono/firmware_partition.bin`
(41,094,144 bytes, the whole firmware partition), `partition_header.bin`, `stock/Firmware-4.3.1.1`, and the
probe source.

## Coordinates, settled first

- Directory `devOffset` is a device offset. **Image offset 0 is file offset `0x4600`** (`devOffset 0x4400` +
  image base `0x200`); image offset `0x20` holds the `portalplayer` banner. Runtime address is
  `0x10000000 + image offset`.
- **Every published 4G mono offset in `ipod-classic-firmware-research` is `+0x800`** from these coordinates,
  because that project analysed Apple's image minus its first 2 KiB. Subtract `0x800` before using any of them.
  After the correction its spec holds: its `load_address` value is the banner at image offset `0x20`, and a
  corrected hook matches 12 of 13 bytes.

## The transport exists and needs one privilege prompt, not root

| Fact | Value |
|---|---|
| USB identity in disk mode | `05ac:1203`, product name `iPod`, recorded 2026-12-03 |
| Firmware partition | MBR entry 0, type byte `0x00`, start LBA 63, 80,262 sectors = **39.2 MiB**, absolute offset `0x7e00` |
| FAT32 volume | MBR entry 1, start LBA 80,325 |
| macOS visibility | `diskutil list` shows only the FAT32 slice; the firmware slice is invisible but readable |
| Partition header | banner `{{~~  /-----\   ` at `0x000`, magic `]ih[` at `0x100`, dir field `0x4000` at `0x104`, format version **3** at `0x10A` |
| Block size | **512**, so the image directory is at partition offset `0x4200` (dir field + one sector) |
| Image base | **`0x200`** — confirmed because the osos byte sum computed at base `0x200` reproduces the directory checksum exactly |
| osos load address | `0x10000000`, the same SDRAM base as the 5.5G |

So the disk-mode transport the Classic track can never use is fully available on modern macOS: find MBR entry 0,
`pread` it, parse the `!ATA` directory. One practical caveat: **`pread` on a raw device short-reads** — a 3.4 MB
request returned nothing — so reads must be chunked to about 1 MiB.

## Build identity: stock Apple RetailOS 3.1.1

`iPod_Control/Device/SysInfo` and `SysInfoBase` on the mounted volume answer this in one read:

```text
BoardHwName: iPod Q21          ModelNumStr: M9282        iPodFamily: 0x00000004   updaterFamily: 4
buildID: 0x03118000 (3.1.1)    visibleBuildID: 0x03118000 (3.1.1)    osVersion: 3.1.1
boardHwSwInterfaceRev: 0x00050013    HddFirmwareRev: iFlash85    RegionCode: LL(0x0001)
```

The dump is byte-for-byte Apple RetailOS 3.1.1 in the layout the research repo documents; stock `osos` has
`length = 0x356f14` and `entry = 0`. `vers` does discriminate builds: `0x500A` = 3.1, `0x500B` = 3.1.1.
Full derivation: [Which RetailOS build is on this device](../issues/initial-research/0004-which-retailos-build-is-on-this-device-and-where-is-the-matching.md).

## Two images, not three

```
[0] osos  dev=!ATA devOffset=0x4400 devLen=0x363130 imgLen=0x3666c8 addr=0x10000000 entry=0x357000 chksum=0x12a7e46e vers=0x500b load=0xffffffff
[1] aupd  dev=!ATA devOffset=0x367800 devLen=0x109448 imgLen=0x109648 addr=0x10000000 entry=0x0     chksum=0x0bb890b3 vers=0x500b load=0x10000000
```

**There is no `rsrc` image on this model.** On the 5.5G, `rsrc` is a 5 MB FAT12 volume of fonts and video-core
programs, and moving it is what buys extra patch room. Here resources live inside osos and the only other image
is the encrypted `aupd` updater, so the 5.5G "move rsrc" escape hatch does not exist. `aupd`'s checksum is not
stored in its directory entry either — it lives in the IPSW's `Restore/Accounting` manifest, which is why that
image is read-only for us.

## Headroom: about 228 KiB over stock, about 180 KiB on this device

The ceiling is an address, not a disk gap. osos runs at addresses equal to image offsets, so growth stops where
Apple's statically addressed data begins, at **image offset `0x390000`**. Stock `osos` is `0x356F14` long, so the
legal growth over a stock image is **`0x390008 − 0x356F14` = 233,716 bytes, about 228 KiB**, and about
**180 KiB** on this device, because the loader already spent roughly 49 KiB. There is **no boot-code length test**:
the comparison sometimes described as one takes both operands from literals in the image, so it is a build-time
assertion and cannot fire at runtime. Derivation:
[How far can osos grow on a 4G mono](../issues/initial-research/0005-how-far-can-osos-grow-on-a-4g-mono-the-boot-code-s-size-test-and.md).

Two consequences worth stating plainly:

- **A stock image has 236 bytes of slack before `aupd`**, whose 512-byte leading block sits immediately after `osos` at
  `0x35B600`. This said 748 until 2026-12-03, counting that block as free. The
  room this device shows exists because the third-party loader relocated `aupd` to `0x367800`, so any growth
  budget has to be measured against a stock image, not against this one.
- `aupd` is relocatable, and the loader proves it, but moving it still leaves it far short of a maximal osos, so
  keeping `aupd` whole caps growth tightly. Dropping its directory entry buys the full budget and gives up the
  vendor updater, which is a
  [Backup, refusal and restore promise](../issues/initial-research/0016-backup-refusal-and-restore-promise-for-a-disk-mode-device.md) trade.

## The 34.7 MiB tail is spoken for

Nothing usable lives past the last image: no archive magic (LZFSE, `kPK`, `BZh`, gzip, zlib), 78.6% of 4 KiB
blocks above 7.5 bits/byte entropy, no `0x55AA` in 71,166 sectors, no copy of osos, `aupd`, a FAT volume or the
MBR, and zero runs starting at `offset % 512 == 1` — so it is sector-written by the device while it runs. It is
not a RAM snapshot either: only 5,424 dwords fall in the SDRAM range, below the random baseline.

**No directory entry points at it and it is not free space.** What it actually is remains unidentified; the
unexamined lead is storage-cache data, which a read-only sampling pass on a live device would settle cheaply.
Either way the ceiling is 5.2 MiB from image start, so nothing is gained by touching it.

## Checksums: no signature, and a writer here already had to recompute one

Plain 32-bit byte sum, wrapping at 2³², per image. At base `0x200` the stored osos checksum `0x12a7e46e`
reproduces exactly, which for a loader-modified image means the previous writer recomputed it — matching the
documented replace-image procedure (write image, zero the remainder, set new length and new byte sum). There is
no signature on this generation, so nothing rejects a bad image at boot: the only guard is the boot loader's
byte-sum test, and a wrong length or sum is a non-booting iPod that must be recovered by rewriting. See
[Write and recovery](../issues/initial-research/0006-write-and-recovery-how-a-patched-image-gets-onto-a-4g-mono-and-h.md).

## The device already carries a Rockbox chain loader

`entry = 0x357000` is non-zero, which on the 5.5G means an added boot loader is present, and past it sits one in
the flesh: `Loading Rockbox...`, `Loading original firmware...`, `Loading Linux...`, `/linux.bin`, `.rockbox`,
`Can't load apple_os.ipod:`, `Can't load rockbox.ipod:`, `Hold switch on!`, `No RetailOS detected`. It matches
released Rockbox 4.0 loader code byte-for-byte, and it boots Apple's OS **by filename from the FAT volume** —
which is why installing a patched `osos` underneath it would never run. Details and the resulting policy:
[Rockbox coexistence on disk-mode models](../issues/initial-research/0008-rockbox-coexistence-on-disk-mode-models-what-the-loader-owns-and.md).

## What the firmware cannot do, and what the database already carries

Searched the osos image: `iTunesDB` present (2 hits, first at image offset `0x170b68`), `Composer` 5, `Podcast`
37, `BPM` 1. **Absent entirely: `Album Artist`, `AlbumArtist`, `AART`, `MPAA`, `sort`, `Grouping`,
`Compilation`, `SoundCheck`, `Normalization`.** The browse vocabulary present is `All Artists`, `Albums`,
`Shuffle Songs` and per-language translations; `Music > Composers` does exist. EQ strings are the 2004 preset
set — `Bass Booster`, `Bass Reducer`, `Treble Booster`, `Treble Reducer` — with no sign of per-band control.
Both `PP5020` and `PP5022` appear, so one osos carries drivers for two silicon revisions.

Read that narrowly. It says the *firmware* has no album-artist field, string or sort key; it does not say the
data is missing. The database on this iPod carries **album artist (mhod kind 22) on all 5,500 tracks** and
**sort album artist (kind 29) on 5,368**, which Apple's importer skips because the kinds are above its ceiling
of 17. Album Artists is therefore a firmware patch with no host-side work:
[`docs/device-itunesdb-census.md`](device-itunesdb-census.md).

## To re-run

```sh
swift tools/probe_firmware_partition.swift /dev/rdiskN --dump ~/ipod-research/4g-mono
```
