# What two other PortalPlayer firmware projects found

A review, 2026-12-05, of two projects that patch Apple's firmware on PortalPlayer iPods:

- **ipod-enhanced** (`~/code/ipod-enhanced`, upstream `sd-zhang/ipod-enhanced`, release r51). It patches the same
  firmware as RainbOS 4G, the 4G mono's `iPod_4.3.1.1.ipsw` (About shows 3.1.1), so its addresses apply to ours
  directly. It also has a 5.5G target on 1.3. Its maintainer reports r51 working on a 4G.
- **Pixo Plus** (`~/code/ipod-mini-pixo-plus`, upstream `Rosselman/ipod-mini-pixo-plus`). It patches the iPod mini
  2G's 1.4.1 (`iPod_7.1.4.1.ipsw`, PP5022). It is the same firmware generation, so the mechanisms transfer but the
  addresses do not. Eight of its 38 features are ports from ipod-enhanced.

Both are MIT-licensed: code can be reused with the copyright and licence notice kept.

Marks: **V** we checked it against our image, code or notes; **R** reported by the other project and not yet checked
by us. Every address is an osos offset unless the text says otherwise. Pixo Plus addresses are for the mini and are
given only to show what to look for.

## Stock firmware from Apple

Both projects link Apple's own downloads, which still work (V: all four answered 200 on 2026-12-05, and
`iPod_4.3.1.1.ipsw` from Apple hashed the same as our archive.org copy). The paths have random suffixes, which is
why our guesses at them failed ([RetailOS build identity](retailos-build-identity.md#obtaining-stock-images-b)).

| IPSW | Model | SHA-256 |
| --- | --- | --- |
| [`iPod_4.3.1.1.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2691.20060912.ipDcw/iPod_4.3.1.1.ipsw) | 4G mono, 3.1.1 | `576e05def7800e28cfd9a28ec36518964ab7a356f3b035e3fc223b0816be9ed9` (V) |
| [`iPod_10.3.1.1.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2692.20060912.pODcW/iPod_10.3.1.1.ipsw) | 4G mono Rev A, 3.1.1 | `b526ccf1c99406ee5863e2aba47d9a550699bfcab72c32cc97ec70137310070f` (V) |
| [`iPod_25.1.3.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2967.20080313.Cnvkg/iPod_25.1.3.ipsw) | 5.5G, 1.3 | `840b2480ad5b692c098cb772c3d2bf8f58bf37557788782b596ac01c27ecdc32` (R) |
| [`iPod_7.1.4.1.ipsw`](https://secure-appldnld.apple.com/iPod/SBML/osx/bundles/061-2690.20060912.PdMin/iPod_7.1.4.1.ipsw) | mini 2G, 1.4.1 | `8811a6c77cd478c1051c1a3de0aef26b2f341abdd76ae040a046c49d6a949ae9` (R) |

This lets the installer fetch the stock image itself and check it by hash, so users don't have to find one, and the
same works for each model it adds.

## How they build, and how it compares to ours

- **Code goes after osos, like ours (V).** ipod-enhanced links its gapless code at `0x356f10`, with `.bss` at
  `0x1452f014`, and appends it to the stock osos of `0x356f14` bytes, the same length our notes use. Our core links
  at `0x356f20`. Pixo Plus appends 182,016 bytes on the mini, 93,868 of them a rebuilt resource tail.
- **Expected bytes are checked before every patch (V).** Their `replace_word` and `branch` refuse to write unless
  the stock word matches, as our `build.py` does. Neither project scans for function signatures; addresses are
  pinned per firmware, and the stock image's SHA-256 is checked first.
- **Shared hook sites (R).** Pixo Plus puts one branch at a shared site, calling an ordered dispatcher. Our core
  owning `0x755d8` and serving extensions through the API is the same idea.
- **Patch files that ship no Apple bytes (R).** Pixo Plus's `.ipepatch` is an LZMA stream of `["c", src, len]`
  (copy from the user's firmware) and `["d", off, len]` (new bytes), and an audit rejects any stock span of 64
  bytes or more in the payload. ipod-enhanced's `.ipepatch` is a ZIP of `manifest.json` and a bsdiff, with SHA-256
  for source, target and patch. Both match our rule never to ship Apple bytes.
- **IPSW install path (R).** Both rebuild the firmware inside Apple's IPSW, so a user can flash with Option-click
  Update in iTunes or Finder, keeping the music. Pixo Plus handles the mini's compact `!ATA` container (directory at
  `0x4000`, osos at file offset `0x4600`), moving the later images to make room and recomputing the additive osos
  checksum. Its flasher wraps Rockbox's `ipodpatcher` for backup, write, read-back and restore, tested only in
  simulation. Our installer writes the firmware partition directly; an IPSW output is a second route worth weighing
  for users who already know the iTunes restore.
- **Rev A (R).** ipod-enhanced checks that the 4G Rev A package (`iPod_10.3.1.1.ipsw`) holds a firmware member
  byte-identical to the regular 4G's, and keeps Rev A's own updater layout. A Rev A model entry in our installer
  could reuse the 4G payload. Nobody has flashed Rev A yet.
- **Testing (R).** ipod-enhanced runs Apple's code on the host under Unicorn with ARMv4T rules and fixtures for the
  parts it doesn't model, and keeps a "hardware boundary" list of what only the player can prove. Pixo Plus checks
  sections, hooks, resource alignment, checksums and frozen output hashes. Our emulator boots the whole firmware,
  which these projects don't have.

## Settings

- **Separate files instead of growing Preferences (R).** Our finding that Apple reads and writes Preferences at
  exactly 0xb3c bytes ([menus, strings and settings](menus-strings-settings.md)) matches ipod-enhanced's choice.
  Volume Limit keeps two alternating 20-byte files, `iPod_Control/Device/VolumeLimit0` and `VolumeLimit1`, each with
  magic `0x564c4d31`, a generation, its complement, the cap and its complement. Boot takes the newest valid one, and
  a save never overwrites the only good copy. Reset All Settings doesn't touch them. This is a good model for an
  extension's own settings file.
- **Spare bits in existing preferences (R).** Alarm Backlight uses bit 24 of the Main Menu mask at preferences
  `+0xb34` (set means off), which Apple's save, load and migrations already keep. Pixo Plus puts its settings at
  `0xB3A` to `0xB4B` of the mini's preferences. These are offsets in each firmware's runtime object; how they map to
  the 4G file is not checked.
- **Runtime offsets (R).** The effective volume ceiling is at preferences `+0xb48`; the dirty byte is `+0xb46`.
  Our notes put the save's dirty flag at settings `+0xb44`; the two may be different objects or bases.
- **Settings rows (R).** ipod-enhanced builds its rows from Apple's own value providers and immediate-cycle command
  2155: Repeat is property `0x27b9` (Off, One, All), and Contrast's read-only property `0x27b3` draws the chevron.
  Alarm Backlight reuses Apple's On and Off strings. This bears on [ticket 0046](../../issues/features/0046-how-a-setting-shows-and-changes-its-value.md).
  Volume Limit's slider keeps a draft while the wheel turns and saves on Select only, so the wheel never writes to
  disk.

## Strings, menus and TCmd

- **Resource rewriting (R).** Pixo Plus rebuilds the whole resource database (`BMap`, `View`, `Menu`, `Str `,
  `TCmd`) as a new tail, with custom IDs in `0x6100` to `0x61FF` and new TCmd atoms that call native handlers. Its
  Spanish translation has 81 strings in an `esES` root and keeps the 17 fallback roots. Our core answers its strings
  at run time from `0x755d8` ([strings and menu items](strings-and-menu-items.md)). Both work; theirs is the
  reference if extensions ever need translated strings.
- **ipod-enhanced's menu marquee is resource-only (R):** it edits list resources from root `0x1a507c` and changes no
  code. Its "longer pauses" are not: `navigation_qol` replaces the call at `0xd2ad8`, where Apple times the pause
  partway as start pause × 3 / 10, to make it 840 ms in lists (V, ticket 0102, which reimplements both).
- **A TCmd pitfall (R).** A rebuilt TCmd's declared length must include the padding to an even length: the loader at
  `0x68efc` and `0x68f00` reads a halfword count right after the code, and an odd address is an unaligned halfword
  read on the ARM7. See [the TCmd findings](tcmd-bytecode.md).
- **Hold Menu (R).** Script 2120 at `0x1bb16a`, bound to event 2 and key `0x6e`, calls 1868(1855). Script 1855
  unwinds to home command 1882 or builds it with 1875. Apple's unwind and pop are `0xaad88` and `0xaab6c`; history
  construction and destruction are `0xeaf74` and `0xfc520`. Leave callbacks still run, so recording and seeking end
  cleanly.

## Library and lists

- **Artists without compilation-only artists (R).** The track's compilation flag is byte `+0x11 & 2`, set by the
  importer at `0xb698c` to `0xb69a0`. The filter goes in the index builder `0x4a1d0`, after the query predicate and
  before the name dedup at `0x4a350`, so an artist with any ordinary track stays. The artist query keeps its cache
  and count at `+0xa8c` and `+0xa90`; `0xc5594` sets the list selection. Our `apple.ld` agrees on the Artists count
  `0xe0498` and the row name `0x6e60c` (V).
- **Browsing from Now Playing (R).** The UI object holds the album at `+0x628` and the artist at `+0x428`, as
  length-prefixed UTF-16. The query's filters are at `+0x670` and `+0x270`; `0xc6724` clears indexes and predicates
  without replacing the playing queue, and `0xe2dac(ui, 3)` forces album order.
- **The playing queue (V).** Query `+0x44` owns the playing queue and `+0x48` is On-The-Go. The audio
  object's `+0x2a4` and `+0x2a8` name the queue and the exact playing entry. Changes take the lock at query `+0xa70`,
  which is the database's hold and release; append is `0x47ea4`, which also inserts at a position, and the
  1,000-entry On-The-Go limit is in its caller `0xb1cd4`. Remove is `0x515e0`, which sends `dpli` before freeing;
  that one was read in the image, not run. Pixo Plus edits the live queue in place and copies a shared playlist
  before changing it. Checked by
  [the up next queue findings](up-next-queue.md#checking-ipod-enhanceds-offsets). These bear on
  [ticket 0056](../../issues/initial-research/0056-where-the-now-playing-list-s-bytes-go.md): `0x47ea4` lies just
  before 0056's `0x480b4`.
- **Quick Scroll (R)** changes Apple's list, wheel and draw paths and maps "All" and leading punctuation to `#`.
  Several of its 4G behaviours still need real-library checks.

## Audio and gapless

ipod-enhanced's [gapless reference](../../../ipod-enhanced/comparisons/iPod_4G_Mono_vs_5_5G_Gapless.md) answers much
of [ticket 0049](../../issues/features/0049-what-stands-between-two-tracks.md) for this firmware (R):

- **Why the gap.** The decoder knows only its own file. At end of file it drains output at `0x116e94`, sets engine
  state 2 at `0x116de4` and waits. The UI then sends play command 5, which runs `0x116da0` and `0x116e0c`: fade
  (`0x15e0bc`), stop (`0x157df4`) and a cold open of the next file.
- **The fix.** Keep the outgoing track's ring and FIFO playing through state 2 (about 0.6 s in 28 slots for AAC and
  MP3); keep the output from picking its silence buffer at `0x133038` while that audio remains; at `0x116da0` start
  the next track without the fade and stop, reusing the running ring when format and geometry match. Trim frames
  in the CPU worker `0x15a8cc`. UI response took 52 to 472 ms in their logs, which sets the size of the reserve.
- **Timing data.** The 4G reads `mhit` `+0xb8` (delay), `+0xbc` (sample count) and `+0xc8` (padding) at `0xb68f4` but
  never copies them into the track object; they carry them through to the decoder. MP3 needs 529 frames of
  synthesis latency plus the Info/Xing frame, and LAME tags can correct database values. They document how iTunes 7.0,
  7.7.1 and today's Finder sync write these fields differently; Finder adds one frame of padding unless the count
  divides by 588.
- **Other names.** `TrackCacheReadTask`'s name is referenced at `0x4c1a8`; `TPCMQUEUE`'s queue setup at `0xf9610`,
  its constructor call at `0x1bd20` and its vtable at `0x293ac`.
- **Limits.** Shuffle, repeat and wrap stay native; pausing in the last 0.6 s keeps the gap; a format change drains
  and reconfigures.

Pixo Plus (R) adds an async disk wake 3.5 s before the end (`PowerManager` client 5) and fast end-of-file polling in
the last 2.2 s. It dropped an approach that poked timers across cores because it raced. Its tone controls run
Q2.30 biquads on the COP with double-buffered coefficients, which bears on
[ticket 0048](../../issues/features/0048-the-audio-path-and-where-eq-clips.md)'s crossfeed and EQ.

On the 5.5G, ipod-enhanced found late reads when audio lay past the cached file prefix and the disk had spun down.
That is a different firmware and doesn't explain
[ticket 0057](../../issues/initial-research/0057-why-the-player-restarts-on-some-tracks-with-a-smaller-read-ahead-cache.md)'s
restarts, but it marks the read-ahead path as one to watch.

## Display, power and clock

- **An LCD race (R).** A backlight update writes LCD contrast register 4 while the drawing task streams pixels to
  register `0x12`; forced interleavings sent pixels to contrast and contrast to pixel RAM. ipod-enhanced's
  `lcd_serialization` wraps six LCD transactions (redraw, init, display mode, suspend, power, contrast) in Apple's
  recursive mutex, whose ID it keeps at `0x14534658`. Anything of ours that draws or touches the backlight outside
  Apple's drawing task should take the same lock.
- **Battery percentage (R, mini).** Pixo Plus reads ADC channel 3 in the battery poll only, filters it, and serves
  the UI from a cache with no I²C traffic.
- **Play counts (R, mini).** Smart Scrobble counts a play at 50% or 4 minutes of real listening, ignoring scrubbing,
  and writes the count to the 20-byte `mhdp` record.

## Leads for RainbOS 4G

1. Use the Volume Limit file pattern for extension settings files.
2. Give 0049 and 0048 ipod-enhanced's gapless reference as the starting point, and check its addresses in the
   emulator before building on them.
3. Check 0056's arrays against the playing-queue layout above.
4. Take Apple's LCD mutex in any core or extension code that draws outside Apple's task.
5. Weigh an IPSW output in the installer next to the direct partition write, and a Rev A model entry that reuses the
   4G payload.
6. Let the installer download the stock IPSW from Apple and check its SHA-256, instead of asking the user for one.
