# Spike: what the attached iPod 4G mono actually exposes

Device: iPod 4th generation mono, Click Wheel, FireWire-era, connected by USB-C 30-pin cable, mounted
as `PLAYLIST`, FAT32, `diskutil` reports 249.7 GB (a storage mod). Read via
`tools/probe_firmware_partition.swift`, which opens `/dev/rdisk5` read-only through Apple's
`authopen` and receives the descriptor over a socketpair. No chmod, no root, no write path.

Artifacts (kept out of git, they are Apple's firmware): `~/ipod-research/4g-mono/firmware_partition.bin`
(41,094,144 bytes, the whole firmware partition), `partition_header.bin`, and the probe source.

## The transport exists and needs no privilege games beyond one prompt

| Fact | Value |
|---|---|
| Firmware partition | MBR entry 0, type byte `0x00`, start LBA 63, 80,262 sectors = **39.2 MiB**, absolute offset `0x7e00` |
| FAT32 volume | MBR entry 1, start LBA 80,325 |
| macOS visibility | `diskutil list` shows only `disk5s2` (the FAT32 volume); the firmware slice is invisible but readable |
| Partition header | banner `{{~~  /-----\   ` at 0x000, magic `]ih[` at 0x100, dir field `0x4000` at 0x104, format version **3** at 0x10A |
| Block size | **512**, so the image directory is at partition offset `0x4200` (dir field + one sector) |
| Image base | **0x200 (512)** — confirmed because the osos byte-sum at base 0x200 reproduces the directory checksum exactly |
| osos load address | `0x10000000` — the same SDRAM base as the 5.5G |

So the disk-mode transport that the Classic track can never use is fully available on modern macOS:
find MBR entry 0, `pread` it, parse the `!ATA` directory. **One caveat found the hard way:** `pread` on a
raw device short-reads (a 3.4 MB request returns nothing); reads must be chunked (~1 MiB).

## Two images, not three

```
[0] osos  dev=!ATA devOffset=0x4400 len=0x363130 addr=0x10000000 entry=0x357000 chksum=0x12a7e46e vers=0x500b load=0xffffffff
[1] aupd  dev=!ATA devOffset=0x367800 len=0x109448 addr=0x10000000 entry=0x0     chksum=0x0bb890b3 vers=0x500b load=0x10000000
```

**There is no `rsrc` image on this model.** On the 5.5G, `rsrc` is a 5 MB FAT12 volume holding fonts and
video-core programs, and moving it is what buys the extra patch room. Here resources live inside osos and
the only other image is the encrypted `aupd` updater. The 5.5G "move rsrc" escape hatch does not exist.

## The headroom is about 50 KiB, and this device has already spent it

- osos begins at partition offset `0x4600` (= base 0x200 + 0x4400) and `portalplayer` sits at osos+0x20,
  exactly as documented for the PortalPlayer era.
- `entry = 0x357000` is **non-zero**, which on the 5.5G means "an added boot loader is present". The
  region past that offset contains a Rockbox chain loader: `Loading Rockbox...`,
  `Loading original firmware...`, `Loading Linux...`, `/linux.bin`, `.rockbox`,
  `Can't load apple_os.ipod:`, `Can't load rockbox.ipod:`, `Hold switch on!`, `No RetailOS detected`.
- Free gap between Apple's code end (`0x4600 + 0x357000`) and `aupd` at `0x367800`: **`0xc448` = 50,248
  bytes.** The loader occupies `0xc378` = 50,040 of it, leaving **0xd0 = 208 bytes** on this device.
- **The 34.7 MiB tail past the last image is not free space.** It is 88.5% non-zero (32,246,794 of
  36,437,944 bytes), 8704 sampled 4 KiB blocks with only 3.7% all-zero, starting non-zero at offset 0.
  That is a hibernation image area (the 4G mono has 32 MB of SDRAM), and no directory entry points at it.
  Anyone treating "used ends at 0x470c48, partition is 39 MiB" as 34 MiB of headroom will corrupt it.

Consequence for design: the patch budget on this model is tens of kilobytes, not Reprise's 960 KiB
payload reservation, and the obvious-looking free tail is spoken for.

## Checksums: no signature, and a writer here already had to recompute one

Plain 32-bit byte sum, wrapping at 2^32, per image. At base 0x200 the stored osos checksum
`0x12a7e46e` reproduces exactly, which for a loader-modified image means **the previous writer
recomputed the sum** — matching the documented replace-image procedure (write image, zero the remainder,
set new length and new byte sum). There is no signature on this generation, so nothing rejects a bad
image at boot: the only guard is the boot loader's byte-sum test, and a wrong length or sum is a
non-booting iPod that must be recovered by rewriting.

## Which build is this: unresolved, and the mismatch matters

`vers = 0x500b` on both images. The dumped osos does **not** match the research repo's documented 4G mono
RetailOS 3.1.1 (their spec says a 4,605,440-byte binary, SHA-256 `9c959c47…`; every reassembly of the
dumped images yields something else). The strong hint is that Apple's code length recorded in `entry`
(`0x357000`, 4 KiB aligned) is 584 bytes past the real stock length, which would make the stock file
`0x4400 + 0x356db8 + 0x109448 = 4,605,440` bytes — exactly the documented size, i.e. **the dump is a
3.1.1 image whose length field was rewritten by the loader**, with a few hundred bytes of alignment
padding to confirm. Until a stock image is compared byte-for-byte, no address from anyone else's
research can be trusted on this device.

## Strings: what this firmware cannot do

Searched the osos image. `iTunesDB` present (2 hits, first at osos+`0x170b68`). `Composer` 5,
`Podcast` 37, `BPM` 1. **Absent entirely: `Album Artist`, `AlbumArtist`, `AART`, `MPAA`, `sort`,
`Grouping`, `Compilation`, `SoundCheck`, `Normalization`.** The browse vocabulary present is
`All Artists`, `Albums`, `Shuffle Songs`, plus per-language translations.

`Album Artist` is not a hidden feature waiting to be switched on: there is no field, no sort key, and no
string for it. Any Album Artists feature on this model is a metadata project that starts upstream of the
firmware, in what the sync app writes — which is why it is a viability milestone and not the first patch.

EQ strings that *are* present: `Bass Booster`, `Bass Reducer`, `Treble Booster`, `Treble Reducer` — the
2004-era preset EQ, with no sign of per-band control.

Both `PP5020` and `PP5022` appear in the image, so one osos carries drivers for two silicon revisions:
evidence that the silicon-family axis is real even when profiles are per-model.

## Read-only status

Nothing was written to the device; the probe has no write path. To re-run:

```sh
swift tools/probe_firmware_partition.swift /dev/rdiskN --dump ~/ipod-research/4g-mono
```
