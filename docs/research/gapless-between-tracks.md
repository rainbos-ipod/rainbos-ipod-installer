# Research: what stands between two tracks

> **Findings only.** Measured by static disassembly of the stock 3.1.1 image and in rainbow-emu on 2026-12-05 and
> 2026-12-06. Nothing in this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0049](../../issues/features/0049-what-stands-between-two-tracks.md), on
[the audio path](audio-path-and-eq.md) from ticket 0048. Coordinates as there: an image offset is also the address
3.1.1 executes it at. Confidence is marked **V** (verified by disassembly, emulator run or both), **I** (inferred),
**R** (reported by [ipod-enhanced](other-portalplayer-projects.md#audio-and-gapless) and not rechecked) or **G**
(guess). The stub, the probe and every run are in `rainbos-4g/research/0049-gapless/`, whose README rebuilds them.
The test audio is a 440 Hz sine split across WAV tracks of awkward lengths, with the source frame number in the
right channel, so a recording shows exactly which source frame played when.

## Answer

1. **What stands between two tracks.** On stock, in order (V, emulator):
   - The decoder reaches the end of its file while the output ring still holds 7 to 8 slots (about 183 ms). The
     engine waits in the end-of-file drain `0x116e94` until the ring is empty, then enters state 2 (`0x116de4`).
     That part is audible music, not gap.
   - In state 2 the TX plays its silence buffer (the play-mode query `0x123f6c` reads state 2 as stopped).
   - The UI notices only on its music tick, a 500 ms timer, then sends play command 5. That wait was 37 to 382 ms,
     and 1,416 ms once, when the tick was busy writing the Preferences file (an emulator fault: 37 to 400 ms on the
     fixed emulator, see [Amended 2026-12-06](#amended-2026-12-06)). **This wait is the gap.**
   - Command 5 fades (`0x15e0bc`) and stops (`0x157df4`) the output, the next track's set-up rebuilds it, and the
     first sample of the next track plays 15 frames (0.3 ms) after the command. File open and decoder start cost
     nothing measurable in the emulator, because the read-ahead cache already holds the next file.
   - For WAV, the decoder also loses the last 1,152 frames of every track and zero-pads its last, short slot.

   Measured gaps between the last frame of one track and the first of the next: 48.8, 1,440 and 405 ms on one
   album, 90.5, 404 and 403 ms on another (table below); on the fixed emulator, 49.0, 425.0 and 403.3 ms, and 89.3,
   417.2 and 403.0 ms ([Amended 2026-12-06](#amended-2026-12-06)). An MP3 adds its codec's tail and lead, 53 to 77
   ms per join on the test files.
2. **Decoding ahead.** The engine has one decoder at a time and never knows the next track: the UI chooses it and
   sends command 5 after the engine reports state 2 (V). Two codecs cannot share fast RAM (V, 0048). So the next
   track cannot be decoded before the current one's decoder finishes, and it does not need to be: if the engine
   reports the end as soon as the decoder finishes, the ring's 8 slots (209 ms for MP3 and WAV, 186 ms for AAC)
   still play while the next track opens and decodes. What prevents that on stock is the drain, the TX's silence in
   state 2, the slow tick, the fade and stop, and a set-up that rebuilds the running output (V). The stub removes
   all five.
3. **Delay and padding.** 3.1.1 reads the `mhit` header far enough to hold the delay (`+0xb8`), sample count
   (`+0xbc`) and padding (`+0xc8`) but never reads those words (V). A 2004 library holds zeros there: iTunes wrote
   them from 7.0 in 2006 (R). The files can carry them: LAME's `Info`/`Xing` tag in MP3 and `iTunSMPB` in AAC
   (I). The installer can read the files on the computer and write the three words into the database, which costs
   the player nothing (I). Measured on a LAME MP3 (V): playback starts 2,257 frames late (the 1,152-frame `Info`
   frame decoded as silence, the 576 frames of encoder delay, and 529 of decoder latency) and ends padding minus
   529 frames late.
4. **The read-ahead cache.** Gapless does not depend on its size (I). At play start the stock cache read all of a
   21 MB first track and the first 3.6 MB of the second within 1.2 s, so it reads across the track boundary in
   play order and the next track's start is in RAM long before the join (V). Stock's size is enough; what gapless
   needs from it is the next file's first block, which it already holds.
5. **What gapless needs.** Sixteen instruction sites, each an ordinary RainbOS extension hook (none is a branch,
   no handler changes control flow), built and proven in the emulator: every frame of a split tone plays, in
   order, across every join, on two albums, with EQ on, after a manual skip, and when the album plays a second
   time (V). MP3 and AAC also need trimming from the delay and padding, which the stub does not do. The sites
   are [below](#what-ticket-0077-changes).

## Amended 2026-12-06

**Stock's gaps, measured again.** The figures above came from rainbow-emu `00e3a7c`, whose drive raised an
interrupt as soon as a write entered its data phase. Apple's driver took that for the end of the once-a-play
Preferences save, and the 1.02 s hold and the 1,440 ms join were that fault, not the firmware (rainbow-emu `e03179f`
fixed it, [ticket 0077](../../issues/features/0077-gapless-playback-in-the-emulator.md)'s progress note). On
`e03179f`, the same two albums on stock 3.1.1, the probe re-pinned to it (V):

| Album | Join | Lost | Between | State 2 to command 5 |
|---|---|---|---|---|
| 1-second tracks | 1 | 1,152 | 2,160 (49.0 ms) | 37.3 ms |
| | 2 | 1,152 | 18,744 (425.0 ms) | 400.2 ms |
| | 3 | 1,152 | 17,785 (403.3 ms) | 380.7 ms |
| 3-second first track | 1 | 1,152 | 3,937 (89.3 ms) | 88.5 ms |
| | 2 | 1,152 | 18,400 (417.2 ms) | 392.4 ms |
| | 3 | 1,152 | 17,773 (403.0 ms) | 380.4 ms |

So stock's gaps run from 49.0 to 425.0 ms, all of it the wait for the 500 ms music tick (37.3 to 400.2 ms) plus the
slot of silence the drain leaves. The Preferences save still runs once a play, 2.1 to 2.2 s after the press in these
runs, and now takes about 5 ms of the tick: `0xe52cc` to its flushed write `0x93c50` is 3.2 ms, and in the first album
command 5 followed 2 ms later. No join waits on it. The MP3 album's silences (50.6, 357.2 and 361.3 ms) are within
2 ms of the first runs. The player's save time is still not known.

**Trimming MP3 and AAC, the three things ticket 0077 needed (V, in the emulator).**

1. **Where each decoded slot goes.** The COP's decode pump `0x40015914` acquires a slot into the engine's `+ 0x1948`
   (`0x40017a30`), decodes into it through the decoder's vtable `+ 0xc` (MP3 `0x40006834`) and publishes it
   (`0x400154f0`). All of it runs from fast RAM, so none of it can hold a hook. Every slot then reaches the CPU's
   output worker in order, at `0x15a8c4` with the slot in `r2` and its bytes in `r3`, before the DSP: 16-bit stereo,
   4,608 bytes for MP3 and 4,096 for AAC, in slots `0x2400` and `0x2000` bytes apart, so each slot has room for twice
   its frames. That is where Gapless trims, with the bytes to submit set after the DSP at `0x15a8cc`.
2. **The numbers.** The MP3 decoder's open `0xdb438` reads the first 2,048 bytes at the audio offset through the
   engine's file reader and probes them at `0xdb594` (`r8` the buffer, `r0` the bytes): the `Info` frame and its LAME
   tag are there. Adding the `Info` frame's length to the audio offset at `r4 + 0xbc4` (`r4` the decoder + `0x3000`)
   makes the decoder start at the music's first frame, so a LAME track's lead is `delay + 529` frames. The AAC
   decoder's open `0xdbdd8` has opened the engine's file reader (the object at `[decoder + 0x18]`, the engine's
   `+ 0x2e84`, vtable `0x283fc`: read `+ 8` is `0x141b38`, seek `+ 0x18` is `0x40015418`, both callable from the COP)
   by `0xdbe78`, where the atoms can be read to `iTunSMPB`. Stock plays an iTunes AAC track 1,088 frames late
   (`delay - 1024`; its reader starts at packet 1), measured on `afconvert` files with a delay of 2,112. The `mhit`
   words: the importer has made each track's record by `0xb693c` (`r0`, the `mhit` header still at `sp + 0x424`), and
   the playing record is `[[[[0x103c99a8] + 4] + 0x2a8] + 0x20]` (the preferences object, its audio object, the
   playing entry, its record); the entry's `+ 8` is the next entry.
3. **The cut.** A slot may be submitted with any number of frames from 1 up, as long as it is not the first slot
   after the output starts: a short first slot made the output play 1,152 frames twice. A whole slot cannot be
   dropped from the output worker, so a slot with nothing audible plays frames held back from the slot before it.

What Gapless does with these is in its README and in ticket 0077's resolution.

## Stock, one join at a time (V)

The first join of the 1-second album (`img/c-wav.img`: tracks of 44,417, 30,011, 52,000 and 40,000 frames), on
the COP, with the I2S frames played since the play press:

| Time (ms) | Frames played | Event |
|---|---|---|
| 15,186.4 | 35,700 | decoder at end of file; drain `0x116e94` starts, with 8,076 frames queued |
| | 43,265 | last real frame of track 1 (its slot then plays 511 frames of zero padding) |
| 15,369.2 | 43,764 | ring empty: state 2 (`0x116de4`); the TX now plays silence |
| 15,406.3 | 45,400 | command 5 arrives (`0x116758`), 37.1 ms later |
| 15,406.3 | 45,402 | fade `0x15e0bc`, stop `0x157df4`, state 0 |
| 15,407.5 | 45,402 | track 2's decoder starts (`0x1164a0`); output start `0x1565b8` |
| | 45,415 | first frame of track 2 |

Every join, frames between the last frame of one track and the first of the next, and frames of the outgoing
track that never played. Stock is 3.1.1; the stub is `stub/ext.c` on the same image:

| Album | Join | Stock: lost | Stock: between | Stock: state 2 to command 5 | Stub: lost | Stub: between | Stub: state 2 to command 5 |
|---|---|---|---|---|---|---|---|
| 1-second tracks | 1 | 1,152 | 2,150 (48.8 ms) | 37.1 ms | 0 | 0 | 11.2 ms |
| | 2 | 1,152 | 63,522 (1,440 ms) | 1,415.6 ms | 0 | 0 | 5.0 ms |
| | 3 | 1,152 | 17,854 (405 ms) | 382.3 ms | 0 | 0 | 4.2 ms |
| 3-second first track | 1 | 1,152 | 3,992 (90.5 ms) | 89.7 ms | 0 | 0 | 5.6 ms |
| | 2 | 1,152 | 17,802 (404 ms) | 378.8 ms | 0 | 0 | 8.8 ms |
| | 3 | 1,152 | 17,776 (403 ms) | 380.5 ms | 0 | 0 | 8.0 ms |

Stock also loses the last 1,152 frames of the album; the stub plays all of it. The recordings also settle ticket
0066's open point: the counter written to the right channel comes back in the right channel, so `--wav` has the
channel order right.

### Why the UI is late (V)

- **The music tick.** The UI looks at playback from a timer at the music application's object `+0x18a8`. Its
  period is set once at boot by `mov r1, #0x1f4` at `0x65cbc`: 500 ms, the word at timer `+4`. The handler
  restarts it at `0x81054`, then runs `0x899b4`, which walks the requests (`0x89d44` each) and, for a finished
  one, advances to the next track (`0xa7f48`), which posts command 5. Other events restart the timer too, so ticks
  came every 500 to 560 ms. A tick costs about 0.25 million instructions on the Now Playing screen: the CPU ran
  1.45 million instructions a second with the 500 ms tick, 5.9 with 50 ms and 13.6 with 20 ms.
- **The Preferences save.** Once after playback starts (the flag at library `+0xb50`), a tick calls `0xa79d8`,
  which broadcasts `pwrp` (`0xc77d4`); the listener `0x4df74` reaches the Preferences writer `0xe52cc`, whose
  flushed write `0x93c50` held the music task for 1.02 s in the emulator, during which no track can change. It
  came 0.65 s and 2.1 s after the play press in two runs. How long the player takes is not known (I). The 1.02 s was
  the emulator's drive fault; on the fixed emulator the save takes about 5 ms
  ([Amended 2026-12-06](#amended-2026-12-06)).
- **An early-advance path.** The request tick can also advance before the end, at `0x89e98` to `0x89ee8`, by up to
  500 ms or half of a span in the request, behind several flags (I). Every advance in these runs came the other
  way, through `0x89f2c` after state 2 (V).

### The WAV decoder (V)

WAV uses the decoder with vtable `0x2200c`; its decode method `0x4f05c` runs in SDRAM and copies 4,608 bytes
(1,152 frames) per slot. It computes the bytes left as the data's end minus (position plus one slot):
`add r0, r0, r5` at `0x4f09c`, then `sub r6, r1, r0` at `0x4f0a4`. So it stops one slot early and every WAV track
loses its last 1,152 frames, the loss ticket 0066 measured. When less than a slot is left it zero-fills the rest
(`0x4f0cc`) and reads only the remainder (`mov r5, r6` at `0x4f0d0`), so the last slot carries 1,152 minus the
remainder of zeros. Taking the slot back off (`r0 -= r5` before `0x4f0a4`) plays every frame.

## Decoding the next track ahead (V)

- The engine on the COP plays one track per call of `0x115d50`, with the decoder object passed in (in fast RAM at
  `0x400019a0` in these runs). In state 2 it waits for commands at `0x115df0`; command 5 returns, and the outer
  loop calls `0x115d50` again with the next decoder. The same decoder type continues at `0x115f9c`; a different
  one stops the output at `0x115f64` and returns to build the new one.
- The next track is chosen by the UI only, at its tick, after state 2.
- After command 5 the set-up rebuilds a running output: `0x113090` (called at `0x116004`) resets the output
  pointers (`0x113128`) and posts a driver message that clears the FIFO (`0x11315c`); `0x14ce68` (at `0x116408`)
  rebuilds the ring through `0x14dcd4`; `0x129874` (at `0x116484`) zeroes the decoder-output counters at engine
  `+0x1948` to `+0x1960`; and `0x11648c` marks the output stopped (engine `+0x1940`). Skipping only the fade and
  stop, the ring's queued audio was lost or replayed out of order.
- The EQ: before every command 5 the UI resends the EQ preset (command `0x1f`) and EQ flags (`0x1a`), and each
  runs the EQ loader `0x105884`, which zeroes the filter histories. That is a click at a join that would otherwise
  be seamless, under any preset with a software stage.
- How long the next track takes to start, after command 5: 1.1 ms to the decoder's start and 0.3 ms more to the
  first sample for WAV; 4.9 ms to the first decoded slot and about 7 ms to the first sample for MP3. The ring's 209 ms is ample in the emulator. The player is slower and
  can wait for its disk; the slot cap of 8 at `0x14a960` can be raised as ipod-enhanced does (28 slots in its
  256 KiB arena, R) if the player needs a larger reserve (I).

## Delay and padding (V for 3.1.1 and MP3, R for AAC)

- **The database.** The importer reads `0xf4` header bytes of each `mhit` into its stack at `sp + 0x424`
  (`0xb68c8`) and reads fields up to `+0xa7`; nothing reads `+0xb8`, `+0xbc` or `+0xc8` (V). The 5.5G copies them
  into its track object; the 4G's track object has no field for them (R).
- **MP3.** A 128 kb/s CBR LAME file with an `Info` tag plays 2,257 frames late on 3.1.1: the `Info` frame decodes
  to 1,152 frames of silence, then the 576 frames of encoder delay, then the music, which the decoder's 529-frame
  latency shifts by 529 (V, by fitting the sine in each track). The track's decoded length is its MPEG frames times
  1,152, so after the music come padding minus 529 frames. With the stub joining instantly, the frames inserted at
  each join are exactly the outgoing track's tail plus the next one's 2,257 (V, four tracks). Trimming therefore
  cuts `delay + 529`, plus 1,152 when an `Info` or `Xing` frame leads, at the start, and keeps `count` frames.
- **AAC.** The reader starts at packet 1, so the cut is `delay - 1024` (1,088 for iTunes' 2,112), then `count`
  frames (R). Not measured here.
- **WAV.** None.
- **Where the numbers come from for a 2004 library (I).** The database fields are zero unless something writes
  them. The files: LAME 3.90 and later write the `Info` tag with delay and padding; iTunes' own MP3 encoder of the
  time did not; iTunes AAC files carry `iTunSMPB`. The computer is the natural place: the installer can decode or
  parse each file and write the three words into the `mhit`, inside the `0xf4` bytes 3.1.1 already reads.
  ipod-enhanced also parses the LAME tag on the player, from a hook at `0xdb594` in the MP3 header probe (R), and
  documents how iTunes 7.0, 7.7.1 and Finder write the fields differently (R).

## The read-ahead cache (V on the emulator, I for the player)

A three-track album of 21.2, 21.2 and 5.3 MB WAV files: at play start the cache issued 1,191 READ DMA commands
in 1.2 s, filling about 24.9 MB: all of track 1 and the first 3.6 MB of track 2. The join from track 1 to track 2 was
seamless with the stub. Playback then stopped 20.6 s into track 2, where the cache ran out, on stock as well: the
emulator never refills the cache, as [heap at run time](heap-at-run-time.md) found for seeking. Emulator tests of
gapless must keep the album well under 24.9 MB.

## The stub (V)

`research/0049-gapless/stub/ext.c`, 16 handlers, about 2 KiB of code at `0x370000` and its state at `0x378000`,
loaded into stock 3.1.1 by the probe. Each site is branched to a trampoline that saves `r0` to `r12`, `lr` and the
flags, calls the handler with the saved registers, restores them, runs the site's own instruction and continues
after the site: the shape the core gives an extension's hooks. No site is a branch or reads `pc`, so each passes
the extension builder's rule.

| Site | Stock word | Instruction | Handler does |
|---|---|---|---|
| `0x89d80` | `e1a00006` | `mov r0, r6` | for each request in the tick (`r4`): position from `0xdc944(r6, &ms)`, length at `r4 + 0x294`; within 2 s of the end, mark near |
| `0x81050` | `e1a00001` | `mov r0, r1` | the tick timer `r1`: period word `+4` is 20 ms while near (or for 25 ticks after a handoff), else 500 |
| `0xa79e8` | `13510000` | `cmpne r1, #0` | while near, `r1 = 0`: the Preferences save waits for a later tick |
| `0x116eac` | `e3500000` | `cmp r0, #0` | in the end-of-file drain, after its ring test: with the output running (engine `+0x1940`), `r0 = 1` ends the wait; arm |
| `0x123f9c` | `e3500000` | `cmp r0, #0` | in the TX play-mode query, after its state-2 test: while armed, `r0 = 0`, so the ring keeps playing |
| `0x116774` | `e5d40314` | `ldrb r0, [r4, #0x314]` | the engine command: 5 passes; `0x1f` and `0x1a` that change nothing become 3, the dispatch's no-op; anything else plays the ring out, then disarms |
| `0x116e30` | `e3500000` | `cmp r0, #0` | in command 5's stop `0x116e0c`: while armed, `r0 = 0`, stock's path for a stopped output, which in state 2 neither fades, stops nor clears the running flag |
| `0x116000` | `e5940e80` | `ldr r0, [r4, #0xe80]` | while armed, `r1 = 3`, so `0x113090` takes its early exit, past the pointer reset and the message that clears the FIFO |
| `0x14ceec` | `e1a03005` | `mov r3, r5` | while armed and called from the track set-up (`[sp, #28]` is `0x11640c`), a stride above the ring's maximum makes `0x14dcd4` return 8, which skips the ring rebuild |
| `0x116480` | `e1a00005` | `mov r0, r5` | while armed, save the six decoder-output counters before `0x129874` zeroes them |
| `0x11648c` | `e5880940` | `str r0, [r8, #0x940]` | while armed, restore the counters and store the running flag back unchanged; the handoff ends |
| `0x115f60` | `e5940e80` | `ldr r0, [r4, #0xe80]` | the next track needs another decoder: play the ring out before stock stops the output |
| `0x4f0a4` | `e0416000` | `sub r6, r1, r0` | WAV: `r0 -= r5`, so the decoder reads its last slot |
| `0x4f0d0` | `e1a05006` | `mov r5, r6` | WAV: note the short last slot (`r8`) and its real bytes (`r6`) |
| `0x15a8c4` | `e2841088` | `add r1, r4, #0x88` | the output worker, before the DSP: a noted slot goes through the DSP and EQ with its real bytes (`r3`) |
| `0x15a8cc` | `e1a05000` | `mov r5, r0` | after the DSP: a noted slot is submitted with its real bytes, so no padding plays |

What it showed, all in the emulator:

- **WAV, two albums:** every source frame played once, in order, across all six joins; the UI answered in 4 to
  11 ms of state 2; the last track played to its last frame.
- **EQ on (R & B):** the split album, gapless, was sample for sample identical to the same audio as one unsplit
  track on stock (bar the 1,152 frames stock loses at its end). With commands `0x1f` and `0x1a` let through
  instead, the outputs differed after every join.
- **Next pressed mid-track** skipped as stock does, with the joins either side seamless. **Playing the album
  again** after it ended (the stub still armed, the output still running in state 2, as on stock) played it
  seamlessly again.
- **MP3:** the UI answered in 6 to 16 ms, and each join inserted exactly the outgoing track's tail (padding
  minus 529) and the next track's 2,257-frame lead: 2,335, 3,397 and 3,296 frames (53 to 77 ms). The stub has no
  trim, so MP3 joins keep that.
- **Never run:** AAC; a join between formats (the `0x115f60` handler); pausing or seeking near a join.

The first form of the stub, which replaced instructions with branches into assembly, joined the same way; it is
not kept. Its experiments are `x.sh`.

## What ticket 0077 changes

The sixteen sites above, as one extension with its hooks and an On/Off setting, and:

1. **The switch.** Off, every handler returns at once, including the WAV fix, so the joins are stock's.
2. **Shared state.** `armed` is set on the COP (`0x116eac`) and read on the CPU (`0x123f9c`); the WAV notes go from
   COP to CPU too. The emulator does not model the cache; keep these words where both cores read the same value,
   for example through the window at `0x10000000` the core already writes code through (I).
3. **Trimming MP3 and AAC.** From the `mhit` words (or a LAME tag), cut the lead and tail computed above. The stub
   proves a short last slot (any length from 1 to 1,151 frames, submitted as is); the lead of a LAME MP3 is a
   whole slot plus 1,105 frames, and a slot with nothing left to play has not been tried. Either move the kept
   frames to the slot's start and submit fewer bytes, or carry frames across slots in the worker as ipod-enhanced
   does (R). Its player builds keep at least 512 frames per descriptor and 128-frame alignment (R), which the
   emulator does not enforce, so the player decides how short a slot may be.
4. **Formats.** WAV to WAV: proven. MP3 to MP3: proven apart from the trim. AAC to AAC: the same engine path with
   1,024-frame slots (I). Between formats: the decoder must change, so the join drains and keeps a gap (I).
5. **The player's timing.** A 2-second near window and a 20 ms tick cost about 30 million instructions per join
   (I, from the tick cost). The ring's 209 ms covered a 4 to 16 ms answer here; on the player, raise the slot cap
   (`0x14a960`) if a disk wait or a slower UI eats it.

## Not settled

1. How long the Preferences save and the first block of the next track take on the player.
2. The I2S DMA's minimum and alignment for a short slot, on the player.
3. A format change, and pause or seek within the last seconds of a track. (AAC joins and trims in the emulator:
   [Amended 2026-12-06](#amended-2026-12-06).)
4. Whether the early-advance path at `0x89e98` is reachable on the 4G.

## Method

Static work used capstone over the stock image, through 0048's helpers. The emulator work used a probe built on
rainbow-emu `00e3a7c` and testlib `f6fb74a`: it builds an album whose tracks are given files, can fill the
`mhit` timing words, loads code into memory, patches words, logs every hit of a set of addresses with the frames
played, and records the I2S output. `media/split.py` writes the split tone, `joins.py` reads it back frame by
frame, `lag.py` fits the tone for MP3, and `compare.py` compares two recordings. MP3 files came from LAME 4.0 at
128 kb/s. The checks of ipod-enhanced's addresses all held: the drain `0x116e94`, state 2 at `0x116de4`, command
5 through `0x116da0` to `0x116e0c`, the fade `0x15e0bc`, the stop `0x157df4`, the TX's per-slot `0x133038`, the
play-mode test at `0x123f98`, the `mhit` read at `0xb68f4` and the slot cap at `0x14a960`.
