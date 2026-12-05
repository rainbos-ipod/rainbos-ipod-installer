# Research: album shuffle in RetailOS 3.1.1

> **Findings only.** Measured on 2026-12-05 by static disassembly of the stock 3.1.1 image and by scripted runs
> in `rainbow-emu` that set Settings > Shuffle, start Shuffle Songs and record the play list the firmware builds.
> Nothing was written to a player. What the feature becomes is for
> [the firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0047](../../issues/features/0047-album-shuffle-in-retailos-3-1-1.md). Coordinates as in
[the run-time findings](osos-runtime-capabilities.md): image offset `0` is file offset `0x4600`, code runs from the
alias at `0`, RAM is at `0x10000000`. Confidence is **V** (verified in the emulator, or by reading the bytes),
**I** (inferred from disassembly) or **G** (guess). The runs, the play-order model and a site checker are in
rainbos-4g's [`research/0047-album-shuffle`](../../../rainbos-4g/research/0047-album-shuffle/).

## Answer

1. **3.1.1 offers Off, Songs and Albums**, the same three as RetailOS 1.3 on the iPod Video. Albums already plays
   the albums in a random order with each album's songs in album order, and it works: every run kept all 40
   tracks and played each album whole (V). The mode lives in Apple's settings object as two bytes, `+0x20`
   (shuffle on) and `+0x92` (albums), saved in `iPod_Control\Device\Preferences` at file offsets `0x18` and
   `0x8a` (V). The shuffle is `0x4b5cc`, a port of 1.3's `0x94440` (V).
2. **3.1.1 has the same hidden mode.** The settings byte `+0x93`, file offset `0x8b`, makes Albums also shuffle
   the songs inside each album. The shuffle reads it at two call sites and nothing writes it except the
   Preferences load (V). Setting it in RAM or in the Preferences file switches the mode on in stock 3.1.1 (V).
3. **It has the same bug** that iPodFirm's Shuffle Fixes fixes for it, their bug 3: the inner shuffle picks a swap partner
   from the start of the whole list instead of from the album, so songs move between albums, and some play twice
   while others never play (V: 8 of 40 lost with one seed, and the model loses some in 3 of 4 seeds). A 14-word
   in-place rewrite of the loop fixes it, and the fixed mode keeps every album whole with its songs shuffled
   (V). Shuffle Fixes' other three bugs are also in 3.1.1 at the matching places (V for two, I for one).

**Album shuffle in the sense of albums in random order and songs in order is already in stock 3.1.1**, as
Settings > Shuffle > Albums. Album shuffle in the sense of iPodFirm's Album Mix, albums kept together with their songs
shuffled, is **a fix plus an enable**: the core fixes the inner shuffle, and an extension sets the flag and shows
it in Settings.

## Where the shuffle mode lives (V)

The settings object was at `0x11f428ec` in every run of the test script. The word at `0x1041b5cc` held its
address at the main menu (V for the run, I that it is the global the code uses). The block from `+8` is the
Preferences file, so a field's file offset is the field less 8, as in 1.3: the format version `0x16` sits at
`+8`.

| Field | File offset | Meaning | Written by |
|---|---|---|---|
| `+0x20` | `0x18` | shuffle on | the setter `0xcd648` |
| `+0x92` | `0x8a` | albums | the setter `0xcd648`; the upgrade in `0xb5408` clears it below version 6 |
| `+0x93` | `0x8b` | also shuffle the songs in each album | nobody but the Preferences load |
| `+0xb44` | | dirty, set by `0x9e61c`, cleared by the save `0xe52cc` | |

A RAM diff while pressing Select on Settings > Shuffle found the three values in `+0x20`, `+0x92` and the
Settings object's mode byte, and nothing else that followed the mode (V). From reset to Shuffle Songs, a write
watch on `+0x90` to `+0x93` caught only the defaults' and the load's clears (`0x9b66c` from `0x8d9c8` and
`0xb7d48`) and the setter (V). A scan of the image for byte and halfword loads and stores at `+0x92` and `+0x93`
finds exactly these (V):

| At | Instruction | Function |
|---|---|---|
| `0x76588` | `ldrb r0, [r0, #0x92]` | the mode getter `0x76574` |
| `0xcd680`, `0xcd694` | `ldrb`, `strb` at `#0x92` | the setter `0xcd648` |
| `0xb5524` | `strblo r2, [r4, #0x92]` | settings load and upgrade `0xb5408` |
| `0xd0b2c`, `0xd0b30` | `ldrb r3, [r0, #0x93]`, `ldrb r2, [r0, #0x92]` | start a shuffled play list, `0xd0abc` |
| `0xe26d4`, `0xe26d8` | the same | smart playlist with random selection, `0xe251c` |

### The Settings item (V)

The Shuffle row's value ID is `0x27b5`, and the Settings object is the resource-chain object with vtable
`0x23a48` that [the Settings items findings](settings-items.md) describe.

- **The mode byte.** The object keeps the shown mode at `+0x1c`, loaded from the getter `0x76574`
  (`+0x20 ? (+0x92 ? 2 : 1) : 0`) at `0x9814c` (in `0x98140`) and at `0xd6860` and `0xd6878` (in `0xd6854`,
  which reloads it when the setting changed elsewhere). These three are the getter's only callers.
- **Select.** The set method, vtable `+0x54`, `0xcc164`, adds 1 to `+0x1c`, wraps past 2 to 0 (`cmp r0, #2` at
  `0xcc2c8`, `strbhi` at `0xcc2cc`) and calls the setter at `0xcc2d8`: `0xcd648(app, mode)`, where `app` is the
  object's `+0x58` and the settings are `*app`. The setter writes `+0x20 = mode != 0` and `+0x92 = mode == 2`,
  returns early if neither changes, and otherwise calls `0x9e61c(settings)` (dirty) and `0xe0d28(app)`, which
  rebuilds the current play list through `0xcbb54`. `0xcc2d8` is the setter's only caller, so no accessory command
  in 3.1.1 reaches it, unlike 1.3's four callers (I for what accessories do instead).
- **The value text.** The get method, vtable `+0x50`, `0x732d0`, answers key `0x27b5` with `0x27b6` plus `+0x1c`:
  for `'prID'` at `0x73780` to `0x7378c`, and for `'Str '` at `0x7379c` to `0x737ac`. The strings are `0x27b6`
  Off, `0x27b7` Songs and `0x27b8` Albums. The next ID, `0x27b9`, is the Repeat row's value ID and has no string,
  exactly the collision iPodFirm met in 1.3. With the wrap patched to 3 and no text hook, the fourth value shows
  an empty value and the setter treats mode 3 as Songs (V).

## The shuffle (V)

`0xd0abc(list, current, flag)` starts a shuffled play list. It reads `+0x93` and `+0x92` from the settings at
`list+8`, calls `0x4b5cc(list, current, albums, inner)`, and writes each track's new position to the track item's
`+0x24`. `0x4b5cc` is the music shuffle; its only other caller is the smart playlist's random selection at
`0xe26e4`, with no current track. Another Fisher-Yates, `0xd0bb4`, with its own random state at `0x1041fb60`,
does not run for Shuffle Songs in any mode (V).

| Address | What it does |
|---|---|
| `0x4b5cc` | the music shuffle, all modes |
| `0x3a768`, `0x480a0` | `0x3a768(list, 1)` or `(list, 6)` prepares a track list, and `0x480a0` copies the one at `list+0x268` (database order, Songs) or `list+0x27c` (album order, Albums) |
| `0xa6e28` | random index in 0 to n − 1; seeds the state once per boot |
| `0xb491c` | the generator: Park-Miller, 16807 and 2³¹ − 1 in Schrage form, constants at `0xb4988` |
| `0x72890` | the seed: two reads of `0x60006038`, `A ^ (B << 16)`, reached through `0x93f1c` |

The algorithm is the one [iPodFirm's shuffle research](https://github.com/TheFauxDreamer/iPod5.5Firm/blob/43eda56/re/shuffle.md)
gives for 1.3, and `model.py` implements it from the 3.1.1 disassembly. It reproduced every play list the
firmware built in these runs, Songs, Albums, the hidden mode and the fixed hidden mode, with emulator seeds and
poked ones, including a seed with bit 31 set, which needs the signed division the firmware uses (V).

- **Songs**: Fisher-Yates over slot 1 from the end; then the current track, if any, moves to the front.
- **Albums**: slot 6 is cut into groups of consecutive tracks with the same album name (UTF-16, case-sensitive,
  at most 255 characters, an empty name a group of its own). The groups are shuffled, the current track's group
  swaps places with group 0, and each group is copied out in order. Two albums with the same name sorted next to
  each other become one group (I). The group array and the second copy of the list cost 16 bytes a track while
  the shuffle runs; if the group array can't be allocated, Albums returns the list in album order (I).
- **Hidden mode**: as Albums, but each group is shuffled before it is copied, and the current track moves to the
  front.

### The play order in the emulator (V)

`testlib --tracks 40 --audio` makes four albums: A with 8 tracks, B 10, C 10 and D 12. Slot 6 sorts them B, D,
C, A. Each run sets Settings > Shuffle, starts Shuffle Songs and reads the play list as `0x4b5cc` returns it.
Now Playing agreed with the list: after 3 s of one-second tracks it showed "4 of 40" and the list's fourth track.

| Run | Seed | Play order | Tracks |
|---|---|---|---|
| Songs | `0x1f911f90` | B10 D3 C5 B4 B9 C7 B8 D7 B5 A7 … | 40 distinct |
| Albums | `0x2cc42cc3` | C1 to C10, A1 to A8, D1 to D12, B1 to B10 | 40 distinct |
| Albums | `0x1e3779b1` | B, A, D, C, each in order | 40 distinct |
| Hidden mode | `0x2cc42cc3` | C1 C3 B2 C7 B4 B6 B1 C9 B8 B9 A1 A5 B3 … | 40 distinct, albums mixed |
| Hidden mode | `0x1e3779b1` | B10 B1 B9 B3 B8 B4 B5 B2 B7 B6 A1 A8 B9 A5 B1 B4 B3 B10 … | 32 distinct: 8 repeated, 8 missing |
| Hidden mode, fixed | `0x1e3779b1` | B10 B1 B9 B3 B8 B4 B5 B2 B7 B6 A7 A8 A3 … then D, then C | 40 distinct, each album whole |
| Hidden mode, fixed | `0x2cc42cc3` | C5 C3 C2 C7 … A8 A5 … D12 D6 … B3 B1 … | 40 distinct, each album whole |

The hidden mode was switched on two ways: by poking `+0x93` after choosing Albums, and by booting a disk whose
Preferences file had `0x8b` set, which Settings shows as Albums and which shuffled exactly as the model's hidden
mode with that boot's seed, `0xfd01fd00`.

## The bugs (V unless marked)

The four bugs of iPodFirm's research, numbered as there, at their 3.1.1 places:

1. **An index equal to n.** `0xb491c` converts the state to single precision before scaling it, so states from
   `0x7fffffc0` to `0x7ffffffe` give 1.0 and the index n, one past the end, and the swap uses the word after the
   list (I for the states, from the same code as 1.3; bug 2 shows the effect).
2. **Seeds that stop the generator.** A seed of 0, `0x7fffffff` or `0x80000001` leaves the state at
   `0x7fffffff`, and every index is then n. With the seed forced to 0, Shuffle Songs built a list whose second
   entry was `0x00000170`, a word from past the end of the array, and which lost track D12.
3. **Inner album shuffle uses the wrong index.** The group loop at `0x4b88c` calls `0xa6e28(k − start + 1)` and
   swaps `work[k]` with `work[j]` (`add r1, r5, r0, lsl #2` at `0x4b8a0`), where it should be `work[start + j]`.
   Groups are copied out one at a time, so a song swapped into a group already copied is lost and one swapped out
   of it plays twice; songs swapped between groups not yet copied play in the wrong album. Over 2,000 seeds on the
   test library, the model loses songs with 1,500 of them, 5.1 on average. The stock menu can't reach this mode,
   so stock players never hit it.
4. **More than 32,767 tracks.** `0xa6e28` cuts n to 16 bits (`0xa6e50`, `0xa6e54`) and `0xb491c` cuts the index
   (`0xb497c`, `0xb4980`), so above 32,767 tracks the index goes negative and the swap writes before the list (I:
   no run with that many tracks). Stock 3.1.1 runs out of heap for Shuffle Songs near 21,000 tracks
   ([heap at run time](heap-at-run-time.md)); a larger heap from the cache change of ticket 0037 brings 32,768
   within reach.

### Fixes that fit in place

All three fixes rewrite Apple's instructions in place and need no code space, so they suit the core.

**Bug 3, 14 words at `0x4b884`** (V: the two fixed runs above, and the model with the fix matches them):

```text
0x4b884  e1a0700a  mov r7, sl              ; k = end; the body runs at least once, groups of one skip it
0x4b888  e0470008  sub r0, r7, r8
0x4b88c  e2800001  add r0, r0, #1
0x4b890  eb016d64  bl 0xa6e28              ; j in 0 .. k - start
0x4b894  e0800008  add r0, r0, r8          ; j += start
0x4b898  e0852107  add r2, r5, r7, lsl #2
0x4b89c  e0851100  add r1, r5, r0, lsl #2
0x4b8a0  e5923010  ldr r3, [r2, #0x10]
0x4b8a4  e5910010  ldr r0, [r1, #0x10]
0x4b8a8  e5813010  str r3, [r1, #0x10]
0x4b8ac  e5820010  str r0, [r2, #0x10]
0x4b8b0  e2477001  sub r7, r7, #1
0x4b8b4  e1570008  cmp r7, r8
0x4b8b8  8afffff2  bhi 0x4b888
```

The loop becomes a do-while, which frees the word for `add r0, r0, r8`. The loop's own two branches are the only
ones into the range. `0xa6e28` keeps `r8`.

**Bug 2, 7 words at `0xa6e34`** (V: with the seed forced to 0 the state became 1 and the list matched the model):

```text
0xa6e34  e5940004  ldr r0, [r4, #4]        ; the state, never 0 once seeded, doubles as the flag
0xa6e38  e3500000  cmp r0, #0
0xa6e3c  1a000003  bne 0xa6e50
0xa6e40  ebffb435  bl 0x93f1c              ; the seed
0xa6e44  e3c00103  bic r0, r0, #0xc0000000
0xa6e48  e2800001  add r0, r0, #1          ; 1 to 0x40000000
0xa6e4c  e5840004  str r0, [r4, #4]
```

**Bugs 1 and 4, 4 words**, as iPodFirm does it (I: not run): `mov r1, r5` at `0xa6e50`, `mov r0, r0` at
`0xa6e54`, and `cmp r0, r7` and `subge r0, r7, #1` at `0xb497c` and `0xb4980`, where `r7` holds n. The only other
caller of `0xb491c` is `0xd0bb4`, which passes its own 16-bit n and is unaffected.

## What an extension must hook

With the inner-shuffle fix in the core, there are two ways to surface the mode.

**A separate On/Off row (recommended for the MVP).** The extension adds "Album Mix" after Shuffle with the core's
API 1.2, `add_setting(RAINBOS_SETTING_SHUFFLE, action, label, register_value(value))`, keeps its value in its own
file as the 0046 stub does, and supplies the flag where the shuffle reads it:

| Site | Stock | Hook |
|---|---|---|
| `0xd0b2c` | `ldrb r3, [r0, #0x93]` | `bl` to a stub that returns the extension's flag in `r3` and keeps `r0`; `lr` is free, `0xd0abc` saved it |
| `0xe26d4` | `ldrb r3, [r0, #0x93]` | the same, if smart playlists with random selection should mix too |

The flag acts only when Shuffle is Albums; the row's value can say so, or the action can also call
`0xcd648(app, 2)`. To reshuffle what is playing after a change, the action calls `0xe0d28(app)`. Apple's
Preferences keep `+0x93` at 0, so removing RainbOS leaves nothing behind.

**A fourth value on Apple's Shuffle row, as iPodFirm does.** This uses `+0x93` itself and costs six sites:

| Site | Change |
|---|---|
| `0xcc2c8` | `cmp r0, #2` becomes `cmp r0, #3` |
| `0xcc2d8` | the setter call goes to a hook that sets `+0x93 = (mode == 3)`, calls `0xcd648(app, mode == 3 ? 2 : mode)`, and between Albums and the new mode, where the setter returns early, calls `0x9e61c(settings)` and `0xe0d28(app)` itself |
| `0x9814c`, `0xd6860`, `0xd6878` | the getter calls go to a hook that returns 3 when `0x76574` gives 2 and `+0x93` is set; `0xd6854` compares the two calls, so all three must agree |
| vtable `0x23a48 +0x50` | key `0x27b5` with `+0x1c` = 3 answers a core string ID, not `0x27b9`, the Repeat row's value ID |

Apple's save then keeps the mode in Preferences at `0x8b` for free, but a stock firmware written over RainbOS
would run the unfixed hidden mode, so the installer would have to clear `0x8b` when it restores stock, as
iPodFirm's app does.

## Not settled

- **The player.** Everything here ran in the emulator; nothing has run on the development player.
- **Starting from a song.** With Shuffle on and a song chosen from a list, the current track's album should go
  first and the song should play first in the hidden mode (I, from the disassembly). No run chose a song.
- **What accessories call** to change shuffle, given the setter's single caller.
- **Bug 4 on a real library** of more than 32,767 tracks, and whether the Albums mode's extra 16 bytes a track
  fail before Shuffle Songs on a large one.
