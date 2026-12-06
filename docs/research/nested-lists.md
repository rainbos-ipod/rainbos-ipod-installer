# Research: a list opened from a list

> **Findings and a core change.** Measured on 2026-12-06 in `rainbow-emu` (the snapshot `rainbow-emu-f1`) with the
> RainbOS core and a stub extension on a testlib disk of 20 one-second songs, and by static reads of the stock 3.1.1
> image. Nothing was written to a player.

Answers [ticket 0053](../../issues/initial-research/0053-a-list-opened-from-a-list.md). It builds on
[the list-screen findings](apple-list-screens.md) (0045) and [the key-code findings](list-key-codes.md) (0055).
Coordinates are as there: image offsets, code from the alias at `0`. Confidence is **V** (verified in the emulator or
by parsing the data), **I** (inferred from disassembly) or **G** (guess). The stub and its test are in
[rainbos-4g's `research/0053-nested-list`](../../../rainbos-4g/research/0053-nested-list/); the core's lists now do
what this note describes ([core README, Lists](../../../rainbos-4g/core/README.md#lists)).

## Answer

1. **Pushing `0x2610` onto itself** gives the same instance, redrawn, on a new level. Apple does not refuse: the
   new title, count and rows show, and Menu goes back one level each time. But the wheel no longer moves the
   highlight on that level, and Menu comes back to the same view with whatever count, rows and highlight the
   latest list left (V). So a list can't go on the screen showing.
2. **A second list screen.** Three more of Apple's browse screens are built exactly like Artists' and answered by
   the same browse object, each with its own count field and row string: Albums' `0x260f`, Genres' `0x2612` and
   Playlists' `0x260d` (V). A list opened from a list goes on a screen that is not showing, which is what Apple's own
   browse does going from Artists to Albums. Two screens alternating give any depth; the other two keep Apple's own
   levels under a list intact (V for `0x2610`, `0x260f` and `0x2612`; I for `0x260d`, not run).
3. **Back with Menu.** Apple keeps a record per level and, on Menu, runs the on-enter handler of the level it
   returns to; the title comes back with it (V). The core keeps, per level: the list, Apple's record for the level,
   the screen, and the highlighted row when the next list opened. When its on-enter handler runs again for a level,
   it writes that screen's count, tells the list (`'VMax'`, which sends the highlight to the top), pushes the screen
   and highlights the saved row with `0xc60ac`, which scrolls to it (V).

**Built:** the core's lists keep up to 8 levels on these four screens (`core/list.c`). A stub opens Shows, Episodes
and Chapters from Music and from a hold on an artist, chooses a row at each level, and comes back to the top with
Menu, with the right title, rows and highlight at each step, and Artists as it was (V).

## 1. Pushing the screen showing (V unless marked)

The 0045 stub's path, through the core's lists before this ticket: Shows from a Music item, then `open_list` from
Shows' `choose`. The core's on-enter handler pushed `0x2610` (`0x74a`) while `0x2610` was showing.

- **One instance.** `0x74a(view)` reaches `0xdd19c` (through `G[0x99e]` member `0x99`, `0x1bba4`, `0xdd2f0`), which
  finds the built child with that ID through the controller's vtable `+0xa4` on the container at `+0x18` and makes
  it the list's screen at `G[0x99e] + 0x20`. Boot builds each screen once, so the push finds the same view. At
  every level the screen (`[G[0x99e] + 0x20]`, ID `0x2610` at its `+0x1c`) and the list view (`+0x24`) were the
  same objects.
- **A new level.** Each push added a level record (below), the title showed the new list's, and three Menus went
  from Chapters to Episodes, Shows and Music.
- **The wheel is dead on the pushed level.** At Episodes, 10 positions three times, the last after a 3 s wait, and
  10 back left the highlight on the top row; at Chapters, 5 did too. Select and Menu, bound by the core, still worked. On
  Shows, pushed over Music, the wheel worked as usual. Why was not traced: `0xdd19c` hands the old and the new
  screen to the transition `0xd2c80`, and with both the same view one is likely deactivated after the other is
  activated (G).
- **Menu comes back to the view as it is.** With one list in the core, Menu from Chapters showed the title
  Episodes over "All" and blank rows: Apple's Artists rows from the count the core put back. The parent's rows,
  count and highlight were gone.

## 2. A second list screen

### Apple's browse screens (V, from the `View` and `TCmd` resources)

| Screen | Music item, action | Its level's on-enter | Count value, browse field | Rows |
|---|---|---|---|---|
| `0x2610` Artists | `0x83a` | `0x83c` | `0x3304`, `+0x150c` (`0x696e8`) | `'Str '` `0x336c` |
| `0x260f` Albums | `0x82b` | `0x82c` | `0x3302`, `+0x1504` (`0x6941c`) | `0x336a` |
| `0x2612` Genres | `0x841` | `0x842` | `0x3305`, `+0x1510` (`0x6dbc4`) | `0x336d` |
| `0x260d` Playlists | `0x806` | `0x807` | `0x3306`, `+0x1514` (`0x71e3c`) | `0x336e` |
| `0x2611` Composers | `0x824` | `0x825` | `0x3303`, `0x6b1a4`, not a plain field | `0x336b` |
| `0x2615`, `0x2616` Podcasts | `0x831` | `0x833`, `0x836` | `0x330a`, `0x330b` | `0x3370`, `0x3372` |

The four screens the core uses are byte-identical `View` resources apart from the model they name: kind `0x1f00`,
model at `+0x60`. Their models (kind `0x1700`) differ only in the value ID at `+0x10`, all with commander `0x3300`,
and their row templates (kind `0x1580`, then the arrow `BMap` `0x25ae`) only in the row string ID. The browse
object's `+0x50`, `0x7492c`, answers each `'VMax'` from a getter that reads one field and treats `-1` as 0, so a
count is a word write plus `'VMax'` to `+0x48`, as for Artists. Its `+0x68` is the core's word `0x262fc`, which
gets every screen's row strings. Composers' count is computed by `0x6b1a4`, not read from a field, and Podcasts'
screens were not checked, so the core uses neither.

### Which screen (V for the runs below)

The core puts a list on the first of `0x2610`, `0x260f`, `0x2612`, `0x260d` that is not showing and that no level of
Apple's on the way back uses, found by walking the level records and comparing each on-enter handler with the
screen's (`RAINBOS_TAG_ID(0x83c)` and so on). The second rule matters because Apple counts a browse list's rows in
its action (`0x83b` calls `0xe0498` for Artists), not in its on-enter handler, so Apple's level would come back to
a list's count. The core's own levels under a list can share a screen, because the core restores them.

- From Music: Shows on `0x2610`, Episodes on `0x260f`, Chapters on `0x2610` (V, `load.txt`).
- From a hold on an artist: Shows on `0x260f`, Episodes on `0x2612`, Chapters on `0x260f`. Three Menus gave
  Artists back with the same pixels as before the hold, and choosing the artist opened its albums (V).
- If a way back held Apple's levels on all four screens, the core takes any screen not showing (G that no path
  does: Genres, Artists and Albums are the longest browse chain).

## 3. Back with Menu

### What Apple keeps (V unless marked)

The screen controller `G[0x99d]` (vtable `0x224f8`) holds the current level's record at `+0x104`. Each record holds
the level under it at `+4` and the level's on-enter handler, a tagged function ID, at `+8`: `0x4102`, the core's
`0x1040`, for each list's level. A record is made when Apple enters a level, after the action or key handler that
set the on-enter handler returns, and the same record is current again after Menu returns to the level.

Menu runs Apple's `0x744`, which calls `G[0x99d]` members `0x78` (`0x1b6d8`) and `0x7b` (`0x1b8c4`). Member `0x7b`
reaches vtable `+0x140` (`0xaae28`) and `+0x190` (`0xaab6c`), which unlinks the record at `+0x104` and runs the
handler at the new record's `+8` through `0x91404` (I for the path). Probes on the core's functions showed the
order on each Menu: the core's back function, `0xaab6c`, then the core's on-enter handler with the record of the
level under (V). That is how Apple's own levels restore themselves: Artists' `0x83c` sets the browse mode and pushes
`0x2610` again each time Menu returns to it.

The title comes back with the level (V: Chapters to Episodes to Shows). Keys saved with member `0x6c` come back per
screen, as [0055](list-key-codes.md) found. Nothing else of the list's is kept: the list view keeps whatever count,
rows and highlight it last had.

### What the core keeps (V)

Per level, in `core/list.c`: the `struct rainbos_list`, the level's record (0 until Apple enters it), the screen,
and the row highlighted (`0x1b758`) when the next list opened. Per screen, Apple's count from before the first list
used it.

- **Opening.** `open_list` from a list's `choose` sees that the current record is the top list's, so the new list
  goes over it; from anywhere else the open lists close first. It saves the parent's highlighted row, picks a screen,
  writes the count to that screen's field and sends `'VMax'`, and sets the core's on-enter handler. That handler
  stores the new record and pushes the screen.
- **Menu.** The core's back function closes the top list (`closed`) and runs `0x744`. When the level under is a
  list's, Apple runs the core's on-enter handler with its record: the core closes any lists above it, writes its
  count, sends `'VMax'`, pushes its screen and highlights its saved row with `0xc60ac` on the list view at
  `G[0x99e] + 0x24`. That redraws the rows and scrolls: Shows came back scrolled to Show G, the seventh row, with
  it highlighted. When the level under is Apple's, Apple's own handler runs. When no list is left on a screen, the
  core writes Apple's count for it back.
- **Rows.** The core answers a screen's row string from the latest list on that screen whose record is still on
  the way back, so a list left another way, such as Hold Menu's jump home, stops answering (I: by the code, not run).

## For later

- **Up Next on artists** ([0075](../../issues/features/0075-up-next-queue-in-the-emulator.md)). Options can now
  open over Artists: the stub's hold on an artist did, and gave Artists back intact. Up Next still refuses there,
  in `artists_showing()` in `on_hold_add`. The follow-up drops that check, finds how Apple's hold add (`0xb1cd4`)
  copies an artist's songs, as `add` does for a row (`0x472f0`) and an album (`0x48878`), and turns the test's
  `artist` run into a Play Next on an artist with Artists checked after Options closes.
- **Podcasts, chapters and a custom EQ's presets** ([0051](../../issues/features/0051-podcast-chapters-and-descriptions.md))
  can open each level from the last one's `choose`. A row's text should depend only on the extension's state for
  that level, as the stub's do, because Menu shows the parent's rows again from `row_text`.
- **On the player.** The emulator does not model the cache or the LCD's timing; a run on the player should check
  that the wheel works on each level and that Menu restores the highlight.
