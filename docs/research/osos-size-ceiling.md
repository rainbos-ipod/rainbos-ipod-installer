# Research: how far can a patched osos grow on a 4G mono

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> Nothing in this file is a design decision. The firmware decisions built on it are in
> [the RainbOS 4G firmware spec](../../docs/specs/rainbos-4g-firmware.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Ticket: [0005](../../issues/initial-research/0005-how-far-can-osos-grow-on-a-4g-mono-the-boot-code-s-size-test-and.md).
Session 2026-11-27, read-only; device dump vs stock `Firmware-4.3.1.1`/`-4.3.1`; capstone ARMv4 + literal scans.

## Answer

The ceiling is an address, not a disk gap. Apple's statically addressed data begins at `0x390000` (RAM
`0x10390000`), and osos runs at addresses equal to image offsets, so growth stops there. **Budget over a stock
image: `0x390008 − 0x356F14 = 233,716 bytes, about 228 KiB.** On this device about 180 KiB remains, because the
loader already spent 49 KiB. What a stock image can actually use is 236 bytes, because `aupd` sits immediately
after `osos` on disk, so the useful budget only appears once `aupd` is moved.

There is no boot-code length test. The comparison often described as one is a build-time assertion: both of its
operands are literals in the image, so it cannot fire at runtime. The limit is the layout, not a check.

## (a) the comparison that is not a gate

Reset vector `osos+0x000 → 0x1EC`. At `osos+0x268…0x284`, decoded from the raw words:

```text
0x268  e59f0078   ldr  r0, [pc, #0x78]   ; literal at 0x2e8 = 0x04356F10
0x26c  e59f1078   ldr  r1, [pc, #0x78]   ; literal at 0x2ec = 0x10390004
0x270  e1b00380   lsl  r0, r0, #7        ; strips a 25-bit tag, keeping low 25 bits
0x274  e1b003a0   lsr  r0, r0, #7
0x278  e1b01381   lsl  r1, r1, #7
0x27c  e1b013a1   lsr  r1, r1, #7
0x280  e1500001   cmp  r0, r1            ; 0x356F10 vs 0x390004
0x284  cb041604   blgt 0x1010A09C        ; GT, so never taken
```

Both operands come from the literal pool. `0x356F10` is stock `length − 4`, and `0x390004` is the statics start
plus 4, so the assertion reads `(len − 4) ≤ 0x390004` and was true by construction when Apple built it. Nothing
reads the `!ATA` directory length field and compares it to anything: the device's own copy of this code still
holds stock's `0x04356F10` while its directory `length` is `0x363130`, and it boots. So a patched length is not
rejected here, and there is no test to satisfy or fool.

Two consequences. Max legal `length` is `0x390008`, giving 233,716 bytes over stock. An earlier version of this
document reported 215,788 bytes (`len ≤ 0x38BA00`), which subtracted the `0x4600` image prefix twice: the two
operands of the `cmp` are in the same units, so no conversion is needed.

The layout limit itself still holds. **Zero** address literals sit in the slack `(0x35B514, 0x390000)`, while
**1,742** point into `[0x390000, 0x52F014)`. Writing there over live statics. A second assertion at
`osos+0x4AC/0x4B0` (`0x10390000`, `0x1452F014`) sizes that region at `0x19F014`, which is the statics extent.

## (b) `load = 0xffffffff`

Field `+0x24` (read as "load") is `0x048D0040` for both images in both stock builds — no hash, no address;
empty slots hold `0xFFFFFFFF`, which is what the loader left there. Added 2026-12-03: 3.1.1 itself rewrites this
word after the first boot of a fresh image, `0xFFFFFFFF` for `osos` and `0x10000000` for `aupd`, with `aupd`'s id
set to 1. See [write and recovery](write-and-recovery-path.md#apples-original-layout-and-the-aupd-move). The destination is
`+0x14 = 0x10000000`. RAM relocation is out: absolute linking, no relocation table, both images claim
`0x10000000`.

## (c) moving aupd

Cheap and proven: the loader moved it `0x35B600 → 0x367800` and the device boots. Only `devOffset` changes; the
512-byte pre-payload block and non-byte-sum checksum travel unchanged; that block was never rewritten while
osos grew 49,692 bytes, so it binds neither length nor content at boot.

The disk arithmetic, in partition offsets. A directory entry's `devOffset` is where the image's 512-byte leading
block starts, and its data follows at `devOffset + 0x200`; the byte sum covers the data only. Stock `osos` data
occupies `0x4600 … 0x35B514` and `aupd`'s leading block starts at `0x35B600`, so a stock image has `0xEC` =
**236 bytes** of slack. On this device `osos` data occupies `0x4600 … 0x367730` and `aupd`'s block sits at
`0x367800`, leaving `0xD0` = **208 bytes**. Corrected on 2026-12-03 in
[ticket 0032](../../issues/initial-research/0032-installer-core-on-the-command-line-build-write-verify-restore.md): this paragraph
first gave 748 and 720 bytes, measuring to `aupd`'s data and so counting its leading block as free. That block
belongs to `aupd`: the Rockbox loader moved it along with `aupd`, byte for byte. Growing `osos` to its ceiling puts
its end at `0x394608`, and `aupd` with its block is 1,087,048 bytes, so an intact `aupd` would run from `0x394800`
to `0x49DE48`.
The partition is 41,094,144 bytes, so there is room in principle, but `0x470E48` is where the device-owned tail
begins, so keeping `aupd` whole while growing to the ceiling means placing part of it in the region the device
writes while running. The choice is therefore `aupd` intact and inside today's bounds, or maximal `osos` with
`aupd` moved into or replaced from the tail, or `aupd` dropped and restored from a stock copy on the FAT volume
as the loader does with `apple_os.ipod`. That is a ticket-0016 decision, not a technical wall.

A lead worth recording: the device-owned tail starts exactly where `aupd` ends. Whether `aupd` or the updater
owns that region is untested, and it is the cheapest way to explain 34.7 MiB.

## (d) the tail: not free, not hibernation

17.3 MiB from `0x470E48` reads at entropy 8.00; `0x15B8000…0x2001000` at 5–7 with byte-pair alternation; the
rest alternates 4 KiB filled and zero blocks, 6,773 all-`0x5A`, 214 all-`0xFF`. **Not a RAM snapshot:**
the tail holds 5,424 dwords in `0x10000000…0x10400000` — fewer than 3.4 MiB of osos (5,487), under
random baseline (8,896); no 0x800 header at its start. Not filesystem either: zero `0x55AA` in 71,166 sectors,
and none of `Rockbox`, `FAT32`, `iTunesDB`. Zero runs start at `offset % 512 == 1`: sector-written,
device-owned, likely encrypted. Leave it: the ceiling sits 5.2 MiB from image start, so it buys nothing.

## (e) verdict

**228 KiB of address space over stock, 236 bytes of disk slack on a stock image, about 180 KiB here.** Code is
not scarce: iPodFirm's whole Album Artists feature is 3,688 bytes. Data is scarce, because the image length
pays for file bytes, so a per-track index must be allocated at runtime through Apple's allocator rather than
shipped in the image. Going past `0x390000` is mechanical but ugly: shift about 1,742 address literals plus the
layout constants, a scriptable relink affordable in 32 MiB of RAM, worth attempting only once 228 KiB is spent.
The cheaper question is whether payload needs to live in the image at all. That belongs to the firmware
effort; [the firmware spec](../specs/rainbos-4g-firmware.md) answered it on 2026-12-02 by loading extensions
into the heap, which leaves the image budget to the core.
In passing: `vers` **does** discriminate (`0x500A` = 3.1, `0x500B` = 3.1.1); `0x390000` here is not the
Classic's `0x39000000` GPIO base.

## Amended 2026-12-02: initialised data is in the image

The statics at `0x10390000` and above have initial values, and those values are inside the image. A scatter-load
table at `osos+0x203b8` copies `0xd96c` bytes from image offset `0x32de04` to `0x10390004` at start-up and
zero-fills the next `0xc8dc8` bytes, alongside some IRAM copies. The load addresses are fixed literals, so
appending code after the image end leaves them alone, which agrees with the device booting after the loader
grew `osos` by 49 KiB. A patch to initialised data edits the load image at `0x32de04 + (address − 0x10390004)`,
not the runtime address. Found while decoding the `TCmd` interpreter; detail in
[the TCmd findings](tcmd-bytecode.md#side-finding-initialised-data-is-a-copy-not-in-place).
