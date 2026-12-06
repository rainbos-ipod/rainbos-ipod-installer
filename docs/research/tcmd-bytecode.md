# Research: the TCmd bytecode and how menu actions reach native code

> **Findings only.** Measured read-only on 2026-12-02 by static disassembly of the stock 3.1.1 image, and by running
> the bytecode loader alone under the Unicorn CPU emulator on the real `TCmd` resource. Nothing in this file is a
> design decision. The firmware decisions it informs are in [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0043](../../issues/initial-research/0043-the-tcmd-bytecode-interpreter-and-what-the-artists-action-selects.md).

**Amended 2026-12-03** by [the menu-item findings](menu-item-extension-code.md) (ticket 0044), which checked the
native calls in the emulator. The member descriptors start at `0x1e03d4`, and the index rule `m − 0x5b` was wrong,
so the natives this note gave for the Music items were wrong too. Those passages are corrected below.

**Amended 2026-12-03** by [the list-screen findings](apple-list-screens.md) (ticket 0045). Member `0x76` sets a
screen's on-enter handler, not its on-select handler: `0x83c` runs when the Artists screen opens, and the row handler
is `0x83d`. The list's rows come from the browse object's `'Str '` answers, read from a table at `db+0xa8c`.
Image and coordinates as in [the run-time findings](osos-runtime-capabilities.md): image offset `0` is file offset
`0x4600`, and the runtime address is `0x10000000` plus the image offset. DRAM is mirrored at `0`, so code also
uses addresses without the `0x10` prefix. Confidence is marked **V** (verified by disassembly, by parsing the data
or by running the code), **I** (inferred) or **G** (guess).

## Answer

The firmware runs a compiled script language. `TCmd` `0x2380` is a whole program: a constant table, a table of 617
functions, and their bytecode. The interpreter at `0x8f94c` is a stack machine with 128 opcodes (V).

Two readings in [the menus, strings and settings findings](menus-strings-settings.md) were wrong:

- A menu item's action is a **tagged function ID**, `(id << 2) | 2`, not a byte offset into `TCmd`. Artists'
  `0x20ea` is function ID `0x83a`, which is function 259. The earlier offsets happened to land in the same blob (V).
- The bytes `0x68` and `0x46` are the **code lengths** in the headers of functions 79 and 78. They are not a
  browse category, and those two functions are not menu actions (V).

Bytecode reaches native code by calling members of native objects. The firmware defines 45 native classes in a
read-only table. Each class owns a contiguous range of member IDs, and the dispatcher finds each member's function
in a table of 376 pointers at `0x1dfdf0` from the member's descriptor and its class record (V).

The Music menu's browse items differ by **which native member they call**, not by an operand. Artists calls member
`0xfc` of the browse object, and Composers calls `0xfd`. No category table exists for an extension to extend (V).

An extension's code can run from a menu item in six ways, from repointing one of the browse class's 11 unused
member slots to adding new IDs to the VM's global space. They are listed with their limits and the research each
needs under [How an extension gives a menu item behaviour](#how-an-extension-gives-a-menu-item-behaviour). None is
chosen here; [the menu-item findings](menu-item-extension-code.md) measure them and recommend one.

## Loading the program (V)

At boot, `0x8cd34` looks up `TCmd` `0x2380` through `0x75d98` and passes the data and its length to `0x95484`,
which parses the header into globals. Running `0x95484` under Unicorn on the real resource gives this layout,
with offsets from the start of the resource:

| Offset | Contents |
|---|---|
| `0x0` | `0x09e8`, the total number of global IDs |
| `0x4` | `0x9d`, the constant count |
| `0x8` | 157 constants, 32-bit tagged values. String constants are negative `Str ` IDs |
| `0x27c` | `0x268` |
| `0x284` | 617 function offsets, relative to the code base |
| `0xc28` | the code base: function bodies, `0xa4d4` bytes |
| `0xb0f8` | the last function, ID `0x4b`: start-up code. `0x95374` walks its 17 entries from `0xb0fc` once |

Each function starts with a 10-byte header of five half-words: its global ID, argument count, a zero, local
count and code length. Function 0's ID is `0x737`, and the IDs run consecutively to `0x99c` apart from three outliers
(`0x4b`, `0x9a`, `0x161`).

The global ID space has three ranges (I, from the header counts and the scope lookup at `0x949d0`):

| IDs | What |
|---|---|
| `0x27` to `0x53` | native classes and singletons, built on first use from the class table |
| `0x737` to `0x99c` | the program's functions |
| `0x99d` to `0x9e7` | the program's 75 script globals |

## The interpreter (V)

`0x8f94c` is the dispatch loop. Its context holds the bytecode PC at `+0x20`, the end at `+0x24` and the stack
pointer at `+0x18`. For each instruction it:

1. reads the opcode byte at the PC;
2. reads that opcode's 4-byte descriptor from the table at `0x10393e44`;
3. decodes a big-endian 16-bit operand if the descriptor says so. Bits `0x30` of the descriptor's third byte make
   the operand a tagged integer, and other kinds go through the constant resolver `0x97ac8`;
4. pops one, two or three stack values, according to the descriptor's high nibble;
5. jumps through the 128-entry table at `0x8fa98` with `addls pc, pc, r9, lsl #2` at `0x8fa90`;
6. advances the PC by the descriptor's low nibble, the instruction length: 1 or 3 bytes, or variable for `0x46`
   and `0x47`.

The descriptor table lives in initialised RAM data, so its bytes are in the image at offset `0x331c44`. See
[Initialised data is a copy, not in place](#side-finding-initialised-data-is-a-copy-not-in-place).

The opcodes the Music actions use, with their handlers:

| Op | Length | Handler | Does |
|---|---|---|---|
| `3b n` | 3 | `0x9081c` | push global `n`, resolved along the scope chain (`0x12da6c`) |
| `35 n` | 3 | `0x90770` | pop an object, push its member `n` (`0x1247c0` then the class's member lookup) |
| `39` | 1 | `0x907d8` | push the receiver slot (`[ctx+4]`) |
| `58 n` | 3 | `0x9094c` | push the integer `n` |
| `3c n` | 3 | `0x90954` | push constant `n >> 2` from the program's constant table |
| `3a n` | 3 | `0x907e0` | call with `n` arguments (`0x12e168`) |
| `02` | 1 | `0x8fc98` | pop |
| `6c n`, `6d n` | 3 | `0x8fe68`, `0x8feb4` | declare and assign global `n` |
| `43`, `05` | 1 | `0x90988`, `0x8fcf8` | the return sequence at the end of every function |

A call is written as the callee, then the receiver, then the arguments, then `3a n`.

## The Music menu, end to end (V)

Each Music item is a two-step function. Artists, function 259, reads:

```text
3b 07 6b   push G[0x76b]          ; function 52: sets the next screen's title
39         push receiver
58 00 80   push 0x80
3c 00 c1   push K[0x30]           ; Str -0x19, "Artists"
3a 00 02   call, 2 arguments
02         pop
3b 08 3b   push G[0x83b]          ; function 260
39         push receiver
3a 00 00   call, 0 arguments
02         pop
```

Function 260 then calls four members:

| Call | Meaning |
|---|---|
| `G[0x99d].member[0x6c](3, 0x10)` | save Play/Pause's release handler, for Menu to give back (V, [0055](list-key-codes.md)) |
| `G[0x9ad].member[0xfc]()` | **select the Artists browse** |
| `G[0x99d].member[0x76](G[0x83c])` | function `0x83c` becomes the on-enter handler (V, [ticket 0045](apple-list-screens.md#opening-v)) |
| `G[0x99d].member[0x7a](G[0x79e])` | shared by every item; `0x79e` restores Play/Pause's default keys when the next screen is pushed (V, [0055](list-key-codes.md)) |

Composers is function 237 and function 236, the same code with three changes: the title constant
(`Str -0x16`, "Composers"), member `0xfd` instead of `0xfc`, and on-enter handler `0x825` instead of `0x83c`.

| Item | Action ID | Function | Browse member | Native |
|---|---|---|---|---|
| Playlists | `0x806` | 207 | `0xe4` | `0xc5520` |
| Artists | `0x83a` | 259 | `0xfc` | `0xe0498` |
| Albums | `0x82b` | 244 | `0xfe` | `0xe033c` |
| Songs | `0x819` | 226 | `0xe3`, `0xfb`, `0x100` | `0x100`: `0xe2d40` |
| Podcasts | `0x831` | 250 | `0xec`, `0x102` | `0x102`: `0xe2120` |
| Genres | `0x841` | 266 | `0xff`, then `0xfb` | `0xff`: `0xe1808` |
| Composers | `0x824` | 237 | `0xfd` | `0xe0c28` |
| Audiobooks | `0x812` | 219 | `0x101` | `0xe04e8` |

The browse object is script global `0x9ad`. Function 74 builds it at start-up as `G[0x9ac].member[0xc7]()`, where
`G[0x9ac]` is `Native[0x40].member[0xe0]()`.

These natives size the list rather than build it. Artists' `0xe0498` reads the artist count from the database
object and sets the list's row count to that plus one, and Albums and Composers do the same with their own counts
(V, from [the menu-item findings](menu-item-extension-code.md#the-index-rule-v)). Member `0xfb`, which Songs and
Genres call with an argument, is `0xe2dac`, a seven-way switch on modes 0 to 6 (V). The list's rows come from the
browse object, which answers each row's text from a table of artist string indices at `db+0xa8c`; see
[the list-screen findings](apple-list-screens.md#the-artists-list-end-to-end).

## How bytecode calls native code

### Native classes (V)

The table at `0x1e10ec` holds 45 records of 34 bytes, one per native class, for global IDs `0x27` to `0x53`.
`0x949d0` resolves a global ID in that range by building an object from its record on first use (`0x12e948`) and
caching it. The record fields this note relies on:

| Offset | Meaning |
|---|---|
| `+0x0a` | member count |
| `+0x12` | first member ID |
| `+0x14` | end of the member range |
| `+0x1c` | index of the class's first member descriptor |
| `+0x1e`, `+0x20`, `+0x21` | static members in earlier classes; this class's instance and static members |

Class `0x40` owns members `0xc7` to `0xe0`. Class `0x41` owns `0xe1` to `0x13d`, 94 members, including every browse
member above. Member IDs are global and dense: each class's range follows the previous class's range.

### Member descriptors (V)

At `0x1e03d4`, 376 descriptors of 8 bytes describe the members in ID order: the member ID, the argument count, a
flags byte (`0x08` instance, `0x0c` static) and a pointer to a type signature. Some IDs have none. Their argument
counts match every call site checked: `0x6c` takes 2, `0x76` and `0x7a` take 1, and `0xfc`, `0xc7` and `0xe0` take 0.

### The native function table (V)

`0x1dfdf0` holds 376 function pointers: 22 for static members, then 354 for instance members from `0x1dfe48`. The
dispatcher `0x94dc0` reads the first part through the literal at `0x951c8` and the second through the word at
`0x1e03d0`. It computes the index from the descriptor's position and the class record, not from the member ID. The
rule, checked against 42 calls in the emulator, is in
[the menu-item findings](menu-item-extension-code.md#the-index-rule-v), with the signature types the dispatcher
converts. A native installed in a slot must accept what that slot's signature passes.

### Whether an extension can add a native function

Not by adding a member ID. Member IDs are positional. A new member in class `0x41` would shift every later
class's IDs, and the bytecode refers to member IDs as literal operands. Three routes do work:

1. **Repoint an unused slot.** No bytecode uses these members of class `0x41`: `0xe6`, `0xf3`, `0x120`, `0x124`,
   `0x125`, `0x126`, `0x12a`, `0x12b`, `0x131`, `0x132` and `0x134`. Class `0x40` has five more. Over all classes,
   75 members are unused. The function table sits in the read-only image and only the dispatcher reads it, so
   changing one word redirects one member for bytecode and nothing else (I). `0xe6`, `0x124` and `0x131` take no
   arguments.
   Native code might call these functions directly, which repointing the slot doesn't affect.
2. **Hook the dispatcher** at `0x94dc0` and handle chosen member IDs before the table lookup. That costs more than
   route 1, because member lookup has to succeed before the dispatcher runs.
3. **Hook an existing native**, for example Artists' `0xe0498`, and branch on extension state. That needs nothing
   new in the VM, but the hook has to tell the two menu items apart.

## What `0x68` selects

Nothing. `0x68` and `0x46` are code lengths, as above. The per-item difference is the member called on the
browse object (`0xfc` for Artists, `0xfd` for Composers) and the title string. No table maps an operand to a
category, so an Album Artists item cannot reuse the Artists bytecode by changing one operand.

## How an extension gives a menu item behaviour

A new Music item is a served `Menu` `0x25ee` with a ninth item, as before. Its action must be a tagged function ID.
Reusing existing bytecode with a new operand isn't possible, because no category operand exists; pointing the
item at Artists' ID `0x83a` gives a second Artists item. This section lists the ways an extension's code can run
from a menu item, so that one mechanism can be chosen and used consistently. None is chosen here.

The path a click takes: the menu item's action (a function ID) runs in the interpreter, the bytecode calls members
of native objects, and the dispatcher `0x94dc0` jumps through the function table at `0x1dfdf0` into C.

### Option 1: new bytecode calling a repointed member slot

The extension's function is copied from an existing one (for Album Artists, functions 259 and 260 and the
on-enter chain from `0x83c`) and patched into the program after `0x95484` loads it. The new bytecode calls an
unused member of a native class, and the core points that member's slot in the function table at the extension's
C function.

- **What it gives.** Apple's own screens, titles and selection handling, driven by bytecode as for Artists.
- **Code size is not the limit.** The function offset table holds 32-bit offsets from the code base. If the core
  copies the program into the heap with room to spare, new bytecode can be any size.
- **IDs are the limit.**
  - **Function IDs.** Appending a function would shift the 75 script-global IDs, which about 1,700 instructions
    use, so a new function has to take over an unused function ID. 87 function IDs are referenced by no
    bytecode; 63 of those appear as tagged values in resources, which leaves 24 candidates (I: native code
    might still call them by ID). Function `0x737` is function 0 and is probably start-up code.
  - **Member slots.** 75 members across all classes are unused by bytecode: 11 in the browse class `0x41`, 5 in
    `0x40`. A slot can only be called on an object of its own class, and it keeps that member's argument count
    and signature.
  - **One slot can serve many features.** `0xf3` and `0x125` take one argument. A slot whose argument selects
    the extension function makes the slot count stop mattering.
- **Research before use.** How the dispatcher converts arguments for a signature. A list of function IDs that
  are truly unused, including by native code. One emulated call to confirm the slot index rule. A small bytecode
  assembler in `rainbos-4g/tools`.

### Option 2: new bytecode only

The same patched function, calling only Apple's existing members. It recombines what Apple's natives already do,
such as titles, filters and screen flows, and can't add new behaviour. Same costs as option 1 without the slot.

### Option 3: hook the menu action and call C

The core hooks the point where a selected item runs its action. Action IDs in a range RainbOS reserves call an
extension's C callback instead of the interpreter.

- **What it gives.** The simplest API: register an item, receive a callback. No bytecode.
- **Limit.** The callback gets no screen. Showing a list means building UI or calling back into Apple's bytecode,
  and how C starts the interpreter (`0x12d950`, `0x12e168`) isn't decoded. Suited to toggles, an about screen or
  a diagnostic, not a browse.
- **Research before use.** The path from a selection to the interpreter call.

### Option 4: extension objects in the global ID space

The core hooks global lookup (`0x949d0` and the scope chain) so that IDs above Apple's last, `0x9e7`, resolve to
objects an extension provides: callable functions, or native objects with their own members.

- **What it gives.** One general mechanism. Menu items and bytecode can name extension code by ID, with no limit
  from Apple's unused slots or function IDs, and the extension's native members can be called from bytecode the
  same way Apple's are.
- **Research before use.** How the call opcode `3a` invokes a callable object (`0x12e168`). How a native object
  and its member table are built at run time, as `0x12e948` does from a class record. Whether lookup tolerates
  IDs beyond the header's count of `0x9e8`.

### Option 5: hook an existing native and branch on state

Wrap a native such as Artists' `0xe0498` and change its behaviour when a flag is set. On its own the hook can't
tell which menu item ran it, so it suits replacing a behaviour, not adding an item.

### Option 6: copy the item, hook the menu's activate method, hook the browse natives

This is how [iPodFirm](https://github.com/TheFauxDreamer/iPod5.5Firm) (`43eda56`; see also [the backend prior-art note](../prior-art-ipod55firm-backend.md)) does Album Artists on the iPod Video's RetailOS 1.3 (its
`patches/album-artists/album_artists.c` and `re/album-artist.md`), which also runs menus through a script engine.
It writes no bytecode:

1. The new item is a copy of the Artists item: same action, new label.
2. A hook on the menu list's C `activate(list, row)` method, a vtable word, sees every selection. Selecting the
   copy sets a pending flag, and selecting any other item clears it.
3. A hook at the browser reset marks the browser that the copy opened.
4. Hooks in the list build, the track filter and the string lookup make that browser group by album artist and
   show the right title.

- **What it gives.** Apple's own screens and bytecode, unchanged. Proven on a real iPod Video.
- **Cost.** It needs a hook per behaviour it changes: Album Artists took 13 hooks there. Each feature needs its
  own deep hooks into the natives it changes, and the flag mechanism is specific to "copy of an existing item".
- **Research before use.** The 4G's menu list `activate` method. [The hook-site map](album-artists-hook-sites.md)
  already covers the 4G browse natives.

The research each option lists above is done; [the menu-item findings](menu-item-extension-code.md#the-options-measured)
give the results.

### How they relate

Options 1, 4 and 6 can all build Album Artists. Option 6 changes the most Apple code but needs no understanding of
the VM. Options 1 and 4 add code through the VM's own call mechanism, so the same mechanism serves later features.
Option 4 is the general form of option 1: it removes the ID limits by adding IDs instead of borrowing them.

## Side finding: initialised data is a copy, not in place

The opcode descriptor table answered a question [the size-ceiling findings](osos-size-ceiling.md) left open.
Apple's statics at `0x10390000` and above have initial values, and those values are in the image. A scatter-load
table at `0x203b8` lists the copies made at start-up. The `0x32de04` row is verified: the opcode table
and the strings after it sit exactly where it puts them. The other rows follow the same pattern but are read
from the literal layout alone (I):

| Load (image offset) | Destination | Bytes |
|---|---|---|
| `0x33bf14` | `0x40000000` (IRAM) | `0xf1c` |
| `0x355d30` | `0x40016ca8` (IRAM) | `0x11e0` |
| `0x345d68` | `0x40015350` (IRAM) | `0x84c` |
| `0x32de04` | `0x10390004` | `0xd96c` |
| none (zero fill) | `0x1039d970` | `0xc8dc8` |
| `0x33b770` | `0x10466748` | not decoded |

So a patch to anything in initialised data, such as the opcode table or a default setting, edits the load image
at `0x32de04 + (address − 0x10390004)`, not the runtime address. The load addresses are fixed literals, so
appending code after the image doesn't move them, which fits the loader having grown `osos` by 49 KiB without
breaking anything. The last row's length and the routine that walks the table (`0x20370` calls `0x206d8` and
`0x206ec`) were not decoded.

## Not settled

Items 1 to 4 of the original list, the index rule, the signature format, the path from a click to the action and
the unused function IDs, are answered in [the menu-item findings](menu-item-extension-code.md). The index rule
`m − 0x5b` was wrong.

5. **The on-select chain** from Artists (`0x83c`) to the albums of the chosen artist. Answered in
   [the list-screen findings](apple-list-screens.md#choosing-a-row-v-for-the-path-i-for-the-filter): `0x83c` is
   the on-enter handler, and a chosen row runs `0x83d`, then `0xc560c`.
6. **Whether 3.1.1 reads album artist from the database at all**, which decides how much of the browse the
   extension has to build. [The 2004 database findings](album-artists-2004-database.md) cover what the database
   holds.

## Method

The helpers are in the session scratch area, not in the repo: `osos.py` (capstone, word by word), `vm.py` (the
opcode table, the program parser and a bytecode disassembler) and `emu.py` (Unicorn, with the image and the
initialised data mapped at `0x10000000` and at its alias `0`, and stubs for the allocator and the
reference-counting store `0xe7658`). Only `0x95484` was run, to recover the program layout. Everything else is
static.
