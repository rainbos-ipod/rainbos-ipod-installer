# Research: the list controller's key codes

> **Findings only.** Measured on 2026-12-06 by static disassembly of the stock 3.1.1 image and by running it in
> `rainbow-emu` (the `rainbow-emu-f1` snapshot) with the RainbOS core, on a 20-song testlib disk. A research
> extension with three hooks logged every key the controller dispatched and which handler ran; nothing was written
> to a player.

Answers [ticket 0055](../../issues/initial-research/0055-the-list-controller-s-key-codes.md). It builds on
[the list-screen findings](apple-list-screens.md), [the Up Next findings](up-next-queue.md#3-which-key-and-how-a-choice-reaches-extension-code)
and [the Hold Menu findings](hold-menu.md), and corrects the first on two points. Coordinates as there: image offset
`0` is file offset `0x4600`, code runs from the alias at `0`, and RAM is at `0x10000000`. Confidence is **V**
(verified in the emulator), **I** (inferred from disassembly or bytecode) or **G** (guess).

What the ticket and earlier notes call a key's *group* is the phase of the press: the dispatcher's index for the
event type. This note says *phase*.

## Answer

1. **`(3, 0x10)` is releasing Play/Pause, and phase 2 is holding a button.** Code `0x10` is the Play/Pause button,
   and phase 3 is the key-up event `kUp`, so `(3, 0x10)` is a press of Play/Pause (V). On Artists it runs `0x83f`,
   which plays the highlighted row and opens Now Playing (V for the handler and Now Playing, I for what `0x83f`
   reads). Phase 2 is `kHld`, sent once a button has been down about a second. All five buttons reach the
   controller in phase 2: Select, Menu, Play/Pause, Next and Previous (V). Holding Select is `(2, 0x6f)`, as
   [0067](up-next-queue.md) found, and holding Play/Pause is `(2, 0x10)`.
2. **Member `0x6c` (`0x1b9e0`) saves a key, it does not clear it.** It copies the key's current handler for that
   phase onto the screen showing, and Apple puts it back when Menu returns to that screen (V). The key stays bound
   as it was until something rebinds it. An extension list bound `(0, 0x10)`, `(2, 0x10)` and `(3, 0x10)`; after
   Menu, on Music, `(3, 0x10)`, which the core had saved with `0x6c` before opening the list, ran Apple's `0x79c`
   again, while the other two still ran the list's handlers (V).
3. **The `0x7a` handler runs when the next screen is pushed on top.** Member `0x7a` stores a handler in the top
   screen's history node, and the push, member `0x76`, runs the top node's handler before it makes the new node
   and runs the new screen's on-enter (V). It does not run on Menu, nor when its own screen opens (V). Because
   member `0x76` runs the on-enter at once, a `0x7a` call after `0x76` in the same action, as Artists' `0x83b` and
   the core's `list_open` make it, lands on the new screen. Apple's handler, `0x79e`, puts Play/Pause back to its
   defaults, so the next screen starts with them (I for the bytecode, V that it runs).
4. **The table** is under [Key codes](#key-codes-v). An extension says which keys it handles as a phase and one of
   five codes; the wheel and the Hold switch send no key events.

## Key codes (V)

### Phases

The dispatcher `0xabfbc` compares the event type, the FourCC at event `+4`, with four constants and sets the
phase in `r5`. It reads the code with `0xe3d7c`, the byte at event `+0x12`, looks the code up in the binding table
at controller `+0x28` (its vtable `+0x40`), and runs the handler at entry `+4 + 4 × phase` through `0x91404`.

| Phase | Event | When | Seen |
|---|---|---|---|
| 0 | `kDwn` `0x6b44776e` | a button goes down | V, every press and hold |
| 1 | `kAut` `0x6b417574` | auto-repeat | never in these runs, even with phase 1 bound (V for 1.5 s holds); I from the compare |
| 2 | `kHld` `0x6b486c64` | a button held about 1 s | V, all five buttons |
| 3 | `kUp ` `0x6b557020` | a button released, also after a hold | V, all five buttons |

An event of any other type gets phase 0 (I: the compare falls through with `r5` still 0).

### Codes

| Code | Button | Apple's handlers on Artists: phase 2 | phase 3 |
|---|---|---|---|
| `0x6f` | Select | `0x83e`, add to On-The-Go; rebinds `(3, 0x6f)` to `0x760` | `0x83d`, choose the row |
| `0x6e` | Menu | 2120, `0x848`, the backlight ([Hold Menu](hold-menu.md)) | `0x744`, back |
| `0x10` | Play/Pause | `0x84f`; rebinds `(3, 0x10)` to `0x79d` | `0x83f`, play the row (`G[0x9b2]`) |
| `0x5a` | Next | `0x78f`, seek forward; rebinds `(3, 0x5a)` to `0x792` | `0x78b`, next track |
| `0x59` | Previous | `0x790`, seek back; rebinds `(3, 0x59)` to `0x794` | `0x78c`, previous track |

Nothing is bound in phase 0 on Music or Artists (V). On Music, `(3, 0x10)` is `0x79c`, which starts playback and
opens Now Playing (V). Next and Previous ran the same handlers on Artists and on the extension list before it bound
them (V); Artists' on-enter binds only Select, Menu and Play/Pause itself (I). The handlers' roles come from their bytecode (I); which one ran is V.

The wheel sends no key event to the controller: turning it moved the highlight and reached `0xac038` not once (V).
With the Hold switch on, presses of Select, Menu and Play/Pause sent none either (V).

**Releasing a held button is dispatched.** After `(2, code)` the controller also runs `(3, code)` on release, for
all five buttons, when the hold handler is the extension's (V). So Apple's hold handlers rebind the release to a
one-time handler that puts the usual one back: `0x760` for Select, `0x79d` for Play/Pause, `0x792` and `0x794` for
Next and Previous (V for the handlers that ran, I for what they do). An extension that acts on a hold must do the
same, as the core's `LIST_RELEASE_ID` already does for Select. Holding Menu on stock is the exception: its release
never reaches the dispatcher ([Hold Menu](hold-menu.md)). With the list's logger left on `(2, 0x6e)`, holding Menu
on Music ran the logger and then the release, `0x744`, which went back (V), so stock's hold path swallows it.

### Codes from other sources (I, G)

Apple's bytecode binds nine more codes. None came from the click wheel in any run, so they come from another
source, probably a remote or dock accessory (G).

| Code | Bound by | Handler | Does (I) |
|---|---|---|---|
| `0x1c` | `0x787`, `0x7a1` to `0x7a4`, `0x998` to `0x99c` | `(3)` `0x7a0`, `(2)` `0x7a4` | play or pause, like `0x79c` |
| `0x1d` | `0x787` | `(3)` `0x7a5`, `(2)` `0x790` | `0x7a5` calls `0x78c`: previous, and seek back held |
| `0x1e` | `0x787` | `(3)` `0x7a6`, `(2)` `0x78f` | `0x7a6` calls `0x78b`: next, and seek forward held |
| `0x1f`, `0x20` | `0x787` | `0x7aa`, `0x7ab` | controller member `0x65` with `0x7ac` or `0x7ad` |
| `0x40`, `0x41` | `0x787` | `0x798`, `0x799` | `0x79a` with true or false |
| `0x57`, `0x58` | `0x8c2` | `0x8c1` | `G[0x9d5]` member `0x15f` |

The button-to-code filter `0x7cf2c` accepts exactly the five click-wheel codes (I).

## How the controller keeps keys (I unless marked)

The screen controller `G[0x99d]` is class `0x29`; its members are thunks into the vtable whose `+0x190` is the pop
`0xaab6c` that Hold Menu traced (`0x258a4`).

| Member | Native | Vtable word | Function | Does |
|---|---|---|---|---|
| `0x6a` | `0x1b964` | `+0xe4` | `0xbada8` | binds `(phase, code, handler)`: finds or makes the code's entry and stores the handler at `+4 + 4 × phase`; for phase 1 it also sets the code's repeat flag, `0xcb0a8(code, handler != 0)`, a byte table at `0x103ca008` |
| `0x6b` | `0x1b538` | `+0xe8` | `0x3fa70` | unbinds `(phase, code)`; phase 4 clears all four |
| `0x6c` | `0x1b9e0` | `+0xec` | `0xc3670` | saves `(phase, code)`, below |
| `0x76` | `0x1b924` | `+0x124`, then `+0x120` | `0xb146c` | pushes a screen with the handler as its on-enter, below |
| `0x7a` | `0x1ba9c` | `+0x138` | `0xcbc9c` | stores the handler at the top node's `+0x14` |

A binding entry is 20 bytes: the code, then one handler per phase.

### Saving a key: member `0x6c`

`0xc3670(controller, phase, code)` looks the code up, makes a record with `0xf5694(0, phase, entry)` (vtable
`0x26d18`, the phase at `+4`, a copy of the 20-byte entry at `+8`), and hands it to vtable `+0x168`, `0xc3a30`. That
calls the top history node's vtable `+0xc`, `0xc39f0`, which appends the record to the node's list at `+0x18`,
making the list on first use. The top node is the screen showing when the action runs: Music, when Artists' opening
action `0x83b` saves `(3, 0x10)`.

The pop `0xaab6c` gives the keys back. It calls node vtable `+4`, `0xbf6f0`, on the node it removes and then on the
new top. `0xbf6f0` calls each record's `+0x14`, `0xbf85c`, which calls controller vtable `+0xf0`, `0xbf568(phase,
copy)`: phase 4 copies the whole entry back, any other phase binds that phase's saved handler again through
`+0xe4`. Then it frees the list. A quiet pop of a node whose byte `+0x1d` is set, in Hold Menu's unwind, calls `+8`,
`0x51aec`, instead, which frees the list without giving keys back.

Measured with the extension list (V):

| Key on Music, after the list and Menu | Saved with `0x6c` | Runs |
|---|---|---|
| `(0, 0x10)` | no | the list's logger |
| `(2, 0x10)` | no | the list's logger |
| `(3, 0x10)` | yes, by the core's `list_open` | Apple's `0x79c` |

Apple's own Artists shows the same: it binds `(3, 0x10)` to `0x83f`, and after Menu back to Music, Play/Pause ran
`0x79c` (V).

### The `0x7a` handler: when it runs

`0xb146c(controller, handler, flag)` reads the top node. While that node's `+0x14` holds a handler, it runs it
through `0x91404`, again if the handler changed the top node. Then it calls vtable `+0x194`, makes a node with
`0xeaf74(0, handler)`, links it at `+0x104`, and runs the handler, which is the new screen's on-enter. The node's
`+0x14` is not cleared, so the handler runs at every push over that screen.

Each push in the runs logged the handler it ran (V):

| Push | Top node | Ran |
|---|---|---|
| Music to Artists | Music | `0x79e` |
| Artists to an artist's albums | Artists | `0x79e`, set by Artists' `0x83b` |
| Music to Now Playing, after Artists and two Menus | Music | `0x79e`, again |
| Music to the extension list | Music | `0x79e` |
| the extension list to a second list | the extension list | the logger the extension set with `0x7a` |

Menu from any of these ran no `+0x14` handler (V). [0045](apple-list-screens.md) inferred from one trace that the
handler runs on entry, before on-enter; what ran there was the handler of the screen below.

`0x79e` sets `G[0x9b2]` to `0x79c`, binds `(3, 0x10)` to `G[0x9b2]` and `(2, 0x10)` to `0x84f`: Play/Pause's
defaults (I). Artists' on-enter sets `G[0x9b2]` to `0x83f` before it binds `(3, 0x10)`, so the global is the screen's
current Play/Pause handler. `0x84f`'s release handler `0x79d` binds `(3, 0x10)` to `G[0x9b2]` and `(2, 0x10)` to
`0x84f` again.

## For extensions

- **Which keys.** A list can handle any phase of the five codes. Releases, phase 3, are what Apple binds for
  presses. Holds, phase 2, need the release rebound as above. Phase 1 never arrived. `sdk/rainbos.h` now names
  them: `RAINBOS_KEY_DOWN`, `_REPEAT`, `_HOLD` and `_UP`, and `RAINBOS_KEY_SELECT`, `_MENU`, `_PLAY`, `_NEXT` and
  `_PREVIOUS`.
- **Keys leak unless saved.** A key the list binds stays bound on the screen under it after Menu unless the opening
  action saved it with `apple_clear_key` (member `0x6c`) before the push, or the screen below binds it again on
  re-entry. The safe rule: save every `(phase, code)` the list will bind, in the opening action, before
  `apple_on_enter`. Apple's list-opening actions save only `(3, 0x10)` (14 of the 23 constant calls of `0x6c`; I),
  because the pop runs the uncovered screen's on-enter again, which binds Select and Menu, and `0x79e` resets
  Play/Pause at the next push (I).
- **The `0x7a` handler.** Keep Apple's `0x79e`, so a screen pushed from the list starts with Play/Pause's defaults.
  A handler of the extension's own there runs only when something is pushed over the list.
- **Naming.** `apple_clear_key` keeps its name in `apple.ld`; its comment now says it saves.

## Corrections to earlier findings

- [The list-screen findings](apple-list-screens.md) guessed that `0x6c` clears `(3, 0x10)`'s handler (G); it saves
  it for Menu to give back. They inferred that Apple runs the `0x7a` handler on entry, before on-enter; it runs at the
  next push over the screen. Amended there, and in [the TCmd findings](tcmd-bytecode.md).

## Method

The research extension and its runner are in rainbos-4g's
[`research/0055-list-keys`](../../../rainbos-4g/research/0055-list-keys/). `keys.c` adds Keys as the last Music
item, opens a four-row list through the core's `open_list`, binds a logger to every phase of the five codes except
`(3, 0x6e)` and `(3, 0x6f)`, which stay the core's, and sets a logger as the list's `0x7a` handler. Three hooks write
to a mailbox in fast RAM, `0x40000588`: at `0xac038` the phase, code and event type; at `0xac074` the handler about
to run; at `0xb14a8` the top node's `+0x14` as the push reads it. The loggers write which ran. `run.py` adds the
three sites for its build only, builds the core from rainbos-4g's committed `core/` and `sdk/`, and probes the
mailbox at `0xac03c`, `0xac078`, `0xac07c` and `0xb14ac`. It runs seven scripts at once, about 20 s:

| Run | Does |
|---|---|
| `keys` | the extension list: each button pressed and held, the wheel, a row that opens a second list, Menu twice |
| `leave` | the extension list, Menu, then Play/Pause held on Music |
| `leave-menu` | the extension list, Menu, then Menu held on Music |
| `artists` | Apple's Artists: hold Select, choose an artist, Menu twice, Play/Pause on Music |
| `buttons` | Next and Previous pressed and held on Artists, then three presses with the Hold switch on |
| `artist-play` | Play/Pause on an Artists row |
| `music` | Play/Pause pressed and held on Music |

The static reads used the scratch helpers of [the TCmd findings](tcmd-bytecode.md#method), with a scan of every
`TCmd` function for constant calls of members `0x6a`, `0x6b` and `0x6c` on `G[0x99d]`.
