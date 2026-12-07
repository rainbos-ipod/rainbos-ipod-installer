# Research: podcasts, chapters and descriptions on RetailOS 3.1.1

> **Findings only.** Read by disassembly of the stock 3.1.1 image and measured in rainbow-emu on 2026-12-07.
> Nothing in this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0051](../../issues/features/0051-podcast-chapters-and-descriptions.md). Coordinates as in
[the audiobook findings](mp4-audiobook-length.md): image offset `0` is file offset `0x4600`, and code executes at the
image offset. Confidence is **M** (measured in the emulator), **V** (verified by disassembly), **I** (inferred) or
**G** (guess).

## Answer

**3.1.1 has iTunes 4.9's podcast support but shows nothing beyond titles.** Music > Podcasts lists shows, a show
lists its episodes by title, and an episode plays alone ("1 of 1") on the ordinary Now Playing screen (M). An AAC
episode's chapter track gives tick marks on the progress bar and Next and Previous by chapter, as for audiobooks
(M). Chapter names, descriptions and subtitles appear on no screen (M), and the image holds no English "Chapter",
"Description" or "Episode" string (V).

**Two things in the database cost memory and show nothing.** The importer keeps every description (kind 14) whole
in the heap and every chapter list from the database (kind 17) with its names, and no screen reads either (M). The
database on the development player carries 40 episodes with 87,854 bytes of descriptions, the longest 8,648 bytes,
and three chapter lists of 8 or 9 named chapters (V, from the copy in `~/ipod-research/4g-mono/0037/db`).

**An enhancement has the data it needs already in RAM.** A Chapters list and a Description list, opened from an
episode, can read their rows on demand from what the importer already keeps, or from the file. The cheapest form
also gives back the heap the descriptions take.

## 1. What 3.1.1 reads and shows (V, M)

### The podcast list

- **Which section.** `mhsd` type 1 is the tracks (`0xb7378`). For playlists the importer reads the first section
  of type 2 or 3 and skips the other (`0xb7380` to `0xb73a4`, the flag in `r9`). iTunes 4.9 and later, and ZenPod
  on the development player, write type 3 (podcasts grouped by show) before type 2 (V; the device's order is 4, 1,
  3, 2, 5).
- **The podcast playlist.** `mhyp +0x2a` is the podcast flag, stored in the playlist's byte `+0xe5` bit 7
  (`0xb5f88` to `0xb5f98`). `0x71880` returns the podcast playlist's count from that bit.
- **Shows and episodes.** For each `mhip` (`0xb62e0` on): a byte 1 at `+0x11` (group flag `0x100`) makes a show
  header whose title is its kind 1 `mhod` (`0xb63d4` to `0xb6418`); `+0x14` is the item's group ID, `+0x18` the
  track, and `+0x20` the show an episode belongs to (`0xb6340` to `0xb63b4`).

In rainbow-emu, a testlib library rewritten with a type 3 section holding two shows and three episodes shows Music >
Podcasts > "Rainbow Cast", "Second Show"; "Rainbow Cast" > "Episode with chapters", "Episode two"; and Now Playing
with "1 of 1", the title, artist and album, and no other row (M). Select cycles Now Playing through the scrubber
and the rating, as for songs.

### Track strings

The `mhod` switch at `0xb6c14` keeps kinds 1 to 10, 12, 13, 14 and 17 and skips 0, 11, 15, 16 and 18 on
([the Album Artists findings](album-artists-2004-database.md#what-the-3-1-1-importer-actually-does)). For podcasts:

| Kind | iTunes meaning | 3.1.1 |
|---|---|---|
| 8, 9 | comment, category | kept, through `0xb8880`, handles at track `+0x48` and nearby (M for 8) |
| 14 | description | kept whole in a heap string pool, handle at track `+0x54` (M) |
| 15, 16 | enclosure URL, feed URL | skipped |
| 17 | chapter list, binary | kept: `0xb6e54` reads it, `0x3d304` builds an object at track `+0xa8`, and the names stay in RAM (M) |
| 18 | subtitle | skipped (above 17) |
| 200 to 204 | ZenPod's own | skipped |

**Descriptions (M).** A 607-character description was stored whole, not cut at 255, in a pool that packs every
track's description; a 518-character longer description cost 1,592 bytes more heap at 12 s. A read watchpoint on
the track's `+0x54` handle and on the stored string saw no read while browsing Podcasts, playing the episode and
cycling Now Playing. So the device's 88 KB of descriptions cost roughly 90 to 130 KB of heap at every boot (I, from
that ratio) and are never shown.

**Chapters from the database (M).** Kind 17 is a `sean` atom of `chap` atoms (start in ms, then a `name` atom
with a UTF-16BE title) and a `hedr` (V, decoded from the device's three). On a 10-minute MP3 episode with five
database chapters, Now Playing drew the four ticks at 2, 4, 6 and 8 minutes, but Next and Previous did not move by
chapter: Next at 0:02 and 0:04 left it playing on, and Previous twice left the episode (M). Ticket 0135 found the cause in the test library: its `hedr` said the chapters had no names, and
with iTunes' `hedr` Next and Previous do move by chapter ([below](#the-database-chapter-object-ticket-0135)). The names, "DB chapter
2" and so on, were in RAM after the import (M) and on no screen.

### Chapters from the file

AAC files (`.m4a`, `.m4b`) carry chapters as a QuickTime chapter track: a `tref`/`chap` in the audio track naming a
`text` track. 3.1.1 reads its times (`0x11561c`, the chapter track's `stts`, [audiobook findings](mp4-audiobook-length.md#chapters-stop-at-127-v)),
and the core lifts the 127 cap ([ticket 0071](../../issues/features/0071-long-audiobooks-fix-in-the-emulator.md)). On a
one-hour AAC episode with six chapters, Now Playing drew five ticks and Next went to 10:01 and 20:01, Previous back
(M). The chapter titles are the `text` samples; no code reads them (I: the chapter reader reads only `stts`), and none
showed (M). Nero chapters (`udta`/`chpl`) are never read, since 3.1.1 reads nothing in `udta` (V). MP3 has no
chapters on 3.1.1 apart from the database's ticks: no `CHAP` or `CTOC` appears in the image (I, as four-character
codes can hide in compare chains).

## 2. What a 2004-era database and the files hold (V, I)

- **The database.** Podcasts arrived with iTunes 4.9 (June 2005), and so did the type 3 section and the `mhyp` and
  `mhip` podcast fields above. iTunes writes per episode: kind 14 (description, often long HTML-free text), 15 and
  16 (URLs), 18 (subtitle, a short summary), 9 (category), 8 (comment), and on `mhit` the flags at `+0xa5` (skip when
  shuffling) and `+0xa6` (remember position) and a media type of 4 at `+0xd0`, which 3.1.1 does not read (testlib's
  notes). Kind 17 chapter lists are what iTunes writes for chaptered episodes and books; whether iTunes 4.9 did, or
  only later versions, is not settled (G). The development player's database, from ZenPod, has kinds 14, 15, 16
  and 18 on all 40 episodes, 9 on 40, 8 on 33, and 17 on three (V).
- **AAC files.** Enhanced podcasts are AAC with a chapter `text` track (titles, and optionally URLs and pictures in
  further tracks). Descriptions in the file live in `ilst` (`desc`, `ldes`), which 3.1.1 never reads.
- **MP3 files.** Chapters in ID3v2 `CHAP` and `CTOC` frames, descriptions in `COMM` or `TIT3`; 3.1.1 takes its
  strings from the database, not the tags (I).

## 3. What an enhancement would add

Using the list mechanism from [ticket 0045](apple-list-screens.md#proposal) and the nested lists from
[ticket 0053](nested-lists.md):

- **Entry.** Apple's episode list (`0x2616`) stays as it is. A hold on an episode row opens Options
  ([the hold menu](hold-menu.md)) with "Chapters" when the episode has any and "Description" when it has one. Both
  then open core lists, so Podcasts > show > episodes stays Apple's and the drill-down is one core list deep, which
  avoids the "a list opened from a list replaces the first" limit.
- **Chapters list.** Title: the episode's title. One row per chapter, "12:30 Chapter name", read by row index as
  each row draws. For a database chapter list, the names and times are already in the heap behind track `+0xa8`
  (the object's layout is to be read; the blob is there). For an AAC chapter track, the times are in the core's
  chapter table from 0071 and the name of chapter N is text sample N, reached through the `text` track's `stsz`
  and `stco` and read from the file through Apple's cached read. Choose: start the episode at that chapter, by the
  same seek Next uses. The ticks and Next already work for AAC; for MP3 with database chapters, choose is the only
  way to jump, since Next does not.
- **Description list.** Title: the episode's title. The description wrapped to the row width (about 20 characters
  in Apple's list font), one row per line, computed on demand from the string; choose does nothing. Kind 18, the
  subtitle, could be the first rows, but 3.1.1 skips it, so it needs the hook below.
- **Heap.** The cheapest form keeps nothing new in the heap. Better still, a hook on the importer's kind 14 case
  (`0xb6e34`) could record only the `mhod`'s file offset in the `iTunesDB` (4 bytes a track, or a small table) and
  skip the string, giving back the 90 KB or more the device's descriptions take, and the Description list would read
  the text from the database file when opened. The same hook on the default path (`0xb6ec4`) could note kind 18.
- **Now Playing.** Showing the current chapter's name on Now Playing is not a list; it needs a Now Playing hook,
  like the core's Up Next row. It is the most visible gain and the hardest.

Nothing here needs the host: the data is in the database and files the sync tool already writes.

## The database chapter object (ticket 0135)

Read by disassembly and measured in rainbow-emu on 2026-12-07, on the 0051 podcast library rebuilt by
`rainbos-4g/research/0135-chapters` (testlib, `poddb.py`, the 0052 probe tool).

**The object (V, M).** The kind 17 case (`0xb6e54`) reads the `mhod`'s body with `0x4d208`, and `0x3d304(length,
body, &object)` parses it into a tree of atoms (`0x93788`) and wraps it in a 0x44-byte object made by `0x3d290`.
The importer drops the track's old object with `0x3d8ec` and stores the new one at track `+0xa8`. Layout:

| Offset | What |
|---|---|
| `+0x0` | `'chpd'` |
| `+0x4` | reference count; `0x3d8ec` drops one and frees the object at 0 (`0x3d398`) |
| `+0x8`, `+0xc` | the `hedr` atom's two data words, byte-swapped by `0x3d834`; `+0xc` bit 0 says the chapters have names, bit 1 sets track `+0x18` bit 6 |
| `+0x14` | the chapter count, the number of `chap` atoms in the `sean` (`0x93634`) |
| `+0x18` | the atom tree of the kind 17 body |
| `+0x1c`, `+0x20` | lookup trees built on first use |
| `+0x2c` to `+0x40` | a cache of the last chapter found by time |

Each `chap` atom is `{size, 'chap', start ms, children 1, 0}` followed by a `name` atom `{size, 'name', 1, 0, 0,
units (16 bits), UTF-16BE}`; the `sean` holds the `chap`s in order and then the `hedr`. The functions an extension
can call, all with the object first:

| Function | Does |
|---|---|
| `0x3d67c(object)` | the chapter count, `+0x14` |
| `0x3d638(object, n)` | chapter n's start in ms, n from 1 |
| `0x3d198(object, ms, 'name', 0, bytes, buffer)` | the name of the chapter playing at `ms` into `buffer` as a 16-bit count of units and the units, in the CPU's byte order, at most `bytes`; returns 0, or `-50` when `+0xc` bit 0 is clear |

The development player's three lists are 8 or 9 chapters with `hedr` data `0, 1` (V), so their names are readable.

**Next and Previous (V, M).** Holding the episode, the audio object (`[preferences + 4]`) keeps a copy of the
track's object at `+0x1700`. Next and Previous run `0xa8a2c(audio, forward, &flag)`, which needs `[audio + 0x2994]`
bit 7, takes the count from `0xa80ac`, the current chapter from `0xa81a8` and the target's start and name from
`0xa8114`, and seeks with `0xa9c14(audio, ms)`. Each of those three takes the database object when `[audio +
0x2ac]` bit 29 is set and the AAC table (`0xdc728`, `0xdc848`, `0xdc8a4`, through `0xdc76c` and the table at
`0x103c99c8`) otherwise. On the MP3, `0xa8114` filled the start, 120,000 ms, and then returned `-50` from the name
lookup, so `0xa8a2c` gave up and Next fell through to the track (M). The 0051 library's `hedr` had data `0, 0`,
not iTunes' `0, 1`. With `0, 1`, stock 3.1.1 moves by database chapter on the MP3: Next from 0:03 to 2:02 and
4:02, Previous twice back to 0:02 (M). Nothing needs hooking for lists iTunes writes.

**AAC chapter names (V, M).** None are in RAM. `0xdc76c` copies only the chapter track's starts, and `0xdc848`
answers every name with 0 units. The names are the `text` samples of the chapter track in the file. 3.1.1 also has
script natives over these calls, unused by any stock screen: `0x6bb00` the current chapter, `0x6bb34` its name,
`0x6bba8` a start and `0x6bc30` the count.

## Not settled

- Whether an AAC file with both a chapter track and a kind 17 list uses the list: the player's chapter calls take
  the database object when the audio object's `+0x2ac` bit 29 is set (V), and that bit was set for the MP3 with a
  list and clear for the AAC file without one (M); where it is set is not traced.
- Whether a database with type 2 before type 3, as early iTunes 4.9 may have written, loses the show grouping.
- Whether the `mhit` unplayed flag draws a bullet on 3.1.1; testlib wrote none.
