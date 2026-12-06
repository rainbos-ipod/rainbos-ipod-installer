# Research: audiobook length and the MP4 reader in RetailOS 3.1.1

> **Findings only.** Measured read-only by static disassembly of the stock 3.1.1 image on 2026-12-02. Nothing in
> this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0038](../../issues/initial-research/0038-look-for-the-64-bit-time-bug-in-the-4g-mp4-reader.md). Image and coordinates
as in [the run-time findings](osos-runtime-capabilities.md): image offset `0` is file offset `0x4600`, runtime
address is `0x10000000` plus image offset. Confidence is marked **V** (verified by disassembly), **I** (inferred) or
**G** (guess).

## Answer

**The Classic's bug is not here, because 3.1.1 never reads edit lists.** RepriseOS's
[pull request 62](https://github.com/RepriseOS/repriseos/pull/62) fixed three edit-list compares that loaded a
64-bit sample time through its sign-extended low word. On the 4G, the `trak` walker skips the `edts` box unread, and
there is no `elst` handling and no `asr #31` sign extension anywhere in the MP4 code (V).

**What does bound audiobook length is the media header.** The reader accepts only a version 0 `mdhd`, whose
duration is an unsigned 32-bit count of timescale units, and refuses a version 1 `mdhd` outright (V). At iTunes'
usual audio timescale of the sample rate, that is about **27.05 hours at 44.1 kHz** and about 54 hours at
22.05 kHz; a longer file needs version 1 and does not parse at all. Whether later code treats these 32-bit times as
signed, which would halve the practical limit to about 13.5 hours at 44.1 kHz, is not settled statically and is
the thing to measure.

Two smaller limits came out of the same read: chapter lists stop at 127 entries, and chunk offsets are 32-bit
only (V).

## How the box types were found

The compiler turns each `switch` on a box type into a chain of add and subtract instructions with rotated
immediates ending in a flag-setting subtract, so most four-character codes never appear in the image as words or
as text. `elst`, `stsz` and `stco` are absent in any byte order. Decoding those chains recovers them:

| Function | Boxes it dispatches on | Role |
|---|---|---|
| `0x128f84` | `mvhd`, `iods`, `trak` | movie level |
| `0x128e78` | `moov`, `mdat` | file level |
| `0x11e434` | `edts`, `mdia`, `tkhd`, `tref` | track walker; `edts`, `tkhd` and `tref` are skipped |
| `0x135668` | `mdhd`, `hdlr`, `minf`, `soun`, `vide` | media header and handler |
| `0x135868` | `dinf`, `smhd`, `stbl` | media information |
| `0x11e0a8` | `stco`, `stsc`, `stsz`, `stts`, `soun`, `vide` | sample tables for playback |
| `0x1091cc` | `alac`, `esds`, `drms`, `wave` (as literals) | sample descriptions |
| `0x112904`, `0x1153fc`, `0x11555c`, `0x11561c` | `trak`, `mdia`, `minf`, `stbl`, `stts` (as literals) | the chapter-time reader, below |
| `0x12171c`, `0x11584c`, `0x11515c` | `trak`, `tref`, `chap`, `text` (as literals) | chapter track lookup |

Every box header and field is read through one big-endian 32-bit reader at `0x123ba8` (V).

## Edit lists are skipped (V)

In `0x11e434`, the `edts` comparison at `0x11e4fc`–`0x11e508` branches to `0x11e56c`, which subtracts the 8-byte
header from the box size and seeks past the rest (`e2544008` `subs r4, r4, #8`, then `bl 0x148820`). Nothing reads
inside the box. A scan of `0x105000`–`0x140000`, decoding word by word, finds no `mov rX, rY, asr #31`; the three
`asr #31` uses there are rounding idioms. Only two functions in that range use a 64-bit multiply (`0x113a9c`,
`0x113b54`, table-driven conversions calling a 64-bit divide at `0x13f08`) and three use carry arithmetic.

## The media header (V)

The `mdhd` case in `0x135668` is at `0x13575c`. It reads 0x18 bytes and tests the version byte (`0x13576c`
`e5d50000` `ldrb r0, [r5]`); anything other than 0 returns `-4` (`0x1357e0` `e3e00003` `mvn r0, #3`), which fails
the parse. For version 0 it skips the creation and modification times and stores the timescale at track `+0x40`
(`0x13579c`) and the duration at track `+0x44` (`0x1357ac`), both as plain 32-bit words. Which field each store
holds is fixed by the pointer setup at `0x135670`–`0x135694`, which points the reads at buffer offsets `+0x4`,
`+0x8`, `+0xc`, `+0x10` and `+0x14`: creation, modification, timescale, duration and language in a version 0
`mdhd`.

So a file is playable only if its media duration fits in 32 bits of timescale units. Version 1 exists precisely
for files that do not, so the limit is a hard parse failure rather than a wrap. Chunk offsets are read from `stco`
only; there is no `co64`, so audio data past 4 GiB into a file is unreachable (V), which matters only at bit rates
far above an audiobook's.

## Chapters stop at 127 (V)

`0x11561c` reads the chapter track's `stts`: for each entry it converts every sample's cumulative time to
milliseconds (`mov r0, #0x3e8`, divide by the timescale at `+0x14`, through the floating-point helpers at
`0x16f740`, `0x16f424`, `0x16f664`) into a table at `+0x20` indexed by chapter, and stops once the running count
passes `0x7f` (`0x1156cc` `e351007f` `cmp r1, #0x7f`). Chapters past the 127th are dropped. The cumulative time is
a 32-bit millisecond count, about 24.8 days signed, so it is not the length limit.

## Seek tables stay on disk (V)

The sample-table handler `0x11e0a8` records where each table is and how big it is, and reads none of them into
memory when a file is opened. For `stts` it stores the box's file offset at track `+0x1c` and seeks past it
(`0x11e224`–`0x11e240`); for `stsc`, the offset at `+0x20` and the entry count at `+0x24`; for `stco`, the offset at
`+0x28` and the count at `+0x2c` (`0x11e39c`–`0x11e3e0`); for `stsz`, the offset at `+0x30`, the fixed sample size
at `+0x34` and the sample count at `+0x38` (`0x11e340`–`0x11e394`). Each requires version 0. Entries are therefore
read from disk as playback needs them. Whether playback later caches them in memory is not established.

## Claims about long audiobooks on PortalPlayer iPods, checked

Collected on 2026-12-02 from a chatbot summary about the 5G and the 4G and the two pages it cited, AudioBo's
[M4B guide](https://orsolabs.dev/audiobo/guides/m4b-ipod-classic/) and tunequest's
[5G audiobook post](https://www.tunequest.org/5g-ipod-problems-with-audiobooks-revisited/20080314/) from 2008.

| Claim | Against 3.1.1 on the 4G mono |
|---|---|
| Position is a signed 32-bit sample count, so a file fails past about 13.5 hours at 44.1 kHz and about 27 at 22.05 kHz | **Consistent, unproven.** The media header bounds a file at 2³² timescale units, about 27 hours at 44.1 kHz, and the 22.05 kHz doubling follows from the same arithmetic. Halving to 13.5 hours needs a signed use downstream, not yet found. AudioBo puts a twelve-hour ceiling on Classic and Nano files, but describes the Mac refusing to sync, which is the host, not this firmware. |
| Large `stsz` and `stco` tables exhaust 32 MB and fail files at 5 to 10 hours | **Not supported at open time.** The tables are not loaded when a file is opened (above). A later cache is not ruled out. No source was given. |
| Embedded high-resolution cover art wastes RAM when the file is parsed | **Contradicted for the mono 4G.** None of `udta`, `ilst`, `covr`, `©nam` or `trkn` appears in the image in any form found, so the firmware does not read an MP4's own tags or artwork; it uses the iTunes database. |
| Mono AAC audiobooks freeze or reboot the 4G and mini; stereo avoids it | **No evidence either way, and no source given.** Testable. tunequest, on a 5G, found mono against stereo made no difference to its failure. |
| Hard-drive spin-up and deep-sleep wake drop bookmarks | **Not applicable to the development player**, which runs flash storage. No source given. |
| Long VBR MP3 seeking is inaccurate | **Plausible, unexamined.** Two table-driven conversion functions at `0x113a9c` and `0x113b54` use a 100,000 constant and look like coarse seek tables (G). |
| A 5G fails home-made `.m4b` files at about 4 hours, less at higher sample rates (tunequest) | **Different model and build.** Recorded as a reason to measure rather than assume. |

## Not settled, and how to settle it

Measured on 2026-12-06 in [the long audiobook measurements](audiobook-limits-measured.md): no signed or 32-bit
limit in playback, version 1 headers refused, positions after a seek early by 0.043% at 44.1 kHz, and the chapter
cap confirmed. The list below is as it stood before.

- **Signed or unsigned downstream.** Whether playback position, seeking and the progress display treat sample
  times or millisecond times as signed. If they do, files stop or misbehave past about 13.5 hours at 44.1 kHz
  rather than at about 27. Test with generated AAC `.m4b` files of about 4, 12, 14, 26 and 28 hours at 44.1 kHz, the
  same lengths at 22.05 kHz, mono and stereo, and one with a version 1 `mdhd`, in the emulator and on the player,
  checking playback past each mark, seeking, and the bookmark after stopping and resuming; the generator in
  [ticket 0042](../../issues/initial-research/0042-test-library-generator-fat32-disk-images-with-a-music-database-of-any-size.md) is
  the natural home for them.
- **Which timescale iTunes wrote** for long audiobooks of the period. A lower audio timescale raises the limit in
  proportion.
- **Whether a fix is worth it.** Accepting a version 1 `mdhd` alone would not help if internal times are 32-bit;
  a real fix for very long books means widening the playback time path, which is a larger rewrite in the spec's
  sense. Raising the 127-chapter cap is smaller and depends on where the table at `+0x20` is allocated.
