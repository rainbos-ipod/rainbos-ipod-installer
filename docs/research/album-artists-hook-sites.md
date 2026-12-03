# Album Artists hook sites in RetailOS 3.1.1 (4G mono)

> **Findings only.** Measured read-only, and true whatever the firmware effort turns out to be.
> Nothing in this file is a design decision. The firmware decisions built on it are in
> [the RainbOS 4G firmware spec](../../docs/specs/rainbos-4g-firmware.md).
> Installer decisions live in [architecture-installer.md](../architecture-installer.md).
Answers
[Map every hook site Album Artists needs in RetailOS 3.1.1](../../issues/initial-research/0025-map-every-hook-site-album-artists-needs-in-retailos-3-1-1.md).

Image: `~/ipod-research/4g-mono/stock/Firmware-4.3.1.1` (byte-matched stock, READ-ONLY analysis).
Compare image: `~/ipod-research/4g-mono/stock/Firmware-4.3.1`. Device dump:
`~/ipod-research/4g-mono/firmware_partition.bin`.

## Coordinates (do not translate these)

- image offset `0x0` == file offset `0x4600` in the stock image **and** in the partition dump (verified by
  byte comparison in earlier sessions).
- runtime address == `0x10000000` + image offset.
- No `+0x800`. Nothing from `iPodFirm` (5.5G) or `repriseos` (OSOS) offsets transfers here; those repos were
  used only for *mechanism*, never for addresses.
- Data and code pointers stored in the image are **bare image offsets** (e.g. a vtable entry reads
  `0x0004c8b0`), while strings/rodata literals are also bare (`0x0032d9e0` = the `"nil"` string at image offset
  `0x32d9e0`). Code that runs uses the `0x10xxxxxx` window. Both windows address the same bytes; this is why
  `find_addr_literals(0x100b6748)` finds nothing but `find_addr_literals(0xb6748)` does.

Method: Capstone ARMv4 disassembly of the whole code range (`0x2000`–`0x356f14`), forward `bl`/`b` xrefs,
pointer-literal scans, plus targeted structural searches (for example every `add rX, rY, #imm` whose decoded
immediate equals a known pool offset). Structural searches are how the string-pool, allocator and browse
modules were found, because this UI does not reference strings or screens through address literals.

## Verified data layout (the ground the hook sites sit on)

All offsets below are read directly out of the importer's per-track setup block and the per-field accessors, so
they are verified, not inferred.

`r8` in the importer is the TrackData object (allocated 0x40090 bytes at `0x8d8e4`-adjacent code via `0x9b8e8`).
`r4` is the current track record.

Record fields (verified at `0xb6b34`–`0xb6b90`, which builds the slot-pointer array):

| record offset | contents | written by |
|---|---|---|
| `+0x00` | back-pointer to the owning TrackData/db object | (used as `ldr r0,[r0]` in every field accessor) |
| `+0x11` | per-field "needs sort key" bit flags (bit 3 title, bit 4 artist, bit 6 album, bit 7 genre) | `0x3cfc0`, `0x3ceb0`, `0x3ce60`, `0x3cf74` |
| `+0x18` | track flag word (bit 0, bit 6 `0x40` set by the importer) | importer |
| `+0x24` | title string index | kind 1 |
| `+0x28` | **artist string index** | kind 4 |
| `+0x2c` | **artist sort key string index** (derived, see `0xe3100`) | `0xe3100` |
| `+0x30` | album string index | kind 3 |
| `+0x34` | kind-2 string index | kind 2 |
| `+0x38` | composer string index | kind 8 |
| `+0x3c` | genre string index | kind 5 |
| `+0x40`, `+0x44`, `+0x48`, `+0x4c`, `+0x50`, `+0x54` | later string slots (kinds 6, 7, 9, 10, 14 …) | importer |

String pool array: `db + 0xb0 + 0x2c·k`, 4-byte-header blocks, exactly as the ticket says. The importer's
setup block at `0xb6850`–`0xb68b4` proves these are live:

| pool offset | k | holds |
|---|---|---|
| `db+0xb0` | 0 | title |
| `db+0xdc` | 1 | **artist and composer share this pool** |
| `db+0x108` | 2 | **derived artist sort key** (not initialised by the importer — see below) |
| `db+0x134` | 3 | album |
| `db+0x160` | 4 | kind 2 text |
| `db+0x18c` | 5 | genre |
| `db+0x1b8` | 6 | kind 6 text |
| `db+0x1e4` | 7 | kind 7 text (`sl` in the importer) |
| `db+0x210` | 8 | kind 9 text |
| `db+0x23c` | 9 | kind 9/other |
| `db+0x268` | 10 | kind 10 text |
| `db+0x44c` | 21 | last pool in the array |

There is no free pool: `0xb0 + 0x2c·21 = 0x44c` is the final entry and every one of them is claimed. So the
album-artist strings cannot be parked in an existing pool slot; they need either the `db+0x108`-style derived
pattern (a pool the importer does not touch but the DB object owns) or a runtime side structure. `db+0x108` is
the proof that a per-track *derived* string in a shared pool is a supported idiom on this generation.

Pool primitives (verified by call sites, signatures read from callers):

- `0x76b10` — pool view: `(pool, index, ?r2, &out1, &out2@sp)`; takes a guard call to `0xd3fc0`; reads
  `pool+0x14`, `pool+0x24`. Returns `-0x31` (`0xffffffce`) on a bad index.
- `0x795dc` — the wrapper the per-field code uses: `(pool, index, &a, b) -> bl 0x76b10(pool, 1, index, b, &a)`.
- `0xcdb1c` — pool store: `(pool, text, &slot)`; writes the new index through `slot`. 16 callers, including S12.
- `0x51bbc` — pool release. 14 callers.
- `0xb8880` — **the mhod string reader, and it is kind-agnostic** (8 callers): the element cases all call it
  as `(r0 = stream, r1 = 1, r2 = kind, r3 = pool, [sp] = slot pointer)`, with the kind taken straight from
  `[sp,#0x418]`. It stores the text in the pool and writes the resulting index through the slot pointer. Since
  the kind is an argument, a hook can call it for kind `0x16` / `0x1d` without writing any new element parser.
  This is the single most useful finding on this page. The importer primes its per-element scratch area with the
  0x5c-byte `0x3faf0` clear at `0xb6824`–`0xb6834`; a hook that calls `0xb8880` from elsewhere must reproduce
  whatever that scratch holds (not decoded).

## Hook site table

Confidence key — **verified**: the instruction words quoted were read from the stock image at that offset and
the behaviour was read from the surrounding disassembly. **inferred**: the site is real but the *role* is a
judgement (e.g. "this is the Artists level" rather than "this is a browse level").

The column headed *what a patch must do* is the only speculative column, and it is speculative about a shape
nobody has chosen. It says what an in-image implementation of this one feature would need at that site, written
before the firmware effort had a target. Read it as one option's consequences. The offsets, the words, and the
description of what the stock code does are the measurements.

| # | image offset | runtime | site | what the stock code does | anchor words (stock image) | what a patch must do | confidence + reason |
|---|---|---|---|---|---|---|---|
| S1 | `0xb6c10` | `0x100b6c10` | mhod kind dispatch | Loads the element kind (`ldr r0,[sp,#0x418]`), `cmp r0,#0x11`, then `addls pc,pc,r0,lsl #2` over an 18-entry branch table at `0xb6c20`. Kinds 18…255 fall through. Kind 22 and kind 29 are `HI`, so `addls` is skipped and control reaches the branch at `0xb6c1c`. | `e59d0418` `e3500011` `908ff100` `ea0000a8` | This is the preferred insertion window. Replace the four words with `cmp r0,#0x16` / `beq capture22` style tests (or a single `bl` detour) that call the capture routine for kinds 0x16 and 0x1d and otherwise resume at `0xb6c18`. The kind is in `r0`, the element body has not been consumed yet, and `[sp,#0x414]`/`[sp,#0x410]` still hold the element's byte span. | **verified**. Words read from the image; the fall-through for `r0 > 0x11` follows from the `LS` condition on `cmp r0,#0x11`. |
| S2 | `0xb6ec4` | `0x100b6ec4` | unsupported-kind skip path | `ldr r0,[sp,#0x414]`; `ldr r1,[sp,#0x410]`; `sub r1,r0,r1`; `ldr r0,[r7]`; `bl 0x316ac` — computes the element's remaining byte count and seeks past it, then `mov r5,r0` and the shared error tail at `0xb6edc`. This is where kind 22/29 payload is thrown away. | `e59d0414` `e59d1410` `e0401001` `e5970000` `ebfde9f4` | Alternative (worse) hook: detour the first word and re-derive the kind yourself; the kind is not live here, so S1 is cleaner. If hooking here, must reproduce the seek for all other kinds. | **verified**. Same window as the ticket's stated `0xb6ec4`; the seek callee is `0x316ac` (chunked forward skip, 0x400-byte chunks, negative case routes to the seek at `0x3a06c`). |
| S3 | `0xb6cf0` | `0x100b6cf0` | kind 4 (artist) element case — the template to copy | `ldr r3,[sp,#0x598]` (slot = `record+0x28`); `mov r1,#1`; `str r3,[sp]`; `ldr r3,[sp,#0x5c0]` (pool = `db+0xdc`); `mov r0,r6`; `ldr r2,[sp,#0x418]` (kind); `bl 0xb8880`; then `mov r0,r4`; `bl 0x3ceb0`; `b 0xb6edc`. | `e59d3598` `e3a01001` `e58d3000` `e59d35c0` | This is the six-instruction body a kind-22/29 capture should imitate. A capture routine can call `0xb8880` directly with `r2 = 0x16` (or `0x1d`), `r3` = a pool pointer, `[sp]` = a slot pointer. Nothing new has to be written to parse an mhod string element. | **verified**. Words and the pool/slot pairing both read from the image. |
| S4 | `0xb6850` | `0x100b6850` | pool-pointer table for the track loop | Twelve `add r3, r8, #pool` / `str r3,[sp,#slot_desc]` pairs building the pool array used by every element case (`0xb0`, `0x134`, `0x160`, `0xdc`, `0x18c`, `0x1b8`, `0x210`, `0x23c`, `0x268`, `0x44c`, plus `sl = r8+0x1e4`). | `e28830b0` `e58d35cc` `e2883f4d` `e58d35c8` | If album-artist text goes into a db-owned pool, its base must be computed here (or in the detour). If it goes into a runtime side index, do not touch this block. | **verified**. |
| S5 | `0xb6b34` | `0x100b6b34` | record slot-pointer table | Builds the slot addresses the element cases consume: `record+0x24`, `+0x30`, `+0x34`, `+0x28`, `+0x38`, `+0x3c`, `+0x44`/`+0x40` (via `stmdb`), `+0x48`, `+0x4c`, `+0x50`/`+0x54`. | `e2843024` `e58d35a4` `e2843030` `e58d35a0` | Only needs editing if the record itself gains a field. The record is a fixed layout shared with the writer path at `0x783xx`, so adding a field is expensive; the derived-field idiom (`record+0x2c`) is preferable. | **verified**. |
| S6 | `0xb6d14` | `0x100b6d14` | per-track artist finalisation | The `bl 0x3ceb0` immediately after the artist string is stored, and only for the artist case. Every other kind has its own twin (`0x3cfc0` title at `0xb6ca8`, `0x3ce60` album at `0xb6cd4`, `0x3cf74` genre at `0xb6d54`). | `ebfe1865` `ea00006f` | iPodFirm's "track load" site. Hook after this call (or inside S7) to attach the album-artist value to the record that has just been completed. | **verified**. |
| S7 | `0x3ceb0` | `0x1003ceb0` | artist-changed recompute | `push {r2,r3,r4,lr}`; reads `record+0x28`, `db = [record]`, `pool = db+0xdc`; `bl 0x795dc` (pool view); `bl 0x92e58(text, units, 0x1d)`; sets/clears bit `0x10` of `record+0x11`; then `mov r0,r4; bl 0xe3100`. Called from the importer (`0xb6d14`), from the field-setter module (`0xcdeac`) and from `0x40cbd8`. | `e92d401c` `e5901028` `e1a04000` at `0x3ceb0`; the field signature `e28000dc` `eb00f1c2` sits at `0x3cec8` | This is the best single "one track's artist just landed" notification point: three callers, one argument, already a leaf call. Also the exact place where the derived-key machinery is triggered, which is the idiom Album Artists should copy. | **verified**. |
| S8 | `0xe3100` | `0x100e3100` | derived artist sort-key builder | Single caller (`0x3cf00`). Gets the artist text through `0x78604`, strips a leading article using a 12-byte scratch (`bl 0x147ec` zero fill, `bl 0x32ca0`), then reads/writes the key slot `record+0x2c` in pool `db+0x108` with `0x76c90` / `0xcdb1c` / `0x51bbc`; finishes with `bl 0x3cf08`. | `e92d4070` `e24dde42` `e28d8f80` | Reference implementation, not a hook target: it proves a per-record derived string in its own pool, refreshed on artist change, is the native pattern. Album Artists should build its key the same way (same article handling → matching sort order). | **verified** (behaviour read line by line; the exact collation rule of `0x92e58`/`0x32ca0` was not decoded). |
| S9 | `0x785f0` | `0x100785f0` | artist text accessor (returns pool view) | `mov r2,r1`; `ldr r1,[r0,#0x28]`; `ldr r0,[r0]`; `add r0,r0,#0xdc`; `b 0x76c90`. | `e1a02001` `e5901028` `e5900000` `e28000dc` | The cheap-substitution hook: make it return the album artist when the feature is enabled. Only 2 callers (`0x47458`, `0xe1c80`), so the blast radius is small and provable. | **verified**. |
| S10 | `0x78604` | `0x10078604` | artist text accessor (copies out, converts bytes→UTF-16 units) | Same field/pair, but `bl 0x76af8` and halves the returned byte count for `r4` when non-NULL. Callers: `0x41718`, `0x41728`, `0x4e0c4`, `0xe3134`. | `e92d4010` `e1a0c001` `e5901028` `e5900000` | Second substitution hook; must stay consistent with S9 or the browse and the sort key will disagree. | **verified**. |
| S11 | `0x786d4` / `0x786e8` | `0x100786d4` / `0x100786e8` | **Composers screen's field accessors** | Identical shape to S9/S10 but `ldr r1,[r0,#0x38]` → pool `db+0xdc`. Composers is therefore *not* a separate screen implementation: it is the same browse machinery pointed at another record field, reusing the artist pool. | `e1a02001` `e5901038` `e5900000` `e28000dc` | This is the template the ticket asks about, and it says the cheap way to add Album Artists is to make it another field view, not another screen. | **verified** (accessors verified; "Composers uses this accessor" is high-confidence inference from the field offset `+0x38` = composer). |
| S12 | `0x47390` | `0x10047390` | browse filter / group matcher | Takes `r0` = a field-mask descriptor and `r1` = a record. Branch per bit: `tst r0,#1` title (`desc+0x08`), `tst r0,#4` **artist** (`desc+0x408`), `tst r0,#0x200000` **composer** (`desc+0x1040`), `tst r0,#8` album (`desc+0x608`). Each branch fetches the record's text through the S9–S11 accessors, compares it against the descriptor's slot with `0x91fc0`, and on a hit calls `0xcde8c(record, desc_slot)` (single caller) and OR-accumulates the field bit plus a two-word side-effect mask loaded PC-relative. So S12's return value is a wide "which fields matched" mask, not a boolean. | `0x47390`: `e92d4fff` `e1a08000`; artist branch head `0x47434`: `e5980000` `e3100004` `0a000016`; composer branch head `0x4749c`: `e5980000` `e3100980`; album branch head `0x47508`: `e5980000` `e3100008` | iPodFirm's "filter text" site. Album Artists needs either a new mask bit + new `0x200`-byte descriptor slot here, or must reuse the artist bit. Descriptor is 0x1200+ bytes with 0x200-byte text slots, so there is room for one more field. | **verified** for the instruction words and the per-field pairing; **inferred** for "this is the browser's filter" (its only caller chain runs through the browse module S14/S16). |
| S13 | `0xe1c20` | `0x100e1c20` | descriptor fill (record → field-mask descriptor) | The inverse of S12, on the **same descriptor structure**. Builds the mask word at `desc+0x00` (the exact word S12 tests) and then fetches each field's text into the slot S12 will compare: sort title via `0x78a20` → `desc+0x08`; **artist via `0x785f0` → `desc+0x408`**; **composer via `0x786d4` → `desc+0x1040`**; **album via `0x785a4` → `desc+0x608`**; further fields via `0x7888c` → `desc+0x1254` and `0x78840` → `desc+0x808`. Single caller `0xa8f1c`. | `e92d43f0` `e24ddf43` `e1a09001` | Must be extended in lockstep with S12: one new field means one new mask bit, one new `orr` into `desc+0x00`, one new fill here and one new compare in S12. The descriptor has free room (`desc+0x1254` is already the fifth slot). | **verified** for the words and field pairing; **inferred** role. |
| S14 | `0xe19e4` | `0x100e19e4` | apply/match driver | Allocates a scratch node (`0x9d5e0`), calls `0xacd10`, then `bl 0x47390` (S12) and `bl 0x47d14`, OR-accumulates the returned masks, commits through `0x9bd40` / `0xcdde8`. Four callers: `0xa8ee0`, `0xa9680`, `0xaa3e0`, `0xcae08` — all inside the browse module. | `e92d4fff` `e24dd024` `e1a06000` | Where a new field's match result has to be folded into the browse decision. | **verified** words and callers; **inferred** semantics. |
| S15 | `0x91fc0` + `0x40dc4` | `0x10091fc0` / `0x10040dc4` | text comparison primitives | `0x91fc0(a,b,ctx)` compares only the **first UTF-16 unit** of each string (`ldrh r3,[r1]`; `ldrh ip,[r0],#2`) through the collator `0x40dc4` and returns 0 when equal. It is *not* a full string compare. `0x40dc4` is the real collator (8 callers, all in the `0x414xx`–`0x41dxx` text module and `0x91fc0`). | `e92d4008` `e58d2000` `e1d130b0` | Any grouping the feature does itself must call `0x40dc4` (or a full-string wrapper in `0x414xx`) per unit; using `0x91fc0` gives letter-level grouping only. Cheap hook opportunity: patching `0x40dc4`'s callers changes collation globally — do not. | **verified**. Corrects the ticket's "browse sorting reads …" assumption: at least the `0xa82xx` grouping helpers group on first character. |
| S16 | `0xa82c0` and `0xa8430` | `0x100a82c0` / `0x100a8430` | "advance to the next row whose **album** differs" | Walk the list (`0x65394` first, `0x70e50`/`0x726dc` next), read each track's album through `0x785a4`, compare with `0x91fc0`, honour a "distinct first letter" flag at `browser+0x233` and the selected-string buffer at `browser+0xe0`/`+0xe5`, allocate/attach nodes with `0xaa680`/`0xaaa50`. `0xa82c0` has 6 callers (`0x3f170`, `0x70e10`, `0x89a70`, `0xa8998`, `0xa8c6c`, `0xe20d4`), `0xa8430` 3 (`0x726ac`, `0xa90b4`, `0xe20a8`). | `e92d4ff0` `e24dde40` / `e92d4fff` `e24dde40` | The album level's row grouping. **Amended 2026-12-03:** there is no artist twin, because the Artists level never groups at run time; it reads a precomputed table at `db+0xa8c`, built by `0x4a1d0` ([the list-screen findings](apple-list-screens.md#album-artists-sites), A1 to A5). An Album Artists mode meets S16 only after a choice, at the albums level. | **verified** for the album role (album accessor is in the body); **inferred** that these are browse row grouping. |
| S17 | `0xa8be8` | `0x100a8be8` | browse context activate/refresh | Big entry (`push {r4-r11,lr}`): takes flags in `r7`, clears/sets `browser+0x233`, reads the DB from `browser+0x2a8`, the track list from `[browser+0x2a8]+0x20`, runs S16 for the album level, then S14 (`0xe19e4`) and `0xdc9bc`, and writes a block of state at `browser+0x2764…0x2784`, `+0x2778/+0x277c` (clamped against `+0x2998`), `+0x29b4`. 8 callers: `0xa7110`, `0xa7300`, `0xa75b4`, `0xa77b8`, `0xa78e8`, `0xa89e8`, `0xa9108` and one outside the module at `0xd98d0`. | `e92d4ff0` `e1b06001` `e2845d80` | iPodFirm's "activate" site at the browse level: the point where a per-session album-artist filter state would be installed/cleared. | **verified** words and callers; **inferred** that this is browse activation rather than a playback context (it drives the browse filter chain, but no screen name is recoverable). |
| S18 | `0xd31b4` | `0x100d31b4` | **database parse driver** | Allocates nothing itself; calls the record loop **twice** through `0xb714c` (`0xd32ac` and `0xd32f8` — the second pass is taken as the updated-database pass, which is inferred, not proven from strings) with the trace tag string `"iPod_Control\iTunes\"` at image offset `0x170b74`; treats `-0x2b` as "not present"; then counts visible tracks, builds the runtime pointer array (S19), and finishes with `0x31c9c`, `0xa38b0`. | `e92d4ff0` `e1a04000` `e5900a70` at `0xd31b4`; the two parse calls are `ebff8fa6` at `0xd32ac` and `ebff8f93` at `0xd32f8` | iPodFirm's "activate" for the data side. The side index must be built at the end of this function (after S19) so it exists before any screen can read it. | **verified**. The two calls to `0xb714c` and the `-0x2b` test are literal. |
| S19 | `0xd33b8`–`0xd3414` | `0x100d33b8`–`0x100d3414` | **runtime side-index build (the idiom to copy)** | `str r6,[r4,#0xa80]` (count), `lsl r0,r6,#2`, `bl 0x9b8e0` (allocate `count*4` bytes), `str r0,[r4,#0xa7c]`, NULL-checked; then walk the track list with `0x6d558` / `0x70e40`, test `[track+0xe4] bit 7` and `[track+0xe5] & 0x7f`, and `streq r0,[r2,r1,lsl #2]` → **a flat runtime array of track pointers, indexed by a dense sequence number, built after import**. | `0xd33b8`: `e5846a80` `e1a00106` `ebff2146` `e5840a7c`; loop body `0xd33e0`: `e5d010e4` `e1b01c81`; store `0xd3400`: `07820101` | This is iPodFirm's "index build" site, and it is already the native mechanism: the album-artist side index should be a second array built in this window, keyed by the same dense index or by record pointer. | **verified**. Every word quoted is from the stock image. |
| S20 | `0xd34a8` | `0x100d34a8` | "load the database now" handler | `r0 = [r4+0x1c]`; if non-NULL `bl 0xd31b4`; then `0xb9e44`, `0x9e644`, `0x9f0d0`; at `0xd34d8` `add r0,r4,#64,#26` (= `mgr+0x1000`) then `strb 1,[r0,#0x8a1]` (loaded flag), `strb 0,[r0,#0x8a2]`; complete the request via `0x4aa98`/`0x6c298`/`0x984f4`. Reached only by the tail branch at `0x43090`. | `e92d4010` `e1a04000` `e594001c` `e3500000` `1bffff3d` | iPodFirm's "activate". Any cached side index must be (re)built here because this handler can run after a teardown. | **verified**. |
| S21 | `0x43048` | `0x10043048` | lazy-load guard | `add r0,r0,#64,#26` (= `+0x1000`); `ldrb r1,[r0,#0x8a1]`; `popne {r4,pc}` — already loaded. Otherwise a virtual call through `[sub+0x820]` slot `0x90`; the landing block at `0x43078` does `mov r0,#1; bl 0x99afc; mov r0,r4; pop; b 0xd34a8`. This is the only in-image path to S20. | `e92d4010` `e1a04000` `e280d440` `e5d018a1` | The gate that makes re-import possible. Clearing `mgr+0x1000+0x8a1` (S23) is what forces a full re-parse. | **verified**. |
| S22 | `0x8d8e4` | `0x1008d8e4` | database-manager construction | `bl 0x9b8e8` for a 0xab8-byte manager (`ldr r1,[pc,#0xbc]` = `0xab8`), `bl 0x6551c` to obtain the DB object → `mgr+0xa70`, stores the manager through its `r1` out-param, and — only on the success path — `bl 0xd31b4` at `0x8d9a4`. Single caller `0xca3b0` inside the request handler at `0xca39c`, which stores the volume argument at `+0x18`, takes the new manager at `+0x1c` and passes it to `0xcb54c`; itself called from the media init at `0xf33a0`. | `e92d40f8` `e1a05000` `eb00f7fb` | Where the manager is born, and proof the first parse runs inside construction. If the side index hangs off the manager rather than the DB, it must be initialised here and freed in S23. | **verified** for the words, the 0xab8 size literal, and the call chain. |
| S23 | `0xd3d7c` | `0x100d3d7c` | **reset / teardown (the "reset" and "clear" sites)** | `add r5,r4,#64,#26` (`r5 = r4+0x1000`); `strb 0,[r5,#0x8a1]` (clear loaded flag); virtual dispatch through `[r5+0x820]` slot `0x8c`; `strb 0,[r5,#0x8a3]`; `0x6b724`, `0x3ca5c`, `0x66ff0`; if `[r4+0x1c]` non-NULL → `bl 0xd3c34` (the release path); `0x6b9a0`; `b 0x670c8`. | `e92d4038` `e1a04000` `e2845d40` `e5c508a1` | Free the side index here and let S21 rebuild it. This single function is iPodFirm's reset **and** clear: it clears the loaded flag (so the next access re-parses) and releases the old database. | **verified** for the words and the flag clear; **inferred** that `0xd3c34` is the DB release (it is guarded by the same object pointer and only reached from here). |
| S24 | `0xca368` | `0x100ca368` | "browse state changed" notifier | `(obj, v)`: `r2=[obj]`; if `[r2+0xb38] != v` then `[r2+0xb38] = v` and `bl 0x9e61c` (13 callers, all in `0xc9xxx`–`0xcd6xx`, the browse/DB-notification module). | `e92d4008` `e5902000` `e5d23b38` | If the feature is user-toggleable, this is the existing "invalidate browse caches" broadcast to hook instead of inventing one. | **verified** words; **inferred** that `0x9e61c` invalidates browse caches. |
| S25 | `0xd9a60` / `0xd9a50` | `0x100d9a60` / `0x100d9a50` | general allocator / release | See the allocator answer below. 502 and 84 callers. | `e92d4010` `e3a01002` `ebffff52` / `e3500000` `13a01002` | Use these for the side index only if a panic on exhaustion is acceptable; prefer S26. | **verified**. |
| S26 | `0x9b8e0` / `0x9b8e8` / `0x9b8f0` / `0x9b6fc` | `0x1009b8e0` … | the DB module's own allocator family | Each is `mov r1,#4` + a branch into the core: `0x9b8e0 → 0xd97b8` (plain, 16 callers, returns NULL on failure), `0x9b8e8 → 0xd9598` (21 callers), `0x9b8f0 → 0xd9794` (allocate-and-clear, 1 caller), `0x9b6fc → 0xd915c` (the release the importer itself uses at `0xb7430`/`0xb743c`). | `e3a01004` `ea00f7b3` / `e3a01004` `ea00f729` / `e3a01004` `ea00f695` | **Recommended allocation pair for the side index**: `0x9b8e0` to allocate, `0x9b6fc` to release — this is exactly what the parse driver uses for its own track-pointer array (S19) and what the importer uses to free its own 0x40090-byte TrackData object. | **verified** for the wrappers, targets and call sites; **inferred** that `0x9b6fc` is the correct partner for `0x9b8e0` (both use space tag 4, and `0x9b6fc` is the release actually applied to `0x9b8e8` allocations). |

Site count: **26 rows**, of which 16 are real hook/patch points (S1, S2 alt, S3, S6, S7, S9, S10, S12, S13,
S14, S17, S18, S19, S20, S21, S23) and 10 are verified reference sites that a patch must match but not modify
(S4, S5, S8, S11, S15, S16, S22, S24, S25, S26). Every quoted instruction word was read from the stock image,
so all 26 are **verified at the byte level**; the confidence column marks where the *role* is inferred.
**Amended 2026-12-03:** [the list-screen findings](apple-list-screens.md#album-artists-sites) add five sites for the
Artists level, A1 to A5, of which A1, A2, A3 and A5 are hook points and A4 is a data write. S9 and S10 are not on
the Artists row path, and S16 stays a reference site for the albums level, so Album Artists counts 26 rows here
plus those five.
**Amended again 2026-12-03:** [ticket 0036](../../issues/initial-research/0036-album-artists-as-an-extension.md)
built the feature on S2 and S18's first instruction, plus five sites outside this map: the resource lookup's exit
`0x755d8`, A2 `0x6e60c`, the count read `0x71598`, A5's bounds check `0xc55b0`, and `0x4e0c8` in the browse keep
test `0x4e028`, which is the filter that picks a chosen artist's albums. S1, S6, S7, S9 to S14, S17 and S19 to S23
were not needed.

## The browse filter descriptor (shared by S12 and S13)

Read directly out of S12 and S13, which agree field for field:

| descriptor offset | field | filled by | compared by | mask bit S12 tests |
|---|---|---|---|---|
| `+0x00` | mask word | S13 `0xe1c4c` | `ldr r0,[r8]` at `0x47434` | — |
| `+0x08` | sort title (UTF-16 buffer) | `0x78a20` | `0x91fc0` | `#1` |
| `+0x408` | **artist** | `0x785f0` | `0x91fc0` | `#4` |
| `+0x608` | album | `0x785a4` | `0x91fc0` | `#8` |
| `+0x808` | later field | `0x78840` | — | — |
| `+0x1040` | **composer** | `0x786d4` | `0x91fc0` | `#128,#18` = `0x200000` |
| `+0x1254` | later field | `0x7888c` | — | — |

This table is the whole answer to "how would a third name-browse field be added": one mask bit, one 0x200-byte
slot, one fill call, one compare branch. Composers is already that, and it reuses the artist string pool
(`db+0xdc`), which is why adding Album Artists does not require a new pool if the album-artist text is
materialised into a *new* pool reached through a new accessor.

## Allocator answer

The heap is a single free-list heap with a "space tag" argument, wrapped in thin per-space entry points.

Verified chain:

```
0xd9a60  allocate-general   push {r4,lr}; mov r1,#2; bl 0xd97b8; movs r4,r0;
                             ldreq r1,[pc,#0xc]  ; -> 0x32d9e0 "nil"
                             moveq r0,#4; bleq 0xd91fc   ; fatal assert path
                             mov r0,r4; pop {r4,pc}                 502 callers
0xd97b8 -> 0xd95b8   core allocate/realloc: r0 = byte size, r1 = flags, r2 = space tag,
                     r3 = old block (realloc) or 0 (pure allocate).
                     Zeroes the block when the saved space tag != 1 (loop at 0xd971c).
0xd9598 -> 0xd95b8   (size, space) variant used by 0x9b8e8
0xd9794 -> 0xd95b8   allocate-and-clear variant used by 0x9b8f0
0xd9a50  release-general     cmp r0,#0; movne r1,#2; bne 0xd915c; mov pc,lr   84 callers
0xd915c  release-core        cmp r0,#0; moveq pc,lr; sub r4,r0,#4; lock 0xd8660;
                             decrement the used-bytes counter; 0xd83d4; unlock 0xd86b4
0x9b8e0 / 0x9b8e8 / 0x9b8f0 / 0x9b6fc   the database module's family,
                             space tag 4 (each entry is literally `mov r1,#4` plus a branch)
```

So:

- **Allocate: `0x9b8e0`** (runtime `0x1009b8e0`), `r0` = byte count, returns `r0` = pointer or **NULL**.
  This is what `0xd33c0` uses to allocate the post-import track-pointer array, so it is the proven way to get a
  runtime-sized structure in the same heap the database lives in.
- **Release: `0x9b6fc`** (runtime `0x1009b6fc`), `r0` = pointer.
- `0xd9a60` / `0xd9a50` are the firmware-wide pair (space tag 2). `0xd9a60` calls the fatal path `0xd91fc` with
  the `"nil"` assertion string (image offset `0x32d9e0`) when the heap is exhausted, which is why its 502
  callers do not check the result; a patch that wants graceful degradation should not use it.
- `0x9b8f0` allocates zeroed memory — useful for a side index that must start empty.
- No `calloc`/`realloc` public entry exists beyond `0xd95b8`'s old-block argument; there is no separate
  grow-in-place API. Size the side index once, at import (as `0xd33b8` does).

Note `0xd95b8`'s zero-on-allocate behaviour: blocks requested with a space tag other than 1 are cleared before
being returned. That is Apple behaviour to rely on, not to depend on silently — the patch should still treat
the buffer as needing explicit initialisation.

## Import lifecycle answer

**The database is parsed on demand from a mount/init request handler, not at image boot, and it is torn down and
re-parsed when the volume goes away.** It is not re-imported periodically: while the database is loaded, the
loaded flag makes the path idempotent.

Verified chain, one caller deep at each step:

```
0xf3340…0xf33a0  media init block  →  bl 0xca39c
0xca39c          request handler: [r4+0x1c] = r1 (the volume/db object)
                 → bl 0x8d8e4 ; bl 0x4aa98 ; bl 0x6c298 ; bl 0x984f4 ; bl 0xf4580 ; b 0x2f8e4
0x8d8e4          manager construct: 0x9b8e8(0xab8) ; 0x6551c → mgr+0xa70
                 → bl 0xd31b4                      ; 0x8d9a4
0xd31b4          parse driver: bl 0xb714c  (twice; second pass inferred to be the updated DB)
                 → count visible → 0x9b8e0 → build track pointer array (S19)
0x43048          if (manager+0x1000+0x8a1 != 0) return; else … ; b 0xd34a8
0xd34a8          if ([r4+0x1c]) bl 0xd31b4 ; … ; strb 1,[+0x8a1] ; strb 0,[+0x8a2]
0xd3d7c          strb 0,[manager+0x1000+0x8a1] ; vtbl[0x8c] ; … ; bl 0xd3c34 (release)
```

Consequences for the design:

- The side index is **built once per mount** inside/after S19 and is *not* rebuilt per screen entry. A rebuild
  costs one full pass over the track list (the same pass `0xd33b8`–`0xd3414` already does), plus the parse
  itself if the loaded flag was cleared.
- There is no partial-reload path. A changed database means S23 → S21 → S18: full teardown, full re-parse. So
  the album-artist side index needs no incremental update logic, only correct construction in S19's window and
  correct release in S23.
- `0xb714c` has exactly two callers, both inside `0xd31b4` (`0xd32ac`, `0xd32f8`). There is no second importer
  and no writer path that re-enters the element loop, so a single capture hook at S1 covers every import.

## Not established (do not treat these as solved)

1. **The Artists browse list construction itself.** The browse module is localised — `0xa6f00`–`0xaa600`, with
   the accessor table at `0x784fc`–`0x785a0` and the descriptor fill/match/apply trio at S12/S13/S14 — and the
   *album* row-grouping helpers are verified (S16). The **artist twin of S16 was not found**: `0x785f0` (artist
   text) has only two callers (`0x47458` inside S12, `0xe1c80` inside S13). Either the Artists level groups by
   the derived key at `record+0x2c` through a path that does not use the accessor, or it consumes a
   precomputed order and never compares artist strings at runtime. This must be settled before claiming a
   filter-site count.
   **Answered 2026-12-03** by [the list-screen findings](apple-list-screens.md#album-artists-sites): the second.
   The Artists level reads a sorted table of distinct artist string indices at `db+0xa8c`, built once by
   `0x4a1d0(db, 4)` from each track's `+0x28`, and its rows are answered by `0x6e60c`. Those findings add five
   sites, A1 to A5, and reconcile S9, S10, S12, S13 and S16 with them.
2. **Screen entry ("Music > Artists").** `0x1b3644` is the ASCII string `Composers` in the UI string blob, not
   code. Strings are not referenced by address literal (a full-image scan for literals in `0x1b3000`–`0x1b6000`
   returns 6 unrelated hits), and `BMap`/`View`/`TCmd` are absent, so the string→menu→screen mechanism is still
   unknown. That trace has not been done, and it is genuinely the other half of this answer.
   **Corrected 2026-12-02:** `BMap`, `View`, `TCmd`, `Menu` and `Str ` are present as resource types, stored
   byte-reversed, which this search missed. Music → Artists is item 2 of `Menu` resource `0x25ee`, whose action is
   `TCmd` function `0x83a`. That bytecode calls member `0xfc` of the browse object, whose native is `0xe0498`.
   **Corrected 2026-12-03:** an earlier version gave `0xc68a0` here, from a wrong index rule; see
   [the menu-item findings](menu-item-extension-code.md#the-index-rule-v). `0xe0498` only sets the list's row count
   from the artist count, so the list is built elsewhere, probably along the on-select chain from `0x83c`. Not yet
   followed. **Answered 2026-12-03** by [the list-screen findings](apple-list-screens.md): `0x83c` is the on-enter
   handler, and the rows come from the browse object's answers, as in item 1.
3. **Letter / A–Z index hook.** `0x91fc0` compares only the first code unit and is used by S16 with a
   "distinct first letter" flag at `browser+0x233`; the A–Z scroller entry point itself was not identified.
4. **Collation details.** `0x92e58(text, units, 0x1d)` and `0x32ca0` (used by S8's article stripping) were not
   decoded. If album artists must sort like artists, they must go through the same pair.
5. **Pool `db+0x108` initialisation.** It is used by S8 but is not in the importer's setup block (S4), so the
   pool array is initialised somewhere else (probably a loop over the `0x2c` stride in the DB constructor) that
   was not located. Relevant because reusing that pattern for album artists needs the same initialisation.
6. **`0x80ff8000`** from the ticket's notes was not reproduced by anything in this pass; nothing references it.
