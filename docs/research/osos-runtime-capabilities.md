# Research: what RetailOS 3.1.1 offers code loaded at run time

> **Findings only.** Measured read-only by static disassembly of the stock 3.1.1 image on 2026-12-02, and true
> whatever is built on them. The decisions they informed are in
> [the firmware spec](../specs/rainbos-4g-firmware.md) and
> [ticket 0029](../../issues/initial-research/0029-direction-for-the-ipod-4g-firmware-effort.md).

Image: `~/ipod-research/4g-mono/stock/Firmware-4.3.1.1`. Coordinates as in
[the hook-site map](album-artists-hook-sites.md): image offset `0` is file offset `0x4600`, and runtime address is
`0x10000000` plus image offset. Every offset below is an image offset. Confidence is marked **V** (verified by
disassembly), **I** (inferred) or **G** (guess).

## Answer

Loading code from the data volume at run time looks feasible, and nothing found stands in its way. The firmware
has a path-based file layer and an existing read-whole-file routine, one heap of about 26.8 MiB, and no protection
against executing from it. Apple's own code also runs from RAM, so a loader can rewrite any instruction at run time,
which is what makes hooks from a loaded file possible. What a static read cannot give is how much of that heap is
free once the library is loaded.

## RAM

- **32 MiB of SDRAM at `0x10000000` (V).** The reset path at `0x1F0` sets a size code that `0x508` decodes through
  the table at `0xDC8`, slot 7, to `0x2000000`.
- **One heap of about 26.8 MiB (V code, I numbers).** Its base is the end of Apple's statics, `0x10390000` plus
  `0x19F014`, aligned to `0x1052F020` (`0x350`), with twelve task stacks totalling `0x1D00` bytes carved off the
  front (`0x5C4`, `0x4B4`, table `0xD98`). The getter at `0x87984` yields start `0x10530D20` and size `0x1ACF2E0`,
  assuming a descriptor field the code never initialises reads zero.
- **The allocator (V).** The region is handed over once, at `0x8C518` through the add-region function `0xD79B4`.
  It is one first-fit free list, head `0x103CDCB8`, with control block `0x103CA084` holding free bytes at `+4`, the
  allocation count at `+0xC` and up to three regions at `+0x10`, table `0x103CDCA0`. A static `0x3C00`-byte region
  at `0x103CA0A0` joins on first allocation (`0xD95EC`). The space tag passed to the allocator does not select an
  arena; it reaches free only through realloc (`0xD95B8`). This pass read a flags value of 1 as the request to
  zero-fill, which disagrees with [the hook-site map](album-artists-hook-sites.md), where blocks are zeroed when the
  tag is not 1 and the `mov r1,#4` in the database wrappers is read as a space tag. Which argument is which needs
  one more look at `0xD95B8` before anything relies on zeroed memory.
- **Two windows on the same RAM (I).** `0x10xxxxxx` and `0x14xxxxxx` appear to be cached and uncached views,
  since bit 26 is stripped at `0x480` and `0x87994`.
- **Free heap cannot be read statically.** The statistics getter at `0xD7994` is a stub returning zero, which is
  why the debug screen at `0x6EE84` says "not avail". Nothing allocates a large constant buffer, the largest being
  2 MiB at `0x31CB8`, so whatever takes most of the heap is sized at run time.

## File access (V)

| Function | Offset | Arguments and result |
|---|---|---|
| current volume | `0xA2B60` | returns the volume; 67 callers |
| stat | `0xA2DAC` | `(vol, path, statbuf)`, 0 on success; size is the word at `statbuf+0xC` |
| open | `0xA33D4` | `(vol, path, mode)`, mode 1 read, 2 write or create; descriptor ≥ 0 or a negative error |
| read | `0xA34A8` | `(fd, buf, len)`, bytes read; dispatches per filesystem through vtable `+0x24` |
| seek | `0xA3588` | `(fd, offset, whence)` through vtable `+0x38`; whence encoding unconfirmed |
| close | `0xA2188` | `(fd)` |
| fstat | `0xA2DB0` | `(fd, statbuf)` |

Paths are volume-relative with backslashes and no leading separator, as in `iPod_Control\Device\Preferences` at
`0x170C28`. A wrapper layer at `0x93974`, `0x939E0`, `0x938F8` and `0x938D4` takes a `{vol, path}` object instead.
`0x2BD1C` already does stat, allocate (`0x145F4`), open, read the whole file and close, which is the shape a loader
needs. FAT12/16/32 strings sit at `0x1706C0` and `APPLE_HFS` and `HFSPLUS` at `0x1D17C8` and `0x328638`, so both
filesystems are present (I). The descriptor lookup at `0x62D08` appears to take a lock, so file calls belong in a
task rather than an interrupt (I).

## Running loaded code

- **Nothing forbids it (I, strong).** Apple's code runs from the same `0x10xxxxxx` window as the heap, and the
  memory mapping set at `0x210`–`0x21C` grants code access.
- **A cache flush exists (V).** `0x6696C` sets bit 1 of `0xF000F044` and waits for bit 15 of `0x6000C000` to
  clear, matching Rockbox's `commit_dcache`. Cache setup is at `0x129DC4` and `0x11A6D8`. Rockbox also invalidates
  before fetching freshly written code; whether that is needed here is a measurement.
- **ARM state only (V).** There is no `BX` in `0x0`–`0x170000`, so the firmware never switches to Thumb, and code
  it calls into must be entered in ARM state. Virtual calls use vtables of offsets relative to the vtable
  (`ldr r2,[r1,#n]; add r2,r2,r1; mov pc,r2`), so any object handed to Apple's code must follow that layout.

## Code that could be removed

Very little, and nothing worth the proof it would take.

| Candidate | Size | Finding |
|---|---|---|
| PP5020 versus PP5022 drivers | none | The chip is read at `0x147D34`, compared with `"PP5020A "` and `"PP5022A "` at `0x16FE88` and stored at `0x1039DA10`, but both chips take the same path; no duplicated driver was found (V) |
| Memory statistics and test screens fed by the stub `0xD7994` | a few KiB | callers `0x2FF10`, `0x3ED00`, `0x6EED0`, `0xAF1C0`, `0xF3378`; probably dead (I) |
| "Unit Tests", "File Tests", "Memory Use" strings at `0x1B4ECC` | unknown | no references found, though resources may be reached by identifier (G) |
| OpenSSL, 22 source-path strings, code between `0x2D000` and `0x156000` | large | RSA-OAEP suggests DRM, so treat as live (G) |
| Localised string tables, about 15 languages, `0x177000`–`0x1B3000` | about 240 KiB | live through the Language menu |
| CJK fonts, `0x1E3A00`–`0x327000` | about 1.2 MiB | live for CJK text (I, bounds from font-name markers) |

Removing image bytes would only make room for code linked into the image; it adds no RAM.

## Track count

- **No 65,536-entry table (V).** The `0x40090`-byte object allocated at `0xB71B4` is a 256 KiB scratch buffer for
  one record plus a `0x90`-byte header. `0x4D208` refuses reads over `0x40000`, so 256 KiB bounds a single
  database record, not the library.
- **Track count is a word (V).** It is held at `mgr+0xA80` and the pointer array is allocated as `count*4` at
  `0xD33C0`, or `(count+1)*4` at `0x31340`; no halfword cap was seen on this path. Strings are capped at `0x1FE`
  bytes of UTF-16 at `0xB8968`. Per-track storage probably comes from list helpers at `0x9D2C0`–`0x9DCxx` with
  space tag 4 (I), so the practical limit is the heap.

Prior art suggests where to look. RepriseOS's pull request
[#101](https://github.com/RepriseOS/repriseos/pull/101), on the Classic's later firmware, reports Apple's heap
running out at about 35,000 tracks with artwork and a 65,535-track import cap from halfword counts in the media
lists, and recovers about 11 MB on flash storage mainly by sizing the disk block cache by drive type. Whether the
4G's run-time-sized heap consumer is the same cache, and whether its media lists count in halfwords even though
the import path above does not, are both open. Its
[#62](https://github.com/RepriseOS/repriseos/pull/62) fixes audiobooks stopping at 13h31m, where a 64-bit sample
time is compared through a sign-extended low word. That pattern is not in 3.1.1, which never reads edit lists;
see [the audiobook findings](mp4-audiobook-length.md).

## To measure, on hardware or in an emulator

1. Free bytes, the word at `0x103CA088`, after boot, after the library loads and during playback, and the region
   table at `0x103CDCA0`.
2. The boot value of `0x4000601C`, to confirm the heap start.
3. Whether `0x14xxxxxx` is an uncached alias.
4. Whether disk reads use DMA, and whether `0x6696C` alone is enough before running loaded code.
5. The whence encoding at `0xA3588`, and which tasks may call the file layer.
6. Which component takes most of the heap, and how much.
7. Heap used per track, as free bytes against library size.
8. Whether the test and statistics screens can be reached.

Measured in rainbow-emu on 2026-12-03, in [where the heap goes](heap-at-run-time.md): items 1, 2, 6 and 7, and
parts of 4 and 5. Most of the heap goes to the music read-ahead cache, which takes all but about 2 MiB after the
import.
