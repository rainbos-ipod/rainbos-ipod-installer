# Research: how a Settings item shows and changes its value

> **Findings only.** Measured on 2026-12-05 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu` with breakpoints, then with a stub extension on the RainbOS core. Nothing was written to a player.
> The core API it adds is built and tested in the emulator; whether features use it is for
> [the firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0046](../../issues/features/0046-how-a-setting-shows-and-changes-its-value.md). It builds on
[menus, strings and settings](menus-strings-settings.md), [strings and menu items](strings-and-menu-items.md) and
[how a menu item runs extension code](menu-item-extension-code.md). Coordinates as there: image offset `0` is file
offset `0x4600`, code runs from the alias at `0`, RAM is at `0x10000000`. Confidence is **V** (verified in the
emulator or by parsing the data), **I** (inferred from disassembly) or **G** (guess). The stub is rainbos-4g's
[`research/0046-setting-item`](../../../rainbos-4g/research/0046-setting-item/).

## Answer

1. **The value text is a resource.** A Settings item's word 6 holds a value ID, such as `0x27b5` for Shuffle. To
   draw the row, Apple looks `'Str '` up with that ID through `0x75584`, and Apple's settings object, which sits
   in the resource chain, answers with the text of the current value: for Shuffle, string `0x27b6` "Off" or
   `0x27b7` "Songs" (V). The row also asks the same object for `'BMap'` with the ID (V), which is likely where
the arrow some rows show comes from (I).
2. **Select runs the item's action, a script function.** Shuffle, Repeat, Sound Check and Clicker share function
   `0x86b`, which reads the highlighted item's value ID and calls the settings object's member `0x140` with it,
   and the object advances its own value (V). Apple then redraws the row, which looks the value up again (V).
   Apple keeps the value in its settings object and writes `iPod_Control\Device\Preferences` whole at some later
   point; no save ran within 5 s of a change (V for that window).
3. **The smallest extension route answers the value lookup at the core's exit hook and makes the action an
   extension function.** The core's API 1.2 adds two calls for it, and an extension keeps the value in its own
   file. The stub adds Stub Setting after Sound Check, shows Off and On, flips on Select, survives a reboot, and
   shows Apple's French Non and Oui with French chosen (V).

## The Settings menu (V)

`Menu 0x278d` has 15 items of the 40-byte shape in [the menu findings](menus-strings-settings.md#menus-v). Every
item has class `0x1d92` (function `0x764`) and target kind `0x2780`, apart from About and Legal (`8`). Word 6 is
the ID the row looks up for its value or, for a row that opens something, the target.

| Item | Kind | Action | Word 6 | Right-hand side |
|---|---|---|---|---|
| About | `0x26` | `0x76e` | `0x25ae` | arrow |
| Main Menu | `0x26` | `0x770` | `0x278f`, the checklist menu | arrow |
| Shuffle | `0x26` | `0x86b` | `0x27b5` | Off, Songs, Albums |
| Repeat | `0x26` | `0x86b` | `0x27b9` | Off, One, All |
| Backlight Timer | `0x26` | `0x86e` | `0x27a3` | arrow |
| Audiobooks | `0x26` | `0x86f` | `0x27ab` | arrow |
| EQ | `0x26` | `0x87b` | `0x27bd` | arrow |
| Sound Check | `0x26` | `0x86b` | `0x283e` | Off, On |
| Contrast | `0x26` | `0x88e` | `0x27b3` | arrow |
| Clicker | `0x22` | `0x86b` | `0x27e0` | value |
| Date & Time, Contacts, Language, Legal, Reset All Settings | `0x22` | each its own | each its own | |

The first nine carry position codes `0x307` to `0x30f`; the last six carry 0. Word 6 is unique within Settings
apart from About and Legal, which share `0x25ae`.

## How a row gets its value text (V)

The settings object is a resource-chain object. In the traced boot it was at `0x11f546f4`, vtable `0x23a48`. Its
vtable word `+0x50`, the chain's lookup method, is `0x732d0`, and its `+0x54` is `0xcc164`. Both switch on the
ID.

Opening Settings, Apple calls `0x732d0` from inside `0x75584` (return address `0x755c4`) once or more per visible
row with `r1 = 'Str '` or `'BMap'` and `r2` the row's word 6: `0x278f`, `0x27b5`, `0x27b9`, `0x27a3`, `0x27ab` in
turn (V). For `'Str ' 0x27b5` it asks `0x7032c(object, 0x27b5)` for the state, picks `0x27b6`, `0x27b7` or
`0x27b8`, and looks that string up with `0x77368(0x6c770(), id)`, which is `0x75584(context, 'Str ', id)` in the
current component's context (V by disassembly of `0x73d8c` to `0x73ddc`). So the value comes back in the chosen
language like any other string.

The row reaches `0x75584` from the dispatcher around `0x731b4`, which takes a request kind in `r7`: `0x304` for
the value's `'Str '` and `0x305` for the `'BMap'` (I; the kinds were seen in `r7` at every value lookup). The
row's label goes the other way, through `0xcf744` and `0x77750`, as [strings and menu items](strings-and-menu-items.md)
found.

An ID the settings object doesn't know falls through its switch with 0, so the lookup reaches the core's exit at
`0x755d8` with 0 (V: the stub's ID, `0x7a01`, arrived there from `0x73278` with 0). That is why the core can serve
a value for a new item without touching the settings object.

## What Select does (V)

The click reaches the screen controller as a `'MnuC'` event with the item's action word, and `0x7f42c` calls the
action by global ID through `0x91404`, as for any menu item ([the selection path](menu-item-extension-code.md#the-selection-path-v)).
Function `0x86b`, bytecode function 308, is three calls:

```text
local0 = G[0x99e].member[0xa7](5)      ; native 0x1b6f8, the list's vtable +0x140: the item's word 6, 0x27b5
local1 = G[0x99e].member[0xa8](6)      ; native 0x1b6e8, the list's vtable +0x144: the item's word 7, 0x2780
G[0x9ba].member[0x140](local0, local1, 0x283f)
```

Pressing Select on Shuffle hit `0x1b6f8` with 5, `0x1b6e8` with 6, and `0x1baac` with `r0 = 0x11f546f4`, `r1 =
0x27b5`, `r2 = 0x2780`, `r3 = 0x283f` (V). So script global `0x9ba` is the settings object, and member `0x140`
(native `0x1baac`) is its change method: vtable `+0x8c` (`0xcd614`), then `+0x90` (`0xcd588`), which reads the
current value through `+0x9c` and stores the next through `+0x54`, `0xcc164` (I for the read and store, from
disassembly). What `0x283f` names was not found (G: a change notice).

The row then redraws: its value was looked up again from the event loop (`0x7ce30`), through the row's draw at
`0xd129c` and `0xcf778` (V for the lookups after the press, I for the call chain, read off the stack). The action
doesn't ask for it: the stub's action only changes a variable, and its row showed the new value.

Breakpoints on Apple's save, `0xe52cc`, stayed silent through a Shuffle change, 5 s, Menu and a 3 s hold of
Play (V). Apple's save is deferred, and when it runs was not traced. Its file is fixed at 0xb3c bytes, so it
can't hold an extension's value in any case.

**Amended 2026-12-06.** Rerun with rainbow-emu `e03179f`, which fixed the drive ending writes early. Apple writes
`iPod_Control\Device\Preferences` (`0xe52cc`) and, when a count or bookmark changed, `iPod_Control\iTunes\Play
Counts` (`0xe55cc`) from one place: the listener `0x4df74` for the `prwp` broadcast calls `0xe57bc`. The tick
`0xa79d8` broadcasts `prwp` once the flag at library `+0xb50` is set, which `0x43d3c` and `0xbe310` set when a play
press reads the disk; in every run the writes came about 3 s after the play press (V for the path, M for the
timing). Changing a setting, Menu, 5 minutes idle and a 4 s hold of Play wrote nothing; rainbow-emu does not show
the player going to sleep, so whether sleep or shutdown writes too (`0xd3c34` also calls `0xe55cc`) is not known. A
change made after that save in the same session waits for the next play press that reads the disk. The 0046 window
above saw no save because it pressed no play; earlier runs that did play lost the save's last sectors to the bug.

## The extension route

### The core API 1.2 (built)

Two calls on top of API 1.1, about 40 lines in `core/core.c`:

```c
/* A setting's value, as the ID of the string to show for it: one of Apple's, such as RAINBOS_STR_ON, or one the
 * extension registered. 0 shows nothing. */
typedef unsigned (*rainbos_value)(void);

unsigned (*register_value)(rainbos_value value);
int (*add_setting)(unsigned after, rainbos_u32 action, unsigned label, unsigned value);
```

- **`register_value`** hands out an ID from the core's string block, `0x7a00` up. When Apple's lookup finds
  nothing for `'Str '` and that ID, the core calls `value()` and answers with the text of the string ID it
  returns: a registered string directly, any other through `apple_resource`, `0x72a88(type, id)`, so Apple's
  strings come in the chosen language. A value naming another value gets no text, so lookups nest at most once.
- **`add_setting`** adds an item to `Menu 0x278d`: a copy of the item whose word 6 is `after`, placed after it,
  with the action, the label and word 6 set to `value`. `after` names a stock item by its value ID, because
  Shuffle, Repeat, Sound Check and Clicker share one action word and `add_menu_item` matches on the action. It
  shares `add_menu_item`'s table and limits and its one build at the first lookup.
- **`rainbos.h`** names Apple's On and Off, `RAINBOS_STR_ON` `0x27a1` and `RAINBOS_STR_OFF` `0x27a2`, and the
  value IDs of the stock items that `after` can name, `RAINBOS_SETTING_SHUFFLE` to `RAINBOS_SETTING_CLICKER`.

The core answers neither `'BMap'` for a value ID nor anything for IDs it didn't hand out, so the new row has no
arrow and Apple's rows are untouched (V).

### An extension's item

```c
static unsigned value(void) { return on ? RAINBOS_STR_ON : RAINBOS_STR_OFF; }

static int choose(rainbos_u32 receiver, rainbos_u32 nargs, rainbos_u32 *argv, rainbos_u32 *result)
{
    on = !on;
    save();
    return 1;
}

void rainbos_init(const struct rainbos_api *api)
{
    load();
    api->add_setting(RAINBOS_SETTING_SOUND_CHECK, RAINBOS_TAG_ID(api->register_function(choose)),
                     api->register_string("Crossfeed"), api->register_value(value));
}
```

A choice of more than two values works the same way: the action steps through them and `value` returns a string
ID for each, Apple's where one fits (Shuffle's Off, Songs, Albums are `0x27b6` to `0x27b8`; Repeat's Off, One,
All `0x27ba` to `0x27bc`) or the extension's own. A row that opens a list of choices, as EQ and Backlight Timer
do, needs a list screen ([apple-list-screens.md](apple-list-screens.md)) and is not covered here.

### Where the value lives

In the extension's own file. The stub keeps 12 bytes in `RainbOS\setting.set`: the magic `RBS1`, the value and
its complement, read in `rainbos_init` and rewritten on every change. A missing, short or failed file reads as
the default. `rainbos_init` runs at the parse driver, where the core reads its own files, and actions run in the
interface task, where the file layer works (V: the stub's file read back after the run, and the next boot drew
On).

Two rules from the core apply. It writes nothing on FireWire or USB power, where a host may have the volume
mounted, and the stub does the same, so a change made on a charger stays in memory until the next change on
battery (I: not run on external power). And a write spins a hard disk up; Apple defers its own save, while the
stub saves at once. Neither matters for a toggle changed rarely. If several features need it, a core call that
saves a block at the next tick on battery would cover both; it was not built.

ipod-enhanced's Volume Limit pattern, two alternating files with a generation count, survives a power cut during
the write ([other PortalPlayer projects](other-portalplayer-projects.md#settings)). A 12-byte file is one sector
and one write, so the stub uses one file; an extension with a larger record should alternate.

## Prior art compared

iPodFirm adds items on RetailOS 1.3 by hooking the settings object's get and set, keyed by the item. On 3.1.1 the
get side is the settings object's `+0x50` and the set side its `+0x54`, keyed by the value ID (V), so the same
design would hook both. The core's route hooks neither: the value is answered at the lookup exit the core
already holds, and the set side is the item's own action. ipod-enhanced reuses Apple's value providers and
function `0x86b` (2155); that works only for a value the settings object already knows, which a new setting is
not.

## Not settled

1. **What `0x283f` is** in `0x86b`'s call to member `0x140`.
2. **When Apple saves Preferences.** Not within 5 s of a change, nor on Menu or a held Play in the emulator.
   **Amended 2026-12-06:** settled for the emulator; see the amendment above.
3. **The player.** Everything here ran in the emulator only.
