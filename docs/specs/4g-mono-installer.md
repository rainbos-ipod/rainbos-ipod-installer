# First-target spec: Rainbow iPod Installer on the iPod 4G mono

Assembled 2026-11-27 from the decisions on
[the map](../../issues/initial-research/0001-map-patched-stock-ipod-firmware-beyond-the-classic.md). This is the initial spec the
map's destination asked for. It is deliberately not complete: what it does not answer is listed at the end, and
naming those gaps honestly is part of the deliverable.

Everything here is decided unless it is in that list. The reasoning behind each part lives in
[Installer architecture](../architecture-installer.md) and in the tickets that closed; this file is what someone
builds from.

## What is being built

A macOS application that takes Apple's firmware for one iPod model, applies a selected set of features to it on
the Mac, and writes the result to that player's firmware area. It builds a complete image before it touches the
player and never patches the player's copy, so there is no patching step that can stop half way and an update
means rebuilding and writing again. The write itself is not atomic: see [The write](#the-write). It also
writes a saved backup back to the player, which is how a player that will not boot is recovered.

First and only target for v1: **iPod 4th-generation mono**, **RetailOS 3.1.1**, `BuildID 0x03118000`, the last
build Apple released for it. That build reached different disk capacities through different updater files while
carrying identical firmware, so there is one build to support rather than several. See
[build identity](../research/retailos-build-identity.md).

What it installs is [RainbOS 4G](rainbos-4g-firmware.md), built in [its own repository](../../../rainbos-4g): a
thin **core**, flashed into the firmware image and always whole, holding every bug fix and the extension loader;
and **extensions**, files on the player's data volume that add features without a firmware write. This spec
describes the installer that carries both, and it does not depend on which features arrive.

**Written in Rust with a Tauri interface**, in the shape of the Reprise installer, whose workflow was copied and
whose code was not. The injector is a crate inside the application, and the development loop is a mock device
behind the one seam that faces hardware, so the entire application can be built and tested with no player
attached. Decided in [ticket 0020](../../issues/initial-research/0020-name-the-4g-patch-set-and-fix-the-repo-layout.md).

## What identifies the player

The application asks the player, which answers in disk mode. Identity rests on what is always present: the USB
identity the player enumerates with, and the firmware area's own directory, which carries a version field,
`0x500b` on 3.1.1. The plain `SysInfo` file on the data volume, which states the family number, model number,
board name and build, is read when it is there and is supporting evidence only, because a freshly restored or
rebuilt drive may not have it. No chip-family taxonomy sits in front of that: the 4G mono's single build carries
drivers for two PortalPlayer chips, so chip family predicts nothing useful here.

The **model entry** ships inside the application and covers exactly one supported build. It carries what is
needed to recognise the player, which firmware format its firmware area uses, where that area is, how far an
image may grow, and the numbers a feature author needs. It carries no feature addresses and no chip family. Rule
from [ticket 0012](../../issues/initial-research/0012-target-profile-what-identifies-a-model-and-its-firmware.md).

The player must already be running the supported build, judged by its `aupd` image being byte-identical to the
one in the supported stock binary, wherever its directory places it. `aupd` is the only thing that rewrites the boot flash, and what a different
`aupd` would do on the first boot after a write is untested. A player on an earlier build is refused and told to
update with Apple's tools first.

Feature addresses belong to features, and a feature targets exactly one model. A second model gets its own
feature definitions under the same names, not a generalised feature. What is shared between models is code that
knows no feature: the injector, and the firmware format where models lay out their firmware areas the same way.

Two numbers the model entry needs are **not measured yet**: the memory allowance a feature may claim at run
time, and the screen geometry. The growth ceiling is measured, at image offset `0x390000`, which is about
228 KiB over a stock image and about 180 KiB on the development device, and there is no length check at run
time; the limit is Apple's own addressed data. See
[the size ceiling](../research/osos-size-ceiling.md).

The disk is tighter than the address space. A stock image has 236 bytes between the end of `osos` and the start
of `aupd` (first given as 748, which counted `aupd`'s own 512-byte leading block as free; corrected 2026-12-03 in ticket 0032), so a core that grows `osos` by more than that means moving `aupd`; extensions load into the heap and
do not count. The likely direction is to put
`aupd` where the development player's Rockbox loader put it, directory offset `0x367800`, which boots and leaves
about 49 KiB (49,900 bytes over stock `osos`) of growth without entering the device-owned region after it. Whether that is needed depends on how
large the core grows, and [the firmware spec](rainbos-4g-firmware.md) keeps it deliberately thin.

## What the person provides

The firmware for the supported build, as a file they chose. Either the plain firmware binary or an Apple restore
image with that binary inside it, which the application opens itself. Anything else is refused with an
explanation. The content hash is checked before anything else happens, and a hash that is not the supported build
is a refusal, not a warning.

The application never fetches firmware. Apple stopped serving these images years ago and what circulates is
third-party, which is a reason to stay out of distribution as well as a reason never to commit an image anywhere.

The patch definitions come from the firmware repository, each carrying its own name and description, and reach
the application as files it reads. By default a released patch set; a locally chosen directory overrides that for
development. Rule from [ticket 0018](../../issues/initial-research/0018-bundle-format-and-trust-what-a-package-carries-when-the-image-is.md).

## What the person sees

With nothing attached, the application explains itself: which players it supports, which firmware build, and
where the patches come from.

On attach, one of: a player we do not recognise, which is named as what it reported and paired with the model we
do support, plus an offer to save what was found; no firmware partition where the entry expects one, same
treatment; a player on an earlier build, refused with the advice to update it with Apple's tools first; a
Rockbox boot loader present, which is consent rather than refusal, saying that installing removes it and how to
put it back; or recognised. A recognised player with a backup already on this Mac also offers to restore that
backup.

Then the firmware file, then a choice of which features to install. The core is shown as included, with its
fixes named in plain words, because fixes are not optional. Extensions are chosen individually, with anything
ruled out by a dependency, a declared conflict or an overlapping write greyed out and the reason beside it. Then
one confirmation screen listing the core's fixes and the selected features by name and nothing else: no
addresses, no function names, no byte dumps, alongside the restore promise in plain words. Afterwards a write
report naming what went in and the patch set used.

Adding, removing or updating an extension on a player whose core is already current is a file copy to its data
volume: no elevated access, no backup and no firmware write. The firmware write below happens only when the core
changes. Extensions a person wrote or got elsewhere are installed the same way, with their origin shown.

Elevated access is requested where it is used: read access when a supported player is recognised, before any
backup; write access at the confirmation. Two prompts, and never a standing grant. Restoring a backup asks for
write access at its own confirmation.

## The write

1. Read the player's whole firmware area into a file on the Mac. That read is also the backup.
2. Build the intended image on the Mac: the supplied stock binary, patched with the core, lengths and byte sums
   recomputed.
3. Confirm, as above.
4. Write an intent record on the Mac, so an interrupted write is recognisable at the next launch.
5. Write the differing ranges, image bodies first and the single directory sector last.
6. Reread and compare. Clear the intent record. Remount the data volume, report complete, offer an eject.

Only the image area is expected to differ, at most about 4.6 MiB of a 39.2 MiB area. A write is cancellable
before it starts, not once it has begun, and the screen says so before it begins.

**The write is not atomic.** The new `osos` is written over the old one at the same place, because there is no
free space of that size in the firmware area to stage it beside the old one. Once the first range lands, the
player will not boot until the write completes or a backup is written back. Writing the directory last does not
make the change atomic; it makes the directory's length and checksum describe the new body only once that body
is fully on disk. The recovery for an interrupted write is the installer's own restore, below.

The ordering comes from [write and recovery](../research/write-and-recovery-path.md). That research found
`aupd` can stay byte-identical when `osos` does not grow past the 236 bytes before it; moving it, which keeps
its bytes and changes only its directory offset, is described above and depends on the firmware's shape.

## The seam

The injector moves bytes and nothing else. It receives the finished intended image, diffs it against what it
read, writes the differing ranges, and reads back to confirm. It performs no patching, which is what makes the
exact bytes about to land a single artifact the layer above can inspect before consent. Restoring a backup is
the same operation with the backup as the intended image. It is linked into the application, and the
application selects which injector to call; that is where a second model's injector would plug in.

Between the patches and the injector sits the **firmware format**: the code that parses a firmware area's
directory, places images in it, recomputes lengths and checksums, and moves `aupd` when the layout requires it.
It knows the layout of a kind of firmware area and nothing about features or devices. The model entry names
which format a model uses. The 4G mono's format, a `!ATA` directory at `0x4200` with byte-sum checksums, is the
one the other PortalPlayer-era models share, which is why a second model of that era is expected to need a new
model entry and new features but no new format or injector code.

It refuses only its own integrity failures: a device it cannot read cleanly, a device it cannot open for
writing, and a backup that does not read back as written. Judgements about which model this is, and whether the
supplied file is the build we support, live above it, which is what keeps any list of models out of the injector.

Everything that does not need a player runs against a plain file holding a firmware area, including write
planning and rehearsing a complete write against a captured image.

## The safety promise

Backups go to `~/Library/Application Support/` under the application's name, keyed by a device identifier
generated on first contact rather than the serial number, and they are kept. A backup that does not read back as
written stops the write with no override; that rule is borrowed from the shipped 5.5G patcher, which treats an
untrustworthy backup as worse than none.

**v1 writes its own backup back.** A player whose write was interrupted, or that boots badly after a write, is
put into disk mode with its button combination (Menu+Select to reset, then Select+Play at the logo), which lives
in the boot flash rather than in the firmware area, and the installer writes the saved backup to it with the same
injector and the same reread check as any write. The intent record from an interrupted write points at the
matching backup. A restored backup must hash to what was recorded when it was taken, and the installer refuses to
write one that does not.

Apple's restore through iTunes or Finder is the last resort, not the plan. It erases the disk and the music, and
whether a current Mac can restore a 4G at all is unverified: the research expects it may need a period Mac or
legacy iTunes. The confirmation screen states both before the first write.

Battery level is a warning in the application, not a check, because a Mac cannot
read the charge of an iPod in disk mode. Disk capacity and drive type are not checked at all; the development
player runs an SD adapter in place of its microdrive and that changes nothing about a firmware write.

Nothing about a write can be overridden. Either the checks pass or the application does not write.

## Acceptance on real hardware

Each line is checkable by a person with the development player and no other equipment.

1. With the player attached in disk mode, the application names it as an iPod 4th-generation mono and reports the
   build it is running.
2. With a RetailOS 3.1.1 restore image chosen, the application accepts it and identifies the firmware inside
   without the person opening anything. With a file for a different model, or a non-firmware file, it refuses and
   the refusal says what it expected.
3. The confirmation screen lists the selected features by name, states that an interrupted write leaves a player
   that will not boot until the installer restores its backup, and states that Apple's restore, the last resort,
   loses the music.
4. After consent, the write completes, the reread matches, and the application reports which features went in and
   which patch set was used.
5. The player boots, plays, and shows the installed features without a manual rebuild step beyond what the
   feature requires. For a feature that changes the library database, a sync rebuilds the library and the music
   survives.
6. Removing power mid-write leaves a player that will not boot; putting it into disk mode and restoring the
   backup from the application returns it to its previous state, booting, with its music. This one is run on
   purpose, because the promise is worthless untested.
7. A second, previously untouched stock 3.1.1 player goes through the same flow with no developer involvement.
   This is the line between a tool and a script.

The first feature to put through line 5 and 7 is **Album Artists**, chosen as the viability proof because the
player's own database already carries album artist on every track and the firmware discards it, so the work is in
the firmware rather than in someone's library. See
[the database measurements](../research/album-artists-2004-database.md) and
[the hook-site map](../research/album-artists-hook-sites.md). It ships as an extension, milestone M3 in
[the firmware spec](rainbos-4g-firmware.md).

## What this spec does not answer

Handed on, not glossed over.

- **How much heap an extension may claim**, which decides whether the selection screen can show remaining room.
  Measured in [ticket 0033](../../issues/initial-research/0033-the-smallest-core-safe-boot-one-file-read-and-a-heap-report.md);
  until then, a core that does not fit is a refusal at build time.
- **The extension container.** Settled in
  [ticket 0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md). The core's patch file
  was settled in [ticket 0032](../../issues/initial-research/0032-installer-core-on-the-command-line-build-write-verify-restore.md)
  and is described in [the installer architecture](../architecture-installer.md): every write states what it
  expects to find as a hash of the stock bytes, and the builder refuses overlapping writes.
- **Where extensions live on the data volume, and how the installer tells which are installed.** Settled with the
  loader in [ticket 0035](../../issues/initial-research/0035-extension-loader-hooks-and-a-first-trivial-extension.md).
- **Whether every 4G mono shares the USB identity** `05ac:1203` that the development player reports in disk mode.
- **Whether a player with a missing or bad directory still answers in disk mode.** The restore promise depends
  on it, and acceptance line 6 is the test.
- **How a downloaded patch set is verified before it is trusted, and where a release comes from.** Raised by the
  default being a download and deliberately unanswered.
- **Licence, and whether the repository goes public.** Deferred by the product owner until something has flashed
  a player once.
- **The memory allowance and screen geometry for the model entry.** Both measurable on hardware we have.
- **Whether the firmware area sits at the same place on other 4G mono capacities, and whether it is ever
  anywhere other than the first partition entry.** Development has been on one player.
- **The second model.** The mini 2G's seam cost is parked in
  [ticket 0019](../../issues/initial-research/0019-mini-2g-as-the-second-profile-what-the-seam-actually-costs.md) and its read-only
  probe in [ticket 0028](../../issues/initial-research/0028-probe-the-mini-2g-read-only-and-check-whether-it-shares-this-tr.md).
  The seam is designed for a second model and untested by one, and acceptance line 7 comes before any second
  model starts.
