# Research: how a menu item runs extension code

> **Findings only.** Measured on 2026-12-03 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu`, the project's emulator ([ticket 0041](../../issues/initial-research/0041-emulator-e2-headless-runs-scripted-input-screenshots-gdb-and-probes.md)), with breakpoints, from the Music menu of a
> generated 100-track library. Two experiments wrote a seven-instruction stub into unused RAM; nothing was written to
> a player. The recommendation at the end is a proposal for [the firmware spec](../specs/rainbos-4g-firmware.md),
> not a decision.

**Amended 2026-12-03** by [the list-screen findings](apple-list-screens.md) (ticket 0045), which ran the
not-found hook. Apple builds a new function object on every global lookup, so a hook must build one per lookup
too, and a native global's C pointer at `+0x2c` has bit 0 set. The rows of the Artists list are answered by the
browse object, not built along the on-select chain. Those passages are corrected below.

**Amended again 2026-12-03** by ticket 0035, which ran the path through the core's loader
([`research/0035-menu-function`](../../../rainbos-4g/research/0035-menu-function/)). An object from `0x12e948` alone
can't be called; Apple's lookup builds its native functions with `0x12e894`, and the core does too. Those
objects are released like Apple's, and a callback's return value only marks the call failed or not. Corrected in
[Building native objects](#building-native-objects-i) and [the recommendation](#recommendation).

Answers [ticket 0044](../../issues/initial-research/0044-how-a-menu-item-runs-extension-code.md). It builds on
[the TCmd findings](tcmd-bytecode.md), and corrects one of them: the native function table's index rule.
Coordinates are as there: image offset `0` is file offset `0x4600`, the code runs from the alias at `0`, and RAM
is at `0x10000000`. Confidence is **V** (verified in the emulator or by parsing the data), **I** (inferred from
disassembly) or **G** (guess).

## Answer

1. **Selection path.** A click on a Music item runs bytecode, which calls a native member, which calls the list's
   C `activate` method at list vtable `+0x124`. That method posts a `'menu'` event carrying the item's action word,
   and the screen controller runs the action by its global ID through `0x91404` (V).
2. **Native-call conversion.** The member descriptor table starts at `0x1e03d4`, not `0x1e0450`, and member
   functions are found in two tables by class, not at `table[m − 0x5b]`. The old rule is wrong for every member
   checked. The corrected rule predicts the target of all 42 member calls traced (V). The dispatcher converts up to
   five arguments by a type signature (V) and returns nil, an object or a number (I).
3. **Unused IDs.** 19 function IDs are named by no bytecode, no resource and no native call site; native code
   called the 20th candidate, `0x737`, at start-up (V for the trace, I for "no native call"). All 75 member slots
   unused by bytecode stayed unused through a session of browsing, playback and settings (V for that session).
4. **Calling C-provided objects.** A function object whose `+0x38` holds a C function and whose flags lack bit 3
   is called directly as `fn(receiver, nargs, argv, result)`. Apple's menu path called such a function (V).
   Global lookup returns "not found" for IDs above Apple's ranges without failing, so new IDs need one hook at its
   not-found exit (I; run in the emulator by [ticket 0045](apple-list-screens.md#what-the-experiment-showed-about-the-vm-v), V).
5. **Calling bytecode from C.** `0x12e068` calls any callable with a receiver and arguments, and `0x91404` calls a
   global function by ID with one C object. Both are re-entrant: a C function called from a menu action opened the
   Composers screen through Apple's own bytecode (V).

**Recommendation:** option 4, as extension functions under reserved global IDs. See
[Recommendation](#recommendation).

## The selection path (V)

Traced by breakpoints while selecting Artists, the second Music item:

1. The list's C key handler (`0xabfbc`) runs bytecode function `0x768` with the list, through `0x91404`.
2. That bytecode calls member `0x9c` of the screen controller. Its native `0x1b518` calls the controller's method
   `0x3f3ec`, which finds the list view (`0x5d4e4(…, 0x1700)`), reads the highlighted row (`0x96fc4`), and
   tail-calls the list's virtual method at vtable `+0x124` with the list and the row.
3. For the Music list, whose vtable is `0x291a8`, that method is `0xd0f5c`. It loads the command `'MnuC'` and
   enters `0xd0e7c(list, row, 'MnuC')`, which checks the row against the list's bounds (`+0x9c`, `+0xa0`), makes it
   the selection, and sends the command through vtable `+0x174`.
4. The command arrives at the controller (vtable `0x25670`) as an event of type `'menu'`, subtype `'MnuC'`, with
   the item's action word at `+0xc`: `0x20ea` for Artists. `0x80870` routes `'menu'` to vtable `+0x168`
   (`0x7f600`), which routes `'MnuC'` to `+0x170` (`0x7f42c`).
5. `0x7f42c` checks that the event is addressed to this controller, then calls `0x91404(action, event)`.
6. `0x91404` counts the nesting and calls `0x9cf04(id, object)`. That looks up the global ID (`0x94bd0`), checks the
   result is a function object, wraps the C event as a VM object (`0x9d134`), and calls it with that one argument
   through `0x95778` and `0x12e068`.

So the 4G's equivalent of the iPod Video's `activate(list, row)` vtable word is the word at list vtable `0x291a8 +
0x124`, image offset `0x292cc`. It holds `0xa7db4`, an offset from the vtable, as all of this firmware's vtable
entries do. Unlike on the iPod Video, the 4G reaches it from bytecode.

`0x7f42c` is the single place where a menu item's action word becomes a call. Every action goes through
`0x91404`, which has 12 call sites. Each reads the ID from an object or event, except `0x913e4`, which reads a
halfword global at start-up.

## The native-call conversion

### Member descriptors (V)

376 descriptors of 8 bytes start at `0x1e03d4`: a u16 member ID, the argument count, a flags byte, and a pointer
to the type signature. The earlier reading started 4 bytes late at `0x1e0450` and so paired each descriptor's
signature with the next one's ID. Flags `0x08` mark the 354 instance members, and `0x0c` mark 22 static members:
class factories and singleton getters such as `0xe0`. Descriptor order follows member ID, but not one-to-one: some
IDs have no descriptor.

### The index rule (V)

A member object holds its descriptor at `+0x38` and its class record at `+0x4c`. The dispatcher `0x94dc0` takes
the descriptor's index `d` (its offset from `0x1e03d4` over 8) and the class record's fields:

| Offset | Field |
|---|---|
| `+0x12`, `+0x14` | first member ID, end of the method range |
| `+0x1c` | index of the class's first descriptor |
| `+0x1e` | static members in earlier classes |
| `+0x20` | the class's instance members |
| `+0x21` | the class's static members |

With `i = d − [+0x1c]` and `n = [+0x14] − [+0x12]`:

- **Instance members** (`0x95204`) call `[0x1e03d0][[+0x1c] − [+0x1e] + i']`, where `i' = i` if `i < n`, otherwise
  `i − n + [+0x20]`. The word at `0x1e03d0` is `0x1dfe48`, 22 words into the old table.
- **Static members** (`0x951a8`) call `0x1dfdf0[[+0x1e] + i − [+0x20]]`, and also subtract `[+0x21]` when `i ≥ n`.

So `0x1dfdf0` is two tables: 22 static entries, then 354 instance entries from `0x1dfe48`. In the emulator, all 23
instance calls during the Artists selection and all 19 static calls during boot went where this rule predicts. The
rule `m − 0x5b` gave different targets for every member checked.

| Member | Class | Slot word | Native | Old rule's guess |
|---|---|---|---|---|
| `0x6c` | `0x29` | `0x1dfe88` | `0x1b9e0` | `0x6c298` |
| `0x9c` | `0x2a` | `0x1dff40` | `0x1b518` | |
| `0xe0` (static) | `0x40` | `0x1dfe08` | `0x70290` | `0xd13c8` |
| `0xe4` Playlists | `0x41` | `0x1e0050` | `0xc5520` | `0xca38c` |
| `0xfb` | `0x41` | `0x1e00ac` | `0xe2dac` | |
| `0xfc` Artists | `0x41` | `0x1e00b0` | `0xe0498` | `0xc68a0` |
| `0xfd` Composers | `0x41` | `0x1e00b4` | `0xe0c28` | `0xc6b54` |
| `0xfe` Albums | `0x41` | `0x1e00b8` | `0xe033c` | `0xc6ab8` |
| `0xff` Genres | `0x41` | `0x1e00bc` | `0xe1808` | `0xb200c` |
| `0x100` Songs | `0x41` | `0x1e00c0` | `0xe2d40` | `0xb1be0` |
| `0x101` Audiobooks | `0x41` | `0x1e00c4` | `0xe04e8` | `0xbd7b8` |
| `0x102` Podcasts | `0x41` | `0x1e00c8` | `0xe2120` | `0xc6598` |

The browse members do less than the old reading suggested. Artists' `0xe0498` reads the artist count from the
database object (`0x7157c` returns `[db+0xa90]`), sets the list's row count to that plus one for "All" through a
`'VMax'` message, and returns. Albums (`0xe033c`, `0x714f8`) and Composers (`0xe0c28`, `0x71680`) do the same with
their own counts. The list's rows come from the browse object's answers to `'Str '` lookups, read from a table at
`db+0xa8c` ([the list-screen findings](apple-list-screens.md#the-rows-v)). `0xe2dac`, the seven-way mode
switch, is member `0xfb`, which Songs and Genres call with a mode argument. Artists does call `0xfb` too: in the
trace it ran with argument 1 after `0xfc`.

### Argument conversion (V for arguments, I for results)

The signature is a byte string: the return type, then one type byte per argument, then 0. The dispatcher refuses
more than five arguments.

| Type (low nibble) | Converts |
|---|---|
| 2, 3, 4 | unsigned 8-bit, signed 8-bit, unsigned 8-bit (character), each range-checked by `0x1038f0` |
| 5, 6 | signed and unsigned 16-bit |
| 7 to 10 | 32-bit |
| `0xb` | an object of the class that follows in two bytes (`(b0 − 1) × 255 + b1 − 1`, an index into the class table), or a subclass; passes the C pointer at the object's `+0x2c`, which has bit 0 set there |
| `0xc` | a class follows as for `0xb`; the value passes as type 7 |

VM values the conversion relies on: integers are `(n << 1) | 1`; IDs are `(id << 2) | 2`; `0x80000001` is nil;
untagged values with clear top bits are object pointers; a value whose top two bits are `0x40000000` holds a
boxed number at `+4` (I). The C call is `fn(this, a1, a2, …)` with `this` from the receiver's `+0x2c`. A return type
of 1 yields nil, and type `0xb` wraps the returned C pointer as an object of the signature's class through
`0x9d134`. Other return types were not decoded.

## Unused IDs

### Function IDs (V for the session, I for native code)

87 of the 617 function IDs are named by no bytecode operand and no constant. 67 of those appear as a tagged word
`(id << 2) | 2` somewhere in the image, at any alignment, which covers menu resources. The other 20 were
candidates. Native code reaches a function by ID only through `0x91404`, and only with IDs read from data, except
the start-up call at `0x913e4`. In a session of boot, Music browsing, playback, Extras and Settings, native code
called 44 function IDs. One was a candidate: `0x737`, function 0, called at start-up. That leaves 19:

`0x765`, `0x767`, `0x7d9`, `0x7de`, `0x7e1`, `0x7e2`, `0x86c`, `0x874`, `0x8a6`, `0x8a9`, `0x8b1`, `0x8bb`, `0x8bf`,
`0x8c4`, `0x8d4`, `0x929`, `0x92e`, `0x988`, `0x99c`.

### Member slots (V for the session)

Only opcode `35` names members in bytecode. 75 of the 374 member IDs with descriptors are never named. Native code
looks members up by ID only inside the VM (`0x1247c0` has six callers: the interpreter and three VM helpers), and
the session above dispatched 105 distinct members, none of them among the 75. The browse class `0x41` has 11 of
them, as before: `0xe6`, `0xf3`, `0x120`, `0x124`, `0x125`, `0x126`, `0x12a`, `0x12b`, `0x131`, `0x132` and `0x134`.
Their slot words follow the corrected rule: `0xf3`'s is `0x1e008c` and `0x125`'s is `0x1e0154`.

## Calling C-provided objects

### How `3a` calls (V)

The call opcode stores the VM stack pointer and calls `0x12e168(nargs, flags)`. The callee sits below the receiver
and arguments on the VM stack. If the callee's class record (`+0x08`) is the function class `0x10393d60`, the
function's own fields decide the call:

| Offset | Field |
|---|---|
| `+0x2c` | the object itself, tagged with bit 0 |
| `+0x34` | the object itself |
| `+0x38` | C entry: 0 for bytecode, the member descriptor for a native member |
| `+0x3c`, `+0x3e` | argument counts |
| `+0x40` | locals |
| `+0x42` | flags; `0x08` marks a native member, and `0x40` and `0x80` change which receiver it gets (I) |
| `+0x44` | the function's tagged ID |
| `+0x48` | bytecode, or 0 |
| `+0x4c` | a native member's class record |

With `+0x38` nonzero and flag `0x08` set, `0x12e168` calls the dispatcher. With `+0x38` nonzero and the flag
clear, it calls `+0x38` directly as `fn(receiver, nargs, argv, result)`, where `result` points at a slot holding nil.
With `+0x38` zero it runs the bytecode at `+0x48` in the interpreter. Callees of other classes go through the
class kind's call handler (`0x1220f4`).

**Experiment 1.** At `0x9cf6c`, after the lookup of Artists' action `0x83a` and before the call, the run set that
function object's `+0x38` to a stub at `0x380000` and its `+0x48` to 0. RAM from `0x356f14` to `0x390000` is
unused at run time, the room [the size ceiling](osos-size-ceiling.md) leaves for a larger `osos`. Selecting Artists
called the stub with `nargs` 1, `argv[0]` the wrapped event, and the global scope as receiver. It returned 1,
Apple's path reported success, the remaining handlers ran, and the player stayed on the Music menu.

### Building native objects (I)

`0x12e948(class record, …)` is Apple's constructor. It allocates `0x54` bytes for the function class, the size of
the function object above, and `0x30` for other classes, then initialises the object through `0x12ae1c`, which
finds the prototype by the class's tagged ID in the record's first halfword. `0x949d0` builds each native class
object this way on first use, from the records at `0x1e10ec`.

**Amended 2026-12-03 (V):** ticket 0035 built a function object with `0x12e948(0x10393d60, 0, 0)` and set `+0x38`,
`+0x44` and `+0x48`. It was never called: `+0x2c` and `+0x34` stay 0, and `0x9cf04` calls the function at `+0x2c`
through `0x95778`, which reads `+0x34`. Apple's constructor for C functions is
`0x12e894(parent, entry, nargs, flags, scope, tagged ID)`, which takes the same 0x54-byte block from the script
engine's pool (`0x960e4`) and runs `0x12acd0`; with no parent that sets `+0x34` to the object and `+0x2c` to the
object with bit 0 set. The native member lookup `0x94978` builds one per lookup this way, and so does the core's
hook.

A native class's members are not a table the object owns. The dispatcher finds them from the fixed descriptor
base and the two fixed function tables, so an extension can't add a class with members without hooking the
dispatcher.

### Global lookup beyond `0x9e8` (I)

`0x949d0(id, out, found)` checks, in order: the native class range, the function range and a table of outlying
function IDs, the script global range and its outliers, and ID 6, which is nil. An ID in none of them takes the
not-found exit at `0x94b7c`, which stores nil and clears `found`. `0x94bd0` then tries `0x12ddd4`, probably a
lookup among the global scope object's own members (G). During boot and navigation the not-found exit ran only
for IDs 4 and 7, and `0x12ddd4` never ran from `0x94bd0`. An unknown ID is harmless: `0x9cf04` sees nil and
returns 0.

**Amended 2026-12-03:** [ticket 0045](apple-list-screens.md#what-the-experiment-showed-about-the-vm-v) ran a hook at
`0x94b7c` for IDs `0x1000` to `0x1003` (V). They arrive from `0x94b70` with the untagged ID in `r0` and `r7 = 1`.
For Apple's own functions, `0x949d0` builds a new function object on every lookup through `0x68e78`, so the hook
builds one per lookup as well, from a template such as the empty function `0x7d9`.

## Calling bytecode from C (V)

`0x12e068(receiver, callee, nargs, argv, &result)` pushes the callee, the receiver and the arguments on the
current VM stack, calls `0x12e168(nargs, 2)`, and copies the result out. It sets up a VM context if none is
current. `0x95778(scope, function, nargs, argv, &result)` passes a function's object from its `+0x34`.
`0x91404(tagged id, C object)` wraps both for the common case: call a global function by ID with one C object. It
returns a status, and a byte from the result when the result is a small tagged value (I). `0x12d950` runs the
program's top-level code once, from the loader, and is not for reuse.

**Experiment 2.** A second stub, called the same way as in experiment 1, took the C event from `argv[0]` (the
pointer at its `+0x2c`) and called `0x91404` with Composers' action, `0x824`. Selecting Artists opened the Composers
screen with its title and list, including Composers' on-enter handler `0x825`. A C function called from bytecode
can call back into bytecode.

## The options, measured

- **Option 1, a repointed member slot.** Workable. The rule is now verified and the unused slots are known. Each
  feature still needs new bytecode, a bytecode assembler, a borrowed function ID from 19, and a slot whose
  argument count and signature fit.
- **Option 3, hook the menu action.** The hook site is `0x7f42c`, where every action word becomes a call. Option 4
  reaches C at the same point without a hook there.
- **Option 4, extension IDs.** Apple's call path already calls C function objects, and from them C can drive
  Apple's screens. New IDs need one hook at the lookup's not-found exit.
- **Option 5, branch inside an existing native.** Unchanged: it replaces a behaviour and can't add an item.
- **Option 6, iPodFirm's approach.** Its activate hook maps to the word at `0x292cc`. It still needs a pending
  flag and a hook per feature to learn which item was chosen. Under option 4 the extension's own function runs,
  so it knows.

## Recommendation

Make option 4 the RainbOS API's only way to give a menu item behaviour, as **extension functions**:

1. The core reserves a block of global IDs above Apple's, for example from `0x1000`, and assigns one to each
   function an extension registers.
2. One core hook at `0x949d0`'s not-found exit, `0x94b7c`, builds a function object for a reserved ID on each
   lookup, as Apple does for its own (`0x68e78`), and sets `+0x38` to the C function, `+0x44` to the tagged ID and
   `+0x48` to 0. **Amended 2026-12-03:** an earlier version built one object per function once; Apple's objects
   live for one lookup, and [ticket 0045](apple-list-screens.md#what-the-experiment-showed-about-the-vm-v) ran this
   shape (V).
3. The hook stores the object with `0xe7658` and sets `found`, so the caller sees an ordinary function.
4. An extension's menu item carries the tagged ID as its action word. Apple's own path calls it.
5. The RainbOS API gives the callback its arguments as VM values with helpers to read them, and lets it call
   Apple's functions by ID (`0x91404`) or any callable (`0x12e068`).

**What it costs an extension author.** One C function per menu action, registered by name; no bytecode and no
Apple slot. Album Artists becomes: its item's function sets the extension's mode and calls Apple's Artists action
`0x83a`, and the browse hooks in [the hook-site map](album-artists-hook-sites.md) check the mode. That replaces
option 6's activate hook and pending flag.

**What it limits.**

- Extensions add functions, not classes. Bytecode can call an extension function but can't call members on an
  extension object, because the dispatcher's tables are fixed. A later dispatcher hook could lift this.
- Bytecode that names an extension ID with opcode `3b` goes through the scope lookup `0x12da6c`, which was not
  checked against the hook. Menu actions and C calls don't use it.
- A callback runs on the UI thread inside the VM and must return; long work belongs elsewhere.

**Before the core relies on it** (ticket 0035): check what a callback's zero return does, and whether the object
the hook builds is released like Apple's. Ticket 0045 ran the hook and built objects from a template.

**Amended 2026-12-03 (V):** ticket 0035 checked both in the emulator, with the hook building objects through
`0x12e894`. Function objects come from the script engine's pool of 0x54-byte blocks (`0x960e4` pops the head of a
free list at `0x1041ba20`, `0x96070` pushes onto it), not from the allocator. Over 392 calls from 400 presses of a
menu item naming an extension function, the list's length stayed at 4 after every press and every object was
built in the same block, so each was released before the next lookup. The core's function table and the
extension's image were unchanged afterwards. A callback's return value is the call's success: `0x12e168` returns
it, `0x95778` reduces it to 0 or 1, and `0x9cf04` turns a failed call and a nil result alike into status 0. A zero
return from a menu action therefore changed nothing. A zero return to bytecode was not checked. The run is in
[`research/0035-menu-function`](../../../rainbos-4g/research/0035-menu-function/). A first version of this
amendment rested on the allocator's free bytes, which can't show a leak from the pool.

## Corrections to earlier findings

- [The TCmd findings](tcmd-bytecode.md): the descriptor base and layout, the index rule, and the Music table's
  natives. Corrected there.
- [The hook-site map](album-artists-hook-sites.md): the Artists and Composers natives it cites as browse entry
  points (`0xc68a0`, `0xc6b54`, `0xa7168`) came from the old rule. Corrected there.

## Method

Static reads used the scratch helpers described in [the TCmd findings](tcmd-bytecode.md#method), plus a decoder of
the dispatch rule checked against the emulator. The emulator runs used a new rainbow-emu example, `break_log`,
which drives the player through waits, presses and turns, logs registers at breakpoints, and can write memory at
a breakpoint. Library: rainbos-4g's `e1.img`. Board `0x50013`, battery power.
