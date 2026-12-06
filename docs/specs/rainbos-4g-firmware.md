# Firmware spec: RainbOS 4G

Assembled 2026-12-02 from the grilling of
[ticket 0029](../../issues/initial-research/0029-direction-for-the-ipod-4g-firmware-effort.md). It is the firmware counterpart to
[the installer spec](4g-mono-installer.md), and like that one it lists at the end what it does not answer. The
work it describes is on [the RainbOS 4G map](../../issues/initial-research/0030-map-rainbos-4g-from-first-boot-to-first-feature.md),
and the code lives in [`rainbos-4g`](../../../rainbos-4g).

## What RainbOS is

Apple's last firmware for the iPod 4th-generation mono, RetailOS 3.1.1, improved rather than replaced. It keeps
Apple's interface, sync and playback, and adds three things: quality-of-life features, fixes for bugs in Apple's
firmware such as running out of memory on large libraries, and a way to extend the player without reflashing it.

It is for its author first and for other 4G mono owners after that, and anyone may write extensions for it.
Extensions others write are open: the player loads whatever is in its extensions folder, and people who make and
share their own do so at their own risk. If the project ever distributes a set of extensions, that set is its
own curation and nothing more.

RepriseOS, on the iPod Classic, is the model for the workflow: selectable features, extensions that install
without a reflash, writes that state what they expect to find. Its approaches are reimplemented where they are the
best way to do something, and its code is not copied. Neither RepriseOS nor iPodFirm is a base: their addresses
belong to other firmware, and nothing here is built on their code.

## Shape: a thin core and extensions

**The core** is flashed into the firmware image by the installer. It holds:

- every bug fix, always, because a fix is not a feature to opt out of;
- the extension loader and the hook framework;
- the safe-boot check, which skips every extension when a key combination is held at boot;
- any feature later judged core enough to belong there, decided case by case.

**Extensions** are files on the player's data volume. Every feature that can be an extension is one, including
the project's own, so that the project's features exercise the same interface anyone else uses, and so that
adding, removing or updating a feature is a file copy rather than a firmware write. Something goes into the core
instead only if it must run before the data volume is readable, or must work with no extensions present.

The reflash, with its backup and its risk, therefore happens only when the core changes.

Why this shape is possible, from [the run-time findings](../research/osos-runtime-capabilities.md): the firmware
has a path-based file layer and a read-whole-file routine to copy, one heap of about 26.8 MiB, nothing that
prevents running code from it, and a cache flush. Apple's code itself runs from RAM, so a loader can rewrite any
instruction after boot, which is what lets a file on disk hook the firmware. The roughly 228 KiB the image can
grow by therefore bounds the core only; extensions live in the heap.

## Changing Apple's code

- **Hooks by default.** A hook diverts one site into new code and leaves Apple's function otherwise intact.
- **In-place replacement for a fix whose cause is identified.** Replacing a function or a few instructions where
  they stand, as RepriseOS's audiobook fix replaces three instructions.
- **Larger rewrites when earned.** Replacing a subsystem, such as how memory is divided, is allowed when its
  value is clearly identified and it can be shown to be solid, and it is decided on measurements, not expected.
- **No dead-code removal effort.** The run-time findings found almost nothing removable: no duplicate chip
  drivers, and the large blocks are language tables and CJK fonts that are still reachable.

Every write, whether flashed or applied at run time, states what it expects to find at its address, and is
refused when that is not what is there. The builder refuses a selected set whose writes overlap. Both rules are
also in [the installer architecture](../architecture-installer.md).

A write to Apple's initialised data, such as a default value or the bytecode opcode table, goes to that data's
load image inside `osos`, at `0x32de04 + (address − 0x10390004)`, because start-up copies it to RAM from there;
see [the TCmd findings](../research/tcmd-bytecode.md#side-finding-initialised-data-is-a-copy-not-in-place).

## The extension interface

- **A versioned RainbOS API.** The services RainbOS provides to extensions, such as hooks, settings, menus, files
  and memory, are reached through a table with a version. Names in it are stable within a major version, and the
  loader refuses an extension built for a different major version.
- **Apple's functions, called directly.** RetailOS 3.1.1 will never change, so its addresses are permanent. A
  published symbol file names them, addresses and names only, never Apple's bytes, and an extension may call them.
  The only thing that can break an extension is RainbOS changing, which is what the API version governs.
- **Named hook sites.** Extensions attach to sites by name. Each site carries the instruction it expects, and the
  loader checks it before patching.
- **The folder.** Extensions are `.rbx` files in `RainbOS\ext\` on the data volume. The loader loads every one
  it finds there, in the order the directory lists them, and writes what it loaded or refused, and anything an
  extension logs, to `RainbOS\load.txt`, on battery only, as the heap report is written.
- **The file.** Built as ELF, then packed by `core/build_ext.py` into a container: a 48-byte header (magic
  `RBX1`, API major and minor, image and `.bss` sizes, the offset of `rainbos_init`, hook and relocation counts,
  the name), 36 bytes per hook (site name, address, the instruction expected there, handler offset), one word per
  relocation, then the image. The builder finds relocations by linking twice at different bases and refuses any
  word that moves other than as an address, and it compiles with long calls so that calls to Apple's fixed
  addresses need none. It reads each site's expected instruction from the stock binary and refuses one that
  depends on where it runs. The loader applies a handful of relocations rather than parsing ELF. A container holds
  one Apple instruction per hook, so containers are built locally and never committed or published.
- **When the loader runs.** At the database parse driver's hook, `0xd31b8`: the volume is mounted, it runs in the
  interface task, the only task where Apple's file layer works, and it comes before the menus are drawn, so hooks
  are in place before their sites first run. The safe-boot check is read there first, and when it is held the
  loader loads nothing.
- **Loading.** A container comes from a volume any computer can write, so the loader trusts none of it. It
  refuses one built for another API major or a newer minor; one whose header gives sizes out of bounds (more than
  64 hooks, an image or `.bss` over 1 MiB, more relocations than the image has words, an entry point outside the
  image); one shorter than its header says; one with a relocation or handler outside the image or two hooks at one
  site; and one where any hook's site does not hold the instruction it expects. A refused extension changes
  nothing. Otherwise the loader puts the image, its `.bss` and one trampoline per hook in a single heap block,
  relocates it, calls the extension's `rainbos_init` with the API table, and then points each site at its
  trampoline.
- **Two extensions on one site.** The first to load keeps the site. The loader refuses the second, logging that
  the site is taken and by which extension, rather than chaining hooks.
- **Patching code that is already running.** Each site is one aligned word, replaced by `b trampoline` in one
  store after the trampoline is complete, so a task reaching the site runs either Apple's instruction or the
  branch, and both run Apple's instruction. The trampoline saves the registers and flags, calls the handler with
  a pointer to them, restores them, runs the site's instruction and returns after the site. Extensions are not
  unloaded.
- **Cache maintenance.** The core writes code and sites through the window at `0x10000000`, and code runs from
  the alias at 0. Apple's flush at `0x6696c` sets the operation bit Rockbox uses to commit the cache, and Rockbox
  does not rely on that to drop a stale line, so after writing, the core commits and then discards the cache as
  Rockbox's `commit_discard_idcache` does on the PP502x: it marks every line's status valid at an unused address,
  with interrupts off. The ARM7TDMI has one bus, so the cache is unified and there is no separate instruction
  cache to invalidate. The emulator does not model the cache; the player proves it.
- **The first API, 1.0.** `rainbos_init` gets a table holding the version, `log`, `register_function` and
  `patch_word`; see [`sdk/rainbos.h`](../../../rainbos-4g/sdk/rainbos.h). `patch_word` replaces a word in Apple's
  image only if it holds what the caller expects, the run-time form of the rule that every write states what it
  expects. The symbol file is [`sdk/apple.ld`](../../../rainbos-4g/sdk/apple.ld), a linker script of names and
  addresses: Apple's file, directory, memory and script-engine functions, and the named hook sites, the first
  being `site_about_version`. Settled in
  [ticket 0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md).
- **Menu items run extension functions.** An extension gives a menu item behaviour in one way only: it registers
  a C function, the core assigns it a global ID from a block above Apple's last (`0x9e7`), and the item's action
  word names that ID. One core hook at the script engine's global lookup, `0x94b7c`, builds a function object for
  a registered ID each time it is looked up, with `0x12e894`, the constructor Apple's lookup uses for its own
  native functions, so Apple's own path calls the function with the event as its argument and releases the object
  as it releases its own: over 400 selections in the emulator every object went back to the engine's pool. A
  function's return value only tells the engine whether the call failed, and a menu action ignores the difference.
  From there the function can call Apple's script functions by ID, which is how it opens Apple's screens. An extension function can stand anywhere Apple accepts a function, not only as a menu action.
  Extensions add functions, not classes: bytecode can't call members on an extension's objects. Chosen in
  [ticket 0044](../../issues/initial-research/0044-how-a-menu-item-runs-extension-code.md) over five alternatives, measured in
  [the menu-item findings](../research/menu-item-extension-code.md).
- **Extension lists.** An extension shows a list through Apple's list screen `0x2610`, Artists', with its own
  title, rows and choose callback, from inside one of its extension functions. The core hooks two lookup methods
  of the browse object, `0x3300`, and answers the screen's title and row text from the extension while its list is
  open; otherwise it passes them to Apple. A list opened from a list goes over it on another of Apple's browse
  screens, and Menu brings the first back with its rows and highlight, as
  [ticket 0053](../../issues/initial-research/0053-a-list-opened-from-a-list.md) found and built in the core
  ([the nested-list findings](../research/nested-lists.md)). Album Artists does not need it: it shows Apple's own Artists list over a table of its own, through hooks
  of its own, as [ticket 0036](../../issues/initial-research/0036-album-artists-as-an-extension.md) describes.
  Chosen in
  [ticket 0045](../../issues/initial-research/0045-apple-s-list-screens-how-rows-are-filled-and-how-an-extension-supplies-a-list.md),
  measured in [the list-screen findings](../research/apple-list-screens.md).
- **Safe boot.** Holding a key combination at boot skips every extension. It is a requirement before any
  extension ships, and the combination must not collide with the reset or disk-mode combinations.
  The combination is Menu+Play, pressed a split second before the Apple logo shows and held until the menu
  appears; pressed later, the player misses it. The user docs must give that timing.

## Building

- **Toolchain.** Apple's clang, targeting ARM7TDMI in ARM mode only. The firmware contains no Thumb and never
  switches state, so code it calls must be ARM. A check after linking refuses instructions this core cannot run,
  `MOVW` and `MOVT` among them, which clang emits when the CPU is not pinned. The groundwork is the
  [ARMv4T spike](../../../rainbos-4g/tools/armv4t-spike/).
- **The core** is linked at a fixed address inside the image, below Apple's statics at `0x390000`. If it grows
  `osos` by more than the 236 bytes a stock image leaves before `aupd`, `aupd` moves, as the installer spec
  describes.
- **Reproducible.** The same stock binary and the same sources produce the same image, byte for byte. Nobody can
  download a RainbOS image, because it contains Apple's firmware, so reproducing it is the only way anyone can
  trust what was built.

## Developing without risking the player

An emulator is the everyday loop, and the player is the final word. The project writes its own, `rainbow-emu`, in
Rust on macOS, with [clicky](https://github.com/daniel5151/clicky) as the reference for how the PP5020 and its
devices behave: its device models are the knowledge a new emulator would otherwise have to rediscover. As
published, clicky's simulated boot loader leaves out the `'IsyS'` tag that 3.1.1 checks for, so 3.1.1 reboots;
a local copy with the tag added boots it, and serves as the reference. Ours differs in three ways: it covers the 4G mono
only; it runs on one thread with cycle-counted scheduling, so the same inputs give the same run every time; and it
is built for testing, with headless runs, scripted input, screenshots, a GDB stub and memory probes. While it is
being ported, clicky's device-access traces are the check, and the player is the check after that.

It does not model audio output, USB, FireWire or the CPU caches. Cache maintenance, which matters to the extension
loader, is therefore proved only on the player. The emulator lives outside both repositories and nothing built
on it is redistributed. A generator for disk images holding music databases of any size lives in `rainbos-4g`,
because measuring memory per track needs it whether or not the emulator works.

## What counts as done

- **A core change** works in the emulator and on the player.
- **An extension** works in the emulator and on the player.
- **Any build** is reproducible.

## Memory and library size

The firmware counts tracks in a word on the import path, and bounds a single database record at 256 KiB rather
than the library at 65,536 tracks, so the practical limit is the heap. The music read-ahead cache takes all of it
but about 2 MiB ([where the heap goes](../research/heap-at-run-time.md)). The plan is to size that cache by disk type, as
RepriseOS does on the Classic in [pull request 101](https://github.com/RepriseOS/repriseos/pull/101), with Apple's
request kept on a hard disk, where the cache lets the drive spin down. The core tells the two apart, but with an 8 MiB
cache on flash two large AAC files restarted the development player, so every disk keeps Apple's request until
[ticket 0057](../../issues/initial-research/0057-why-the-player-restarts-on-some-tracks-with-a-smaller-read-ahead-cache.md) finds why
([ticket 0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md)). The Now
Playing list of the whole library, about 74 bytes a track, is the next limit, on hard disks above all
([ticket 0056](../../issues/initial-research/0056-where-the-now-playing-list-s-bytes-go.md)). The audiobook bug fixed in [pull request 62](https://github.com/RepriseOS/repriseos/pull/62) is not in
3.1.1, which never reads edit lists; audiobook length here is bounded instead by a media header limited to 32-bit
durations, about 27 hours at 44.1 kHz, and chapter lists stop at 127. See
[the audiobook findings](../research/mp4-audiobook-length.md).

## Milestones

| | Milestone | Proves | Ticket |
|---|---|---|---|
| M0 | Stock 3.1.1 runs in our emulator as the development player, scriptably | The everyday loop exists | [0039](../../issues/initial-research/0039-emulator-e0-cpu-memory-map-and-simulated-boot-to-apple-s-logo.md), [0040](../../issues/initial-research/0040-emulator-e1-disk-lcd-click-wheel-to-the-main-menu-as-the-development-player.md), [0041](../../issues/initial-research/0041-emulator-e2-headless-runs-scripted-input-screenshots-gdb-and-probes.md) |
| — | Disk images with music databases of any size | Memory can be measured per track | [0042](../../issues/initial-research/0042-test-library-generator-fat32-disk-images-with-a-music-database-of-any-size.md) |
| — | The installer's image building and writing work from the command line | A build reaches a player and comes back off it | [0032](../../issues/initial-research/0032-installer-core-on-the-command-line-build-write-verify-restore.md) |
| M1 | The smallest core: safe-boot check, one file read, a heap report | The build, the write and the recovery, end to end, and the first measurements | [0033](../../issues/initial-research/0033-the-smallest-core-safe-boot-one-file-read-and-a-heap-report.md) |
| M2 | The extension loader, hooks, and one trivial extension | That a file on disk can change what the player does | [0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md) |
| M3 | Album Artists as an extension, and the first memory fix in the core | The first feature, and the first fix | [0036](../../issues/initial-research/0036-album-artists-as-an-extension.md), [0037](../../issues/initial-research/0037-the-first-memory-fix-chosen-from-the-heap-report.md) |

Album Artists stays the first feature a person sees, for the reason it was chosen: the player's database already
carries album artist on every track and the firmware discards it.

## What this spec does not answer

- **Whether the cache maintenance is enough on the player.** The loader commits and discards the cache after
  writing code, and works in the emulator, which has no cache. The player run of
  [ticket 0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md) proves it.
- **How much heap is free, and what fills it.** Measured in the emulator by
  [ticket 0033](../../issues/initial-research/0033-the-smallest-core-safe-boot-one-file-read-and-a-heap-report.md), in
  [where the heap goes](../research/heap-at-run-time.md): the music read-ahead cache takes all but about 2 MiB after
  the import. The development player's numbers are still to come.
- **Licence.** Deferred until something has flashed a player.
- **Whether a boot choice between Apple's firmware, RainbOS and Rockbox belongs anywhere.** Carried forward from
  the first map and still unclaimed.
