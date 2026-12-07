# Research: how 3.1.1 finds a seek target in an M4A or M4B

> **Findings only.** Read by disassembly of the stock 3.1.1 image and measured in rainbow-emu on 2026-12-07.
> Nothing in this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0109](../../issues/features/0109-how-3-1-1-finds-a-seek-target-in-an-m4a.md). Coordinates as in
[the audiobook findings](mp4-audiobook-length.md): image offset `0` is file offset `0x4600`, and code executes at
the image offset through the memory controller's alias. Confidence is **M** (measured in the emulator), **V**
(verified by disassembly), **I** (inferred) or **G** (guess).

## Answer

**3.1.1 does not step through every sample before a seek target, and a deep seek is not slow.** The player looks
up each frame's file offset and size in a window of 5,120 frames that it keeps in RAM. When a seek, a resume, a
chapter jump or a scrub lands outside the window, it refills the window: it reads the window's 5,120 sizes straight
from `stsz` at the target's index, walks `stsc` from the first chunk to find the target's chunk, counting chunks in
a loop of 9 instructions that reads only the `stsc` entries, and reads `stco` straight at that chunk's index (V).
The only cost that grows with depth is that chunk loop. In rainbow-emu a refill 25 hours into a 26-hour 44.1 kHz
book takes 17 to 20 ms of CPU, against 6 ms one hour in, and a resume reads 87 KB of tables at any depth (M). Edit
lists play no part: 3.1.1 never reads `edts` (V, [ticket 0038](mp4-audiobook-length.md#edit-lists-are-skipped-v)).

A fast-seek extension is not worth building. The worst file found, one frame per chunk, which no Apple encoder
writes, costs 0.3 to 0.9 s per refill; files from `afconvert` (16 or 22 frames per chunk) should cost 30 to 60 ms at
25 hours (I).

## The frame lookup (V, M)

`0x141c4c` answers "where is frame N and how big is it" for the AAC decoder, once per frame (M: 168 calls in the
first 3 s of play). Its arguments are the player, the track, and the frame in `r3`; it writes the offset and size
through `r2` and a pointer on the stack. Its state is at `+0x534` (`r4`) in the object that `0x1250d4` returns for the
track:

| Offset from `r4` | Holds |
|---|---|
| `+0x8` | the block number of the window, `frame / 5120` |
| `+0xc` | the last frame asked for |
| `+0x10` | the window's first frame, `block × 5120 − 512` |
| `+0x14` | 5,632 file offsets (512 kept from the previous window, then 5,120) |
| `+0x5814` | 5,632 sizes, laid out the same way |
| `+0xb014` | busy flag: 1 while a refill is under way |

It compares the frame with the last one (`0x141c9c` to `0x141cc8`) and records a mode at player `+0x9611`: 2 when
the frame is the next one, 1 when it is behind, 0 when it is ahead by more than one.

- **Sequential play (mode 2).** When the frame reaches the window's end (`0x141ce8`), the last 512 entries move to
  the front (`0x141d18` to `0x141d30`) and the next block is filled.
- **A jump (modes 0 and 1).** When the frame is outside the window (`0x141d8c` to `0x141da4`), the block becomes
  `frame / 5120` (`0x141db0`, the divide at `0x348`) and is filled.

The fill is `0x13c178`. The decoder runs on the COP, and `0x13c178` checks the processor ID at `0x60000000`
(`0x133bf4`); on the COP it posts a message to the CPU (`0x14942c`) and the COP spins on the busy flag at
`0x141e04`. The CPU does the work in `0x11d038`, the same algorithm, and clears the flag at `0x11d460` (M: a write
watchpoint on the flag caught the CPU there). Both copies do this:

1. **Sizes.** Seek to `stsz + 0x14 + block × 20,480` and read the window's 5,120 sizes, 512 bytes at a time
   (`0x11d0c8` to `0x11d154`). A file with one fixed size skips this and fills the sizes with it (`0x11d094`).
2. **Chunk.** Read the first `stsc` entry, then loop over chunks from chunk 1, adding each chunk's frame count,
   until the count passes `block × 5120` (`0x11d1d4` to `0x11d238`). The loop reads the next 12-byte `stsc` entry
   only when the chunk number reaches it, so it reads as many entries as the table has before the target, usually
   one or two. The common path is 9 instructions per chunk.
3. **Start of the chunk.** Sum the sizes of the chunk's frames before the window's first frame, from `stsz` at the
   chunk's first frame (`0x11d270` to `0x11d300`), or multiply by the fixed size.
4. **Offsets.** Read `stco` at the chunk's index (`0x11d30c` to `0x11d344`), then walk the 5,120 frames, adding
   sizes and reading the next `stco` entry, 4 bytes after a seek, at each chunk boundary (`0x11d350` to
   `0x11d450`).

So `stsz` and `stco` are indexed directly. Only `stsc` is walked, and from the start each time, not from the current
position. Each `stco` read costs about 3,900 instructions through Apple's buffered file read (`0x141be0`, then
`apple_read` at `0xa34a8`), which matters only when chunks are small (M, from the one-frame-per-chunk book below).

The time to frame step before all this is `0x40006cfc` (from image `0x351ba8`), as
[ticket 0071](../../issues/features/0071-long-audiobooks-fix-in-the-emulator.md) found. The ALAC path was not traced;
the lookup uses only the track's sample tables, not the codec, so it is probably the same (I).

## Measured in rainbow-emu (M)

Stock 3.1.1, `rainbow-emu` at `4158e72` (the 0106 fix), on testlib's long audiobook set with three books rebuilt
for this ticket from `testlib m4b --hours 26 --rate 44100 --channels 2`. testlib's books have a single fixed frame
size, so their `stsz` holds no table; the rebuilt books give every frame its own `stsz` entry (16 MB for the 4.03
million frames) and keep the audio:

- **43 per chunk**: testlib's chunking, one second per chunk, 93,745 chunks.
- **43 per chunk with chapters**: the same with 26 one-hour chapters (`research/0052-audiobooks/chapters.py`).
- **1 per chunk**: every frame its own chunk, 4.03 million `stco` entries, the worst case.

Each run boots, resumes the book from a database bookmark, then either scrubs (Select, 120 wheel positions, which
moved Now Playing from 24:59:24 to 25:03:05) or presses Next to the next chapter. A tool on the rainbow-emu library
logged the fill's entry and exit (`0x11d038`, `0x11d468`), counted the chunk loop (`0x11d1d4`) and the offset loop
(`0x11d350`), and logged every ATA command from the device trace. "Steps" are virtual time at 72 million steps per
second of the run; a fill with no disk reads is close to its instruction count on the CPU. Fills that read the disk
include the wait for the drive.

| Event | Where | Chunk loop | Fill | Read by the fill |
|---|---|---|---|---|
| Resume, 43 per chunk | 1 h | 3,573 | 2.84 M steps, 39 ms | 48 commands, 173 sectors (87 KB) |
| | 12 h | 43,223 | 3.19 M, 44 ms | 48, 173 |
| | 25 h | 90,136 | 3.62 M, 50 ms | 49, 174 |
| Chapter Next, 43 per chunk | 0:30 to 1 h | 1,787 | 0.42 M, 5.9 ms | none |
| | 11:30 to 12 h | 41,437 | 0.79 M, 11.0 ms | none |
| | 24:30 to 25 h | 90,136 | 1.23 M, 17.0 ms | none |
| Scrub, 43 per chunk | 1 h | 3,811 | 0.42 M, 5.9 ms | none |
| | 12 h | 43,461 | 0.79 M, 11.0 ms | none |
| | 25 h, two windows | 180,629 | 1.23 M and 1.44 M, 17 and 20 ms | none |
| Resume, 1 per chunk | 1 h | 153,601 | 22.9 M, 318 ms | 87, 212 |
| | 12 h | 1,858,561 | 38.3 M, 532 ms | 87, 212 |
| | 25 h | 3,875,841 | 56.6 M, 786 ms | 87, 212 |
| Scrub, 1 per chunk | 1 h, 12 h, 25 h | as above, plus one window | 404, 574 and 863 ms | 83 commands, 83 sectors |
| Resume, testlib's fixed size | 25 h | 90,136 | 1.08 M, 15 ms | none |

The chunk loop costs 7 to 12 steps a chunk; the rest of a fill is the 5,120 sizes and offsets and one `stco` read per
chunk in the window. The chapter jump and the scrub read nothing from the disk because the tables were already in
Apple's file cache (below). Every jump landed: Next from 24:30 showed 24:59:25 4 s later, which is stock's display
lag of 0.043% that [ticket 0071](../../issues/features/0071-long-audiobooks-fix-in-the-emulator.md) fixed in the core.

### The resume reads the file from its start

A resume reads about 25 MB however deep it is, but not for the seek. After the fill, Apple's file cache reads the
file from offset 0 to about 24.9 MB in large requests (1,102 commands, 22 MB), interleaved with 32 KiB reads at the
play position, then about 0.9 MB at the play position (M). testlib's original 26-hour book, whose tables are 2 KB,
does the same, so it is the cache's policy for a file bigger than the cache, not the tables. For an `afconvert`
book (`ftyp`, `moov`, `free`, `mdat`) the cache therefore holds the tables and the book's first hours, which is why
the later jumps above read nothing. With real audio at 64 kb/s, 25 MB is about 52 minutes, so a book resumed
deep has only the minute or so read at the play position cached ahead of it; when the drive next has to spin up was
not measured, since testlib's frames are 7 bytes.

## On the real drive (I)

No 3.1.1 read speed for the 4G has been measured here. Rockbox's
[disk speed table](https://www.rockbox.org/wiki/DiskSpeed) gives the iPod 4G color (PP5020, the same controller as
the 4G mono) at 80 MHz reading 2.3 MB/s in 512-byte requests and 3.5 MB/s in 1 MiB requests, under Rockbox's PIO
driver. 3.1.1 uses READ DMA (command `0xc8`), so treat these as a floor.

| Event | CPU at 80 MHz | Table reads | Total with the drive spinning |
|---|---|---|---|
| Resume at 25 h, 43 per chunk | about 20 ms | 87 KB, 49 commands: about 40 ms plus one seek of about 15 ms (G) | under 0.1 s |
| Chapter jump or scrub at 25 h, tables cached | 17 to 20 ms | none | about 20 ms |
| Same, `afconvert` chunking (16 per chunk) | 30 to 60 ms (I: 252,000 chunks at 9 instructions, plus 320 `stco` reads) | none when cached | under 0.1 s |
| One frame per chunk at 25 h | about 0.9 s | 42 to 106 KB | about 1 s |

The fill never needs the drive to spin up on its own account when the tables are cached, and the tables are in the
first megabytes of an `afconvert` or iTunes file, which the cache reads first. A jump to audio that is not cached
needs the drive for the audio anyway, whether the file is short or long, and that spin-up (a second or two, as
[ticket 0077](../../issues/features/0077-gapless-playback-in-the-emulator.md) saw on the player) dwarfs the fill. The
development player runs flash storage, which does not spin up.

## If it were slow

It is not, for any file layout Apple writes. For the record, the fix would be small: keep the chunk number and
frame count at the window's start next to the window (two words at the state's end), and start the chunk loop
there when the new block is after it. That is about 20 instructions in `0x11d038` and the same in `0x13c178`, and it
would save at most the 17 ms measured at 25 hours, or most of the 0.9 s in a one-frame-per-chunk file. Files with
one fixed size and files with a single `stsc` entry could skip the loop altogether with a divide. Nothing would
need to fall back to a stock path for edit lists, since 3.1.1 ignores them.

## Not settled

- The ALAC path, by the same probe on an ALAC file (I above).
- The real drive's timings: one Now Playing resume at 25 hours of a long `afconvert` book on a hard-drive 4G,
  timed from Select to sound, would replace every estimate above.
- When the file cache next reads after a deep resume, with a book of real-size frames.
