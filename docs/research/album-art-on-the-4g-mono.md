# Research: album art on the 4G mono

> **Findings only.** Measured on 2026-12-05 by static reads of the stock 3.1.1 image and by running it in
> `rainbow-emu` on a 100-track `testlib` library with one-second tracks. Experiments put a picture into RAM and
> ran a JPEG decoder on the emulated CPU; nothing was written to a player. The stubs and every command are in
> [`rainbos-4g/research/0050-album-art`](../../../rainbos-4g/research/0050-album-art/README.md), whose `run.sh`
> repeats them. The recommendations feed [ticket 0079](../../issues/features/0079-album-artwork-in-the-emulator.md)
> and [ticket 0080](../../issues/features/0080-album-artwork-on-the-player.md).

Answers [ticket 0050](../../issues/features/0050-album-art-on-the-4g-mono.md). Coordinates are as in
[the run-time findings](osos-runtime-capabilities.md): image offset `0` is file offset `0x4600`, code runs from the
alias at `0`, and RAM is at `0x10000000`. Screen positions are (x, y) from the top left, ranges inclusive.
Confidence is **V** (verified in the emulator or by parsing the data), **I** (inferred from disassembly or from
data dumps) or **G** (guess).

## Answer

1. **Now Playing draws straight into the screen bitmap**, and every draw pushes its rectangle to the LCD. The title,
   artist and album lines fill rows 39 to 86 across the width, x 2 to 158, and no free band on the screen is taller
   than 15 rows. A 48 x 48 picture at (4, 39) fits beside the three lines exactly, if the lines start at x 56
   instead of x 2. The emulator shows it (V); moving the lines is 0079's work (I).
2. **3.1.1 draws bitmaps of 2 bits a pixel**, four pixels a byte, the leftmost pixel in the top two bits, 0 white and
   3 black, each row padded to a multiple of 4 bytes. Resources (`BMap`) and the screen use the same layout, so
   Apple's blitter, `copybits` at `0xd6f6c`, copies such a picture with no conversion. A 48 x 48 picture took 12,000
   to 20,000 instructions (V).
3. **The art has to come from the music files**, because a 2004 database has no artwork database. Decoding a JPEG
   on the player costs about 6.6 KB of code and 13 KB of heap, but 17 million instructions for a 300-pixel cover and
   161 million for a 1,400-pixel one, so 0.2 to 4 s of CPU each time the album changes; it cannot decode progressive
   JPEGs at all, and PNG is worse. **Recommendation: the installer converts the art on the computer** into one file,
   `RainbOS\art\covers.bin`, of 576-byte pictures in the screen's own layout, and the player reads one picture and
   blits it.
4. **The free-heap margin for the artwork extension**: it allocates nothing after boot, keeping its buffers in
   `.bss`; free heap at Now Playing with it stays within 8 KiB of stock and never below 64 KiB because of it.

## How Now Playing draws

### The screen (V)

| What | Where | Finding |
|---|---|---|
| Frame buffer | `0x103cdcfc`, 5,120 bytes | 160 x 128 pixels, 40 bytes a row, 2 bits a pixel. A dump matches the emulator's LCD pixel for pixel, all 20,480 pixels |
| Screen bitmap | `0x103d0218`, 32 bytes | The bitmap every screen draw targets: `{base 0x103cdcfc, rowbytes 40, depth 2, shift 1, top 0, left 0, bottom 128, right 160}` |
| Display descriptor | `0x103d01f4` | Filled by `0x8d54c` at start-up: base at `+0x10`, width 160 at `+0x14`, height 128 at `+0x16` and `+0x18`, depth 2 at `+0x1a`, rowbytes 40 at `+0x1c`; the byte at `0x103cdcf8` is set to 1 |
| Push to the LCD | `0x3c8bc(bitmap, rect)` | Runs each draw listener in the bitmap's list. The screen's listener is `0xc3f7c` |
| LCD transfer | `0xc3f7c(?, rect)` | Sends the rectangle to the HD66753 one 8-pixel column group at a time, top to bottom: register `0x11` takes the address, register `0x12` the pixels, two bytes a group, through `0x147c08` (register select) and `0x147c64` (data), both on the bridge at `0x70003000` |

Drawing and pushing are one step: `copybits` calls `0x3c934` before it draws and `0x3c8bc` after, so whatever
reaches the screen bitmap through it reaches the LCD with no further call (I, from the code; the pushes below
follow every draw, V).

### Apple's drawing functions

| Function | Arguments | Finding |
|---|---|---|
| `0xd6f6c`, copybits | `(src bitmap, dst bitmap, src rect, dst rect, colour, colour, mode, clip rect)`, the last four on the stack | Clips both rectangles to the bitmaps' bounds and the clip. Mode 0 with equal depths copies through `0x461d8`; other modes go through `0x457e0`, which has eight transfer modes; a 1-bit source on a 2-bit target is expanded through `0x44330`, or `0x4424c` for sources up to 32 pixels wide (I). Argument order V from run-time dumps |
| `0x48350` | `(dst gc, src gc, src rect, dst rect)` | The graphics-context form: adds each context's origin (`+0x2c` x, `+0x30` y), takes the colours at `+0x11` and `+0x15`, the mode byte at `+0x10` and the clip at `+0x34`, and calls copybits with the bitmap at `[gc+0x1c]+4` (V). Draws Now Playing's icons |
| `0x470e8` | `(src gc, dst gc, src rect, dst rect)` | The same with the source first. On entering Now Playing it saves rows 19 to 127 of the screen into a 160 x 109 buffer (V) |
| `0xd7328` | | Draws text: copybits from 1-bit font strips at `0x272b3c` (rowbytes `0x188`) and `0x1d56c0`, the small font (V for the calls, I for the role) |
| `0xa4740` | | Fills a rectangle with a pattern, eight modes, reached through `0xd8360` (I) |

While Now Playing opens, the frame buffer is written only by `0x457e0`'s loops, `0x44ad0` through `memcpy` at
`0xe5a58`, and the fill `0xa4740` (V, write watchpoint over the frame buffer).

### The layout (V)

From the screenshot, the label objects' rectangles and the LCD pushes:

| Element | Position | Drawn by |
|---|---|---|
| Title bar | rows 0 to 18, a rule on row 18 | play icon `BMap 0x3330` (20 x 10) at (4, 4); "Now Playing" in rows 4 to 16; battery `BMap 0x25d8` (25 x 10) at (134, 4) |
| Position, "1 of 100" | x 5 to 44, rows 23 to 32 | small font |
| Title | x 2 to 158, rows 39 to 54, centred | `0x5b310`, called from `0x5bcbc` (returns to `0x5bd68`) |
| Artist | x 2 to 158, rows 55 to 70, centred | the same |
| Album | x 2 to 158, rows 71 to 86, centred | the same |
| Progress bar | x 8 to 151, rows 102 to 110 | |
| Elapsed, remaining | x 8 to 36 and x 117 to 152, rows 112 to 127 | `0x5b310`, called from `0x5aed8` |

The bands left empty are rows 33 to 38 and 87 to 101, too small for a picture, so a picture means moving
something. Each line redraws its whole rectangle when the track changes, erasing anything drawn over it: a picture
blitted over the lines was gone after the next track (V).

Each line is an object holding its rectangle `{top, left, bottom, right}` at `+0x34` to `+0x40` and an origin
`(x, y)` at `+0x2c` and `+0x30` (I, from dumps; the title's holds 39, 2, 54, 158 and 2, 39). Setting the left edge
at `+0x38` to 56 before `0x5b310` draws clips the text at x 56 without moving it, and setting the origin x moves the
text further than the change (V), so the centring is computed somewhere this pass did not find.

### Where the picture goes

**48 x 48 at x 4 to 51, rows 39 to 86**, beside the three lines, with the lines narrowed to x 56 to 158, 103 pixels.
48 is the height of the three lines together, and 48 pixels make 12-byte rows, a multiple of 4, which keeps
copybits on its word path. The emulator showed the picture in place, put into the frame buffer before each push to
the LCD, and stable across track changes (V). With no art for the album, nothing changes and Now Playing keeps its
stock layout.

Rejected: a picture over the centre (it hides the text), a 64-pixel picture (it leaves the lines 86 pixels), and a
separate art screen (it needs a new view and a button for it, more than the MVP asks).

## How 3.1.1 draws a bitmap

### The format (V)

A `BMap` resource is a 28-byte header and the rows:

| Offset | Field |
|---|---|
| `+0x00` | rectangle: top, left, bottom, right, 32 bits each; top and left are 0 |
| `+0x10` | rowbytes, 16 bits |
| `+0x12` | depth in bits a pixel, 16 bits: 1 or 2 |
| `+0x14` | 0 |
| `+0x18` | data bytes, height x rowbytes |
| `+0x1c` | rows |

All 94 `BMap` resources in the English file at `0x1a5078` follow it: 68 are 2-bit and 26 are 1-bit, and all pad
their rows to a multiple of 4 bytes. At run time a bitmap is the 32-byte structure `{base, rowbytes, depth, shift,
top, left, bottom, right}`, where `x << shift` is a pixel's bit offset. The play icon's points into the image
itself, at `0x1af66c`, the rows of `BMap 0x3330`.

A 2-bit pixel is 0 white, 1 light grey, 2 dark grey or 3 black, four to a byte with the leftmost pixel in bits 7 and
6, as decoding the resources and comparing the frame buffer with the LCD both show. The emulator renders the four
as greys 255, 184, 104 and 0.

### Drawing a picture of our own (V)

copybits with a source bitmap of our own `{base, 12, 2, 1, 0, 0, 48, 48}`, the screen bitmap `0x103d0218` as the
target, mode 0 and a full-screen clip drew a converted 48 x 48 picture at (4, 39) exactly, in 11,670 and 19,776
instructions in two runs, a fraction of a millisecond. This is the call the artwork extension makes. Drawing from
inside Apple's own draw pass also avoids the LCD race ipod-enhanced found, where anything drawing outside Apple's
task needs its LCD lock ([other projects](other-portalplayer-projects.md#display-power-and-clock)).

## Where art comes from

The 4G mono's 2004 database has no `ArtworkDB`, and iTunes writes artwork to the player only for iPods that can
show it, so a 4G mono's volume holds no picture other than what is embedded in the music files (I): an ID3v2 `APIC`
frame in MP3, a `covr` atom in AAC and Apple Lossless files. The files are renamed into `F00` to `F49`, so there is
no folder picture beside them either. Either the player or the installer has to read the embedded pictures from
the same volume.

### Decoding on the player, measured

`bench.c` decodes a JPEG held in RAM with TJpgDec R0.03 at the largest 1/2^n scale that covers 48 pixels,
averages a centred square down to 48 x 48, dithers to four shades and packs the rows. It ran on the emulated CPU
with interrupts off. The covers are one picture saved as baseline JPEG at quality 80:

| Cover | File | Instructions | At 80 MHz, one cycle each | Likely, two cycles each |
|---|---:|---:|---:|---:|
| 300 x 300 | 41,752 bytes | 17,254,774 | 0.22 s | 0.4 s |
| 600 x 600 | 139,547 bytes | 45,379,881 | 0.57 s | 1.1 s |
| 1,000 x 1,000 | 293,259 bytes | 98,123,389 | 1.2 s | 2.5 s |
| 1,400 x 1,400 | 459,514 bytes | 161,391,109 | 2.0 s | 4.0 s |

The counts are exact (V). The emulator charges one cycle an instruction; the ARM7TDMI takes three for a load or a
taken branch, so real time is likely about double, plus waits on memory (I). About 1.4 million instructions of
each count are the scaling step's bit-by-bit division, which a real build would avoid.

- **Code**: 5,184 bytes for TJpgDec and 1,448 for scaling, dithering and glue at `-Os` (V), and perhaps 1 to 2 KB
  more to find the picture in ID3v2 and MP4 tags (G): about 8 KB.
- **Heap**: TJpgDec's work area is at most 3,420 bytes (its documented 3,100 plus 320 for 32-bit decoding), and a
  48 x 48 accumulator 9 KB, so about 13 KB if the picture is streamed from the file in 512-byte reads (I). The bench
  kept the scaled image whole in 64 KiB for simplicity.
- **Time**: 0.2 to 4 s of CPU at each album change, plus reading 40 to 460 KB from the disk while playback reads
  ahead. On the interface task that stalls the click wheel unless the work is broken into pieces (I).
- **What it cannot do**: TJpgDec decodes baseline JPEG only. A progressive JPEG keeps every coefficient until the
  last scan, about 5.9 MB for a 1,400-pixel cover, more than the 1.2 to 2 MB free at Now Playing (I). PNG needs
  inflate with a 32 KiB window and two rows, about 45 KB of heap, and an estimated 175 to 300 million instructions
  for a 1,400-pixel picture (G).

### Converting on the computer

The installer decodes whatever its image library reads (progressive JPEG, PNG and the rest), scales with a proper
filter and dithers once. The player then reads 576 bytes and blits them: a few file reads and about 20,000
instructions an album change, nothing to decode and no format it can fail on. `convert.py` is the prototype: crop
to a centred square, scale to 48 x 48, Floyd-Steinberg to four shades, pack as above.

The cost is that the art follows the library only when the installer runs. After a sync adds albums, they show the
stock layout until the installer refreshes the file, which it should do on every run when the artwork extension
is selected.

**Recommendation: convert on the computer, in the installer.** The player's cost per album is three to four orders
of magnitude lower, it works on every picture format, and it needs no decoder on the player at all.

## The file the installer writes

`RainbOS\art\covers.bin` on the data volume, beside `RainbOS\ext\`, written to a temporary name and renamed, so
the player never reads half a file. All numbers little-endian.

| Offset | Field |
|---|---|
| `+0x00` | magic `RBA1` |
| `+0x04` | version, 16 bits: 1; 2 since the amendment below |
| `+0x06` | side in pixels, 16 bits: 48 |
| `+0x08` | rowbytes, 16 bits: 12 |
| `+0x0a` | depth, 16 bits: 2 |
| `+0x0c` | entry count |
| `+0x10` | entry offset: 32 |
| `+0x14` | picture count |
| `+0x18` | picture offset |
| `+0x1c` | 0 |

Then the entries, 12 bytes each and sorted by key with no duplicates: a 64-bit key and the 32-bit index of a
picture. Then the pictures, 576 bytes each, rows in the `BMap` layout above, each distinct picture once.

**The key is what Now Playing shows**: FNV-1a, 64-bit, over the album's UTF-16LE code units, one zero unit, and the
artist's, exactly as the iTunesDB stores them in `mhod` kinds 3 and 4. The installer writes one entry for every
distinct album and artist pair in the database whose files carry a picture, so a compilation gets one entry per
track artist and one picture. A track with no album gets none. The extension computes the same key from the
strings the player shows and needs no track identifier the firmware may not keep.

At 42 entries a 512-byte sector, the extension finds an entry by binary search over sectors with one 512-byte
buffer, about ten reads for 20,000 entries, then reads one picture. A library of 377 albums makes about 222 KB, one of
3,000 albums about 1.8 MB.

## Amended 2026-12-06: "no art" entries, version 2

[Ticket 0088](../../issues/features/0088-a-placeholder-for-albums-not-yet-scanned.md) changed the file so Now
Playing can tell an album without art from one synced since the file was made. The version at `+0x04` is now 2.
The installer writes an entry for every album and artist pair it scans: with art, the picture's index; without, or
when no picture of the album decodes, `0xffffffff`, "no art". Nothing else changed. The extension reads both
versions:

| Entry | Version 2 | Version 1 |
|---|---|---|
| A picture index | the picture | the picture |
| `0xffffffff` | the stock layout | (not written) |
| None | a built-in placeholder, "art not made yet" | the stock layout |

A version 1 file therefore keeps working until the installer writes the file again. The placeholder's design is in
[the extension's README](../../../rainbos-4g/extensions/album-art/README.md). Entries grow by one per album without
art, 12 bytes each.

## Amended 2026-12-06: decoding on the player, on demand

[Ticket 0089](../../issues/features/0089-update-album-art-on-the-player.md) added Update Album Art, a Settings item
that makes the art for albums missing from `covers.bin` on the player while the person waits, alongside the
installer's conversion rather than instead of it. It decodes only baseline JPEG and only the luminance, at the
smallest of 1/2, 1/4 and 1/8 scale that keeps the square at least 48 pixels, averaging into 48 x 48 sums as it goes,
so nothing holds the image. Measured in `rainbow-emu` (V) on covers made by `testlib jpeg` with grain, so the files
are about the size of the photographs above:

| Cover | File | Work | Instructions, about |
|---|---:|---:|---:|
| 300 x 300 at 1/4 | 40 KB | 106 ms | 8.5 million, half of TJpgDec's 17 million |
| 1,400 x 1,400 at 1/8 | 453 KB | 1,021 ms | 82 million, half of TJpgDec's 161 million |

Most of what is left is reading the Huffman codes, which every coefficient needs whatever the scale. The player is
likely 1.5 to 3 times slower (ticket 0048), so 1.5 to 3 s of work for a 1,400-pixel cover. The work runs in slices
of about 100 ms from the interface task's event loop, so the screen and Menu stay live; a 1,400-pixel cover took
1.8 s on the emulator's clock. Progressive JPEG and PNG are skipped and left to the installer or ticket 0090. The
picture differs from the converter's by a few greys of 255 in the means of 8 x 8 blocks: Rec. 601 luminance and
averaging against Rec. 709 and Lanczos. Apple's file layer has no rename, so the player writes the whole new file to
`covers.new`, copies it over `covers.bin` and finishes an interrupted copy at the next boot. The extension's own
README has the details.

## The free-heap margin

Measured on 100 tracks with stock, sampling the free word at `0x103ca088` every 100 µs (V): Now Playing has
1,530,000 to 1,570,000 bytes free; at each track change Apple frees and takes back about 262 KiB, the free word
swinging between 1,540,908 and 1,808,620; and no dip goes more than about 3 KB below the steady value.
[Where the heap goes](heap-at-run-time.md) adds that Shuffle Songs leaves 95 KB at 20,000 tracks and still plays
with 52 KB at 22,000. Extensions load at the parse driver, before the read-ahead cache takes all but about 2 MiB,
so an extension's image and `.bss` come out of the cache, not out of what the menus have (I, from the order there).

The margin [ticket 0079](../../issues/features/0079-album-artwork-in-the-emulator.md) refers to:

1. **No allocation after boot.** The picture, the sector buffer, the header and the bitmap structure, under 2 KB,
   live in the extension's `.bss`.
2. **If a later version must allocate**, it does so once, never during a track change, where Apple is giving back
   and retaking its 262 KiB, and only when at least 64 KiB stays free afterwards; otherwise it shows no art.
3. **The test**: sampled every 100 µs through Now Playing and three track changes, the lowest free heap with the
   extension is at most 8 KiB below stock's lowest at the same point of the same script, and never below 64 KiB.

64 KiB is the smallest free heap seen with stock still playing, 52 KB, rounded up: the extension must never be what
takes a library that plays on stock past that point.

## Leads for 0079 (I)

- **Draw after the lines.** Hook the third line's draw, `0x5b310` with the rectangle's top at 71, or the Now
  Playing view's draw around it, and call copybits on the screen bitmap there. Drawing inside Apple's pass means
  Apple's push reaches the LCD and no lock is needed.
- **Narrow the lines** only when the album has art: their left edge at `+0x38` and origin at `+0x2c`, plus the
  centring this pass did not find.
- **The one-second test tracks** change track every second, which exercises "moving between tracks" without a
  script for it.

## Not settled

- Which object owns the three lines, where it centres their text, and where the playing track's album and artist
  strings can be read when Now Playing draws.
- How the real LCD renders the two greys, and whether the conversion needs a gamma for it, which is
  [ticket 0080](../../issues/features/0080-album-artwork-on-the-player.md)'s to see.
- A write watchpoint on the free word disturbs rainbow-emu's run: with one set before playback starts, the word
  reads under 1 KB for 17 ms, while the free list summed at the same point holds 1.87 MB and sampling without the
  watchpoint never sees it below 1.53 MB. The measurements here sample instead.

## Prior art

iPodFirm's [album art](https://github.com/TheFauxDreamer/iPod5.5Firm/blob/43eda56/re/album-art-v2.md) notes, for
the iPod Video's colour screen on RetailOS 1.3, find the same shape of graphics layer: a context holding a bitmap,
an origin and a clip, and a blit between two contexts that copies without conversion when the formats agree.
Their first version read a file a computer tool wrote, `iPodFirmAlbumArt`, and the second read the iPod's own
`ArtworkDB` and `.ithmb` thumbnails. The 4G mono has no `ArtworkDB`, so a file written by the computer, their first
approach, is the only pre-made source here.
