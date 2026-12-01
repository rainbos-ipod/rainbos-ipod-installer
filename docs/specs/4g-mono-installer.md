# First-target spec: Rainbow iPod Installer on the iPod 4G mono

Assembled 2026-11-27 from the decisions on
[the map](../../issues/0001-map-patched-stock-ipod-firmware-beyond-the-classic.md). This is the initial spec the
map's destination asked for. It is deliberately not complete: what it does not answer is listed at the end, and
naming those gaps honestly is part of the deliverable.

Everything here is decided unless it is in that list. The reasoning behind each part lives in
[Installer architecture](../architecture-installer.md) and in the tickets that closed; this file is what someone
builds from.

## What is being built

A macOS application that takes Apple's firmware for one iPod model, applies a selected set of features to it on
the Mac, and writes the result to that player's firmware area. It builds a complete image before it touches the
player and it never edits the player in place, so there is no half-patched state and an update means rebuilding
and writing again.

First and only target for v1: **iPod 4th-generation mono**, **RetailOS 3.1.1**, `BuildID 0x03118000`, the last
build Apple released for it. That build reached different disk capacities through different updater files while
carrying identical firmware, so there is one build to support rather than several. See
[build identity](../research/retailos-build-identity.md).

The features themselves are the work of [the RainbOS 4G repository](../../../rainbos-4g), and what they are is
still open in [Direction for the iPod 4G firmware effort](../../issues/0029-direction-for-the-ipod-4g-firmware-effort.md).
This spec describes the installer that carries them, and it does not depend on which features arrive.

**Written in Rust with a Tauri interface**, in the shape of the Reprise installer, whose workflow was copied and
whose code was not. The injector is a crate inside the application, and the development loop is a mock device
behind the one seam that faces hardware, so the entire application can be built and tested with no player
attached. Decided in [ticket 0020](../../issues/0020-name-the-4g-patch-set-and-fix-the-repo-layout.md).

## What identifies the player

The application asks the player, which answers in disk mode. A plain file on its data volume states the family
number, model number, board name and build, and the firmware area's own directory repeats a version field,
`0x500b` on 3.1.1. One ordinary file read plus one sector read decides which model entry applies. No chip-family
taxonomy sits in front of that: the 4G mono's single build carries drivers for two PortalPlayer chips, so chip
family predicts nothing useful here.

The **model entry** ships inside the application and covers exactly one supported build. It carries what is
needed to recognise the player, where its firmware area is, how far an image may grow, and the numbers a
feature author needs. It carries no feature addresses, no chip family, and no assumption about which build the
player is currently running, because the installer replaces that build wholesale rather than modifying it in
place. Rule from [ticket 0012](../../issues/0012-target-profile-what-identifies-a-model-and-its-firmware.md).

Feature addresses belong to features, and a feature targets exactly one model. A second model gets its own
feature definitions under the same names, not a generalised feature. The only thing shared between models is the
injector.

Two numbers the model entry needs are **not measured yet**: the memory allowance a feature may claim at run
time, and the screen geometry. The growth ceiling is measured, at image offset `0x390000`, which is about
228 KiB over a stock image and about 180 KiB on the development device, and there is no length check at run
time; the limit is Apple's own addressed data. See
[the size ceiling](../research/osos-size-ceiling.md).

## What the person provides

The firmware for the supported build, as a file they chose. Either the plain firmware binary or an Apple restore
image with that binary inside it, which the application opens itself. Anything else is refused with an
explanation. The content hash is checked before anything else happens, and a hash that is not the supported build
is a refusal, not a warning.

The application never fetches firmware. Apple stopped serving these images years ago and what circulates is
third-party, which is a reason to stay out of distribution as well as a reason never to commit an image anywhere.

The patch definitions come from the firmware repository, each carrying its own name and description, and reach
the application as files it reads. By default a released patch set; a locally chosen directory overrides that for
development. Rule from [ticket 0018](../../issues/0018-bundle-format-and-trust-what-a-package-carries-when-the-image-is.md).

## What the person sees

With nothing attached, the application explains itself: which players it supports, which firmware build, and
where the patches come from.

On attach, one of: a player we do not recognise, which is named as what it reported and paired with the model we
do support, plus an offer to save what was found; no firmware partition where the entry expects one, same
treatment; a Rockbox boot loader present, which is consent rather than refusal, saying that installing removes
it and how to put it back; or recognised.

Then the firmware file, then a choice of which features to install, with anything ruled out by a dependency or
conflict greyed out and the reason beside it. Then one confirmation screen listing the selected features by name
and nothing else: no addresses, no function names, no byte dumps, alongside the restore promise in plain words.
Afterwards a write report naming the features and the patch set used.

Elevated access is requested where it is used: read access when a supported player is recognised, before any
backup; write access at the confirmation. Two prompts, and never a standing grant.

## The write

1. Read the player's whole firmware area into a file on the Mac. That read is also the backup.
2. Build the intended image on the Mac: the supplied stock binary, patched with the selected features, lengths
   and byte sums recomputed.
3. Confirm, as above.
4. Write an intent record on the Mac, so an interrupted write is recognisable at the next launch.
5. Write the differing ranges, with the single directory sector last so the change commits in one step.
6. Reread and compare. Clear the intent record. Remount the data volume, report complete, offer an eject.

Only the image area is expected to differ, about 4.6 MiB of a 39.2 MiB area. A write is cancellable before it
starts and between ranges, not during the commit, and the screen says so before it begins.

The ordering and the `aupd` finding come from
[write and recovery](../research/write-and-recovery-path.md), which also establishes that the vendor updater
image does not have to be touched.

## The seam

The injector moves bytes and nothing else. It receives the finished intended image, diffs it against what it
read, writes the differing ranges, and reads back to confirm. It performs no patching, which is what makes the
exact bytes about to land a single artifact the layer above can inspect before consent. It is linked into the
application, and the application selects which injector to call; that is where a second model's injector would
plug in.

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

v1 does not write its own backup back to a player. A player that will not boot is restored with iTunes or Finder,
which erases the disk and the music with it, and the confirmation screen says that before the first write rather
than after the first failure. Battery level is a warning in the application, not a check, because a Mac cannot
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
3. The confirmation screen lists the selected features by name, states that a player which will not boot is
   restored through iTunes or Finder and loses its music, and states that the tool cannot undo itself.
4. After consent, the write completes, the reread matches, and the application reports which features went in and
   which patch set was used.
5. The player boots, plays, and shows the installed features without a manual rebuild step beyond what the
   feature requires. For a feature that changes the library database, a sync rebuilds the library and the music
   survives.
6. Removing power mid-write leaves a player that will not boot, and restoring it through iTunes or Finder returns
   it to stock and working. This one is run on purpose, on a player we accept to restore, because the promise is
   worthless untested.
7. A second, previously untouched stock 3.1.1 player goes through the same flow with no developer involvement.
   This is the line between a tool and a script.

The first feature to put through line 5 and 7 is **Album Artists**, chosen as the viability proof because the
player's own database already carries album artist on every track and the firmware discards it, so the work is in
the firmware rather than in someone's library. See
[the database measurements](../research/album-artists-2004-database.md) and
[the hook-site map](../research/album-artists-hook-sites.md). Whether that stays the first feature is the
firmware effort's decision, and this installer works the same whatever it settles on.

## What this spec does not answer

Handed on, not glossed over.

- **What a feature costs in space, and where free space comes from.** Nothing can honestly show remaining
  capacity on a selection screen, and the fit check can only ever be a refusal at build time, until the firmware
  effort measures this. [Ticket 0029](../../issues/0029-direction-for-the-ipod-4g-firmware-effort.md).
- **Whether features stay patches or some of them want to be separately loaded payloads.** A decision for the
  same ticket, and it changes what a patch set contains.
- **How a downloaded patch set is verified before it is trusted, and where a release comes from.** Raised by the
  default being a download and deliberately unanswered.
- **Licence, and whether the repository goes public.** Deferred by the product owner until something has flashed
  a player once.
- **The memory allowance and screen geometry for the model entry.** Both measurable on hardware we have.
- **Whether the firmware area sits at the same place on other 4G mono capacities, and whether it is ever
  anywhere other than the first partition entry.** Development has been on one player.
- **The second model.** The mini 2G's seam cost is parked in
  [ticket 0019](../../issues/0019-mini-2g-as-the-second-profile-what-the-seam-actually-costs.md) and its read-only
  probe in [ticket 0028](../../issues/0028-probe-the-mini-2g-read-only-and-check-whether-it-shares-this-tr.md).
  The seam is designed for a second model and untested by one, and acceptance line 7 comes before any second
  model starts.
