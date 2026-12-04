# Research: where Apple's heap goes at run time on RetailOS 3.1.1

> **Findings only.** Measured in rainbow-emu on 2026-12-03 with stock 3.1.1 and with the RainbOS core of
> [ticket 0033](../../issues/initial-research/0033-the-smallest-core-safe-boot-one-file-read-and-a-heap-report.md),
> on generated libraries, then on the development player with the same core on 2026-12-03. Decisions
> built on these findings belong in [the firmware spec](../specs/rainbos-4g-firmware.md) and in
> [ticket 0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md).

Coordinates as in [the run-time findings](osos-runtime-capabilities.md): offsets are image offsets, and code runs
at them through the alias at 0. Confidence is marked **V** (verified by running or disassembly) or **I**
(inferred).

## Answer

The 24.9 MB taken between the import and the first menu is the music read-ahead cache. Right after the import,
`0x31c9c` asks for 128 blocks of 256 KiB and takes as many as fit, while holding a 2 MiB allocation that it frees
afterwards, so the cache takes all of the heap but about 2 MiB. On 100 tracks it gets 95 blocks, 24.9 MB (V).
Once playback starts, the blocks hold the music files' bytes (V).

So free heap once the menus are up is 1.8 to 2.1 MB at every library size from 100 to 50,000 tracks, and a
larger library costs read-ahead instead: the import takes 342 bytes per track, one 256 KiB block for every 760 or
so tracks, and 50,000 tracks leave the cache 29 blocks (V).

Shuffle Songs costs about 74 bytes per track on top of a fixed 300 KB, all from the 2 MB the cache leaves. At
20,000 tracks it leaves 95 KB free. At 30,000 it returns to the main menu, and at 50,000 it does nothing, with no
message (V).

## On the development player

The core ran on the development player, written by the installer, on battery, with the player's own library of
5,500 tracks. It read `RainbOS\hello.txt` through Apple's file layer and wrote 14 samples over 7 minutes of
Shuffle Songs with no write errors. The player confirms the emulator (V):

| Point | Free heap on the player | Emulator |
|---|---:|---:|
| Parse driver starts | 27,247,000 | about 27.2 MB at every size |
| After the import | 24,484,060 | 25,114,256 at 5,000 tracks |
| First menu, 17 s | 1,999,816 | 2,018,068 at 5,000 tracks |
| Shuffle Songs playing | 1,207,068 to 1,212,152 | 1,345,676 at 5,000 tracks |

- The import took 2,762,940 bytes, 502 bytes per track. Generated tracks cost 342, because real tracks carry
  longer strings and more fields.
- Shuffle Songs took about 790 KB. The emulator's model, 305 KB plus 73.5 bytes per track, predicts 709 KB.
- Free heap stayed flat through playback, so nothing leaked over the run.
- `0x4000601c` read `0xe8b901ff` at the parse driver, as in the emulator.
- The safe-boot check read buttons `0x0` with nothing held and `0x1a` with Menu+Play held from the Apple logo
  (`0x18` plus Next, brushed by a thumb). The parse driver runs after the wheel driver has read the buttons, so the
  check needs no earlier site.

## Method

`rainbos-4g/core/measure_heap.py` builds a `testlib` library with a one-second silent MP3 per song, boots it in
rainbow-emu on board `0x00050013`, and probes the free-bytes word at `0x103ca088` at fixed points; the table below
is its output for each size. Allocations were named with rainbow-emu's `break_log` on the allocator entry
`0xd95b8`, its wrappers' returns `0xd97d4`, `0xd97b4` and `0xd95b4`, and free at `0xd915c`. The core's report,
written on the volume, agrees with the probes to the byte at the points both see.

## Where the heap goes at boot

On 100 tracks, in bytes free:

| Point | Free | Change |
|---|---:|---:|
| The parse driver `0xd31b4` starts | 27,247,000 | |
| The importer exits at `0xb7420` | 26,804,368 | −442,632 |
| `0x31c9c` holds a 2 MiB scratch allocation (`0x31cbc`) | 25,097,872 | −1,706,496, with buffers the import freed |
| The cache is filled (`0x31cd4`) | 193,812 | −24,904,060: 95 blocks of 262,144 and 4 bytes each |
| The scratch is freed (`0x31ce0`) | 2,290,968 | +2,097,156 |
| The menus are up, 10 s | 1,882,144 | −408,824 |

**The cache (V).** The parse driver calls `0x31c9c` at `0xd3458` once the import is done. It allocates the
`0x200000`-byte scratch at `0x31cb4`, then calls `0x49d40` with a block size of 0, which `0x49d64` turns into
`0x40000`, and a count of `0x80` from the immediate at `0x31cc8`. `0x49d40` allocates blocks until the count is
reached or an allocation fails, links each into an object at `0xb64` into the one the parse driver's argument points to, and
stores how many it got. Each block keeps `0x10` bytes for itself (I, from the usable size it records). `0x31cdc` then frees the scratch. Five seconds into
Shuffle Songs, ten of the blocks hold `ff fb 90 c0` at offset `0x10`, the header of an MPEG-1 Layer III frame
from the test files, so the blocks hold music read ahead from the disk. At 128 kbit/s, 24.9 MB is about 25
minutes of music.

## Cost per track

Free heap in bytes, stock 3.1.1. "Cache blocks" is the cache's size divided by 256 KiB. "Shuffle cost" is the
main menu less five seconds into Shuffle Songs.

| Tracks | At parse | After import | Import cost | Cache blocks | Main menu | Shuffle Songs | Shuffle cost |
|---:|---:|---:|---:|---:|---:|---:|---:|
| 100 | 27,247,000 | 26,804,368 | 442,632 | 95 | 1,873,248 | 1,560,880 | 312,368 |
| 1,000 | 27,247,000 | 26,493,260 | 753,740 | 94 | 1,824,148 | 1,445,588 | 378,560 |
| 5,000 | 27,247,000 | 25,114,256 | 2,132,744 | 88 | 2,018,068 | 1,345,676 | 672,392 |
| 10,000 | 27,247,000 | 23,401,828 | 3,845,172 | 82 | 1,878,236 | 838,396 | 1,039,840 |
| 20,000 | 27,247,000 | 19,984,272 | 7,262,728 | 69 | 1,870,088 | 94,860 | 1,775,228 |
| 21,000 | 27,247,000 | 19,638,516 | 7,608,484 | 67 | 2,049,008 | 200,232 | 1,848,776 |
| 22,000 | 27,247,000 | 19,301,536 | 7,945,464 | 66 | 1,973,972 | 52,200 | 1,921,772 |
| 25,000 | 27,247,000 | 18,271,820 | 8,975,180 | 62 | 1,992,944 | 120,132 | 1,872,812 |
| 30,000 | 27,247,000 | 16,559,960 | 10,687,040 | 55 | 2,116,340 | 115,772 | 2,000,568 |
| 50,000 | 27,247,000 | 9,718,344 | 17,528,656 | 29 | 2,090,080 | 2,089,980 | 100 |

- **The import** costs 342 bytes per track over a fixed 408 KB, linear from 100 to 50,000 tracks.
- **The cache** loses a block for every 760 or so tracks, as 256 KiB over 342 bytes predicts.
- **The main menu** has 1.8 to 2.1 MB free whatever the library size, because the cache adapts.
- **Shuffle Songs** costs 73.5 bytes per track up to 20,000 tracks, over a fixed 305 KB. Past about 21,000 the
  cost meets the free heap. At 22,000 and 25,000 it still plays, with 52 KB and 120 KB left. At 30,000 the screen
  returns to the main menu, which then lists Now Playing. At 50,000 the press does nothing, still 35 s later.

What Shuffle Songs keeps, by the caller of the allocator, net of frees, five seconds in on 5,000 tracks:

| Caller | Bytes | Blocks | Per track |
|---|---:|---:|---:|
| `0x121440` | 273,368 | 14 | fixed: one 256 KiB buffer and small ones, for playback |
| `0x9d768` | 271,992 | 202 | 54.4 |
| `0x9dbb0` | 40,040 | 2 | 8.0, two arrays of 4 bytes a track |
| `0x480b4` | 40,040 | 2 | 8.0, two arrays of 4 bytes a track |
| `0x3a5a8` | 40,016 | 1 | 8.0 |
| others | 6,729 | 50 | |

The total, 672,185 bytes, matches the probes' 672,392. `0x9d768` is in the list helpers at `0x9d2c0` to
`0x9dcxx`. Playing the whole library in order from Music > Songs costs about the same, 69.8 bytes per track
between 5,000 and 10,000 tracks against Shuffle's 73.5, so the cost is the Now Playing list of the whole library
rather than the shuffle itself. Opening the Songs list costs 8.1 bytes per track.

**During playback** on 5,000 tracks, free heap fell from 1,348,760 at 10 s to 1,315,060 at 41 s and then held at
about 1.31 MB to 61 s, sampled by the core.

## Other items from the run-time findings' list

The numbering is that of [the run-time findings](osos-runtime-capabilities.md#to-measure-on-hardware-or-in-an-emulator).

1. **Free bytes and the region table (V).** Above. The region table holds two regions, `0x103ca0a4` for
   `0x3bf4` bytes, the static region, and `0x10530d24` for `0x1acf2d4`. The second is the getter's `0x10530d20`
   and `0x1acf2e0` less the add-region step's alignment and end word, so the descriptor field the getter reads
   is zero, as assumed. The free list's head node at `0x103cdcb8` holds the first free block at `+4`, each block
   holds its size in its first word under the mask `0x3ffffffc` and the next block at `+4`, and the sizes sum to
   the free word exactly at every sample taken.
2. **The boot value of `0x4000601c` (V in the emulator).** Apple's own start-up writes it: 12 µs after reset it
   holds `0x1d00`, the total of the twelve task stacks that `0x5c4` sums into the descriptor at `0x40006000`
   and carves off the heap's front, as the run-time findings read. By the time the parse driver runs, Apple's
   copy of code into fast RAM has replaced it, and the core reports `0xe8b901ff` there, an instruction. The core
   puts the word in its report so the player can confirm the same; item 1 settles the heap start directly.
3. **The uncached alias.** Not reachable: rainbow-emu does not model caches.
4. **Disk DMA (V, half).** Apple reads and writes files with the controller's DMA commands: a 25 s first boot
   with the core issued 108 READ DMA (`0xc8`) and 158 WRITE DMA (`0xca`), against two PIO WRITE SECTORS (`0x30`), one IDENTIFY
   and five SET FEATURES. Whether `0x6696c` alone is enough before running loaded code needs the player.
5. **The file layer (V, partly).** It works from the interface task, the one that runs the parse driver and the
   click-wheel handlers. From the watchdog task, which wakes every 10 s at `0x159cdc`, an open took between 1 and
   10 s and the one write that finished returned −13. Open mode 2 creates a file or truncates it: a 20,000-byte file became
   986 bytes. Descriptors are a sequence number shifted left by 8 plus a slot. During playback of the one-second
   test files, opens failed now and then with −19 and −12 while the cache held many files. The whence encoding
   of seek is still unread.
6. **Which component takes most of the heap (V).** The read-ahead cache, above.
7. **Heap per track (V).** 342 bytes at import, 74 more for Shuffle Songs, above.
8. **The test and statistics screens.** Not tried: the core adds no menu items yet, and the screens get their
   numbers from the statistics getter `0xd7994`, a stub that returns zero, so they would show less than the
   report.

Also found while building the core: the click-wheel driver keeps the held buttons at `0x10419c6c`, set by the
wheel interrupt at `0x149638` from bits 8 to 12 of the wheel status, Select 1, Next 2, Previous 4, Play 8 and
Menu 0x10. They are valid when the parse driver starts, 0.13 s after reset in the emulator, and holding Menu and
Play from reset changes nothing else about the boot (V).

## Not settled

- **How the cache behaves with real music.** The test files are one second long, so each block holds a whole
  file and the cache holds dozens of open files; real tracks of several megabytes span many blocks.
- **What fails when Shuffle Songs runs out**, and whether playing from Songs fails the same way.
- **The cache's request on flash storage (2026-12-04).** The request is `mov r2, #0x80` at `0x31cc8`,
  and `0x49d40` stores the blocks it got at `+0xc` in the cache object, the first word of the parse driver's
  argument plus `0xb64` (V). Read-ahead takes `min(file remaining, cache capacity)` at `0x319a0`, with the capacity
  summed from the cache's free list by `0x6dab8`, so nothing assumes a block count (V). The IDENTIFY reply is freed
  before the parse driver runs, but the ATA device object at `*0x1041fb90` keeps the model at `+0x13` and the
  firmware revision at `+0x3b` (V). [Ticket 0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md)
  asks for 32 blocks on flash: on 100 tracks the menus then have 18.4 MB free, and Shuffle Songs plays on 30,000
  tracks with 5.6 MB left (V, in the emulator). On the development player the library plays with 32 blocks, but two
  AAC files over 8 MiB restarted it, on battery and on external power, and play with Apple's cache (V). Its battery
  shuts it down on spikes in draw, so the core keeps Apple's request until
  [ticket 0057](../../issues/initial-research/0057-why-the-player-restarts-on-some-tracks-with-a-smaller-read-ahead-cache.md)
  is tested on a sound battery.
  Seeking past the cached part of a large file returns the emulator to the main menu, on stock too.
