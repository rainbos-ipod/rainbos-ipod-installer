# Research: the audio path, and where EQ clips

> **Findings only.** Measured by static disassembly of the stock 3.1.1 image and in rainbow-emu on 2026-12-05.
> Nothing in this file is a design decision. The firmware decisions it informs are in
> [the RainbOS 4G firmware spec](../specs/rainbos-4g-firmware.md).

Answers [ticket 0048](../../issues/features/0048-the-audio-path-and-where-eq-clips.md). Coordinates as in
[the run-time findings](osos-runtime-capabilities.md): an image offset is also the address 3.1.1 executes it at,
through SDRAM's alias at 0. Fast-RAM (IRAM) addresses are given with the image offset they are copied from.
Confidence is marked **V** (verified by disassembly, emulator run or both), **I** (inferred), **R** (reported by
[ipod-enhanced](other-portalplayer-projects.md#audio-and-gapless) and not rechecked) or **G** (guess). The stubs,
scripts and the emulator probe are in `rainbos-4g/research/0048-audio-path/`.

## Answer

1. **The path.** The COP decodes; the CPU does everything else. The CPU reads the file (all IDE, DMA, I2S and I2C
   traffic is the CPU's), the COP runs the decode pump and the first half of the codec, the CPU runs the second
   half of MP3 and AAC decoding as jobs (MP3 synthesis, the bulk of AAC), then the CPU's output worker runs the DSP
   chain on each slot in place and hands the slot to the I2S driver, whose APB DMA feeds the I2S FIFO and the
   WM8975 codec. Between them is a ring of 8 slots of 9,216 bytes, holding 1,152 frames (MP3, WAV) or 1,024 frames
   (AAC) of 16-bit interleaved stereo each, about 0.2 s of audio. (V)
2. **EQ.** The EQ is the DSP chain's second stage, on the CPU, in fast RAM. On the 4G it is a hybrid: up to five
   Direct Form I biquads in software plus the WM8975's own bass and treble controls. A preset is a list of up to
   five filter numbers into a 55-record table; the 4G uses the table whose records can also mean "set the codec's
   bass" or "set its treble". The software path scales 16-bit samples up by 2^9, filters in 32 bits, and on the way
   back clamps to 16 bits with no pre-cut: **that clamp at IRAM `0x40000598` is where the gain clips** (V,
   measured). R & B boosts up to +7.4 dB and Dance +6.6 dB, so any 100 Hz content above -7.2 dBFS clips under
   R & B. The codec's tone controls may clip inside the codec as well, which the emulator cannot show. Volume is the
   codec's analog headphone gain, so turning it down never prevents either kind of clipping (V). The Settings > EQ
   list is the 22 Apple presets, built at library load from a float table into a linked list, plus whatever else is
   on that list (V for the build, I for the menu).
3. **Headroom.** Both cores sleep most of the time. In the emulator at 80 MHz and one instruction per cycle, the
   CPU is 8% busy for 128 kb/s MP3 and 13% for 128 kb/s AAC; the COP 9% and 9%. The worst case measured, 256 kb/s
   AAC with a two-stage EQ preset, is 18% on the CPU and 11% on the COP. Each software EQ stage costs 1.3 million
   instructions a second, and switching the software EQ on at all costs another 1.3. (V in the emulator; real
   cycle counts are higher and need the player, see below.) Amended 2026-12-06: the core's fast EQ gives the same
   samples for 1.4 M fewer instructions a second under R & B and none at all with no software stage, and Crossfeed
   costs 1.54 M; see [the cost per sample](#the-cost-of-the-eq-and-crossfeed-per-sample).
4. **Insertion point.** On the CPU, inside the output worker's DSP call `0x115b68`, after the EQ and before the
   slot is submitted: wrap the call at `0x115c18`. Every MP3, AAC and WAV slot passes there in 16-bit stereo at
   the output rate. Inside the EQ's 32-bit stage loop is the place for anything that needs headroom, such as a
   clip fix, but it only runs while EQ is on. The COP is a poor place for per-sample work on MP3 and AAC, because
   their samples are not final until the CPU's decode jobs have run. (V for the path, I for the choice)

## The path, stage by stage

| Stage | Core | Code | Buffer and format | Confidence |
|---|---|---|---|---|
| File read | CPU | `TrackCacheReadTask` (R); IDE and its DMA | compressed bytes in the read-ahead cache, see [heap at run time](heap-at-run-time.md) | V (the CPU makes every IDE access during playback) |
| Decoder object and overlay | COP | constructors `0x1158cc` (`0x1ff8c` overlay), `0x115948` (MP3, `0x1fd54`), `0x1159e4` (AAC, `0x202e4`), `0x115a84`, `0x115ae8` (`0x202b0` overlay) | each copies its code and tables into fast RAM; see below | V |
| Decode pump | COP | pump start `0x40015914` (R), publish `0x40015a78` (R), engine command handler `0x116758` | writes PCM into the output slot | V for the core |
| Decode, first half | COP | MP3: overlay code at `0x40006008` and `0x4000c000`; AAC: `0xb1a3c`, `0xdfe54` and overlay code at `0x40006000`, `0x40015c90` | codec internal | V for where the time goes, I for which stage is which |
| Decode, second half | CPU | job worker `0x15a530`, which takes jobs from the decoder through its vtable; MP3: `0x119744` calls the 32-point DCT `0x2c5fc` (through `0x331c8`) and the windowing at IRAM `0x40001cac`, about 75% of the CPU's playback time; AAC: IRAM `0x40001528` to `0x40001e00`, about 80% | final 16-bit stereo in the slot | V for the core and the code, I that it is the MP3 polyphase synthesis and the AAC filter bank |
| Output ring | both | slot count = arena / stride, capped at 8 at `0x14a960`; ipod-enhanced reports a 256 KiB arena (R) | 8 slots of `0x2400` bytes at `0x15fbfff0` to `0x15fd1ff0` in this run; 1,152 frames (MP3, WAV) or 1,024 (AAC) per slot, 16-bit interleaved stereo | V |
| Output worker | CPU | loop `0x15a808`: waits on its event, takes a slot, calls the DSP `0x115b68` at `0x15a8c8` | in place in the slot | V |
| DSP chain | CPU | `0x115b68`, mode 1 for MP3, AAC and WAV alike | in place; see the next table | V |
| Submit | CPU | `0x160508` (an optional tap), `0x113c0c`, `0x1333d4` submits the slot to the TX adapter; `0x129598` advances the source clock | the slot itself; no copy | V for the calls, R for their roles |
| I2S driver | CPU | keeps one descriptor programmed ahead (`0x156950`, R); completion releases slots in queue order (`0x133be8`, R) | APB DMA from the slot into the I2S FIFO, one 32-bit word per stereo frame | V that the CPU makes every I2S and DMA access |
| Codec | CPU, over I2C at `0x1609c8` | WM8975 at I2C address `0x1a` | analog; `SAMPCTRL` `0x063` (44.1 kHz, I); DAC digital volume never written (0 dB); volume is `LOUT1VOL`/`ROUT1VOL` | V |

The DSP chain at `0x115b68`, in order, with `engine` the decoder engine (`0x144a91fc` in these runs) and `queue`
the output queue (`0x1446702c`, `engine + 0x2e80`):

| Order | Call | When | Does |
|---|---|---|---|
| 1 | `[engine + 0x90bc]` vtable `+0x18` | always | the rate converter; mode 2, the identity, for matching rates (R, `0x12a35c`) |
| 2 | `0x13cc70(queue, flags, buf, bytes)` | `[queue + 0xe8]` non-zero (veneer `0x20890`) | **the EQ**, below |
| 3 | `0x11b9cc` | `[engine + 0x90a4]` | an XOR checksum of the slot, a debug aid |
| 4 | `0x113d5c` | always | widens 8-bit samples to 16-bit; returns frames x 4 bytes |
| 5 | `0x13d8b0([engine + 0x90c0], ...)` | `[queue + 0xec]` (veneer `0x20898`) | a time-stretch stage (I) |
| 6 | `0x110e7c`, `0x111060` | `[engine + 0x2e74]`, `[engine + 0x2e78]` | fades (I) |

Stages 1 and 4 run on every slot. Of the rest, only stage 2 ran in the measured playback, and only with EQ on
(V, PC histograms).

### Codec overlays share fast RAM

The decoder constructors copy each codec's code into the same fast RAM, through the loaders at `0x1fbe4` to
`0x20370`, which use the boot scatter-load's copy `0x206d8` and zero-fill `0x206ec` (V):

| Overlay | Loader | Fast RAM | Image |
|---|---|---|---|
| MP3 | `0x1fd54` | `0x400016e4` +`0xd04`, zero to `0x40006000`; `0x40006008` +`0x49ac`; `0x4000c000` +`0x3888`, zero `0x3bf4` | `0x33ce30`, `0x33db34`, `0x3424e0` |
| AAC | `0x202e4` | `0x40001528` +`0x24f4`, zero `0x239c`; `0x40006000` +`0x468c`, zero `0xa910`; `0x40015c90` +`0x7f8` | `0x34e9b8`, `0x350eac`, `0x355538` |
| `0x1ff8c` (vtable `0x213d4`) | | `0x400019a0` +`0x58`; `0x40006000` +`0x6208` | `0x3465b4`, `0x34660c` |
| `0x202b0` (vtable `0x2419c`) | | `0x40001528` +`0x21a4`, zero `0xc000` | `0x34c814` |

So two codecs cannot be resident at once: an MP3 to AAC change has to reload fast RAM, which fits ipod-enhanced
draining and reconfiguring on a format change. Which of the last two overlays is WAV and which ALAC was not
checked.

## EQ

### Where it runs (V)

`0x13cc70` runs on the CPU from the DSP chain. It skips the slot unless the queue's rate (`+0x8c`) is at least
32,000 and its sample size (`+0x95`) is 16 or 8, then calls the fast-RAM EQ through veneer `0x208f0` once per 256
samples (128 stereo frames). The fast-RAM code is in the block the boot copies from image `0x33bf14` to
`0x40000000`:

| IRAM | Image | Does |
|---|---|---|
| `0x400009cc` | `0x33c8e0` | entry `(queue, flags, buf, samples, bits)`: returns unless bit 1 of the flags is set, samples is at most 256, bits is 16, the rate is 44,100 (coefficients at block `+0x1c`) or 48,000 (`+0x80`), and the block is ready; sets the lock, scales in, runs each flagged stage, scales out, clears the lock |
| `0x4000054c` | `0x33c460` | in: `sample << 9` into the 32-bit work buffer `0x400010d8` (7 bits of headroom) |
| `0x40000434` | `0x33c348` | one stage, Direct Form I over left then right: `y = (b0 x + b1 x1 + b2 x2 + A1 y1 + A2 y2) >> 24` with `smull`/`smlal`, coefficients Q24, `A1 = -a1`, `A2 = -a2` |
| `0x4000056c` | `0x33c480` | out: `>> 9`, then **clamp to -32,768 and 32,767 at `0x40000598` to `0x400005a4`** (image `0x33c4ac` to `0x33c4b8`), then `strh` back into the slot |

The EQ block is at `0x40000f54` in the zero-filled tail of that fast-RAM block (V):

| Offset | Size | Holds |
|---|---|---|
| `+0x00` | word | lock: the CPU's EQ sets it while it runs; the loader spins on it (`0x105894`) |
| `+0x04` | word | ready |
| `+0x08` | 5 words | one flag per stage: 1 for a software biquad |
| `+0x1c` | 5 x 20 | 44.1 kHz coefficients, `b0 b1 b2 -a1 -a2` |
| `+0x80` | 5 x 20 | 48 kHz coefficients |
| `+0xe4` | 5 x 32 | each stage's history, four words per channel |
| `+0x184` | 256 words | the work buffer, `0x400010d8` |

This is the same code as iPodFirm's [5.5G EQ](https://github.com/TheFauxDreamer/iPod5.5Firm/blob/43eda56/re/custom-eq.md)
on RetailOS 1.3, instruction for instruction in the stage and the converters, so their finding that the `>> 24`
truncates inside the feedback and leaves a small DC offset after low shelves applies here too (I).

### How a preset is stored and reaches the samples (V)

| Step | Code | Does |
|---|---|---|
| 1 | `0x980bc` at library load | clears the preset list (`0x8cf88`), calls `0x97c94`, then adds a preset with an empty name |
| 2 | `0x97c94` | makes the 22 Apple presets: names are `Str ` IDs from the table at data `0x10391c54` (image `0x32fa54`); values are 10 floats per preset at image `0x170794`, each x 100 into an `i16`. A new node (`0xbaa5c`) is made only when the list was empty; otherwise `0x64504` finds the node by name and refreshes its values |
| 3 | list | head at library `+0xbbc`; next at node `+0`, the name at `+0x1c` (a `u16` count, then UTF-16), a flag at `+0x232`; the 5.5G's node is `0x234` bytes with the values after the name (I for the 4G) |
| 4 | `0x6cb88`, `0x6b818` | the Settings > EQ list: the name of the n-th node that has a name, and the index of the current one (I that these are the menu's model, as on the 5.5G) |
| 5 | `0xa9a94` | applying a preset: the 10 values back to floats, to `0xdc630` (I for the scaling) |
| 6 | `0xdc630` | floats to bytes, then `0x11b694` |
| 7 | `0x11b694` | clamps the first 5 to 0 to 96 (`0x60`), builds engine command `0x1f` with them at `+0x38` and posts it through `0xab780` |
| 8 | `0x116758` case `0x1f` | COP: `0x14a55c(queue, msg + 0x318)` copies the 5 bytes to `queue + 0x678` and tail-calls the loader. Case `0x1e` sets one stage (index below 5, number at most 96, `0x14cad4`); case `0x1a` sets or clears bits of `queue + 0xe8`, bit 1 being EQ on (`0x14cb84`) |
| 9 | `0x105884` | the loader, on the COP: waits for the lock, then for each stage whose number is non-zero and below the table count, looks the record up (`0x1540c0`), copies both rate sets into the block with `a1`, `a2` negated, and zeroes that stage's history. A biquad record sets the stage's flag; a codec record sets the stage's flag to 0 and keeps its value as the bass or the treble. Sets ready. Then posts the bass and treble values (default `0x0f` each, bypass) to the codec driver: `0x150084`, `0x112768` |
| 10 | CPU, `0x1609c8` | writes WM8975 `BASSCTRL` (register `0x0c`) and `TREBCTRL` (`0x0d`) over I2C |

With Bass Booster selected the emulator's I2C trace shows `BASSCTRL = 0x0c3` and `TREBCTRL = 0x00f` written as
playback starts, right after both were reset to `0x00f`.

The command reaches the engine at each play start, so the loader runs and the stage histories are zeroed at
every track start (V for play start; I for every automatic track change).

### The two tables, and which the 4G uses (V)

The table count is the word at data `0x103925d8` (image `0x3303d8`): 55. Two tables of 55 records follow, each
record 40 bytes (five `i32` for 44.1 kHz, then five for 48 kHz):

- data `0x103925dc` (image `0x3303dc`): 54 software biquads and the empty record 0;
- data `0x10392e74` (image `0x330c74`): 27 biquads, 13 bass records and 14 treble records. A record whose first
  word is `0x7fffffff` sets the codec's bass, `0x7ffffffe` its treble, to the low byte of the second word.

`0x154074` picks the table at start-up and stores its address in the RAM word `0x1041b5b8`: the second table
when `0x10e9d0` returns 2, which it does for hardware ID top halves 5, 6, 8 and 9. Both 4G mono boards are 5, so
the 4G uses the second table. `0x1540c0(n)` returns `table + 40 n` when `n` is below the count, else the empty
record.

### The 22 presets on the 4G

Software gains are computed from the records at 44.1 kHz and are checked in the emulator for three presets below.
The codec values are WM8975 `BASSCTRL`/`TREBCTRL` bytes: bit 7 adaptive bass boost, bit 6 the higher cut-off, the
low nibble the intensity (the dB values and cut-offs are from Wolfson's register description, I).

| Preset | Filters | Software stages | Software peak | Codec |
|---|---|---|---|---|
| Acoustic | 1, 2, 3 | 2 | +3.5 dB | bass +4.5 dB adaptive, 130 Hz (`0x84`) |
| Bass Booster | 4 | 0 | | bass +6 dB adaptive, 200 Hz (`0xc3`) |
| Bass Reducer | 5 | 0 | | bass -6 dB, 200 Hz (`0xcc`) |
| Classical | 6, 7, 8 | 1 | cut only | bass +4.5 dB (`0x84`), treble +3 dB above 4 kHz (`0x45`) |
| Dance | 9, 10, 11 | 2 | +6.6 dB | treble +1.5 dB (`0x46`) |
| Deep | 12, 13, 14 | 1 | +3.0 dB | bass +4.5 dB (`0x84`), treble -6 dB (`0x4b`) |
| Electronic | 15, 16, 17 | 1 | cut only | bass +4.5 dB (`0x84`), treble +4.5 dB (`0x44`) |
| Flat | none | 0 | | none |
| Hip Hop | 19, 20, 21 | 1 | cut only | bass +4.5 dB, 200 Hz (`0xc4`), treble +4.5 dB above 8 kHz (`0x04`) |
| Jazz | 22, 23, 24 | 2 | +1.1 dB | treble +4.5 dB (`0x44`) |
| Latin | 25, 26, 27 | 1 | cut only | bass +4.5 dB (`0x84`), treble +4.5 dB (`0x44`) |
| Loudness | 28, 29, 30 | 2 | +4.5 dB | bass +6 dB (`0x83`) |
| Lounge | 31, 32, 33 | 2 | +3.9 dB | treble +3 dB above 8 kHz (`0x05`) |
| Piano | 34, 35, 36 | 2 | +3.7 dB | bass +3 dB (`0x85`) |
| Pop | 37, 38, 39 | 1 | +4.0 dB | bass -4.5 dB (`0x8a`), treble -4.5 dB above 8 kHz (`0x0a`) |
| R & B | 40, 41, 42 | 2 | +7.4 dB | treble +3 dB (`0x45`) |
| Rock | 43, 44, 45 | 1 | cut only | bass +4.5 dB (`0x84`), treble +4.5 dB (`0x44`) |
| Small Speakers | 46, 47 | 2 | +2.9 dB | none |
| Spoken Word | 48, 49 | 1 | +3.5 dB | bass -4.5 dB (`0x8a`) |
| Treble Booster | 50 | 0 | | treble +4.5 dB (`0x44`) |
| Treble Reducer | 51 | 0 | | treble -6 dB (`0x4d`) |
| Vocal Booster | 52, 53, 54 | 2 | +3.9 dB | treble -4.5 dB above 8 kHz (`0x0a`) |

No preset uses more than two software stages on the 4G, and filter 18 is in no preset.

### Where the gain clips, measured (V)

A generated WAV of 100 Hz, 1 kHz and 10 kHz sines at 0 to -18 dBFS played through stock 3.1.1 in the emulator,
recorded at the I2S FIFO (rainbow-emu `00e3a7c`). EQ off passes every step unchanged. Under R & B, the gain at
each tone matches the records exactly (+7.20, -1.66 and -0.01 dB measured and computed), and the 100 Hz steps
clip:

| 100 Hz input | Output RMS | Samples pinned at full scale |
|---|---|---|
| 0 dBFS | +2.1 dB | 71% |
| -3 dBFS | +1.6 dB | 58% |
| -6 dBFS | +0.7 dB | 33% |
| -9 dBFS | -1.8 dB | 0 |

Dance (+6.42, +2.95, +0.82 dB) and Vocal Booster (-3.73, +3.89, +0.15 dB) also matched to the hundredth of a dB,
and Dance clips at 1 kHz from 0 dBFS. Bass Booster leaves the samples untouched, because on the 4G it is entirely
the codec's bass control. Real music mastered near full scale therefore clips under every preset with a software
boost, at the clamp at `0x40000598`.

Turning the volume down in Now Playing writes `LOUT1VOL`/`ROUT1VOL` from `0x58` down in 1 dB steps and leaves the
recorded samples bit-identical, so the volume cannot keep the EQ out of the clamp.

The codec's own bass and treble are applied in the WM8975's digital filter before its DAC. Wolfson offers the
adaptive bass mode, which Apple uses for every bass boost, to keep that filter from clipping; the treble boosts
(up to +4.5 dB) are linear and can clip there. The emulator does not model the codec, so this part needs the
player (I).

### What a clip fix changes (I)

For [ticket 0069](../../issues/features/0069-eq-fix-in-the-emulator.md):

- **The software stages.** Pre-cut in the in-converter `0x4000054c` (a smaller shift than 9, or a multiply) and
  restore it in the out-converter, or replace the hard clamp in `0x4000056c` with a soft limiter. The work buffer
  has 7 bits of headroom, so nothing overflows before the clamp; the fix only decides what happens there. The
  converters are 8 and 23 instructions in fast RAM and use the words at `0x40000540` and `0x400005c8` as register
  save areas, so a longer version has to branch out, to SDRAM or to free fast RAM. A per-preset pre-cut can instead
  scale `b0`, `b1`, `b2` of the first stage by the preset's peak as the loader `0x105884` copies them.
- **Loudness.** A pre-cut lowers the level, and the 4G's DAC volume is already at its 0 dB maximum. Getting the
  level back means raising `LOUT1VOL` by the same amount, which runs out at the top of the volume range.
- **The codec tone.** A treble or linear bass boost can be paired with a DAC digital volume cut (`LDACVOL`,
  `RDACVOL`, registers `0x0a`/`0x0b`, 0.5 dB steps, never written by 3.1.1) through the same driver.
- **Cost.** Switching EQ on already costs the scaling pass on every sample even when a preset has no software
  stage, as Bass Booster, Bass Reducer and both Treble presets do. Skipping the pass when no stage flag is set
  saves 1.3 million instructions a second.

The smallest fix that does what 0069 asks is the per-preset pre-cut in the loader: after `0x105884` has filled the
block, scale the first software stage's `b0`, `b1`, `b2` (both rate sets) by the preset's software peak, at most
-7.4 dB for R & B. That keeps a steady tone at full scale out of the clamp; a transient can still overshoot a
little, because a filter's peak sample gain can exceed its peak frequency gain, so the clamp stays. With EQ off the
EQ returns at `0x400009f0` before touching a sample, so stock output with EQ off is unchanged by construction. The emulator can check the software stages only; the codec's tone controls need the
player.

### What a custom EQ needs (I, from the above)

For [ticket 0073](../../issues/features/0073-custom-eq-in-the-emulator.md):

- **Records.** The loader takes filter numbers 1 to 54 from the table at `[0x1041b5b8]`; the command path accepts
  up to 96. An extension can serve its own band gains by copying the 55 records to its own RAM, appending records
  55 to 96 (software biquads in Q24 with `a1`, `a2` not negated, or codec bass and treble records), raising the
  count word `0x103925d8` and repointing `0x1041b5b8`, after `0x154074` has run at start-up. No code changes; both
  words are RAM.
- **A preset.** Adding a node with `0xbaa5c(library, buffer)` (name at buffer `+2`, the 10 values x 100 at
  `+0x204`) should make it appear in Settings > EQ, as on the 5.5G. Not yet tried on the 4G.
- **Applying new gains at once.** Send command `0x1f` through `0x11b694`, or call `0x14a55c` on the COP: the loader
  takes the lock, so the CPU never sees half-written coefficients.
- **Limits.** Five stages in total, software and codec records together. Software stages run at 44.1 and 48 kHz
  only, on 16-bit content.

**Amended 2026-12-06 by ticket 0073.** Both the records and the preset work on the 4G in the emulator (V): rainbos-4g's
`custom-eq` extension appends 40 records as numbers 55 to 94 and adds a node named Custom with `0xbaa5c` after the
library load's preset step, `0x980bc`. `0xbaa5c` keeps the list in name order, so Custom shows between Classical and
Dance. Choosing a row in Settings > EQ runs `0xca3fc`, which finds the node by name and applies it through
`0xc5cf0(library, name, 0)`; the extension calls the same to apply new gains at once. The player object,
`[library + 4]`, holds the chosen preset's name at `+0x14`. Apple did not keep an EQ choice, its own or Custom, over
a restart in the emulator.

## Headroom, measured in the emulator (V)

The emulator runs one instruction per cycle at 80 cycles a microsecond. 3.1.1 programs the PLL to 80 MHz
(`PLL_CONTROL = 0x88000a03`, 24 MHz x 10 / 3) once at boot, from fast-RAM code at `0x40000c7c`, and did not change
it through boot, the menus and playback in these runs. A core counts as busy for each instruction it retires;
sleeping cores retire none. Each figure is a 5-second window starting 2 seconds into a track, on the Now Playing
screen, with the I2S output running at full rate throughout. The test audio is pink noise with two tones at about
-6 dBFS, encoded with LAME (CBR) and Apple's AAC encoder.

| Playing | CPU instructions/s | CPU busy | COP instructions/s | COP busy |
|---|---|---|---|---|
| paused (output plays silence) | 1.05 M | 1.3% | 0.03 M | 0.0% |
| WAV, 16-bit 44.1 kHz | 1.40 M | 1.8% | 0.40 M | 0.5% |
| MP3 128 kb/s | 6.35 M | 7.9% | 7.18 M | 9.0% |
| MP3 320 kb/s | 6.53 M | 8.2% | 11.38 M | 14.2% |
| AAC 128 kb/s | 10.43 M | 13.0% | 6.80 M | 8.5% |
| AAC 256 kb/s | 10.52 M | 13.2% | 9.03 M | 11.3% |
| MP3 128, Bass Booster (no software stage) | 7.48 M | 9.4% | 7.17 M | 9.0% |
| MP3 128, R & B (two stages) | 10.04 M | 12.6% | 7.17 M | 9.0% |
| MP3 320, R & B | 10.33 M | 12.9% | 11.36 M | 14.2% |
| AAC 256, R & B | 14.32 M | 17.9% | 9.02 M | 11.3% |

So the COP's load follows the bitrate (bitstream work), the CPU's follows the codec (synthesis), and the EQ costs
1.3 M instructions a second to switch on plus 1.3 M per software stage, all on the CPU. A crossfeed built like one
or two EQ stages (a filter on each channel's feed to the other, plus the mix) would add 1.3 M to 2.6 M on the CPU,
which leaves the CPU below 22% in the emulator's worst case.

**Checking against the player.** The ARM7TDMI takes 3 cycles for a load, 2 for a store, up to 5 for a multiply and
3 for a taken branch, and SDRAM code and data miss its cache; the emulator charges one cycle for each and has no
cache. The decoder and EQ inner loops run from fast RAM, which narrows the gap. Expect real busy fractions 1.5 to 3
times these (G). A player measurement, for example the idle-loop count or a timer read around the output worker's
DSP call, should settle it before crossfeed's design depends on a margin.

## The cost of the EQ and Crossfeed per sample

**Amended 2026-12-06 by ticket 0069.** Measured with the probe in rainbow-emu, which charges one cycle an
instruction, and estimated for the ARM7TDMI from ARM's instruction timings with `rainbos-4g/research/0069-eq-speed/cycles.py`.

**Apple's EQ (V).** Per stereo frame with EQ on: the in-converter `0x4000054c` takes 10 instructions (5 a sample:
`ldrsh`, shift, `str`, compare, branch), the out-converter `0x4000056c` 18 (9 a sample, its clamp 4), the entry
and `0x13cc70` under 1, and each stage `0x40000434` 28 (14 a sample: one load, `smull` and four `smlal`, three
`mov` that shift the history, two to keep `acc >> 24`, a store, compare and branch). So R & B, two stages, is 85
instructions a frame, 3.8 M a second. All of it runs from fast RAM on fast-RAM data, but for the slot's one read and
one write a sample, which are in uncached SDRAM (`0x15fbfff0` is SDRAM's uncached window). Apple multiplies each
term with the coefficient as `Rs`, the operand the ARM7TDMI's multiplier ends early on; a Q24 coefficient of
magnitude 1 or more takes all four steps. By the ARM7TDMI's timings a stage sample takes 46 cycles and the two
converters 24, so R & B costs 232 cycles a frame, 10.2 M a second at 44.1 kHz, about 13% of 80 MHz before any wait
on SDRAM. (I for the cycles: zero-wait fast RAM and the operand sizes are assumed.)

**Crossfeed (V).** The extension's C loop, from SDRAM in the heap, took 44 instructions a frame: two loads and two
stores (one of each on the slot, one on its 13-frame ring), four `smull` and two `mla`, and seven instructions that
rebuilt constants and reloaded the ring's address each frame. 74 cycles a frame by the ARM7TDMI's timings.

**What the core and Crossfeed do now (V).**

- The core replaces Apple's EQ entry: the literal at `0x208f4` points at `core_eq_run`, which runs per channel one
  pass a flagged stage. The first stage reads the slot and scales it itself, the last writes the slot through
  Apple's clamp, so the converters go; each pass is unrolled by two frames with the history registers' roles
  swapped between halves, so nothing moves the history; and every multiply takes a sample or history word as `Rs`,
  three steps at -6 dBFS. With no stage flagged, as in Bass Booster, it leaves the slot alone, as Apple's
  converters did in effect. The output is Apple's, bit for bit: in the emulator for Off, Bass Booster, Classical,
  R & B, R & B without the pre-cut (clipping) and five Custom bands, and in unicorn for 600 random slots with odd
  frame counts and overflowing coefficients.
- Fusing all stages into one pass per frame, as first suggested, does not pay on the ARM7TDMI: with 14 usable
  registers, keeping a second stage's 5 coefficients and 4 history words means loading them every frame, which
  costs more than the 32-bit work buffer's one load and one store.
- Crossfeed's loop is now ARM assembly with its constants and state in registers: 35 instructions, 61 cycles a
  frame, the same samples as the C (checked against the design's arithmetic in Python).

| CPU at 44.1 kHz | Apple or C, instructions/s | Now | Apple or C, cycles/s (I) | Now (I) |
|---|---|---|---|---|
| EQ on, no software stage (Bass Booster) | 1.23 M | 0.00 M | 2.12 M | 0 |
| EQ, one stage (computed from the loops) | 2.47 M | 1.41 M | 6.17 M | 3.88 M |
| EQ, two stages (R & B) | 3.76 M | 2.32 M | 10.23 M | 7.23 M |
| EQ, five stages (Custom) | 7.54 M | 5.23 M | 22.40 M | 17.29 M |
| Crossfeed | 1.94 M | 1.54 M | 3.26 M | 2.69 M |

The EQ rows are the CPU's instructions a second with a WAV tone playing, measured by the probe, less the 1.43 M it
takes with no EQ work; the one-stage row is the loops' counts times 44,100. The cycle figures leave out the wait on SDRAM, which is the same before and after: two
uncached accesses a sample for the EQ, two a frame for Crossfeed. With the worst case measured, AAC 256 with a full
Custom EQ and Crossfeed, the CPU now needs about 10.5 + 5.2 + 1.5 = 17.3 M instructions a second, 22% in the
emulator, where it needed 10.5 + 7.5 + 1.9 = 20.0 M, 25%.

### Fast RAM (V)

Fast RAM is 96 KiB at `0x40000000`, shared by both cores. Apple's boot scatter-load at `0x203b8` copies
`0x40000000` +`0xf1c` (and zeroes to `0x40001520`, which holds the EQ block and work buffer), `0x40015350` +`0x84c`
and `0x40016ca8` +`0x11e0` (zeroing to `0x40017e90`). The codec overlays start at `0x40001528`; the largest reach,
AAC's zero fill, ends at `0x40014f9c`, and MP3's at `0x4001347c`. `0x57c` returns `0x40016ca4` as a stack top, and
the boot loader leaves its sysinfo at `0x4000ff18` (`0x184` bytes, inside AAC's zero fill, read at boot) and a tag
at `0x40017f18`. A run that filled fast RAM with `0xa5` before the first instruction and dumped it after 8 s of MP3,
AAC and WAV playback with R & B left these unwritten in every run:

| Range | Bytes | Status |
|---|---|---|
| `0x40014f9c` to `0x40015350` | 948 | free: above every overlay, below the boot's second block |
| `0x40015b9c` to `0x40015c90` | 244 | free: between the boot's second block and AAC's third |
| `0x40016488` to `0x4001688c` | 1,028 | not free: the unused depth of the stack at `0x40016ca4` |
| `0x40017e90` to `0x40017f18` | 136 | free: after the boot's third block |
| `0x40017f34` to `0x40018000` | 204 | unknown: next to the boot loader's tag |

So 1,328 bytes are free under every codec measured, 948 of them in one piece. ALAC and Audible overlays were not
run; the overlay tables at `0x20430` to `0x206c4` reach no higher than AAC's.

The fast EQ takes none of it. Its passes, 432 bytes, replace Apple's EQ code in place (`0x40000434` to `0x40000588`
and `0x400009cc` to `0x40000a28`), which only the veneer reached, and leave the other 216 bytes of that code and the
second half of the work buffer, `0x400012d8` to `0x400014d8`, unused. Coefficients and histories stay in Apple's EQ
block. The core checks at boot that fast RAM holds the passes, and if not logs it to `load.txt` and runs the same
passes from SDRAM. Crossfeed stays in SDRAM: the core has no way to give an extension fast RAM, and its 140-byte loop
fits the CPU's cache while it runs.

## Where per-sample processing can run (I)

| Place | Core | Sees | For and against |
|---|---|---|---|
| **Wrap the call at `0x115c18`** (`bl 0x113d5c` in the DSP chain) | CPU | every slot of every format, 16-bit stereo at the output rate, after the EQ: `r6` the buffer, the return value the byte count | runs whether EQ is on or not; one slot per call (1,152 or 1,024 frames); state carries naturally from slot to slot. **The recommended place for crossfeed.** |
| Inside the EQ, after the last stage at `0x40000a88` | CPU | 32-bit samples with 7 bits of headroom, 128 frames at a time | the right domain for a clip fix or a limiter; only runs when EQ is on and the rate is 44.1 or 48 kHz |
| The output worker after the DSP, `0x15a8cc` | CPU | the same slot, the DSP's byte count | ipod-enhanced's trim hook already lives here (R); a second hook would have to chain with it |
| The COP decode pump, publish at `0x40015a78` | COP | for MP3 and AAC, slots before the CPU's synthesis jobs finish | not final PCM for MP3 and AAC; only usable for formats decoded entirely on the COP |

The CPU is the right core because the samples are final there and the CPU has the most measured headroom. Pixo
Plus runs its tone biquads on the mini's COP, but 3.1.1 on the 4G splits decoding across both cores, so the COP
never holds a finished slot (V for the split).

## What this means for gapless

For [ticket 0049](../../issues/features/0049-what-stands-between-two-tracks.md), whose findings are in
[what stands between two tracks](gapless-between-tracks.md):

- The ring holds at most 8 slots, about 209 ms of MP3 or 186 ms of AAC, which bounds what can play while the next
  track opens unless the cap at `0x14a960` is raised, as ipod-enhanced does (V for the cap).
- The DSP and EQ run per slot at output time on the CPU, so a join that keeps the ring sees both tracks through
  the same EQ state; but the EQ loader runs at each play start and zeroes the stage histories, which a seamless
  join should skip or defer (I).
- Codec overlays share fast RAM (`0x400016e4` to `0x4000f888` for MP3, `0x40001528` to `0x40016488` for AAC), so
  a join between an MP3 and an AAC track cannot decode both at once (V for the overlap).

## Not settled

1. Real-hardware busy fractions, and whether 3.1.1 lowers the clock when the screen sleeps.
2. Whether the WM8975 clips under the treble presets, and by how much; this needs a recording from the player's
   line or headphone output.
3. Which of the overlays at `0x1ff8c` and `0x202b0` is WAV and which ALAC.
4. Where the selected preset is saved, and whether an added preset node survives a library reload.

## Method

Static work used capstone over the stock image, read from `~/ipod-research`. The emulator work used a probe built
on rainbow-emu `00e3a7c` and testlib `f0e26a9`: it builds a library whose songs are a given file, drives the menus,
and counts the PC of every instruction each core retires. Codec and clock writes came from rainbow-emu's device
trace. Everything is in `rainbos-4g/research/0048-audio-path/`, with a README that rebuilds the media, the images
and every table above.
