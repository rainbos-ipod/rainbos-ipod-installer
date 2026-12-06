# Research: where the Now Playing list's bytes go, and how to shrink them

> **Findings only.** Measured on 2026-12-06 by static disassembly of the stock 3.1.1 image and by scripted runs
> in `rainbow-emu` on generated libraries, with a research stub that replaces three of Apple's list functions.
> Nothing was written to a player. Which option RainbOS takes is for a fix ticket and
> [the firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0056](../../issues/initial-research/0056-where-the-now-playing-list-s-bytes-go.md). Coordinates as
in [the run-time findings](osos-runtime-capabilities.md): image offsets, code running from the alias at `0`, RAM at
`0x10000000`. Confidence is **V** (verified in the emulator, or by reading values the emulator printed), **I**
(inferred from disassembly) or **G** (guess). The list and entry layouts extend those of
[the up next findings](up-next-queue.md#a-list-and-its-entries-v-for-the-fields-read-in-the-run-i-for-the-rest).
The stub and its runs are in rainbos-4g's
[`research/0056-now-playing-list`](../../../rainbos-4g/research/0056-now-playing-list/).

## Answer

1. **`0x9d768` holds the list's entries.** It is the return from the allocator in `0x9d74c`, which grows a
   fixed-size pool by one block. Every list makes its own pool of 48-byte items, 25 to a block of 1,236 bytes,
   and takes one item for each song it holds. On 5,000 tracks the 202 blocks are 201 blocks of entries (5,000
   songs and the list's two roots) and one 23,556-byte block of an unrelated pool that playback takes once. So
   the list costs 49.4 bytes a song for its entries, not 54.4; the rest was the fixed block (V).
2. **The arrays are Apple's order caches, and three of the five duplicate each other.** A list caches, for each
   order it is asked about, its songs in that order (`+0x264`), its entries with groups in that order (`+0x12c`),
   and (entry, position) pairs sorted by entry for the reverse lookup (`+0x300`, `+0x1c8`). Shuffle Songs builds
   five: songs in list order, entries in list order, entries by ID, songs in shuffle order, and the shuffle
   order's pairs, 24 bytes a song. For a list of songs built in one pass, the first three are the same array word
   for word, and list order is the library's own order, song for song (V).
3. **Yes. Every list counts its songs in a halfword**, at its root's `+0x2e`, groups at `+0x2c` (V). The largest
   library is 65,535 songs: a generated library of 65,535 boots to the menus in the emulator, and one of 65,537
   never finishes the import and writes to unmapped memory 33 million times (V). Memory runs out long before that
   for the Now Playing list: stock plays Shuffle Songs on 22,000 songs and stalls on the first song at 28,000 (V).
4. **Trimming the caches saves 20 bytes a song, 27%, and keeps everything working.** Answering positions by
   scanning the play order instead of the pairs, finding entries by ID in the play order instead of a third
   copy, and freeing list order once the shuffle order is built, brings Shuffle Songs from 73.6 to 53.6 bytes a
   song, the same on a hard disk and on flash. It plays 28,000 songs with 546 KB free where stock stalls, and up
   next's checks pass with it (V). Going further means not copying the library: a window of the list built on
   demand, at 2 bytes a song for a shuffle, up to the halfword limit (I).

| Option | Heap a song, Shuffle Songs | Heap a song, in order | Hard disk | Flash | Largest library | Confidence |
|---|---:|---:|---|---|---|---|
| Stock | 73.6 | 69.4 | the same | the same | about 23,000 | V |
| A. Trim the order caches | 53.6 | 53.4 | the same | the same | about 30,000 | V for the bytes, I for the limit |
| B. Play the library's own list | about 4 to 12 | about 0 to 8 | the same | the same | 65,535 | G |
| C. A window built on demand | 2, plus about 27 KB | 0, plus about 27 KB | the same | the same | 65,535 | I |
| D. C with the order in a file | 0, plus about 27 KB | 0, plus about 27 KB | each refill reads the volume | each refill reads the volume, cheaply | 65,535 | I |

"In order" is Music > Songs from a song; opening Songs adds 8 bytes a song for the library list's own caches in
every option. The cost a song is the same on a hard disk and on flash because the list never touches the disk
and, with [ticket 0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md)
parked, both keep Apple's read-ahead cache: the emulator gave the same free heap, to the byte, with
`--disk-kind hdd` and `--disk-kind flash` on 1,000 and 5,000 songs (V). The largest library assumes the 1.7 MB or
so that the main menu leaves after Shuffle Songs' fixed 305 KB, which varies from 1.5 to 2.0 MB with how the cache
rounds.

## 1. The entries: `0x9d768` and the list helpers

### The pool (V)

Lists take their entries from Apple's fixed-size pool, whose descriptor is tagged `'FixA'` and whose blocks are
tagged `'FixL'`.

| Function | What it does |
|---|---|
| `0x9d7ec(size, per block, &pool)` | makes a 16-byte pool descriptor; the item size is rounded up to 16 |
| `0x9d74c(pool)` | grows the pool by a block of `size × per block + 0x24` bytes and threads its items into a free list. `0x9d768` is the return from its allocation |
| `0x9d6cc(pool)` | takes an item from the first block with one free, growing the pool if none has |
| `0x9da00(database, kind, flags, &list)` | makes a list: a `0x3b8`-byte `'plst'` object with an ID from `0x7956c` and `+0xa8` = 1, then `0x8ba74` |
| `0x8ba74(list)` | makes the list's pool, `0x9d7ec(0x30, 25, list + 0x20)`, and its two roots at `+0x24` and `+0x28` |
| `0x9d92c(manager, &list)` | makes a playing list, of kind `'file'`, through `0x9da00` |
| `0x9dbcc(list)` | makes an entry: an item from the list's pool, its list at `+0`, an ID from `0x7956c` at `+0x10` |
| `0x9db98(n)` | makes an order cache: `0x14 + 4n` bytes, capacity at `+4`, count at `+0xc`, entries from `+0x10` |
| `0x9d5e0`, `0x9d66c` | take from and free a static pool of 7,840-byte items, three to a block, used by `0xa9594` in the audio path |
| `0x9d850`, `0x9d8bc` | the same for 5,216-byte items, used by `0xaa3a8` |

So a list of n songs holds `ceil((n + 2) / 25)` blocks of 1,236 bytes: 49.44 bytes a song, 48 for its entry and
1.44 for its share of the block header. On 5,000 songs that is 201 blocks and 248,436 bytes, and the 202nd block,
`0x5c04` bytes from `0x9d5e0`'s pool, makes 271,992, the heap report's total to the byte. On 1,000 songs a trace of
`0x9d764` showed 41 blocks of `0x4d4` bytes and the one of `0x5c04` (V). Items return to their block when an entry
is removed, and the blocks go only when the list is destroyed (I).

### An entry (48 bytes)

| Offset | Holds | Confidence |
|---|---|---|
| `+0` | its list | V |
| `+4`, `+8`, `+0xc` | parent, next, previous | V |
| `+0x10` | its ID, from a global counter, so increasing in the order entries were made | V |
| `+0x18` | the ID of the entry it was copied from: in the playing list, the library list's entry | V |
| `+0x1c` | flags; `+0x1d` bit 0 marks a group, such as a root | V |
| `+0x20` | the track | V |
| `+0x24` | sort key; after a shuffle, the entry's position in the shuffle order, 0 to n − 1 | V |
| `+0x28` | the next entry of the same track, in any list | V |
| `+0x14`, `+0x2c` | zero in every dump | V for the value, unknown use |

The playing list is a copy of the library list: `0x48878` copies each kept entry of the browse list with
`0x47ea4`, which makes the entry with `0x9dbcc`. For Shuffle Songs the browse list is the library list itself, the
list with every song, which keeps its own entries from the import.

## 2. The three arrays of 4 bytes a song

### What a list caches (V)

| Slot | Built by | Holds | Read by |
|---|---|---|---|
| `+0x264 + 4 × order` | `0x3a768` | the songs in that order | `0x6e400(list, order, filter, i)`, the i-th song |
| `+0x300 + 4 × order` | `0x3a590` from `+0x264` | (entry, position) pairs sorted by entry address | `0x7205c(entry, order)`, an entry's position, by binary search in `0x652f4` |
| `+0x12c + 4 × order` | `0x3a63c` | every entry, groups too, in that order | `0x6e4ac`, the i-th entry, and `0x65394(list, id)` with order 4, by ID |
| `+0x1c8 + 4 × order` | `0x3a590` from `+0x12c` | pairs, as `+0x300` | `0x72108`, an entry's position counting groups |

Order 1 is the list's own order: `0x3a768` and `0x3a63c` walk the list's tree with `0xdda0c`. Any other order
copies order 1's array with `0x480a0` and sorts it with `0xd1edc`. Order `0x27` is the play order, and `0x9afbc`
turns it into `+0xa8` (1 for the playing list), or into 2 when the list is shuffled (`+0xe4` bit 0). Order 2 sorts
by the sort key `+0x24`, which the shuffle sets. `0x6e4ac` and `0x72108` hand over to `0x6e400` and `0x7205c` when
the list has no groups, so on a list of songs only `0x65394` builds `+0x12c` (V for the calls in the trace).
Apple drops all of a list's caches at every insert, through `0x53478`, and rebuilds each when it is next asked
for ([up next findings](up-next-queue.md#adding-0x47ea4-v)).

### What Shuffle Songs builds (V, on 1,000 and 5,000 songs)

| Allocation site | Through | Slot | Holds | Duplicates |
|---|---|---|---|---|
| `0x9dbb0` | `0x3a7ac` | `+0x264[1]` | songs in list order | the library list's order, song for song |
| `0x9dbb0` | `0x3a698` | `+0x12c[1]` | entries in list order | `+0x264[1]`, word for word, with no groups |
| `0x480b4` | `0x3a814` | `+0x264[2]` | songs in shuffle order | nothing |
| `0x480b4` | `0x3a700` | `+0x12c[4]` | entries by ID, for `0x65394` | `+0x12c[1]`, word for word, while the list holds only entries copied in one pass |
| `0x3a5a8` | `0x3a590` | `+0x300[2]` | the shuffle order's pairs, 8 bytes a song | nothing |

Playing in order from Songs builds `+0x264[1]`, `+0x12c[1]`, `+0x12c[4]` and `+0x300[1]` instead: 20 bytes a song
over the entries, 69.4 in all, which matches the heap report's 69.8 (V). The checks above compared the arrays
word for word in the emulator. The playing list's songs in list order were the library list's in its order 1, song
for song, and the library list keeps that order in its own `+0x264[1]` from the import, along with an identical
`+0x264[2]` (V). The playing list's arrays hold its own entries, so they are not the same words, but they hold
nothing the library list doesn't.

The shuffle itself, `0x4b5cc`, also copies list order with `0x480a0` from `0x4b614` while it runs, and Albums and
Album Mix add 16 bytes a song of groups and a second copy while they run
([album shuffle findings](album-shuffle.md#the-shuffle-v)). Those are freed when the shuffle returns, but they set
the peak.

### How often Apple asks (V)

The caches are binary searches because Apple asks a lot. While a 30-second song played, in 10 s the player called
`0x65394` 610 times from `0x70e88` and 610 from `0xa82f4`, and `0x7205c` 610 times from `0x70e9c`: three lookups
61 times a second, and 6 a second each from `0x72724`, `0xa845c` and `0x72738`. They come from the next-song
lookup `0xa82c0` and from `0x70e50`. A plain scan of a 25,000-song list would read about 12,500 entries each time, about
2 million a second. They nearly all ask about the playing song and the next one, though, so a scan that first
tries the positions it answered last almost never scans (below).

## 3. Halfword counts and the largest library

**The counts (V).** The root's `+0x2e` counts songs and `+0x2c` groups, both halfwords. Inserting adds to them with
`ldrh`/`strh` at `0x977cc` to `0x977e0` in `0x9771c`, and removing subtracts at `0xdf904` to `0xdf918`. Readers
use `ldrh`: `0x6e42c` bounds the i-th song, `0x3a7a8` sizes the songs array, `0x3a684` the entries array, and
`0x47f94` the add. The import counts tracks in a word at the database manager's `+0xa80`
([run-time findings](osos-runtime-capabilities.md#track-count)), but the library list it fills is a list like any
other, so the 4G behaves as RepriseOS reports for the Classic.

**What happens past it (V in the emulator).** The same script ran on `testlib` libraries of 65,535, 65,537 and
66,000 songs without audio, waiting 200 s of emulated time before pressing Select:

| Songs | Import | Free heap at 200 s | Screen |
|---:|---|---:|---|
| 65,535 | exits at 149 s | 2,161,420 | the menus; selecting Songs takes 525 KB, its list's caches |
| 65,537 | never exits; 33,387,655 writes to unmapped addresses | 5,067,040 | blank |
| 66,000 | never exits; writes to unmapped addresses | 4,775,604 | blank |

Which write goes wild was not traced; a count that wrapped against one that didn't is the likely cause (I).
So the 4G holds at most 65,535 songs, whatever the memory, and any list RainbOS builds must stay under it too, as
up next's cap of 60,000 already does.

**Before that, memory.** Shuffle Songs on stock plays 22,000 songs with 52 KB free
([heap report](heap-at-run-time.md#cost-per-track)). On 28,000 it builds all five caches, leaves 257 KB, shows
"1 of 28000" and never moves past 0:00 of the first song in 30 s (V). Playback's own fixed 273 KB, with a 256 KiB
buffer from `0x121440`, probably comes after the list and no longer fits (I).

## 4. Smaller shapes

### A. Trim the order caches (V)

Three replacements remove 20 of the 24 bytes a song of caches and change nothing a person sees:

| Replaces | With | Saves a song |
|---|---|---:|
| `0x7205c(entry, order)` | a scan of `+0x264[order]`, after trying the positions it answered last; so `+0x300` is never built | 8.00 |
| `0x65394(list, id)` | a scan of the play order's `+0x264` for the ID, the same way, then a walk of the list's tree for an ID it doesn't hold, such as a group's; so `+0x12c[1]` and `+0x12c[4]` are never built on a list without groups | 8.02 |
| `0x3a768(list, order)`, wrapped | on a shuffled list, frees `+0x264[1]` once the shuffle order is built; Apple rebuilds it from the tree if asked | 4.01 |

The stub `trim.c` does this with a branch over the first instruction of each. A hint is trusted only after reading
the array, which is current while its slot points at it because Apple frees the caches whenever the list changes;
so a stale hint costs a scan, never a wrong answer. Measured over 1,000 and 5,000 songs, five seconds into play:

| | Stock | Trimmed |
|---|---:|---:|
| Shuffle Songs, bytes a song | 73.61 | 53.59 |
| Music > Songs from the first song, bytes a song, with Songs' own 8 | 77.29 | 61.30 |
| Fixed | 305.6 KB | 305.5 KB |
| Shuffle Songs on 28,000 songs | stalls on the first song, 257 KB free | plays 27 songs in 30 s, "27 of 28000", 518 KB free |

On 5,000 songs, in the first five seconds of Shuffle Songs, the stub answered 335 position lookups and 563 ID
lookups with four scans that read 20 entries in all. Each run checked that the songs played followed the play
order: shuffle positions 0, 1, 2 and on, or each entry's next link in order (V). Ticket 0067's up next check, with
Play Next, Play Later and an album added after the playing audiobook, passed with the stub installed: 1,575
position and 2,812 ID lookups, eight scans, 72 entries read (V).

What it requires:

- **Of the core:** three function replacements, a few hundred bytes. The hints cost 16 bytes.
- **Of up next:** nothing. Its inserts drop the caches as now and the scans find the new entries. The rebuild after
  each add allocates 4 bytes an entry, about 20 KB on 5,000 songs, instead of 20, about 100 KB: the up next
  findings counted the play order's 12, and the next ID lookup also rebuilds `+0x12c[1]` and `+0x12c[4]` (I).
- **Of shuffle and Album Mix:** nothing; Apple's shuffle runs unchanged. Their peak is still list order plus the
  shuffle's working copy while it shuffles, 57.4 bytes a song at the peak, and 16 bytes a song more for Albums
  and Album Mix. So the largest library is about 30,000 for Shuffle Songs and about 24,000 with Albums or Album
  Mix (I), more when the read-ahead cache rounds in their favour, as on 28,000.
- **Of the player:** nothing per medium. Each lookup reads RAM only.

### B. Play the library's own list (G)

Apple already plays On-The-Go in place instead of copying it (`0xa718c`, I). Pointing the playing list at the library
list for Shuffle Songs and an unfiltered Songs would save the 49.4 bytes of entries and leave the library list's
caches, part of which it already keeps. But the shuffle writes its positions into the entries' sort key and sets
the list's shuffle flag, and the library list's other orders, which Songs and the browse screens read, sort by
keys of their own; whether they survive is unknown. Up next would add songs to the library itself, so the first
Play Next would have to copy the whole list, at the size where copying fails. Not recommended without a run.

### C. A window built on demand (I)

The playing list holds a window, say the 500 songs from a few before the playing one, copied from the library list
with `0x47ea4`; RainbOS keeps the play order as a halfword index into the library list's order, 2 bytes a song,
none in order, and refills the window when the next-song lookup nears its end. Cost: about 27 KB fixed for 500
entries and their one cache, plus 2 bytes a song when shuffled, up to the halfword limit. 65,535 songs take 128 KB.

What it requires:

- **Of the core:** hooks on the next- and previous-song lookups (`0xa82c0` and its callers) to refill and trim
  the window, and on `0x7205c` and the root's count to report "n of N" for the whole library rather than the
  window. Repeat All and Previous past the window's start need the same.
- **Of shuffle and Album Mix:** Apple's shuffle works on a whole list, so RainbOS shuffles its index itself, with
  Songs, Albums and Album Mix reimplemented from [the album shuffle model](album-shuffle.md#the-shuffle-v),
  including its fix of the inner shuffle. Album grouping reads the library list's album order, slot 6.
- **Of up next:** inserts into the window work as now. A refill must append after the last song of the index, not
  after anything up next added, and up next's entries must survive a trim of the songs behind.

### D. The window with its order in a file (I)

As C, with the index on the data volume instead of in RAM. It saves C's 2 bytes a song, at most 128 KB, and costs
a read at each refill: on a hard disk that spins the drive up unless the refill rides a read-ahead, and on flash it
is cheap. Not worth the disk traffic while C fits.

### Rejected: smaller entries

Every list function reads Apple's 48-byte entry. Ten of its twelve words are in use, and the pool rounds items up
to 16 bytes, so only a 32-byte entry would save anything, and that would mean replacing the list code itself.

## Notes for other tickets

- **A fix ticket** can take A as it stands: it is small, measured, and leaves shuffle, Album Mix and up next
  unchanged. C is the route past about 30,000 songs, and is a feature-sized piece of work.
- **[0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md):** none of the
  options here depends on the smaller read-ahead cache. If it returns, each fits more songs on flash.
- **Up next:** the cap of 60,000 stays right; the list's count wraps at 65,536 and the import fails past 65,535.
- **rainbow-emu:** `break_log` built at `e03179f` fails the last check of 0067's `run.py` on stock (after Next only
  one song plays), and `break_log` built at `2f01682` passes it. The runs here used `2f01682`; the heap probes
  agree with `rainbow-emu-f1` scripts.

## Method

Static reads used the capstone helpers from [the TCmd findings](tcmd-bytecode.md#method). The runs used
`rainbow-emu`'s `break_log`, built from commit `2f01682` outside the repository, with breakpoints on the functions
named above and `peek` of the lists and arrays, and the `rainbow-emu-f1` snapshot with scripts for the free-heap
probes, the hard-disk and flash comparison and the 65,535-song boundary, on board `0x50013`. Libraries came from
`testlib --tracks <n> --audio`, one-second silent songs; the lookup rate used 60 songs of 30 s. The stub,
`run.py` (the variants and their checks), `up_next_check.py` (0067's check with the stub) and how to run them are
in rainbos-4g's [`research/0056-now-playing-list`](../../../rainbos-4g/research/0056-now-playing-list/).
