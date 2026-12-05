# Research: Hold Menu, and how an extension sends it home

> **Findings only.** Measured on 2026-12-05 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu`, on rainbos-4g's `e1.img` and on 100-track testlib disks with the core. One stub, an extension
> with no hooks, rewrote four words of bytecode in RAM through the core; nothing was written to a player.

Answers [ticket 0068](../../issues/features/0068-hold-menu-to-go-to-the-main-menu.md) for
[ticket 0081](../../issues/features/0081-hold-menu-for-home-in-the-emulator.md). It checks the Hold Menu report in
[other PortalPlayer projects](other-portalplayer-projects.md) and builds on [the TCmd findings](tcmd-bytecode.md).
Coordinates as there: image offset `0` is file offset `0x4600`, code runs from the alias at `0`, and RAM is at
`0x10000000`. Script IDs are decimal, as ipod-enhanced writes them, and their tagged values `(id << 2) | 2` are hex.
Confidence is **V** (verified in the emulator or by parsing the data), **I** (inferred from disassembly) or **G**
(guess).

## Answer

1. **Held and pressed.** The firmware sends a key event for each phase of a press: `kDwn`, `kAut` (repeat),
   `kHld` and `kUp`. `kHld` comes once a key has been down about a second: a 1,000 ms hold of Menu still goes
   back, and a 1,050 ms hold doesn't (V). The key dispatcher `0xabfbc` turns the event type into an index (`kDwn`
   0, `kAut` 1, `kHld` 2, `kUp` 3), looks up the key code, Menu's `0x6e`, in the controller's binding table, and
   runs the bound script through `0x91404` (V). `kHld` of Menu runs script 2120, and the `kUp` that ends a hold is
   never dispatched, so a held Menu does not also go back (V). `kUp` of Menu runs 1860, which pops one screen
   through `0xaab6c` (V). Stock 2120 calls the controller's member `0xcd` with the event, which toggles the
   backlight (V for the path, I that it is the backlight; the emulator doesn't model the backlight).
2. **Leaving every screen as Menu would.** Apple's script 1855 does it: it unwinds the screen history to the main
   menu's node through `0xaad88`, or builds the main menu with 1875 when none is on the stack. `0xaad88` calls the
   pop that a pressed Menu uses, `0xaab6c`, once per screen, so each screen's leave callback runs and each node is
   freed, as if Menu had been pressed that many times (V). From Now Playing, the song plays on and the main menu
   gains its Now Playing row (V). A list opened by the Album Artists extension goes home the same way (V). One
   difference from repeated presses: pops after the first skip the leave callback of a node whose byte `+0x1d` is
   set (I; no such node with a callback was seen).
3. **The hook.** Rewrite script 2120's code, four words at `0x1bb168`, so that it calls `1868(1855)`: 1855 with
   screen animations off. An extension does it from `rainbos_init` with `patch_word`, after checking all four
   words hold Apple's bytecode. No instruction hook and no core change is needed. The words are under
   [The hook](#the-hook-v). A stub did this through the core and took the player home from Now Playing and from
   Album Artists, while a short Menu still went back one screen (V).

ipod-enhanced's report holds for 4.3.1.1. Its 16 old bytes at `0x1bb16a` match the stock image, event 2 is
`kHld`, key `0x6e` is Menu, and its new body is the one in [The hook](#the-hook-v). Its unwind and pop, `0xaad88`
and `0xaab6c`, run as it says. Its history construction and destruction addresses, `0xeaf74` and `0xfc520`, were
not checked.

## Held and pressed (V)

### The key events

The type of a key event is the FourCC at event `+4`, and its key code is the byte at `+0x12` (`0xe3d7c`).

| Type | FourCC | Dispatcher index | Menu's binding at start-up |
|---|---|---|---|
| `kDwn` | `0x6b44776e` | 0 | none |
| `kAut` | `0x6b417574` | 1 | none |
| `kHld` | `0x6b486c64` | 2 | script 2120 (`0x2122`) |
| `kUp ` | `0x6b557020` | 3 | script 1860 (`0x1d12`) on ordinary screens |

`0x96d1c` posts `kHld`; a table at `0x1749fc` pairs it with the driver's message `kP&H` (I). The threshold is a
measurement, not a constant found in the code: holds of 950 and 1,000 ms ran 1860 on release, and 1,050 ms ran
2120 (V).

### The dispatcher

`0xabfbc(controller, event)` compares the event type with the four FourCCs and sets the index in `r5`. It reads
the key code, asks the binding table at controller `+0x28` (its vtable `+0x40`) for the key's entry, takes the
action from entry `+4 + 4 × index`, and at `0xac078` calls `0x91404(action, event)`, which runs the script. Traced
in the emulator on the Music menu (V):

| Input | Events reaching `0xac030` | Script run at `0xac074` |
|---|---|---|
| Menu held 1.5 s, released | `kDwn`, `kHld` | 2120 (`0x2122`), on the hold |
| Menu pressed 100 ms | `kDwn`, `kUp` | 1860 (`0x1d12`), on release |

So a held Menu never reaches `kUp`, and only 2120 runs.

### What binds the hold

Bytecode binds keys through the controller `G[0x99d]`: member `0x6a` binds `(event index, key, action)` and `0x6b`
unbinds `(event index, key)`. Start-up script 1928 binds `(2, 0x6e)` to 2120, `(2, 0x10)` to 2127 and `(3, 0x10)`
to `G[0x9b2]` (V, by parsing the bytecode; ipod-enhanced's harness ran it).

Three scripts unbind `(2, 0x6e)`: 1930, 1986 and 2004. Only 2007 binds it again, after 2004. 1986 and 2004 are
opened by the system-message handlers 1980 and 1973, for messages `0x3300000d` and `0x33000009`; 1930 is reached
from 1995 and 2435 (V by parsing, I for what they are: full-screen status screens such as disk mode). On those
screens a held Menu does nothing, stock or patched, which is what Apple wants there.

### What stock does with each

| Script | Code | Does |
|---|---|---|
| 2120, `kHld` of Menu | `G[0x9ac].member[0xcd](event)` | `0xad7a4` → `0xaf684` → `0x9cd38` maps (`kHld`, Menu) to action 4 → `0xaf608` → `0x3408c`, `0xc9734`, the backlight (V for the calls, I for what they do) |
| 2122, the Backlight item | `G[0x9ac].member[0xce]()` | `0x7f41c` → `0xaf608` with action 7 (V) |
| 1860, `kUp` of Menu | if `G[0x99d].member[0x78]()` is not 1882, `G[0x99d].member[0x7b]()` | member `0x7b` is thunk `0x1b8c4` → `0xaab6c`, one pop (V) |

Member natives come from [the index rule](menu-item-extension-code.md#the-index-rule-v): `0xcd` is slot
`0x1dfff8`, `0xce` is `0x1dfffc`, `0x78` is `0x1dfeb8`, `0x7b` is `0x1dfec4`, `0x7c` is `0x1dfec8` and `0x80` is
`0x1dfed8`. The controller's members are thunks into its vtable.

## Leaving every screen (V)

### The history

The controller (`0x11f54c9c` in these runs) keeps the screen history as a linked list, top node at `+0x104`. A
node holds the vtable `0x2190c` at `+0`, the next node at `+4`, the screen's command at `+8` and its leave
callback at `+0x10`. On Now Playing, opened from Music, Songs:

| Node | Command `+8` | Leave `+0x10` | `+0x1d` |
|---|---|---|---|
| Now Playing | 2015 (`0x1f7e`) | 2020 (`0x1f92`) | 0 |
| Songs | 2075 (`0x206e`) | none | 0 |
| Music | 2072 (`0x2062`) | none | set |
| Main menu | 1882 (`0x1d6a`) | 1884 (`0x1d72`) | 0 |
| First-boot screen | 1850 (`0x1cea`) | none | 0 |

`+0x14` holds a second script and `+0x18` a pointer; ipod-enhanced reads the latter as the node's saved key
bindings (I).

### Going home

| Script | Code | Does |
|---|---|---|
| 1855 | if `G[0x99d].member[0x80](1882)` then 1862`(1882)` else 1875`()` | member `0x80`, thunk `0x1b828`, finds the main menu's node; 1875 builds the main menu when there is none |
| 1862 | `G[0x99d].member[0x7c](command)` | thunk `0x1b8b4` → `0xaad88`, unwind |
| 1868 | saves `G[0x9a0]`, clears it, calls its argument, restores it | `G[0x9a0]` switches screen-transition animation (I, as ipod-enhanced reads it) |

`0xaad88(controller, command)` pops while the top node's command is not `command`, calling the controller's
vtable `+0x190`, which is `0xaab6c(controller, quiet, command)`. The first pop has `quiet` 0 and the rest 1. It
stops at the first node holding the main menu's command, so the first-boot node below it stays.

`0xaab6c` is the pop a pressed Menu uses. It runs the top node's leave callback through `0x91404`, unlinks and
frees the node, and runs the new top's command, so each screen below is entered again on the way down. With
`quiet` set it skips the leave callback of a node whose byte `+0x1d` is set, and calls the node's vtable `+8`
instead of `+4`. Held from Now Playing with the stub, the scripts ran in this order: 2120, the unwind, 2020 (Now
Playing's leave), 2075 (Songs), 2072 (Music), 1882 (main menu) (V).

### What this means for screens

- **Now Playing.** Its leave callback, 2020, runs, as on a pressed Menu. Playback goes on and the main menu shows
  Now Playing as its last row (V). ipod-enhanced traced the same callback committing a pending seek (I here).
- **Lists opened by extensions.** Album Artists opens Apple's own screens through bytecode, so its nodes are
  ordinary history nodes; holding Menu on an album artist's albums went home (V). A list opened as
  [the list-screen findings](apple-list-screens.md) propose, on Apple's list screen `0x2610`, is also an ordinary
  node (I). An extension must not count on seeing Menu to clean up: a hold sends no `kUp`, and the unwind runs
  each node's leave callback instead. State that belongs to a screen should end in that screen's leave callback.
- **Screens that unbind the hold.** On the screens of 1930, 1986 and 2004, holding Menu does nothing.
- **The quiet skip.** A screen below the top whose node has `+0x1d` set and a leave callback would lose that
  callback. None was seen; 0081's test covers Settings and the deeper Music paths, which would show one.

## The hook (V)

Script 2120 is function `0x111` of `TCmd` `0x2380`, whose resource starts at `0x1b56d0`. Its header is at
`0x1bb160`: ID 2120, one argument, three locals, code length `0x10`; its code is at `0x1bb16a`. The VM reads the
bytecode where the image puts it in RAM, so rewriting it in place changes what the next hold runs: a `poke` before
boot and the core's `patch_word` after it both did (V).

The four words at `0x1bb168` hold the code-length half-word and the first 14 code bytes. The last two code bytes,
`43 05` at `0x1bb178`, stay; the new code returns before them.

| Offset | Expected (stock) | New | New bytes |
|---|---|---|---|
| `0x1bb168` | `0x093b0010` | `0x073b0010` | length `0x10`; `3b 07` |
| `0x1bb16c` | `0xcd0035ac` | `0x073b394c` | `4c` push `G[0x74c]` (1868); `39` receiver; `3b 07` |
| `0x1bb170` | `0x00005439` | `0x01003a3f` | `3f` push `G[0x73f]` (1855); `3a 00 01` call, one argument |
| `0x1bb174` | `0x0201003a` | `0x02054302` | `02` pop; `43 05` return true; `02` never reached |

Stock code: `3b 09 ac 35 00 cd 39 54 00 00 3a 00 01 02 43 05`, which is `G[0x9ac].member[0xcd](arg0)`, then return
true. New code: `3b 07 4c 39 3b 07 3f 3a 00 01 02 43 05`, which is `1868(1855)`, then return true.

For ticket 0081:

- **Name.** `script_hold_menu = 0x1bb168`, four words, in the extension's source. It is not an instruction, so it
  must not go in `sdk/apple.ld` as a `site_` hook: `build_ext.py` would install a branch over bytecode.
- **Order.** Check all four words first, then write them. `patch_word(offset, expect, expect)` checks a word
  without changing it. A refused word after others were written would leave 2120 half-patched, which the VM would
  run on the next hold.
- **What it costs.** Holding Menu no longer toggles the backlight. The Backlight item on the main menu, 2122, still
  does. A later choice can keep both by having the hold toggle the backlight when the main menu is already on top.
- **Other extensions.** Two extensions rewriting 2120 conflict; the second finds non-stock words and is refused.

A native fallback, not tried: an instruction hook at `0xac074` in the dispatcher, which holds `0xe1a01004` (`mov
r1, r4`), sees every bound key action with the tag in `r0`, the event index in `r5` and the event in `r4`. A handler
that changes `r0` from `0x2122` to `0x1cfe` (1855) goes home without the animation wrapper (I). It costs a hook
slot and runs on every bound key, so the bytecode patch is better.

## The emulator

`rainbow-emu` scripts already model a held key: `hold menu 1500ms`, or `down menu` and `up menu`, hold the button
in the click-wheel model, and the firmware's own timing makes `kHld` (V). Nothing was missing for scripts.
`break_log`, the tracing example, had no hold step; `hold:<button>:<ms>` was added for this ticket. The emulator
doesn't model the backlight, so stock's hold shows no change on screen; the trace through `0xad7a4` shows it.

## Method

The stub and its run are in rainbos-4g's
[`research/0068-hold-menu`](../../../rainbos-4g/research/0068-hold-menu/): `hold_menu.c` is the extension, and
`run.py` builds the core, the stub and Album Artists, then boots four runs: with and without the stub, each from Now
Playing and from an album artist's albums. Each holds Menu 1.5 s, then presses Menu, and compares the main menu's
five rows with the screen saved at boot. The traces behind the tables are listed in the stub's README.
