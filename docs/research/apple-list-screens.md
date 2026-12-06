# Research: Apple's list screens, and a list from an extension

> **Findings only.** Measured on 2026-12-03 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu` with breakpoints, from the Music menu of rainbos-4g's `e1.img` (100 tracks, 7 artists). One
> experiment loaded a 1.4 KiB C stub into unused RAM and changed four words of the image in RAM; nothing was
> written to a player. The proposal at the end feeds [the firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0045](../../issues/initial-research/0045-apple-s-list-screens-how-rows-are-filled-and-how-an-extension-supplies-a-list.md).
It builds on [the menu-item findings](menu-item-extension-code.md) and [the TCmd findings](tcmd-bytecode.md), and
corrects both on one point: `0x83c` is Artists' on-enter handler, not its on-select handler. Coordinates are as
there: image offset `0` is file offset `0x4600`, code runs from the alias at `0`, and RAM is at `0x10000000`.
Confidence is **V** (verified in the emulator or by parsing the data), **I** (inferred from disassembly) or **G**
(guess).

## Answer

1. **The Artists list.** A list screen holds no rows. It names a *commander*, a C++ object registered under an ID,
   and asks it for the row count (`'VMax'`) and for each row's text (`'Str '` with a row index) when it draws.
   Artists' commander is the browse object, ID `0x3300`. Its count is a field that `0xe0498` writes, and each row's
   text comes from `0x6e60c`, which reads a sorted table of distinct artist string indices at `db+0xa8c`. That
   table is built on first use by `0x4a1d0(db, 4)` from each track's artist field, `+0x28` (V). Choosing a row runs
   bytecode `0x83d`, which passes the row to native `0xc560c`, which selects the artist by index and copies its
   name into the filter (V for the path, I for the filter). Album Artists can change the list at the table
   builder, the row-text method or the table itself; see [Album Artists sites](#album-artists-sites).
2. **A list from an extension.** Yes, through Apple's own list screen `0x2610` (Artists'), with its own title,
   rows and row handler. Rows can't come from C without a hook, because a screen's commander is fixed when the
   screen is built at boot. The smallest set is one hook word for rows, the browse commander's vtable word `+0x68`
   at `0x262fc`, plus `+0x50` at `0x262e4` for a title of its own, plus the spec's extension-ID hook at `0x94b7c`
   for the handlers. The count needs no hook. A stub did this in the emulator: it opened a four-row list titled
   "RainbOS list", marked the chosen row, and gave the Artists list back intact on Menu (V).

**Proposal:** extension lists, as described under [Proposal](#proposal).

## How Apple's list screens work

### Screens are built at boot (V)

View `0x250d` is a container (element kind `0x2f00`) whose 82 children are every screen, Artists' `0x2610` and the
Music menu's `0x25ea` among them. Boot makes 336 `View` lookups, covering the file's 327 `View` resources, through
`0x6af8c`, which reads a view's ID at `+0x1c`, finds the resource with `0x72a88` and builds its children through the
view's vtable `+0xe0`. Two later passes look them up again from `0xe3bc4` (I for when and why). Opening Music and Artists looked up
no `View` or `Menu` at all. `Menu` resources are built at boot too, by `0x4a80c` and `0xf7b6c`.

Pushing a screen finds the built one by ID. Bytecode `0x74a(view)` calls member `0x99` of the screen controller
`G[0x99e]` (native `0x1bba4`, controller vtable `0x25670 +0xc0` = `0xdd2f0`, then `0xdd19c`), which asks the
container at `[controller+0x18]` for the child with that ID through vtable `+0xa4`. Every list item first calls
member `0x8a` with `0x261d`, the title bar view (I for its role).

### A list screen names a model and a row template (V)

| View | Element | Holds |
|---|---|---|
| `0x2610`, Artists' screen | kind `0x1f00` | a list, naming model `-0xd9` |
| `-0xd9`, the model | kind `0x1700` | count: `'VMax'` `0x3304` from commander `0x3300` |
| `-0xda`, the row template | kind `0x1580`, then a `BMap` | row text: `'Str '` `0x336c` from the row's commander; the arrow `0x25ae` |
| `0x25ea`, the Music menu's screen | kind `0x1f00` | a list, naming model `-0xcb` |
| `-0xcb` | kind `0x1800` | rows from `Menu` `0x25ee` |
| `-0xcc` | kind `0x1580` | row text `'Str '` `0x301`, the item's label |

In both cases the row template's ID is one below the model's (I that this is the rule). Model elements of kind
`0x1700` appear in 18 views, with commanders `0x2780`, `0x3300`, `0x3580`, `0x3600` and `0x3680`. The browse
models are `0x3301` to `0x330f`, and the browse row strings `0x3367` to `0x3374`. Other commander IDs named in
views are `0x80`, `0x2500`, `0x2b00`, `0x3d00`, `0x4180`, `0x4280`, `0x4580` and `0x5000`.

### Commanders (V for the methods used, I for the rest)

A commander registers with `0xbac78(object, id)`, which inserts it in the registry at `0x1041a218`; `0x64a48(id)`
finds it. The browse object, the C object of script global `G[0x9ad]`, is class `0x3300` (`0x5e390` returns it), has
vtable `0x26294`, and registers as `0x3300` in its constructor at `0xf4460`. Commanders also link to the next one at
`+0x10`, and that chain is what `0x75584` walks for resources: browse object, then `0x11f54f98` (vtable `0x21928`),
then the resource manager `0x11f55384` (vtable `0x245b0`) in this run.

The list asks two vtable methods. Like every vtable word in this firmware, each holds an offset from the vtable.

| Word | Browse object's | Called as | Answers |
|---|---|---|---|
| `+0x50` | `0x7492c` | `(this, type, id, &out)`, nonzero if answered | `'VMax'` and `'VMin'` for counts; `'Str '` for titles and other labels |
| `+0x68` | `0x6f290` | `(this, type, id, index, &out)` | `'Str '` for row `index` |
| `+0x48` | `0x39b2c` | `(this, type, id)` | tells the screen a value changed, so the list asks again |

A row is asked through a per-row provider whose `+0x50` is `0x7315c`, with the row at `+0x14` and the commander at
`+0x18`. It calls `0x6f648`, which calls the commander's `+0x68` and walks `+0x10` while the answer is no. The answer
for `'Str '` is a pointer to a zero-terminated string: the stub returned plain C strings and they drew (V). The
label caches the pointer at `+0xb8` (`0xcf744`).

The commander for a screen is not looked up by ID when it draws: opening and scrolling Artists called `0x64a48`
only for `0x80` and `0x2500` (V). So the binding of a screen to its commander is fixed when boot builds it (I).

## The Artists list, end to end

### Opening (V unless marked)

| Step | Bytecode | Native calls |
|---|---|---|
| The action, `0x83a` | `0x76b(0x80, Str -0x19)`, the title | members `0x61` (`0x1ba10`) and `0x60` (`0x1b848`) on title element `0x261f` |
| `0x83b` | `G[0x99d].0x6c(3, 0x10)` | `0x1b9e0`: saves key `(3, 0x10)`'s handler on Music's screen, for Menu to give back (V, [0055](list-key-codes.md)) |
| | `G[0x9ad].0xfc()` | `0xe0498`: the count |
| | `G[0x99d].0x76(0x83c)` | `0x1b924`: **on-enter** handler |
| | `G[0x99d].0x7a(0x79e)` | `0x1ba9c`: stores `0x79e` on Artists' screen, to run when the next screen is pushed over it (V, [0055](list-key-codes.md)); `0x79e` sets Play/Pause's default keys (I) |
| On-enter, `0x83c` | `G[0x9ad].0xfb(…)`, the browse mode | `0xe2dac` |
| | key handlers through member `0x6a` | `0x1b964(controller, 3, 0x10, 0x83f)`; `0x75d(0x744)` gives `(3, 0x6e)` to `0x744`; `0x75f(0x83d)` gives `(3, 0x6f)` to `0x83d`; `(2, 0x6f)` to `0x83e` |
| | `G[0x99e].0x8a(0x261d)`, `0x74a(0x2610)` | header and push, as above |

Natives get handlers as tagged function IDs, for example `0x2062` for `0x818`, and the controller later calls them
by ID through `0x91404` and `0x9cf04`. Key `(3, 0x6f)` is a click on a row and `(3, 0x6e)` is Menu (V: the stub's
handlers ran on those presses). [0055](list-key-codes.md) answered the rest: `(3, 0x10)` is Play/Pause, group `2` is
a held button, member `0x6c` saves a key, and the `0x7a` handler runs at the next push over the screen.

### The count (V)

`0xe0498` calls `0x7157c(db)`, which builds the artist table if it is empty and returns `[db+0xa90]`, 7 here. It
writes that plus one, for "All", to `browse+0x150c` and sends `+0x48('VMax', 0x3304)`. When the list asks, `0x7492c`
answers `'VMax'` `0x3304` from `0x696e8`, which returns `[browse+0x150c]` (8), and `'VMin'` with 0.

### The rows (V)

`0x6f290`'s `0x336c` branch (`0x6f334`) answers row 0 with "All" through a string lookup (`0x77368`, I for the
string), and row `n` with `0x6e60c(db, n − 1, buffer)`. That reads `[db+0xa8c][n − 1]`, an index into the artist
string pool `db+0xdc`, through `0x76c90`. `0xcbda8` copies the text into `browse+0x1520`, and that is the answer
(I for the copy).

The table is built by `0x4a1d0(db, kind)`, called from `0x71594` with kind 4. It allocates `count × 4` bytes with
`0x9b8e0`, walks the tracks in sort order kind 7 through `0x6e4ac(db, 7, 0, i)`, compares each track's key with
the previous one (`0x413d0`), and on a new key appends the track's artist field `+0x28`, read at `0x4a3ec`. It stores the
array at `db+0xa8c` and the count at `db+0xa90` (`0x4a47c`); for this library, 7 entries at `0x11f3a254`. `0x91158`
frees it. The same builder serves other kinds:

| Kind | Track field | Table |
|---|---|---|
| 2 | `+0x30` album | `db+0xa9c` |
| 4 | `+0x28` artist | `db+0xa8c` |
| `0x40` | `+0x3c` genre | `db+0xa84` |
| `0x400000` | `+0x38` composer | `db+0xa94` |

The order comes from the artist sort key: on the first open, the sort compare `0x41480` (under `0x40c68`) called
the sort-key accessor `0x787a0` 135 times. That accessor reads `record+0x2c` in pool `db+0x108` and falls back to
the artist text `0x78604` (V for the calls, I that they build sort order 7).

### Choosing a row (V for the path, I for the filter)

The list's key handler calls the `(3, 0x6f)` handler, `0x83d`, with the list. `0x83d` reads the row from
`G[0x99e].0xaa()` (`0x1b758`), passes it to `G[0x9ad].0xe8` (`0xc560c`, `r1 = 1` for the first artist), sets the
next title to `(0x3300, 0x331b)` and calls `0x82a` for the albums screen. `0xc560c` stores the row at
`browse+0x1828` and calls `0xc5594(db, row − 1)`, or `−1` for "All". That stores the index at `db+0x60`, copies the
artist's name into `db+0x270` with `0x6e60c`, and recomputes the dependent lists through `0x91120`, `0x9125c`,
`0x9129c` and `0x912c4`. The albums level then filters by that name, which is the artist compare in
[the hook-site map](album-artists-hook-sites.md)'s S12 (I).

## Album Artists sites

New sites for an Album Artists mode, with the hook-site map's browse sites reconciled:

| Site | Offset | What changes there |
|---|---|---|
| A1 | `0x4a1d0`, kind 4 branch at `0x4a3e8` | the field the Artists table is built from (`+0x28`), and sort order 7 |
| A2 | `0x6e60c` | row index to name, for both the row text and the selection |
| A3 | commander `+0x68`, `0x262fc` | the row text itself, without touching the table |
| A4 | `browse+0x150c`, written by `0xe0498` | the row count; a data write, not a hook |
| A5 | `0xc560c`, `0xc5594` | what choosing a row selects; the name lands in `db+0x270` |

- **S9 and S10.** The artist text accessors are not on the row path. S9's callers are S12 and S13, the filter, as the
  map says. S10 is reached from the sort-key fallback in `0x787a0`.
- **S12 and S13** remain the filter: after A5 the chosen name is compared with each track's artist.
- **S16** groups the albums level, after a choice; it is not the Artists level.
- **Not established item 1** is answered: the Artists level consumes a precomputed table, `db+0xa8c`. There is no
  artist twin of S16 because Artists never groups at run time. Item 2 was answered by tickets 0043 to 0045.

Two shapes fit. If album-artist names live in the artist pool `db+0xdc`, a table of their indices at `db+0xa8c`
makes A2, A3 and A5 work unchanged, and only A1 and the compare in S12 need the album-artist field. If they live in
a side structure, A3 answers rows from it, A4 sets the count, and A5 must be hooked to pass a name to the filter.

**Amended 2026-12-03 by [ticket 0036](../../issues/initial-research/0036-album-artists-as-an-extension.md).** The
feature took a third shape. It keeps album-artist names in the artist pool, as the first shape does, but leaves
A1 and `db+0xa8c` alone and points Apple's reads of the table at a table of its own, at A2 (`0x6e60c`), the count
in `0x7157c` (`0x71598`) and A5's bounds check (`0xc55b0`). The filter that picks the albums is not S12 but the
browse keep test `0x4e028`, which compares the name in `manager+0x270` with each track's artist from `0x78604`,
and the feature changes that one read, at `0x4e0c8`. The table and `+0x270` belong to the database manager, whose
`+0xa70` is the database; this note's `db+0xa8c` and `db+0x270` mean the manager's.

## A list from an extension

### The stub (V)

A C stub of 1.4 KiB, built with the spec's toolchain flags and the ARMv4T spike's `minilink.py` at `0x380000`, was
loaded at step 0 with four words changed before boot. Vtable words hold offsets from the vtable `0x26294`, not
addresses, so the new word is the target minus `0x26294`:

| Word | Stock word | Means | New word |
|---|---|---|---|
| `0x94b7c`, global lookup's not-found exit | `mov r1, #0x80000001` | | `b nf_tramp` |
| `0x262e4`, browse vtable `+0x50` | `0x4e698` | `0x26294 + 0x4e698` = `0x7492c` | `h50 − 0x26294` |
| `0x262fc`, browse vtable `+0x68` | `0x48ffc` | `0x26294 + 0x48ffc` = `0x6f290` | `h68 − 0x26294` |
| `0x1b1b9c`, Composers' action in `Menu` `0x25ee` | `0x2092` (`0x824`) | | `0x4002`, extension ID `0x1000` |

The last stands in for an extension's served menu item. The extension functions:

| ID | Function | Does |
|---|---|---|
| `0x1000` | open | as `0x83a` and `0x83b`: title `(0x3300, 0x33e0)` through natives `0x1ba10` and `0x1b848`; writes 4 to `browse+0x150c` and sends `+0x48('VMax', 0x3304)`; `0x1b9e0(3, 0x10)`; on-enter `0x1001` through `0x1b924`; `0x79e` through `0x1ba9c` |
| `0x1001` | on-enter | `(3, 0x6e)` to `0x1003` and `(3, 0x6f)` to `0x1002` through `0x1b964`; header `0x1bad8(0x261d)`; Apple's `0x74a(0x2610)` through `0x12e068` |
| `0x1002` | choose | reads the row with `0x1b758`, marks that row "Rock \*", and sends `'VMax'` again so the list redraws |
| `0x1003` | Menu | clears the mode, then calls Apple's `0x744` with its argument |

`h50` answers `'Str '` `0x33e0` with "RainbOS list" while the mode is set. `h68` answers `'Str '` `0x336c` with the
extension's row text. Both pass anything else to Apple's method.

**Result.** Selecting Composers opened a screen titled "RainbOS list" with four rows: Flat, Rock, Spoken Word,
Treble Booster. Turning to Rock and clicking called `0x1002`, which read row 1, and the row redrew as "Rock \*".
The debug block at `0x10381000` then read mode 1, row 1, one choice, one entry. Menu called `0x1003` and returned
to Music with its title, and the block read mode 0 and one Menu press. Opening Artists afterwards showed "All" and
the seven artists. The not-found hook ran for each extension ID, every time it was used.

Two behaviours to design around: sending `'VMax'` resets the highlight to row 0, and the screen is Apple's Artists
screen, so only one list can use it at a time.

### What the experiment showed about the VM (V)

- **Apple builds a new function object on every global lookup.** `0x949d0` calls `0x68e78(index)`, which builds one
  from the function's header (`0x12e9a0`). Patching the object one lookup returns changes that call only: an
  earlier version patched function `0x767`'s object, and the next lookup got a fresh object running the old
  bytecode. 0044's experiments worked because they patched the object at the call.
- **The not-found hook works.** IDs `0x1000` to `0x1003` reach `0x94b7c` from `0x94b70` with the untagged ID in `r0`
  and `r7 = 1`. IDs that `0x12f410` rejects would arrive from `0x949ec` with the tagged ID in `r7` (I). The stub's
  hook builds a fresh object from the empty function `0x7d9` (index `0xa2`), sets `+0x38` to the C function, `+0x44`
  to the tagged ID and `+0x48` to 0, stores it with `0xe7658`, and sets `found`.
- **A native global's VM object holds its C pointer at `+0x2c` with bit 0 set.** C must clear the bit before using
  it. `G[0x99d]`'s is `0x11f54c9c` and `G[0x99e]`'s is `0x11f54b60` in this run.
- **Natives can be called from C directly** with the C object as `this`: the stub called eight member natives.

### Why rows need a hook (I)

The list asks the commander that boot bound to the screen, and that binding is not looked up again. An extension
could otherwise supply rows in three ways, each worse: serve new `View` resources so boot builds a screen bound
to its own commander (needs the resource chain at boot, and a change to `View` `0x250d`); write its own commander
into a built screen (changing Apple's objects); or rebuild a `Menu`, which is built at boot. The count needs no
hook because the browse commander reads it from `browse+0x150c`. A title of its own needs `+0x50`, or a string
provider answering `'Str '`, which [ticket 0034's findings](menus-strings-settings.md) describe. The core now has
one ([strings and menu items](strings-and-menu-items.md)), so a title needs no hook.

## Proposal

**Extension lists.** The core owns one list mode on Apple's list screen `0x2610`:

1. The core hooks the browse commander's vtable words `+0x68` and `+0x50`. While no extension list is open, both
   call Apple's methods.
2. An extension opens a list by calling a RainbOS function with a title, a row count, a row-text callback and a
   choose callback, from inside one of its extension functions. The core does what the stub's `0x1000` and `0x1001`
   do, with its own extension functions for choose and Menu.
3. The core answers `'Str '` `0x336c` from the row-text callback and the title from the extension, calls the
   choose callback with the row, and leaves the mode on Menu.
4. Album Artists uses the same two words in its own mode, so the core dispatches by mode, not by feature hooks.

**What it limits.** One extension list on screen at a time: a list opened from a list replaces it, until a second
screen is found and checked. Rows are text with Apple's arrow. The highlight returns to the top when the count
changes.

**Amended 2026-12-06 by [ticket 0053](../../issues/initial-research/0053-a-list-opened-from-a-list.md).** A list
opened from a list no longer replaces it: pushing `0x2610` over itself leaves the wheel dead, so the core alternates
it with Albums' `0x260f` and two more of Apple's browse screens, and keeps each level's list to restore on Menu. See
[the nested-list findings](nested-lists.md).

## Corrections to earlier findings

- [The TCmd findings](tcmd-bytecode.md) and [the menu-item findings](menu-item-extension-code.md) called `0x83c` the
  on-select handler and member `0x76` "on-select". `0x76` sets the on-enter handler; the row handler is `0x83d`, set
  through `0x75f`. Composers' `0x825` is likewise its on-enter handler. Corrected there.
- [The menu-item findings](menu-item-extension-code.md) left the not-found hook inferred and implied that one
  function object per extension function would do. Apple builds one per lookup, and the hook should too. Amended
  there and in [the firmware spec](../specs/rainbos-4g-firmware.md).
- [The hook-site map](album-artists-hook-sites.md)'s first two "Not established" items are answered above. Amended
  there.

## Method

Static reads used the scratch helpers from [the TCmd findings](tcmd-bytecode.md#method), a parser for `View`
elements, and a heuristic stack walk over `break_log` memory dumps. The emulator runs used `break_log` with three
new steps, `load`, `shot` and `peek`, to load the linked stub at step 0, save screens and read its debug block.
Library: rainbos-4g's `e1.img`. Board `0x50013`, battery power.

The stub's source, linker symbols and run script are in
[rainbos-4g's `research/0045-list-stub`](../../../rainbos-4g/research/0045-list-stub/); its README says how to build
and run it, and no binaries are committed. The contracts it relies on:

- **The trampoline at `0x94b7c`.** On entry `r4` is the result slot, `r5` points at the `found` flag and `r6` is 0.
  For IDs above Apple's ranges the untagged ID is in `r0` and `r7 = 1`; otherwise `r7` holds the tagged ID (I). The
  trampoline calls the C lookup, stores its object or nil into the slot with `0xe7658(r4, value)`, stores 1 or 0 to
  `[r5]`, and ends as Apple's exit does: `mov r0, #1; pop {r4-r8, pc}`.
- **Looking up a global from C.** `0x94bd0(scope, tagged ID, &slot)`, with `slot` set to nil first and the scope at
  `[0x1041ba30 + 0x84]`. For a native global, the C object is `[slot + 0x2c]` with bit 0 cleared.
- **The function object template.** `0x68e78(0xa2)` builds a holder for function `0x7d9`, which does nothing; the
  object is at the holder's `+0x34`. The stub sets its `+0x38` to the C function, `+0x44` to the tagged ID and
  `+0x48` to 0.
- **Calling Apple's script functions.** `0x12e068(scope, [object + 0x34], nargs, argv, &result)`.
- **Vtable words** are offsets from the vtable `0x26294`, as in the table above.
