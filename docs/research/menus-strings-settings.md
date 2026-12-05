# Research: menus, strings and settings in RetailOS 3.1.1

> **Findings only.** Measured read-only by static disassembly of the stock 3.1.1 image on 2026-12-02. Nothing in
> this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0034](../../issues/initial-research/0034-menus-strings-and-settings-in-retailos-3-1-1.md). Image and coordinates as
in [the run-time findings](osos-runtime-capabilities.md): image offset `0` is file offset `0x4600`, runtime address
is `0x10000000` plus image offset. Confidence is marked **V** (verified by disassembly or by parsing the data),
**I** (inferred) or **G** (guess).

## Answer

Menus and strings are **resources**, looked up by a four-character type and a numeric ID through one function,
`0x75584`, which walks a chain of open resource files and returns the first match (V). A menu is a list of items;
each item names its label by string ID and its action as a function in a bytecode program, the `TCmd`
resource (V; corrected by [the TCmd findings](tcmd-bytecode.md)). Each language is a separate resource file that overrides the English strings by ID (V).

Settings are one fixed-size binary file, `iPod_Control\Device\Preferences`, 0xb3c bytes, mirrored in memory and
written back whole (V).

What that means for an extension:

- **A string** is a new `Str ` resource. An extension adds one by answering lookups for its own IDs, either by
  hooking `0x75584` or by linking its own resource file into the chain. Translations are more resources with the
  same ID. No code change is needed to display it. The core now does this for every extension at the lookup's
  exit; see [the strings and menu items findings](strings-and-menu-items.md).
- **A menu entry** is a new item in a `Menu` resource, served the same way: for Album Artists, a replacement for
  Music menu `0x25ee` with a ninth item. Its action is a `TCmd` function ID. Artists and Composers differ by which
  native member their bytecode calls, not by an operand, so a new item needs new bytecode, a native hook, or both;
  see [the TCmd findings](tcmd-bytecode.md). The core now builds such copies from extensions' item edits, and an
  extension function can be the action ([ticket 0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md)).
- **A setting** belongs in the extension's own file. Apple's Preferences file has a fixed layout, is read up to
  0xb3c bytes and written back at exactly 0xb3c bytes, so anything appended is dropped on the next save.

## The resource system

### Resource files (V)

A resource file is a directory followed by data:

| Offset | Field |
|---|---|
| `+0x0` | total size |
| `+0x4` | unknown |
| `+0x8` | data offset |
| `+0xc` | number of types |
| `+0x10` | one 16-byte entry per type: four-character type stored as a little-endian word, count, flag, offset of its entry list |

Each type's entry list starts with a 4-byte field and then holds 12-byte entries `{id (signed 32-bit), offset,
length}`. A resource's bytes are at file start plus data offset plus 4 plus the entry's offset. Type codes are
stored byte-reversed, so ` rtS` in a dump is `Str `, which is why an earlier search for `View`, `TCmd` and `BMap`
in the wrong byte order reported them absent (corrected in
[the hook-site map](album-artists-hook-sites.md)).

The image holds 19 resource files:

| File | Types | Notes |
|---|---|---|
| `0x1a5078` | `BMap` 94, `LDTm` 1, `Menu` 25, `Str ` 550, `TCmd` 1, `Type` 120, `View` 327 | English, and the only file with menus, views, bitmaps and bytecode |
| 13 files from `0x175788` to `0x1a1758` | `LDTm`, `Str ` 475 (474 in Finnish), four of them also `Type` | full translations of the same string IDs |
| 5 files | `LDTm`, `Str ` 59 | date and month names for regional variants |

The 75 English strings with no translation are diagnostic and test text. A table of 19 locale codes stored
byte-reversed at `0x175740` (`daDK`, `deCH`, `deDE`, `esES`, `fiFI`, `frBE`, `frCA`, `frCH`, `frFR`, `itIT`, `jaJP`,
`koKR`, `nlBE`, `nlNL`, `noNO`, `ptBR`, `svSE`, `zhCN`, `zhTW`) sits beside a table of sizes at `0x1756f8`.

### Opening them (V)

`0x4bb60` opens the English file at boot: `0xe9e4c(0, 0x1a5078, …)` wraps a memory buffer in a 24-byte stream
object (type byte 2, opened through `0xee004`) and the handle is stored at `0x1041a860`. `0x8b8a0` does the same
for the 18 language files in a loop (`cmp r4, #0x12`), taking sizes from `0x1756f8` and buffer pointers from
`0x103924a0`, and storing handles in an array at `0x1041a86c`.

### Looking them up (V)

`0x75584(context, type, id)` is the single lookup. It walks a linked list of resource-file objects, `next` at
`+0x10`, and calls each one's virtual lookup at vtable `+0x50` with the type and ID until one answers; the result
comes back through a stack slot. It has 58 direct callers. `0x72a88(type, id)` is the global form: it takes the
current component's context from `0x9f9a8()` at `+0x30` and tail-calls `0x75584`, with 18 more callers. That the
selected language's file sits ahead of the English file in the chain, so that it overrides, is inferred from the
override-by-ID layout rather than read from the chain set-up (I).

A string request in code looks like `0x33bf0`: get a component object (`0x6b9a0` looks one up by the ID `0x4180`
through `0x64a48` and `0x5d4e4`), then call its virtual method at `+0x48` with `'Str '` and an ID. Not every
string ID used in code is in these files (`0x419b` at `0x33c1c` is not), so at least one other ID namespace
exists (I).

## Menus (V)

A `Menu` resource is a 32-bit item count followed by items. The builder `0xf7b6c` walks them by the size in word
0, so every item here is 40 bytes because each has `0x24` bytes after that word. Word meanings corrected by
[the TCmd findings](tcmd-bytecode.md):

| Word | Meaning |
|---|---|
| 0 | size of the rest of the item, `0x24` in every item (V) |
| 1 | item kind in the low byte: bit `0x20` selects the constructor `0xf1de4` over `0xefc50` (V); `0x20` plain, `0x22` and `0x24` command, `0x26` with a submenu arrow (I) |
| 2 | a tagged `TCmd` function ID shared by all items of a menu, `(id << 2) \| 2`: the Music menu's `0x1d92` is function 45 (V), likely the item class's script (I) |
| 3 | **action**: a tagged `TCmd` function ID. Artists' `0x20ea` is ID `0x83a`, function 259 (V) |
| 4 | 0 in most items |
| 5 | position code in the high half (`0x0307`, `0x0308`, …) and the label string ID in the low half |
| 6 | target resource ID, for example a view or menu |
| 7 | target kind: `8`, `0x2780` or `0x5001`; `0xf1de4` checks for `0x5001` (V) |
| 8 | the label string ID again, sign-extended from 16 bits for negative IDs |
| 9 | auxiliary resource, for example a check mark bitmap, or 0 |

The menus that matter here:

| Menu | Items | Role |
|---|---|---|
| `0x25ee` | Playlists, Artists, Albums, Songs, Podcasts, Genres, Composers, Audiobooks | **the Music menu** |
| `0x2512` | 23 items, Music through Now Playing | every item the Main Menu can show |
| `0x278f` | the same items with a leading no-break space, plus Reset Main Menu | Settings → Main Menu checklist |
| `0x278d` | About, Main Menu, Shuffle, Repeat, … Reset All Settings | Settings |
| `0x3582` | Results, Unit Tests, File Tests, Memory Use | diagnostics; how it is reached is unknown |

In the Music menu every item has kind `0x24`, class `0x1d92` and target kind `0x5001`, and differs only in its
label and action: Artists is `0x20ea`, Composers `0x2092`, Albums `0x20ae`, which are function IDs `0x83a`,
`0x824` and `0x82b`. The labels use negative string IDs
(Artists `-0x5b`, Composers `-0x60`), while the Main Menu's copies use positive ones (`0x25f1`, `0x25f7`); every
full translation covers both.

## The `TCmd` bytecode

`TCmd` `0x2380` is one resource of 0xb6da bytes at `0x1b56d0`. It is a compiled program run by the interpreter at
`0x8f94c`. An earlier version of this section read menu actions as byte offsets into it and `0x68` against `0x46`
as a browse category. Both readings were wrong: actions are tagged function IDs, and those two bytes are function
code lengths. [The TCmd findings](tcmd-bytecode.md) have the program layout, the instruction set and the
native-call mechanism.

## Settings (V)

| Function | Does |
|---|---|
| `0x8d9b8` | defaults: zeroes 0xb3c bytes, then sets `+0x0` to `0x16` (a format version, I), `+0x8` to `0x6c`, `+0xc` to `0x32`, `+0xaec` to `0x3f`, `+0xafc` and `+0xb00` to 1, and clears `+0x14`, `+0x18`, `+0x8e0`, `+0x8ea`, `+0xb04` |
| `0xb7d28` | load: zeroes the buffer; if the file exists, opens it read-only (`0x93974`, mode 1), reads `min(file size, 0xb3c)` bytes (`0x939e0`), publishes `+0xafc` to `0x10419c80` and the half-word at `+0xb18` to `0x10391cac`, closes |
| `0xe52cc` | save: copies the in-memory mirror at settings `+8`, refreshes `+0x8`, `+0xc`, `+0x8e0` and, when a flag is set, `+0x8ea` from live state, opens for writing (mode 2), writes exactly 0xb3c bytes (`0x93c50`), closes, clears the dirty flag at settings `+0xb44` |
| `0x654d0` | builds the `{volume, path}` object for `iPod_Control\Device\Preferences` (string at `0x170c28`) and stats it |

A short file is accepted, so the format tolerates older, smaller versions; a longer one is truncated on read and
rewritten at 0xb3c bytes on save. What each offset means beyond the defaults above was not mapped.

## What an extension can do through hooks alone

| Change | Through hooks alone? |
|---|---|
| Add or override a string, in any language | **Yes.** Answer `Str ` lookups for its IDs at `0x75584`, or link a resource file into the chain. |
| Add a Music menu item | **Yes for the item and its label**, by serving a replacement `Menu` `0x25ee`. Its action is a `TCmd` function ID; an existing ID gives a copy of an existing item. |
| Make that item do something new | **Yes, with work.** No category operand exists to change. New bytecode patched into the loaded program, a repointed unused native member slot, or both; costs in [the TCmd findings](tcmd-bytecode.md#how-an-extension-gives-a-menu-item-behaviour). |
| Add a setting | **Yes, in its own file**, through the file layer in [the run-time findings](osos-runtime-capabilities.md). Not by growing Apple's Preferences file. |
| Show a setting in Settings | Same as a menu item: the item can be served, and its action needs bytecode or a native member. The core now adds Settings items whose value it answers; see [Settings items](settings-items.md). |

## Not settled

1. ~~**The `TCmd` interpreter**~~: answered in [the TCmd findings](tcmd-bytecode.md).
2. **The chain order**: confirm that the selected language's file is searched before the English file, and where
   in the chain an added file should go.
3. **The Preferences layout** beyond the defaults, and whether iTunes reads or writes this file.
4. **Whether the diagnostics menu `0x3582` is reachable**, which would give the Memory Use screen for free.
