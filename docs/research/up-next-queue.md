# Research: an up next queue on 3.1.1

> **Findings only.** Measured on 2026-12-05 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu` with breakpoints, on rainbos-4g's `books.img` (100 one-second songs and 21 long audiobooks) and
> `e1.img` (100 songs). One experiment loaded a small C stub into unused RAM and put a branch over two instructions
> of the image in RAM; nothing was written to a player. The prior art is read from public sources: RepriseOS's
> [Playback Queue extension](https://github.com/RepriseOS/extensions/tree/main/extensions/playback-queue)
> (GPL-3.0, read for behaviour only, no code taken) and Pixo Plus's
> [user manual](../../../ipod-mini-pixo-plus/docs/USER_MANUAL.md#chapter-3-queueing-and-live-session-control) and
> sources (MIT).

Answers [ticket 0067](../../issues/features/0067-an-up-next-queue-on-3-1-1.md) for
[ticket 0075](../../issues/features/0075-up-next-queue-in-the-emulator.md). Coordinates are as in
[the list-screen findings](apple-list-screens.md): image offsets, code running from the alias at `0`, RAM at
`0x10000000`. Confidence is **V** (verified in the emulator, or by reading values the emulator printed), **I**
(inferred from disassembly) or **G** (guess). **R** marks what another project reports and we did not check.

## Answer

1. **Prior art.** Both projects put Play Next and Play Last behind a long press of Select on a song, album or
   artist row, in a short list of actions. Play Next goes straight after the playing song, so the latest Play Next
   plays first; Play Last goes to the end; an album keeps its order; the playing song never stops. Both have a
   queue screen that lists what comes next and edits it with a second long press. Neither shows a confirmation on
   success; Pixo Plus shows "Unavailable" when an add fails.
2. **The playing queue.** ipod-enhanced's offsets hold (V): the database manager's `+0x44` is the playing queue,
   `+0x48` is On-The-Go, and the audio object's `+0x2a4` and `+0x2a8` are the queue and the playing entry. `+0xa70`
   is the database, and its "lock" is Apple's hold and release of the database, `0x98b48` and `0xdfa74`. `0x47ea4`
   is more than an append: its third argument is a position, `{parent, after}`, so the same call inserts after the
   playing entry. A stub used it to add songs and an album after the playing song and at the end, while a
   12-hour audiobook kept playing, and the player then played them in that order. Remove `0x515e0` is read
   statically only (I).
3. **The key.** Holding Select on a row is key `(2, 0x6f)` (V). In every browse list it ends in one native,
   `0xb1cd4(manager, row)`, Apple's add to On-The-Go, with row −1 for a whole album or artist. That is the one hook
   site the feature needs. A choice from an extension's list reaches C as in
   [0045](apple-list-screens.md#a-list-from-an-extension): the `(3, 0x6f)` handler is a tagged extension function
   ID, and the function reads the row with `0x1b758`.
4. **Memory.** Each added song costs one 48-byte queue entry from the queue's pool, about 54 bytes with the pool's
   overhead, kept until the next selection replaces the queue. Each add also drops the queue's order caches, which
   Apple rebuilds on the next lookup at 12 bytes for every entry in the queue, so a 5,000-song queue reallocates
   about 60 KB after each change. The queue counts entries in a halfword, and nothing in `0x47ea4` stops it at
   65,535.

**Recommendation for 0075:** holding Select on a song or album row opens a three-row list, Play Next, Play Later
and Add to On-The-Go, and an Up Next item at the end of the Music menu lists what comes next. Details are under
[Recommendation](#recommendation-for-0075).

## 1. How RepriseOS and Pixo Plus present it

| | RepriseOS (iPod Classic, Playback Queue extension) | Pixo Plus (iPod mini 2G, 1.4.1) |
| --- | --- | --- |
| How to add | Hold Select on a song, album, artist or audio podcast episode; the Classic's own context menu gains rows | Hold Select on a song or album row; an action list titled "Options" opens |
| The choices | Play Next, Play Last | Songs: Play Next, Play Last, Browse Album, Browse Artist, Add to On-The-Go (Remove from On-The-Go inside that playlist). Albums: Play Album Next, Play Album Last, Browse Artist, Add to On-The-Go |
| Order | Play Next inserts at the front of what is to come, Play Last at the end; albums and artists keep their order | Play Next is last in, first out; Play Last is first in, first out; albums keep track order, unshuffled even with Shuffle on |
| What shows it worked | No message in the code; the added items appear in Up Next | The sheet closes back to the list; on failure its title becomes "Unavailable" |
| Where the queue is seen | Up Next, in Music by default or in the Main Menu (two settings), and in the Now Playing context menu. Rows show title and artist; "No Upcoming Items" when empty | Playing Queue, from Now Playing's long-press sheet. It opens centred on the playing song, marked with a speaker, and follows playback live |
| Editing | Hold Select on an item: Move to Top, Move Up, Move Down, Move to Bottom, Remove, Browse Album, Browse Artist, File Info, Clear Up Next (a Clear or Cancel question, Cancel highlighted) | Hold Select on a row: Move to Play Next, Remove from Queue, Clear Upcoming; the playing song can't be moved or removed |
| Selecting a queued item | Plays it; the items before it stay in the history for Previous | Jumps there in place; the playing row returns to Now Playing |
| Nothing playing | Adding builds the queue; Play/Pause starts it | The song starts a new queue |
| Saved playlists | Playing a selection from the library replaces the queue | The first edit of a queue that is On-The-Go or a synced playlist detaches a copy, so saved playlists don't change |

Both edit Apple's own playing list in place with Apple's copy primitive, the Classic's
`MediaList_CopyEntryAtPosition(entry, list, {root, after}, 0)` and the mini's `0x46fac`, the same function as the
4G's `0x47ea4` (R). With Shuffle on both renumber the shuffle ranks so the new songs come next (R). After an edit
RepriseOS clears the prepared next track and resets the playback source; Pixo Plus clears its prefetch state, the
audio object's `+0x233` and two bits of `+0x29b4`, and calls the list's changed notification (R).

## 2. The playing queue on 3.1.1

### Who holds it (V)

| Where | Holds | How it was checked |
| --- | --- | --- |
| manager `+0x44` | the playing queue, a list | 0 before the first play, then the new list after Select on a song |
| manager `+0x48` | On-The-Go | the target of Apple's hold-Select add, `0x47ea4(entry, [manager+0x48], 0, 0)` |
| manager `+0xa70` | the database | Apple's adds bracket their copies with `0x98b48([manager+0xa70])` and `0xdfa74(...)` |
| manager `+0xa78` | the browse filter byte | passed to the add as the filter (I) |
| `[manager]` | the preferences object | `+0xb46` is its dirty byte, set after an On-The-Go add (I) |
| `[[manager] + 4]` | the audio object | `+0x2a4` equals manager `+0x44` while it plays |
| audio `+0x2a8` | the playing entry | changes at each song's end and on Next, by stores at `0xa9210`, `0xa9424` (clear) and `0xa96b8` |
| browse object `+0x1c` | the manager | `0xb200c` reads it (I) |

In this run the manager was `0x11f34d68`, the audio object `0x11f377d4` and the queue `0x11e894dc` (`e1.img`).

### A list and its entries (V for the fields read in the run, I for the rest)

| Object | Offset | Holds |
| --- | --- | --- |
| list | `+4` | `'plst'`, `0x706c7374` |
| | `+8`, `+0xc` | the preferences object, the database |
| | `+0x20` | the pool its entries come from (`0x9d6cc`) |
| | `+0x24` | the root entry |
| | `+0x2c` | the message sender that sends `'apli'` after an add and `'dpli'` before a remove |
| | `+0xa8` | the sort order it plays in when not shuffled; 1, list order, for a queue made from Songs |
| | `+0xdc` | repeat, a halfword: 0 off, 1 one, 2 all |
| | `+0xe4` | flags; bit 0 is shuffle, and then it plays in order 2 instead of `+0xa8` (`0x9afbc`) |
| | `+0x264 + 4 × order`, `+0x300 + 4 × order` | the order caches: entries in that order, and (entry, position) pairs sorted by entry for the reverse lookup |
| entry | `+0` | its list |
| | `+4`, `+8`, `+0xc` | parent, next, previous |
| | `+0x10` | an ID from a global counter (`0x7956c`) |
| | `+0x1d` | flags; bit 0 marks a group |
| | `+0x20` | the track record |
| | `+0x24` | sort key, the entry's own ID when copied |
| | `+0x28` | the next entry of the same track |
| root | `+0x20`, `+0x24` | first and last child |
| | `+0x2c`, `+0x2e` | group and track counts, halfwords |

### How it changes (V unless marked)

- **Playing from a list makes a new queue.** Select on a song runs `0xa7168(manager, row)`. Unless the browse list
  is On-The-Go itself, it destroys the old queue with `0x5378c`, makes a list with `0x9d92c`, copies every kept
  entry of the browse list into it with `0x48878` (one `0x47ea4` call per song, 100 for `e1.img`), stores it at
  manager `+0x44` and starts the chosen entry with `0xa91b0(audio, entry)`. When the browse list is On-The-Go,
  the queue is On-The-Go itself, so changing it would change the saved playlist (I, `0xa718c`).
- **Playing moves a pointer.** At a song's end and on Next the audio object stores the next entry at `+0x2a8`. The
  entries stay in the list, so the count in "1 of N" does not fall as songs play.
- **The next song is looked up, not prepared once.** `0xa82c0(audio, queue, id, flags)` finds the next playable
  entry through the queue's order caches (`0x70e50`, `0x6e400`). It also runs on a key press, as the trace of a
  hold showed, probably to prefetch the next file (I). Because each insert drops the caches, the lookup sees new
  entries without any extra notice.

### Adding: `0x47ea4` (V)

`0x47ea4(source entry, target list, position, 0)` copies the source entry into the target and returns the copy, or
0. It allocates the entry from the target's pool (`0x9dbcc`), points it at the same track, links it into the
track's chain of entries, and inserts it with `0x9771c(entry, position, 1)`. `position` is 0 for the end of the
root, or a pointer to `{parent, after}`: `after` 0 puts it first, −1 last, and an entry puts it after that entry.
`0xaa7d0` refuses a position whose parent belongs to another list. `0x9771c` adds to the counts of every parent,
drops the list's order caches through `0x53478` (slots 1 to 38, seen in the trace), and
`0x47ea4` then sends `'apli'`. Groups are copied recursively.

Apple's hold-Select add reaches it in two ways:

| Path | Calls |
| --- | --- |
| hold Select on a song row | script `0x81e` → browse member `0xf0`, `0xb200c(browse, row)` → `0xb1cd4(manager, row)` → `0x472f0(manager, browse list, order, filter, row, On-The-Go)` → `0x47ea4(node, On-The-Go, 0, 0)` from `0x4736c` |
| hold Select on an album or artist row | scripts `0x82e` and `0x83e` select the row (`0xea`, `0xe8`), then `0xf0(−1)` → `0xb1cd4(manager, −1)` → `0x48878(manager, browse list, order, filter, On-The-Go)` → one `0x47ea4` per kept song from `0x48964` |

`0xb1cd4` refuses if On-The-Go would pass 1,000 songs, sets the preferences' dirty byte, and on success
`0xb200c` calls `0xe0de4(browse)`, the same call ipod-enhanced makes after its own add (I for what it draws). The
order and filter come from `0x79418(manager)` and manager `+0xa78`; the browse list from `0x6bdac(manager)`.

### Checking ipod-enhanced's offsets

| Claim | Result |
| --- | --- |
| query `+0x44` owns the playing queue | V |
| `+0x48` is On-The-Go | V |
| audio `+0x2a4`, `+0x2a8` name the queue and the playing entry | V |
| changes take the lock at query `+0xa70` | V for the calls; the "lock" is the database's hold and release, `apple_hold_pools` and `apple_release_pools` in `apple.ld` |
| append `0x47ea4` | V, and it inserts at a position too |
| 1,000-entry On-The-Go limit | V statically, in `0xb1cd4` at `0xb1d24`; it is not in `0x47ea4` |
| remove `0x515e0` sends `'dpli'` before freeing | I: `0x51608` sends the literal through `0xc77d4` before unlinking; not run |

### The emulator run (V)

The stub in [rainbos-4g's `research/0067-up-next-queue`](../../../rainbos-4g/research/0067-up-next-queue/) puts a
branch at `0xb1cd4` and at `0x47ea4`. While its mode word is 1 or 2, the `0x47ea4` handler changes On-The-Go to
the playing queue, and the position to `{root, playing entry}` (Play Next; each later song of one hold goes after
the one before it) or to 0 (Play Later). The run plays the 12-hour audiobook at the top of Songs, then:

| Step | Result |
| --- | --- |
| Play Next on Ansamor Selven, Play Later on Anzelven, Play Next on Brikel | the queue grew from 121 to 124; from the playing entry it read audiobook, Brikel, Ansamor Selven, then the old next; Anzelven was last |
| hold with mode 0 | Apple's own add to On-The-Go, untouched |
| Play Next on the album Çator Ulgorbri, from Albums | its 11 songs went after the playing entry, in album order; 135 entries |
| Now Playing | "1 of 135", 0:23 played: the audiobook played through all five holds without a restart, and the playing entry never changed |
| Next, then 30 s | the player played the 11 album songs, Brikel, Ansamor Selven, then the audiobook's old next song, in that order, by Next and by each song's end |

`run.py` checks all of it and prints PASS.

**An unexplained stall.** In an earlier order of the same steps (Play Next, Next, then 3 s of play, then a hold on
an album), the user interface stopped responding at the hold: the press reached the next-song lookup `0xa82c0`,
which returned a playable entry, and then nothing more was dispatched. Play Later in the same place, and Play Next
on `e1.img` with songs only, did not stall. On `books.img` the player had by then skipped through several
audiobooks that the emulator cannot play (each ended within a second), and Apple's prefetch on a key press is
reading those files, so this may be the emulator's audiobook playback and not the queue. It is not settled: 0075
should repeat the order on songs only and with audiobooks, and 0076 on the player.

## 3. Which key, and how a choice reaches extension code

Opening each list binds its keys through `0x1b964(controller, group, code, handler)` (V, logged in the emulator):

| List | `(3, 0x6f)` click | `(2, 0x6f)` hold Select | `(3, 0x6e)` Menu | also |
| --- | --- | --- | --- | --- |
| Songs and an album's songs, screen `0x260e` | `0x81c` | `0x81e` | `0x744` | `(3, 0x10)` `0x79c` then `0x820`, `(2, 0x10)` `0x84f` |
| Albums, screen `0x260f` | `0x82d` | `0x82e` | `0x744` | `(3, 0x10)` `0x79c` then `0x82f`, `(2, 0x10)` `0x84f` |
| Artists, screen `0x2610` | `0x83d` | `0x83e` | `0x744` | from [0045](apple-list-screens.md) |

`(2, 0x6f)` is holding Select: its handler ran during a 1.5 s press and not on a click (V), which answers part of
[0055](../../issues/initial-research/0055-the-list-controller-s-key-codes.md)'s first question. Group 2 is the
held form of a key, as Hold Menu's `(2, 0x6e)` already suggested. The hold handlers check `G[0x9ad].0x11f()`
(`0x756a8`), rebind `(3, 0x6f)` to `0x760` so the release does not also choose the row (`0x760` puts the saved
handler back), read the row with `G[0x99e].0xaa()` (`0x1b758`), and call browse member `0xf0` (V for the calls in
the trace, I for the roles).

An extension can take the action at either level. Binding `(2, 0x6f)` itself would mean rebinding it after every
on-enter of every list. The native `0xb1cd4` is shared by every hold-Select add, receives the manager and the row,
and runs after the album or artist has been selected, so one hook there covers them all (V for Songs and Albums,
I for the other lists).

A choice from an extension's own list reaches C as 0045 showed (V there): the extension binds `(3, 0x6f)` with
`0x1b964` to a tagged extension function ID from the core's `register_function`, the core's not-found hook at
`0x94b7c` makes a function object for it, and the C function reads the highlighted row with `0x1b758` on the list
`G[0x99e]`. Menu, `(3, 0x6e)`, is bound the same way.

## 4. How the queue's memory grows

| Cost | Size | Confidence |
| --- | --- | --- |
| One entry per added song, from the queue's pool `+0x20` | 48 bytes; consecutive entries sat `0x30` apart. [0056](../../issues/initial-research/0056-where-the-now-playing-list-s-bytes-go.md) measured 54.4 bytes a track with the pool's blocks | V for the stride, R from 0056 for the overhead |
| Order cache for the playing order | 16 bytes plus 4 a entry (`0x3a768`); the header held the count, `0x7a` for 122 entries | V |
| Reverse cache for the same order | 16 bytes plus 8 a entry, sorted with `0xb2218` (`0x3a590`) | I |
| Other order caches | the same again for each order that has been used, all dropped at each add | I |

So an added song costs about 54 bytes for as long as the queue lives, and 12 more for each order cache in use,
which is the queue's existing per-entry cost. 0056's array from `0x3a5a8` is the reverse cache; its other two are
likely the order cache and a sibling (G). The
entries are never freed as songs play; the whole queue is freed when a new selection replaces it (`0x5378c`), and
never when it is On-The-Go.

Each add also costs time and a transient allocation: the caches are freed by the add and rebuilt in full at the
next lookup, which happens at the next key press, Next or song end. For a queue of N entries that is 12 × N
bytes allocated again and a sort of N pairs: about 66 KB for the development player's 5,500 songs played from
Songs. An album of 12 songs should cost one rebuild, not 12, because nothing looks up the queue between its
inserts (I). If
the rebuild's allocation fails, `0x6e400` returns 0 and the lookup finds no next song (I), so the player would stop
after the playing song; on a full library that is the case to check on the player.

The count is a halfword at the root's `+0x2e` (`0x47f94`, `0x6e42c`, `0x9771c`). `0x47ea4`'s only check on it,
`cmn r0, #0x80000001` at `0x47f98`, can never fail for a halfword, so a queue past 65,535 entries would wrap its
count (I). The extension must cap the queue itself.

## Recommendation for 0075

### What a person does

1. **Hold Select on a song row** (Songs, an album's or artist's songs, a playlist, a genre's or composer's
   songs) **or an album row** (Albums). A list titled "Options" opens with three rows: **Play Next**, **Play
   Later** and **Add to On-The-Go**, Play Next highlighted.
2. **Select** a row: the songs go in, the list closes, and the person is back on the list they held, on the same
   row. Nothing else is shown, as in both projects; Now Playing's "n of N" grows. **Menu** closes it and adds
   nothing.
3. **If an add fails** (the queue is full, or memory ran out), the list stays open and its title becomes
   "Unavailable", as in Pixo Plus.
4. **Order.** Play Next puts the songs straight after the playing song, so the latest Play Next plays first. Play
   Later puts them at the end. An album keeps its track order. Add to On-The-Go does what holding Select does on
   stock.
5. **When there is nothing to queue into**, holding Select does exactly what it does on stock: nothing loaded in
   the player (audio `+0x2a8` is 0), the playing queue is On-The-Go itself, or Shuffle is on, until 0075 proves
   the shuffle ranks below.
6. **Up Next**, a new last item in the Music menu, lists the songs after the playing one by title, in the order they
   will play, and is empty when nothing plays. It is read-only in the MVP: Select and editing come later. Adding an
   artist is left until a list can open from the Artists screen (below); holding Select on an artist stays stock.

### Hooks and Apple functions

| Name | Where | Use |
| --- | --- | --- |
| `site_hold_add` | `0xb1cd4`, r0 the manager, r1 the row or −1 | the only hook. Without a pending choice, remember the manager and row, cancel Apple's add, and open Options. To cancel within the hook API, point r0 at a zeroed block, so `[r0 + 0x48]` is 0 and `0xb1cd4` returns −0x29 at once; `0xb200c` then returns 0 and shows nothing (I). A core hook that can return early would be cleaner |
| `apple_append` | `0x47ea4` | `(entry, queue, &{root, after} or 0, 0)`; returns the copy or 0 |
| `apple_list_node` | `0x6e400` | `(list, order, filter, i)`, the browse list's i-th entry, as `0x472f0` walks it |
| `apple_play_order` | `0x79418` | `(manager)`, the order to walk the browse list in |
| `apple_browse_list`, `apple_browse_keep`, `apple_hold_pools`, `apple_release_pools` | in `apple.ld` | the browse list, its keep test, and the database hold around the copy |
| `apple_hold_add` | `0xb1cd4` | Add to On-The-Go: call it with the remembered manager and row, letting the hook pass |

On Play Next or Play Later the extension does what `0x472f0` (one row) or `0x48878` (row −1) does, with the queue
as the target: hold the database, walk the browse list with `0x6e400` and `0x4e028`, and call `0x47ea4` for the
row's song or every kept song, each after the last one added. Calling them directly avoids `0xb1cd4`'s On-The-Go
limit, which would otherwise refuse a Play Next when On-The-Go is full. Before the copy it checks that audio
`+0x2a4` equals manager `+0x44`, that the queue is not manager `+0x48`, that `[audio + 0x2a8]`'s list is the
queue, and that the count plus the songs stays under a cap; 0075 should pick the cap, and Pixo Plus's 16,384 and
On-The-Go's 1,000 bracket it.

The Options list and Up Next need the core's extension list from
[0045's proposal](apple-list-screens.md#proposal), which the core does not have yet: the browse commander's vtable
words `+0x50` (`0x262e4`) and `+0x68` (`0x262fc`), Apple's screen `0x2610`, and the two strings and the menu item
through the core's existing API. Songs lists are screen `0x260e` and Albums `0x260f`, so Options opens over a
different screen and Menu returns to it, as 0045's stub did from Music (I). Artists is `0x2610` itself, so holding
an artist waits on [0053](../../issues/initial-research/0053-a-list-opened-from-a-list.md).

### Open for 0075 to settle

- **Shuffle.** With `+0xe4` bit 0 set the queue plays in order 2, by rank, and a copy takes its own ID as its key
  (`0x47fc4`), so it would likely play last (I). Pixo Plus renumbers the ranks after the playing one and gives the
  new songs the next ranks (R). Either prove that or keep the stock add while shuffled.
- **Paused.** The run added while playing; whether `+0x2a8` stays set while paused is I.
- **The stall** above.
- **Whether the album selection survives** from the hold to the choice. The hold script selects the album before
  `0xb1cd4`; Options opening over it should not change the manager's filters (0045's stub didn't), but if it does,
  copy the songs' entries at the hold instead (G).
- **What `0xe0de4` draws** after Apple's add, if 0075 wants Apple's own feedback (G).

## Notes for other tickets

- **0055:** `(2, 0x6f)` is holding Select, with the release swallowed by `0x760`; see
  [section 3](#3-which-key-and-how-a-choice-reaches-extension-code).
- **0056:** the queue is a copy of the browse list made by `0x48878`, 48-byte entries from the list's pool, plus a
  pair of order caches per order in use (4 and 8 bytes an entry) dropped at every change. The count of a list is a
  halfword at the root's `+0x2e`.
- **[Other PortalPlayer projects](other-portalplayer-projects.md#library-and-lists):** the playing-queue claims are
  now checked, as in [the table above](#checking-ipod-enhanceds-offsets).

## Method

Static reads used the scratch helpers from [the TCmd findings](tcmd-bytecode.md#method). The emulator runs used
`break_log` from `rainbow-emu`, with breakpoints on `0x1b964` for key bindings, `0x1bba4` for screen pushes,
`0x91404` for handler dispatch and the stores to audio `+0x2a8`, and the `hold`, `load`, `poke` and `peek` steps.
The stub's source and run script are in
[rainbos-4g's `research/0067-up-next-queue`](../../../rainbos-4g/research/0067-up-next-queue/); its README says
how to build and run it, and no binaries are committed. Board `0x50013`, battery power.
