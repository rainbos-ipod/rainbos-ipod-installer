# Research: long audiobooks on RetailOS 3.1.1, measured

> **Findings only.** Measured in rainbow-emu on stock 3.1.1 and read by disassembly on 2026-12-05 and 2026-12-06.
> Nothing in this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0052](../../issues/features/0052-audiobook-limits-measured.md) and follows
[the static audiobook findings](mp4-audiobook-length.md) from ticket 0038. Coordinates are image offsets as there:
image offset `0` is file offset `0x4600`, and the runtime address is `0x10000000` plus the offset, which is also
the address code executes at through the memory controller's alias. The AAC player copies some of its code into
fast RAM at `0x40000000`; those addresses are given with the image offset they are copied from. Confidence is
**M** (measured in the emulator), **V** (verified by disassembly), **I** (inferred) or **G** (guess).

The runs, scripts and the probe tool are in `rainbos-4g/research/0052-audiobooks/`, whose README rebuilds every
image used here.

## Answer

**There is no 13.5-hour limit and no 27-hour limit in playback.** Every book with a version 0 `mdhd` shows its
right length, plays, and resumes on the right frame, including books past 2^31 samples (14 h and 26 h at
44.1 kHz) (M). The decoder counts AAC frames in 32 bits, at most 4.4 million for 28 hours, and the codec keeps its
sample position in 64 bits (V). With its header rewritten as version 0, a 28-hour 44.1 kHz book, past 2^32
samples, plays and resumes on the right frame too (M).

Four things break, at four sites:

| Break | Books | Site | Fix size |
|---|---|---|---|
| A version 1 `mdhd` is refused; the book does not play | 28 h 44.1 kHz, and any file that uses version 1 | `mdhd` parser, `0x13576c` to `0x1357e0` | a branch and a routine of about 20 instructions |
| Position after a seek or resume is shown, counted and saved 0.043% early (44.1 kHz) or 0.021% early (22.05 kHz): 40 s at 25:40. The bookmark moves back by that much each time the book is reopened | all; noticeable past a few hours | frame duration truncated to 10 µs at `0xdbebc`, used at two places in the AAC codec | six instruction words, no new code |
| Chapters past the 127th are dropped; Next sticks at chapter 127 | any book with more than 127 chapters | three fixed 128-entry tables, capped at `0x1156cc`, `0x131f38` and `0x105af4` | more than a few instructions: new buffers and every reader moved |
| Chapter times are wrong unless the chapter track's timescale is a multiple of 1000 | chapter tracks at 600, 44,100 and similar timescales | `1000 / timescale` in integer arithmetic at `0x1156ec` | a routine of about ten instructions |

A fifth break is not a length limit: five of the eighteen playable books stop 16 to 35 s before their end, and two
fail to start when resumed a minute before their end. Books of 4 hours are among them and other books of the same
lengths are not (M). See [Near the end of a file](#near-the-end-of-a-file).

## The books and what each did (M)

testlib's set, in the order of the Audiobooks list. "Length" is the remaining time Now Playing shows at the start.
"Resumed" is the position shown 3 s after the book starts from a database bookmark 20 minutes before its end, at
11:40:00, 13:40:00, 25:40:00, 27:40:00 or 3:40:00. "End" is what happened after starting a minute before the end.

| # | Book | Samples | `mdhd` | Length | Resumed | End |
|---|---|---:|---|---|---|---|
| 0 | 12 h 22.05 kHz mono | 952,560,640 | v0 | 11:59:59 | 11:39:52 | on time |
| 1 | 12 h 22.05 kHz stereo | 952,560,640 | v0 | 11:59:59 | 11:39:53 | about 32 s early |
| 2 | 12 h 44.1 kHz mono | 1,905,120,256 | v0 | 11:59:59 | 11:39:44 | on time |
| 3 | 12 h 44.1 kHz stereo | 1,905,120,256 | v0 | 11:59:59 | 11:39:44 | on time |
| 4 | 14 h 22.05 kHz mono | 1,111,320,576 | v0 | 13:59:59 | 13:39:50 | on time |
| 5 | 14 h 22.05 kHz stereo | 1,111,320,576 | v0 | 13:59:59 | 13:39:51 | about 35 s early |
| 6 | 14 h 44.1 kHz mono | 2,222,640,128 | v0 | 13:59:59 | 13:39:41 | about 27 s early |
| 7 | 14 h 44.1 kHz stereo | 2,222,640,128 | v0 | 13:59:59 | 13:39:41 | on time |
| 8 | 26 h 22.05 kHz mono | 2,063,880,192 | v0 | 25:59:59 | 25:39:42 | on time |
| 9 | 26 h 22.05 kHz stereo | 2,063,880,192 | v0 | 25:59:59 | 25:39:42 | on time |
| 10 | 26 h 44.1 kHz mono | 4,127,760,384 | v0 | 25:59:59 | 25:39:22 | on time |
| 11 | 26 h 44.1 kHz stereo | 4,127,760,384 | v0 | 25:59:59 | 25:39:22 | does not start |
| 12 | 28 h 22.05 kHz mono | 2,222,640,128 | v0 | 27:59:59 | 27:39:40 | on time |
| 13 | 28 h 22.05 kHz stereo | 2,222,640,128 | v0 | 27:59:59 | 27:39:40 | on time |
| 14 | 28 h 44.1 kHz mono | 4,445,280,256 | v1 | refused | refused; 27:39:20 rewritten | rewritten: early |
| 15 | 28 h 44.1 kHz stereo | 4,445,280,256 | v1 | refused | refused; 27:39:20 rewritten | rewritten: does not start |
| 16 | 4 h 22.05 kHz mono | 317,520,896 | v0 | 3:59:59 | 3:39:58 | on time |
| 17 | 4 h 22.05 kHz stereo | 317,520,896 | v0 | 3:59:59 | 3:39:58 | about 16 s early |
| 18 | 4 h 44.1 kHz mono | 635,040,768 | v0 | 3:59:59 | 3:39:56 | on time |
| 19 | 4 h 44.1 kHz stereo | 635,040,768 | v0 | 3:59:59 | 3:39:56 | about 29 s early |
| 20 | 4 h 44.1 kHz stereo, `mdhd` v1 | 635,040,768 | v1 | refused | refused; 3:39:57 rewritten | not measured |

"Refused" means the player goes straight back to the main menu. "Rewritten" is the same file with its `mdhd`
rewritten as version 0, with the duration saturated at `0xffffffff` or wrapped modulo 2^32; both variants behave
the same.

Every "Resumed" value matches the truncation below to within 2 s: the book resumes at the bookmark, and Now
Playing starts from a position early by 0.043% of it at 44.1 kHz and 0.021% at 22.05 kHz.

Two claims from the static note are settled. Mono books do not freeze or restart the player; mono and stereo
behave the same except near the end of a file. The length on screen comes from the database, not the file: the
importer copies `mhit+0x28` into the track record at `+0x5c` (`0xb6968`), and the 28-hour book with its duration
wrapped to 56 minutes in `mdhd` still shows 28:00:00 (M, V).

## Version 1 media headers are refused (M, V)

The `mdhd` case of the media parser `0x135668` reads 0x18 bytes, then returns `-4` from `0x1357e0`
(`e3e00003` `mvn r0, #3`) for any version but 0, which fails the MP4 open `0x1175a4` (V), and the player returns
to the main menu (M). This is the only place version 1 matters. With the header
rewritten as version 0, the 28-hour 44.1 kHz books play; resumed from 27:40:00.005, past 2^32 samples, the
decoder asks first for frame 4,289,415 where the bookmark is frame 4,289,416, and the screen shows 28:00:00 as the
length. Nothing downstream needs the duration in samples: it works whether the stored duration saturates or wraps.
The chapter track's `mdhd` goes through a different reader, `0x1151c4`, which already accepts both versions.

**Fix.** Replace the `mvn r0, #3` at `0x1357e0` with a branch into a core routine that, for version 1, reads 12
more bytes, stores the timescale (buffer `+0x14`) at track `+0x40` and the 64-bit duration, saturated to 32 bits,
at track `+0x44`, adds 0x24 to the running length in `sb`, and returns to `0x135848`; any other version still
returns `-4`. The extra bytes need their own buffer: the 0x18-byte buffer at `sp+4` is followed at `sp+0x20` by
the three pointers the version 0 path uses. About 20 instructions and one patched word.

## Positions after a seek or resume are early (M, V)

The AAC player keeps each frame's duration in units of 10 µs, truncated: `0xdbebc` to `0xdbecc` divide
102,400,000 (the 64-bit literal at `0xdc024`) by the sample rate and store the result at player `+0x2d0c`. That is
2321 at 44.1 kHz for a true 2321.995, and 4643 at 22.05 kHz for 4643.99.

When the player seeks, on resume, scrub or the start of a book, the codec's routine at `0x40006cfc` (copied from
image `0x351ba8`) takes the target in milliseconds, computes the frame exactly in 64 bits (`ms * rate / 1,024,000`,
the literal `0xfa000` at `0x40006d5c`), and stores it at `+0x2cd4`. It then turns the frame back into milliseconds
with the truncated duration, `frame * [+0x2d0c] / 100`, and hands that to `0x40017ce0`, which sets the codec's
64-bit sample position from it. Everything after reads that position: the time on screen, the progress bar, and
the bookmark saved when the book stops. A second copy of the conversion at `0x40006610` (image `0x3514bc`) appears
to serve relative skips (I).

Measured on "26 h 44.1 kHz mono" resumed from 92,400,008 ms (25:40:00.008):

- the decoder asks first for frame 3,979,337, and `floor(92,400,008 * 44,100 / 1,024,000)` is 3,979,336, so the
  audio is right;
- `0x40017ce0` receives 92,360,388 ms, which is `floor(3,979,336 * 2321 / 100)`, 39.6 s early;
- the codec's sample counter at `0x104ac004` starts at 4,073,093,110, which is 92,360,388 × 44.1;
- Now Playing shows 25:39:23 three seconds in, and the position the player stores at `0xe0dbc` changes from
  92,400,008 to 92,360,016 once the codec runs.

The error is 0.043% of the position at 44.1 kHz and 0.021% at 22.05 kHz, so 5.7 s at 3:40, 18 s at 11:40 and 40 s
at 25:40. It is not a sign or width problem; it grows smoothly with the position. Its effects:

- **The screen is early after every seek.** A scrub from 25:39:22 to 25:39:58 on the 26-hour book shows 25:39:22
  again 4 s after release; it played from 25:39:58. A forward scrub shorter than 40 s seems not to move.
- **The bookmark creeps back.** The 26-hour book, left at 25:39:28 on screen and reopened three times with a few
  seconds of play each time, showed 25:38:51, 25:38:16 and 25:37:08 a few seconds after each reopen: each reopen
  starts from the saved, early position and loses about another 40 s.
- **A book ends with time left on the screen.** "12 h 44.1 kHz mono" ends with Now Playing at 11:59:40 and 0:20
  left; "26 h 44.1 kHz mono" at 25:59:18 with 0:42 left.

**Fix.** Make both conversions compute `frame * 1,024,000 / rate`, which is exact, from the 64-bit multiply and
divide calls already there. At `0x40006d30` (image `0x351bdc`), replace `ldr r0, [r4, #0xd0c]` with
`mov r0, #0xfa000`; at `0x40006d3c` and `0x40006d40` (image `0x351be8`, `0x351bec`), replace the load of the
divisor {100, 0} (`add r2, pc, #0x20`, `ldm r2, {r2, r3}`) with `ldr r2, [r4, #0xce4]` and `mov r3, #0`. Player
`+0x2ce4`, stored at `0xdbe80`, is the divisor that gives 2321, so it holds the sample rate (I); `r4` is player
`+0x2000` in both routines. The same three words
change at `0x40006610`, `0x40006618` and `0x4000661c` (image `0x3514bc`, `0x3514c4`, `0x3514c8`). Six words in
the copy the player loads into fast RAM, so the patch goes in the image (V for the sites, I for the helper calls'
argument order, which the fix leaves as they are). Raising the precision at `0xdbebc` instead would shrink the
error but not remove it.

## Chapters stop at 127 (M, V)

testlib makes no chapters, so `chapters.py` adds a QuickTime chapter track, as iTunes writes it, to a 4-hour
22.05 kHz book: 20 or 200 equal chapters, a `text` trak at timescale 1000, and `tref`/`chap` in the audio trak.
3.1.1 does not show chapter names on the 4G. It draws chapter ticks on the progress bar, and Next and Previous move
between chapters.

With 20 chapters of 12 minutes, Next goes to 12:01 and then 24:01 (M). With 200 chapters of 72 s:

- Next moves 72 s at a time from the start;
- the ticks cover the first 127 chapters, 9,144 s of 14,400;
- resumed in chapter 130 (2:35:00), Next leaves the book for the next audiobook, and Previous shows 2:32:23 and
  then 2:31:11, the starts of chapters 128 and 127 less the early display above;
- resumed at the start of chapter 126 (2:30:00), Next shows 2:31:11, chapter 127, and stays there however often
  it is pressed.

The cap is in three tables of 128 words (V):

- the MP4 parser's chapter reader `0x11561c` writes start times into the MP4 object, a static object at
  `0x1451e030` (literal at `0x120fa4`), from `+0x20`, with the count at `+0x1c`, and stops at 127 (`0x1156cc`
  `cmp r1, #0x7f`, `0x1156d8` `rsbgt r8, r6, #0x7f`). The object's fields continue at `+0x21c` and beyond, so the
  table cannot grow in place;
- `0x131f20`, for MP4 files, copies up to 127 of them (`0x131f38` `mov r2, #0x7f`) through `0x120f7c` and
  `0x105aa8` into a static count and table at `0x14514ee0` (literal at `0x131f5c`), and points the track's
  `+0x24` at it. `0x105aec`, the other branch of the switch at `0x3b444`, does the same with its own cap
  (`0x105af4`) and buffer `0x1450ac84` (literal at `0x105b28`);
- the player then copies the list onward with `0xec` (called at `0x125680`) and the block copy around `0x464f4`.
  Where that copy lives was not traced (I).

**Fix.** More than a few instructions: a larger table outside the MP4 object, from the heap, with the parser's
stores at `0x115678` and `0x115718` and the copy's loads at `0x105ad4` pointed at it, larger buffers in place of
`0x14514ee0` and `0x1450ac84`, the three caps raised, and the player's own copy found and enlarged. Under ticket
0071's rule this splits into its own ticket.

## Chapter times need a timescale in thousands (M, V)

`0x1156ec` to `0x115708` convert each chapter's duration to milliseconds as `delta / (timescale / 1000)`, with
the inner division in integers (`0x348`, which divides `r1` by `r0`, I). That is exact at timescale 1000, 0.23% late
at 44,100 (the divisor becomes 44), and a division by zero below 1000 (I). With 20 chapters at timescale 44,100,
Next from 1:58:20 went to 2:00:15 where the same book at timescale 1000 went to 1:59:58 (M). The fix multiplies
before dividing, `delta * 1000 / timescale`, in the same floating-point helpers: a core routine of about ten
instructions in place of the five at `0x1156ec`. Which timescale iTunes wrote for chapter tracks is not known
here.

## Near the end of a file (M, I)

Started a minute before the end, books 1, 5, 6, 17 and 19 stop between 16 and 35 s early, and books 11 and 15
(rewritten) go back to the menu without playing. The others end on time. The affected books include 4-hour ones,
and their mono or stereo twins at the same length are not affected, so this is not a length limit. For book 6 the
stop is at the same place, 13:59:11 on screen, whether it starts one or two minutes before the end.

For book 11 the frame lookup `0x141c4c` returns the right place, 28,574,604 bytes into the 28,592,692-byte file
with size 7, and the decoder's next step, a relative seek on its buffered file (the call at `0x400066ec`, through
the message whose method is `0x11caf4`), returns `-1`, which ends playback (`0x40006600`). For book 19 the decoder
stops asking for frames 1,195 frames before the end with no file reads in between. The cause is not found. It may
be how the buffered file handles the last part of a file, which also touches
[ticket 0057](../../issues/initial-research/0057-why-the-player-restarts-on-some-tracks-with-a-smaller-read-ahead-cache.md),
or something in testlib's files; an emulator artifact is not ruled out (G).

**Amended 2026-12-06.** Both are one bug in 3.1.1's cached file read `0x57adc`, which `apple_read` reaches through
`0xb8dc8`. They are not rainbow-emu's: both still show with rainbow-emu `e03179f`. A request is copied from the cache
if the segment holding the position is filled past its end, read from the disk if it ends before the end of the
file, and otherwise, whenever it reaches the end, copied from the cache whether the cache holds those bytes or not
(`0x57ba8`; V, M). Book 11 does not fit the cache, so no segment holds its last block. `0x57c7c` reads through a
null pointer, the copy finds nothing, and the read returns -7 (`0x57d58`), which `0x1418c8` reports as end of file.
Book 17 fits whole, but its last block is read about 1 s after Select, while the cache is filled only to
`0x7ffe0`. The read copies 1,993 bytes of unfilled buffer. The decoder fails 17 frames in a row, and `0x3516bc`
ends the stream. Books with longer tails also copied unfilled cache (book 9's was filled to `0x601f0` of
`0xdd2588`) but their frames did not fail 17 times in a row. The core fixes it at `0x57b98` (rainbos-4g `9500968`):
such a request comes from the disk unless the cache is filled to the end. Real books can hit it. Apple's writer
(`afconvert -f m4bf`) puts `moov` before `mdat`, so the audio runs to the end of the file. At audiobook bitrates
the last 32 KiB block holds only 4 to 8 s, so a player would lose at most those seconds, and only when the cache
has not filled yet. Details in ticket 0071's resolution.

## Bookmarks and restarts (M, V)

The importer copies the database bookmark, `mhit+0x6c` in milliseconds, to the track record at `+0x68`
(`0xb69e4`), and a book starts there. Every resume in this note uses that path. 32 bits of milliseconds is 49 days,
so the bookmark itself has no length limit. The player keeps later bookmarks in memory and writes them to
`iPod_Control\iTunes\Play Counts` in `0xe55cc` (reached from `0xd3c34` and `0xe57bc`); the database load reads that
file back at `0xb59d4`. In the emulator neither reopening a book, pausing, nor holding Play for 4 s wrote it,
so a restart with the player's own bookmark was not measured; a restart that resumes from the database behaves as
measured above.

Resuming after another track could not be measured as asked, because switching tracks around a book misbehaves in
the emulator (M). Songs switch normally, by hand and at the end of each song, and a book can be followed by a song.
But starting a second book from a list while or after another has played sends the player to the main menu, even
for two 4-hour books with no bookmarks, and a book started after a song shows its bookmark on Now Playing with the
time standing still. Next from a book's last chapter does start the following book. Whether this is the emulator or 3.1.1 is not known; a real player switches books. The resume measured here
is the one that works: going back to the Audiobooks list and selecting the same book again, which seeks to the
saved bookmark as a new book would.

**Amended 2026-12-06.** With rainbow-emu `e03179f`, which fixed writes ending early, 3.1.1 does write
`Play Counts`: the `prwp` broadcast's listener `0x4df74` calls `0xe57bc`, which writes it through `0xe55cc` when a
count or bookmark changed and then saves Preferences. The broadcast comes from the tick `0xa79d8` after a play press
has read the disk, about 3 s after the press (V, M). A book played 20 s, then a song pressed, left a bookmark of
30,139 ms; the next boot resumed the book there, directly or after ten songs had played to their end (M), on stock
and with the core. A book started after songs now plays; the earlier failure was the songs' Preferences save
hanging the drive. A track chosen after a book has played, a second book or a song, still never starts (M).

**Amended 2026-12-06 (ticket 0087).** That was rainbow-emu too, and rainbow-emu `0d2087e` fixes it: a COP write to
the mailbox's clear register interrupted the CPU, whose handler `0x114abc` posts the event in `CPU_QUEUE` on every
interrupt, so the COP's last event, "stop", reached the audio task `0x15a530` again just after the new track's
"start" (V, M). With the fix, on stock and with the core, a song or a second book starts after a book that played or
was paused, and switching from one book to another and back resumes each where it stopped (M,
`core/test_audiobooks.py`). Every reopen of a book now plays, not every second one.

## Not settled

- Whether a real player shows the near-end failures, which depends on how fast its cache fills (see the amendment
  above).
- Where the player's final copy of the chapter list lives, for the chapter fix.
- Whether these hold on the player; ticket 0072 is the player test.
