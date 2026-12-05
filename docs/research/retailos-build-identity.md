# Research: which RetailOS build is on the attached 4G mono, and where is the stock image

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> Nothing in this file is a design decision. The firmware decisions built on it are in
> [the RainbOS 4G firmware spec](../../docs/specs/rainbos-4g-firmware.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Ticket: [0004](../../issues/initial-research/0004-which-retailos-build-is-on-this-device-and-where-is-the-matching.md).
Evidence session, 2026-11-26. Device dump `~/ipod-research/4g-mono/firmware_partition.bin`
(41,094,144 bytes). Stock reference `~/ipod-research/4g-mono/stock/Firmware-4.3.1.1` — **outside the
repo**, it is Apple's firmware.

## Answer

The device runs **Apple RetailOS 3.1.1 for the iPod 4th-generation mono, FamilyID 4 / UpdaterFamilyID
4 and 10**, and the stock image is obtainable. The dump is **byte-for-byte identical to Apple's stock
`Firmware-4.3.1.1`** from offset `0x000000` to `0x35B600`, apart from seven rewritten dwords in the
image directory at `0x4210`–`0x4247`, and its `aupd` section is identical too (1,086,536 bytes, merely
relocated). The first divergence from stock is partition `0x35B600` = `osos + 0x357000` = the appended
Rockbox chain loader.

The mismatch recorded in the spike was **our fault, not the device's**: the research repo analysed
Apple's image with its first 2,048 bytes chopped off.

```
stock Firmware-4.3.1.1        4,607,488 bytes  SHA-256 5b5ce4e560ce03859a2ec30ca7f36ada01dd68e15ce0ca62b3bf847158378d58
stock[0x800:]                 4,605,440 bytes  SHA-256 9c959c47dbc17f78a65936c5461749c71af39f36744033881c981ce39cb872ca  <-- the repo's "4,605,440 / 9c959c47…"
```

Verified by hashing `stock[0x800:]` and by 13 independent string anchors: **every offset published in
`iPod-classic-firmware-research/specs/iPod_4th_Gen_Mono_{4,10}_3_1_1.md` is `+0x800` from the true
monolithic-image coordinate**, at every address tested from `0x17F40` to `0x32D3E4`. Their "ARM Code
Start 0x0" is Apple's byte 2048.

## Build identity and the stock file

| Field | Value |
|---|---|
| IPSW | `iPod_4.3.1.1.ipsw` / `iPod_10.3.1.1.ipsw`, ZIP member `Firmware-{4,10}.3.1.1`, timestamped 2006-08-02 |
| Monolithic image | **4,607,488 bytes = `0x464E00`**, SHA-256 `5b5ce4e5…378d58` |
| manifest.plist | `BuildID` = `VisibleBuildID` = **51,478,528 = `0x0311_8000`** (high bytes read as 3 / 1 / 1 → retail 3.1.1), `FamilyID` 4 |
| FamilyID 4 vs 10 | `iPod_10.3.1.1.ipsw` declares `identicalToUpdaterFamily = 4`, `DisplayInAbout false`. Its payload hashes **identical** to `Firmware-4.3.1.1`. **One target profile covers both.** |
| Device | matches that SHA-256 wherever it can still be measured, i.e. everywhere the loader has not touched |

Stock image layout, in coordinates that are **both** the stock file offset and our firmware-partition
offset (the partition begins at the image's byte 0):

```
0x000000  '{{~~' STOP banner, Copyright(C) 2001 Apple Computer, Inc.
0x000100  ']ih['  dir field 0x4000, block 0x200, format version 3
0x004200  '!ATA' directory, 40-byte entries
0x004600  osos   len 0x356F14  -> ends 0x35B514   addr 0x10000000  entry 0  chksum 0x1259ef03  vers 0x500b
0x035B800 aupd   len 0x109448  -> ends 0x464C48   addr 0x10000000  entry 0  chksum 0x0bb890b3  vers 0x500b
0x0464E00 end of image (440 bytes of slack after aupd)
```

**Stock headroom between Apple's code end and `aupd` is 236 bytes (`0xEC`), not 50 KiB.** `aupd`'s directory
offset `0x35B600` is its 512-byte leading block, which ends where its data starts at `0x35B800`; this line first
said 748 bytes by measuring to the data. Corrected 2026-12-03 in ticket 0032. Everything
the spike measured as headroom was bought by the previous writer moving `aupd`, not free space Apple
left. (Ticket 0005 owns the size limit; this is input to it.)

## The checksum, settled two ways

It is a **plain sum of the image's bytes, wrapped to 32 bits**, over the declared length at
`0x200 + devOffset`. Confirmed independently on stock and on the device:

```
stock  osos: byte sum over 0x356F14 at 0x4600 = 0x1259ef03 == stored 0x1259ef03
device osos: byte sum over 0x363130 at 0x4600 = 0x12a7e46e == stored 0x12a7e46e
```

The device's number over the *stock* length is also `0x1259ef03` — a second, independent proof that
Apple's whole osos body on this device is untouched.

`aupd`'s field `0x0bb890b3` is **not** a byte sum of its bytes (it is encrypted, mean byte 127.5; and
the field is identical in stock and device). So the updater's checksum cannot be recomputed from what
we can read. Harmless while we leave `aupd` alone, but an injector must not assume it can recompute
every field it moves.

## `osos` length, and where a 584-byte gap actually comes from

* Stock `osos` length is **`0x356F14` (3,501,844)**, not `0x356DB8`. Apple records it twice: the `!ATA`
  entry at partition `0x4210`, and inside the image header — a three-word block `[0x100, 0xEC,
  0x356F14]` at `osos + 0xE0`.
* Stock `entry` is **`0`**. `entry = 0x357000` is not "4 KiB-aligned Apple code end" — it is the
  Rockbox loader's entry point, chosen as the next 4 KiB boundary above Apple's real end. Apple's end
  is not 4 KiB aligned.
* The gap is therefore **236 bytes (`0xEC`)**, not 584 — and Apple's own header word at `osos + 0xE4`
  *is* `0xEC`, i.e. Apple stores the pad-to-4-KiB count itself. Content, identical in stock and on the
  device: a `55 AA 55 AA` marker exactly at the declared end `osos + 0x356F14`, zeros from
  `0x356F18`, and a trailing little-endian word `0x00357008` at `osos + 0x356FFC`. All of it sits
  **outside** the checksummed length. Nothing of Apple's code lives there.
* The `0x356DB8` figure came from back-solving the research repo's truncated `4,605,440`; the exact
  match was arithmetic coincidence.

## Exactly what the previous writer changed

Directory only, plus an appended loader and a relocated `aupd`. Seven fields:

| Field | Stock | Device |
|---|---|---|
| `osos` length | `0x356F14` | `0x363130` (runs to the loader's end byte) |
| `osos` entry | `0` | `0x357000` |
| `osos` chksum | `0x1259ef03` | `0x12a7e46e` (correctly recomputed — it boots) |
| `osos` +`0x24` | `0x048D0040` | `0xFFFFFFFF` |
| `aupd` +`0x08` | `0` | `1` |
| `aupd` devOffset | `0x35B600` | `0x367800` |
| `aupd` +`0x24` | `0x048D0040` | `0x10000000` |

The image now ends at `0x470E48`, i.e. **49,664 bytes (`0xC200`) past the stock image end**, and the
device boots. That is evidence the tail can be grown into — but the spike measured that tail as 88.5%
non-zero, so treat the reason it works as unresolved. Two of the seven changes are Apple's, not the loader's:
3.1.1 sets `aupd`'s `+0x08` to 1 and its `+0x24` to `0x10000000` after the first boot of a fresh image, measured
2026-12-03 in [write and recovery](write-and-recovery-path.md#apples-original-layout-and-the-aupd-move), which
also found that the running firmware never writes the bytes after a stock `aupd`.

## Version-identity signals actually available in a dump

1. **`iPod_Control/Device/SysInfo` on the mounted volume.** osos carries the generator, with keys
   `VisibleBuildID`, `BuildID`, `FamilyID`, `UpdaterFamilyID`, `OEMV`, `OEMID`, `SerialNumber` at
   `osos + 0x32CBxx`. The device writes its own build identity into a plain file. No raw disk access,
   no privilege, no risk.
2. **PortalPlayer platform banner** at `osos + 0x20`/`+0x40`: `portalplayer`, `0.0`,
   `PP5020AF-05.00-PP07-05.00-PP07-05.00-DT`, `2003.10.30`, `(Build 04)`, `Digital Media Platform`,
   `Copyright(c) 1999 - 2003 PortalPlayer, Inc.`. A platform/SDK stamp, not a RetailOS version.
3. **Build-lab paths**: 22 hits for `c:\buildtools\MWSF2\Q22Firmware.proj\projectfiles\sandbox\noir\…`,
   e.g. `…\OpenSSL\crypto\rsa\rsa_lib.c`. Cheap build fingerprint.
4. **`vers = 0x500b`** is present on both images — and *identical in stock 3.1.1*. It is not a RetailOS
   version and discriminates nothing. Do not build a profile key on it.
5. **There is no literal version string in the image.** `3.1.1`, `1.3.1`, `Version 3`,
   `iPod Software` are all absent. The About screen formats `%d.%d.%d%s%d` from BuildID at runtime, so
   grepping a dump for a version is a dead end by construction.
6. **`PP5020` at `osos + 0x40`** (banner) and `PP5020`/`PP5022` adjacent at `osos + 0x170488`: one
   osos carries drivers for two silicon revisions, as the spike said.
7. **Warning — loader strings are not device identity.** `IPOD version: 0x%08x`, `No RetailOS
   detected`, `Model name: %s`, `Loading Rockbox...`, `portalplayer`, `RetailOS` all belong to the
   appended **Rockbox boot loader** (`/Volumes`-writing FAT code included) inside `aupd`-adjacent space
   at `0x3669xx`+. They describe the loader, not Apple's build.

## Can anyone else's offsets be used against this device?

**Yes — corrected, and only for this exact build.**

1. Subtract `0x800` from every `iPod-classic-firmware-research` 4G mono offset to get the
   monolithic-image / firmware-partition offset (`osos`-relative is that minus `0x4600`).
2. After that correction the device is byte-identical to stock below `0x35B600`, so **every corrected
   offset under partition `0x35B600` is valid on this device right now**. At or above `0x35B600` the
   space belongs to Rockbox.
3. Offsets do **not** survive a build change on the same model. Measured between `Firmware-4.3.1`
   (3.1) and `Firmware-4.3.1.1` (3.1.1) on this device's own model. The archive names these by updater
   family then version, so the leading `4` is updater family 4, not a product name, and the `.1` file is the
   one the IPSW manifest signs (`BuildID 51478528`, `FamilyID 4`). The `4.3.1` file has no manifest of its own
   locally; it is identified as the same product line by structure, carrying the same `!ATA` image directory
   with an `aupd` of identical length, and by carrying 88 of 120 sampled 64-byte blocks from the 3.1.1 image
   verbatim at shifted positions:

   | anchor | 3.1 | 3.1.1 | drift |
   |---|---|---|---|
   | `*** assertion failed: %s` | `0x17F40` | `0x17F40` | `0x0` |
   | `Small Speakers` | `0x17AA74` | `0x17BB44` | `+0x10D0` |
   | `#!#iTunesDB` | `0x173FF9` | `0x175165` | `+0x116C` |
   | `Main Menu` | `0x1B8472` | `0x1B954E` | `+0x10DC` |
   | `TrackCacheReadTask` | `0x1D4BB8` | `0x1D5DB4` | `+0x11FC` |
   | `AppleDRMVersion` | `0x32B7F8` | `0x32CA0C` | `+0x1214` |
   | `ATAWorkLoopIRQTask` | `0x32C134` | `0x32D3E4` | `+0x12B0` |

   The drift is **non-uniform** (0 … `+0x12B0`), so no single shift maps one build onto another.
   There is no such thing as "PP5020 offsets". This is survivable only because the installer patches a
   stock binary it can identify and never patches whatever the player holds, and because exactly one build
   per model is supported: see [Installer architecture](../architecture-installer.md).

**Cheapest proof, in order.** (1) Read `iPod_Control/Device/SysInfo` off the mounted volume and compare
`BuildID` to the IPSW manifest's `0x03118000` — one plain file read, and the build is named. (2) If the
volume is not there, byte-sum the dump's osos over the *candidate* stock length at partition `0x4600`
and compare to the stock binary's byte sum: one number, 3.5 MB, read-only, and it is a verdict.
(3) Only if you need more, diff the dump against the stock binary at identity offsets. Total cost of
the whole investigation: one 4.6 MB download and three Python passes.

## Obtaining stock images (b)

* **Apple: yes, at exact paths (corrected 2026-12-05).** Apple still serves the IPSWs, but only at
  bundle paths with a random suffix that can't be guessed; this note's first pass guessed paths on
  `appldnld.apple.com` and `downloads.apple.com` and found nothing. ipod-enhanced and Pixo Plus publish
  the paths ([other PortalPlayer projects](other-portalplayer-projects.md#stock-firmware-from-apple)).
  On 2026-12-05 all four answered 200, and `iPod_4.3.1.1.ipsw` downloaded from Apple hashed the same as
  our archive copy. The SHA-256 values below match the archive copies too:

  | IPSW | Model | Bytes | SHA-256 |
  | --- | --- | ---: | --- |
  | [`iPod_4.3.1.1.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2691.20060912.ipDcw/iPod_4.3.1.1.ipsw) | 4G mono, 3.1.1 | 2,952,848 | `576e05def7800e28cfd9a28ec36518964ab7a356f3b035e3fc223b0816be9ed9` |
  | [`iPod_10.3.1.1.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2692.20060912.pODcW/iPod_10.3.1.1.ipsw) | 4G mono Rev A, 3.1.1 | 2,952,859 | `b526ccf1c99406ee5863e2aba47d9a550699bfcab72c32cc97ec70137310070f` |

  `updates1.apple.com` and `firmware-mlbb004.updates1.apple.com` still resolve but answer nothing. The
  archive's README says IPSWs "were only available online during their life cycle", which these links
  show is not true of every one.
* **ipsw.me: no.** `api.ipsw.me/v4/devices` carries only iPod *touch* identifiers (`iPod1,1` …
  `iPod9,1`); its legacy `v3/firmwares.json` (9.6 MB) contains zero `iPod_<fid>.<ver>.ipsw` or
  `Firmware-*` entries. `ipsw.dev` catalogues only iPhone/iPad/Mac/AppleTV/Vision/HomePod.
  `ipsw.guide` does not resolve from here. None of the modern IPSW mirrors index PortalPlayer RetailOS.
* **Fallback mirror — Internet Archive item [`ipoddities_firmware_archive`](https://archive.org/details/ipoddities_firmware_archive)**,
  "the official iPoddities firmware archive", 172 files, live and verified this session:

  ```
  https://archive.org/download/ipoddities_firmware_archive/Firmware_Binaries/4%3A10%204g/Firmware-4.3.1.1
  https://archive.org/download/ipoddities_firmware_archive/IPSW/4%3A10%204g/iPod_4.3.1.1.ipsw
  https://archive.org/download/ipoddities_firmware_archive/IPSW/4%3A10%204g/iPod_10.3.1.1.ipsw
  ```

  4G mono builds present: `Firmware-4.3.0`, `-4.3.0.1`, `-4.3.0.2`, `-4.3.1`, `-4.3.1.1`, `-10.3.0.2`,
  `-10.3.1`. **3.1.1 is the newest stock 4G mono binary there** — which is the build on our device, so
  we are in the best case. The item also holds the whole PP-era set (1G, 3G, mini 1G/2G, 4G photo,
  5G, 5.5G, nano 1G, shuffle, Classic 6G/6.5G/7G, nano 3G–7G) plus every official **iPod Updater**
  (Mac and Windows, 2004-04-28 → 2006-06-28), whose `Contents/Resources/Updates/Firmware-<fid>.<ver>`
  is the same payload; `npm i -g ipod-updater-to-ipsw` repacks those into IPSWs and is the fallback
  route if the archive ever disappears.
* **Two cautions.** It is a third-party community archive, not Apple — we authenticate copies against
  the device ourselves (byte sum, then full diff) rather than trusting the source. And
  `iPod_4.3.1.2.ipsw` / `iPod_10.3.1.2.ipsw` on the same host come from `iPodCYUpdater2006-01-10`, a
  **Cyrillic-modified third-party updater**: never use those as a reference image. Stock 3.1.2 for this
  model may simply be unrecoverable.

## Consequences for the map

* The "no external offsets are trusted yet" caveat on ticket 0003 can be **closed** for this device:
  the build is named and matched byte-for-byte, and the research repo's offsets are usable after a
  `−0x800` correction below `0x35B600`.
* Target-profile image identity for 4G mono should be recorded as SHA-256
  `5b5ce4e5…378d58` / 4,607,488 bytes / `osos` `0x4600 + 0x356F14` / `aupd` `0x35B800 + 0x109448` /
  BuildID `0x0311_8000`, and **one profile covers FamilyID 4 and 10** — the "may cover both"
  guess in *Not yet specified* on the map is now confirmed, though other 4G builds (3.1 and below,
  present in the archive) are separate profiles.
* Patch budget must be read as **236 bytes of stock headroom** plus whatever relocating `aupd` buys,
  not 50 KiB of discovered slack. Ticket 0005's premise gets harder, not easier.
* A target profile needs a cheap identity probe that does not touch the raw disk: `SysInfo` on the
  mounted volume. That is worth carrying into ticket 0012.

### The complete 4G build list, with provenance verified

The archive folder is named `4:10 4g`: updater families 4 and 10 for the iPod 4G. File names are
`Firmware-<updater family>.<version>`, so the leading number is the updater family and never a product name.
Fetched from the item's own file listing and checked against the local copies on 2026-11-27 by md5:

| file | version | bytes | md5 verified against local copy |
|---|---|---|---|
| `Firmware-4.3.0` | 3.0 | 4,423,680 | not held locally |
| `Firmware-4.3.0.1` | 3.0.1 | 4,424,704 | not held locally |
| `Firmware-4.3.0.2` | 3.0.2 | 4,545,536 | not held locally |
| `Firmware-4.3.1` | 3.1 | 4,602,368 | yes |
| `Firmware-4.3.1.1` | 3.1.1 | 4,607,488 | yes |

`Firmware-4.3.1` and `Firmware-10.3.1` carry the same md5, and so do `Firmware-4.3.0.2` and
`Firmware-10.3.0.2`, which matches the 3.1.1 IPSW manifests (`identicalToUpdaterFamily = 4`).

**Updater family is updater plumbing, not hardware.** Within the 4G mono it routed different disk capacities to
different updater file locations while the firmware stayed identical, which is why the payloads hash the same.
Stated by the product owner from Apple's updater distribution; the shared md5s above are the local confirmation.
Nothing in a target profile keys on updater family.

**3.1.1 is the supported build.** It is the newest release in the folder, it is what the attached device runs,
and Apple's IPSW manifest signs it as `BuildID 51478528` (`0x03118000`), `FamilyID 4`. The earlier builds are
listed for identification only; nothing in this project targets them, under the one-build-per-model rule.
