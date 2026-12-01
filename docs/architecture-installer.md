# Installer architecture

Decided with the product owner on 2026-11-27 across the grilling of
[ticket 0012](../issues/0012-target-profile-what-identifies-a-model-and-its-firmware.md) (target profile) and
[ticket 0016](../issues/0016-backup-refusal-and-restore-promise-for-a-disk-mode-device.md) (backup, refusal and
restore). This is the shape the injector contract, the shell workflow and the bundle format all have to fit.
Vocabulary is in [the glossary](../GLOSSARY.md).

## Stack, repositories and layout

Ruled with the product owner on 2026-11-27 in
[ticket 0020](../issues/0020-name-the-4g-patch-set-and-fix-the-repo-layout.md).

The application and the repository are both **Rainbow iPod Installer**. The patched firmware for the first
target is **RainbOS 4G**, which is the naming basis for later models rather than a name that has to be retired
when a second model arrives.

The stack is **Rust with a Tauri interface**, in the shape of the Reprise installer, whose structure we match
deliberately so a future comparison or merge is directory-to-directory rather than a rewrite. The reason is the
development loop it comes with: one `Backend.invoke(command, args)` seam in front of the device, with a mock
backend and a scenario file standing in for attached players and their failure states, which is how a screen
gets built and tested with no hardware on the desk. Our own rule, that nothing which lacks a player may require
one, is the same requirement in other words. We write our own code, since these are different models, and the
Reprise installer stays GPL-3 prior art that nothing here is copied from.

**Firmware work has its own repository now**, `rainbos-4g` beside this one, created empty apart from the ARMv4T
spike. Firmware build work, patch tooling and analysis scripts go there; the installer, the decision map, the
glossary and the measurements from the device stay here. Neither repository ever holds Apple firmware, a dump of
a player, or an image built from one, which is why dumps and stock images live in `~/ipod-research/`.

Layout is in [the README](../README.md). The parts that matter to the architecture: the injector is a Rust crate
inside `src-tauri/`, model entries are data files compiled in, and patch definitions are owned by
[`rainbos-4g`](../../rainbos-4g), where the firmware work happens, and reach this application as files it reads
rather than data baked into the binary. This repository holds no separate catalogue of features, so nothing here
can disagree with what ships. [Ticket 0018](../issues/0018-bundle-format-and-trust-what-a-package-carries-when-the-image-is.md)
settled that, and left two things open on purpose: how a downloaded patch set is verified, and where a release
comes from.

Licence is undecided on purpose, and the repository stays private until something has flashed a player once.

## The one decision everything else follows from

The installer never edits what is on the player. It builds a complete patched firmware image on the Mac and
writes that over the player's firmware area.

That came from the product owner's observation that flashing the whole thing makes the previous contents
irrelevant. It is what removed three problems at once: no need to verify the layout of whatever the player
holds, no wrong-build refusal, and no in-place surgery on a 21-year-old device while growing an image and
repairing its pointers.

Consequences worth stating out loud:

- There is no "wrong build" refusal, and there is no build check on the device. We replace the area, so a
  player on any earlier build comes out as the supported build with our features on it. Patch addresses belong
  to the copy we build, never to the player's copy.
- Installing an update is the same operation as installing for the first time: rebuild from the stock binary,
  flash. There is no incremental patching and no migration.
- Anything in that firmware area that is not ours is destroyed, including the Rockbox chain loader found on the
  development device. That is a consent screen, not a mystery.
- The player's music is unaffected, because the music lives in other partitions. The 4G mono's firmware area is
  MBR entry 0, partition-relative offset 0, 80,262 sectors, about 39.2 MiB, and it holds no user content.

## Who knows what

Three parts, and the boundary between them is the decision, not an implementation detail.

**The model entry** ships inside the app on the Mac and holds facts about the player: how to recognise this
model from the device, where the firmware area sits and how its images are laid out, the growth limit, the
screen, and a measured memory allowance. It holds no feature addresses. It holds no chip family. It holds no
assumption about which build the player is running.

**A feature** is written for exactly one model and carries its own addresses and its own code. Album Artists on
the 4G mono is one feature. If another model gets the same behaviour, that is a second feature with its own
addresses, which is the product owner's ruling and the reason nothing here is generalised across models. The
sixteen verified Album Artists sites live with the feature, so a feature we cannot locate is refused on its own
instead of corrupting a shared file.

**The injector** moves bytes: read, verify, write, reread. It knows neither models nor features.

The raw disk access on macOS goes through `/usr/libexec/authopen`, which is already proven read-only in
[`tools/probe_firmware_partition.swift`](../tools/probe_firmware_partition.swift) and needs no root and no
chmod.

## Inputs

The person running the installer supplies the firmware for the supported build, and the installer checks its
content hash before doing anything else. Two forms are accepted: the plain firmware binary, and an Apple restore
image with that binary inside it, which the installer opens and reads without asking the person to dig anything
out. Anything else is refused with an explanation: an updater application, or a binary for another model.

This supersedes the position in [ticket 0013](../issues/0013-the-injector-contract-what-a-model-backend-must-im.md),
which refused a restore image. Making someone unpack an archive on the path where a wrong choice damages a
player is friction the tool should absorb rather than hand over.

The installer never fetches firmware itself. It uses a file the person chose. Apple stopped serving these images
years ago and the copies that circulate are third-party, which is a reason to keep the tool out of the
distribution business as well as a reason never to commit an image to a repository. See
[build identity](research/retailos-build-identity.md).

For the 4G mono the supported build is RetailOS 3.1.1, the last one Apple released, `BuildID 0x03118000`, and
the 4G mono's own update releases reached capacities through different updater files while shipping identical
firmware, so there is one build to support and not several.

## What the screens say

Ruled with the product owner on 2026-11-27 in
[ticket 0017](../issues/0017-shell-workflow-the-screens-and-state-machine-for-a-device-that-n.md).

**A player we cannot make sense of gets named, not shrugged at.** The screen says what the player reported about
itself and which model we support, and offers to save what the installer found. A layout we have not seen on the
one player we have measured is the only way the second model ever gets supported, and the person holding the
player cannot help without being given something to hand over.

**Elevated access is asked for where it is needed.** Read access when a supported player is recognised, before
any backup. Write access on the confirmation screen, next to the description of what is about to change. Two
prompts is the cost of never holding a standing grant, and asking for both up front would separate consent from
the thing consented to.

**A feature set that does not fit is refused before anything is written**, naming the feature that could not go
in and saying that deselecting something is the remedy. Offering to show remaining space while choosing is the
better experience and cannot be honest until somebody measures what a feature costs, which is firmware work.

**The empty start explains itself.** With nothing attached the app says which players it supports, which
firmware build, and where the patches come from. Someone deciding whether to trust this reads it before plugging
anything in, and one supported model and one build are answers worth giving early.

## Identifying the player

Ask the player. A plain file on its data volume states the family number, model number, board name and build,
and the firmware area's own directory repeats a version field, `0x500b` on 3.1.1. One ordinary file read plus
one sector read establishes which model entry applies. No family taxonomy sits in front of it: the 4G mono's
single build carries drivers for two PortalPlayer chips, so chip family predicts nothing useful, and no
decision here keys on it.

## The write

1. Read the player's whole firmware area into a file on the Mac. That read is also the backup.
2. Patch the supplied stock binary into a complete intended image on the Mac, recomputing lengths and byte sums.
3. Show the features about to be written and get one explicit confirmation.
4. Write an intent record on the Mac.
5. Write the differing ranges, with the single directory sector last so the change commits in one step.
6. Reread and compare. Clear the intent record.

Only the image area is expected to differ, about 4.6 MiB of the 39.2 MiB, so a write moves far less than the
partition size. The commit-last-directory-sector ordering comes from
[write and recovery](research/write-and-recovery-path.md), which also records that `aupd` does not have to be
touched at all.

## Where patches come from, and what the user is shown

Rules from [ticket 0018](../issues/0018-bundle-format-and-trust-what-a-package-carries-when-the-image-is.md).

A patch is defined in [the firmware repository](../../rainbos-4g), where the work that finds it happens, and it
carries its own name and description. This application holds no separate catalogue of features, so there is
nothing here that can disagree with what ships. Patches arrive as files the application reads rather than data
baked into the binary: by default a released patch set, with a locally chosen directory as the override used
during development.

Each patch names the build it was written against, and one build only. A supplied binary that is not that build
means the patch does not apply, said in words someone can act on rather than as two hashes.

Before writing, the user sees the features they selected, named in feature words, and nothing else. No addresses,
no function names, no byte dumps: nobody at that screen can review material like that, and the only people who
can are the ones who wrote it. What actually went in is recorded afterwards in the report, which is where a later
fault gets placed.

Features are individually selectable, because trying one feature should cost one selection. Where two features
depend on each other or conflict, that relationship is written in the patch itself and nowhere else, and where it
rules a feature out the interface says so and why. Until a relationship is declared, any subset is allowed.

Two things were left unanswered there on purpose: how a downloaded patch set is verified before it is trusted,
and where a patch set release comes from and how it is made.

## What stops a write, with no override

- The attached player does not identify as a model we have an entry for.
- The supplied binary's hash is not the supported build.
- The firmware area cannot be read cleanly, or the device cannot be opened for writing.
- The backup just taken does not read back as written. This one is borrowed from
  [the shipped 5.5G patcher](prior-art-ipod55firm-backend.md), which treats a backup it cannot trust as worse
  than no backup, and it is the cheapest guarantee available.

## Consent, not refusal

A Rockbox chain loader in the area we are about to overwrite. We know exactly what is there and what removing
it costs, so the screen says so and asks, rather than refusing. v1 refuses to write until that consent is
given, which is the position reached in
[ticket 0008](../issues/0008-rockbox-coexistence-on-disk-mode-models-what-the-loader-owns-and.md).

## Warnings only

Battery level. A Mac cannot read the level of an iPod sitting in disk mode, so v1 shows a warning in the app
instead of pretending to check. Disk capacity and drive type are not checked at all; the development device
runs an iFlash SD adapter in place of its original microdrive and that changes nothing about a firmware write.

## Recovery, and what we do not promise

Backups go to `~/Library/Application Support/` under our installer's name, keyed by a device id we generate on
first contact rather than by the player's serial number, and they are kept. The intent record makes an
interrupted write recognisable at the next launch.

Writing our backup back to the player is a later feature and out of the MVP. A player that will not boot is
restored with iTunes or Finder, which wipes the disk and the music with it, and the confirmation screen says so
before the first write rather than after the first failure. The product owner's position is that nobody patches
firmware on this without holding their music somewhere else.

The installer does not track which RainbOS version is installed, on the player or on the Mac, and support for
people asking for help is not part of this initiative.

## The injector

Settled with the product owner on 2026-11-27 in
[ticket 0013](../issues/0013-the-injector-contract-what-a-model-backend-must-implement-and-wh.md). The
injector is linked into the app, and the app picks which injector to call. It receives a complete intended
image of the firmware area, built and patched by the installer, diffs it against the read, writes the differing
ranges, and reads back to confirm. It performs no patching, so the bytes about to land are one artifact the
layer above can inspect before consent is given.

Everything that does not need a player runs against a plain file holding the firmware area, including write
planning and rehearsing a whole write against a captured image. Privilege comes from Apple's `authopen` in two
elevated opens, one for reading at attach and one for writing after consent, each released as soon as its work
is done.

The injector refuses only its own integrity failures, namely a device it cannot read cleanly, a device it cannot
open for writing, and a backup that does not read back as written. Decisions about which model this is, and
whether the supplied binary is the file we support, sit above it, which is what keeps any list of models out of
the injector.

## Still open

- Memory allowance and screen geometry: both go in the model entry, and neither is measured yet. The allocator
  entry points are found in [the hook-site map](research/album-artists-hook-sites.md), including that it
  returns nothing on failure and panics on one path, but the free heap size is not measured, and the screen
  numbers should come out of the firmware rather than out of 2004 press releases.
- The firmware area's position on 4G mono capacities other than the one measured. Development has been on a
  single player, and family routing to different updater files was a packaging decision, so equal layout is
  likely and unverified.
- Whether a firmware partition is ever found somewhere other than MBR entry 0.
- The shell's screens and their states, which is [ticket 0017](../issues/0017-shell-workflow-the-screens-and-state-machine-for-a-device-that-never-enters-dfu.md).
- How a downloaded patch set is verified, and where a patch set release comes from, both left open in 0018.
- Where the free space a feature needs actually comes from, which belongs to the firmware effort.
