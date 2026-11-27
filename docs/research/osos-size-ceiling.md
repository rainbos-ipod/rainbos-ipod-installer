# Research: how far can a patched osos grow on a 4G mono

Ticket: [0005](../../issues/0005-how-far-can-osos-grow-on-a-4g-mono-the-boot-code-s-size-test-and.md).
Session 2026-11-27, read-only; device dump vs stock `Firmware-4.3.1.1`/`-4.3.1`; capstone ARMv4 + literal scans.

## Answer

The ceiling is an **address**, not the gap before `aupd`: **`0x390000`**. osos runs at addresses equal to
*monolithic-image* offsets (1,973 pc-relative literals hold image-offset addresses, one the `0x1000xxxx`
alias), so its payload owns RAM `[0x4600, 0x4600+len)` and must stop where Apple's static data area starts:
`0x390000`.

Stock length `0x356F14` (ends `0x35B514`) → max legal length **`0x38BA00`** → **budget over stock `0x34AEC`
= 215,788 bytes (210.7 KiB)**; **166,096 bytes** left on this device (`len 0x363130`). Measuring the disk
chain `osos → aupd → tail` instead gives 208 bytes, which is a different quantity: how much room the loader
left, not how much the boot code permits.

## (a) the size test, found

Reset vector `osos+0x000 → 0x1EC`. At `osos+0x268…0x284`: two literals, each masked by `lsl/lsr #7` (strips a
25-bit tag), `cmp r0,r1`, `blgt 0x3B604` — no return. Literals `osos+0x2E8/0x2EC` = `0x04356F10`,
`0x10390004`, i.e. **(len − 4) ≤ 0x390000 + 4**, the first per-build (3.1.0: `0x04355B70`), the second
identical in both builds, so a layout constant. A second copy (`osos+0x4AC/0x4B0`: `0x10390000`,
`0x1452F014`) sizes that region at `0x19F014`, asserting (line 231) end ≤ limit. The 4G analogue of the 5.5G
`0x800004` test — **3.56 MiB, not 8 MiB**, unrelated to the 32 MiB of SDRAM. No code reads the `!ATA` directory
(no literal near `0x4200…0x4250`).

**Zero** address literals sit in `(0x35B514, 0x390000)` (the slack is empty); **1,742** point into
`[0x390000, 0x52F014)`. Crossing it overwrites live statics: honour `len ≤ 0x38BA00`, not `0x390008`.

## (b) `load = 0xffffffff`

Field `+0x24` (read as "load") is `0x048D0040` for both images in both stock builds — no hash, no address;
empty slots hold `0xFFFFFFFF`, which is what the loader left there. The destination is
`+0x14 = 0x10000000`. RAM relocation is out: absolute linking, no relocation table, both images claim
`0x10000000`.

## (c) moving aupd

Cheap and proven: the loader moved it `0x35B600 → 0x367800` and the device boots. Only `devOffset` changes;
the 512-byte pre-payload block and non-byte-sum checksum travel unchanged; that block was never rewritten
while osos grew 49,692 bytes, so it binds neither length nor content at boot. Space, not permission, blocks
us: grown osos ends at `0x390000`, leaving 921,160 bytes to the current `aupd` end (`0x470E48`) against
`aupd`'s 1,087,048 — 165,888 short. Keeping `aupd` therefore caps growth at 208 bytes; the full
210.7 KiB needs its directory entry dropped, restoring from a stock copy on the FAT volume (cf. the loader's
`apple_os.ipod`) — a ticket-0016 trade.

## (d) the tail: not free, not hibernation

17.3 MiB from `0x470E48` reads at entropy 8.00; `0x15B8000…0x2001000` at 5–7 with byte-pair alternation; the
rest alternates 4 KiB filled and zero blocks, 6,773 all-`0x5A`, 214 all-`0xFF`. **Not a RAM snapshot:**
the tail holds 5,424 dwords in `0x10000000…0x10400000` — fewer than 3.4 MiB of osos (5,487), under
random baseline (8,896); no 0x800 header at its start. Not filesystem either: zero `0x55AA` in 71,166 sectors,
and none of `Rockbox`, `FAT32`, `iTunesDB`. Zero runs start at `offset % 512 == 1`: sector-written,
device-owned, likely encrypted. Leave it: the ceiling sits 5.2 MiB from image start, so it buys nothing.

## (e) verdict

**210.7 KiB from stock, 162.2 KiB here**, ample for a patch set — the Rockbox loader alone is 48.5 KiB. More is mechanical: shift ~1,742 literals plus three layout constants and the probe at `osos+0x350`
— a scriptable relink, affordable in 32 MiB of RAM; worth it only once 210 KiB is spent. In passing: `vers`
**does** discriminate (`0x500A` = 3.1.0, `0x500B` = 3.1.1); `0x390000` here is not the Classic's `0x39000000`
GPIO base.
